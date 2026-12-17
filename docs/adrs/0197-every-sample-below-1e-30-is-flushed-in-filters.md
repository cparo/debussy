# ADR-0197 — Every sample below 1e-30 is flushed in filters, delay lines, node inputs and loaded audio

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #238
- **Architecture:** [Subnormal floats](../architecture/engine.md#subnormal-floats)

## Context

[ADR-0196](0196-decayed-state-is-flushed-to-zero-in-the-dsp-code.md) flushes decayed state in the DSP
code. The measurements there also showed effects slowed by subnormal *input*, by up to 77 times, and
a 32-bit float WAV (an exported fade, say) can hold such samples. This record settles the threshold,
the places, and how often.

## Decision

- **`dsp::flush`** gives 0 for a magnitude below 1e-30 (−600 dBFS) and any other `f32` unchanged.
- **Every sample** is flushed, not once per block.
- **Recursive state:** both states of `Svf`, the state of `OnePole`, the level of `Ballistics`, every
  write to a `TapDelay` (the delay, flanger, chorus and reverb lines), and the plate's band-limit.
- **Every audio input of every node**, after its connections are summed. This covers feedback delays
  in the patch, whose input is summed the same way, so `signal_graph`'s `DelayLine` needs nothing.
- **Stored audio:** clip samples as the renderer reads them, and a sampler zone's file as it is loaded.
- The dynamics effect raises its detected level to 1e-30 before taking its logarithm. The curve
  already raises anything below −200 dB to that floor, so no gain changes. It is here because Windows'
  logarithm of 0 is slow: silence cost a compressor 1.1 and a limiter 1.7 times what a signal did on the
  EPYC 7763, and now 0.65 and 1.0.

## Alternatives considered

- **A threshold at the smallest normal number.** A state just above it times a low filter's
  coefficient (4e-7 for 20 Hz at 96 kHz) is subnormal again. 1e-30 leaves nearly
  eight powers of ten.
- **A higher threshold, such as 1e-15.** Reaches silence sooner, but would touch more of what a 32-bit
  float export holds, for no more speed.
- **Once per block.** Cheaper, but what is flushed would then depend on the block size, and playback
  and export must give equal samples.
- **A branch the processor predicts instead of a choice without one.** Measured on the same runners: no
  faster in the equaliser, and the room reverb took 34 % longer than with the choice.
- **Flushing only recursive state.** Leaves subnormal input slow in every effect.
- **Flushing in the sampler's voices.** Four more tests per voice and sample, for what loading can do once.

## Consequences

- It costs time with a signal, mostly in equalisers, whose every filter waits for its own last state.
  Every stage on went from 56 to 75 ns a frame on the EPYC 7763 and from 42 to 60 on the Xeon 6973P; the
  heavy project from 19.4 % to 22.5 % and from 14.2 % to 16.5 % of real time. Apple silicon showed no
  cost beyond its run-to-run noise.
- An expander or gate in silence still takes 1.5 to 2.1 times what it takes with a signal *above* its
  threshold (8 to 21 ns a frame more): below the threshold it computes a gain that above it is always
  0 dB. Against a signal below the threshold, silence took 0.99 of the time in the expander and 1.08 to
  1.20 in the gate.
- An RMS detector squares its input, so input between about 1e-19 and 1e-23 still makes a subnormal
  product for as long as a tail takes to pass through that range.
- New recursive state must be flushed too. `crates/engine_bridge/tests/subnormals.rs` fails if an
  effect's tail gives a subnormal sample or does not end in silence; its ignored tests print the times.
