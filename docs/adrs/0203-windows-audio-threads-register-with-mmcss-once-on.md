# ADR-0203 — Windows audio threads register with MMCSS once, on their first callback

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #239
- **Architecture:** [Windows audio output](../architecture/platform.md#windows-audio-output)

## Context

Windows gives audio a priority above ordinary programs only to threads that ask the Multimedia Class
Scheduler Service (MMCSS). `cpal`'s WASAPI threads run at normal priority unless its `realtime`
feature is on, and that brings in `audio_thread_priority`, whose licence, MPL-2.0, is outside the
allowlist. `cpal` offers no other way to run code on the thread before its first callback. CLAUDE.md
"Real-Time Audio Thread" allows no blocking system call there.

## Decision

- `windows_platform` registers each stream's thread itself, as "Pro Audio", with
  `AvSetMmThreadCharacteristicsW`, on that thread's first callback and never again. **This is the one
  system call Debussy makes on the audio thread.** A device is opened only while the transport is
  stopped or paused, so the first callback never carries playback.
- `avrt.dll` is loaded, and its two functions found, when the stream is opened, on the thread that
  opens it. Loading it on the audio thread would take Windows' loader lock. It is not linked, so a
  Windows without it still starts Debussy.
- If loading or registering fails, audio continues at a normal priority, and nothing is reported.
- The registration belongs to the object that runs the callback, which `cpal` drops on the same thread
  when the stream has ended. Dropping it calls `AvRevertMmThreadCharacteristics`, before the rest is
  freed. If it were ever dropped elsewhere the call would fail harmlessly, and Windows ends a
  registration when its thread exits.

## Alternatives considered

- **`cpal`'s `realtime` feature:** less code, but an MPL-2.0 crate.
- **`SetThreadPriority` with `TIME_CRITICAL`:** also one call, but MMCSS is what Windows documents for
  audio threads.
- **A thread of our own feeding `cpal`'s:** the thread that must not be late is still `cpal`'s.

## Consequences

- The call may wait on the service; how long is not measured. It can delay only the first buffer.
- A refusal is invisible to the user. If dropouts are reported, the registration is the first thing to
  check; the test in `sys/thread_priority.rs` prints whether Windows allows it.
- On the Windows Server 2025 test runner the registration raises the thread's priority from 0 to 18, and
  dropping it returns it to 0. The effect under load is to be checked on a PC.
