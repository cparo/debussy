# ADR-0176 — The FM synthesizer's operators, algorithms, feedback, rate/level envelopes, key scaling and LFO delay may be built in-house

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-11-29
- **Issue:** —
- **Architecture:** [Patent policy](../architecture/patents.md#patent-policy)

## Context

A second synthesizer kind, an FM synthesizer on the internal architecture of the Yamaha DX7 (1983),
is planned in-house, and ADR-0023 requires patent evidence first. The design, element by element,
is in `docs/research/fm-synth-patents.md` "Planned design": six sine operators by phase
modulation, a fixed table of 32 algorithms, one self-feedback operator averaged over its last two
outputs, ratio or fixed-frequency operators with detune, four-segment rate/level envelopes linear in
dB (and a pitch envelope of the same shape), keyboard level scaling with a break point and four
curves, keyboard rate scaling, per-operator velocity sensitivity, and an LFO with a delayed onset
and pitch and amplitude sensitivities. Searches found three candidates whose terms could still run.

## Decision

The FM synthesizer as planned may be built in-house:

- **Status check.** Chris Paro checked the candidates in Google Patents on 2026-11-29.
  US8927847B2 (Stanford) and US10262646B2 (Media Overkill) are in force; US7470849B2 (VIA
  Telecom) lapsed for unpaid fees. Four later Yamaha patents citing the algorithm patent
  (US6326537B1, US6509519B2, US6756532B2, USRE41757E1) are expired by term.
- **Claims.** Neither in-force candidate reads:
  - US8927847B2: every independent claim needs time-varying formants and a weighting of harmonic
    signals by their spectral proximity to a formant frequency; the design has no formant.
  - US10262646B2: every independent claim needs switcher divisions or a switch compositor that
    concatenates segments of several oscillators; the design sums operators.
- **Expired.** Chowning's FM patent (US4018121A, to 1994), waveform-address feedback
  (US4249447A, to 1999), selectable operator connections with averaged feedback (US4554857A, to
  2003), key level scaling (US4957032A, US4854209A, JPS637394B2), pitch-scaled envelope times
  (US4344347A) and per-operator ratio, feedback and velocity (US5033352A, to 2009) have all
  expired.
- **Already cleared.** The LFO shapes in ADR-0119; voice allocation, stealing, the sustain pedal
  and pitch bend in ADR-0148.

## Alternatives considered

- **Use a platform SDK or a third-party FM engine.** Rejected: no patent in force reads, so
  nothing needs licensing, and the audio core defaults to build.
- **Leave out the elements with the thinnest search (envelopes, key scaling, LFO delay).**
  Rejected: their core patents are 1980s filings, long expired, and no later patent surfaced;
  the gap is recorded rather than designed around.

## Consequences

- The design must stay clear of the claims read: a formant-weighted mix of harmonic signals
  (US8927847B2, to 2034) or oscillator segments switched into one waveform (US10262646B2, to 2038)
  needs a fresh reading.
- The search had gaps: no class-filtered database query ran, and the DX7's own envelope patent was
  not identified. The design's envelope segments take a fixed time, unlike the DX7's
  level-dependent rates. Both are recorded in the note's "Open uncertainties".
