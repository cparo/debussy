//! An open stream: what runs on its audio threads, what those report without locks, and what the
//! rest of the program sees.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use audio_buffers::{CaptureReader, CaptureWriter};
use cpal::ErrorKind;
use cpal::traits::StreamTrait;
use platform_interfaces::{
    AudioCallback, AudioStream, BlockInput, Error, Latency, StreamConfig, fill_in_blocks,
    take_in_blocks,
};

use crate::clock;
use crate::sys::ProAudio;

/// No error.
const RUNNING: u8 = 0;
/// The device was unplugged or turned off, or its format was changed in Sound settings. Windows
/// reports these alike.
const DEVICE_GONE: u8 = 1;
/// Another device is the default output now, or Windows needs the stream opened again.
const DEVICE_CHANGED: u8 = 2;
/// Anything else.
const FAILED: u8 = 3;
/// No input came for [`SILENT_INPUT`] while the output went on.
const INPUT_SILENT: u8 = 4;

/// The part of a second without input after which the input has stopped: 500 ms, as the app allows
/// an output. Windows gives input every period or so, silent or not.
const SILENT_INPUT: u32 = 2;

/// What the audio threads report to the stream's holder, and to each other.
#[derive(Debug, Default)]
pub(super) struct Shared {
    /// Why the stream stopped: one of the constants above.
    stopped: AtomicU8,
    /// The input latency in the upper half and the output's in the lower, in frames. One value, as
    /// the two are right only for the same callback: one that runs late adds to the first what it
    /// takes from the second.
    latency: AtomicU64,
    /// Whether the callback is being given what is recorded.
    recording: AtomicBool,
    /// Whether the input lost something since its last packet.
    input_lost: AtomicBool,
}

impl Shared {
    /// Records the first error that stops the stream. Glitches it survives are not errors here.
    pub(super) fn stop(&self, error: ErrorKind) {
        let why = match error {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied => return,
            ErrorKind::DeviceNotAvailable => DEVICE_GONE,
            ErrorKind::DeviceChanged | ErrorKind::StreamInvalidated => DEVICE_CHANGED,
            _ => FAILED,
        };
        self.stop_for(why);
    }

    /// Records one of the constants above, unless another is.
    fn stop_for(&self, why: u8) {
        let _ = self
            .stopped
            .compare_exchange(RUNNING, why, Ordering::AcqRel, Ordering::Acquire);
    }

    /// Records an error of the input's stream: as [`Shared::stop`], but a glitch leaves a gap.
    pub(super) fn stop_input(&self, error: ErrorKind) {
        // `cpal` says so on the input's thread, just before the packet after the gap.
        if error == ErrorKind::Xrun {
            self.input_lost.store(true, Ordering::Release);
        }
        self.stop(error);
    }

    /// The error recorded since the last call, if any.
    pub(super) fn take(&self) -> Option<Error> {
        let why = match self.stopped.swap(RUNNING, Ordering::AcqRel) {
            RUNNING => return None,
            DEVICE_GONE => "the device was disconnected, or its settings were changed",
            DEVICE_CHANGED => "Windows changed the audio device",
            INPUT_SILENT => "no more sound came from the input",
            _ => "the device reported an error",
        };
        Some(Error::StreamStopped(why.to_owned()))
    }

    fn set_latency(&self, input: u32, output: u32) {
        let both = u64::from(input) << 32 | u64::from(output);
        self.latency.store(both, Ordering::Release);
    }

    fn latency(&self) -> Latency {
        let both = self.latency.load(Ordering::Acquire);
        Latency {
            input_frames: (both >> 32) as u32,
            output_frames: both as u32,
        }
    }

