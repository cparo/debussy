# ADR-0224 — The Windows zip holds one folder and is run in CI, and unfinished notes stop a release

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #245
- **Architecture:** [Releases](../architecture/platform.md#releases)

## Context

The plan for the first Windows release ([ADR-0222](0222-the-windows-zip-is-made-with-windows-own-tar.md),
[ADR-0223](0223-one-job-publishes-a-release-once-both-systems-zips.md)) leaves open how the zip is laid out, how it is proved without a
tag, and what happens to the release notes' line on the Windows version tested, which only a person with a PC can fill in.

## Decision

- The zip holds one folder, `Debussy`, with `debussy.exe`, `THIRD-PARTY-NOTICES.txt`, `LICENSE-MIT` and `LICENSE-APACHE`, named as on macOS.
- `crates/debussy/windows/check_zip.ps1` reads the zip with .NET, compares its file names, unpacks it into a new folder, and imports and
  exports a WAV with the program there. CI runs it on every pull request, on the release build its other tests ran, and the release
  workflow runs it before handing the zip on.
- A crate without a licence file gets the standard BSL-1.0 text if its expression offers neither MIT nor Apache-2.0. The text is
  `crates/xtask/licences/BSL-1.0.txt`.
- The release workflow stops at its first job if the notes contain `TO BE FILLED IN`.

## Alternatives considered

- **The files at the top of the zip:** Windows' own "Extract All" makes a folder, but other tools would scatter four files.
- **The version in the folder's name:** a shortcut to the program would break with every new version.
- **Building the release again for the zip in CI:** twice the time, for the same program.
- **Only a reminder to finish the notes:** a tag pushed too early publishes at once, and a release that people have downloaded cannot
  be taken back.

## Consequences

- CI takes a little longer on Windows.
- Notes that mean those words for another reason have to say it differently.
- The zip is not checked on Windows 10, or on a PC without developer tools. That is on the list for #245.
