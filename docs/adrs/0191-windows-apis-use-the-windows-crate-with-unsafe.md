# ADR-0191 — Windows APIs use the windows crate with unsafe confined to windows_platform's sys module

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #235
- **Architecture:** [Dependency rules](../architecture/crates.md#dependency-rules)

## Context

`windows_platform` (ADR-0189) needs Windows APIs that neither `std` nor `cpal` offers. That is a
buy/build choice for a direct dependency (tag `license`), and most of those APIs can only be called
from `unsafe` code, which needs approval (CLAUDE.md "Memory Safety and Unsafe"; tag `security`).
Both were put to the developer. `Cargo.lock` already holds two versions of Microsoft's `windows`
crate (MIT or Apache-2.0): 0.62.2 through `cpal`, and 0.58.0 through `wgpu`.

## Decision

- **Bindings:** `windows_platform` depends directly on `windows` 0.62, the version `cpal` uses, with
  only the features it needs. It moves to a new version when `cpal` does. No other workspace crate
  depends on `windows`.
- **`unsafe`:** confined to `windows_platform`'s `sys` module and its submodules. The crate root sets
  `#![deny(unsafe_code)]`, only `sys` allows it, and every block has a `// SAFETY:` comment. `sys`
  exposes safe types and functions to the rest of the crate.
- **What `sys` may call**, with the COM, memory and handle calls these need:

  | API | For |
  |---|---|
  | Media Foundation | Compressed codecs (#241) |
  | Device properties | Pairing inputs with outputs (#240) |
  | Thread priority | The audio threads (#239) |
  | Timers | Timed MIDI sending (#243) |
  | Console attach | Terminal output from a windowed program (#244) |

- `unsafe` for any other API, or in any other module, needs approval and its own record. Windows
  Runtime classes, which the crate binds as safe functions, may be called outside `sys`.

## Alternatives considered

- **`windows-sys`:** smaller and faster to compile, but it has no COM or Windows Runtime
  interfaces, which Media Foundation, device properties and MIDI are made of.
- **`windows` 0.58, or the newest version:** `cpal` hands out its device interfaces as 0.62 types, so
  another version could not use them, and would compile a further copy.
- **Hand-written declarations:** no direct dependency, but every signature, layout and interface
  table would be ours to get right.
- **A crate per feature** (codecs, MIDI, priority): each adds a dependency to review, and some
  carry licences outside the allowlist.

## Consequences

- The direct dependency adds no crate to `Cargo.lock`, only an edge and some features.
- `windows` is compiled twice in a Windows build until `wgpu` and `cpal` agree on a version.
- A `cpal` update that changes its `windows` version changes ours in the same pull request.
- Folders and free space (#236) are not on the list, so they go through Windows Runtime classes
  unless `unsafe` is approved for them.
