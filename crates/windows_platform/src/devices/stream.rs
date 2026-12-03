//! An open output stream: what runs on its audio thread, what that reports without locks, and what
//! the rest of the program sees.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::time::Duration;

use cpal::ErrorKind;
use cpal::traits::StreamTrait;
use platform_interfaces::{
    AudioCallback, AudioStream, Error, Latency, StreamConfig, fill_in_blocks,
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

/// What the audio thread reports to the stream's holder.
#[derive(Debug, Default)]
pub(super) struct Shared {
    /// Why the stream stopped: one of the constants above.
    stopped: AtomicU8,
    /// Callback to playback, in frames.
    output_latency: AtomicU32,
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
        let _ = self
            .stopped
            .compare_exchange(RUNNING, why, Ordering::AcqRel, Ordering::Acquire);
    }

    /// The error recorded since the last call, if any.
    fn take(&self) -> Option<Error> {
        let why = match self.stopped.swap(RUNNING, Ordering::AcqRel) {
            RUNNING => return None,
            DEVICE_GONE => "the device was disconnected, or its settings were changed",
            DEVICE_CHANGED => "Windows changed the audio device",
            _ => "the device reported an error",
        };
        Some(Error::StreamStopped(why.to_owned()))
    }
}

/// Frames in `duration` at `rate`, saturating.
fn frames(duration: Duration, rate: u32) -> u32 {
    (duration.as_secs_f64() * f64::from(rate))
        .round()
        .min(f64::from(u32::MAX)) as u32
}

/// What runs on a stream's audio thread. It is made on another thread, moved to that one, and
/// dropped there once the stream has ended and the thread is leaving.
pub(super) struct OutputThread {
    /// Dropped first, so the rest is freed at the thread's usual priority. `None` if this Windows
    /// has no scheduler for audio.
    priority: Option<ProAudio>,
    shared: Arc<Shared>,
    callback: Box<dyn AudioCallback>,
    channels: usize,
    max_frames: usize,
    sample_rate: u32,
}

impl OutputThread {
    /// What runs `callback` on a stream opened with `config`.
    pub(super) fn new(
        config: &StreamConfig,
        shared: Arc<Shared>,
        callback: Box<dyn AudioCallback>,
    ) -> Self {
        OutputThread {
            // Without it audio still runs, at a normal priority.
            priority: ProAudio::load().ok(),
            shared,
            callback,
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
        let latency = at.playback.saturating_duration_since(at.callback);
        self.shared
            .output_latency
            .store(frames(latency, self.sample_rate), Ordering::Release);
        fill_in_blocks(
            self.callback.as_mut(),
            data,
            self.channels,
            self.max_frames,
            self.sample_rate,
            clock::nanos_of_instant(at.callback),
        );
    }
}

/// A running output stream.
pub(super) struct WindowsStream {
    config: StreamConfig,
    shared: Arc<Shared>,
    /// Held to keep the stream running. Dropping it waits for the audio thread to end.
    _stream: cpal::Stream,
}

impl WindowsStream {
    /// `stream`, opened with `config` and reporting to `shared`.
    pub(super) fn new(config: &StreamConfig, shared: Arc<Shared>, stream: cpal::Stream) -> Self {
        let mut config = config.clone();
        // The period Windows runs it at, whatever was asked for.
        if let Ok(period) = stream.buffer_size()
            && period > 0
        {
            config.buffer_frames = period;
        }
        WindowsStream {
            config,
            shared,
            _stream: stream,
        }
    }
}

impl AudioStream for WindowsStream {
    fn config(&self) -> &StreamConfig {
        &self.config
    }

    fn latency(&self) -> Latency {
        Latency {
            input_frames: 0,
            output_frames: self.shared.output_latency.load(Ordering::Acquire),
        }
    }

    fn take_error(&mut self) -> Option<Error> {
        self.shared.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::{OutputStreamTimestamp, StreamInstant};
    use platform_interfaces::{Buffers, DeviceId};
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
        let mut thread = OutputThread::new(&config, Arc::clone(&shared), recorder);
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
        assert_eq!(shared.output_latency.load(Ordering::Acquire), 1056);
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
}
