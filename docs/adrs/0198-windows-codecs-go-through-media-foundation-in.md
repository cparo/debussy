# ADR-0198 — Windows codecs go through Media Foundation in process, locked down to three formats and Microsoft's decoders

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #241
- **Architecture:** [Compressed audio codecs](../architecture/platform.md#compressed-audio-codecs)

## Context

Windows needs MP3 decoding, and AAC and FLAC encoding and decoding, as macOS has through AudioToolbox
([ADR-0024](0024-compressed-codecs-go-through-audiotoolbox-and-mp3.md),
[ADR-0051](0051-audiotoolbox-codecs-use-objc2-bindings-unsafe.md)). Windows' own codecs are Media
Foundation. Imported files are untrusted, and Media Foundation is more open than AudioToolbox: it
reads many formats, follows URLs, and uses parsers and decoders any installed program has registered.
Its AAC encoder is documented to take only 16-bit samples at 44.1 or 48 kHz, at 96, 128, 160 or 192
kbit/s. This was put to the developer (`flag-risk`, tags `security`, `patent`).

## Decision

- **Codecs:** Media Foundation, from `windows_platform`. No codec crate is added. Microsoft licenses
  the codecs with Windows, which the [patent policy](../architecture/patents.md#patent-policy) allows.
- **Untrusted files** are decoded in Debussy's process, never on the real-time thread. Debussy checks
  the file's signature before Media Foundation sees it. Only MP3, AAC and FLAC are read, only
  Microsoft's decoders are used, and ADR-0051's limits hold.
  [ADR-0200](0200-media-foundation-reads-a-file-debussy-holds-open.md) says how.
- **AAC export** offers 96, 128, 160 and 192 kbit/s, 192 by default. Projects at 88.2 and 96 kHz are
  converted to 44.1 and 48 kHz with the import-quality resampler
  ([ADR-0036](0036-sample-rate-conversion-is-exact-rational-polyphase.md)), then dithered to 16 bits
  ([ADR-0025](0025-wav-is-built-in-house-and-integer-exports-are.md)). macOS keeps 128, 192 and 256.

## Alternatives considered

- **Decoding in a helper process:** contains a flaw in a parser, at the cost of a second program and
  a protocol between them. It was declined for macOS too.
- **Decoder crates for MP3 and FLAC:** memory-safe, but new dependencies for what Windows has, and
  AAC would still need Media Foundation.
- **Media Foundation as it comes:** reads whatever the PC has a codec for, with unknown code on
  unknown formats.
- **Letting Windows convert 88.2 and 96 kHz:** a second resampler of unknown quality, so an export
  would differ from what the resampler's tests promise.

## Consequences

- A flaw in Microsoft's parsers runs in Debussy's process; Windows updates fix it.
- A PC whose codecs were replaced by another vendor's refuses those files instead of using them.
- The highest AAC bit rate is lower than on macOS.
- Microsoft's FLAC encoder is not documented; [ADR-0201](0201-flac-export-on-windows-is-offered-only-while.md) says what follows from that.
