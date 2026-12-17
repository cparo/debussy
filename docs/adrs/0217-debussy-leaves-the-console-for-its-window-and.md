# ADR-0217 — Debussy leaves the console for its window and shows startup errors only to a user

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #244
- **Architecture:** [Printed messages and startup errors](../architecture/startup.md#printed-messages-and-startup-errors)

## Context

[ADR-0215](0215-a-windows-release-build-has-no-console-and.md) has a release build attach to the console it was started from, and show
startup errors in a dialog without one. It leaves open what happens to the console once the window is open, and when a dialog
may appear.

Windows ends every program attached to a console when its window is closed, and sends them all its Ctrl+C. The prompt is back by then,
so a user has no reason to think the terminal still matters to Debussy. A dialog in a script or a scheduled task
waits for a click that never comes.

## Decision

- Debussy leaves the console it attached to just before its window opens. The streams that led there then lead nowhere;
  those sent to a file or a pipe stay.
- A dialog is shown if standard error leads nowhere and the run is there to open the window: its arguments are right and have
  no `--export`, or they are wrong but none of them starts with `-`. The second is what dropping two projects on
  the program gives.
- A panic counts as an error here. The message says it is a fault in Debussy, and what the panic said.
- Errors of the open window go to the status line: that MIDI is not available, and that MIDI devices could not be listed,
  were only printed until now.

## Alternatives considered

- **Staying attached:** closing the terminal would end Debussy at once, in the middle of a recording too.
- **A dialog for every error without a console:** `--export` run by a scheduled task would never end.
- **Opening the start screen with the error on it:** it needs the window to work, and the error may be that it does not.
- **A log file:** nobody would know of it, and it can hold the user's paths.

## Consequences

- A failed `--export` run without any output says so only with its exit code.
- A program without output that starts Debussy to open its window can meet the dialog. It would have met the window.
- On macOS nothing changes: there the output is always taken to be seen.
