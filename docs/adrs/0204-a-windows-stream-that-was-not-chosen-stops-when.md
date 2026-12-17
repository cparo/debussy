# ADR-0204 — A Windows stream that was not chosen stops when the default output changes, and cpal's panics are contained

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #239
- **Architecture:** [Windows audio output](../architecture/platform.md#windows-audio-output)

## Context

[ADR-0081](0081-a-lost-audio-device-s-engine-is-rebuilt-from-the.md) rebuilds the engine when a stream
stops. On Windows three things should lead there: a device that goes, a format changed in Sound
settings, and another device becoming the default. WASAPI ends a stream for the first two, with one
error for both. For the third it ends nothing. `cpal` reports a change of default only to a stream
opened through its "default device" object, which Windows moves to the new device by itself while
Debussy would still show the old one, and its old period and rate.

`cpal` also calls `unwrap` and `expect` on Windows calls in its listing code, such as reading the
properties of a device that has just gone. Uncaught, that would close the app with unsaved work.

## Decision

- `AudioDevices` gets `open_default`, for a device opened only because it is the default output: none
  was remembered, or the remembered one is absent. Its default implementation is `open`, so nothing
  changes on macOS. On Windows it uses `cpal`'s default device, and a change of default stops the
  stream with an error, which takes ADR-0081's path: pause, rebuild, open the new default.
- A device the user chose is opened by its id, and a change of default leaves it alone.
- The first error that stops a stream is the one reported. An overrun or a refused priority is not
  an error.
- Calls into `cpal` that list or open devices run inside `catch_unwind`. A panic becomes an error; one
  while reading a single device leaves out that device. The crate refuses to compile with
  `panic = "abort"`, where this cannot work. The workspace sets no `panic`, so release builds unwind.

## Alternatives considered

- **Letting Windows move the stream silently:** no pause, but the period, rate and latency in use
  would be wrong, and so would the device shown.
- **Ignoring a change of default, as on macOS:** someone who plugs in headphones that become the default
  would go on hearing the speakers.
- **Following the default even for a chosen device:** it would interrupt playback for a change that
  does not affect it.
- **Watching for the change with our own notification object:** `unsafe` for an API ADR-0191 does not list.

## Consequences

- Playback pauses when the default changes, as when a device is unplugged.
- The message for a device that went and for one whose format changed is the same, as Windows does
  not tell them apart.
- Whether a stream on the default device survives a change of that device's format, as Windows may
  move it to itself, is to be seen on a PC. If it does, the rate shown is stale until the device menu is
  opened.
- A panic still prints its message to standard error.
