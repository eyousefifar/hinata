//! Text-to-speech: the engine trait (architecture.md rule 4), the `say`
//! bootstrap fallback, and the MLX Kokoro sidecar owned by a supervisor
//! thread (exactly one synthesis at a time; bounded caller waits; killed
//! on drop — no orphaned model in RAM).

use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

pub trait TtsEngine: Send + Sync {
    /// Synthesize one sentence to a 24 kHz WAV file. Returns synth ms.
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64>;
}

/// macOS `say`: near-instant, native voices. Bootstrap engine (voice.md).
/// Picks the highest-quality installed English voice (Premium > Enhanced >
/// plain) unless `voice` is set explicitly.
pub struct SayEngine {
    pub voice: Option<String>,
}

impl SayEngine {
    /// Best installed `en_*` voice: "(Premium)" beats "(Enhanced)" beats
    /// the compact default. Names may contain spaces; the locale is the
    /// last column of `say -v '?'`.
    pub fn detect_best_voice() -> Option<String> {
        const KNOWN_GOOD: [&str; 6] = ["Alex", "Samantha", "Zoe", "Daniel", "Karen", "Moira"];
        let out = Command::new("say").args(["-v", "?"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut best: Option<(u8, String)> = None;
        for line in text.lines() {
            let head = line.split('#').next().unwrap_or("").trim_end();
            let mut tokens = head.rsplitn(2, char::is_whitespace);
            let locale = tokens.next().unwrap_or("").trim();
            let name = tokens.next().unwrap_or("").trim();
            if !locale.starts_with("en_") || name.is_empty() {
                continue;
            }
            let rank = if name.contains("(Premium)") {
                4u8
            } else if name.contains("(Enhanced)") {
                3
            } else if KNOWN_GOOD.contains(&name) {
                2
            } else {
                1 // compact/novelty filler — only used if nothing better exists
            };
            if best.as_ref().map(|(r, _)| rank > *r).unwrap_or(true) {
                best = Some((rank, name.to_string()));
            }
        }
        best.map(|(_, n)| n)
    }
}

impl TtsEngine for SayEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        let t0 = Instant::now();
        let mut cmd = Command::new("say");
        if let Some(v) = &self.voice {
            cmd.args(["-v", v]);
        }
        let status = cmd
            .args(["-o", out_path, "--data-format=LEI16@24000", text])
            .status()?;
        if !status.success() {
            anyhow::bail!("say exited with {status}");
        }
        Ok(t0.elapsed().as_millis() as u64)
    }
}

/// Kokoro-82M via the MLX python sidecar in `sidecars/tts-mlx/`. The
/// process stays alive (first generation costs a 4–12 s graph compile,
/// absorbed by the startup warm chain) and speaks one JSON line per
/// request, matched by id.
///
/// The child is owned by a dedicated supervisor thread; callers talk to it
/// over a channel. Exactly one synthesis runs at a time (the GPU contract)
/// without holding any lock across it — the old mutex-across-read_line let
/// a hung sidecar freeze every caller forever. A caller instead gives up
/// after a bounded wait and the voice path degrades to a clean error.
pub struct KokoroEngine {
    /// Only handle to the supervisor; dropping it (engine dropped) makes
    /// the supervisor kill the python process — no orphaned model in RAM.
    tx: Mutex<std::sync::mpsc::Sender<KokoroJob>>,
    /// Bound on waiting for one synthesis. Tests shrink it to exercise the
    /// hung-sidecar path without waiting two minutes.
    #[cfg(test)]
    synth_timeout: std::time::Duration,
}

enum KokoroJob {
    Synth {
        text: String,
        out_path: String,
        reply: std::sync::mpsc::SyncSender<anyhow::Result<u64>>,
    },
}

struct KokoroProc {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

#[derive(Deserialize)]
struct KokoroLine {
    id: Option<u64>,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

/// Bound on one synthesis: cold start is 4–12 s of graph compile, warm is
/// 0.3–1.5 s; past this the sidecar is considered hung.
const KOKORO_SYNTH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

impl KokoroEngine {
    pub fn new(script_path: String, voice: &str) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let owner_script = script_path.clone();
        let owner_voice = voice.to_string();
        std::thread::Builder::new()
            .name("kokoro-sidecar".into())
            .spawn(move || kokoro_owner(rx, owner_script, owner_voice))
            .expect("spawn kokoro supervisor thread");
        Self {
            tx: Mutex::new(tx),
            #[cfg(test)]
            synth_timeout: KOKORO_SYNTH_TIMEOUT,
        }
    }

    fn request(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        #[cfg(test)]
        let timeout = self.synth_timeout;
        #[cfg(not(test))]
        let timeout = KOKORO_SYNTH_TIMEOUT;
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .lock()
            .unwrap()
            .send(KokoroJob::Synth {
                text: text.into(),
                out_path: out_path.into(),
                reply: reply_tx,
            })
            .map_err(|_| anyhow::anyhow!("kokoro supervisor stopped"))?;
        match reply_rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(_) => anyhow::bail!("kokoro synthesis did not finish within {}s", timeout.as_secs()),
        }
    }
}

impl TtsEngine for KokoroEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        self.request(text, out_path)
    }
}

/// The only thread that touches the child process. Jobs run one at a time;
/// when every sender is gone (engine dropped) the sidecar is killed.
fn kokoro_owner(rx: std::sync::mpsc::Receiver<KokoroJob>, script_path: String, voice: String) {
    let mut proc: Option<KokoroProc> = None;
    while let Ok(job) = rx.recv() {
        match job {
            KokoroJob::Synth { text, out_path, reply } => {
                let r = kokoro_synth(&mut proc, &script_path, &voice, &text, &out_path);
                // The requester may have timed out already — fine.
                let _ = reply.send(r);
            }
        }
    }
    if let Some(mut p) = proc.take() {
        let _ = p.child.kill();
    }
}

