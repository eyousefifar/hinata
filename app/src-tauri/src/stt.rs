//! Speech-to-text: the engine trait (architecture.md rule 4) and the two
//! engines — spawn-per-utterance parakeet.cpp CLI (bootstrap) and the warm
//! parakeet-server with its claim/ready/wait supervisor.

use crate::http::http_blocking;
use crate::wav::with_wav_header;
use serde::Serialize;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Serialize, Clone, Debug)]
pub struct TranscribeResult {
    pub text: String,
    pub elapsed_ms: u64,
}


/// Speech-to-text engines behind one trait (architecture.md rule 4).
pub trait SttEngine: Send + Sync {
    /// Transcribe a complete WAV file.
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult>;
    /// Transcribe raw 16 kHz mono i16 PCM — the hot path (live partials and
    /// the final utterance both send bytes, never files). Default wraps a
    /// WAV header and goes via a temp file; the warm server overrides with
    /// an in-memory round trip.
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        let wav = with_wav_header(pcm, 16000);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("hinata-pcm-{nanos}.wav"));
        std::fs::write(&path, &wav)?;
        let r = self.transcribe(&path.to_string_lossy());
        let _ = std::fs::remove_file(&path);
        r
    }
}

/// Batch transcribe via the parakeet.cpp CLI (subcommand form, see STATE.md).
pub struct ParakeetEngine {
    pub cli_path: String,
    pub model_path: String,
}

impl SttEngine for ParakeetEngine {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        let out = Command::new(&self.cli_path)
            .args(["transcribe", "--model", &self.model_path, "--input", wav_path])
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || text.is_empty() {
            anyhow::bail!(
                "parakeet failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(TranscribeResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }
}


// ---- warm server STT (parakeet-server, loopback) --------------------------

/// Newtype so an `Arc<ServerStt>` can sit behind the `Arc<dyn SttEngine>`
/// the app state holds — one instance serves both warmup and requests.
pub struct ServerSttHandle(pub std::sync::Arc<ServerStt>);

impl SttEngine for ServerSttHandle {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        self.0.transcribe(wav_path)
    }
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        self.0.transcribe_pcm(pcm)
    }
}

/// Talks to a locally-spawned `parakeet-server` (OpenAI transcription API).
/// The model stays resident, so per-turn cost is one HTTP round trip —
/// no process spawn + model load. Also enables live partials: the UI can
/// post the growing buffer while the user is still speaking.
///
/// The spawn + health wait runs OUTSIDE the state lock: the old code held
/// the mutex across up to 15 s of cold start, serializing every partial
/// and final behind it. Concurrent callers either get the healthy server
/// or wait (bounded) on the single in-flight start.
pub struct ServerStt {
    pub port: u16,
    pub cli_path: String,
    pub model_path: String,
    state: Mutex<SttSupervisor>,
}

struct SttSupervisor {
    child: Option<Child>,
    /// The server answered /health (it binds only after the model is
    /// resident, so this means "ready to transcribe").
    ready: bool,
    /// One thread owns the current spawn+health wait; others wait on it.
    starting: bool,
}

/// Cold start = process spawn + 1.1B model load, measured ~5–15 s; past
/// this the spawn is treated as failed and killed.
const STT_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

enum StartClaim {
    Ready,
    /// This thread owns the cold start (runs outside any lock).
    Claimed,
    /// Another thread is starting the server; wait for its outcome.
    Waiting,
}

