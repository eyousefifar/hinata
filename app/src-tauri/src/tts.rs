//! Text-to-speech: one trait, two languages, three runtimes.
//!
//! English: Kokoro via MLX (macOS) or Kokoros HTTP (Linux).
//! Persian: Cilla Lite via a warm Python sidecar.
//! The router picks per sentence by script; callers never know the runtime.

use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub trait TtsEngine: Send + Sync {
    /// Synthesize one sentence to a 24 kHz WAV file. Returns synth ms.
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64>;

    /// Load the model / warm the runtime by speaking a tiny phrase.
    fn warm(&self) -> anyhow::Result<()> {
        let path = temp_path("warm");
        let r = self.speak("Ready.", &path);
        let _ = std::fs::remove_file(&path);
        r.map(|_| ())
    }
}

fn temp_path(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir()
        .join(format!("hinata-tts-{tag}-{}-{nanos}.wav", std::process::id()))
        .to_string_lossy()
        .into_owned()
}

/// True when the sentence is mostly Persian/Arabic script. Latin technical
/// terms inside a Persian sentence do not flip the choice until they dominate.
pub fn is_persian(text: &str) -> bool {
    let mut fa = 0usize;
    let mut latin = 0usize;
    for c in text.chars() {
        let u = c as u32;
        if (0x0600..=0x06FF).contains(&u)
            || (0x0750..=0x077F).contains(&u)
            || (0xFB50..=0xFDFF).contains(&u)
            || (0xFE70..=0xFEFF).contains(&u)
        {
            fa += 1;
        } else if c.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    fa > latin
}

/// Language router. A pure-Persian sentence goes to Cilla; Latin to Kokoro.
pub struct TtsRouter {
    pub en: std::sync::Arc<dyn TtsEngine>,
    pub fa: std::sync::Arc<dyn TtsEngine>,
}

impl TtsRouter {
    pub fn new(en: std::sync::Arc<dyn TtsEngine>, fa: std::sync::Arc<dyn TtsEngine>) -> Self {
        Self { en, fa }
    }
}

impl TtsEngine for TtsRouter {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        if is_persian(text) {
            self.fa.speak(text, out_path)
        } else {
            self.en.speak(text, out_path)
        }
    }

    fn warm(&self) -> anyhow::Result<()> {
        // Warm both so the first Persian reply does not pay the model load.
        let en = self.en.warm();
        let fa = self.fa.warm();
        en?;
        fa
    }
}

/// macOS `say`: near-instant, native voices. Bootstrap / emergency fallback.
pub struct SayEngine {
    pub voice: Option<String>,
}

impl SayEngine {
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
                1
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

// ---- warm JSON-line sidecars (Kokoro MLX, Cilla Lite) ----------------------

#[derive(Clone)]
pub struct SidecarSpec {
    pub script: String,
    pub voice: String,
    pub extra_args: Vec<String>,
    pub timeout: Duration,
    pub warm_text: String,
}

pub struct SidecarEngine {
    tx: Mutex<std::sync::mpsc::Sender<SidecarJob>>,
    timeout: Duration,
    warm_text: String,
    kill: std::sync::Arc<Mutex<Option<Child>>>,
}

enum SidecarJob {
    Synth {
        text: String,
        out_path: String,
        reply: std::sync::mpsc::SyncSender<anyhow::Result<u64>>,
    },
}

struct SidecarProc {
    child: std::sync::Arc<Mutex<Option<Child>>>,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

#[derive(Deserialize)]
struct SidecarLine {
    id: Option<u64>,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

const DEFAULT_SYNTH_TIMEOUT: Duration = Duration::from_secs(180);

impl SidecarEngine {
    pub fn new(spec: SidecarSpec) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let owner = spec.clone();
        let kill = std::sync::Arc::new(Mutex::new(None));
        let owner_kill = kill.clone();
        std::thread::Builder::new()
            .name("tts-sidecar".into())
            .spawn(move || sidecar_owner(rx, owner, owner_kill))
            .expect("spawn tts supervisor thread");
        Self {
            tx: Mutex::new(tx),
            timeout: spec.timeout,
            warm_text: spec.warm_text,
            kill,
        }
    }

