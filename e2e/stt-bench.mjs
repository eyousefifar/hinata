// STT quality harness: say-synthesized clips with known transcripts → WER.
// Usage: bun e2e/stt-bench.mjs            (default model matrix)
//        MODEL=path FLAGS="--beam-size 4" bun e2e/stt-bench.mjs
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const pexec = promisify(execFile);
const ROOT = new URL("..", import.meta.url).pathname;
const CLI = `${ROOT}parakeet.cpp/build/examples/cli/parakeet-cli`;
const WORK = mkdtempSync(join(tmpdir(), "hinata-sttbench-"));

const SET = [
  ["what is the capital of japan", "What is the capital of Japan?"],
  ["tell me a fun fact about octopuses", "Tell me a fun fact about octopuses."],
  ["remind me to call the dentist tomorrow at three", "Remind me to call the dentist tomorrow at three."],
  ["how do I make cold brew coffee at home", "How do I make cold brew coffee at home?"],
  ["add batteries to the shopping list", "Add batteries to the shopping list."],
  ["what is the weather supposed to be like this weekend", "What is the weather supposed to be like this weekend?"],
  ["explain quantum entanglement like I am five", "Explain quantum entanglement like I am five."],
  ["play some jazz music please", "Play some jazz music please."],
  ["set a timer for ten minutes", "Set a timer for ten minutes."],
  ["who wrote the three body problem", "Who wrote the Three Body Problem?"],
];

const norm = (s) => s.toLowerCase().replace(/[^a-z0-9 ]/g, "").replace(/\s+/g, " ").trim();
const wer = (ref, hyp) => {
  const r = norm(ref).split(" "), h = norm(hyp).split(" ");
  const d = Array.from({ length: r.length + 1 }, (_, i) => [i, ...Array(h.length).fill(0)]);
  for (let j = 1; j <= h.length; j++) d[0][j] = j;
  for (let i = 1; i <= r.length; i++)
    for (let j = 1; j <= h.length; j++)
      d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + (r[i - 1] === h[j - 1] ? 0 : 1));
  return d[r.length][h.length] / r.length;
};

// synth the set once
const clips = [];
for (let i = 0; i < SET.length; i++) {
  const wav = join(WORK, `c${i}.wav`);
  await pexec("say", ["-o", wav, "--data-format=LEI16@16000", SET[i][1]]);
  clips.push({ wav, ref: SET[i][0] });
}

const models = process.env.MODELS
  ? JSON.parse(process.env.MODELS)
  : [
      { name: "0.6b-v2-q8", path: `${ROOT}models/tdt-0.6b-v2-q8_0.gguf` },
      { name: "1.1b-q8", path: `${ROOT}models/tdt-1.1b-q8_0.gguf` },
      { name: "1.1b-f16", path: `${ROOT}models/tdt-1.1b-f16.gguf` },
      { name: "tdt_ctc-1.1b-q8", path: `${ROOT}models/tdt_ctc-1.1b-q8_0.gguf` },
    ];
const flagSets = process.env.FLAGS
  ? JSON.parse(process.env.FLAGS)
  : [{ name: "greedy", flags: [] }, { name: "beam4", flags: ["--beam-size", "4"] }];

for (const m of models) {
  for (const fs of flagSets) {
    let errs = 0, words = 0, ms = 0, fails = 0;
    for (const c of clips) {
      try {
        const t0 = performance.now();
        const { stdout } = await pexec(CLI, ["transcribe", "--model", m.path, ...fs.flags, "--input", c.wav]);
        ms += performance.now() - t0;
        errs += wer(c.ref, stdout) * norm(c.ref).split(" ").length;
        words += norm(c.ref).split(" ").length;
      } catch { fails++; }
    }
    console.log(`${m.name.padEnd(16)} ${fs.name.padEnd(7)} WER=${(100 * errs / words).toFixed(1)}%  avg=${Math.round(ms / clips.length)}ms  fails=${fails}`);
  }
}
rmSync(WORK, { recursive: true, force: true });
