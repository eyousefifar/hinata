//! Speech-to-text: one warm JSON-line sidecar.
//!
//! Default: Whisper large-v3-turbo via faster-whisper (CUDA, EN+FA).
//! Fallback: tinyasr `en-fa` (CPU, GPL-3.0) with `HINATA_STT=tinyasr`.
//! Both speak the same protocol; the app only sees `SttEngine`.

use crate::wav::with_wav_header;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Serialize, Clone, Debug)]
pub struct TranscribeResult {
    pub text: String,
    pub elapsed_ms: u64,
}

pub trait SttEngine: Send + Sync {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult>;

    /// Raw 16 kHz mono i16 PCM — the hot path. The sidecar reads a path, so
    /// wrap a WAV header and use a temp file; partials/final share this.
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        let wav = with_wav_header(pcm, 16000);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("hinata-pcm-{nanos}.wav"));
        std::fs::write(&path, &wav)?;
        let r = self.transcribe(&path.to_string_lossy());
        let _ = std::fs::remove_file(&path);
        r
    }

    fn warm(&self) -> anyhow::Result<()>;
}

#[derive(Deserialize)]
struct SidecarResponse {
    id: Option<u64>,
    ok: bool,
    #[serde(default)]
    text: String,
    #[serde(default)]
    error: Option<String>,
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

/// One warm sidecar process, one request at a time.
pub struct SidecarStt {
    cli_path: String,
    args: Vec<String>,
    langs: String,
    beam: usize,
    state: Mutex<Option<Proc>>,
}

impl SidecarStt {
    pub fn new(cli_path: String, args: Vec<String>, langs: String, beam: usize) -> Self {
        Self {
            cli_path,
            args,
            langs,
            beam,
            state: Mutex::new(None),
        }
    }

    fn spawn(&self) -> anyhow::Result<Proc> {
        let mut child = Command::new(&self.cli_path)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| anyhow::anyhow!("spawn stt sidecar {}: {e}", self.cli_path))?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
        let stdout = BufReader::new(child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?);
        Ok(Proc { child, stdin, stdout, id: 0 })
    }

    fn request(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        let mut guard = self.state.lock().unwrap();
        let dead = guard
            .as_mut()
            .map(|p| matches!(p.child.try_wait(), Ok(Some(_))))
            .unwrap_or(true);
        if dead {
            *guard = Some(self.spawn()?);
        }
        let p = guard.as_mut().unwrap();
        p.id += 1;
        let id = p.id;
        writeln!(
            p.stdin,
            "{}",
            serde_json::json!({
                "id": id,
                "wav": wav_path,
                "langs": self.langs,
                "beam": self.beam,
            })
        )?;
        p.stdin.flush()?;
        let msg = loop {
            let mut line = String::new();
            p.stdout.read_line(&mut line)?;
            if line.is_empty() {
                *guard = None;
                anyhow::bail!("stt sidecar died");
            }
            match serde_json::from_str::<SidecarResponse>(line.trim()) {
                Ok(m) if m.id == Some(id) => break m,
                _ => continue,
            }
        };
        if !msg.ok {
            anyhow::bail!("stt sidecar error: {}", msg.error.unwrap_or_default());
        }
        Ok(TranscribeResult {
            text: msg.text.trim().to_string(),
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }
}

impl SttEngine for SidecarStt {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        self.request(wav_path)
    }

    fn warm(&self) -> anyhow::Result<()> {
        // 0.5 s of silence: loads the model and proves the sidecar responds.
        let pcm = vec![0u8; 16_000];
        let _ = self.transcribe_pcm(&pcm)?;
        Ok(())
    }
}

impl Drop for SidecarStt {
    fn drop(&mut self) {
        if let Some(mut p) = self.state.lock().unwrap().take() {
            let _ = p.child.kill();
        }
    }
}

/// tinyasr `en-fa` CPU fallback (`HINATA_STT=tinyasr`).
pub struct TinyAsrEngine(SidecarStt);

impl TinyAsrEngine {
    pub fn new(
        cli_path: String,
        model_path: String,
        vad_path: String,
        langs: String,
        beam: usize,
    ) -> Self {
        Self(SidecarStt::new(
            cli_path,
            vec![
                "--model".into(),
                model_path,
                "--vad".into(),
                vad_path,
                "--langs".into(),
                langs.clone(),
                "--beam".into(),
                beam.to_string(),
            ],
            langs,
            beam,
        ))
    }
}

impl SttEngine for TinyAsrEngine {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        self.0.transcribe(wav_path)
    }
    fn warm(&self) -> anyhow::Result<()> {
        self.0.warm()
    }
}

/// Whisper large-v3-turbo GPU sidecar (default).
pub struct WhisperEngine(SidecarStt);

impl WhisperEngine {
    pub fn new(script_path: String, model: String, langs: String, beam: usize) -> Self {
        let py = std::path::Path::new(&script_path)
            .parent()
            .map(|p| p.join(".venv/bin/python"))
            .unwrap_or_else(|| std::path::PathBuf::from("python3"));
        Self(SidecarStt::new(
            py.to_string_lossy().into(),
            vec![script_path, "--serve".into(), "--model".into(), model],
            langs,
            beam,
        ))
    }
}

impl SttEngine for WhisperEngine {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        self.0.transcribe(wav_path)
    }
    fn warm(&self) -> anyhow::Result<()> {
        self.0.warm()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmpdir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hinata-stt-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture(tag: &str, body: &str) -> (SidecarStt, PathBuf) {
        let dir = tmpdir(tag);
        let script = dir.join("stub.py");
        std::fs::write(&script, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        (
            SidecarStt::new(script.to_string_lossy().into(), vec![], "en,fa".into(), 5),
            dir,
        )
    }

    const OK: &str = r#"#!/usr/bin/env python3
import sys, json
for line in sys.stdin:
    req = json.loads(line)
    print(json.dumps({"id": req["id"], "ok": True, "text": "stub transcript", "lang": "en", "ms": 1}), flush=True)
"#;

    #[test]
    fn sidecar_transcribes_and_reuses_the_process() {
        let (engine, _dir) = fixture("ok", OK);
        let a = engine.transcribe_pcm(&[0u8; 3200]).expect("transcribe");
        assert_eq!(a.text, "stub transcript");
        let b = engine.transcribe_pcm(&[0u8; 3200]).expect("transcribe again");
        assert_eq!(b.text, "stub transcript");
    }

    #[test]
    fn sidecar_reports_errors() {
        let err = r#"#!/usr/bin/env python3
import sys, json
for line in sys.stdin:
    req = json.loads(line)
    print(json.dumps({"id": req["id"], "ok": False, "error": "boom"}), flush=True)
"#;
        let (engine, _dir) = fixture("err", err);
        let e = engine.transcribe_pcm(&[0u8; 3200]).unwrap_err();
        assert!(e.to_string().contains("boom"), "got: {e}");
    }

    #[test]
    #[ignore = "real sidecars + models must be installed"]
    fn real_whisper_smoke() {
        let wav = std::env::var("HINATA_ASR_TEST_WAV").expect("set HINATA_ASR_TEST_WAV");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let engine = WhisperEngine::new(
            root.join("app/sidecars/stt-whisper/transcribe_whisper.py")
                .to_string_lossy()
                .into(),
            "large-v3-turbo".into(),
            "en,fa".into(),
            5,
        );
        let r = engine.transcribe(&wav).expect("transcribe");
        assert!(!r.text.trim().is_empty(), "empty transcript");
        eprintln!("whisper: {}ms {:?}", r.elapsed_ms, r.text);
    }
}
