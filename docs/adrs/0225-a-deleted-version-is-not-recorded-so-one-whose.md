# ADR-0225 — A deleted version is not recorded, so one whose file stays held can come back

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-04
- **Issue:** #251
- **Architecture:** [Saving](../architecture/project.md#saving)

## Context

A named version is deleted by deleting its file in `versions/`.
[ADR-0195](0195-held-files-are-waited-for-one-second-and-the-disk.md) forgets a deleted version
only once its file is gone. If another program holds the file, the next save and closing the
project try again. A file that is still held when the project closes, or a crash before it is
removed, brings the version back at the next open. No audio or edit is lost. Recording the
deletion would change the saved format, so it was put to a person in #251.

## Decision

A deletion is not recorded anywhere in the project. A version comes back if its file outlasts
every later save and the closing of the project, and it can then be deleted again.

## Alternatives considered

- **A marker file, such as `versions/<stamp>.deleted`, that opening obeys and then removes:**
  a new file in the project for a rare case, and builds before it would ignore the marker and
  show the version anyway.
- **The deleted versions listed in `project.json`:** a new format version, which every earlier
  build would refuse to open.

## Consequences

- The saved format does not change.
- Rarely, most likely on Windows with a virus scanner or a sync program holding the file, a deleted
  version reappears and has to be deleted again. The release notes for 0.3.0 already say so.
- Recording deletions stays possible later, with a new format version, if this proves common.
