# ADR-0194 — One file name rule holds on every system, and an archive's project name is cleaned on unpack

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #237
- **Architecture:** [File names](../architecture/project.md#file-names)

## Context

Audio file names in a project, and entry names in an archive, are untrusted input. They were checked
for directory parts, `\`, `:`, hidden names and length
([ADR-0049](0049-saved-projects-use-their-own-format-types-crash.md),
[ADR-0141](0141-a-project-archive-is-a-plain-zip-of-the-bundle.md)). Windows has more names that are
dangerous or do not work: `NUL.wav` is a device, `a.wav.` is stored as `a.wav`, and `a?.wav` cannot be
made. Windows and most Macs also take `Vox.wav` and `vox.wav` for one file. Projects must open on
both systems. This was put to the developer (`flag-risk`, tag `security`).

## Decision

- **One rule on every system.** Wherever a file name in `audio/` was checked, it is now also refused
  if it holds a control character or one of `< > " | ? *`, ends in a dot or a space, or is a Windows
  device name with or without an extension. The earlier checks and limits stay.
- **Names that differ only by case are refused** within a project, a recording marker and an archive.
- **An archive's project folder name is cleaned, not refused.** The user chose that name, perhaps on a
  Mac, where `What?.debussy` is fine. A forbidden character becomes `_`, and a device name gets a `_`
  before it. Path parts and hidden names are still refused.

Debussy's own names have only letters, digits, spaces, `-` and `_` before a number and the extension,
so none of them is refused.

## Alternatives considered

- **The stricter rule on Windows only:** a project could be saved on a Mac that no Windows PC opens,
  and the checks would be tested on one system at a time.
- **Rename bad audio files while loading:** changes a project's files before it is known to be valid.
- **Refuse archives with such a project name:** the sender would have to rename the project and send it
  again, for a name that is never used as written.

## Consequences

- A project or archive edited by hand to use such an audio file name opened before on macOS and is now
  refused. The message names the file.
- A cleaned project appears under a slightly different name from the one sent.
- The saved format does not change.
