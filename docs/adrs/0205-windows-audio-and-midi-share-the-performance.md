# ADR-0205 — Windows audio and MIDI share the performance counter in 100 ns units, and a device states its own rate

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #239
- **Architecture:** [Audio device I/O](../architecture/platform.md#audio-device-io)

## Context

A live MIDI message is placed by comparing its host time with a callback's, so both must be on one
clock ([ADR-0146](0146-midi-devices-use-coremidi-through-objc2-core-midi.md)). WASAPI gives a callback
the performance counter in units of 100 ns, and `cpal` passes that on. Its own `now` needs an open
stream, and MIDI (#243) may have none.

[ADR-0202](0202-windows-audio-runs-in-shared-mode-at-its-own.md) needs a buffer size that depends on
the rate, and the device's own rate. `DeviceInfo` had neither: one range of sizes for all rates.

## Decision

- **Clock:** `windows_platform::clock` is the only place that makes a host time. It takes a `cpal`
  instant as it is, and converts the counter as `cpal` does: to whole units of 100 ns, then to
  nanoseconds. `clock::host_nanos` reads the counter itself, through `QueryPerformanceCounter` and
  `QueryPerformanceFrequency` in `sys`, as one of the timers ADR-0191 allows.
- **Device information:** `DeviceInfo` gains `native_rate`, the rate the device keeps to when the
  system converts others, and `None` on macOS. With one, `buffer_frames` is at that rate, and
  `buffer_near` scales it to the rate being opened.
- **Large buffers:** WASAPI asks for all the room in its buffer, which is two periods or more at first.
  `platform_interfaces::fill_in_blocks` splits that into blocks no larger than the stream was opened
  with, each with its own host time, and allocates nothing.

## Alternatives considered

- **`std::time::Instant`:** it is the same counter, but its value cannot be read.
- **A silent stream kept open for `cpal`'s `now`:** holds a device for the sake of a clock.
- **A list of buffer sizes per rate:** the same period written out a dozen times.
- **`fill_in_blocks` in `windows_platform`:** nearer its one user. `platform_interfaces` states the
  promise it keeps, that a callback gets at most the size asked for, and has the real-time guard among
  its dev-dependencies. Adding the guard to `windows_platform` is a `Cargo.lock` change, and is #256.

## Consequences

- #243 uses `clock::host_nanos`, and converts its timestamps to the same units, or live MIDI would be
  placed by two clocks.
- Reading the counter is `unsafe` for an API that ADR-0191 names only as "timers".
- A period that is not a whole number of frames at the project's rate makes some callbacks a frame
  longer than the block, which costs a short extra block.
