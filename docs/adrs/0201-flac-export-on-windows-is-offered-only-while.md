# ADR-0201 — FLAC export on Windows is offered only while Microsoft's encoder passes the round-trip tests

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #241
- **Architecture:** [Compressed audio codecs](../architecture/platform.md#compressed-audio-codecs)

## Context

[ADR-0198](0198-windows-codecs-go-through-media-foundation-in.md) uses Windows' codecs for FLAC.
Microsoft documents its FLAC decoder but not its FLAC encoder, so what the encoder does can only be
tested.

## Decision

FLAC export is offered on Windows while the encoder passes the round-trip tests. If it fails them, FLAC
export is hidden on Windows and an issue is filed. No crate is added for it.

## Alternatives considered

- **A FLAC encoder crate, or one built in-house:** a dependency or a sizeable project for what Windows
  already has.
- **No FLAC export on Windows:** loses a lossless format that works.

## Consequences

- The encoder passed on Windows Server 2025, the only version tested: 16 and 24 bits, mono and stereo,
  at 22.05, 44.1, 48, 88.2, 96 and 192 kHz, within one quantisation step and with the exact length. So FLAC
  export is offered.
- Windows 10 22H2 and Windows 11 are not covered by CI and need a check on a PC.
