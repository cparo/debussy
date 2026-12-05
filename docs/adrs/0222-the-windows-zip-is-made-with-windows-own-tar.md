# ADR-0222 — The Windows zip is made with Windows' own tar

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #245
- **Architecture:** [Releases](../architecture/platform.md#releases)

## Context

`cargo xtask bundle --zip` zips `Debussy.app` with macOS' `ditto`. Windows needs a counterpart, and `crates/xtask` may depend on the
standard library and `anyhow` only ([ADR-0002](0002-repository-tasks-are-built-in-house-on-std-and.md)).

## Decision

- The zip is made with `tar.exe`, which is part of every supported Windows and writes zip files.
- It is called by its full path in the `System32` folder. A `tar` found by name may be Git's GNU tar, which writes no zip files.
- `crates/xtask` gains no dependency.

## Alternatives considered

- **The `zip` crate,** which `project_storage` uses: already in `Cargo.lock`, but it breaks ADR-0002 for a job the system does.
- **PowerShell's `Compress-Archive`:** Windows PowerShell 5.1 starts slowly and needs its script policy thought of.
- **Writing zips in `xtask`:** compression would be ours, or the zip three times as large.

## Consequences

- The zip can only be made on Windows, as the macOS one only on macOS.
- Its exact bytes depend on the version of Windows on the runner.
