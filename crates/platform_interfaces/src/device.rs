//! Audio devices: enumeration and a duplex stream on one device (`docs/architecture/platform.md`
//! "Audio device I/O").

use crate::error::Error;

/// A device's stable identifier, as the platform names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceId(pub String);

/// What a device offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Its identifier.
    pub id: DeviceId,
    /// Its name, for display.
    pub name: String,
    /// Input channels; 0 for an output-only device.
    pub input_channels: u16,
    /// Output channels; 0 for an input-only device.
    pub output_channels: u16,
    /// Sample rates it can be opened at, in hertz, ascending.
    pub sample_rates: Vec<u32>,
    /// The rate the device itself keeps to, in hertz, if the system converts a stream at any other
    /// rate for it; `None` if it runs at the rate it is opened at.
    pub native_rate: Option<u32>,
    /// The smallest and largest buffer sizes it accepts, in frames: at [`DeviceInfo::native_rate`]
    /// if there is one, and at any rate if not. See [`DeviceInfo::buffer_near`].
    pub buffer_frames: (u32, u32),
    /// Whether it is the system's default device.
    pub is_default: bool,
}

impl DeviceInfo {
    /// The buffer size it accepts at `sample_rate` that is nearest to `wanted`, in frames. When the
    /// system converts, a buffer lasts as long at every rate, so its frames are in proportion.
    pub fn buffer_near(&self, wanted: u32, sample_rate: u32) -> u32 {
        let (min, max) = self.buffer_frames;
        let at_rate = |frames: u32| match self.native_rate {
            Some(native) if native > 0 => {
                let (native, rate) = (u64::from(native), u64::from(sample_rate));
                let scaled = (u64::from(frames) * rate + native / 2) / native;
                u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
            }
            _ => frames,
        };
        let min = at_rate(min);
        wanted.clamp(min, at_rate(max).max(min))
    }

    /// The rate the system converts a stream at `sample_rate` to for this device, if it does.
    pub fn converts_to(&self, sample_rate: u32) -> Option<u32> {
        self.native_rate.filter(|&native| native != sample_rate)
    }
}

/// How to open a stream. Input and output are on the same device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamConfig {
    /// The device.
    pub device: DeviceId,
    /// Frames per second.
    pub sample_rate: u32,
    /// Frames per callback: the most one is given. A running stream's is how many the device takes
    /// at a time, which may be more.
    pub buffer_frames: u32,
    /// Input channels to open; 0 for none.
    pub input_channels: u16,
    /// Output channels to open; 0 for none.
    pub output_channels: u16,
}

/// The latencies a device reports, for recording alignment (ADR-0022).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Latency {
    /// From the input jack to the callback's input buffer, in frames.
    pub input_frames: u32,
    /// From the callback's output buffer to the output jack, in frames.
    pub output_frames: u32,
}

/// One callback's audio, interleaved.
#[derive(Debug)]
pub struct Buffers<'a> {
    /// `frames × input_channels` samples, interleaved; empty without input.
    pub input: &'a [f32],
    /// `frames × output_channels` samples, interleaved, to be filled.
    pub output: &'a mut [f32],
    /// Input channels per frame.
    pub input_channels: usize,
    /// Output channels per frame.
    pub output_channels: usize,
    /// Frames in this callback; at most the configured buffer size.
    pub frames: usize,
    /// The host clock when the callback began, in nanoseconds; the clock of
    /// [`crate::MidiDevices::host_nanos`].
    pub host_nanos: u64,
}

/// Code run on the platform's real-time audio thread once per buffer. It must not allocate,
/// lock, block, do I/O or print (`docs/architecture/engine.md` "Real-time thread").
pub trait AudioCallback: Send + 'static {
    /// Reads `buffers.input` and fills `buffers.output`.
    fn process(&mut self, buffers: Buffers<'_>);
}

/// Where [`fill_in_blocks`] gets each block's input from.
pub struct BlockInput<'a> {
    /// Input channels.
    pub channels: usize,
    /// Room for the largest block's input; blocks are kept small enough for it.
    pub room: &'a mut [f32],
    /// Fills a block's input, interleaved. Called once for each block, in order.
    pub read: &'a mut dyn FnMut(&mut [f32]),
}

/// Fills `output`, `channels` interleaved, from `callback` in blocks of at most `max_frames`, each
/// given its part of `input`, for a platform whose own buffers can be larger than the one it was
/// opened with. Nothing is allocated. `host_nanos` is the host clock at the first frame; each block
/// is given its own first frame's.
pub fn fill_in_blocks(
    callback: &mut dyn AudioCallback,
    mut input: Option<BlockInput<'_>>,
    output: &mut [f32],
    channels: usize,
    max_frames: usize,
    sample_rate: u32,
    host_nanos: u64,
) {
    let channels = channels.max(1);
    let mut max_frames = max_frames.max(1);
    if let Some(input) = &mut input {
        input.channels = input.channels.max(1);
        max_frames = max_frames.min(input.room.len() / input.channels).max(1);
    }
    let (whole, rest) = output.split_at_mut(output.len() - output.len() % channels);
    rest.fill(0.0);
    let mut done = 0_usize;
    for block in whole.chunks_mut(max_frames.saturating_mul(channels)) {
        let frames = block.len() / channels;
        let (samples, input_channels) = match &mut input {
            Some(input) => match input.room.get_mut(..frames * input.channels) {
                Some(samples) => {
                    (input.read)(samples);
                    (&*samples, input.channels)
                }
                None => (&[][..], 0),
            },
            None => (&[][..], 0),
        };
        callback.process(Buffers {
            input: samples,
            output: block,
            input_channels,
            output_channels: channels,
            frames,
            host_nanos: nanos_at(host_nanos, done, sample_rate),
        });
        done += frames;
    }
}

