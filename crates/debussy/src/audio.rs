//! The audio device: the engine's [`Processor`] running on the chosen device, and switching
//! devices, or opening its inputs while a track is armed, without rebuilding the engine
//! (`docs/architecture/platform.md` "Audio device I/O", ADR-0059, ADR-0079).
//!
//! The processor reaches a callback over a lock-free queue only once its stream has opened, so a
//! device that fails to open never takes it. A stream whose device has gone never calls back, so
//! its processor cannot be handed back: the layer above builds a new engine and gives this its
//! processor with [`AudioOutput::adopt`] (ADR-0081). To switch, the control side asks the running
//! callback to hand the processor back over a second queue, stops that stream, and opens the
//! new one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use audio_buffers::{Consumer, Producer, queue};
use audio_engine::{MAX_INPUTS, Processor};
use platform_interfaces::{
    AudioCallback, AudioDevices, AudioStream, Buffers, DeviceId, DeviceInfo, Latency, StreamConfig,
};

use crate::project::MAX_BLOCK;

/// The buffer size asked of the device, in frames: the engine's default (ADR-0007) or the
/// nearest the device allows, such as the period of a system that mixes (ADR-0202).
const PREFERRED_BUFFER: u32 = 128;

/// How long to wait for a running callback to hand the processor back.
const HANDBACK_WAIT: Duration = Duration::from_secs(2);

/// How long a stream may go without calling back before it counts as lost: its device has gone
/// even if the platform has not said so.
const STALL: Duration = Duration::from_millis(500);

/// Runs the engine on the device's real-time thread. Allocates nothing per buffer.
struct EngineCallback {
    processor: Option<Processor>,
    incoming: Consumer<Processor>,
    release: Arc<AtomicBool>,
    back: Producer<Processor>,
    /// Callbacks run, for telling a stalled stream from a running one.
    beats: Arc<AtomicU64>,
    left: Vec<f32>,
    right: Vec<f32>,
    /// The stream's sample rate, for each chunk's host time.
    sample_rate: u32,
}

impl AudioCallback for EngineCallback {
    fn process(&mut self, buffers: Buffers<'_>) {
        self.beats.fetch_add(1, Ordering::Relaxed);
        // Collect a processor handed over, even if a release is already asked for, so the
        // release can hand it straight back.
        if self.processor.is_none() {
            self.processor = self.incoming.try_pop();
        }
        if self.release.load(Ordering::Acquire)
            && let Some(processor) = self.processor.take()
            && let Err(processor) = self.back.try_push(processor)
        {
            // The queue holds one and is empty; keep it rather than lose it.
            self.processor = Some(processor);
        }
        let Some(processor) = &mut self.processor else {
            buffers.output.fill(0.0);
            return;
        };
        let channels = buffers.output_channels.max(1);
        let inputs = buffers.input_channels;
        let mut done = 0;
        while done < buffers.frames {
            let n = (buffers.frames - done).min(self.left.len());
            let (left, right) = (&mut self.left[..n], &mut self.right[..n]);
            // Input the device did not fill is passed as empty, which the engine takes as
            // silence.
            let input = buffers
                .input
                .get(done * inputs..(done + n) * inputs)
                .unwrap_or(&[]);
            // The host time of the chunk's first frame, for stamping live MIDI input.
            let offset =
                (done as u64).saturating_mul(1_000_000_000) / u64::from(self.sample_rate.max(1));
            let host_nanos = buffers.host_nanos.saturating_add(offset);
            // A failed block is silence, which `process` has already written.
            let _ = processor.process(input, inputs, host_nanos, left, right);
            let out = &mut buffers.output[done * channels..(done + n) * channels];
            for (frame, (l, r)) in out
                .chunks_exact_mut(channels)
                .zip(left.iter().zip(right.iter()))
            {
                frame.fill(0.0);
                if let Some(first) = frame.first_mut() {
                    *first = *l;
                }
                if let Some(second) = frame.get_mut(1) {
                    *second = *r;
                }
            }
            done += n;
        }
    }
}

/// A running stream and the way to get its processor back.
struct Running {
    stream: Box<dyn AudioStream>,
    release: Arc<AtomicBool>,
    back: Consumer<Processor>,
    device: String,
    /// Whether it was opened because it is the default output, not because the user chose it.
    as_default: bool,
    /// Why the stream stopped, once it has (its device gone); it never calls back again.
    lost: Option<String>,
    /// The callback count, the count last seen, and when it last changed.
    beats: Arc<AtomicU64>,
    last_beat: (u64, Instant),
    /// Whether `lost` has been reported through [`AudioOutput::take_error`].
    reported: bool,
}

