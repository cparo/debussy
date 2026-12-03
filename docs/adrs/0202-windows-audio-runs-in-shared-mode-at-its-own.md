# ADR-0202 — Windows audio runs in shared mode at its own period and Windows converts playback rates

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #239
- **Architecture:** [Windows audio output](../architecture/platform.md#windows-audio-output)

## Context

In WASAPI's shared mode, Windows mixes every program's sound at one rate per device, in one period:
10 ms on nearly every device, which is 480 frames at 48 kHz. `cpal` 0.18.2 always uses shared mode and
the default period, whatever buffer it is asked for. ADR-0007 sets a default of 128 frames. `cpal`
also lists 8 to 384 kHz for every output, as Windows resamples what does not match. Both were put to
the developer.

## Decision

- **Period:** the shared-mode period is accepted for now. The period at the project's rate is listed
  as a device's only buffer size, asked for when a stream is opened, and reported by the stream. A
  range of sizes is never listed: asking for 128 frames would still give a callback per period,
  with live MIDI bunched into it and a ring too small for recording. ADR-0007's default stands where
  the device allows it.
- **Playback at another rate:** Windows converts it, and the app says so.
- **Recording at another rate:** refused, with both rates and where in Windows to change the
  setting. #240 builds recording; until then no inputs are offered.

## Alternatives considered

- **Exclusive mode:** shorter periods and no conversion, but no other program can play sound, and
  `cpal` does not offer it.
- **Low-latency shared mode (`IAudioClient3`):** not in `cpal` 0.18.2. It is #255.
- **Refusing to play at another rate, as on macOS:** there Debussy changes the device's rate. On
  Windows only the user can, so a 44.1 kHz project would be silent on most PCs.
- **Converting with Debussy's own resampler:** WASAPI runs the device at one rate anyway, and Windows'
  converter is good enough to listen through. Exports do not pass through it.

## Consequences

- Playing an instrument live waits up to a period, and then for what the WASAPI buffer holds, about
  two periods. A PC has yet to give the real figures.
- At 176.4 and 192 kHz a period is longer than the engine's largest block of 1024 frames, so the
  engine runs twice in it. The app does not create projects at those rates.
- Monitoring through the software (#240) will be later than on macOS. Direct monitoring on the
  interface is the answer until #255.
