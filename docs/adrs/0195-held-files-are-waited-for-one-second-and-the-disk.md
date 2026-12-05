# ADR-0195 — Held files are waited for one second, and the disk decides which names are one file

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #237
- **Architecture:** [File names](../architecture/project.md#file-names)

## Context

[ADR-0193](0193-saving-on-windows-syncs-files-but-not-folders-and.md) says held files are tried again
for a bounded time, and [ADR-0194](0194-one-file-name-rule-holds-on-every-system-and-an.md) that names
differing only by case are refused. Building them raised questions neither answers, and showed four
faults, each reproduced in a test on macOS first:

- Cleanup compared names exactly, so it deleted the audio of a project that said `vox.wav` where the
  disk said `Vox.wav`. On an HFS+ disk, which stores accents in another form, it would delete any
  take with an accent in its name.
- Recording two tracks named `Vox` and `vox` at once failed, as both takes got one name.
- One stray file that could not be deleted kept a project from opening.
- A deleted version whose file could not be removed was forgotten. It came back on the next open, or,
  if a new version had taken its name, the two files made the whole project refuse to open.

## Decision

- **Waiting:** 10 ms, doubling to at most 100 ms, and one second in all for one save, opening, cleanup
  or archive, however many files it touches. It applies to the Windows errors 5, 32, 33, 145 and 303.
- **Deleted versions** are forgotten only once their file is gone. Until then each save tries again and
  reports the failure after saving all else, and closing the project tries once more.
- **Cleanup is best effort.** It asks the file system which file a used name reaches when the name is
  not listed as written, and also keeps files that differ from it only by case.
- **Names differing only by case are accepted where `audio/` holds a file of each name.** Only a
  case-sensitive disk can, and Debussy itself made such projects there: the rule for what shipped in a
  release is that it keeps working. An archive of one is not written, since it could not be opened.
  A recording marker is read the same way, so takes a crash cut off there are still recovered, not
  deleted with the marker.
- **New names** differ by more than case from every file in `audio/` and from each other. They use a
  looser comparison than the refusals do (`ß` and `ss` count as one), as some disks do.

## Alternatives considered

- **Refuse every pair that differs only by case:** simpler, but a project recorded on a case-sensitive
  Mac disk would stop opening.
- **A full Unicode case folding and normalization table:** each file system has its own, so it would
  still need to be asked. `str::to_lowercase` and `canonicalize` need no table.
- **Record deletions that failed in the bundle,** so that a version cannot come back even after a
  crash: a new file in the saved format, for a file held through every later save and closing.

## Consequences

- A version's file held from its deletion until the project has closed still brings the version back.
  Whether to record deletions is left to #251.
- On a case-sensitive disk, a project using two such names can be neither archived nor copied to an
  ordinary disk. Recording or importing the audio again gives names that work.
