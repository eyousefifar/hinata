# ADR-016 — Active assistant: hotkey/PTT, no wake word, no proactive speech

Date: 2026-12-13. Status: accepted (design).

## Context

The user wants an assistant that reacts on the computer, helps with focus and
tasks, and “knows my tasks” — but explicitly **not proactive**. Wake word,
always-on listening, and unsolicited coaching were considered before (ADR-009)
and the wake-word implementation was reverted. Always-on mic also costs CPU,
battery, privacy, and trust.

## Decision

1. **Invocation is explicit:** a global hotkey (default `Cmd+Shift+Space` on
   macOS, `Ctrl+Alt+Space` on Linux) and an in-app push-to-talk control. No
   wake word; no VAD-triggered capture while idle.
2. **Two interaction shapes:** hold-to-talk for quick commands; a toggle for
   longer dictation. Barge-in by the same hotkey/Esc.
3. **The assistant may speak only:**
   - in response to an explicit request;
   - when a **user-set** alarm or focus timer expires.
   It never starts a conversation, suggests tasks, or comments on activity on
   its own.
4. **No automatic morning brief.** “What’s today?” is on demand.
5. **Focus sessions are user-started and user-ended.** A focus timer is an
   explicit schedule, not proactive coaching.
6. **UI:** a compact HUD (partials/answer/phase) plus a day panel and a focus
   strip. The day panel is data, not notification.
7. **Wayland:** global shortcuts may need the XDG portal or compositor
   support; document the limitation and keep in-app PTT as the fallback.

## Why

- Matches the user’s “active, not proactive” requirement.
- Protects privacy and avoids a permanently open microphone.
- Keeps the voice path predictable: every utterance starts with a user action.
- Focus timers are still useful without turning the assistant into a
  notification system.

## Consequences

- The user must invoke it; no hands-free “Hey Hinata”.
- Hotkey support is platform-specific; Wayland is a known caveat.
- The day panel/focus strip do the passive awareness work; voice is for action.
- Any future proactive feature needs a new ADR and an explicit opt-in.
