# Platform Integration

## Supported systems

Debussy supports macOS on Apple silicon, and Windows on x86-64 from Windows 10 version 22H2 (build
19045) on; no feature may require a newer Windows. Windows audio goes through WASAPI, for playback
and recording. Intel Macs are not supported ([ADR-0188](../adrs/0188-debussy-supports-windows-10-22h2-and-later-on-x86.md)).

Each system has its own platform crate, `macos_platform` or `windows_platform`, and its own rules
below where the two differ (see `docs/architecture/crates.md` "Dependency rules").

## Compressed audio codecs

MP3 decoding, and AAC and FLAC encoding and decoding, must go through the system's own codecs, from
inside its platform crate: Apple's AudioToolbox on macOS, and Media Foundation on Windows. No crate
implementing these codecs may be added. MP3 is encoded by a host-installed `lame` ([MP3 export](import-export.md#mp3-export))
([ADR-0024](../adrs/0024-compressed-codecs-go-through-audiotoolbox-and-mp3.md), [ADR-0129](../adrs/0129-mp3-export-runs-a-host-installed-lame-as-a.md)).

The macOS codecs call AudioToolbox's `ExtAudioFile` through the `objc2-audio-toolbox` bindings,
decoding in the application process and never on the real-time thread. A decoded file is untrusted: one
whose format is not MP3, AAC or FLAC, or that reports more than 2 channels, a sample rate outside
8–384 kHz or more than 24 hours, is refused, and a decode that runs past 24 hours stops with an
error. Every AudioToolbox status is checked ([ADR-0051](../adrs/0051-audiotoolbox-codecs-use-objc2-bindings-unsafe.md)).

The Windows codecs decode in the application process under the same rules and limits, checking every
result. Before Media Foundation sees a file, `windows_platform` opens it, keeps others from writing
to it, and identifies it from its own bytes as MP3, FLAC, or AAC in ADTS or in MPEG-4 with one audio
track, no video and no data in other files; anything else is refused. Media Foundation is given that
open file as a stream, never a path or URL, and is started without its network code. The file is closed
when its decoder or encoder is dropped, whatever Media Foundation still holds. Only the parser
for the identified format is used, from a library in the system folder, and only a decoder from
`msauddecmft.dll`, `mp3dmod.dll` or `msflacdecoder.dll` there
([ADR-0198](../adrs/0198-windows-codecs-go-through-media-foundation-in.md), [ADR-0200](../adrs/0200-media-foundation-reads-a-file-debussy-holds-open.md)).
FLAC export is offered on Windows only while its encoder passes the round-trip tests
([ADR-0201](../adrs/0201-flac-export-on-windows-is-offered-only-while.md)).

No program may be linked to Media Foundation: `windows_platform::sys` loads it when a codec is first
asked for. Where it is missing, as on Windows N editions, WAV still works, and the codecs say
why they do not. AAC is written after 2112 frames of silence, and the file, branded `M4A `, has an
`iTunSMPB` comment giving that delay, the padding and the length; decoding drops what that comment, or an edit list of one
entry, marks as not audio ([ADR-0199](../adrs/0199-media-foundation-is-loaded-when-first-used-and-aac.md)).

## Folders

The paths of the app's folders and files (the home folder, the projects folder, the settings file,
and the folders searched for `lame`), and the free space of a volume, come from the `folders` module of the system's
platform crate; no other crate names a system's folder. ([ADR-0098](../adrs/0098-projects-live-in-music-debussy-and-open-lists-them.md))

On Windows, projects go in `Debussy` in the user's Music known folder, the settings file is
`%LOCALAPPDATA%\Debussy\settings.json`, and `lame` is searched for nowhere. Folders and free space
are read through Windows Runtime classes; when Windows does not answer, the lookup has no result and
nothing is assumed in its place
([ADR-0192](../adrs/0192-windows-folders-and-free-space-come-from-windows.md)).

## Audio device I/O

Audio devices are opened, enumerated and streamed through `cpal`, used only inside the platform
crates and only behind Debussy's own audio I/O interface. No other crate may depend on `cpal` ([ADR-0009](../adrs/0009-audio-device-i-o-uses-cpal-behind-our-own.md)).
Each platform crate has its own `cpal` code; the ring below is the only device code they share, and
it is `audio_buffers::SampleRing` ([ADR-0189](../adrs/0189-windows-code-lives-in-a-windows-platform-crate.md)).

On macOS, a duplex stream is a `cpal` input stream and output stream on the same device. The input
callback pushes samples into a lock-free ring of 4 buffers; the output callback takes one buffer's worth
(silence for any shortfall) and runs the audio callback with both. The input latency reported
includes the frames waiting in the ring ([ADR-0052](../adrs/0052-a-duplex-stream-is-two-cpal-streams-joined-by-a.md)).

A device states its own rate if the system converts other rates for it; its buffer sizes are then
those at that rate, and last as long at any other. A system's buffer larger than the one a stream was
opened with reaches the audio callback in blocks no larger than that one
([ADR-0205](../adrs/0205-windows-audio-and-midi-share-the-performance.md)).

## Windows audio output

Outputs go through `cpal`'s WASAPI host, always in shared mode. A stream runs at the device's own
period, about 10 ms, at any rate: that period is the buffer size listed, asked for and reported.
A project at another rate than the device's is converted by Windows'
resampler, and the app says so on the status line and in the device menu. Recording at another rate
than the input's own must be refused, naming both rates and the Windows setting to change
([ADR-0202](../adrs/0202-windows-audio-runs-in-shared-mode-at-its-own.md)).

Each audio thread registers itself with MMCSS as "Pro Audio", once, at the start of its first
callback; nothing else Debussy does there is a system call. `avrt.dll` is loaded when a stream is
opened and is never linked. If it is missing or Windows refuses, the stream runs on at a normal
priority. The registration ends when the stream does, on that thread. `cpal`'s `realtime` feature
must stay off
([ADR-0203](../adrs/0203-windows-audio-threads-register-with-mmcss-once-on.md)).

A stream is lost, and its engine rebuilt ([Files and devices](user-interface.md#files-and-devices)),
when its device goes or its format is changed in Sound settings. One opened because its device is
the default output, and not because the user chose it, is lost too when another device becomes the
default. A panic in `cpal` while listing or opening devices is an error, and leaves out a device that
was being read; `windows_platform` does not compile with `panic = "abort"`
([ADR-0204](../adrs/0204-a-windows-stream-that-was-not-chosen-stops-when.md)).

## Windows audio input

An output and an input are offered as one device when they have the same container id and the same
adapter name, one entry for each such pair; any other output or input is offered alone
([ADR-0206](../adrs/0206-windows-offers-one-device-for-each-output-and.md)). An entry's id is the
output's id, `+`, and the input's id. Its rates, its period and whether it is the default are the
output's. A saved id means the entry that has it, or else the first with the same output
([ADR-0207](../adrs/0207-endpoints-are-paired-by-container-and-adapter-name.md)).

A device records only at the rate its input is set to in Windows. The input and output streams are
joined by `audio_buffers::capture_ring`. The input latency is the output callback's time minus the
device's capture time of the first frame read. From when reading begins, that frame's distance from the
playback must stay the same whatever either stream misses: missing input is silence, and input that
came late, or during a pause in the output, is discarded. Timestamps must not be averaged or smoothed,
nothing is resampled, and latency is not measured from recorded sound. Only if input keeps falling
short, or piling up, is the place to read from chosen again. The input kept waiting may grow then, and
must not shrink again while the stream runs
([ADR-0208](../adrs/0208-recorded-input-is-kept-in-line-by-counting-frames.md)).

Opening a device with its inputs returns once input is being read, or fails after 2 s. An input that gives
nothing for 500 ms of playback stops the stream. If only the inputs cannot be opened, the device is
opened without them and the status line says why, naming the Windows setting when that is microphone
access or the input's rate. The input is opened by its id, never as the default input
([ADR-0209](../adrs/0209-a-windows-input-that-cannot-be-used-leaves.md)).

## MIDI devices

On macOS, MIDI endpoints are listed, followed and opened through CoreMIDI, used only inside
`macos_platform` through `objc2-core-midi`, and only behind `platform_interfaces`' MIDI device
interface. The process has one CoreMIDI client, never disposed, made on a thread of its own that runs a
`CFRunLoop` for its setup notifications. Its ports use the Universal MIDI Packet MIDI 1.0
protocol. An endpoint is identified by its CoreMIDI unique ID. An open input reconnects by itself
when its endpoint returns, and reports a stopped stream while it is gone; an output looks its
endpoint up on every send and fails while it is offline. A stream's audio callback is given its
host time, in the same nanoseconds as MIDI timestamps; on macOS a `cpal` stream instant is that
clock. On Windows the clock is the performance counter, cut to whole units of 100 ns before it is
made nanoseconds, as in a `cpal` stream instant; every host time there is made in
`windows_platform`'s `clock` module ([ADR-0205](../adrs/0205-windows-audio-and-midi-share-the-performance.md)).

MIDI input is untrusted. Only MIDI 1.0 channel voice messages that `midi::Message` accepts are
kept; system messages, SysEx, utility and MIDI 2.0 messages, and invalid or truncated ones are
dropped. Each input's queue to the audio thread holds 1024 messages; what does not fit is dropped.
Every dropped message is counted and the count is readable from the input. Timestamps are clamped
when stamped (see `docs/architecture/engine.md` "Live MIDI input"). No input causes a panic
([ADR-0146](../adrs/0146-midi-devices-use-coremidi-through-objc2-core-midi.md)).

## Windows MIDI devices

MIDI endpoints are listed, followed and opened through the Windows Runtime's `Windows.Devices.Midi`
and `DeviceWatcher`, used only inside `windows_platform`. An endpoint's id is its Windows device id
([ADR-0210](../adrs/0210-windows-midi-goes-through-the-windows-runtime-with.md)). One thread follows
the endpoints, opens the ports and closes them; no other may wait for Windows to do so. An endpoint
has one port, open while any input or output on it is, and opened again when the endpoint returns. A
port that cannot be opened is tried again for as long as it is wanted, and why is reported once by
`take_error` and shown on the status line
([ADR-0213](../adrs/0213-windows-midi-ports-are-opened-in-the-background.md)).

Input bytes are parsed as a MIDI cable's are, running status included, under the rules above: a system
message, a message cut short and a run of stray data bytes are one drop each. A message's host time
is its timestamp added to the host time at which its port had been opened. If that is after the
message reached Debussy or more than 10 ms before, it is the time it got there. The origin must not be
moved while the port is open
([ADR-0212](../adrs/0212-windows-midi-input-times-come-from-a-fixed-origin.md)).

Output is sent by one thread, which waits on a high-resolution timer and sends each message when it is
due, in order of due time and then of arrival, and never early. At most 16,384 messages wait, the last
quarter being only for those that end a note or a hold. Closing an output sends what it has waiting at
once and in order, without its note-ons, and waits up to 1 s for that. What waits for a port that fails
or goes away is dropped, and each output on it is told once
([ADR-0211](../adrs/0211-one-thread-sends-windows-midi-when-it-is-due-and.md)).

## App bundle

Debussy ships as `Debussy.app`, assembled by `cargo xtask bundle` from the release `debussy`
binary and `crates/macos_platform/bundle/Info.plist`, with the licence notices in
`Contents/Resources` (see [Releases](#releases)), and signed ad hoc. Its bundle identifier is
`io.github.cparo.debussy`. The `Info.plist` exports the type `io.github.cparo.debussy.project`, the
[project bundle](project.md#project-bundle) with extension `debussy`, conforming to
`com.apple.package` and `public.composite-content`, and claims it as the type's owner and editor
([ADR-0131](../adrs/0131-debussy-ships-as-a-debussy-app-bundle-that.md)).

## Windows program

Debussy ships for Windows as one program, `debussy.exe`, for x86-64, in a folder with the licence
notices (see [Releases](#releases)). It is not signed and has no installer.

Its icon and its version details are written by `debussy`'s `build.rs` as a resource file, with the
standard library only, and given to the linker for the program alone. `build.rs` goes by the target, and
does nothing for another. The version is the workspace's
([ADR-0219](../adrs/0219-debussy-exe-gets-its-icon-and-version-details-from.md)).

The icon is `crates/debussy/windows/debussy.ico`, made from the logo, `debussy.svg`. The `README.md`
beside it says how, and a changed logo needs a new icon
([ADR-0220](../adrs/0220-the-windows-icon-is-the-logo-in-orange-on-a-dark.md)).

Programs for Windows have the Visual C++ runtime linked in, set by `.cargo/config.toml`; a `RUSTFLAGS`
variable replaces that setting and must not be set. `debussy.exe` may be linked only to libraries that
every supported Windows has, which leaves out Media Foundation's and `avrt.dll`
([ADR-0221](../adrs/0221-the-visual-c-runtime-is-linked-into-windows.md)).

## Releases

A release is a `vX.Y.Z` git tag and a GitHub Release with one zip for each system: the
[app bundle](#app-bundle) as `Debussy-<version>-macos-arm64.zip`, and the
[Windows program](#windows-program) as `Debussy-<version>-windows-x86_64.zip`. Both hold the
third-party licence notices. The macOS build is signed ad hoc only, not with a Developer ID and not
notarized ([ADR-0138](../adrs/0138-the-first-release-is-an-unsigned-github-build.md)), and the Windows
build is not signed.

- **Version:** the release version is `version` in the root `Cargo.toml`'s `[workspace.package]`;
  every crate sets `version.workspace = true`, and `cargo xtask check` reports a crate whose
  version differs.
- **Notices:** `THIRD-PARTY-NOTICES.txt` covers every crate reached from `debussy` along normal (not
  build or dev) dependency edges for the target being released, `aarch64-apple-darwin` or
  `x86_64-pc-windows-msvc`, sorted by name and version. Each entry is a header (name, version, licence
  expression) followed by the verbatim contents of the crate's files named `LICENSE*`, `LICENCE*`,
  `COPYING*`, `NOTICE*` or `COPYRIGHT*` and its `license-file`. A crate with none gets the standard text
  of a licence its expression offers: MIT with its authors as copyright holders, else Apache-2.0, else
  BSL-1.0. A crate with none of these fails the bundle unless `OVERRIDES` in
  `crates/xtask/src/notices.rs` gives the reason it needs no text. Debussy's `LICENSE-MIT` and
  `LICENSE-APACHE` sit beside it, in `Contents/Resources` of the app bundle or the Windows folder.
- **Zip:** `cargo xtask bundle --zip` writes the zip for the system it runs on into `target/release`,
  and fails on any processor but the one the name gives. On macOS it runs
  `ditto -c -k --sequesterRsrc --keepParent`. On Windows it runs Windows' own `tar.exe`, by its full path,
  on a folder named `Debussy`, which holds `debussy.exe`, the notices and the two licences and nothing
  else ([ADR-0222](../adrs/0222-the-windows-zip-is-made-with-windows-own-tar.md)).
- **Checking the Windows zip:** CI on every pull request, and the release workflow, run
  `crates/debussy/windows/check_zip.ps1`, which unpacks the zip elsewhere and imports and exports a WAV
  with the program in it
  ([ADR-0224](../adrs/0224-the-windows-zip-holds-one-folder-and-is-run-in-ci.md)).
- **Publishing:** `.github/workflows/release.yml` runs on a pushed `v*` tag. Its first job fails unless
  the tag is `v` followed by the workspace version and `docs/releases/<tag>.md` exists and has no
  `TO BE FILLED IN`. A job for each system then runs the workspace tests and builds the zip. One more job
  needs both. It alone has `contents: write`, it checks out and runs nothing of the project, and it creates
  the GitHub Release titled `Debussy <tag>` with both zips, each named in full, and that file as its notes
  ([ADR-0142](../adrs/0142-release-notices-are-generated-in-xtask-and.md),
  [ADR-0223](../adrs/0223-one-job-publishes-a-release-once-both-systems-zips.md)).

## Documents opened from the Finder

Projects opened from the Finder arrive as an `odoc` Apple Event, read in `macos_platform` by a
handler that `macos_platform::documents::on_open_documents` installs when the application posts
`NSApplicationWillFinishLaunchingNotification`; it must be called before the window's event loop
starts. Each file URL is passed on as a path, and no Apple type crosses the crate's interface.
The Finder sends the event to a running instance of `Debussy.app`; a `debussy` process started
from the binary outside the bundle (`cargo run`, `target/*/debussy`) is not one, so opening a
project from the Finder alongside it launches a separate `Debussy.app` process
([ADR-0132](../adrs/0132-finder-open-document-events-arrive-through-an.md)).
