# ADR-0219 — debussy.exe gets its icon and version details from its build script

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #245
- **Architecture:** [Windows program](../architecture/platform.md#windows-program)

## Context

Windows reads a program's icon and the text under Properties, Details from resources inside the program.
Microsoft's linker takes them as a compiled `.res` file, and neither Cargo nor `rustc` makes one. Debussy had none, so
`debussy.exe` showed Windows' icon for an unknown program. Making the file is a buy/build choice, and it was put to the
developer, together with where the icon comes from.

## Decision

- A `build.rs` in `debussy` writes the `.res` file with the standard library only and passes it to the linker.
- It goes by the target, not by the system it runs on, and does nothing for a target other than Windows with Microsoft's linker.
- The icon is made from the logo, `crates/debussy_ui/assets/icons/debussy.svg`, and committed as an `.ico` file.

## Alternatives considered

- **The `winresource` crate:** it runs Microsoft's resource compiler, so the Windows code could not be linted from a Mac without
  it, and it brings a TOML parser and more. The format needed here is two small structures.
- **`rc.exe` run by `build.rs`:** it has to be found in the Windows SDK, and is not on the Mac either.
- **Drawing the icon in the build:** it needs an SVG renderer as a build dependency, for a file that hardly ever changes.

## Consequences

- The writer is ours to get right. It is in `crates/debussy/windows/resources.rs`, which both `build.rs` and
  `crates/debussy/tests/windows_exe.rs` include, since Cargo does not run a build script's own tests. On Windows that test also reads
  the icon and the details back from `debussy.exe` through Windows.
- Cargo cannot tell the program from the harness of its own unit tests, so that harness has the resources too. Integration tests
  and other crates do not.
- A package with a build script gets another identity from Cargo, so the macOS binary is laid out a little differently than without one.
  Nothing else in `Debussy.app` changes.
- A changed logo needs the icon made again by hand, as the `README.md` beside it says.