/// The engine's real-time side on an audio device.
pub struct AudioOutput {
    devices: Box<dyn AudioDevices>,
    sample_rate: u32,
    running: Option<Running>,
    /// The processor while no stream runs it.
    parked: Option<Processor>,
    /// Whether to open the device's inputs: while a track is armed.
    input: bool,
    /// Why the running stream has no inputs, if it should have and its device has some.
    input_error: Option<String>,
}

impl AudioOutput {
    /// Starts `processor` on the device with id `preferred`, or the default output device if
    /// there is none such.
    ///
    /// # Errors
    ///
    /// If no device can run at `sample_rate`. The processor is kept, so a later
    /// [`AudioOutput::switch`] can start it.
    pub fn start(
        devices: Box<dyn AudioDevices>,
        sample_rate: u32,
        processor: Processor,
        preferred: Option<&str>,
    ) -> (AudioOutput, Result<()>) {
        let mut output = AudioOutput {
            devices,
            sample_rate,
            running: None,
            parked: Some(processor),
            input: false,
            input_error: None,
        };
        let result = output
            .choose(preferred)
            .and_then(|(id, as_default)| output.open(&id, as_default));
        (output, result)
    }

    /// The devices present.
    pub fn devices(&self) -> Vec<DeviceInfo> {
        self.devices.devices().unwrap_or_default()
    }

    /// The project sample rate the engine runs at.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The id of the device in use.
    pub fn current(&self) -> Option<&str> {
        self.running.as_ref().map(|r| r.device.as_str())
    }

    /// The id in `listed` of the device in use.
    pub fn current_in(&self, listed: &[DeviceInfo]) -> Option<String> {
        let current = self.current()?;
        let found = self.devices.find_saved(listed, current);
        Some(found.map_or(current, |d| &d.id.0).to_owned())
    }

    /// Moves the engine to the device with id `id`, which the user chose; on failure, back to the
    /// previous one.
    ///
    /// # Errors
    ///
    /// If the new device cannot be opened (the old one is reopened), or the running stream
    /// does not hand the processor back.
    pub fn switch(&mut self, id: &str) -> Result<()> {
        self.reopen(id, false)
    }

    /// [`AudioOutput::switch`], for a device opened `as_default` or by choice.
    fn reopen(&mut self, id: &str, as_default: bool) -> Result<()> {
        if self.is_lost() {
            bail!("the audio engine was lost with its device; it must be rebuilt");
        }
        let previous = self
            .running
            .as_ref()
            .map(|r| (r.device.clone(), r.as_default));
        self.stop()?;
        match self.open(id, as_default) {
            Ok(()) => Ok(()),
            Err(error) => {
                if let Some((previous, as_default)) = previous {
                    let _ = self.open(&previous, as_default);
                }
                Err(error)
            }
        }
    }

    /// Opens the device's inputs as well as its outputs (`true`), or its outputs only, by
    /// reopening it. Does nothing if that is already so. Call only while the transport is
    /// stopped: the output drops out briefly.
    ///
    /// # Errors
    ///
    /// As [`AudioOutput::switch`], or if only the inputs could not be opened, with playback going on;
    /// the setting is kept for the next device opened.
    pub fn set_input(&mut self, input: bool) -> Result<()> {
        if self.input == input {
            return Ok(());
        }
        self.input = input;
        let current = self
            .running
            .as_ref()
            .map(|r| (r.device.clone(), r.as_default));
        if let Some((id, as_default)) = current {
            self.reopen(&id, as_default)?;
        }
        match self.take_input_error() {
            Some(message) => Err(anyhow!(message)),
            None => Ok(()),
        }
    }

    /// Why the running stream has no inputs although it was to have them, once.
    pub fn take_input_error(&mut self) -> Option<String> {
        self.input_error.take()
    }

    /// The input channels open on the running stream; 0 when output only.
    pub fn input_channels(&self) -> u16 {
        self.running
            .as_ref()
            .map_or(0, |r| r.stream.config().input_channels)
    }

