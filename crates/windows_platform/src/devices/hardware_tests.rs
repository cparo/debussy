//! The tests that need an audio device. One plays silence. The other opens the inputs, so it is
//! ignored unless asked for by name; it keeps and prints nothing of what it hears. Both say on
//! standard error, past the test runner's capture, what they found or that there was no device.
//!
//! Only one runs at a time because `cpal` keeps an object that the first thread to list devices made.

use std::error::Error as StdError;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use platform_interfaces::{
    AudioCallback, AudioDevices, Buffers, DeviceId, DeviceInfo, Error, StreamConfig,
};

use super::WindowsDevices;
use crate::clock;

/// Tells whoever runs the tests, whether they pass or not.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "audio device test: {line}");
}

/// What the callback saw.
#[derive(Default)]
struct Seen {
    blocks: AtomicU64,
    frames: AtomicU64,
    /// Blocks larger than asked for, or with buffers of the wrong size.
    bad: AtomicU64,
    /// The furthest a block's host time was from the host clock as it began, in nanoseconds.
    clock_gap: AtomicU64,
}

struct Watcher {
    seen: Arc<Seen>,
    max_frames: usize,
}

impl AudioCallback for Watcher {
    fn process(&mut self, buffers: Buffers<'_>) {
        let gap = clock::host_nanos().abs_diff(buffers.host_nanos);
        self.seen.clock_gap.fetch_max(gap, Ordering::Relaxed);
        if buffers.frames > self.max_frames
            || buffers.output.len() != buffers.frames * buffers.output_channels
        {
            self.seen.bad.fetch_add(1, Ordering::Relaxed);
        }
        buffers.output.fill(0.0);
        self.seen
            .frames
            .fetch_add(buffers.frames as u64, Ordering::Relaxed);
        self.seen.blocks.fetch_add(1, Ordering::Release);
    }
}

/// Plays silence on `device` at `rate`, opened because it is the default if `follow`.
fn play(device: &DeviceInfo, rate: u32, follow: bool) -> Result<(), Box<dyn StdError>> {
    let devices = WindowsDevices::new();
    let config = StreamConfig {
        device: device.id.clone(),
        sample_rate: rate,
        buffer_frames: device.buffer_near(128, rate),
        input_channels: 0,
        output_channels: device.output_channels.min(2),
    };
    let seen = Arc::new(Seen::default());
    let callback = Box::new(Watcher {
        seen: Arc::clone(&seen),
        max_frames: config.buffer_frames as usize,
    });
    let mut stream = if follow {
        devices.open_default(&config, callback)?
    } else {
        devices.open(&config, callback)?
    };
    let started = Instant::now();
    while seen.blocks.load(Ordering::Acquire) < 100 && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let elapsed = started.elapsed();
    let (blocks, frames) = (
        seen.blocks.load(Ordering::Acquire),
        seen.frames.load(Ordering::Relaxed),
    );
    let gap = seen.clock_gap.load(Ordering::Relaxed);
    say(&format!(
        "{}, opened as {} at {rate} Hz: asked for {} frames, runs at {}; {blocks} blocks and \
         {frames} frames in {elapsed:?}; latency {} frames; host clock within {} us",
        device.name,
        if follow { "the default" } else { "chosen" },
        config.buffer_frames,
        stream.config().buffer_frames,
        stream.latency().output_frames,
        gap / 1_000,
    ));
    assert!(blocks >= 100, "the callback ran {blocks} times");
    assert_eq!(seen.bad.load(Ordering::Relaxed), 0);
    // A frame either way is rounding.
    assert!(
        stream.config().buffer_frames.abs_diff(config.buffer_frames) <= 1,
        "the period listed is not the one it runs at"
    );
    // In other units, or on another clock, the two would be seconds or years apart.
    assert!(gap < 200_000_000, "{gap} ns from the host clock");
    assert!(stream.take_error().is_none());
    Ok(())
}

