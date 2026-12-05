# ADR-0213 — Windows MIDI ports are opened in the background and shared

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #243
- **Architecture:** [Windows MIDI devices](../architecture/platform.md#windows-midi-devices)

## Context

Opening a port is an operation that Windows finishes later, and waiting for it can deadlock on the
window's thread, which opens inputs and lists devices. Output ports are opened on the thread that feeds every
MIDI output, where a wait would delay the others. Several tracks may use one keyboard and several nodes one synth,
while a driver may give a port to one opening only.

## Decision

- **One thread** follows the endpoints and opens and closes every port. Opening an input or output checks that the
  endpoint is listed, notes that it is wanted, and returns. The list is empty for a moment after the start.
- **Sharing:** an endpoint has one port, open while any input or output on it is. Every input gets each message
  and counts its own drops.
- **Reconnecting:** a port is closed when its endpoint goes, and opened when one with the same id is there. If it cannot
  be opened it is tried again after 500 ms, then every 2 s.
- **A refusal** is reported from the second try on, once, by `take_error`: as `NotAllowed`, asking whether another program
  has the port, for an access, sharing or busy error, or when Windows gives no port and no error; as
  `Platform` with Windows' words for anything else. `MidiOutput` gains `take_error`, which on macOS
  reports nothing.
- **The app** shows a refusal on the status line, and marks an output lost. It says nothing new when an endpoint
  goes away.
- **If Windows stops following** the endpoints, that is started again once for each time it had got through the list.

## Alternatives considered

- **Opening while the caller waits, with a limit:** errors would come from `open_input` itself, but the window
  would stop for as long as the limit, and one held synth would interrupt the others at every retry.
- **A port for each input and output:** fails wherever the driver gives only one.
- **Holding messages until the port is open:** they would come out as a burst.
- **Reporting the first refusal:** a device just plugged in may not be ready, and would be reported as in use.

## Consequences

- A message sent in the moments before its port is open is refused, and the app sends All Notes Off first once it is.
- One output's silence silences the notes of others on the same port, as on macOS.
- An opening that Windows never finishes stops every later one, until Debussy is started again. The window goes on.
- That a port in use shows up as one of those errors comes from the meaning of the codes and is to be checked on
  a PC. Other causes look the same: the test runner lists the Microsoft GS Wavetable Synth, does not give its
  port, and has no other program using it. So the message does not say that one is.
