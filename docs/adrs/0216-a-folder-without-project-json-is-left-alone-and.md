# ADR-0216 — A folder without project.json is left alone and nothing is saved inside a project

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #244
- **Architecture:** [Choosing a project](../architecture/startup.md#choosing-a-project)

## Context

On macOS the dialogs show a project as one file. On Windows they do not, so a folder dialog can
choose any folder, and a save dialog can go inside a project. Typing an existing project's name in a save dialog
goes into it too (seen on the CI runner: the next Save then names a project inside it). Three things could then go wrong:

- Opening a folder took its lock and deleted every `*.tmp` file in it before looking for `project.json`. In a folder
  of the user's own, those files are theirs.
- A new project, an export or an archive could be put inside a project. Debussy deletes unused `.wav` files from a
  project's `audio` folder when it opens and closes it, and an export could replace the project's own audio.
- `debussy Song.debussy.zip` looked for a project there, and created one of that name if there was no such file.

## Decision

- **Opening:** a path without a `project.json` is refused before anything is written. Files left by a crash are deleted only
  once `project.json` has been read and checked, since other programs have files of that name.
- **Creating:** a project, or an archive, inside a project's folder is refused by `project_storage`. An export is refused by
  the window's services. A project's folder is one named `*.debussy`, or one with a `project.json` and an `audio` folder, as a
  renamed project has.
- **Archives on the command line** are refused, whether or not the file exists.
- The window's message says what to choose instead.

These hold on every system.

## Alternatives considered

- **Checking only what a dialog returned:** the command line takes any path, and has the same problem on macOS.
- **Opening the project around a folder chosen inside it:** kinder, but a guess at what was meant.
- **Requiring the `.debussy` extension to open:** a renamed project would not open, and a folder named so need not be one.
- **Unpacking an archive named on the command line:** it would go to the projects folder, which the command does not name, and
  a script with `--export` would leave another copy there each time.

## Consequences

- `debussy <folder>` on macOS no longer leaves a `lock` file in a folder that is no project, and no longer creates a project inside another.
- `--export` on the command line may still write inside a project, as before: its path was typed, not picked.
- A folder with another program's `project.json` still gets an empty `lock` file before it is refused.
- A project cannot be created in a folder that itself is in a folder named `*.debussy`.