    /// The running stream's input and output latency, in frames; 0 when none runs.
    pub fn latency(&self) -> u64 {
        let Latency {
            input_frames,
            output_frames,
        } = self
            .running
            .as_ref()
            .map(|r| r.stream.latency())
            .unwrap_or_default();
        u64::from(input_frames) + u64::from(output_frames)
    }

    /// The running stream's output latency plus one buffer, in frames: how long after the
    /// output a live MIDI message is stamped (`docs/architecture/recording.md` "MIDI
    /// recording"); 0 when none runs.
    pub fn midi_latency(&self) -> u64 {
        self.running.as_ref().map_or(0, |r| {
            u64::from(r.stream.latency().output_frames) + u64::from(r.stream.config().buffer_frames)
        })
    }

    /// `preferred` if present, else the default output device, and whether it is that.
    fn choose(&self, preferred: Option<&str>) -> Result<(String, bool)> {
        let devices = self.devices.devices()?;
        if let Some(id) = preferred
            && let Some(device) = self.devices.find_saved(&devices, id)
            && device.output_channels > 0
        {
            return Ok((device.id.0.clone(), false));
        }
        devices
            .into_iter()
            .find(|d| d.is_default && d.output_channels > 0)
            .map(|d| (d.id.0, true))
            .ok_or_else(|| anyhow!("no default audio output device"))
    }