/// Gives `input`, `channels` interleaved, to the callback of a stream without outputs, in blocks as
/// [`fill_in_blocks`] does.
pub fn take_in_blocks(
    callback: &mut dyn AudioCallback,
    input: &[f32],
    channels: usize,
    max_frames: usize,
    sample_rate: u32,
    host_nanos: u64,
) {
    let (channels, max_frames) = (channels.max(1), max_frames.max(1));
    let whole = &input[..input.len() - input.len() % channels];
    let mut done = 0_usize;
    for block in whole.chunks(max_frames.saturating_mul(channels)) {
        let frames = block.len() / channels;
        callback.process(Buffers {
            input: block,
            output: &mut [],
            input_channels: channels,
            output_channels: 0,
            frames,
            host_nanos: nanos_at(host_nanos, done, sample_rate),
        });
        done += frames;
    }
}

/// The host time `frames` after `host_nanos`.
fn nanos_at(host_nanos: u64, frames: usize, sample_rate: u32) -> u64 {
    let offset = (frames as u64).saturating_mul(1_000_000_000) / u64::from(sample_rate.max(1));
    host_nanos.saturating_add(offset)
}

/// A running stream. Dropping it stops the stream and drops its callback off the real-time
/// thread.
pub trait AudioStream: Send {
    /// The configuration it runs with; its buffer size is the device's own.
    fn config(&self) -> &StreamConfig;
    /// The device's reported latencies.
    fn latency(&self) -> Latency;
    /// An error that has stopped the stream, if one has; [`Error::StreamStopped`] when its
    /// device disappears.
    fn take_error(&mut self) -> Option<Error>;
}

/// The platform's audio devices.
pub trait AudioDevices: Send + Sync {
    /// The devices present now.
    ///
    /// # Errors
    ///
    /// [`Error::Platform`] if the platform cannot list them.
    fn devices(&self) -> Result<Vec<DeviceInfo>, Error>;

    /// Which of `listed`, from [`AudioDevices::devices`], is the one once known by the identifier
    /// `saved`. Where the platform joins an output with an input, one with the same output stands in
    /// for a device whose input is no longer there.
    fn find_saved<'a>(&self, listed: &'a [DeviceInfo], saved: &str) -> Option<&'a DeviceInfo> {
        listed.iter().find(|device| device.id.0 == saved)
    }

    /// Opens and starts a duplex stream that calls `callback` on the real-time thread.
    ///
    /// # Errors
    ///
    /// [`Error::DeviceNotFound`], [`Error::UnsupportedConfig`], [`Error::NotAllowed`], or
    /// [`Error::Platform`].
    fn open(
        &self,
        config: &StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> Result<Box<dyn AudioStream>, Error>;

    /// Like [`AudioDevices::open`], for the default output device, opened because it is the default
    /// and not because the user chose it. Where the platform can tell, the stream stops with
    /// [`Error::StreamStopped`] when another device becomes the default.
    ///
    /// # Errors
    ///
    /// As [`AudioDevices::open`].
    fn open_default(
        &self,
        config: &StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> Result<Box<dyn AudioStream>, Error> {
        self.open(config, callback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(native_rate: Option<u32>, buffer_frames: (u32, u32)) -> DeviceInfo {
        DeviceInfo {
            id: DeviceId("a".into()),
            name: "A".into(),
            input_channels: 0,
            output_channels: 2,
            sample_rates: vec![44_100, 48_000, 96_000],
            native_rate,
            buffer_frames,
            is_default: true,
        }
    }

    #[test]
    fn test_buffer_near_of_a_device_that_changes_rate_is_the_same_at_each() {
        let info = info(None, (32, 1024));
        for rate in [44_100, 96_000] {
            assert_eq!(info.buffer_near(128, rate), 128);
            assert_eq!(info.buffer_near(16, rate), 32);
            assert_eq!(info.buffer_near(4096, rate), 1024);
        }
        assert_eq!(info.converts_to(44_100), None);
    }

    #[test]
    fn test_buffer_near_of_a_converted_device_lasts_as_long_at_each_rate() {
        let shared = info(Some(48_000), (480, 480));
        assert_eq!(shared.buffer_near(128, 48_000), 480);
        assert_eq!(shared.buffer_near(128, 44_100), 441);
        assert_eq!(shared.buffer_near(128, 96_000), 960);
        assert_eq!(shared.converts_to(48_000), None);
        assert_eq!(shared.converts_to(44_100), Some(48_000));
        // A period that is no whole number of milliseconds, as some hardware has.
        assert_eq!(info(Some(44_100), (448, 448)).buffer_near(128, 48_000), 488);
    }

    #[test]
    fn test_buffer_near_survives_an_impossible_range() {
        assert_eq!(info(None, (512, 64)).buffer_near(128, 48_000), 512);
        assert_eq!(info(Some(0), (480, 480)).buffer_near(128, 48_000), 480);
        let huge = info(Some(8_000), (0, u32::MAX));
        assert_eq!(huge.buffer_near(128, 384_000), 128);
    }
}
