# Archives

## Project archives

Share/Archive… writes a project as one zip file, `<name>.debussy.zip`, holding a single top-level
directory `<name>.debussy/` with `project.json`, `versions/*.json` and `audio/*.wav`; `cache/`,
`lock` and `recording.json` are left out. JSON entries are deflated and audio entries stored. The
project is saved first, and the file is written beside its destination and renamed into place.
Only `project_storage` depends on the `zip` crate ([ADR-0140](../adrs/0140-project-archives-are-read-and-written-with-the-zip.md)).

A bundle holding two files whose names differ only by case is not archived ([ADR-0195](../adrs/0195-held-files-are-waited-for-one-second-and-the-disk.md)).

Opening an archive unpacks it into the projects folder under the first free name and then opens
it as any project. A project name that Windows would not accept is cleaned, on every system: a
forbidden character becomes `_`, and a device name gets a `_` before it ([ADR-0194](../adrs/0194-one-file-name-rule-holds-on-every-system-and-an.md)). An archive is refused, leaving nothing behind, unless:

- every entry is that directory, or one of the files or subdirectories above inside it, named
  in UTF-8 with no absolute part, `..`, backslash or repeat, and no two names that differ only by
  case;
- every file name follows [File names](project.md#file-names);
- no entry is a symbolic link or encrypted, and each is stored or deflated;
- it has at most 100,000 entries, each JSON entry is at most 64 MB, and the bytes unpacked, counted
  as they are written and never taken from the headers, stay within the free space on the
  projects folder's volume less 1 GB.

Unpacking goes into a hidden directory in the projects folder, renamed into place once complete
and deleted on any failure; the result then passes the checks in [Loading](project.md#loading)
([ADR-0141](../adrs/0141-a-project-archive-is-a-plain-zip-of-the-bundle.md)).
