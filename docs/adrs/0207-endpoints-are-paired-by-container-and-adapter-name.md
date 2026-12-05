# ADR-0207 — Endpoints are paired by container and adapter name, and a saved device is found by its output

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #240
- **Architecture:** [Windows audio input](../architecture/platform.md#windows-audio-input)

## Context

[ADR-0206](0206-windows-offers-one-device-for-each-output-and.md) pairs what is on the same hardware.
Windows has no property that says so directly, and the choice of device is saved by id. The ids #239
saves are the output's own, and an input can come and go while its output stays, as when a microphone
is plugged into a computer's jack.

## Decision

- **Same hardware** means the same container id and the same adapter name. The container is the
  physical box, but everything built into a computer has one container, whatever chips it is on. The
  adapter name (`DeviceInterface_FriendlyName`) tells those apart, and Windows numbers two adapters of one
  name. An endpoint missing either is never paired.
- **Where they are read:** `cpal` gives the adapter name as the driver in a device's description. It does
  not give the container, so `sys::container_id` reads it from the property store of the `IMMDevice` that
  `cpal` hands out through `Device::as_inner` and `immdevice`. The enum between the two is marked
  `#[doc(hidden)]`, so a `cpal` update may break this at compile time.
- **An entry's id** is the output's id, `+`, and the input's id. An output or input alone has its own id.
- **Everything but the input channels** comes from the output: rates, period, and whether it is the
  default. Only the first entry of the default output is the default device. The entry with the
  default input comes first, and the rest go by input id.
- **A saved id** means the entry with that id, or else the first with the same output.
  `AudioDevices::find_saved` does this. Its default implementation is an exact match, so nothing
  changes on macOS.

## Alternatives considered

- **The container alone:** would pair a monitor's speakers with the sound chip's microphone.
- **The adapter's device path, through the `DeviceTopology` interfaces:** exact, but it needs `unsafe` for
  an API that [ADR-0191](0191-windows-apis-use-the-windows-crate-with-unsafe.md) does not list.
- **The first entry keeps the bare output id:** an id would come to mean another input when one is
  plugged in, and a choice saved for the second entry would be lost when the first one's input goes.
- **Opening our own device by id, for the documented route to the container:** a second copy of `cpal`'s
  device listing.

## Consequences

- Plugging a microphone in or out, or having saved a device before #240, keeps playback on the output
  chosen. It can change which input an armed track records from; the device's name says which.
- A virtual cable's two ends are paired. Monitoring through one feeds back.
- A driver that gives an interface's two sides different adapter names is not paired. Only tests on real
  interfaces can show whether any does.