    /// Takes the processor back from the running stream and stops it.
    fn stop(&mut self) -> Result<()> {
        let Some(mut running) = self.running.take() else {
            return Ok(());
        };
        running.release.store(true, Ordering::Release);
        let deadline = Instant::now() + HANDBACK_WAIT;
        loop {
            if let Some(processor) = running.back.try_pop() {
                self.parked = Some(processor);
                return Ok(());
            }
            if Instant::now() > deadline {
                running.release.store(false, Ordering::Release);
                let device = running.device.clone();
                self.running = Some(running);
                bail!("{device} did not respond; it is still in use");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Opens device `id` with the parked processor: `as_default`, or because the user chose it. If
    /// its inputs alone cannot be opened, it plays without them and [`AudioOutput::input_error`]
    /// says why.
    fn open(&mut self, id: &str, as_default: bool) -> Result<()> {
        self.input_error = None;
        let devices = self.devices.devices()?;
        let device = self
            .devices
            .find_saved(&devices, id)
            .filter(|d| d.output_channels > 0)
            .ok_or_else(|| anyhow!("that audio device is gone"))?;
        if !device.sample_rates.contains(&self.sample_rate) {
            bail!(
                "{} cannot run at the project's {} Hz; conversion at the device is not built yet",
                device.name,
                self.sample_rate
            );
        }
        if self.parked.is_none() {
            bail!("the engine is not available");
        }
        let inputs = if self.input {
            // The engine reads at most this many; MAX_INPUTS is 64, so it fits.
            device.input_channels.min(MAX_INPUTS as u16)
        } else {
            0
        };
        let error = match self.open_stream(device, inputs, as_default) {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        // Where the system keeps a device to a rate, its inputs are opened apart from its outputs,
        // and can be refused alone.
        if inputs > 0 && device.native_rate.is_some() {
            self.open_stream(device, 0, as_default)
                .map_err(|e| anyhow!("opening {}: {e}", device.name))?;
            self.input_error = Some(format!("{} cannot record: {error}", device.name));
            return Ok(());
        }
        Err(anyhow!("opening {}: {error}", device.name))
    }

    /// Opens `device` with its first `input_channels` inputs, and hands it the parked processor.
    fn open_stream(
        &mut self,
        device: &DeviceInfo,
        input_channels: u16,
        as_default: bool,
    ) -> Result<()> {
        let buffer = device
            .buffer_near(PREFERRED_BUFFER, self.sample_rate)
            .min(MAX_BLOCK as u32);
        let config = StreamConfig {
            device: DeviceId(device.id.0.clone()),
            sample_rate: self.sample_rate,
            buffer_frames: buffer,
            input_channels,
            output_channels: device.output_channels.min(2),
        };
        let (back_tx, back) = queue::channel(1)?;
        let (mut send, incoming) = queue::channel(1)?;
        let release = Arc::new(AtomicBool::new(false));
        let beats = Arc::new(AtomicU64::new(0));
        let callback = EngineCallback {
            processor: None,
            incoming,
            release: Arc::clone(&release),
            beats: Arc::clone(&beats),
            back: back_tx,
            left: vec![0.0; buffer as usize],
            right: vec![0.0; buffer as usize],
            sample_rate: self.sample_rate,
        };
        let stream = if as_default {
            self.devices.open_default(&config, Box::new(callback))?
        } else {
            self.devices.open(&config, Box::new(callback))?
        };
        // Hand the processor over now that the stream runs; the queue is empty.
        if let Some(processor) = self.parked.take()
            && let Err(processor) = send.try_push(processor)
        {
            self.parked = Some(processor);
        }
        self.running = Some(Running {
            stream,
            release,
            back,
            device: device.id.0.clone(),
            as_default,
            lost: None,
            reported: false,
            beats,
            last_beat: (0, Instant::now()),
        });
        Ok(())
    }

    /// Whether the running stream has stopped with an error, such as its device unplugged.
    /// Reports each stop once.
    pub fn take_error(&mut self) -> Option<String> {
        self.poll();
        let running = self.running.as_mut()?;
        let lost = running.lost.clone()?;
        if running.reported {
            return None;
        }
        running.reported = true;
        Some(lost)
    }

    /// Whether the running stream has stopped, taking the processor with it; it can run again
    /// only through [`AudioOutput::adopt`].
    pub fn is_lost(&mut self) -> bool {
        self.poll();
        self.running.as_ref().is_some_and(|r| r.lost.is_some())
    }

    /// Drops the running stream, with whatever processor it holds, and starts `processor` on
    /// the device with id `preferred`, or the default output device if there is none such.
    ///
    /// # Errors
    ///
    /// As [`AudioOutput::start`]; the processor is kept for a later [`AudioOutput::switch`].
    pub fn adopt(&mut self, processor: Processor, preferred: Option<&str>) -> Result<()> {
        // A lost stream never calls back, so this does not wait on the real-time thread.
        self.running = None;
        self.parked = Some(processor);
        let (id, as_default) = self.choose(preferred)?;
        self.open(&id, as_default)
    }

    /// Records an error that has stopped the running stream, or that it has stopped calling back
    /// for [`STALL`]: some platforms stop a stream whose device has gone without saying so, or
    /// say so late.
    fn poll(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        if running.lost.is_some() {
            return;
        }
        if let Some(error) = running.stream.take_error() {
            running.lost = Some(error.to_string());
            return;
        }
        let beats = running.beats.load(Ordering::Relaxed);
        let now = Instant::now();
        if beats != running.last_beat.0 {
            running.last_beat = (beats, now);
        } else if now.duration_since(running.last_beat.1) > STALL {
            running.lost = Some(format!("{} stopped responding", running.device));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use audio_buffers::Layout;
    use audio_engine::Engine;
    use platform_interfaces::test_doubles::FakeDevices;
    use signal_graph::{Config, Graph};

    use super::*;

    /// A processor for an empty project.
    fn processor() -> Result<Processor, Box<dyn Error>> {
        let (mut graph, runner) = Graph::new(Config::new(48_000, 1024))?;
        let output = graph.add_sink(Layout::Stereo);
        graph.commit()?;
        // The graph only plans; the runner keeps what it needs.
        drop(graph);
        let (_engine, processor) = Engine::new(runner, output, 48_000)?;
        Ok(processor)
    }

    #[test]
    fn test_unplugged_device_is_lost_and_reported_once() -> Result<(), Box<dyn Error>> {
        let devices = FakeDevices::new();
        let (mut audio, started) =
            AudioOutput::start(Box::new(devices.clone()), 48_000, processor()?, None);
        started.map_err(|e| e.to_string())?;
        assert!(!audio.is_lost());
        // Asked every display frame while all is well, as the window does.
        assert_eq!(audio.take_error(), None);
        devices.unplug();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !audio.is_lost() {
            if Instant::now() > deadline {
                return Err("the unplug was never seen".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(audio.take_error().is_some());
        assert_eq!(audio.take_error(), None);
        // Switching does not wait for a handback that cannot come.
        let started = Instant::now();
        assert!(audio.switch("fake").is_err());
        assert!(started.elapsed() < HANDBACK_WAIT);
        // A rebuilt engine is kept for later when no device can take it.
        assert!(audio.adopt(processor()?, None).is_err());
        assert!(audio.parked.is_some() && audio.current().is_none());
        Ok(())
    }

    /// A device whose stream never calls back and never reports an error, as a stream stopped
    /// without notice.
    struct StalledDevices;

    struct StalledStream {
        config: StreamConfig,
        _callback: Box<dyn AudioCallback>,
    }

    impl AudioStream for StalledStream {
        fn config(&self) -> &StreamConfig {
            &self.config
        }

        fn latency(&self) -> Latency {
            Latency::default()
        }

        fn take_error(&mut self) -> Option<platform_interfaces::Error> {
            None
        }
    }

    impl AudioDevices for StalledDevices {
        fn devices(&self) -> Result<Vec<DeviceInfo>, platform_interfaces::Error> {
            Ok(vec![DeviceInfo {
                id: DeviceId("stalled".into()),
                name: "Stalled".into(),
                input_channels: 0,
                output_channels: 2,
                sample_rates: vec![48_000],
                native_rate: None,
                buffer_frames: (32, 1024),
                is_default: true,
            }])
        }

        fn open(
            &self,
            config: &StreamConfig,
            callback: Box<dyn AudioCallback>,
        ) -> Result<Box<dyn AudioStream>, platform_interfaces::Error> {
            Ok(Box::new(StalledStream {
                config: config.clone(),
                _callback: callback,
            }))
        }
    }

    #[test]
    fn test_stream_that_stops_calling_back_is_lost() -> Result<(), Box<dyn Error>> {
        let (mut audio, started) =
            AudioOutput::start(Box::new(StalledDevices), 48_000, processor()?, None);
        started.map_err(|e| e.to_string())?;
        assert!(!audio.is_lost());
        std::thread::sleep(STALL + Duration::from_millis(100));
        assert!(audio.is_lost());
        assert_eq!(
            audio.take_error().as_deref(),
            Some("stalled stopped responding")
        );
        let started = Instant::now();
        assert!(audio.switch("stalled").is_err());
        assert!(started.elapsed() < HANDBACK_WAIT);
        // The rebuilt engine opens again on the same device.
        audio.adopt(processor()?, None).map_err(|e| e.to_string())?;
        assert_eq!(audio.current(), Some("stalled"));
        assert!(!audio.is_lost());
        Ok(())
    }

    /// Two devices of a system that mixes at 48 kHz in periods of 10 ms, and converts, each joined
    /// with an input whose name follows a `+`. Notes each stream opened, and whether it was as the
    /// default.
    #[derive(Clone, Default)]
    struct MixingDevices {
        opened: Arc<std::sync::Mutex<Vec<(StreamConfig, bool)>>>,
        /// Whether the inputs are refused.
        deaf: bool,
        /// What joins the devices' names with their inputs'.
        inputs: &'static str,
    }

    impl MixingDevices {
        fn note(
            &self,
            config: &StreamConfig,
            as_default: bool,
            callback: Box<dyn AudioCallback>,
        ) -> Result<Box<dyn AudioStream>, platform_interfaces::Error> {
            if let Ok(mut opened) = self.opened.lock() {
                opened.push((config.clone(), as_default));
            }
            if self.deaf && config.input_channels > 0 {
                return Err(platform_interfaces::Error::NotAllowed("it is deaf".into()));
            }
            // Runs the callback, so that the processor is handed back.
            let fake = FakeDevices::new();
            let stream = StreamConfig {
                device: DeviceId("fake".into()),
                sample_rate: 48_000,
                ..config.clone()
            };
            fake.open(&stream, callback)
        }

        /// The name, buffer size and `as_default` of the last stream opened.
        fn last(&self) -> Option<(String, u32, bool)> {
            let opened = self.opened.lock().ok()?;
            let (config, as_default) = opened.last()?;
            Some((config.device.0.clone(), config.buffer_frames, *as_default))
        }
    }

    impl AudioDevices for MixingDevices {
        fn devices(&self) -> Result<Vec<DeviceInfo>, platform_interfaces::Error> {
            Ok(["default", "other"]
                .map(|name| DeviceInfo {
                    id: DeviceId(format!("{name}{}", self.inputs)),
                    name: name.into(),
                    input_channels: if self.inputs.is_empty() { 0 } else { 2 },
                    output_channels: 2,
                    sample_rates: vec![44_100, 48_000, 96_000, 192_000],
                    native_rate: Some(48_000),
                    buffer_frames: (480, 480),
                    is_default: name == "default",
                })
                .into())
        }

        fn find_saved<'a>(&self, listed: &'a [DeviceInfo], saved: &str) -> Option<&'a DeviceInfo> {
            let output = |id: &str| id.split('+').next().map(str::to_owned);
            listed.iter().find(|d| output(&d.id.0) == output(saved))
        }

        fn open(
            &self,
            config: &StreamConfig,
            callback: Box<dyn AudioCallback>,
        ) -> Result<Box<dyn AudioStream>, platform_interfaces::Error> {
            self.note(config, false, callback)
        }

        fn open_default(
            &self,
            config: &StreamConfig,
            callback: Box<dyn AudioCallback>,
        ) -> Result<Box<dyn AudioStream>, platform_interfaces::Error> {
            self.note(config, true, callback)
        }
    }

    #[test]
    fn test_a_mixing_system_is_asked_for_its_period_at_the_project_rate()
    -> Result<(), Box<dyn Error>> {
        // At 192 kHz a period is 1920 frames, more than the engine's largest block.
        for (rate, frames) in [(44_100, 441), (48_000, 480), (96_000, 960), (192_000, 1024)] {
            let devices = MixingDevices::default();
            let (_audio, started) =
                AudioOutput::start(Box::new(devices.clone()), rate, processor()?, None);
            started.map_err(|e| e.to_string())?;
            assert_eq!(devices.last(), Some(("default".into(), frames, true)));
        }
        Ok(())
    }

    #[test]
    fn test_only_a_device_the_user_did_not_choose_follows_the_default() -> Result<(), Box<dyn Error>>
    {
        let devices = MixingDevices::default();
        let (mut audio, started) = AudioOutput::start(
            Box::new(devices.clone()),
            48_000,
            processor()?,
            Some("unplugged since"),
        );
        started.map_err(|e| e.to_string())?;
        assert_eq!(devices.last(), Some(("default".into(), 480, true)));
        // Reopening it for its inputs keeps that.
        audio.set_input(true).map_err(|e| e.to_string())?;
        assert_eq!(devices.last(), Some(("default".into(), 480, true)));
        audio.switch("other").map_err(|e| e.to_string())?;
        assert_eq!(devices.last(), Some(("other".into(), 480, false)));
        audio.set_input(false).map_err(|e| e.to_string())?;
        assert_eq!(devices.last(), Some(("other".into(), 480, false)));
        // Chosen, even though it is the default.
        audio.switch("default").map_err(|e| e.to_string())?;
        assert_eq!(devices.last(), Some(("default".into(), 480, false)));
        Ok(())
    }

    #[test]
    fn test_playback_goes_on_when_only_the_inputs_are_refused() -> Result<(), Box<dyn Error>> {
        let devices = MixingDevices {
            deaf: true,
            inputs: "+mic",
            ..MixingDevices::default()
        };
        let (mut audio, started) =
            AudioOutput::start(Box::new(devices.clone()), 48_000, processor()?, None);
        started.map_err(|e| e.to_string())?;
        let refused = audio.set_input(true).err().ok_or("inputs were opened")?;
        assert_eq!(refused.to_string(), "default cannot record: it is deaf");
        // Opened again without them, still as the default, and the engine runs on it.
        assert_eq!(devices.last(), Some(("default+mic".into(), 480, true)));
        assert_eq!(audio.input_channels(), 0);
        assert!(audio.parked.is_none() && !audio.is_lost());
        // The next device is asked for its inputs too, and the reason is given once.
        audio.switch("other+mic").map_err(|e| e.to_string())?;
        assert_eq!(audio.current(), Some("other+mic"));
        assert!(audio.take_input_error().is_some_and(|m| m.contains("deaf")));
        assert_eq!(audio.take_input_error(), None);
        // Without a track armed there is nothing to refuse.
        audio.set_input(false).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn test_a_device_saved_before_its_input_came_is_still_chosen() -> Result<(), Box<dyn Error>> {
        let devices = MixingDevices {
            inputs: "+mic",
            ..MixingDevices::default()
        };
        let (audio, started) = AudioOutput::start(
            Box::new(devices.clone()),
            48_000,
            processor()?,
            Some("other"),
        );
        started.map_err(|e| e.to_string())?;
        assert_eq!(devices.last(), Some(("other+mic".into(), 480, false)));
        assert_eq!(audio.current(), Some("other+mic"));
        let mut later = devices.clone();
        later.inputs = "+line";
        let listed = later.devices()?;
        assert_eq!(audio.current_in(&listed).as_deref(), Some("other+line"));
        assert_eq!(audio.current_in(&[]).as_deref(), Some("other+mic"));
        Ok(())
    }
}
