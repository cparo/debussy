# ADR-0189 — Windows code lives in a windows_platform crate beside macos_platform and shares only the sample ring

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #235
- **Architecture:** [Dependency rules](../architecture/crates.md#dependency-rules)

## Context

The dependency rules let only `macos_platform` hold platform code and depend on `cpal`, and only
`debussy` depend on it. Windows (ADR-0188) needs its own audio devices, codecs, MIDI devices and
folders. `cpal` runs on both systems, so the device code (`devices.rs`, and the `SampleRing` of
[ADR-0052](0052-a-duplex-stream-is-two-cpal-streams-joined-by-a.md)) could be shared or written
twice. This was put to the developer (`flag-risk`, tag `portability`).

## Decision

- A new crate, `windows_platform`, of the platform kind, is the sibling of `macos_platform` under
  the same rules. It holds Debussy's Windows-specific code: the implementations of
  `platform_interfaces` (devices, codecs, MIDI), the folder lookups, and the process set-up that
  needs Windows APIs.
- The two platform crates never depend on each other. Each has its own `cpal` device code.
- The only device code they share is `SampleRing`, which moves from `macos_platform` to
  `audio_buffers`, with its tests. It is safe code and names no `cpal` or system type.
- `debussy` is the only crate that depends on either. It takes each as a dependency of that system's
  target only, and names them in one module that picks by target.
- No `windows` or `cpal` type crosses `windows_platform`'s interface.
- #236 creates the crate, moves the ring and teaches `cargo xtask check` the rules.

## Alternatives considered

- **One `platform` crate with a module per system:** one crate to name, but each system's
  dependencies and `unsafe` scope would share a manifest and a crate root.
- **A shared `cpal` crate under both:** saves some stream code. But the systems differ in the parts
  that matter: buffer sizes, sample rates, pairing inputs with outputs, clocks and errors. Shared
  code would fill with per-system branches, and each Windows fix would risk macOS.
- **Copying `SampleRing` too:** two copies of hand-written lock-free code to keep correct.

## Consequences

- Some stream set-up code exists twice, and a fix common to both must be made twice.
- `SampleRing` becomes public in a real-time core crate, so it falls under that crate's real-time
  rules and tests.
- Windows-specific code anywhere else needs its own record, as macOS code does.