    fn request(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        let timeout = self.timeout;
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .lock()
            .unwrap()
            .send(SidecarJob::Synth {
                text: text.into(),
                out_path: out_path.into(),
                reply: reply_tx,
            })
            .map_err(|_| anyhow::anyhow!("tts sidecar stopped"))?;
        match reply_rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(_) => {
                // The owner may be blocked in read_line; killing the child
                // wakes it with EOF and forces a clean respawn next turn.
                if let Some(mut c) = self.kill.lock().unwrap().take() {
                    let _ = c.kill();
                }
                anyhow::bail!("tts synthesis did not finish within {}s", timeout.as_secs())
            }
        }
    }
}

impl TtsEngine for SidecarEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        self.request(text, out_path)
    }

    fn warm(&self) -> anyhow::Result<()> {
        let path = temp_path("warm-sidecar");
        let r = self.speak(&self.warm_text, &path);
        let _ = std::fs::remove_file(&path);
        r.map(|_| ())
    }
}

fn sidecar_owner(
    rx: std::sync::mpsc::Receiver<SidecarJob>,
    spec: SidecarSpec,
    kill: std::sync::Arc<Mutex<Option<Child>>>,
) {
    let mut proc: Option<SidecarProc> = None;
    while let Ok(job) = rx.recv() {
        match job {
            SidecarJob::Synth { text, out_path, reply } => {
                let r = sidecar_synth(&mut proc, &spec, &kill, &text, &out_path);
                let _ = reply.send(r);
            }
        }
    }
    if let Some(p) = proc.take()
        && let Some(mut c) = p.child.lock().unwrap().take()
    {
        let _ = c.kill();
    }
}

fn sidecar_synth(
    proc: &mut Option<SidecarProc>,
    spec: &SidecarSpec,
    kill: &std::sync::Arc<Mutex<Option<Child>>>,
    text: &str,
    out_path: &str,
) -> anyhow::Result<u64> {
    let t0 = Instant::now();
    let dead = proc
        .as_ref()
        .map(|p| match p.child.lock().unwrap().as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(Some(_))),
            None => true,
        })
        .unwrap_or(true);
    if dead {
        *proc = Some(spawn_sidecar(spec, kill)?);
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
    // stdout may also carry stray library prints — read until THIS id.
    let msg = loop {
        let mut line = String::new();
        p.stdout.read_line(&mut line)?;
        if line.is_empty() {
            if let Some(mut c) = p.child.lock().unwrap().take() {
                let _ = c.kill();
            }
            *proc = None;
            anyhow::bail!("tts sidecar died");
        }
        match serde_json::from_str::<SidecarLine>(line.trim()) {
            Ok(m) if m.id == Some(id) => break m,
            _ => continue,
        }
    };
    if !msg.ok {
        anyhow::bail!("tts sidecar error: {}", msg.error.unwrap_or_default());
    }
    Ok(t0.elapsed().as_millis() as u64)
}

fn spawn_sidecar(
    spec: &SidecarSpec,
    kill: &std::sync::Arc<Mutex<Option<Child>>>,
) -> anyhow::Result<SidecarProc> {
    let parent = std::path::Path::new(&spec.script)
        .parent()
        .ok_or_else(|| anyhow::anyhow!("bad sidecar script path"))?;
    let py = parent.join(".venv/bin/python");
    let mut child = Command::new(py)
        .arg(&spec.script)
        .arg("--serve")
        .arg("--voice")
        .arg(&spec.voice)
        .args(&spec.extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = BufReader::new(child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?);
    *kill.lock().unwrap() = Some(child);
    Ok(SidecarProc { child: kill.clone(), stdin, stdout, id: 0 })
}

/// Kokoro-82M via the MLX Python sidecar (`sidecars/tts-mlx`).
pub struct KokoroEngine(SidecarEngine);

impl KokoroEngine {
    pub fn new(script_path: String, voice: &str) -> Self {
        Self(SidecarEngine::new(SidecarSpec {
            script: script_path,
            voice: voice.into(),
            extra_args: Vec::new(),
            timeout: DEFAULT_SYNTH_TIMEOUT,
            warm_text: "Ready.".into(),
        }))
    }
}

impl TtsEngine for KokoroEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        self.0.speak(text, out_path)
    }
    fn warm(&self) -> anyhow::Result<()> {
        self.0.warm()
    }
}

/// Cilla Lite (Persian) via the Python sidecar in `sidecars/tts-cilla`.
pub struct CillaEngine(SidecarEngine);

impl CillaEngine {
    pub fn new(script_path: String, voice: &str) -> Self {
        Self(SidecarEngine::new(SidecarSpec {
            script: script_path,
            voice: voice.into(),
            extra_args: Vec::new(),
            timeout: DEFAULT_SYNTH_TIMEOUT,
            warm_text: "آماده است.".into(),
        }))
    }
}

impl TtsEngine for CillaEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        self.0.speak(text, out_path)
    }
    fn warm(&self) -> anyhow::Result<()> {
        self.0.warm()
    }
}

