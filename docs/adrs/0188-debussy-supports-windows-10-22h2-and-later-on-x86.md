# ADR-0188 — Debussy supports Windows 10 22H2 and later on x86-64 through WASAPI

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #235
- **Architecture:** [Supported systems](../architecture/platform.md#supported-systems)

## Context

The product brief planned no platform but macOS on Apple silicon. Windows x86-64 support was put to
the developer (`flag-risk`, tags `portability`, `product`), with the oldest Windows version,
the audio backend, and whether Intel Macs come along as open questions. The oldest version decides
which system APIs can be used without a fallback.

## Decision

- Debussy supports Windows on x86-64, from Windows 10 version 22H2 (build 19045) on, which includes
  Windows 11. No feature may require a newer version.
- Audio goes through WASAPI first, for playback and recording.
- macOS on Apple silicon stays supported, unchanged. Intel Macs are not planned.

## Alternatives considered

- **Windows 11 only:** a smaller range to test, but it leaves out PCs that cannot upgrade, and
  nothing planned needs an API that only Windows 11 has.
- **Older Windows 10 versions, or Windows 8:** 22H2 is the last Windows 10 version and a
  free update to the others, so they add testing and gain little.
- **ASIO first:** lower latency on interfaces with a driver, but it needs Steinberg's SDK and
  a licence decision, and built-in audio has no ASIO driver.
- **Playback first, recording later:** recording is the product's first use case.
- **Intel Macs too:** a second macOS build to make and test, outside the product brief.

## Consequences

- WASAPI's shared mode has a longer buffer period than Core Audio, about 10 ms on most devices; #239
  records how it is handled.
- Microsoft's free support for Windows 10 ended in October 2025, so a supported PC may lack current
  security fixes.
- Windows on Arm is not built for or tested.
- The work is #236 to #241, #243 and #244, up to the first Windows release, #245.
