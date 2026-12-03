# ADR-0193 — Saving on Windows syncs files but not folders, and waits for files held briefly

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #237
- **Architecture:** [Saving](../architecture/project.md#saving)

## Context

Saving is crash-safe by writing `<file>.tmp`, syncing it, renaming it over the old file and syncing
the directory ([ADR-0049](0049-saved-projects-use-their-own-format-types-crash.md)). On Windows `std`
cannot open a directory as a file, so the last step failed with "Access is denied", and no project
could be created or saved. Microsoft documents flushing (`FlushFileBuffers`) for files and whole
volumes, not for directories.

Windows also refuses to rename or delete a file that another program has open without sharing that
right. Virus scanners, indexers and cloud drives do this for a moment to files just written, which is
exactly when a save renames them.

Platform code belongs in the platform crates
([ADR-0189](0189-windows-code-lives-in-a-windows-platform-crate.md)), but this is a few conditions in
the middle of `project_storage`. Both questions were put to the developer.

## Decision

- **No directory sync on Windows.** Every file is still synced before its rename. NTFS journals
  renames, so after a crash a name holds the old file or the new one, whole. The last renames and
  deletions may be lost: the project is then as it was a moment before.
- **Files held briefly are tried again**, for a short, bounded time, wherever `project_storage`
  creates, renames or deletes a file: saves, settings, archives, unpacking, take recovery and cleanup.
- **`project_storage` may depend on the system in one module**, `files`, through `cfg!(windows)`. It
  uses only `std`: no `unsafe`, and no `windows` crate.

## Alternatives considered

- **Flush the directory all the same:** `std` can open one with `FILE_FLAG_BACKUP_SEMANTICS` and flush
  it, but nothing documented says what that does, so the docs could promise no more than without it.
- **Flush the whole volume:** needs administrator rights, and waits for every other program's data.
- **A `sync` trait that `debussy` supplies:** keeps the boundary pure, but every caller and test
  of `Bundle` would carry a parameter that is one line on each system.
- **Fail at once on a held file:** autosave would report failures the user can do nothing about.
- **Retry without a limit:** a file that is never let go, or a folder without permission, would hang
  the window.

## Consequences

- On Windows a power cut can lose the last change or two that macOS would have kept.
- FAT and exFAT have no journal, so on such a disk a crash during a rename can do more damage. macOS
  has the same weakness there.
- "Access is denied" also means a lack of permission, so a save to a read-only place takes the whole
  waiting time to fail.
- A save runs on the window's thread, so a held file can freeze the window for that time.
- The limit, the errors and what happens when it runs out are in
  [ADR-0195](0195-held-files-are-waited-for-one-second-and-the-disk.md).
