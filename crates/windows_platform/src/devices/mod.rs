//! [`WindowsDevices`]: audio outputs through `cpal`, which uses WASAPI in shared mode, behind
//! `platform_interfaces` (`docs/architecture/platform.md` "Windows audio output", ADR-0202).
//!
//! In shared mode Windows mixes every program's sound at one rate and in one period per device,
//! about 10 ms. A stream at another rate is converted by Windows, and one that asks for a smaller
//! buffer still gets a callback per period.
//!
//! - `describe`: a device's [`DeviceInfo`] from what `cpal` reports.
//! - `stream`: an open stream: what runs on its audio thread, and what stops it.

mod describe;
mod stream;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind};
use platform_interfaces::{
    AudioCallback, AudioDevices, AudioStream, DeviceInfo, Error, StreamConfig,
};

use describe::describe;
use stream::{OutputThread, Shared, WindowsStream};

// `contained` cannot stop a panic that ends the program at once.
#[cfg(not(panic = "unwind"))]
compile_error!("windows_platform needs `panic = \"unwind\"` (ADR-0204)");

/// The Windows audio output devices.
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

/// Checks what does not need the device.
fn check(config: &StreamConfig) -> Result<(), Error> {
    let reason = if config.input_channels > 0 {
        "recording, which is not available on Windows yet"
    } else if config.output_channels == 0 {
        "a stream with no channels"
    } else if config.buffer_frames == 0 {
        "a buffer of 0 frames"
    } else if config.sample_rate == 0 {
        "a sample rate of 0 Hz"
    } else {
        return Ok(());
    };
    Err(Error::UnsupportedConfig(reason.to_owned()))
}

/// The info of `device`; `None` if it is not an output, or has gone or cannot be read.
fn output_info(device: &cpal::Device, default: Option<&cpal::DeviceId>) -> Option<DeviceInfo> {
    contained("reading an audio device", || {
        if !device.supports_output() {
            return Ok(None);
        }
        let id = device.id().map_err(|e| platform(&e))?;
        let name = device
            .description()
            .map_or_else(|_| id.to_string(), |d| d.name().to_owned());
        let mix = device.default_output_config().map_err(|e| platform(&e))?;
        let formats = device.supported_output_configs();
        Ok(Some(describe(
            id.to_string(),
            name,
            &mix,
            formats.map_err(|e| platform(&e))?,
            default == Some(&id),
        )))
    })
    .unwrap_or_default()
}

/// The device `target` means, whose id is `id`.
fn find(target: Target, id: &str) -> Result<cpal::Device, Error> {
    let host = cpal::default_host();
    let is_it = |d: &cpal::Device| d.id().is_ok_and(|found| found.to_string() == id);
    let found = match target {
        // `cpal` tells a stream on this device, and no other, that the default has changed.
        Target::Default => host.default_output_device().filter(is_it),
        Target::Chosen => host
            .devices()
            .map_err(|e| platform(&e))?
            .find(|d| is_it(d) && d.supports_output()),
    };
    found.ok_or_else(|| Error::DeviceNotFound(id.to_owned()))
}

/// Opens and starts `target`, which is the device in `config`.
fn open(
    target: Target,
    config: &StreamConfig,
    callback: Box<dyn AudioCallback>,
) -> Result<Box<dyn AudioStream>, Error> {
    check(config)?;
    contained("opening the audio device", || {
        let name = config.device.0.as_str();
        let device = find(target, name)?;
        let shared = Arc::new(Shared::default());
        let mut thread = OutputThread::new(config, Arc::clone(&shared), callback);
        let on_error = Arc::clone(&shared);
        let stream = device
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
            .map_err(|e| open_error(&e, name))?;
        stream.play().map_err(|e| open_error(&e, name))?;
        let stream: Box<dyn AudioStream> = Box::new(WindowsStream::new(config, shared, stream));
        Ok(stream)
    })
}

impl AudioDevices for WindowsDevices {
    fn devices(&self) -> Result<Vec<DeviceInfo>, Error> {
        contained("listing the audio devices", || {
            let host = cpal::default_host();
            let default = host.default_output_device().and_then(|d| d.id().ok());
            Ok(host
                .devices()
                .map_err(|e| platform(&e))?
                .filter_map(|device| output_info(&device, default.as_ref()))
                .collect())
        })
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
}
