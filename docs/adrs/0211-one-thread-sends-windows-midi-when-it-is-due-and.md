# ADR-0211 — One thread sends Windows MIDI when it is due, and closing sends what waits before the silence

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #243
- **Architecture:** [Windows MIDI devices](../architecture/platform.md#windows-midi-devices)

## Context

Debussy hands a message to the platform before it is due, and CoreMIDI keeps it until then. The Windows
Runtime sends at once ([ADR-0210](0210-windows-midi-goes-through-the-windows-runtime-with.md)). When the
app closes an output it sends a silence now and another just after the last message, then drops the
output ([ADR-0162](0162-midi-tracks-reach-hardware-synths-through-midi.md)). If dropping it lost the
waiting messages, so would be the second silence, and a note could go on sounding.

## Decision

- **Order:** one queue for all ports, by due time, then by arrival. "Now" is due when it is asked for. A
  message that is late is sent at once, and none is sent early.
- **The audio thread** never touches this queue. It fills `midi`'s lock-free queue, and the app's own
  MIDI output thread calls `send`, which takes a lock and sets an event.
- **The wait** is for an event and a timer together. Without high-resolution timers, which every supported
  Windows has, an ordinary one is used. The thread runs at MMCSS's "Pro Audio" priority
  ([ADR-0203](0203-windows-audio-threads-register-with-mmcss-once-on.md)); a refusal is ignored.
- **Closing** sends everything the output has waiting, in order, at once, but for note-ons, and returns
  when that is done or after 1 s. The app's silence is last in that order, so it is the last thing sent.
  Other outputs on the port keep their messages.
- **A full queue** refuses the whole call. It holds 16,384 messages. The last quarter is only for what ends
  a note or a hold: note-offs, sustain released and channel mode messages.
- **A port that fails or goes away** loses its waiting messages, and is opened again. Each output on it is
  told once, by `send` or `take_error`, so that the app silences the port before it goes on.

## Alternatives considered

- **Waiting for the due times on closing:** truer, but quitting would wait for them, and a message far ahead
  would hold it up.
- **Dropping everything on closing, then an All Notes Off of our own:** would lose pedals, bends and
  note-offs for synths that ignore All Notes Off.
- **A thread for each port:** a slow port could not delay another, but it is not the design that was
  checked for patents, and nothing yet shows a need.
- **Spinning for the last part of a wait:** more exact, at the cost of a core at high priority.
- **Keeping messages for a port that went away:** they would come out as a burst on its return.

## Consequences

- A port whose driver blocks in a send delays the others. This is to be watched for on a PC.
- Notes that had not started when an output closes are not heard at all. On macOS they may be, briefly.
- On the Windows Server 2025 test runner, 500 messages to a port in memory left at most 0.82 ms late, and half
  of them within 0.42 ms. What a driver and a cable add is not known.
- The event is `unsafe` beside the timer, as one of the handle calls ADR-0191 allows for it.
