//! [`WindowsDevices`]: audio devices through `cpal`, which uses WASAPI in shared mode, behind
//! `platform_interfaces` (`docs/architecture/platform.md` "Windows audio output" and
//! "Windows audio input", ADR-0202, ADR-0206 to ADR-0209).
//!
//! In shared mode Windows mixes every program's sound at one rate and in one period per device,
//! about 10 ms. A stream at another rate is converted by Windows, and one that asks for a smaller
//! buffer still gets a callback per period.
//!
//! Windows lists an interface's outputs and inputs as devices of their own, and Debussy opens one
//! device with both. An input stream and an output stream then run on threads of their own, joined by
//! `audio_buffers::capture_ring`. Windows does not convert inputs: one records only at its own rate.
//!
//! - `describe`: an endpoint's [`DeviceInfo`] from what `cpal` reports.
//! - `pairing`: which outputs and inputs are one device, and that device's id.
//! - `stream`: an open stream: what runs on its audio threads, and what stops it.

mod describe;
mod pairing;
mod stream;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use audio_buffers::{CaptureFormat, capture_ring};
use cpal::platform::DeviceInner;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, SupportedStreamConfig};
use platform_interfaces::{
    AudioCallback, AudioDevices, AudioStream, DeviceInfo, Error, StreamConfig,
};

use windows::Win32::Foundation::E_ACCESSDENIED;

use crate::sys;
use describe::{describe, describe_input, period};
use pairing::{Endpoint, Hardware};
use stream::{InputSink, InputThread, OutputThread, Shared, WindowsStream};

// `contained` cannot stop a panic that ends the program at once.
#[cfg(not(panic = "unwind"))]
compile_error!("windows_platform needs `panic = \"unwind\"` (ADR-0204)");

/// How long to wait for an input's first sound when it is opened.
const FIRST_INPUT_WAIT: Duration = Duration::from_secs(2);

/// The Windows audio devices.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsDevices;

impl WindowsDevices {
    /// The system's audio devices.
    pub fn new() -> Self {
        WindowsDevices
    }
}

/// Which device to open.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    /// The one named, for as long as it is there.
    Chosen,
    /// The default output, until another device is.
    Default,
}

/// Runs `call`, turning a panic in it into an error. `cpal` panics where Windows fails calls that
/// seldom do, as when a device goes while it is being listed.
fn contained<T>(doing: &str, call: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    // Everything `call` changes is dropped with it, so nothing half-changed is seen afterwards.
    catch_unwind(AssertUnwindSafe(call))
        .unwrap_or_else(|_| Err(Error::Platform(format!("Windows failed while {doing}"))))
}

fn platform(error: &cpal::Error) -> Error {
    Error::Platform(error.to_string())
}

fn open_error(error: &cpal::Error, device: &str) -> Error {
    match error.kind() {
        ErrorKind::DeviceNotAvailable => Error::DeviceNotFound(device.to_owned()),
        ErrorKind::UnsupportedConfig | ErrorKind::InvalidInput => {
            Error::UnsupportedConfig(error.to_string())
        }
        _ => platform(error),
    }
}

/// Whether Windows refused an input because of the user's privacy settings. `cpal` passes the refusal
/// on as an error like any other, with the code only in its message.
fn is_denied(error: &cpal::Error) -> bool {
    let code = format!("(os error {})", E_ACCESSDENIED.0);
    error.to_string().contains(&code)
}

/// [`open_error`] for an input.
fn input_error(error: &cpal::Error, device: &str) -> Error {
    if is_denied(error) {
        return Error::NotAllowed(
            "Windows does not let Debussy use the microphone. In Windows Settings, under Privacy & \
             security > Microphone (on Windows 10, Privacy > Microphone), turn on microphone access, \
             also for desktop apps. Then arm the track again."
                .to_owned(),
        );
    }
    open_error(error, device)
}

/// Refuses to record from the input called `name` at `rate` if its own is another.
fn check_input_rate(name: &str, own: u32, rate: u32) -> Result<(), Error> {
    if own == rate {
        return Ok(());
    }
    let kilohertz = |hertz: u32| f64::from(hertz) / 1000.0;
    Err(Error::UnsupportedConfig(format!(
        "recording at the project's {} kHz while its input is set to {} kHz. In Windows' Control \
         Panel, under Sound > Recording > {name} > Properties > Advanced, choose {} kHz, then arm \
         the track again",
        kilohertz(rate),
        kilohertz(own),
        kilohertz(rate),
    )))
}

