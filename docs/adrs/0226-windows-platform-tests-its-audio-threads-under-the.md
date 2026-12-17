# ADR-0226 — windows_platform tests its audio threads under the real-time guard

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-16
- **Issue:** #256
- **Architecture:** [Real-time thread](../architecture/engine.md#real-time-thread)

## Context

Code reachable from the audio callback must be tested inside the real-time guard
(`docs/architecture/engine.md` "Real-time thread",
[ADR-0010](0010-real-time-code-is-checked-by-an-allocator-guard.md)). `windows_platform`'s audio
threads, `OutputThread::run` and `InputThread::run`, were not. The guard is our own crate, but adding
it as a dev-dependency changes `Cargo.lock`, which was not approved for #239, so it was put to a person
in #256. The part that splits a buffer into blocks and calls the engine is in `platform_interfaces`
and already ran under the guard. Recording (#240) has since added more code to those threads.

## Decision

`realtime_guard` is a dev-dependency of `windows_platform`, on Windows only, and its unit tests run
with the guard's allocator. `OutputThread::run` and `InputThread::run` are tested inside the guard
for output alone, input alone, and a duplex stream through a lost packet and an input that stops.
The first call, which registers the thread with MMCSS
([ADR-0203](0203-windows-audio-threads-register-with-mmcss-once-on.md)), is guarded too.

## Alternatives considered

- **Leave it out:** the lines around `platform_interfaces`' part, the registration, time conversions and
  atomic stores, would stay untested, and so would whatever is added to these threads later.

## Consequences

- One more line in `Cargo.lock`, for a crate of our own, used at test time only. No new package,
  licence or version.
- The tests run only on Windows, so only CI proves them.
