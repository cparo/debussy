# Recording

## Input monitoring

Each armed track has a monitor toggle, off by default. When on, the track's live input passes
through its part of the processing graph to the outputs ([ADR-0021](../adrs/0021-inputs-can-be-monitored-through-the-software-per.md)).
It does so whenever the track is armed, whether the transport is stopped, playing or recording:
the input channels replace the track's clip playback in its graph source. An armed track without
monitor plays silence while recording and its clips otherwise ([ADR-0078](../adrs/0078-recording-captures-armed-inputs-on-the-real-time.md)).

Monitored input is not delayed for delay compensation; its latency is the device round trip alone ([ADR-0032](../adrs/0032-monitored-input-is-not-delayed-for-delay.md)). The engine bridge marks
the graph sources of armed, monitored tracks live (see [Delay compensation](signal-graph.md#delay-compensation)),
which leaves them undelayed up to the first node that mixes them with playback ([ADR-0136](../adrs/0136-delay-compensation-leaves-live-sources-and-the.md)).

## Click track

The click is mixed into both output channels in the engine's output stage, after the plan and
after the mono fold. It is never part of the plan, the patch board, export or offline render. It
sounds while the transport is playing (and so recording) with the click on, and during a
[count-in](#count-in). Its timeline position
is the playhead minus the plan latency, so it lines up with the playback heard and with recorded
takes as `Take placement` places them. Each output frame sums the sound started at every beat
whose start lies within the sound's length before that frame, so the click depends only on the
timeline position, never on block sizes or seeks. Beats fall on the project grid (see
`docs/architecture/project.md` "Musical time"); the downbeat plays at the click level and other
beats 6 dB below it. The control side sends a new `audio_engine::ClickTrack` when the engine is
built and when the tempo or sound changes; the replaced one is dropped off the real-time thread.

The sounds are three bundled CC0 samples, Block, Click and Stick, in
`crates/engine_bridge/assets/clicks/`. `engine_bridge` decodes the chosen one, folds it to mono,
converts it to the project rate at import quality, peak-normalises it to −1 dBFS and trims its
tail below −60 dBFS. The click on/off switch is session state, like mono listening; the sound and
level (−24 to +6 dB, default 0) are per-machine settings (see `docs/architecture/settings.md`
"Application settings") ([ADR-0083](../adrs/0083-the-click-is-mixed-at-the-output-stage-from.md)).

## Recording alignment

Recorded audio is placed on the timeline shifted by the input and output devices' reported
latencies, so that a take lines up with the playback the performer heard ([ADR-0022](../adrs/0022-the-engine-compensates-recording-and-effect.md)).
The sum of the two must stay the same for as long as a stream runs, as it is read once, when recording
starts; on Windows, see [Windows audio input](platform.md#windows-audio-input).

## Capture

The engine takes the device's interleaved input with each block and deinterleaves it into buffers
allocated when the engine is built; inputs beyond `audio_engine::MAX_INPUTS` are silent. A track
is armed with its graph source, the device input channel for each of its channels, its monitor
toggle, and one take sink per channel. Arming is accepted only while the transport is stopped or
paused, and the replaced set is dropped off the real-time thread. While any track is armed, the
real-time side raises an atomic peak per device input each block, which the control side reads
and clears for the input meters.

Record starts like play, from the playhead, with every other track playing, after any count-in
(see [Count-in](#count-in)). Capture begins with the first frame played, so a take's first frame
is the timeline frame the playhead held then. Stop or pause ends it. The engine publishes that start
frame and the plan's latency at the start for the control side. The real-time thread hands each
block's input to the sinks and does no file I/O. Seeking is refused while recording. Recording
runs from the playhead only; punch and loop recording are not built ([ADR-0078](../adrs/0078-recording-captures-armed-inputs-on-the-real-time.md)).

## Count-in

Record may count in for 0, 1 or 2 bars of the project's meter at its tempo, 1 by default; play
never does. The count-in is session state. Once every feed is primed the transport is
`CountingIn`: the tracks are silent (armed ones as when recording, monitored input still heard),
the playhead holds, and a signed position runs from the playhead minus the count-in to the
playhead. The click sounds at that position minus the plan latency whether or not it is on,
falling on the project grid extended before frame 0, so a count-in from mid-bar stays on the
beat. In the block where the count-in ends, the real-time side runs the count-in's frames, then
the rest of the block as playing with capture starting, so a take's first frame is exactly the
playhead. Stop or pause during the count-in ends the takes with nothing captured, and the empty
take is discarded ([ADR-0084](../adrs/0084-recording-s-count-in-splits-the-block-it-ends-in.md)).

## Writer thread

`disk_streaming`'s recorder writes each take channel to its own new mono 32-bit float WAV file
(see `docs/architecture/project.md` "Stored audio") on one non-real-time thread, `disk-recording`.
Each channel has a pool of 2 seconds of 1024-frame blocks. The real-time side fills a block,
stamps it with its take-relative start frame, and queues it; the writer appends it and returns
the empty block. While a take is written, the writer flushes and syncs each file about once a
second ([ADR-0135](../adrs/0135-takes-interrupted-by-a-crash-are-recovered-from-a.md)).

When the pool is empty because the disk fell behind, the real-time side drops the frames and
counts an overrun in an atomic counter. The writer fills the gap with silence from the stamps, so
the take stays aligned. Overruns are reported like underruns and never stop the transport. When
the take ends, the writer drains its queue, finishes the file, and reports the frames written or
the failure ([ADR-0078](../adrs/0078-recording-captures-armed-inputs-on-the-real-time.md)).

## Take placement

A take's timeline position is its start frame minus the device's input latency, its output
latency, and the plan latency at the start. If that is negative, the clip starts at frame 0 and
its offset into the file is the deficit, so the file keeps every sample. When every file of a
pass has finished, one clip per armed track is added in a single edit: one undo step and one
autosave. The new clip goes on the top layer. An empty take is discarded and its files removed
([ADR-0078](../adrs/0078-recording-captures-armed-inputs-on-the-real-time.md)).

## Take recovery

While a pass is recorded, `recording.json` in the bundle names its tracks and their files (an
audio track's WAV files, or a MIDI track's journal) and the device and MIDI placement latencies at
the start; once capture begins, it adds the start frame and plan latency. It is
written crash-safely like `project.json` and removed once the takes are placed or discarded.

On open, a marker present is read as untrusted input within the limits in `docs/architecture/project.md`
"Loading". Each named file is repaired: its header sizes are rebuilt from the file length, a
partial last frame is cut off, and a file not laid out as the writer lays files out is refused.
The takes are then placed as in [Take placement](#take-placement), with every file's length set
to the shortest, as one undo step that is autosaved before the marker is removed, and the status
line says so.

A MIDI take's journal, `take-<n>.midilog` in `audio/`, is a 16-byte header (magic `DBMIDILG`, a
little-endian `u32` version 1, a `u32` sample rate) and then one 16-byte record per message: a
little-endian `u64` take frame, the status and data bytes (an unused one 0), and five zero bytes.
The writer thread appends each message and syncs the journal as it syncs WAV files and when the
take ends. On open a journal is read as untrusted input; a partial last record is ignored, and a
wrong magic, version or rate, a record that is not one channel message, a frame earlier than the
one before, or more records than the MIDI event limit in `docs/architecture/project.md`
"Loading" drops the take. A recovered MIDI take is the frame after its last message long and is
placed as in [MIDI recording](#midi-recording), in the same step as the audio takes; one identical
to a clip already on its track is not added. A journal is deleted once its take is placed or
discarded; a journal that is gone counts as placed
([ADR-0151](../adrs/0151-midi-takes-are-journaled-to-a-fixed-record-log-so.md)).

A track no longer in the project, whose layout does not match its files, or with a file that
cannot be repaired is skipped; files already used by the project are skipped. A marker that
breaks a limit, has no start (the crash came during the count-in), or leaves nothing to place is
removed, its files are left to cleanup, and the status line says the take could not be
recovered. A bad marker never refuses the bundle
([ADR-0135](../adrs/0135-takes-interrupted-by-a-crash-are-recovered-from-a.md)).

## MIDI recording

An armed MIDI track reads one MIDI input, defaulting to the first one online, and is monitored by
default. Each armed MIDI track opens its own platform input; re-arming keeps it open. Its live
input is played into the track's event source, merged with clip playback while the transport is
stopped or playing; while counting in or recording, the track's clips are muted and only live
input sounds. The engine bridge marks the event source of an armed, monitored MIDI track live, as
for audio in [Input monitoring](#input-monitoring), so its clips are not delay-compensated either
while it is armed and monitored.

While capturing, each live message goes to the take at its frame from the take's first frame.
Messages heard during the count-in are not captured, so a note held from the count-in has no
note-on in the take. The writer thread collects a pass's MIDI messages in memory and in each
take's journal (see [Take recovery](#take-recovery)); a message the
take's queue of 4096 cannot hold is dropped and counted as an overrun. When the pass ends, the
messages become a sequence the take's length long:

- a note-on with velocity 0 is a note-off; a note-off with no note held is ignored;
- a note-on on a channel and pitch already held ends the held note there, and one that would then
  be no frames long is dropped;
- notes still held at the end of the take end there;
- control changes are kept; pitch bend, pressure and program change are dropped.

A MIDI take is placed like an audio take (see [Take placement](#take-placement)), shifted back by
the device's output latency plus one device block, the delay with which live input is stamped,
and the plan latency, instead of the device latency. A take with no notes adds no clip
([ADR-0150](../adrs/0150-midi-tracks-are-recorded-and-monitored-through-a.md)).
