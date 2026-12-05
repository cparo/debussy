# Startup

## Application startup

With a project on its command line, `debussy` opens it, creating it if missing, imports any
`--import` files as new tracks, builds missing waveform summaries, and opens the window, playing
through the chosen output device, which must run at the project rate. With `--export` it renders
the project to a file and exits instead. Command-line import and export stand in until the
interface offers them ([ADR-0057](../adrs/0057-the-first-binary-imports-and-exports-from-the.md)).
Before either, it looks once for a host-installed [`lame`](import-export.md#mp3-export), which every
project opened in that run uses for MP3 export; `--bitrate` sets an `.mp3` export's bit rate
([ADR-0129](../adrs/0129-mp3-export-runs-a-host-installed-lame-as-a.md)).
Opening, including a run with `--import` or `--export`, is refused when another process has the
project open (see [Loading](project.md#loading)); the window's status line says "Cannot open
<name> because it is open in another process.", and the command line exits with an error
([ADR-0133](../adrs/0133-one-process-at-a-time-opens-a-project-enforced-by.md)).

With no arguments, the window opens on a start screen: a sample rate picker (44.1, 48, 88.2 or
96 kHz, 48 kHz by default) and New project, with the Open browser's list beneath. With a project
open, the ≡ menu's New project (⌘N) shows the same panel over the window, with Cancel, and Open
(⌘O) shows the Open browser over it; both need the transport stopped, no track armed and no take
still being saved. New project asks where to save through a save dialog, opened in the
[projects folder](project.md#projects-folder) with the first free `Untitled` name, adds the
`.debussy` extension if missing, and refuses a path that exists.

The Open browser lists the projects folder's projects by name and age ("just now", "5 min ago",
"3 h ago", "12 days ago"), or says the folder has none, writes the projects folder with `~` for the
home folder and the system's separator, and offers Browse… for a project anywhere (see
[Choosing a project](#choosing-a-project)); as a modal it also has Cancel, and Escape or a press
outside it cancels. Opening never creates a project
([ADR-0098](../adrs/0098-projects-live-in-music-debussy-and-open-lists-them.md)).
Asking for the project already open, through the Open browser, Browse… or the Finder, does
nothing but close the browser
([ADR-0133](../adrs/0133-one-process-at-a-time-opens-a-project-enforced-by.md)).

A project opened from the Finder ([Documents opened from the Finder](platform.md#documents-opened-from-the-finder)),
at launch or later, is opened as if chosen in the Open browser, from the start screen or over an
open project, under the same conditions; one asked for before the window starts opens once it
does. This holds only in a `Debussy.app`
process; beside a process started from the bare binary, the Finder opens the project in a new
process instead (see [Documents opened from the Finder](platform.md#documents-opened-from-the-finder)).
The command line ignores the `-psn_`
argument older macOS passes to apps the Finder launches
([ADR-0132](../adrs/0132-finder-open-document-events-arrive-through-an.md)).

Switching saves and closes the open project, then replaces the whole `App`, with its services and
audio output; the tone and scale factor carry over. Opening goes through `debussy_ui`'s `Launcher`
trait, which `debussy` implements, in two steps: everything that can fail happens first, while the
open project still runs, and a failure shows in the status line and leaves it open; only then is
the old `App` dropped and the new one's audio output started
([ADR-0097](../adrs/0097-debussy-starts-without-a-project-and-switches.md)).

## Choosing a project

On macOS, where a project is a package, the Open browser's Browse… is one open dialog filtered to
projects and archives. Where the system shows a project as a plain folder, as Windows does, the Open
browser has `Open folder…`, a folder dialog, and `Open archive…`, an open dialog filtered to archives,
in its place. `debussy` tells the interface which it is; the interface never tests the system
([ADR-0214](../adrs/0214-windows-opens-a-project-with-open-folder-or-open.md)).

A folder without a `project.json` is refused and nothing in it is changed. No project, archive or
export from the window is written inside a project's folder: one named `*.debussy`, or holding a
`project.json` and an `audio` folder. The command line refuses a project path ending in `.zip`,
whether it exists or not
([ADR-0216](../adrs/0216-a-folder-without-project-json-is-left-alone-and.md)).

On Windows every file dialog belongs to the window. `debussy` gives `rfd` the window inside a callback
the interface runs once it is open, and keeps only the dialog made there
([ADR-0218](../adrs/0218-file-dialogs-on-windows-belong-to-the-window.md)).

## Printed messages and startup errors

A release build for Windows opens no console window. It attaches to the console of the process that
started it, if there is one, before anything is printed; output sent to a file or a pipe still goes
there ([ADR-0215](../adrs/0215-a-windows-release-build-has-no-console-and.md)).

Debussy leaves that console just before its window opens. An error or a panic that ends Debussy where
nothing printed can be seen shows in a message dialog, except in a run with `--export` or with options
that are wrong, which ends at once. Every failure ends with a nonzero exit code
([ADR-0217](../adrs/0217-debussy-leaves-the-console-for-its-window-and.md)). What goes wrong while the
window is open goes to the status line.
