//! Fake engines (testing.md): deterministic stand-ins so pipeline and
//! turn-composition tests never touch the GPU, the network or a sidecar.
//! Gated to test builds — the real engines live behind the same traits.

use crate::chat::{speakable, ChatEngine, ChatEvent, ChatMessage};
use crate::stt::{SttEngine, TranscribeResult};
use crate::tts::TtsEngine;

pub(crate) struct FakeStt {
    pub(crate) text: String,
}

impl SttEngine for FakeStt {
    fn transcribe(&self, _wav_path: &str) -> anyhow::Result<TranscribeResult> {
        Ok(TranscribeResult { text: self.text.clone(), elapsed_ms: 1 })
    }
    fn warm(&self) -> anyhow::Result<()> {
        Ok(())
    }
}

pub(crate) struct FakeTts {
    pub(crate) synth_ms: u64,
}

impl TtsEngine for FakeTts {
    fn speak(&self, _text: &str, out_path: &str) -> anyhow::Result<u64> {
        std::fs::write(out_path, b"RIFFfake")?;
        Ok(self.synth_ms)
    }
}

/// Streams one reply as a single delta + sentence + Done — the minimum
/// event sequence a real turn produces.
pub(crate) struct FakeChat {
    pub(crate) reply: String,
    pub(crate) first_token_ms: u64,
}

impl ChatEngine for FakeChat {
    fn stream(
        &self,
        _history: &[ChatMessage],
        _user_text: &str,
        mut on_event: Box<dyn FnMut(ChatEvent) + Send>,
    ) -> anyhow::Result<()> {
        on_event(ChatEvent::Delta { text: self.reply.clone() });
        on_event(ChatEvent::Sentence { text: speakable(&self.reply) });
        on_event(ChatEvent::Done {
            elapsed_ms: 2,
            first_token_ms: self.first_token_ms,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice loop's event contract, over fakes: Delta → Sentence →
    /// Done, and the fake TTS writes a file the caller can read back.
    #[test]
    fn fake_engines_satisfy_the_engine_contracts() {
        let chat = FakeChat { reply: "Hello there.".into(), first_token_ms: 7 };
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = events.clone();
        chat.stream(&[], "hi", Box::new(move |ev| sink.lock().unwrap().push(ev)))
            .unwrap();
        let events = events.lock().unwrap().clone();
        assert!(matches!(events[0], ChatEvent::Delta { .. }));
        assert!(matches!(&events[1], ChatEvent::Sentence { text } if text == "Hello there."));
        assert!(matches!(events[2], ChatEvent::Done { first_token_ms: 7, .. }));

        let stt = FakeStt { text: "stub".into() };
        assert_eq!(stt.transcribe("unused.wav").unwrap().text, "stub");

        let out = std::env::temp_dir().join("hinata-fake-tts.wav");
        TtsEngine::speak(&FakeTts { synth_ms: 3 }, "hey", &out.to_string_lossy()).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"RIFFfake");
        let _ = std::fs::remove_file(&out);
    }
}
