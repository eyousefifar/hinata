# Voice fixtures

Do not commit large audio. Keep clips short (3–15 s, 16 kHz mono) and only if
licensed for this repo.

## ASR

- `asr/en/01.wav` … `asr/en/20.wav` + `asr/en/01.txt` … `20.txt`
- `asr/fa/01.wav` … `asr/fa/20.wav` + `asr/fa/01.txt` … `20.txt`
- Metadata (`asr/metadata.csv`): file, language, speaker, condition
  (quiet/noisy), duration, text.

Content should cover: day/task/focus commands, names, numbers, dates,
code-switching terms, short and long utterances.

## TTS

- `tts/en.txt`: 20 English sentences.
- `tts/fa.txt`: 20 Persian sentences.
- `tts/mixed.txt`: 10 FA+EN sentences.
- Include names, numbers, dates, ezafe, technical terms, long noun phrases.
- Generated WAVs go under `tts/out/<engine>/` and are git-ignored.

## Scoring

Use the same normalization for every engine: ZWNJ → space, punctuation
removed, Arabic forms folded, numbers spelled out. For TTS, score synthesized
WAVs with a strong ASR (Whisper large-v3 or Nemotron) and blind listening.
