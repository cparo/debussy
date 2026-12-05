# ADR-0209 — A Windows input that cannot be used leaves playback running

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #240
- **Architecture:** [Windows audio input](../architecture/platform.md#windows-audio-input)

## Context

On Windows an input can fail while its output works: the user has turned microphone access off, the
input is set to another rate than the project's ([ADR-0202](0202-windows-audio-runs-in-shared-mode-at-its-own.md)
refuses that), or it just stops. The app's 500 ms check sees only the output, and a failed open with
inputs was followed by the same open again, which left no playback. Also, a device opened as the default
is one that Windows can move to other hardware ([ADR-0204](0204-a-windows-stream-that-was-not-chosen-stops-when.md)),
away from its input.

## Decision

- **Playback goes on.** Where the system keeps a device to its own rate, which is only on Windows, a device
  that fails to open with its inputs is opened again without them, and the status line says why.
- **Microphone access off:** Windows' "access denied" for an input becomes a message naming the privacy
  setting. `cpal` passes the code on only inside its message, so it is recognised there. An input that
  cannot even be described for that reason is still offered, as one channel, so that arming a track
  gives the message.
- **Opening waits for the input**, for 2 s at most, as the latency that places takes is known only once
  input is read. An input that gives nothing by then is refused.
- **An input that stops** for 500 ms while the output plays on stops the stream, which takes
  [ADR-0081](0081-a-lost-audio-device-s-engine-is-rebuilt-from-the.md)'s path: the take ends and is kept.
  The time is counted in frames the output asked for. So it does not pass while the computer sleeps, the
  window is busy or the output itself has stopped. Only `windows_platform` does this.
- **The default device:** its output is opened as the default, and its input by id. Windows never moves
  the input. When the default output changes, the stream stops, as ADR-0204 says, and the pair of the
  new default is opened. The output is checked again after opening, in case the default changed
  before anything was watching it.

## Alternatives considered

- **Failing the open, as on macOS:** one wrong setting for the microphone would end playback.
- **Asking Windows for the microphone permission before opening:** a second
  source to keep in step, and unclear for a program that is not packaged. The open itself is what counts.
- **Following the default input as well:** it may be on other hardware than the output.
- **The app watching the input's progress, as it does the output's:** it would need a new method in
  `platform_interfaces`, and change macOS.

## Consequences

- Arming the first track holds the window until input comes: some tens of milliseconds, or 2 s if none
  does.
- After changing a setting in Windows the user must arm the track again. The message says so.
- An input that only delivers packets while there is sound would be refused or stopped. WASAPI gives
  silence as packets too, so none is expected.
- Whether Windows refuses at the opening or gives silence when microphone access is off is to be seen on a PC.
