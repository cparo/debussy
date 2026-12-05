# ADR-0196 — Decayed state is flushed to zero in the DSP code, not by the processor's flush-to-zero mode

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #238
- **Architecture:** [Subnormal floats](../architecture/engine.md#subnormal-floats)

## Context

A filter, a level detector or a feedback loop fed silence decays towards 0 without reaching it, and
ends among the subnormal floats (below about 1.2e-38 for `f32`), where rounding can hold it for ever.
x86-64 processors compute with those slowly. Debussy had only run on Apple silicon, which showed no
slowdown. Chris Paro decided ahead of the measurements that if they showed one, tails would be
flushed in the DSP code (#238).

Measured in release builds on GitHub's `windows-latest` runners, with
`crates/engine_bridge/tests/subnormals.rs`, in blocks of 480 frames at 48 kHz. Each figure is the
slowest 100 ms of a tail over the time with a signal, in the same run, every 100 ms being the fastest
of five. Runs are 47052145138 (before, 6 jobs) and 47055443072 (after, 12 jobs). A runner's processor
is chance: the Xeon columns are one job each.

| Tail over signal | Xeon 6973P before | after | EPYC 7763 before | after |
|---|---|---|---|---|
| Equaliser, every stage on | 74.9 | 1.04 | 1.10 | 1.02 |
| Reverb, room | 27.0 | 1.02 | 1.64 | 1.00 |
| Reverb, plate | 19.6 | 1.06 | 1.58 | 1.01 |
| Amplifier | 32.0 | 0.94 | 1.34 | 0.91 |
| Delay | 15.1 | 0.72 | 1.58 | 0.69 |
| Flanger, "Jet" | 13.2 | 1.10 | 1.90 | 1.06 |
| Patched feedback loop | 11.3 | 1.03 | 1.03 | 1.01 |
| Compressor | 2.7 | 0.57 | 1.47 | 0.66 |
| Synth, oscillator levels turned to 0, 24 dB | 8.2 | 1.04 | 1.53 | 1.00 |
| Sampler playing a subnormal file | 46 | 1.02 | 2.83 | 1.00 |
| Heavy project (32 tracks, 70 effects) | 45.9 | 0.93 | 1.71 | 0.90 |

The heavy project took 14 % of real time with a signal on that Xeon and 652 % in its tail: it would
have dropped out. Voices that are released stop before they get that far, so the synth's, the FM
synth's and the sampler's ordinary notes showed no slowdown.

## Decision

- Where decayed state costs time, the DSP code replaces it with 0, in the path playback and export
  share.
- The processor's flush-to-zero and denormals-are-zero modes are not used.
- Where the flush is applied and its threshold are
  [ADR-0197](0197-every-sample-below-1e-30-is-flushed-in-filters.md).

**Patents.** The evidence is in
[`docs/research/subnormal-flush-patents.md`](../research/subnormal-flush-patents.md). No patent was
found that claims a software flush, and such flushes were described in public in 2003 and 2006. Nine patents on
floating-point hardware were listed. An agent read their statuses from Google Patents on 2026-12-03
under a rule Chris Paro set for this work; no person checked them. Six are treated as in force, and
the independent claims of all six do not read on the design. Three are shown as lapsed for unpaid
fees and were cleared by that alone, their claims unread. The search was by web search engine, as the
patent databases' own searches could not be used, so its coverage is weak.

## Alternatives considered

- **The processor's flush-to-zero mode on the audio thread.** One setting covers all code at no cost
  per sample, but needs `unsafe`, must be set on the reader, export and display threads too, differs
  between processors, and Rust's floating-point semantics do not allow for it being changed.
- **Adding a tiny noise or constant.** It changes every sample and never lets a tail be silent.
- **Switching effects off when they are silent.** Has to know each effect's longest echo, and was
  outside the patent search.
- **Doing nothing.** Measured above.

## Consequences

- A tail ends in exact silence, about 600 dB down.
- In the 12 jobs after the change, the slowest 100 ms of a tail took at most 1.1 times the signal's time,
  with three exceptions. Expanders and gates are ADR-0197's. A 10 ms delay with a low-pass took up to
  1.19 for part of its tail from full scale, and 0.73 at its end; the cause was not traced. One flanger
  preset took 1.17 in one job of 12, and at most 1.05 in the others.
- Sound changes only there. Renders of every effect, a feedback loop, each instrument and the heavy
  project, 1 s of signal and 11 s of tail, from before and after on macOS: the largest difference is
  2.1e-28 (−553 dBFS), and no sample above 5.5e-25 (−485 dBFS) differs at all. The synth passage hash
  (`PASSAGE_HASH`) is unchanged.
- Real PCs are still to be measured, with the same tests (#238).