// ---- Linux Kokoro: persistent Kokoros OpenAI server ------------------------

pub struct KokoroHttpEngine {
    base: String,
    child: Mutex<Option<Child>>,
    client: reqwest::blocking::Client,
}

impl KokoroHttpEngine {
    pub fn new(port: u16) -> Self {
        Self {
            base: format!("http://127.0.0.1:{port}"),
            child: Mutex::new(None),
            client: reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(180))
                .build()
                .expect("kokoro http client"),
        }
    }

    fn alive_port(&self) -> bool {
        let Some(port) = self
            .base
            .rsplit(':')
            .next()
            .and_then(|p| p.parse::<u16>().ok())
        else {
            return false;
        };
        let addr: std::net::SocketAddr = match format!("127.0.0.1:{port}").parse() {
            Ok(a) => a,
            Err(_) => return false,
        };
        std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
    }

    fn ensure_server(&self) -> anyhow::Result<()> {
        if self.alive_port() {
            return Ok(());
        }
        let mut child = self.child.lock().unwrap();
        if child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            // process alive but port not up yet — wait below
        } else {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            let env_script = std::env::var("HINATA_KOKO_ENV")
                .unwrap_or_else(|_| format!("{home}/Apps/hinata-voice/koko-env.sh"));
            let bin = std::env::var("HINATA_KOKO_BIN")
                .unwrap_or_else(|_| format!("{home}/Apps/hinata-voice/Kokoros/target/release/koko"));
            let cwd = std::env::var("HINATA_KOKO_CWD")
                .unwrap_or_else(|_| format!("{home}/Apps/hinata-voice/Kokoros"));
            let port = self.base.rsplit(':').next().unwrap_or("18093");
            let spawned = Command::new("bash")
                .arg("-c")
                .arg(". \"$HINATA_KOKO_ENV\" && exec \"$HINATA_KOKO_BIN\" openai --ip 127.0.0.1 --port \"$HINATA_KOKO_PORT\"")
                .current_dir(cwd)
                .env("HINATA_KOKO_ENV", env_script)
                .env("HINATA_KOKO_BIN", bin)
                .env("HINATA_KOKO_PORT", port)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            *child = Some(spawned);
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if self.alive_port() {
                return Ok(());
            }
            if let Some(c) = child.as_mut()
                && matches!(c.try_wait(), Ok(Some(_)))
            {
                anyhow::bail!("kokoros server exited during startup");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        anyhow::bail!("kokoros server not ready within 60s")
    }
}

impl TtsEngine for KokoroHttpEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        let t0 = Instant::now();
        self.ensure_server()?;
        let bytes = self
            .client
            .post(format!("{}/v1/audio/speech", self.base))
            .json(&serde_json::json!({
                "model": "tts-1",
                "input": text,
                "voice": "af_heart",
                "response_format": "wav",
            }))
            .send()?
            .error_for_status()?
            .bytes()?;
        let mut bytes = bytes.to_vec();
        normalize_wav_sizes(&mut bytes);
        if bytes.len() < 44 {
            anyhow::bail!("kokoros returned an empty wav ({} bytes)", bytes.len());
        }
        std::fs::write(out_path, &bytes)?;
        Ok(t0.elapsed().as_millis() as u64)
    }
}

/// Kokoros streams WAV with placeholder RIFF/data sizes (`0xFFFFFFFF`).
/// Patch them so hound/ffmpeg/WebAudio accept the file.
fn normalize_wav_sizes(bytes: &mut [u8]) {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return;
    }
    let riff = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&riff.to_le_bytes());
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]);
        if id == b"data" {
            let actual = (bytes.len() - (i + 8)) as u32;
            bytes[i + 4..i + 8].copy_from_slice(&actual.to_le_bytes());
            return;
        }
        let step = 8usize.saturating_add(size as usize);
        if size == u32::MAX || step < 8 || i + step > bytes.len() {
            return;
        }
        i += step;
    }
}

impl Drop for KokoroHttpEngine {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn tmpdir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hinata-tts-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sidecar_fixture(tag: &str, body: &str) -> (SidecarEngine, PathBuf) {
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
        let script = dir.join("stub.py");
        std::fs::write(&script, body).unwrap();
        (
            SidecarEngine::new(SidecarSpec {
                script: script.to_string_lossy().into(),
                voice: "v".into(),
                extra_args: vec![],
                timeout: Duration::from_secs(10),
                warm_text: "ready".into(),
            }),
            dir,
        )
    }