    /// Waits until the callback is being given input, for `limit` at most. The latency, by which
    /// takes are placed, is known only from then on.
    ///
    /// # Errors
    ///
    /// If the stream stops first, or no input comes.
    pub(super) fn wait_for_input(&self, limit: Duration) -> Result<(), Error> {
        let started = Instant::now();
        while !self.recording.load(Ordering::Acquire) {
            if let Some(error) = self.take() {
                return Err(error);
            }
            if started.elapsed() > limit {
                return Err(Error::Platform("the input gives no sound".to_owned()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }
}

/// Frames in `duration` at `rate`, saturating.
fn frames(duration: Duration, rate: u32) -> u32 {
    (duration.as_secs_f64() * f64::from(rate))
        .round()
        .min(f64::from(u32::MAX)) as u32
}

/// What a duplex stream's output thread reads its input with.
pub(super) struct InputSide {
    reader: CaptureReader,
    channels: usize,
    /// Room for a block's input.
    room: Vec<f32>,
}

/// What runs on the audio thread of a stream with outputs. It is made on another thread, moved to
/// that one, and dropped there once the stream has ended and the thread is leaving.
pub(super) struct OutputThread {
    /// Dropped first, so the rest is freed at the thread's usual priority. `None` if this Windows
    /// has no scheduler for audio.
    priority: Option<ProAudio>,
    shared: Arc<Shared>,
    callback: Box<dyn AudioCallback>,
    input: Option<InputSide>,
    channels: usize,
    max_frames: usize,
    sample_rate: u32,
}

impl OutputThread {
    /// What runs `callback` on a stream opened with `config`, whose input, if it has one, comes from
    /// `reader`.
    pub(super) fn new(
        config: &StreamConfig,
        shared: Arc<Shared>,
        callback: Box<dyn AudioCallback>,
        reader: Option<CaptureReader>,
    ) -> Self {
        let channels = usize::from(config.input_channels);
        OutputThread {
            // Without it audio still runs, at a normal priority.
            priority: ProAudio::load().ok(),
            shared,
            callback,
            input: reader.map(|reader| InputSide {
                reader,
                channels,
                room: vec![0.0; config.buffer_frames as usize * channels],
            }),
            channels: usize::from(config.output_channels),
            max_frames: config.buffer_frames as usize,
            sample_rate: config.sample_rate,
        }
    }

    /// Fills `data`, whatever its size: WASAPI asks for all the room in its buffer, which is two
    /// periods or more at first and about one after that.
    ///
    /// The first call registers the thread with MMCSS, the one system call made here (ADR-0203).
    /// The rest is the callback's, and real-time safe (`docs/architecture/engine.md` "Real-time
    /// thread").
    pub(super) fn run(&mut self, data: &mut [f32], at: cpal::OutputStreamTimestamp) {
        if let Some(priority) = &mut self.priority {
            priority.register();
        }
        let now = clock::nanos_of_instant(at.callback);
        let latency = at.playback.saturating_duration_since(at.callback);
        let output_latency = frames(latency, self.sample_rate);
        let shared = self.shared.as_ref();
        let Some(input) = &mut self.input else {
            shared.set_latency(0, output_latency);
            fill_in_blocks(
                self.callback.as_mut(),
                None,
                data,
                self.channels,
                self.max_frames,
                self.sample_rate,
                now,
            );
            return;
        };
        let asked = data.len() / self.channels.max(1);
        let playback = clock::nanos_of_instant(at.playback);
        if let Some(input_latency) = input.reader.begin(asked, now, playback) {
            shared.set_latency(input_latency, output_latency);
            shared.recording.store(true, Ordering::Release);
        }
        if input.reader.idle_frames() > u64::from(self.sample_rate / SILENT_INPUT) {
            shared.stop_for(INPUT_SILENT);
        }
        let reader = &mut input.reader;
        fill_in_blocks(
            self.callback.as_mut(),
            Some(BlockInput {
                channels: input.channels,
                room: &mut input.room,
                read: &mut |samples| reader.read(samples),
            }),
            data,
            self.channels,
            self.max_frames,
            self.sample_rate,
            now,
        );
    }
}

/// Where an input's samples go.
pub(super) enum InputSink {
    /// To the output's thread, for a duplex stream.
    Output(CaptureWriter),
    /// To the callback itself, in blocks of at most `max_frames`, for a stream without outputs.
    Callback {
        /// The callback.
        callback: Box<dyn AudioCallback>,
        /// The most frames it is given at once.
        max_frames: usize,
    },
}

/// What runs on an input's audio thread, as [`OutputThread`] does on an output's.
pub(super) struct InputThread {
    /// Dropped first, as [`OutputThread`]'s is.
    priority: Option<ProAudio>,
    shared: Arc<Shared>,
    sink: InputSink,
    /// The channels Windows gives.
    channels: usize,
    sample_rate: u32,
}

impl InputThread {
    /// What gives `sink` an input of `channels` channels at `sample_rate`.
    pub(super) fn new(
        channels: u16,
        sample_rate: u32,
        shared: Arc<Shared>,
        sink: InputSink,
    ) -> Self {
        InputThread {
            priority: ProAudio::load().ok(),
            shared,
            sink,
            channels: usize::from(channels),
            sample_rate,
        }
    }

    /// Passes a packet on. The first call registers the thread, as [`OutputThread::run`] does.
    pub(super) fn run(&mut self, data: &[f32], at: cpal::InputStreamTimestamp) {
        if let Some(priority) = &mut self.priority {
            priority.register();
        }
        let lost = self.shared.input_lost.swap(false, Ordering::AcqRel);
        match &mut self.sink {
            InputSink::Output(writer) => {
                // When it was captured, and not when this runs, which may be late.
                let captured = clock::nanos_of_instant(at.capture);
                writer.push(data, self.channels, captured, lost);
            }
            InputSink::Callback {
                callback,
                max_frames,
            } => {
                let latency = at.callback.saturating_duration_since(at.capture);
                self.shared
                    .set_latency(frames(latency, self.sample_rate), 0);
                self.shared.recording.store(true, Ordering::Release);
                take_in_blocks(
                    callback.as_mut(),
                    data,
                    self.channels,
                    *max_frames,
                    self.sample_rate,
                    clock::nanos_of_instant(at.callback),
                );
            }
        }
    }
}

/// A running stream.
pub(super) struct WindowsStream {
    config: StreamConfig,
    shared: Arc<Shared>,
    // Held to keep the streams running. Dropping them waits for their audio threads to end.
    _input: Option<cpal::Stream>,
    _output: Option<cpal::Stream>,
}

impl WindowsStream {
    /// `input` and `output`, opened with `config` and reporting to `shared`.
    pub(super) fn new(
        config: &StreamConfig,
        shared: Arc<Shared>,
        input: Option<cpal::Stream>,
        output: Option<cpal::Stream>,
    ) -> Self {
        let mut config = config.clone();
        // The period Windows runs it at, whatever was asked for: that of the stream that runs the
        // callback.
        if let Some(stream) = output.as_ref().or(input.as_ref())
            && let Ok(period) = stream.buffer_size()
            && period > 0
        {
            config.buffer_frames = period;
        }
        WindowsStream {
            config,
            shared,
            _input: input,
            _output: output,
        }
    }
}

impl AudioStream for WindowsStream {
    fn config(&self) -> &StreamConfig {
        &self.config
    }

    fn latency(&self) -> Latency {
        self.shared.latency()
    }

    fn take_error(&mut self) -> Option<Error> {
        self.shared.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_buffers::{CaptureFormat, capture_ring};
    use cpal::{InputStreamTimestamp, OutputStreamTimestamp, StreamInstant};
    use platform_interfaces::{Buffers, DeviceId};
    use realtime_guard::assert_realtime;
    use std::sync::Mutex;

    /// Notes each block's frames and host time, and plays 0.5.
    struct Recorder(Arc<Mutex<Vec<(usize, u64)>>>);

    impl AudioCallback for Recorder {
        fn process(&mut self, buffers: Buffers<'_>) {
            buffers.output.fill(0.5);
            if let Ok(mut blocks) = self.0.lock() {
                blocks.push((buffers.frames, buffers.host_nanos));
            }
        }
    }

    #[test]
    fn test_run_fills_a_first_buffer_of_two_periods_in_blocks() -> Result<(), String> {
        let config = StreamConfig {
            device: DeviceId("x".into()),
            sample_rate: 48_000,
            buffer_frames: 480,
            input_channels: 0,
            output_channels: 2,
        };
        let shared = Arc::new(Shared::default());
        let blocks = Arc::new(Mutex::new(Vec::new()));
        let recorder = Box::new(Recorder(Arc::clone(&blocks)));
        let mut thread = OutputThread::new(&config, Arc::clone(&shared), recorder, None);
        let at = OutputStreamTimestamp {
            callback: StreamInstant::new(5, 0),
            playback: StreamInstant::new(5, 22_000_000),
        };
        let mut data = vec![0.0; 1056 * 2];
        // On a thread of its own, as it changes the thread's priority.
        let data = std::thread::spawn(move || {
            thread.run(&mut data, at);
            data
        })
        .join()
        .map_err(|_| "the thread panicked")?;
        assert!(data.iter().all(|&s| s == 0.5));
        let blocks = blocks.lock().map_err(|e| e.to_string())?;
        let second = 5_000_000_000;
        assert_eq!(
            *blocks,
            [
                (480, second),
                (480, second + 10_000_000),
                (96, second + 20_000_000)
            ]
        );
        assert_eq!(shared.latency().output_frames, 1056);
        Ok(())
    }

    /// The host time `millis` after 5 s.
    fn instant(millis: u64) -> StreamInstant {
        StreamInstant::new(5 + millis / 1000, (millis % 1000) as u32 * 1_000_000)
    }

    /// Keeps the first channel of what it is given.
    struct Tape(Arc<Mutex<Vec<f32>>>);

    impl AudioCallback for Tape {
        fn process(&mut self, buffers: Buffers<'_>) {
            assert_eq!(buffers.input_channels, 2);
            buffers.output.fill(0.0);
            if let Ok(mut tape) = self.0.lock() {
                tape.extend(buffers.input.iter().step_by(2));
            }
        }
    }

    /// The two threads of a stereo duplex stream at 48 kHz in periods of 480 frames, on an input of
    /// three channels, with what is reported and recorded.
    fn duplex() -> (InputThread, OutputThread, Arc<Shared>, Arc<Mutex<Vec<f32>>>) {
        let tape = Arc::default();
        let (input, output, shared) = duplex_with(Box::new(Tape(Arc::clone(&tape))));
        (input, output, shared, tape)
    }

    /// The two threads of [`duplex`], giving `callback` what is recorded.
    fn duplex_with(callback: Box<dyn AudioCallback>) -> (InputThread, OutputThread, Arc<Shared>) {
        let config = StreamConfig {
            device: DeviceId("x".into()),
            sample_rate: 48_000,
            buffer_frames: 480,
            input_channels: 2,
            output_channels: 2,
        };
        let (writer, reader) = capture_ring(CaptureFormat {
            channels: 2,
            sample_rate: 48_000,
            packet_frames: 480,
            block_frames: 480,
        });
        let shared = Arc::new(Shared::default());
        let sink = InputSink::Output(writer);
        let input = InputThread::new(3, 48_000, Arc::clone(&shared), sink);
        let output = OutputThread::new(&config, Arc::clone(&shared), callback, Some(reader));
        (input, output, shared)
    }

    /// Runs `input` and `output` in turns of 10 ms, from the one numbered `from`, with packet `lost`
    /// lost. Sample `i` is `i + 1`. Playback is heard 22 ms after its callback.
    fn take_turns(
        input: &mut InputThread,
        output: &mut OutputThread,
        turns: std::ops::Range<u64>,
        lost: Option<u64>,
        mut each: impl FnMut(u64),
    ) {
        let mut played = [1.0; 960];
        for turn in turns {
            if lost == Some(turn) {
                input.shared.stop_input(ErrorKind::Xrun);
            } else {
                let frame = |i| [(turn * 480 + i + 1) as f32, 0.5, 9.0];
                let packet: Vec<f32> = (0..480).flat_map(frame).collect();
                let at = InputStreamTimestamp {
                    capture: instant(turn * 10),
                    callback: instant(turn * 10 + 13),
                };
                input.run(&packet, at);
            }
            let at = OutputStreamTimestamp {
                callback: instant(turn * 10 + 15),
                playback: instant(turn * 10 + 37),
            };
            output.run(&mut played, at);
            each(turn);
        }
    }

    #[test]
    fn test_duplex_gives_the_callback_its_input_with_a_constant_latency() -> Result<(), String> {
        let (mut input, mut output, shared, tape) = duplex();
        // On a thread of its own, as it changes the thread's priority.
        let seen = Arc::clone(&shared);
        std::thread::spawn(move || {
            take_turns(&mut input, &mut output, 0..100, Some(50), |turn| {
                if turn >= 2 {
                    let latency = seen.latency();
                    // The packet before the last one, which was captured 25 ms ago.
                    assert_eq!((latency.input_frames, latency.output_frames), (1200, 1056));
                }
            });
        })
        .join()
        .map_err(|_| "a thread panicked")?;
        assert!(shared.wait_for_input(Duration::ZERO).is_ok());
        assert!(shared.take().is_none(), "a glitch is not an error");
        let tape = tape.lock().map_err(|e| e.to_string())?;
        // The first callback has too little to begin with, and each packet but the lost one is
        // then in its place.
        for (i, &sample) in tape.iter().enumerate() {
            let frame = (i as f32 + 1.0) - 480.0;
            let lost = (50 * 480..51 * 480).contains(&(i.saturating_sub(480)));
            let expected = if lost { 0.0 } else { frame.max(0.0) };
            assert_eq!(sample, expected, "frame {i}");
        }
        Ok(())
    }

    #[test]
    fn test_an_input_that_stops_without_a_word_stops_the_stream() -> Result<(), String> {
        let (mut input, mut output, shared, _) = duplex();
        let seen = Arc::clone(&shared);
        std::thread::spawn(move || {
            take_turns(&mut input, &mut output, 0..20, None, |_| {
                assert!(seen.take().is_none());
            });
            let mut played = [0.0; 960];
            // Half a second is allowed, however long the pauses between callbacks.
            for turn in 20..70 {
                let at = OutputStreamTimestamp {
                    callback: instant(turn * 1000),
                    playback: instant(turn * 1000 + 22),
                };
                output.run(&mut played, at);
                assert!(seen.take().is_none(), "turn {turn}");
            }
            let at = OutputStreamTimestamp {
                callback: instant(70_000),
                playback: instant(70_022),
            };
            output.run(&mut played, at);
        })
        .join()
        .map_err(|_| "a thread panicked")?;
        let error = shared.take();
        assert!(
            matches!(&error, Some(Error::StreamStopped(m)) if m.contains("the input")),
            "{error:?}"
        );
        Ok(())
    }

    #[test]
    fn test_wait_for_input_gives_the_stream_s_error_or_gives_up() {
        let shared = Shared::default();
        let error = shared.wait_for_input(Duration::ZERO);
        assert!(matches!(error, Err(Error::Platform(m)) if m.contains("no sound")));
        shared.stop_input(ErrorKind::DeviceNotAvailable);
        let error = shared.wait_for_input(Duration::from_secs(60));
        assert!(matches!(error, Err(Error::StreamStopped(_))));
    }

    #[test]
    fn test_an_input_alone_runs_the_callback() -> Result<(), String> {
        let tape = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::new(Shared::default());
        let sink = InputSink::Callback {
            callback: Box::new(Tape(Arc::clone(&tape))),
            max_frames: 100,
        };
        let mut input = InputThread::new(2, 48_000, Arc::clone(&shared), sink);
        std::thread::spawn(move || {
            let at = InputStreamTimestamp {
                capture: instant(0),
                callback: instant(10),
            };
            input.run(&[0.25; 960], at);
        })
        .join()
        .map_err(|_| "the thread panicked")?;
        assert_eq!(*tape.lock().map_err(|e| e.to_string())?, [0.25; 480]);
        assert_eq!(shared.latency().input_frames, 480);
        Ok(())
    }

    #[test]
    fn test_stop_reports_the_first_error_once_and_ignores_glitches() {
        let shared = Shared::default();
        shared.stop(ErrorKind::Xrun);
        shared.stop(ErrorKind::RealtimeDenied);
        assert!(shared.take().is_none());
        for (kinds, words) in [
            // Unplugged, or given another format in Sound settings.
            (
                [ErrorKind::DeviceNotAvailable, ErrorKind::Other],
                "settings",
            ),
            // The default output changed, as `cpal` says it on Windows and elsewhere.
            (
                [ErrorKind::StreamInvalidated, ErrorKind::Other],
                "changed the",
            ),
            (
                [ErrorKind::DeviceChanged, ErrorKind::DeviceNotAvailable],
                "changed the",
            ),
            (
                [ErrorKind::BackendError, ErrorKind::DeviceNotAvailable],
                "reported an error",
            ),
        ] {
            for kind in kinds {
                shared.stop(kind);
            }
            let error = shared.take();
            assert!(
                matches!(&error, Some(Error::StreamStopped(m)) if m.contains(words)),
                "{error:?}"
            );
            assert!(shared.take().is_none());
        }
    }

    /// Plays 0.25 and counts the frames it is given, without allocating or locking, so that the
    /// real-time guard sees only what the audio threads do.
    struct Counter(Arc<AtomicU64>);

    impl AudioCallback for Counter {
        fn process(&mut self, buffers: Buffers<'_>) {
            buffers.output.fill(0.25);
            self.0.fetch_add(buffers.frames as u64, Ordering::Relaxed);
        }
    }

    /// Joins `thread`, which runs audio-thread code under the guard.
    fn join(thread: std::thread::JoinHandle<()>) -> Result<(), String> {
        thread
            .join()
            .map_err(|_| "the audio thread allocated, freed or panicked".to_owned())
    }

    /// The output's thread, its first call and the registration with MMCSS in it included, makes no
    /// allocator call (ADR-0226).
    #[test]
    fn test_output_thread_run_is_realtime_safe() -> Result<(), String> {
        let config = StreamConfig {
            device: DeviceId("x".into()),
            sample_rate: 48_000,
            buffer_frames: 480,
            input_channels: 0,
            output_channels: 2,
        };
        let frames = Arc::new(AtomicU64::new(0));
        let callback = Box::new(Counter(Arc::clone(&frames)));
        let mut thread = OutputThread::new(&config, Arc::default(), callback, None);
        // On a thread of its own, as it changes the thread's priority.
        join(std::thread::spawn(move || {
            let mut data = vec![0.0; 1056 * 2];
            // Two periods and more at first, then one at a time.
            for turn in 0..50 {
                let size = if turn == 0 { 1056 } else { 480 };
                let data = &mut data[..size * 2];
                let at = OutputStreamTimestamp {
                    callback: instant(turn * 10),
                    playback: instant(turn * 10 + 22),
                };
                assert_realtime(|| thread.run(data, at));
            }
            assert!(data.iter().all(|&s| s == 0.25));
        }))?;
        assert_eq!(frames.load(Ordering::Relaxed), 1056 + 49 * 480);
        Ok(())
    }

    /// Both threads of a duplex stream make no allocator call, through a lost packet and an input
    /// that then stops (ADR-0226).
    #[test]
    fn test_duplex_threads_run_are_realtime_safe() -> Result<(), String> {
        let frames = Arc::new(AtomicU64::new(0));
        let (mut input, mut output, shared) = duplex_with(Box::new(Counter(Arc::clone(&frames))));
        // Each on a thread of its own, in turns, as the two run on Windows.
        let (input_turn, output_turn) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        let (to_input, at_input) = input_turn;
        let (to_output, at_output) = output_turn;
        let input = std::thread::spawn(move || {
            let packet = vec![0.5; 480 * 3];
            for turn in at_input {
                if turn == 50 {
                    assert_realtime(|| input.shared.stop_input(ErrorKind::Xrun));
                } else {
                    let at = InputStreamTimestamp {
                        capture: instant(turn * 10),
                        callback: instant(turn * 10 + 13),
                    };
                    assert_realtime(|| input.run(&packet, at));
                }
                if to_output.send(turn).is_err() {
                    return;
                }
            }
        });
        let output = std::thread::spawn(move || {
            let mut played = vec![0.0; 960];
            let mut run = |millis: u64| {
                let at = OutputStreamTimestamp {
                    callback: instant(millis),
                    playback: instant(millis + 22),
                };
                assert_realtime(|| output.run(&mut played, at));
            };
            for turn in 0..100 {
                if to_input.send(turn).is_err() || at_output.recv().is_err() {
                    return;
                }
                run(turn * 10 + 15);
            }
            drop(to_input);
            // The input has stopped: the output goes on, and finds that out.
            for turn in 100..160 {
                run(turn * 10 + 15);
            }
        });
        join(input)?;
        join(output)?;
        assert_eq!(frames.load(Ordering::Relaxed), 160 * 480);
        assert!(shared.wait_for_input(Duration::ZERO).is_ok());
        let error = shared.take();
        assert!(
            matches!(&error, Some(Error::StreamStopped(m)) if m.contains("the input")),
            "{error:?}"
        );
        Ok(())
    }

    /// An input's thread that gives the callback its packets itself makes no allocator call
    /// (ADR-0226).
    #[test]
    fn test_input_thread_run_alone_is_realtime_safe() -> Result<(), String> {
        let frames = Arc::new(AtomicU64::new(0));
        let sink = InputSink::Callback {
            callback: Box::new(Counter(Arc::clone(&frames))),
            max_frames: 100,
        };
        let shared = Arc::new(Shared::default());
        let mut input = InputThread::new(2, 48_000, Arc::clone(&shared), sink);
        join(std::thread::spawn(move || {
            let packet = vec![0.25; 960];
            for turn in 0..50 {
                let at = InputStreamTimestamp {
                    capture: instant(turn * 10),
                    callback: instant(turn * 10 + 10),
                };
                assert_realtime(|| input.run(&packet, at));
            }
        }))?;
        assert_eq!(frames.load(Ordering::Relaxed), 50 * 480);
        assert_eq!(shared.latency().input_frames, 480);
        Ok(())
    }
}
