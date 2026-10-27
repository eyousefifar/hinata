# iPhone PWA

Web app, not native. Safari's web APIs cover everything v1 needs, and a PWA
skips App Store friction. Hosted by the Mac itself (single origin with the
WSS endpoint), reachable on the home Wi-Fi.

## Hard iOS constraints (design around them)

1. `getUserMedia` requires HTTPS with a trusted cert + a user gesture.
2. An HTTPS page cannot open `ws://` (mixed content) → WSS to the same
   origin, hence single-origin hosting from the Mac.
3. No background execution: Safari suspends JS + sockets when backgrounded.
   Voice sessions are foreground; lock screen = session pause. Accepted
   (mirrors the source doc's caveat).
4. `MediaRecorder` codec support is inconsistent → v1 streams raw PCM16
   frames from an AudioWorklet (LAN makes this free).
5. Audio playback needs a gesture too; the push-to-talk press is the gesture.
6. Screen Wake Lock API keeps the session alive while talking (Safari 16.4+).

## Trust setup (one-time, ~2 minutes)

1. Mac: `brew install mkcert`, `mkcert -install` (local CA created).
2. Issue cert for the Mac: `mkcert hinata.local 192.168.254.x` — CN covers
   the mDNS name `hinata.local` (macOS announces it via Bonjour) and the LAN IP.
3. iPhone: open `https://hinata.local:8443/ca` (served by the Mac app) →
   download profile → Settings → Install.
4. Settings → General → About → Certificate Trust Settings → enable the
   hinata CA root. (iOS requires this second toggle; the install guide page
   links both steps with screenshots.)
5. Connect: Mac shows a QR with `https://hinata.local:8443/?pin=XXXXXX`;
   scanning pairs the device (PIN flow in protocol.md) and opens the PWA.
   Add to Home Screen for app-like launch.

## PWA feature map

| Feature | Implementation |
|---|---|
| Push-to-talk | big hold-button (thumb zone); touchstart/touchend; button only in v1 |
| Capture | AudioWorklet → Float32 → int16 PCM frames → WSS binary |
| Playback | WebAudio: queue 24 kHz PCM buffers; drop queue on `barrier` |
| Transcript UI | partial transcript line, final becomes the message bubble |
| Response | streamed text delta into bubble; audio starts when frames arrive |
| Tasks | task list view: status chips, streaming omp event lines |
| Approvals | modal card on `approval.request`: Allow / Deny |
| Settings | device name, TTS voice, hands-free toggle (when it exists) |
| Offline | minimal: "hinata is asleep — wake the Mac" page |

## Design language

Cupertino across all surfaces: SF Pro stack, iOS-style sheets/toggles,
translucent materials (backdrop-filter), system dark/light. One shared
design-token CSS file used by both the Tauri panel and the PWA so they feel
like one product (docs: keep tokens in `web/src/tokens.css`, imported by
`app/` too).
