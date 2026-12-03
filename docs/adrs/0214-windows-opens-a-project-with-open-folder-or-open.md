# ADR-0214 — Windows opens a project with Open folder or Open archive

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #244
- **Architecture:** [Choosing a project](../architecture/startup.md#choosing-a-project)

## Context

Browse… uses a file picker. That works on macOS, where a project is a package and is picked like a file
([ADR-0131](0131-debussy-ships-as-a-debussy-app-bundle-that.md)). On Windows a project is a plain folder, and no
Windows dialog picks either a folder or a file, so one button cannot open both projects and archives.

## Decision

- Where the system shows a project as a plain folder, the Open browser, on the start screen and over an
  open project, has `Open folder…` and `Open archive…` in place of Browse….
- macOS keeps Browse… as it is.
- The launcher tells the interface which kind of system it is. The interface does not test for one.

## Alternatives considered

- **One button and a folder dialog:** archives could not be opened.
- **One button and a file dialog, choosing the `project.json` inside:** the user has to go into the project
  and know what that file is.
- **One button that first asks which kind:** a question on every use.

## Consequences

- The projects folder's path has a line of its own there, since two buttons leave no room beside them.
- The folder dialog picks any folder, so what is picked has to be checked
  ([ADR-0216](0216-a-folder-without-project-json-is-left-alone-and.md)).