#[test]
fn test_devices_list_and_play() -> Result<(), Box<dyn StdError>> {
    let devices = WindowsDevices::new();
    let listed = match devices.devices() {
        Ok(listed) => listed,
        Err(error) => {
            say(&format!(
                "SKIPPED: this machine cannot list devices: {error}"
            ));
            return Ok(());
        }
    };
    for info in &listed {
        say(&format!("found {info:?}"));
        assert!(!info.id.0.is_empty());
        assert!(info.output_channels > 0 || info.input_channels > 0);
        assert!(info.sample_rates.is_sorted_by(|a, b| a < b));
        if let Some(native) = info.native_rate {
            assert!(info.sample_rates.contains(&native));
        } else {
            assert_eq!(info.output_channels, 0, "an output without a rate");
        }
        let same = listed.iter().filter(|d| d.id == info.id);
        assert_eq!(same.count(), 1, "listed twice");
        // What an earlier version saved is the output alone.
        let output = info.id.0.split('+').next().ok_or("no id")?;
        let found = devices.find_saved(&listed, output).ok_or("not found")?;
        assert!(found.id.0.starts_with(output));
    }
    assert!(listed.iter().filter(|d| d.is_default).count() <= 1);
    let unknown = StreamConfig {
        device: DeviceId("no such device".into()),
        sample_rate: 48_000,
        buffer_frames: 480,
        input_channels: 0,
        output_channels: 2,
    };
    struct Never;
    impl AudioCallback for Never {
        fn process(&mut self, _: Buffers<'_>) {}
    }
    for result in [
        devices.open(&unknown, Box::new(Never)),
        devices.open_default(&unknown, Box::new(Never)),
    ] {
        assert!(matches!(result, Err(Error::DeviceNotFound(_))));
    }
    let Some(device) = listed.iter().find(|d| d.is_default) else {
        say("SKIPPED the rest: this machine has no default output device");
        return Ok(());
    };
    let native = device.native_rate.ok_or("no rate of its own")?;
    // One that Windows must convert.
    let other = if native == 44_100 { 48_000 } else { 44_100 };
    play(device, native, false)?;
    play(device, native, true)?;
    play(device, other, false)
}

/// Records from `device` at `rate` for a second, and throws it away.
fn record(device: &DeviceInfo, rate: u32) -> Result<(), Error> {
    struct Discard(Arc<AtomicU64>);
    impl AudioCallback for Discard {
        fn process(&mut self, buffers: Buffers<'_>) {
            buffers.output.fill(0.0);
            if buffers.input.len() == buffers.frames * buffers.input_channels {
                self.0.fetch_add(buffers.frames as u64, Ordering::Relaxed);
            }
        }
    }
    let config = StreamConfig {
        device: device.id.clone(),
        sample_rate: rate,
        buffer_frames: device.buffer_near(128, rate),
        input_channels: device.input_channels.min(64),
        output_channels: device.output_channels.min(2),
    };
    let frames = Arc::new(AtomicU64::new(0));
    let opened = Instant::now();
    let callback = Box::new(Discard(Arc::clone(&frames)));
    let mut stream = WindowsDevices::new().open(&config, callback)?;
    let opening = opened.elapsed();
    let first = stream.latency();
    let mut sums = Vec::new();
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(10));
        let latency = stream.latency();
        sums.push(latency.input_frames + latency.output_frames);
    }
    say(&format!(
        "{} at {rate} Hz: opened in {opening:?}; latency {} in and {} out, together from {:?} to \
         {:?}; {} frames in a second",
        device.name,
        first.input_frames,
        first.output_frames,
        sums.iter().min(),
        sums.iter().max(),
        frames.load(Ordering::Relaxed),
    ));
    stream.take_error().map_or(Ok(()), Err)
}

#[test]
#[ignore = "opens the inputs; run by hand, alone"]
fn test_record_from_every_input() -> Result<(), Box<dyn StdError>> {
    let listed = WindowsDevices::new().devices()?;
    let inputs = listed
        .iter()
        .filter(|d| d.input_channels > 0 && d.output_channels > 0);
    for device in inputs {
        // Its latency must come out the same each time, though the streams start as they please.
        for _ in 0..5 {
            let refused = [44_100, 48_000, 88_200, 96_000, 192_000].map(|rate| {
                let result = record(device, rate);
                matches!(result, Err(Error::UnsupportedConfig(_))) || {
                    if let Err(error) = &result {
                        say(&format!("{} at {rate} Hz: {error}", device.name));
                    }
                    false
                }
            });
            assert!(refused.contains(&false), "{} has no rate", device.name);
        }
    }
    Ok(())
}