impl ServerStt {
    fn claim(&self) -> StartClaim {
        let mut s = self.state.lock().unwrap();
        if s.ready && s.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            return StartClaim::Ready;
        }
        if s.starting {
            return StartClaim::Waiting;
        }
        s.starting = true;
        s.ready = false;
        if let Some(mut c) = s.child.take() {
            let _ = c.kill();
        }
        StartClaim::Claimed
    }

    fn ensure_running(&self) -> anyhow::Result<()> {
        match self.claim() {
            StartClaim::Ready => Ok(()),
            StartClaim::Claimed => {
                let outcome = self.spawn_and_wait();
                let mut s = self.state.lock().unwrap();
                s.starting = false;
                match outcome {
                    Ok(child) => {
                        s.child = Some(child);
                        s.ready = true;
                        Ok(())
                    }
                    Err(e) => {
                        s.ready = false;
                        Err(e)
                    }
                }
            }
            StartClaim::Waiting => {
                let deadline = Instant::now() + STT_START_TIMEOUT;
                loop {
                    {
                        let s = self.state.lock().unwrap();
                        if s.ready {
                            return Ok(());
                        }
                        if !s.starting {
                            anyhow::bail!("parakeet-server failed to start (another thread's attempt)");
                        }
                    }
                    if Instant::now() > deadline {
                        anyhow::bail!("parakeet-server start timed out");
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
    }

    /// Spawn the server and poll /health until it responds. Runs with no
    /// lock held; the caller installs the result under the lock.
    fn spawn_and_wait(&self) -> anyhow::Result<Child> {
        let mut child = Command::new(&self.cli_path)
            .args([
                "--model", &self.model_path,
                "--host", "127.0.0.1",
                "--port", &self.port.to_string(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?;
        let deadline = Instant::now() + STT_START_TIMEOUT;
        loop {
            if matches!(child.try_wait(), Ok(Some(_))) {
                anyhow::bail!("parakeet-server exited during startup");
            }
            if get_healthy(self.port) {
                return Ok(child);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                anyhow::bail!(
                    "parakeet-server not healthy on {} within {}s",
                    self.port,
                    STT_START_TIMEOUT.as_secs()
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }

    /// Post a complete WAV. Takes the buffer by value: callers already own
    /// it (file read or header wrap), and the multipart part needs owned
    /// bytes — passing `&[u8]` would add a full-buffer copy per call.
    fn post_wav(&self, wav: Vec<u8>) -> anyhow::Result<String> {
        let file = reqwest::blocking::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")?;
        let form = reqwest::blocking::multipart::Form::new()
            .text("response_format", "text")
            .part("file", file);
        let text = http_blocking()
            .post(format!(
                "http://127.0.0.1:{}/v1/audio/transcriptions",
                self.port
            ))
            .timeout(std::time::Duration::from_secs(30))
            .multipart(form)
            .send()?
            .error_for_status()?
            .text()?;
        Ok(text.trim().to_string())
    }
}

impl ServerStt {
    pub fn new(port: u16, cli_path: String, model_path: String) -> Self {
        Self {
            port,
            cli_path,
            model_path,
            state: Mutex::new(SttSupervisor { child: None, ready: false, starting: false }),
        }
    }

    /// Spawn the server and wait for its model to be ready.
    pub fn warm(&self) -> anyhow::Result<()> {
        self.ensure_running()
    }
}

impl SttEngine for ServerStt {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        let wav = std::fs::read(wav_path)?;
        self.ensure_running()?;
        let text = self.post_wav(wav)?;
        Ok(TranscribeResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }

    /// Raw PCM in, header wrapped in memory, one loopback POST — no temp
    /// file, no disk IO on the partial or final path.
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        self.ensure_running()?;
        let wav = with_wav_header(pcm, 16000);
        let text = self.post_wav(wav)?;
        Ok(TranscribeResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }
}

impl Drop for ServerStt {
    fn drop(&mut self) {
        if let Some(mut c) = self.state.lock().unwrap().child.take() {
            let _ = c.kill();
        }
    }
}

/// GET /health. The server binds its port only AFTER the model is resident
/// (parakeet-server main.cpp: Model::load precedes svr.listen), so a 200
/// means ready to transcribe — a bare TCP connect also worked but only by
/// accident of that ordering; this matches what the code claims.
fn get_healthy(port: u16) -> bool {
    http_blocking()
        .get(format!("http://127.0.0.1:{port}/health"))
        .timeout(std::time::Duration::from_millis(500))
        .send()
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}


#[cfg(test)]
mod sidecar_tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// A free loopback port (bind-and-release; a rare collision just means
    /// the stub fails to bind and the test fails loudly).
    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn tmpdir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hinata-sidecar-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stub parakeet-server: answers GET /health and POST transcriptions.
    /// Writes `<model>.started` so tests can count spawns.
    fn parakeet_fixture(tag: &str) -> (ServerStt, PathBuf) {
        let dir = tmpdir(tag);
        let script = dir.join("parakeet_stub.py");
        std::fs::write(
            &script,
            r#"#!/usr/bin/env python3
import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
args = sys.argv[1:]
port = int(args[args.index("--port") + 1])
model = args[args.index("--model") + 1]
open(model + ".started", "w").write("1")
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/health":
            body = b'{"status":"ok"}'
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        self.rfile.read(n)
        body = b"stub transcript"
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a):
        pass
HTTPServer(("127.0.0.1", port), H).serve_forever()
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let model = dir.join("stub-model.gguf");
        std::fs::write(&model, b"stub").unwrap();
        (
            ServerStt::new(
                free_port(),
                script.to_string_lossy().into(),
                model.to_string_lossy().into(),
            ),
            dir,
        )
    }

    fn started_spawns(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".started"))
            .count()
    }

    #[test]
    fn parakeet_spawns_once_and_transcribes() {
        let (stt, dir) = parakeet_fixture("single");
        let r = stt.transcribe_pcm(&[0u8; 1600]).expect("transcribe");
        assert_eq!(r.text, "stub transcript");
        // Second turn: fast path, no new spawn.
        stt.transcribe_pcm(&[0u8; 1600]).unwrap();
        assert_eq!(started_spawns(&dir), 1, "a live server must not respawn");
    }

    #[test]
    fn parakeet_concurrent_callers_spawn_one_server() {
        let (stt, dir) = parakeet_fixture("concurrent");
        let dir = std::sync::Arc::new(dir);
        let stt = std::sync::Arc::new(stt);
        let mut handles = Vec::new();
        for _ in 0..4 {
            let stt = stt.clone();
            handles.push(std::thread::spawn(move || {
                stt.transcribe_pcm(&[0u8; 1600]).expect("transcribe");
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(started_spawns(&dir), 1, "exactly one cold start");
    }
}
