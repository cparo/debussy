# ADR-0215 — A Windows release build has no console and attaches to its parent's

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #244
- **Architecture:** [Printed messages and startup errors](../architecture/startup.md#printed-messages-and-startup-errors)

## Context

A Windows program is built as one that has a console or one that does not. With one, starting Debussy from the Start
menu also opens an empty console window. Without one, `--import`, `--export` and wrong arguments print
nothing to the terminal, and an error at startup is not seen at all.

## Decision

- Release builds use `windows_subsystem = "windows"`: no console window. Debug builds keep theirs.
- At the start, Debussy attaches to the console of the process that started it, when there is one. The call is in
  `windows_platform::sys`, as [ADR-0191](0191-windows-apis-use-the-windows-crate-with-unsafe.md) approves.
- Standard streams that were sent to a file or a pipe are put back after attaching, which can replace them.
- Startup errors without a console show in an `rfd` message dialog.

## Alternatives considered

- **A console program:** the console window is there for as long as Debussy is.
- **A second program for the command line:** two files to ship and keep in step, for options that are there only until the
  interface has them ([ADR-0057](0057-the-first-binary-imports-and-exports-from-the.md)).
- **A console of Debussy's own for messages:** it closes with the program, before anyone reads it.

## Consequences

- Command Prompt and PowerShell do not wait for a program without a console. The prompt comes back at once, the output appears after
  it, and the exit code is not set. `start /wait` in Command Prompt, `Start-Process -Wait -NoNewWindow` in PowerShell, a batch
  file, and a pipe do wait.
- Only a release build shows this behaviour, so CI runs the command-line tests on one too.
