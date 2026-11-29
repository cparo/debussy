# ADR-0177 — The FM synthesizer is six sine operators in 32 fixed algorithms

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-11-29
- **Issue:** —
- **Architecture:** [FM synthesizer](../architecture/instruments.md#fm-synthesizer)

## Context

Debussy had one synthesizer, the subtractive Synthesizer (ADR-0148). A second kind was wanted on
the internal architecture of the Yamaha DX7: six sine operators, 32 algorithms, operator feedback,
rate/level envelopes, keyboard scaling, a pitch envelope and an LFO with modulation
sensitivities. The DX7 hid these behind one data-entry slider and 0–99 steps; Debussy's node
dialog gives every parameter its own control, laid out in rows (ADR-0175). ADR-0176 cleared the
techniques under the patent policy. Parameter names are the keys projects save values by, so
they had to be fixed before the first release.

## Decision

- **Physical units.** Controls take ratios, Hz, dB, seconds, cents and semitones, not 0–99 steps.
- **Clean floating point.** f64 phase, `f32` sine, no emulation of the hardware's log-sine and
  exponent tables, integer phase or DAC.
- **Fixed-time segments.** Each envelope segment is a straight line in dB (semitones for pitch)
  that takes its set time whatever distance it covers (`modulation::RateLevel`).
- **Voice pool reused.** The shared `voices::Pool` is used unchanged: its amplitude envelope
  becomes a 1 ms / 3 ms gate that does not scale the sound, and the sound reports itself sounding
  while a carrier's envelope runs (the ADR-0174 hooks), so freeing, stealing, the steal fade and
  the sustain pedal behave as in the Synthesizer.
- **Names.** Kind id `fm`, shown as **FM Synthesizer**; parameters named `op N …` in groups
  `operator N`, `operator N envelope` and `operator N key scaling`, plus `algorithm`,
  `pitch envelope` and `lfo`, keeping the Synthesizer's `bend range`, `voices` and `gain`.
- **Rows.** The global groups are in row 0 and operator *N* is in row *N*, so the operators read
  as a table.
- **No trademark, no factory patches.** "DX7" appears only in the docs as the reference. One
  original default patch ships.
- **Details chosen during implementation (agent, unratified).** Modulation depth 4π radians and
  feedback π radians at full scale; keyboard level curves reaching full depth 48 semitones from
  the break point, the exponential ones as `(2^(4x) − 1) / 15`; rate scaling doubling every 24
  semitones above middle C at full amount; the LFO delay silent for its first half, then fading
  in; LFO pitch depth ±12 semitones at full depth and sensitivity; fixed-frequency operators
  ignoring the key, bend, pitch envelope and LFO.
- **Scope.** The pitch envelope, the LFO with delay and sensitivities, keyboard level and rate
  scaling, and fixed-frequency operators are in. SysEx import is not (#217).

## Alternatives considered

- **0–99 steps as on the hardware.** Rejected: they mean nothing without the hardware's tables,
  and the dialog has room for units. Importing patches maps them instead (#217).
- **Bit-accurate emulation.** Rejected: it means reproducing the hardware's tables and quirks
  for a difference few would hear.
- **Rates that depend on the distance covered, as on the hardware.** Rejected: a time in seconds
  per segment is what a physical-units control promises. SysEx import maps rates approximately.
- **A pool or voice type of its own.** Rejected: the Synthesizer's pool already has the hooks,
  and one pool keeps stealing and pedal behaviour the same across instruments.
- **Pages or tabs per operator.** Rejected: the row layout shows all six operators at once and
  lines up their columns; the dialog already scrolls.

## Consequences

- About 150 parameters, whose names become permanent keys at the next release. Until then no
  real projects use them, so they can still change without a migration.
- With a carrier's level 4 above −96 dB, a released voice keeps sounding until it is stolen, as
  on the hardware.
- Fixed-frequency operators ignore the pitch envelope and the LFO.
- Patch import is left to #217, which handles untrusted input and needs a `security` review.
