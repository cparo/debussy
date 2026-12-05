# ADR-0208 — Recorded input is kept in line by counting frames and device timestamps

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #240
- **Architecture:** [Windows audio input](../architecture/platform.md#windows-audio-input)

## Context

On Windows a duplex stream is a WASAPI input stream and an output stream, as on macOS (ADR-0052). But
their callbacks run on two threads that start when they please, with periods that need not match, and the
first output callback asks for the whole buffer. The ring of ADR-0052 reports as latency what is waiting
in it, which depends on when it is asked. And a take is placed by the latency read once, when recording
starts ([ADR-0022](0022-the-engine-compensates-recording-and-effect.md)), so whatever either stream
misses afterwards would shift the rest of the take.

## Decision

`audio_buffers::capture_ring` wraps `SampleRing` in a writer, for the input's thread, and a reader, for the
output's.

- **Latency** is the output callback's time minus the capture time of the first frame it takes. That
  capture time is worked out from the device's timestamp of the latest packet and the count of frames since.
  It is never taken from when the input callback ran. The input and output latencies of one callback are
  published as one atomic value.
- **Where to read** is chosen once: when the ring has what the callback wants and one packet more, the
  oldest frames beyond that are dropped. The spare packet absorbs callbacks that come late.
- **After that, frames are counted, and the place does not change:**

  | What happens | What is done |
  |---|---|
  | Input is late | Silence is read, and the late frames are discarded when they come |
  | The device lost input | The writer adds as much silence, measured from its packets' timestamps |
  | The ring is full | The writer adds as much silence later |
  | The output ran dry | The reader discards as much input, measured from the playback times |

- **A gap is measured** only after the device reports one, or when the output has less than a block
  left, and only if it is at least half a packet or block. No timestamp is averaged, smoothed or
  otherwise corrected.
- **The place is chosen again** when a tenth of the last second was read short although input kept
  coming, with a packet more to spare, or when far more waits than at first. Without this, streams whose
  clocks differ would end in silence for good.
- The ring holds 8 packets and 8 blocks. Its size does not affect latency.
- The code is in `audio_buffers`, though only Windows uses it: it names no system type, its tests run on
  both systems, and the real-time guard is there. This adds to what
  [ADR-0189](0189-windows-code-lives-in-a-windows-platform-crate.md) puts there; `SampleRing` is still
  all that the platform crates share.

**Patents:** see the [research note](../research/input-output-alignment-patents.md). No granted patent it
treats as in force reads on the design. Its statuses were read by an agent under Chris Paro's rule, and
no person has checked them. It marks as Unclear nine published applications that were never granted, and
one of the family members is pending. Both are for Chris Paro to confirm. The note's "As built" section
describes the gap handling above, which the note's design did not spell out. Two later checks by other
agents found that no granted patent they read, eight of them new, reads on the code. The pending
CN116458136A is clearly avoided only by never smoothing a timestamp.

## Alternatives considered

- **ADR-0052's ring as it is:** after one late packet the rest of the take is late by its length.
- **Moving the place whenever the timestamps disagree:** the timestamps' own error would be heard as
  clicks, and it amounts to drift correction, which ADR-0036 leaves out.
- **Reading with no spare packet:** one period, about 10 ms, less delay when monitoring, but a packet that
  comes a little late would be a dropout in the take.
- **A ring addressed by frame number, where each frame has its place:** simpler, but it would not be the
  shared `SampleRing`.

## Consequences

- Monitoring through the software is later by the spare packet. With 10 ms periods the simulated round
  trip is about 41 ms. A PC has yet to give the real figure. Direct monitoring on the interface avoids it.
- If the place is chosen again during a take, the rest of it can be off by up to about 45 ms. A pair on
  one clock should never need that.
- Alignment is as good as the timestamps a driver gives (ADR-0022).
- The ring and its gaps are tested only in simulation until a loopback cable on a PC confirms them.
