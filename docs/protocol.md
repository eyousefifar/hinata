# hinata protocol v1

A small protocol for a personal AI network. Inspired by LocalSend's discovery
(UDP announce + fingerprint), extended with an authenticated streaming layer.
Transport is standard; the protocol is only the event schema and rules.

Two audiences:
- **Native peers** (Mac app, hinata-server): full protocol.
- **Browser peer** (iPhone PWA): cannot do UDP. It connects straight to the
  Mac's HTTPS origin (URL via QR or bookmark). Everything else is identical.

## Layer A — Discovery (native peers)

UDP multicast announce, LocalSend-style. Constants (avoid LocalSend's
224.0.0.167:53317 so both can run side by side):

- Group `239.255.72.42`, port `48765`
- Interval: announce on start, then every 5 s; silent peers expire after 15 s

Announce JSON:

```json
{
  "protocol": "hinata",
  "version": 1,
  "device_id": "stable-random-uuid",
  "device_type": "mac | linux | phone",
  "alias": "Erfan's MacBook",
  "capabilities": ["stt", "tts", "agent", "memory", "llm"],
  "fingerprint": "sha256-of-TLS-cert-DER (hex)",
  "wss": "wss://192.168.254.5:8443/ws"
}
```

Fallback (multicast blocked): HTTP `POST /api/hinata/v1/register` to each
address of the /24, port 48765, same JSON, expect 200 with peer's announce.
Self-detection: matching fingerprint is ignored.

Rule: **discovery only fills the address book.** Connecting requires the peer
to be in the paired-devices registry.

## Layer B — Pairing and trust

- Every device has a self-signed cert (ECDSA P-256) from the shared mkcert CA.
- Pairing: the new device shows a 6-digit PIN; the peer enters it. Server
  verifies PIN, stores `{device_id, fingerprint, alias, granted capabilities}`.
- After pairing, TLS cert pinning by fingerprint; mismatch = refuse + alert.
- Revocation: delete registry entry; announce from unknown device is ignored.
- Transport: HTTPS/WSS only; tokens are random 256-bit, stored in Keychain
  (Mac) / localStorage (browser, acceptable on personal device) / file 0600
  (server).

## Layer C — Streaming events (WSS)

One WebSocket, path `/ws`, subprotocol `hinata.v1`. JSON text frames for
events, binary frames for audio.

Binary audio frame (12-byte header, little-endian):
`u8 kind (0=pcm16 in, 1=pcm16 out, 2=opus), u8 flags, u32 seq, u32 session_id, u16 payload_len` then payload. PCM 16 kHz mono in, 24 kHz mono out (Kokoro).

Event catalog (additive changes only in v1.x):

| Type | Dir | Meaning |
|---|---|---|
| `hello` | c→s | after connect: `{device_id, token, resume_token?}` |
| `welcome` | s→c | `{session_id, device_caps, server_time}` |
| `ptt.start` / `ptt.stop` | c→s | push-to-talk window markers |
| `transcript.partial` / `transcript.final` | s→c | STT results |
| `chat.send` | c→s | typed text (Mac panel / fallback input) |
| `response.delta` | s→c | streamed text token |
| `response.done` | s→c | `{message_id, finish_reason}` |
| `audio.begin` / `audio.end` | s→c | TTS stream bounds |
| `barrier` | c→s | barge-in: stop TTS playback + cancel generation |
| `task.create` | c→s | `{text, project_dir?, approval: "auto"\|"gate"}` |
| `task.event` | s→c | omp stream lines (thinking/tool/result), `{task_id, kind, data}` |
| `task.status` | s→c | `{task_id, state: queued\|running\|done\|failed\|waiting_approval}` |
| `task.cancel` | c→s | kills omp subprocess |
| `approval.request` | s→c | `{task_id, action, risk}` — UI card |
| `approval.respond` | c→s | `{task_id, decision: allow\|deny}` |
| `memory.write` / `memory.search` | c→s | explicit memory ops (server may auto-write) |
| `error` | s→c | `{code, message, fatal?}` |

## Reconnection and resume

- Server issues `resume_token` per session. On reconnect, `hello` with token
  replays missed events (server keeps last 500 events / 10 MB per session).
- Audio uses `seq` for gap detection; on gap, client requests `audio.resync`
  (server resends from `seq`).
- Backoff: 0.5 s ×2 up to 30 s, reset on success.

## Versioning

- `version` is an integer. v1.x adds event types only; unknown types are
  ignored (forward compatible). Renames/removals = v2, new subprotocol.
