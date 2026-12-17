# ADR-0192 — Windows folders and free space come from Windows Runtime classes, and settings stay in local app data

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #236
- **Architecture:** [Folders](../architecture/platform.md#folders)

## Context

`windows_platform::folders` must say where projects and settings go and how much space a volume has
free, as `macos_platform::folders` does. The usual calls, `SHGetKnownFolderPath` and
`GetDiskFreeSpaceExW`, need `unsafe`, and are not among the APIs
[ADR-0191](0191-windows-apis-use-the-windows-crate-with-unsafe.md) allows it for. It points folders
and free space at Windows Runtime classes, untested at the time.

## Decision

- **Folders** come from `Windows.Storage.UserDataPaths`, the signed-in user's known folders. Projects
  go in `Debussy` in the Music folder, wherever the user has moved it. The settings file is
  `Debussy\settings.json` in the local app data folder (`%LOCALAPPDATA%`).
- **Free space** is the property `System.FreeSpace` of the folder asked about, read through
  `StorageFolder`. It is read on a thread of its own, since waiting for a Windows Runtime operation
  can deadlock on a window's thread.
- If Windows does not answer, the lookup gives `None`, as on macOS: no settings folder stops the
  start with an error, and no free space refuses to unpack an archive. Nothing is guessed.
- **`lame`** is looked for nowhere on Windows until #242 decides how.

## Alternatives considered

- **`unsafe` for the two Win32 calls:** shorter and better known, but it needs approval for a new
  use, and the safe classes give the same answers in the tests on the Windows runner.
- **Environment variables (`USERPROFILE`, `LOCALAPPDATA`):** no API call, but `USERPROFILE\Music` is
  wrong for a user who moved their Music folder.
- **Roaming app data for settings:** Windows can copy it to the user's other PCs, and the settings
  hold this PC's audio device and MIDI ports.
- **No limit on unpacking when the free space is unknown:** weakens the check that stops an archive
  from filling the disk.
- **The `windows-collections` crate as a direct dependency:** it names the list type the property
  query takes, but the compiler infers that type, so no further dependency is needed.

## Consequences

- The Windows tests compare the free space with what .NET reports for the same volume, and the
  settings folder with `LOCALAPPDATA`.
- The lookups depend on Windows Runtime storage classes, which a stripped-down Windows may lack.
- Once a Windows release ships, moving the settings file needs a migration.