/// Checks what does not need the device.
fn check(config: &StreamConfig) -> Result<(), Error> {
    let reason = if config.input_channels == 0 && config.output_channels == 0 {
        "a stream with no channels"
    } else if config.buffer_frames == 0 {
        "a buffer of 0 frames"
    } else if config.sample_rate == 0 {
        "a sample rate of 0 Hz"
    } else if config.output_channels > 0
        && config.input_channels > 0
        && pairing::sides(&config.device.0).1.is_none()
    {
        "recording: it has no input"
    } else {
        return Ok(());
    };
    Err(Error::UnsupportedConfig(reason.to_owned()))
}

/// What `device` is part of, if Windows says.
fn hardware(device: &cpal::Device, description: &cpal::DeviceDescription) -> Option<Hardware> {
    // Neither is in `cpal`'s documented interface, which has no other way to the device's own
    // properties (ADR-0206).
    let DeviceInner::Wasapi(inner) = device.as_inner();
    Some(Hardware {
        container: sys::container_id(&inner.immdevice()?)?,
        adapter: description.driver()?.to_owned(),
    })
}

/// The ids of the default output and the default input.
struct Defaults {
    output: Option<cpal::DeviceId>,
    input: Option<cpal::DeviceId>,
}

/// A device as an output (`true`) or an input; `None` if it has gone or cannot be read.
fn endpoint(device: &cpal::Device, defaults: &Defaults) -> Option<(bool, Endpoint)> {
    contained("reading an audio device", || {
        let id = device.id().map_err(|e| platform(&e))?;
        let description = device.description().ok();
        let name = description
            .as_ref()
            .map_or_else(|| id.to_string(), |d| d.name().to_owned());
        let hardware = description.as_ref().and_then(|d| hardware(device, d));
        let is_output = device.supports_output();
        let info = if is_output {
            let mix = device.default_output_config().map_err(|e| platform(&e))?;
            let formats = device.supported_output_configs();
            describe(
                id.to_string(),
                name,
                &mix,
                formats.map_err(|e| platform(&e))?,
                defaults.output.as_ref() == Some(&id),
            )
        } else {
            let mix = match device.default_input_config() {
                Ok(mix) => Some(mix),
                Err(error) if is_denied(&error) => None,
                Err(error) => return Err(platform(&error)),
            };
            let is_default = defaults.input.as_ref() == Some(&id);
            describe_input(id.to_string(), name, mix.as_ref(), is_default)
        };
        Ok((is_output, Endpoint { info, hardware }))
    })
    .ok()
}

fn has_id(device: &cpal::Device, id: &str) -> bool {
    device.id().is_ok_and(|found| found.to_string() == id)
}

/// The output `target` means, whose id is `id`.
fn find_output(target: Target, id: &str) -> Result<cpal::Device, Error> {
    let host = cpal::default_host();
    let found = match target {
        // `cpal` tells a stream on this device, and no other, that the default has changed.
        Target::Default => host.default_output_device().filter(|d| has_id(d, id)),
        Target::Chosen => host
            .devices()
            .map_err(|e| platform(&e))?
            .find(|d| has_id(d, id) && d.supports_output()),
    };
    found.ok_or_else(|| Error::DeviceNotFound(id.to_owned()))
}

/// An input ready to open, and the format Windows records it in.
struct Input {
    id: String,
    device: cpal::Device,
    mix: SupportedStreamConfig,
}

impl Input {
    /// The input whose id is `id`, if it can record as `config` says.
    fn find(id: &str, config: &StreamConfig) -> Result<Input, Error> {
        let device = cpal::default_host()
            .devices()
            .map_err(|e| platform(&e))?
            .find(|d| has_id(d, id) && d.supports_input())
            .ok_or_else(|| Error::DeviceNotFound(id.to_owned()))?;
        let mix = device
            .default_input_config()
            .map_err(|e| input_error(&e, id))?;
        let name = device.description();
        let name = name.as_ref().map_or("the input", |d| d.name());
        check_input_rate(name, mix.sample_rate(), config.sample_rate)?;
        if config.input_channels > mix.channels() {
            return Err(Error::UnsupportedConfig(format!(
                "{} input channels",
                config.input_channels
            )));
        }
        Ok(Input {
            id: id.to_owned(),
            device,
            mix,
        })
    }

