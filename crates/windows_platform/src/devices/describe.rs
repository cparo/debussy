//! What an output or an input offers, worked out from what `cpal` reports. Nothing here needs a device.

use cpal::{SampleFormat, SupportedBufferSize, SupportedStreamConfig, SupportedStreamConfigRange};
use platform_interfaces::{DeviceId, DeviceInfo};

/// The shared-mode periods in a second assumed when a device gives none: the 10 ms Windows uses for
/// nearly every device.
const USUAL_PERIODS: u32 = 100;

/// The frames a device handles at a time at its own rate, from the format Windows mixes for it.
///
/// `cpal` gives the period as the only buffer size. A device that gives a range instead has not said
/// what its period is.
pub(super) fn period(mix: &SupportedStreamConfig) -> u32 {
    match *mix.buffer_size() {
        SupportedBufferSize::Range { min, max } if min == max && min > 0 => min,
        _ => (mix.sample_rate() / USUAL_PERIODS).max(1),
    }
}

/// An output device's info from the format Windows mixes for it, and the formats it can be opened
/// with.
pub(super) fn describe(
    id: String,
    name: String,
    mix: &SupportedStreamConfig,
    formats: impl Iterator<Item = SupportedStreamConfigRange>,
    is_default: bool,
) -> DeviceInfo {
    let native_rate = mix.sample_rate();
    let period = period(mix);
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
        input_channels: 0,
        output_channels: mix.channels(),
        sample_rates,
        native_rate: Some(native_rate),
        buffer_frames: (period, period),
        is_default,
    }
}

/// An input's info from the format Windows records it in, the only one it can be opened with: Windows
/// does not convert inputs. `None` is an input that Windows does not let Debussy read: it is offered as
/// one channel, so that using it says why it cannot be used.
pub(super) fn describe_input(
    id: String,
    name: String,
    mix: Option<&SupportedStreamConfig>,
    is_default: bool,
) -> DeviceInfo {
    let period = mix.map_or(0, period);
    DeviceInfo {
        id: DeviceId(id),
        name,
        input_channels: mix.map_or(1, |m| m.channels()),
        output_channels: 0,
        sample_rates: mix.iter().map(|m| m.sample_rate()).collect(),
        native_rate: mix.map(|m| m.sample_rate()),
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

    #[test]
    fn test_describe_input_offers_only_the_rate_windows_records_at() {
        let buffer = SupportedBufferSize::Range { min: 441, max: 441 };
        let mix = SupportedStreamConfig::new(4, 44_100, buffer, SampleFormat::F32);
        let info = describe_input("wasapi:in".into(), "Line".into(), Some(&mix), true);
        assert_eq!((info.input_channels, info.output_channels), (4, 0));
        assert_eq!(info.sample_rates, [44_100]);
        assert_eq!(info.buffer_frames, (441, 441));
        assert_eq!(info.native_rate, Some(44_100));
    }

    #[test]
    fn test_describe_input_offers_one_that_windows_does_not_let_be_read() {
        let info = describe_input("wasapi:in".into(), "Mic".into(), None, false);
        assert_eq!((info.input_channels, info.output_channels), (1, 0));
        assert!(info.sample_rates.is_empty() && info.native_rate.is_none());
    }
}
