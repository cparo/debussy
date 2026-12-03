# Developer Tooling

## Repository tasks (xtask)

Repository maintenance tasks (documentation checks, ADR creation, the commit gate, hook
installation, assembling [`Debussy.app`](platform.md#app-bundle) or the
[Windows program](platform.md#windows-program) with `bundle`, zipping it for a
[release](platform.md#releases) with `bundle --zip`, printing the workspace version with
`version`) live in `crates/xtask` and run as `cargo xtask <command>`.

`crates/xtask` must depend only on the standard library and `anyhow` ([ADR-0002](../adrs/0002-repository-tasks-are-built-in-house-on-std-and.md)).

Line budgets for each kind of document are set in `crates/xtask/src/budget.rs`.

`cargo xtask check` also enforces `docs/architecture/crates.md` "Dependency rules" on every
crate's direct dependencies, dev- and build-dependencies included. Each crate's kind is set in
`crates/xtask/src/crate_rules.rs`; a workspace crate missing from it fails the check. It also checks
where `unsafe` code may be, and that only one file of `debussy` names the platform crates.

## Commit gate

Every commit must pass `cargo xtask precommit`, run by the git `pre-commit` hook that
`cargo xtask install-hooks` installs. A Claude Code hook in `.claude/hooks/` blocks agent commits
until the git hook is installed, and blocks attempts to bypass it.

The Claude Code hook is a Python 3 script using only the standard library. It inspects only the
commands a Bash call would run (quoted text and heredoc bodies are not commands), and its
`--self-test` cases run in CI ([ADR-0027](../adrs/0027-the-commit-guard-parses-shell-commands-with-python.md)).

CI runs the same gate, and additionally builds and tests on both the MSRV and the pinned toolchain,
on macOS and on Windows, and runs `cargo deny check`. A test that cannot pass on Windows yet is
ignored there, with the issue that will include it. Tests that open the real window are ignored
everywhere, and the Windows gate runs them by name with a time limit. It also runs them, the
command-line tests and those of `debussy.exe` itself on a release build, and zips and checks that build
as a [release](platform.md#releases) is.

`.gitattributes` checks text out with LF line endings on every system; a new kind of binary file
needs a line there.

Every action a workflow uses is pinned to a full commit SHA, with its release tag in a comment.
Dependabot proposes updates to those pins, and to nothing else ([ADR-0033](../adrs/0033-github-actions-are-pinned-to-commit-shas-and.md)).