    /// Opens it, with every channel it has, as Windows gives no fewer, and its own period.
    fn start(&self, sink: InputSink, shared: &Arc<Shared>) -> Result<cpal::Stream, Error> {
        let (channels, sample_rate) = (self.mix.channels(), self.mix.sample_rate());
        let mut thread = InputThread::new(channels, sample_rate, Arc::clone(shared), sink);
        let on_error = Arc::clone(shared);
        let stream = self
            .device
            .build_input_stream::<f32, _, _>(
                cpal::StreamConfig {
                    channels,
                    sample_rate,
                    buffer_size: BufferSize::Fixed(period(&self.mix)),
                },
                move |data: &[f32], info: &cpal::InputCallbackInfo| {
                    thread.run(data, info.timestamp());
                },
                move |error: cpal::Error| on_error.stop_input(error.kind()),
                None,
            )
            .map_err(|e| input_error(&e, &self.id))?;
        stream.play().map_err(|e| input_error(&e, &self.id))?;
        Ok(stream)
    }
}

/// Opens and starts the input in `config`, which has no outputs.
fn open_input(
    config: &StreamConfig,
    callback: Box<dyn AudioCallback>,
) -> Result<WindowsStream, Error> {
    let (first, second) = pairing::sides(&config.device.0);
    let input = Input::find(second.unwrap_or(first), config)?;
    if config.input_channels != input.mix.channels() {
        return Err(Error::UnsupportedConfig(
            "some of its input channels without outputs".to_owned(),
        ));
    }
    let shared = Arc::new(Shared::default());
    let sink = InputSink::Callback {
        callback,
        max_frames: config.buffer_frames as usize,
    };
    let stream = input.start(sink, &shared)?;
    Ok(WindowsStream::new(config, shared, Some(stream), None))
}

/// Opens and starts the output in `config`, which `target` means, and its input if that is wanted.
fn open_output(
    target: Target,
    config: &StreamConfig,
    callback: Box<dyn AudioCallback>,
) -> Result<WindowsStream, Error> {
    let (output_id, input_id) = pairing::sides(&config.device.0);
    let device = find_output(target, output_id)?;
    // The input is always the one in the device's id: never the default input, which Windows could
    // move to another device by itself.
    let input = match input_id {
        Some(id) if config.input_channels > 0 => Some(Input::find(id, config)?),
        _ => None,
    };
    let shared = Arc::new(Shared::default());
    let (reader, input) = match input {
        Some(input) => {
            let (writer, reader) = capture_ring(CaptureFormat {
                channels: usize::from(config.input_channels),
                sample_rate: config.sample_rate,
                packet_frames: period(&input.mix) as usize,
                block_frames: config.buffer_frames as usize,
            });
            let stream = input.start(InputSink::Output(writer), &shared)?;
            (Some(reader), Some(stream))
        }
        None => (None, None),
    };
    let mut thread = OutputThread::new(config, Arc::clone(&shared), callback, reader);
    let on_error = Arc::clone(&shared);
    let output = device
        .build_output_stream::<f32, _, _>(
            cpal::StreamConfig {
                channels: config.output_channels,
                sample_rate: config.sample_rate,
                buffer_size: BufferSize::Fixed(config.buffer_frames),
            },
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                thread.run(data, info.timestamp());
            },
            move |error: cpal::Error| on_error.stop(error.kind()),
            None,
        )
        .map_err(|e| open_error(&e, output_id))?;
    output.play().map_err(|e| open_error(&e, output_id))?;
    // The default may have changed before the stream was there to be told. It would then play on
    // another device than the input's.
    if target == Target::Default && !has_id(&device, output_id) {
        return Err(Error::DeviceNotFound(output_id.to_owned()));
    }
    if input.is_some() {
        shared.wait_for_input(FIRST_INPUT_WAIT)?;
    }
    Ok(WindowsStream::new(config, shared, input, Some(output)))
}

/// Opens and starts `target`, which is the device in `config`.
fn open(
    target: Target,
    config: &StreamConfig,
    callback: Box<dyn AudioCallback>,
) -> Result<Box<dyn AudioStream>, Error> {
    check(config)?;
    contained("opening the audio device", || {
        let stream = if config.output_channels == 0 {
            open_input(config, callback)?
        } else {
            open_output(target, config, callback)?
        };
        let stream: Box<dyn AudioStream> = Box::new(stream);
        Ok(stream)
    })
}

