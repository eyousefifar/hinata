//! Warm tinyasr sidecar: load the `en-fa` model once, transcribe WAV files
//! from JSON lines. GPL-3.0-or-later (tinyasr).
//!
//!   tinyasr-sidecar --model models/en-fa.tzf.gz --vad models/silero_vad.onnx.gz
//!   {"id":1,"wav":"/tmp/a.wav","langs":"en,fa","beam":4}
//!   {"id":1,"ok":true,"text":"...","lang":"fa","ms":123}

use anyhow::{Context, bail};
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::time::Instant;
use tinyasr::{Files, Models, Transcription};

#[derive(Deserialize)]
struct Request {
    id: Option<u64>,
    wav: String,
    #[serde(default)]
    langs: Option<String>,
    #[serde(default)]
    beam: Option<usize>,
}

fn read_maybe_gz(path: &str) -> anyhow::Result<Vec<u8>> {
    let bytes = fs::read(path).with_context(|| format!("read {path}"))?;
    if path.ends_with(".gz") || bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        GzDecoder::new(bytes.as_slice())
            .read_to_end(&mut out)
            .with_context(|| format!("gunzip {path}"))?;
        Ok(out)
    } else {
        Ok(bytes)
    }
}

fn read_wav(path: &str) -> anyhow::Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).with_context(|| format!("open {path}"))?;
    let spec = reader.spec();
    if spec.channels != 1 {
        bail!("expected mono, got {} channels", spec.channels);
    }
    let samples = match spec.sample_format {
        hound::SampleFormat::Int => {
            if spec.bits_per_sample != 16 {
                bail!("expected 16-bit PCM, got {}", spec.bits_per_sample);
            }
            reader
                .samples::<i16>()
                .map(|s| s.map(|v| v as f32 / 32768.0))
                .collect::<Result<Vec<_>, _>>()?
        }
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()?,
    };
    if spec.sample_rate == 16_000 {
        Ok(samples)
    } else {
        Ok(resample(&samples, spec.sample_rate, 16_000))
    }
}

/// Linear resample; enough for TTS output and non-16k test WAVs.
fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let out_len = ((x.len() as f64) * (to as f64) / (from as f64)).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 * (from as f64) / (to as f64);
        let k = src.floor() as usize;
        let f = (src - k as f64) as f32;
        let a = x.get(k).copied().unwrap_or(0.0);
        let b = x.get(k + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * f);
    }
    out
}

fn join_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && !w.join {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

fn langs_from(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_ascii_lowercase())
        .filter(|x| !x.is_empty() && x != "auto")
        .collect()
}

fn main() -> anyhow::Result<()> {
    let mut model_path = "models/en-fa.tzf.gz".to_string();
    let mut vad_path = "models/silero_vad.onnx.gz".to_string();
    let mut default_langs = "en,fa".to_string();
    let mut default_beam = 4usize;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--model" => model_path = args.next().context("--model value")?,
            "--vad" => vad_path = args.next().context("--vad value")?,
            "--langs" => default_langs = args.next().context("--langs value")?,
            "--beam" => default_beam = args.next().context("--beam value")?.parse()?,
            "--help" | "-h" => {
                println!("tinyasr-sidecar --model <tzf[.gz]> --vad <onnx[.gz]> [--langs en,fa] [--beam 4]");
                return Ok(());
            }
            other => bail!("unknown arg {other}"),
        }
    }

    let asr = read_maybe_gz(&model_path)?;
    let vad = read_maybe_gz(&vad_path)?;
    let mut models = Models::load(Files { asr: &asr, vad: &vad })
        .map_err(|e| anyhow::anyhow!("tinyasr load: {e}"))?;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    models.set_threads(threads.clamp(1, 4));
    eprintln!(
        "[tinyasr] loaded {} (langs {:?}, threads {})",
        Path::new(&model_path).display(),
        models.langs(),
        threads
    );

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let req: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                writeln!(stdout, "{}", serde_json::json!({"id": null, "ok": false, "error": e.to_string()}))?;
                stdout.flush()?;
                continue;
            }
        };
        let langs_raw = req.langs.as_deref().unwrap_or(&default_langs);
        let langs = langs_from(langs_raw);
        let lang_refs: Vec<&str> = langs.iter().map(String::as_str).collect();
        let beam = req.beam.unwrap_or(default_beam).max(1);
        let t0 = Instant::now();
        let result = (|| -> anyhow::Result<(String, String)> {
            let audio = read_wav(&req.wav)?;
            let mut tr = Transcription::new(&models, &audio, &lang_refs, beam);
            let mut text = String::new();
            while let Some(words) = tr.next() {
                let piece = join_words(&words);
                if !piece.is_empty() {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&piece);
                }
            }
            Ok((text.trim().to_string(), tr.lang().to_string()))
        })();
        let response = match result {
            Ok((text, lang)) => serde_json::json!({
                "id": req.id,
                "ok": true,
                "text": text,
                "lang": lang,
                "ms": t0.elapsed().as_millis() as u64,
            }),
            Err(e) => serde_json::json!({
                "id": req.id,
                "ok": false,
                "error": e.to_string(),
                "ms": t0.elapsed().as_millis() as u64,
            }),
        };
        writeln!(stdout, "{response}")?;
        stdout.flush()?;
    }
    Ok(())
}
