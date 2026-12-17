# ADR-0199 — Media Foundation is loaded when first used, and AAC files say how long their delay is

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #241
- **Architecture:** [Compressed audio codecs](../architecture/platform.md#compressed-audio-codecs)

## Context

[ADR-0198](0198-windows-codecs-go-through-media-foundation-in.md) uses Media Foundation. Two facts
about it needed a design:

- Windows N editions do not have its libraries. A program linked to a missing library does not
  start, so Debussy would not open at all there, though WAV needs none of this.
- Microsoft's AAC encoder writes no packet before the audio's first. An AAC block decodes correctly
  only after the one before it, so the first 1024 frames come back wrong, by as much as the signal
  itself when measured. Nor does the file say how long the audio is, so it ends with up to 1023 frames of silence.

## Decision

- **Loading:** `mfplat.dll` and `mfreadwrite.dll` are loaded from the system folder when a codec is
  first asked for, and the functions used are found by name. A test checks that `debussy.exe` is not
  linked to them. This is part of the `unsafe` scope
  [ADR-0191](0191-windows-apis-use-the-windows-crate-with-unsafe.md) gives Media Foundation.
- **Without it**, only WAV is offered for export, the Export dialog says why, and importing another
  format gives the same message.
- **The file as a stream:** Media Foundation reads and writes through an `IStream` written by hand in
  `sys`, over the open file.
- **AAC delay:** 2112 frames of silence are encoded before the audio, and an `iTunSMPB` comment gives
  that delay, the padding and the exact length. The file's brand is changed from `mp42` to `M4A `.
  AudioToolbox ignored the padding and length in a file branded `mp42`, and reads them in the same file
  branded `M4A `. Decoding drops what the comment, or a single-entry edit list, says to drop. So an
  export comes back with every frame in place, the first and last included.
- **Remembered bit rates:** one the system does not offer becomes the nearest that is, the higher of
  two as near. 256 kbit/s from a Mac becomes 192.
- **Codec tests in CI** fail, instead of skipping, if Media Foundation is missing (the variable `CI`).

## Alternatives considered

- **Delay-loading by the linker:** needs linker arguments in every program that uses the crate, and a
  missing function ends the process.
- **The `windows` crate's `implement` macro** for the stream: needs a direct dependency on
  `windows-core`, so a `Cargo.lock` change, to save some 150 lines.
- **No silence first:** the file plays in place, but an attack in its first 21 ms is damaged.
- **An edit list instead of the comment:** the standard's own way. The comment is what Apple's encoder
  writes and reads, so both systems' files are treated alike.
- **A delay other than 2112 frames:** 1024 would be enough. 2112 is what Apple's encoder has, and what
  players assume of a file that does not say.

## Consequences

- Each Media Foundation function used needs its signature written out in `sys`.
- A player that ignores the comment plays 44 to 48 ms of silence first, as with files from Apple's
  encoder.
- A bare ADTS file cannot name its delay, so importing one keeps it.