impl AudioDevices for WindowsDevices {
    fn devices(&self) -> Result<Vec<DeviceInfo>, Error> {
        contained("listing the audio devices", || {
            let host = cpal::default_host();
            let defaults = Defaults {
                output: host.default_output_device().and_then(|d| d.id().ok()),
                input: host.default_input_device().and_then(|d| d.id().ok()),
            };
            let (mut outputs, mut inputs) = (Vec::new(), Vec::new());
            for device in host.devices().map_err(|e| platform(&e))? {
                match endpoint(&device, &defaults) {
                    Some((true, output)) => outputs.push(output),
                    Some((false, input)) => inputs.push(input),
                    None => {}
                }
            }
            Ok(pairing::join(outputs, inputs))
        })
    }

    fn find_saved<'a>(&self, listed: &'a [DeviceInfo], saved: &str) -> Option<&'a DeviceInfo> {
        pairing::find_saved(listed, saved)
    }

    fn open(
        &self,
        config: &StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> Result<Box<dyn AudioStream>, Error> {
        open(Target::Chosen, config, callback)
    }

    fn open_default(
        &self,
        config: &StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> Result<Box<dyn AudioStream>, Error> {
        open(Target::Default, config, callback)
    }
}

#[cfg(test)]
mod hardware_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use platform_interfaces::{Buffers, DeviceId};

    struct Silent;

    impl AudioCallback for Silent {
        fn process(&mut self, buffers: Buffers<'_>) {
            buffers.output.fill(0.0);
        }
    }

    #[test]
    fn test_contained_turns_a_panic_into_an_error() {
        let result = contained::<()>("listing", || {
            let failed: Result<(), &str> = Err("a call Windows seldom fails");
            if let Err(why) = failed {
                std::panic::panic_any(why);
            }
            Ok(())
        });
        assert!(matches!(result, Err(Error::Platform(m)) if m.contains("listing")));
        assert!(matches!(contained("x", || Ok(3)), Ok(3)));
    }

    #[test]
    fn test_open_refuses_what_no_device_can_do() {
        let good = StreamConfig {
            device: DeviceId("no such device".into()),
            sample_rate: 48_000,
            buffer_frames: 480,
            input_channels: 0,
            output_channels: 2,
        };
        assert!(check(&good).is_ok());
        let change = |change: fn(&mut StreamConfig)| {
            let mut config = good.clone();
            change(&mut config);
            config
        };
        for bad in [
            // An output that is joined with no input.
            change(|c| c.input_channels = 2),
            change(|c| c.output_channels = 0),
            change(|c| c.buffer_frames = 0),
            change(|c| c.sample_rate = 0),
        ] {
            let result = WindowsDevices::new().open(&bad, Box::new(Silent));
            assert!(
                matches!(result, Err(Error::UnsupportedConfig(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn test_open_error_tells_a_missing_device_from_a_refused_format() {
        let of = |kind: ErrorKind| open_error(&kind.into(), "x");
        assert!(matches!(
            of(ErrorKind::DeviceNotAvailable),
            Error::DeviceNotFound(_)
        ));
        assert!(matches!(
            of(ErrorKind::UnsupportedConfig),
            Error::UnsupportedConfig(_)
        ));
        assert!(matches!(of(ErrorKind::DeviceBusy), Error::Platform(_)));
    }

    #[test]
    fn test_input_error_names_the_privacy_setting_when_windows_denies_access() {
        // As `cpal` makes them of what Windows returns, with what it was doing in front.
        let windows_error = |code| cpal::Error::from(windows::core::Error::from(code));
        let denied = windows_error(E_ACCESSDENIED);
        let denied = cpal::Error::with_message(
            denied.kind(),
            format!("Failed to initialize audio client: {denied}"),
        );
        let error = input_error(&denied, "x");
        assert!(
            matches!(&error, Error::NotAllowed(m) if m.contains("Privacy & security > Microphone")),
            "{error:?}, from {denied}"
        );
        // Only that error, and only for inputs.
        let other = windows_error(windows::Win32::Foundation::E_OUTOFMEMORY);
        assert!(matches!(input_error(&other, "x"), Error::Platform(_)));
        assert!(matches!(open_error(&denied, "x"), Error::Platform(_)));
        let gone = ErrorKind::DeviceNotAvailable.into();
        assert!(matches!(input_error(&gone, "x"), Error::DeviceNotFound(_)));
    }

    #[test]
    fn test_an_input_records_only_at_its_own_rate() {
        assert!(check_input_rate("Line", 44_100, 44_100).is_ok());
        let refused = check_input_rate("Line", 48_000, 44_100)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        for words in [
            "44.1 kHz",
            "48 kHz",
            "Sound > Recording > Line > Properties",
        ] {
            assert!(refused.contains(words), "{refused}");
        }
    }
}
