# ADR-0210 — Windows MIDI goes through the Windows Runtime with our own timed sender

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #243
- **Architecture:** [Windows MIDI devices](../architecture/platform.md#windows-midi-devices)

## Context

Windows needs MIDI endpoints listed and followed, input with times on the audio callback's clock, and
output sent at a given time, behind `platform_interfaces::MidiDevices` (#243). Windows 10 22H2 is the
oldest version supported ([ADR-0188](0188-debussy-supports-windows-10-22h2-and-later-on-x86.md)). The
choice of API was put to Chris Paro with the plan for Windows.

## Decision

- **API:** the Windows Runtime's `Windows.Devices.Midi`, with `DeviceWatcher` for the endpoints. Its
  classes are safe to call, so they need no `unsafe`
  ([ADR-0191](0191-windows-apis-use-the-windows-crate-with-unsafe.md)). An endpoint's id is its Windows
  device id.
- **Sending at a time:** its send has no time, so `windows_platform` has one sender thread of its own
  that waits on a high-resolution waitable timer. The timer is `unsafe`, and is in `sys`.
- **Input** is untrusted and keeps the rules of
  [ADR-0146](0146-midi-devices-use-coremidi-through-objc2-core-midi.md).
- **Patents:** the sender was checked as `docs/research/timed-midi-send-patents.md` describes. An agent
  read the statuses there from Google Patents under Chris Paro's rule. The one patent treated as in
  force, US 12,468,333, does not read on the design. Two later details, listed in the note under
  "As built", were checked by agents other than the code's author: no claim they read reads on them. The
  closest, US 9,942,272, is shown as lapsed for unpaid fees since 2026-04-10, and is clearly avoided by one
  element only.

## Alternatives considered

- **WinMM:** on every Windows, but it names devices by number and truncated name, so an id would not
  survive a replug; it has no notice of changes; and all of it is `unsafe`.
- **Windows MIDI Services:** schedules output itself and shares ports between programs, but is confirmed
  for Windows 11 only.
- **The `midir` crate:** a new dependency with no hot-plug and no timed output.

## Consequences

- `Cargo.lock` does not change; the `windows` crate gets more features.
- Whether an id survives a replug, or another USB port, is to be checked on a PC. A project keeps the id.
- A port may be open in one program at a time, depending on its driver and the Windows version.
