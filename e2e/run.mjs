// Stage 1 e2e: end-of-speech → first spoken word, over the real engines.
//   WAV (say-synthesized question) → tinyasr sidecar → chat stream (sixpath)
//   → first sentence → TTS synth done == first audio possible.
// Usage: bun e2e/run.mjs [runs=20] [--kokoro] [--url http://127.0.0.1:18091/v1]
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const pexec = promisify(execFile);

const args = process.argv.slice(2);
const runs = parseInt(args[0]) || 20;
const ttsEngine = args.includes("--kokoro") ? "kokoro" : "say";
const urlIdx = args.indexOf("--url");
const BASE = urlIdx >= 0 ? args[urlIdx + 1] : "http://127.0.0.1:18091/v1";
const MODEL = "qwen3.8-9b-distill-q4km";
const ROOT = new URL("..", import.meta.url).pathname;
const TINYASR = `${ROOT}app/sidecars/stt-tinyasr/target/release/tinyasr-sidecar`;
const TINYASR_MODEL = `${ROOT}models/en-fa.tzf.gz`;
const TINYASR_VAD = `${ROOT}models/silero_vad.onnx.gz`;
const WORK = mkdtempSync(join(tmpdir(), "hinata-e2e-"));

const QUESTIONS = [
  "What is the capital of Japan?", "Say hello in three words.", "What color is the sky?",
  "Name one planet in our solar system.", "What do bees make?", "Is water wet?",
  "What season comes after summer?", "How many days are in a week?", "What sound does a cat make?",
  "Name a primary color.", "What is two plus two?", "Where do fish live?",
  "What fruit is yellow and curved?", "What do we call frozen water?", "Who writes books?",
  "What planet do we live on?", "Name something you wear on your feet.", "What melts in the sun?",
  "How many legs does a spider have?", "What do cows give us?",
];

const sayWav = async (text, out) =>
  pexec("say", ["-o", out, "--data-format=LEI16@16000", text]);
const transcribe = async (wav) => {
  const proc = Bun.spawn(
    [TINYASR, "--model", TINYASR_MODEL, "--vad", TINYASR_VAD, "--langs", "en", "--beam", "4"],
    { stdin: "pipe", stdout: "pipe", stderr: "ignore" },
  );
  proc.stdin.write(JSON.stringify({ id: 1, wav, langs: "en", beam: 4 }) + "\n");
  proc.stdin.end();
  const out = await new Response(proc.stdout).text();
  proc.kill();
  const line = out.trim().split("\n").filter(Boolean).pop();
  const msg = JSON.parse(line);
  if (!msg.ok) throw new Error(msg.error || "tinyasr failed");
  return msg.text.trim();
};
async function chatFirstSentence(text) {
  const t0 = performance.now();
  const res = await fetch(`${BASE}/chat/completions`, {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      model: MODEL,
      messages: [
        { role: "system", content: "You are Hinata, a voice assistant. Reply conversationally in one or two short sentences. Plain text only." },
        { role: "user", content: text },
      ],
      stream: true, max_tokens: 500,
      chat_template_kwargs: { enable_thinking: false },
    }),
  });
  if (!res.ok) throw new Error(`chat ${res.status}`);
  const reader = res.body.getReader();
  const dec = new TextDecoder();
  let sse = "", firstToken = null, sentenceMs = null, sentence = null;
  outer: while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    sse += dec.decode(value, { stream: true });
    let i;
    while ((i = sse.indexOf("\n")) >= 0) {
      const line = sse.slice(0, i).trim(); sse = sse.slice(i + 1);
      if (!line.startsWith("data: ")) continue;
      const data = line.slice(6);
      if (data === "[DONE]") break outer;
      let v; try { v = JSON.parse(data); } catch { continue; }
      const delta = v.choices?.[0]?.delta?.content;
      if (!delta) continue;
      if (firstToken === null) firstToken = performance.now() - t0;
      sentence ??= "";
      sentence += delta;
      const m = sentence.match(/^(.{40,}?[.!?\n])/s);
      if (m) break outer;
    }
  }
  if (sentence === null) throw new Error("no content");
  return { firstToken, sentenceMs: sentenceMs ?? performance.now() - t0, sentence: sentence.trim() };
}
// Kokoro mode uses ONE persistent serve process, mirroring the app.
let kokoroProc = null, kokoroId = 0, kokoroBuf = "";
async function kokoroStart() {
  kokoroProc = Bun.spawn([`${ROOT}app/sidecars/tts-mlx/.venv/bin/python`,
    `${ROOT}app/sidecars/tts-mlx/speak_mlx.py`, "--serve"],
    { stdin: "pipe", stdout: "pipe", stderr: "ignore" });
  void (async () => {
    for await (const chunk of kokoroProc.stdout) {
      kokoroBuf += new TextDecoder().decode(chunk);
      let i;
      while ((i = kokoroBuf.indexOf("\n")) >= 0) {
        const line = kokoroBuf.slice(0, i).trim(); kokoroBuf = kokoroBuf.slice(i + 1);
        if (!line) continue;
        if (lineWaiter) { const w = lineWaiter; lineWaiter = null; w(line); }
        else lineQueue.push(line);
      }
    }
  })();
}
const lineQueue = [];
let lineWaiter = null;
async function kokoroLine() {
  if (lineQueue.length) return lineQueue.shift();
  return new Promise(r => { lineWaiter = r; });
}
const ttsFirstAudio = async (text) => {
  const out = join(WORK, `reply-${Date.now()}.wav`);
  const t0 = performance.now();
  if (ttsEngine === "say") {
    await pexec("say", ["-o", out, "--data-format=LEI16@24000", text]);
  } else {
    const id = ++kokoroId;
    kokoroProc.stdin.write(JSON.stringify({ id, text, out }) + "\n");
    await kokoroProc.stdin.flush();
    // Skip stray library output on stdout; match by id.
    for (;;) {
      const raw = await kokoroLine();
      let r; try { r = JSON.parse(raw); } catch { continue; }
      if (r.id !== id) continue;
      if (!r.ok) throw new Error(r.error);
      break;
    }
  }
  return performance.now() - t0;
};

