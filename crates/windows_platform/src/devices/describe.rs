//! What an output device offers, worked out from what `cpal` reports. Nothing here needs a device.

use cpal::{SampleFormat, SupportedBufferSize, SupportedStreamConfig, SupportedStreamConfigRange};
use platform_interfaces::{DeviceId, DeviceInfo};

/// The shared-mode periods in a second assumed when a device gives none: the 10 ms Windows uses for
/// nearly every device.
const USUAL_PERIODS: u32 = 100;

/// An output device's info from the format Windows mixes for it, and the formats it can be opened
/// with.
///
/// `cpal` gives the device's period, at each rate, as the only buffer size. A device that gives a
/// range instead has not said what its period is.
pub(super) fn describe(
    id: String,
    name: String,
    mix: &SupportedStreamConfig,
    formats: impl Iterator<Item = SupportedStreamConfigRange>,
    is_default: bool,
) -> DeviceInfo {
    let native_rate = mix.sample_rate();
    let period = match *mix.buffer_size() {
        SupportedBufferSize::Range { min, max } if min == max && min > 0 => min,
        _ => (native_rate / USUAL_PERIODS).max(1),
    };
    // Each is one rate: `cpal` tries each rate in turn.
    let mut sample_rates: Vec<u32> = formats
        .filter(|f| f.sample_format() == SampleFormat::F32)
        .map(|f| f.max_sample_rate())
        .collect();
    sample_rates.sort_unstable();
    sample_rates.dedup();
    DeviceInfo {
        id: DeviceId(id),
        name,
        // Recording is #240.
        input_channels: 0,
        output_channels: mix.channels(),
        sample_rates,
        native_rate: Some(native_rate),
        buffer_frames: (period, period),
        is_default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [u32; 5] = [8_000, 44_100, 48_000, 96_000, 384_000];

    /// The info of a stereo device with this mix format, and `cpal`'s formats at [`RATES`].
    fn info(native_rate: u32, buffer: SupportedBufferSize) -> DeviceInfo {
        let mix = SupportedStreamConfig::new(2, native_rate, buffer, SampleFormat::F32);
        let formats = RATES.into_iter().flat_map(|rate| {
            [SampleFormat::I16, SampleFormat::F32]
                .map(|format| SupportedStreamConfigRange::new(2, rate, rate, buffer, format))
        });
        describe("wasapi:x".into(), "Speakers".into(), &mix, formats, true)
    }

    #[test]
    fn test_describe_gives_the_real_period_at_each_rate() {
        let info = info(48_000, SupportedBufferSize::Range { min: 480, max: 480 });
        assert_eq!(info.sample_rates, RATES);
        assert_eq!(info.native_rate, Some(48_000));
        assert_eq!((info.input_channels, info.output_channels), (0, 2));
        // Whatever is asked for, and never the 128 frames that would split each period in four.
        for wanted in [32, 128, 1024] {
            assert_eq!(info.buffer_near(wanted, 48_000), 480);
            assert_eq!(info.buffer_near(wanted, 44_100), 441);
            assert_eq!(info.buffer_near(wanted, 96_000), 960);
        }
    }

    #[test]
    fn test_describe_assumes_10_ms_when_no_period_is_given() {
        let range = SupportedBufferSize::Range { min: 48, max: 9600 };
        let zero = SupportedBufferSize::Range { min: 0, max: 0 };
        for buffer in [SupportedBufferSize::Unknown, range, zero] {
            assert_eq!(info(44_100, buffer).buffer_frames, (441, 441));
        }
    }

    #[test]
    fn test_describe_without_float_formats_offers_no_rate() {
        let mix =
            SupportedStreamConfig::new(2, 48_000, SupportedBufferSize::Unknown, SampleFormat::F32);
        let info = describe("a".into(), "b".into(), &mix, std::iter::empty(), false);
        assert!(info.sample_rates.is_empty() && !info.is_default);
    }
}
