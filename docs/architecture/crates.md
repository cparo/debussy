# Crates

## Crate map

Every crate lives at `crates/<name>/`. Modules within each crate are listed in that crate's
RustDoc, not here ([ADR-0026](../adrs/0026-the-workspace-is-split-into-seventeen-crates-in.md)).

| Crate | Kind | Holds |
|---|---|---|
| `audio_buffers` | real-time core | Sample blocks, preallocated block pools, lock-free single-producer/single-consumer queues, the sample ring the platform crates share, and the capture ring that keeps input in line with playback |
| `dsp` | real-time core | Resampling, FFT, dither, filter and oscillator primitives |
| `modulation` | real-time core | Modulation sources as plain DSP primitives: the LFO, the ADSR envelope and tempo-sync arithmetic ([ADR-0118](../adrs/0118-modulation-sources-live-in-a-new-real-time-core.md)) |
| `midi` | real-time core | MIDI 1.0 channel messages, fixed-capacity, frame-stamped event buffers, and the live-input queue and its stamping ([ADR-0143](../adrs/0143-event-ports-carry-midi-1-0-channel-messages.md)) |
| `audio_effects` | real-time core | The built-in effect nodes, built from `dsp` and `modulation`: mixer, filters, equaliser, dynamics, amplifier, delay, reverb, chorus, flanger, and the registry by kind id |
| `instruments` | real-time core | The built-in instrument nodes, which turn events into audio (the synthesizer), and the registry by kind id ([ADR-0147](../adrs/0147-instruments-are-their-own-node-kind.md)) |
| `signal_graph` | real-time core | The processing graph: nodes, typed ports, cycle rules, processing plans, delay compensation, panning and summing |
| `audio_engine` | real-time core | Running a processing plan each block: transport, clip playback from streamed buffers, recording capture, input monitoring, offline rendering |
| `audio_analysis` | core | Waveform summaries and spectrogram data |
| `engine_bridge` | core | The project as the engine runs it: routing kept in step with the processing graph, tracks as clip renderers ([ADR-0054](../adrs/0054-a-new-engine-bridge-crate-keeps-the-running-graph.md)) |
| `project_model` | core | Tracks, clips, routing, edits as undoable commands, named versions |
| `wav_files` | core | WAV and RF64 reading and writing over `Read`, `Write` and `Seek` |
| `platform_interfaces` | core | The traits a platform implements: audio devices, compressed-audio codecs, MIDI devices |
| `disk_streaming` | I/O | Read-ahead of project audio from disk into buffers for `audio_engine`, and writing recorded takes to disk |
| `project_storage` | I/O | The project bundle: `project.json`, versions, migrations, crash-safe saving, cleanup |
| `import_export` | I/O | Import (decode, resample, split into mono files) and export (render, dither, encode) |
| `macos_platform` | platform | `platform_interfaces` for macOS: `cpal` devices, AudioToolbox codecs and CoreMIDI devices |
| `windows_platform` | platform | `platform_interfaces` for Windows: `cpal` devices, Media Foundation codecs, folders and free space; MIDI devices that report they are not available |
| `debussy_ui` | UI | The `iced` user interface |
| `debussy` | binary | The application: wires the platform, engine, storage and UI together |
| `realtime_guard` | test support | The real-time guard (see `docs/architecture/engine.md` "Real-time thread") |
| `xtask` | tooling | Repository tasks (see `docs/architecture/tooling.md` "Repository tasks (xtask)") |

## Dependency rules

- A crate may depend only on crates of its own kind or of a kind above it in this order: real-time
  core, core, I/O, platform and UI, binary. Within a kind, dependencies must not form a cycle.
- Real-time core crates must depend on no third-party crate other than `thiserror`.
- Only the platform crates, `macos_platform` and `windows_platform`, may contain platform-specific
  code or depend on `cpal`. Only `macos_platform` may depend on Apple frameworks, and only
  `windows_platform` on the `windows` crate.
- The one exception is `project_storage`'s `files` module, which may ask `cfg!(windows)` whether a
  directory can be synced and which errors mean that another program holds a file. It uses `std`
  alone ([ADR-0193](../adrs/0193-saving-on-windows-syncs-files-but-not-folders-and.md)).
- The platform crates must not depend on each other, and no type of `cpal` or of a system's
  bindings may cross their interfaces. Device code they share belongs in `audio_buffers`, and is
  limited to the sample ring ([ADR-0189](../adrs/0189-windows-code-lives-in-a-windows-platform-crate.md)).
  `audio_buffers` also holds the capture ring built on it, which only `windows_platform` uses
  ([ADR-0208](../adrs/0208-recorded-input-is-kept-in-line-by-counting-frames.md)).
- Only `debussy` may depend on a platform crate: on each for its own target only, named in one
  module, `crates/debussy/src/platform.rs`, that picks by target ([ADR-0189](../adrs/0189-windows-code-lives-in-a-windows-platform-crate.md)).
- On another system than its own, a platform crate is empty: its root and its tests carry
  `#![cfg(target_os = …)]`, and its dependencies are for that target.
- `debussy_ui` must not depend on I/O or platform crates; it reaches them through interfaces that
  `debussy` supplies.
- Only `project_storage` may depend on `serde` and `serde_json` ([ADR-0048](../adrs/0048-project-files-are-serialized-with-serde-and-serde.md)).
- `realtime_guard` may be used only as a dev-dependency.
- Each real-time core crate carries the `clippy.toml` required by `docs/architecture/engine.md`
  "Real-time thread".
- `unsafe` code is allowed only in the platform crates and `realtime_guard`. Every other crate sets
  `#![forbid(unsafe_code)]` ([ADR-0026](../adrs/0026-the-workspace-is-split-into-seventeen-crates-in.md)).
- In `macos_platform`, `unsafe` code is confined to its `sys` module; the crate sets
  `#![deny(unsafe_code)]` and only `sys` allows it ([ADR-0051](../adrs/0051-audiotoolbox-codecs-use-objc2-bindings-unsafe.md)).
- In `windows_platform`, `unsafe` code is confined to its `sys` module in the same way, and only for
  Media Foundation, device properties, thread priority, timers and attaching to a console, with the
  COM, memory and handle calls these need. The crate uses `windows` 0.62, the version `cpal` uses
  ([ADR-0191](../adrs/0191-windows-apis-use-the-windows-crate-with-unsafe.md)).
- The one exception is `audio_buffers`' queue module: the crate sets `#![deny(unsafe_code)]` and
  only that module allows it ([ADR-0028](../adrs/0028-unsafe-is-allowed-in-audio-buffers-queue-module.md)).
