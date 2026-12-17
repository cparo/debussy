# ADR-0212 — Windows MIDI input times come from a fixed origin and are kept near their arrival

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #243
- **Architecture:** [Windows MIDI devices](../architecture/platform.md#windows-midi-devices)

## Context

Windows stamps a MIDI message with the time since its port was made, in units of 100 ns. Live input is
placed against the audio callback's host time
([ADR-0146](0146-midi-devices-use-coremidi-through-objc2-core-midi.md)), which is the performance counter
([ADR-0205](0205-windows-audio-and-midi-share-the-performance.md)). Windows does not say when the port
was made, only when opening it has finished. Nor is it documented which clock the timestamps count, so it may
drift from the performance counter.

## Decision

- **Origin:** the host time read just after the port is open, kept as long as it is. The port was made
  before that, so this is late by at most what opening took, and never early.
- **Arrival:** a message's time is the origin plus its timestamp, unless that is after the message reached
  Debussy, or more than 10 ms before. Then it is the time it reached Debussy.
- **Order:** no message is placed before the one before it.

**The error.** A time is never later than the arrival. If the port's clock keeps pace with the performance
counter, it is never early either, so the error is at most the time the message took to be delivered. If that
clock runs slow, times come early by its drift, and at 10 ms the arrival is used instead. If it runs fast,
the arrival is soon used for every message. In no case does the error grow beyond 10 ms, or beyond the
delivery if that is longer.

## Alternatives considered

- **The arrival alone:** simplest, and never off by more than the delivery, but a busy machine delivers
  messages late and unevenly, and the timestamps are there to undo that.
- **The middle of the time opening took, or its start:** nearer the truth on average, or not at all, but
  early by an unknown amount, which nothing would correct.
- **Moving the origin, by the quickest delivery seen so far or in a window:** would find it closely and follow
  drift. It is a synchronisation of clocks, which is outside the design that was checked for patents.
- **A larger limit than 10 ms:** live input is placed one block late, and a block is about 10 ms
  ([ADR-0202](0202-windows-audio-runs-in-shared-mode-at-its-own.md)). What is older than that is moved to the
  start of the block in any case.

## Consequences

- If opening a port takes longer than messages take to be delivered, every message is placed at its arrival, and
  the timestamps give nothing. `test_listen_to_every_input` says how long they took by their timestamps; 0
  for all of them means this.
- The limit and the comparison with the arrival are listed in the patent note under "As built".
