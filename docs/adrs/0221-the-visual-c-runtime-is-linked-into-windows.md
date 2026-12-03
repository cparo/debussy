# ADR-0221 — The Visual C++ runtime is linked into Windows programs

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #245
- **Architecture:** [Windows program](../architecture/platform.md#windows-program)

## Context

By default a Rust program for Windows is linked to `vcruntime140.dll` and the Universal C Runtime. Windows 10 and later have the second.
The first comes with Microsoft's Visual C++ Redistributable, which many PCs have only because another program brought it. Where it is missing,
Windows refuses to start the program.

## Decision

`.cargo/config.toml` sets `target-feature=+crt-static` for `x86_64-pc-windows-msvc`, so that the runtime is linked into every program built
for Windows: debug builds, tests and tools as well as releases.

## Alternatives considered

- **Asking the user to install the Redistributable:** one more download, and an administrator's password, before Debussy starts.
- **Shipping `vcruntime140.dll` in the zip:** allowed, but the program stops working when it is moved out of its folder.
- **Setting it for release builds only:** what is tested would not be what is shipped.

## Consequences

- A fault fixed in the runtime reaches users only with a new release of Debussy.
- A `RUSTFLAGS` environment variable replaces the setting without a word. `crates/debussy/tests/windows_exe.rs` reads the libraries `debussy.exe`
  is linked to and fails if the runtime is one of them.
- A library that was built for the other runtime could not be linked. There is none.
