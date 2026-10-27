# ADR-002 — Transport: LAN-only, mkcert self-signed, single origin on Mac

Date: 2026-10-24. Status: accepted (user decision).

## Context

iOS Safari requires HTTPS for the microphone, and an HTTPS page cannot call
`ws://` (mixed content). The Mac must present a validly-trusted TLS endpoint.

## Options considered

| Option | Verdict |
|---|---|
| Tailscale Funnel | best for away-from-home; adds a third-party app + account |
| Cloudflare tunnel + domain | solid, but requires owning a domain |
| **mkcert self-signed, LAN-only** | chosen: no accounts, no domain, home Wi-Fi only |

## Decision

- mkcert local CA on the Mac; cert for `hinata.local` + LAN IP.
- iPhone installs the CA profile once (guided flow in iphone-pwa.md).
- The Mac is the single HTTPS origin (PWA + WSS on 8443). sixpath's server
  API is reached by the Mac app, not by browsers, so it can stay LAN-plain
  TLS with the same CA and cert-pinning (no browser involved).

## Consequences

- Voice works on home Wi-Fi only in v1. Away-from-home = explicitly out of
  scope; revisit via Tailscale later (additive, no redesign).
- CA + cert live on the Mac; reissue yearly (mkcert default validity ~2 yrs).
- Profile install is a one-time ~2-minute manual step per iPhone.