    const OK: &str = r#"
import sys, json, time, os
for line in sys.stdin:
    req = json.loads(line)
    time.sleep(float(os.environ.get("STUB_DELAY", "0.02")))
    with open(req["out"], "wb") as f:
        f.write(b"RIFFstub")
    print(json.dumps({"id": req["id"], "ok": True}), flush=True)
"#;

    const DIES: &str = r#"
import sys, json
for line in sys.stdin:
    json.loads(line)
    sys.exit(3)
"#;

    #[test]
    fn sidecar_synthesizes_and_reuses_the_process() {
        let (engine, dir) = sidecar_fixture("ok", OK);
        let out = dir.join("out.wav");
        engine.speak("hello", &out.to_string_lossy()).expect("synth");
        assert_eq!(std::fs::read(&out).unwrap(), b"RIFFstub");
        engine.speak("again", &out.to_string_lossy()).expect("reuse");
    }

    #[test]
    fn sidecar_respawns_after_death_and_errors_promptly() {
        let (engine, dir) = sidecar_fixture("die", DIES);
        let out = dir.join("out.wav");
        assert!(engine.speak("hello", &out.to_string_lossy()).is_err());
        assert!(engine.speak("hello", &out.to_string_lossy()).is_err());
    }

    #[test]
    fn sidecar_hung_request_times_out() {
        let never = r#"
import sys, json, time
for line in sys.stdin:
    json.loads(line)
    time.sleep(600)
"#;
        let (mut engine, dir) = sidecar_fixture("hang", never);
        engine.timeout = Duration::from_secs(1);
        let out = dir.join("out.wav");
        let t0 = Instant::now();
        let err = engine.speak("hello", &out.to_string_lossy()).unwrap_err();
        assert!(t0.elapsed() < Duration::from_secs(5));
        assert!(err.to_string().contains("did not finish"), "got: {err}");
    }

    struct FakeEngine {
        persian: bool,
        calls: AtomicUsize,
    }
    impl TtsEngine for FakeEngine {
        fn speak(&self, _text: &str, out_path: &str) -> anyhow::Result<u64> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            std::fs::write(out_path, if self.persian { b"fa" } else { b"en" })?;
            Ok(1)
        }
    }

    #[test]
    fn router_picks_persian_by_script() {
        let en = std::sync::Arc::new(FakeEngine { persian: false, calls: AtomicUsize::new(0) });
        let fa = std::sync::Arc::new(FakeEngine { persian: true, calls: AtomicUsize::new(0) });
        let router = TtsRouter::new(en.clone(), fa.clone());
        let dir = tmpdir("router");
        let out = dir.join("a.wav");
        router.speak("Hello world", &out.to_string_lossy()).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"en");
        router.speak("سلام دنیا", &out.to_string_lossy()).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"fa");
        assert_eq!(en.calls.load(Ordering::Relaxed), 1);
        assert_eq!(fa.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn normalizes_placeholder_riff_sizes() {
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&u32::MAX.to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&[0u8; 16]);
        w.extend_from_slice(b"data");
        w.extend_from_slice(&u32::MAX.to_le_bytes());
        w.extend_from_slice(&[1u8, 2, 3, 4]);
        normalize_wav_sizes(&mut w);
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()), 40);
        let data = w.windows(4).position(|x| x == b"data").unwrap();
        assert_eq!(
            u32::from_le_bytes(w[data + 4..data + 8].try_into().unwrap()),
            4
        );
    }

    #[test]
    fn is_persian_ignores_a_few_latin_terms() {
        assert!(is_persian("امروز چه کاری باید انجام دهم؟"));
        assert!(is_persian("فایل README را باز کن"));
        assert!(!is_persian("open the README file"));
    }

    #[test]
    #[ignore = "real engines: Kokoros + Cilla model must be installed"]
    fn real_tts_router_smoke() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cilla = CillaEngine::new(
            root.join("app/sidecars/tts-cilla/speak_cilla.py")
                .to_string_lossy()
                .into(),
            "prompts/voice1.wav",
        );
        let kokoro = KokoroHttpEngine::new(18093);
        let router = TtsRouter::new(std::sync::Arc::new(kokoro), std::sync::Arc::new(cilla));
        router.warm().expect("warm both engines");
        let dir = tmpdir("real");
        let en = dir.join("en.wav");
        router
            .speak("Hello, this is Hinata.", &en.to_string_lossy())
            .expect("english tts");
        assert!(std::fs::metadata(&en).unwrap().len() > 1000);
        let fa = dir.join("fa.wav");
        router
            .speak("سلام، این یک آزمایش است.", &fa.to_string_lossy())
            .expect("persian tts");
        assert!(std::fs::metadata(&fa).unwrap().len() > 1000);
    }
}
