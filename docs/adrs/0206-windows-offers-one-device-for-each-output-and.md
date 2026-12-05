# ADR-0206 — Windows offers one device for each output and input of the same hardware

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #240
- **Architecture:** [Windows audio input](../architecture/platform.md#windows-audio-input)

## Context

Windows lists the outputs and the inputs of an audio interface as separate devices, and often splits a
larger interface into several stereo ones. Debussy opens one device for both, since the two must share
a clock ([ADR-0036](0036-sample-rate-conversion-is-exact-rational-polyphase.md),
[ADR-0052](0052-a-duplex-stream-is-two-cpal-streams-joined-by-a.md)), so on Windows nothing could
record. How to offer them was put to the developer.

## Decision

- `windows_platform` joins an output with an input of the same hardware and offers the two as one
  device. `platform_interfaces` and the window still know one device for both.
- There is an entry for each output and input pair. An output with no input on its hardware is offered
  alone, and so is an input with no output.
- An output and an input of different hardware are not joined, nor are several inputs into one. That
  is #258.

## Alternatives considered

- **Separate menus for input and output:** they could be set to hardware with two clocks, and the
  window would differ between systems.
- **All of an interface's inputs as one device:** better for recording many microphones at once, but
  each stereo pair is a stream of its own, and they would have to be lined up with each other too. #258.
- **Joining any input with any output:** their clocks drift apart, for which there is no correction
  (ADR-0036).

## Consequences

- A USB microphone with the computer's own speakers can play but not record.
- An interface split into stereo pairs records from one pair at a time.
- An interface with many outputs and inputs makes many entries: 4 of each make 16. Nothing hides any.
