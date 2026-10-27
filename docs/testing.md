# Testing

Goal: every stage lands with green tests on both macOS and Linux. The voice
loop is tested with fake engines first, real engines in e2e.

## Principles

1. Engines (`SttEngine`, `TtsEngine`, `LlmEngine`, `AgentRunner`,
   `MemoryStore`) are traits/interfaces. Every test that doesn't say "real"
   uses fakes.
2. The protocol is a Rust core + TS mirror; conformance tests run against
   both and must agree.
3. Latency budgets from architecture.md are asserted in e2e, not eyeballed.

## Layers

| Layer | Tool | Scope |
|---|---|---|
| Unit | `cargo test` (Rust: protocol, frame codec, registry) / `vitest` (server, web) | pure logic |
| Integration | `cargo test` + `vitest` | server + fake engines over real WSS; discovery announce/listen on loopback; pairing flow with two in-process peers |
| E2E mac | script in `e2e/` | real engines on Mac: synthetic WAV → parakeet → local Ollama (sixpath) → Kokoro → PCM out; asserts transcript match + non-silent audio + latency percentiles (p50 ≤ 2.5 s) over 20 runs |
| E2E server | `vitest` e2e + ssh | on sixpath: task.create → omp real run in sandbox dir → events → approval gate deny/allow paths |
| E2E PWA | Playwright | desktop Chrome stand-in: push-to-talk button → mocked WSS → UI states; audio path asserted at the buffer level |
| Manual | checklist | real iPhone matrix below |

## Manual iPhone matrix (Stage 4 exit)

- [ ] First visit: profile install steps complete on iOS current stable
- [ ] Mic permission prompt appears on first PTT press
- [ ] Full round trip: hold, speak, release → reply audible on phone
- [ ] Barge-in during reply silences ≤ ~200 ms
- [ ] Home-screen launch (installed PWA) behaves like Safari
- [ ] Lock during reply → session pauses; unlock resumes with resume token
- [ ] Sixpath offline → clear error, no hang
- [ ] Mac asleep → clear error page

## CI (Stage 5)

GitHub Actions matrix `macos-14` + `ubuntu-latest`: unit + integration +
protocol conformance + PWA (Playwright headless). Real-engine e2e stays a
local script (needs Metal + the GPU box); a weekly scheduled run executes it
on the Mac via a self-hosted runner if desired (optional).

## Fixtures

- `e2e/fixtures/*.wav`: 10 synthetic/recorded English utterances incl.
  numbers, code terms, and "hello hinata".
- Fake engines live in `server/src/fakes/` and Rust `tests/fakes/`; shared
  canned transcripts keep mac e2e and server integration aligned.
