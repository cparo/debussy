# ADR-0218 — File dialogs on Windows belong to the window

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #244
- **Architecture:** [Choosing a project](../architecture/startup.md#choosing-a-project)

## Context

A file dialog on Windows that belongs to no window does not stay in front of Debussy's, can be lost behind it, and leaves
it enabled: clicks made there meanwhile are acted on once the dialog closes. `rfd` takes the window to belong to as a type that
gives its handle. `debussy`, which makes the dialogs, has no window; `iced` has, and lends it only to a callback.

## Decision

- `debussy_ui`'s `Launcher` may return a callback, which is run once with the window when it is open.
- On Windows, `debussy`'s callback makes an `rfd::FileDialog` that belongs to the window, and keeps it. Every file dialog
  starts as a copy of it. On macOS there is no callback, and dialogs are as they were.

## Alternatives considered

- **Keeping the window's handle as a number:** making a window from it again for `rfd` is `unsafe`, outside the place for that.
- **Asynchronous dialogs:** every place that picks a file would become two steps, on both systems.
- **No window, as on macOS:** there, the system makes the dialog block the whole app by itself.

## Consequences

- `debussy_ui` names `iced`'s `Window` trait in its interface; `debussy` uses it without depending on `iced`.
- The copy holds the window's handle for as long as Debussy runs, which is right while there is one window.