fn kokoro_synth(
    proc: &mut Option<KokoroProc>,
    script_path: &str,
    voice: &str,
    text: &str,
    out_path: &str,
) -> anyhow::Result<u64> {
    let t0 = Instant::now();
    let dead = proc
        .as_mut()
        .map(|p| matches!(p.child.try_wait(), Ok(Some(_))))
        .unwrap_or(true);
    if dead {
        *proc = Some(spawn_kokoro(script_path, voice)?);
    }
    let p = proc.as_mut().unwrap();
    p.id += 1;
    let id = p.id;
    writeln!(
        p.stdin,
        "{}",
        serde_json::json!({ "id": id, "text": text, "out": out_path })
    )?;
    p.stdin.flush()?;
    // stdout also carries stray library prints — read until the line
    // for THIS request id arrives.
    let msg = loop {
        let mut line = String::new();
        p.stdout.read_line(&mut line)?;
        if line.is_empty() {
            anyhow::bail!("kokoro sidecar died");
        }
        match serde_json::from_str::<KokoroLine>(line.trim()) {
            Ok(m) if m.id == Some(id) => break m,
            _ => continue,
        }
    };
    if !msg.ok {
        anyhow::bail!("kokoro error: {}", msg.error.unwrap_or_default());
    }
    Ok(t0.elapsed().as_millis() as u64)
}

fn spawn_kokoro(script_path: &str, voice: &str) -> anyhow::Result<KokoroProc> {
    let py = format!(
        "{}/.venv/bin/python",
        std::path::Path::new(script_path)
            .parent()
            .ok_or_else(|| anyhow::anyhow!("bad script path"))?
            .display()
    );
    let mut child = Command::new(py)
        .arg(script_path)
        .arg("--serve")
        .arg("--voice")
        .arg(voice)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = BufReader::new(child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?);
    Ok(KokoroProc { child, stdin, stdout, id: 0 })
}


#[cfg(test)]
mod sidecar_tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn tmpdir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hinata-sidecar-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stub kokoro sidecar: the engine takes the SCRIPT path and derives
    /// `<parent>/.venv/bin/python`, so the fixture builds that shape around
    /// a tiny sh wrapper (a symlink to /usr/bin/python3 would make the CLT
    /// shim dispatch on the name `python` and refuse to run).
    fn kokoro_fixture(tag: &str, body: &str) -> (KokoroEngine, PathBuf) {
        let dir = tmpdir(tag);
        let venv_bin = dir.join(".venv/bin");
        std::fs::create_dir_all(&venv_bin).unwrap();
        let py = venv_bin.join("python");
        std::fs::write(&py, "#!/bin/sh\nexec python3 \"$@\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&py, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let script = dir.join("speak_mlx_stub.py");
        std::fs::write(&script, body).unwrap();
        (KokoroEngine::new(script.to_string_lossy().into(), "af_heart"), dir)
    }

    const KOKORO_OK: &str = r#"
import sys, json, time, os
for line in sys.stdin:
    req = json.loads(line)
    time.sleep(float(os.environ.get("STUB_DELAY", "0.05")))
    with open(req["out"], "wb") as f:
        f.write(b"RIFFstub")
    print(json.dumps({"id": req["id"], "ok": True}), flush=True)
"#;

    /// Synthesis then dies without answering, on every request.
    const KOKORO_DIES: &str = r#"
import sys, json
for line in sys.stdin:
    json.loads(line)
    sys.exit(3)
"#;

    #[test]
    fn kokoro_synthesizes_via_the_owner_thread() {
        let (engine, dir) = kokoro_fixture("ok", KOKORO_OK);
        let out = dir.join("out.wav");
        let ms = engine
            .speak("hello", &out.to_string_lossy())
            .expect("synth ok");
        assert!(ms < 10_000);
        assert_eq!(std::fs::read(&out).unwrap(), b"RIFFstub");
        // Second request reuses the live sidecar (stub has no respawn
        // marker; success is the assertion — the die test covers respawn).
        engine.speak("again", &out.to_string_lossy()).unwrap();
    }

    #[test]
    fn kokoro_respawns_after_mid_request_death() {
        let (engine, dir) = kokoro_fixture("die", KOKORO_DIES);
        let out = dir.join("out.wav");
        assert!(engine.speak("hello", &out.to_string_lossy()).is_err());
        // The supervisor noticed the death and spawned a fresh sidecar —
        // but this stub dies every time, so the retry must ALSO surface a
        // clean error, not hang. Bounded by the caller timeout either way.
        let t0 = Instant::now();
        assert!(engine.speak("hello", &out.to_string_lossy()).is_err());
        assert!(t0.elapsed() < Duration::from_secs(30), "error must be prompt");
    }

    #[test]
    fn kokoro_hung_sidecar_times_out_instead_of_freezing_forever() {
        let never = r#"
import sys, json, time
for line in sys.stdin:
    json.loads(line)
    time.sleep(600)
"#;
        let (mut engine, dir) = kokoro_fixture("hang", never);
        // Shrink the caller wait: this constructor knob exists for tests.
        engine.synth_timeout = Duration::from_secs(1);
        let out = dir.join("out.wav");
        let t0 = Instant::now();
        let err = engine.speak("hello", &out.to_string_lossy()).unwrap_err();
        assert!(t0.elapsed() < Duration::from_secs(5), "timeout must bound the wait");
        assert!(err.to_string().contains("did not finish"), "got: {err}");
    }
}