const rows = [];
if (ttsEngine === "kokoro") await kokoroStart();
for (let n = 0; n < runs; n++) {
  const q = QUESTIONS[n % QUESTIONS.length];
  const wav = join(WORK, `q${n}.wav`);
  await sayWav(q, wav);
  try {
    const t0 = performance.now();
    const tr = await transcribe(wav);
    const sttMs = performance.now() - t0;
    if (!tr) throw new Error("empty transcript");
    const { firstToken, sentenceMs, sentence } = await chatFirstSentence(tr);
    const ttsMs = await ttsFirstAudio(sentence);
    // end-of-speech → first audio ≈ STT + (request → sentence complete) + TTS synth
    const total = sttMs + sentenceMs + ttsMs;
    rows.push({ n: n + 1, q: q.slice(0, 24), sttMs: Math.round(sttMs), firstToken: Math.round(firstToken), ttsMs: Math.round(ttsMs), total: Math.round(total), transcript: tr.slice(0, 28), reply: sentence.slice(0, 28) });
    console.log(`#${String(n + 1).padStart(2)} stt=${rows.at(-1).sttMs}ms tok=${rows.at(-1).firstToken}ms tts=${rows.at(-1).ttsMs}ms total=${rows.at(-1).total}ms  "${tr.slice(0, 30)}" → "${sentence.slice(0, 40)}"`);
  } catch (e) {
    console.log(`#${n + 1} FAILED: ${e.message}`);
  }
}
const totals = rows.map(r => r.total).sort((a, b) => a - b);
const median = totals.length ? totals[Math.floor(totals.length / 2)] : NaN;
console.log(`\nruns=${rows.length}/${runs} median=${Math.round(median)}ms p10=${Math.round(totals[Math.floor(totals.length * 0.1)] ?? NaN)}ms max=${Math.round(totals.at(-1) ?? NaN)}ms (budget ≤2500ms) ${median <= 2500 ? "PASS" : "FAIL"}`);
console.log("workdir:", WORK);
rmSync(WORK, { recursive: true, force: true });
