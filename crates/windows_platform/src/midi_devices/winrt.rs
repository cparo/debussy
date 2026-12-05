//! [`WinRt`]: the Windows Runtime's MIDI, `Windows.Devices.Midi` (ADR-0210). Its classes are safe to
//! call. The operations are waited for, so nothing here may run on a window's thread.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use platform_interfaces::{Message, MidiDirection};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Devices::Midi::{IMidiMessage, MidiInPort, MidiMessageReceivedEventArgs, MidiOutPort};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::Foundation::{
    E_ACCESSDENIED, ERROR_BUSY, ERROR_SHARING_VIOLATION, S_OK, WIN32_ERROR,
};
use windows::core::{HRESULT, HSTRING, IInspectable, Interface, Ref, Result};

use super::port_clock::PortClock;
use super::system::{Change, OnBytes, OnChange, OpenError, OutPort, System};
use super::{direction_index, lock};
use crate::clock;

/// How many bytes of a message are read at a time.
const CHUNK_BYTES: usize = 64;

/// Windows' words for `error`.
fn words(error: &windows::core::Error) -> String {
    format!("{} ({:#010X})", error.message().trim(), error.code().0)
}

/// `error` as a reason why a port could not be opened. A port that Windows does not give is a null
/// object, which is an error whose code says success.
fn open_error(error: &windows::core::Error) -> OpenError {
    let in_use = |e: WIN32_ERROR| HRESULT::from_win32(e.0);
    let codes = [
        S_OK,
        E_ACCESSDENIED,
        in_use(ERROR_SHARING_VIOLATION),
        in_use(ERROR_BUSY),
    ];
    if codes.contains(&error.code()) {
        OpenError::InUse
    } else {
        OpenError::Failed(words(error))
    }
}

/// The Windows Runtime's MIDI, with the watchers now following it.
#[derive(Debug, Default)]
pub(super) struct WinRt {
    /// By [`direction_index`].
    watchers: [Option<Watching>; 2],
}

/// A watcher, which dropping this stops.
#[derive(Debug)]
struct Watching(DeviceWatcher);

impl Drop for Watching {
    fn drop(&mut self) {
        // One that has stopped by itself refuses, which changes nothing.
        let _ = self.0.Stop();
    }
}

/// Tells `on_change` how `info` is now.
fn tell(
    direction: MidiDirection,
    info: &DeviceInformation,
    on_change: &OnChange,
) -> Result<String> {
    let id = info.Id()?.to_string_lossy();
    on_change(Change::Present {
        direction,
        id: id.clone(),
        name: info.Name()?.to_string_lossy(),
        online: info.IsEnabled()?,
    });
    Ok(id)
}

/// Starts a watcher of the endpoints of `direction`.
fn watch(direction: MidiDirection, on_change: &OnChange) -> Result<Watching> {
    let selector = match direction {
        MidiDirection::Input => MidiInPort::GetDeviceSelector()?,
        MidiDirection::Output => MidiOutPort::GetDeviceSelector()?,
    };
    let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
    // What each update is an update of.
    let known = Arc::new(Mutex::new(BTreeMap::new()));

    let (devices, changed) = (Arc::clone(&known), Arc::clone(on_change));
    watcher.Added(&TypedEventHandler::new(
        move |_, info: Ref<DeviceInformation>| {
            let info = info.ok()?;
            let id = tell(direction, info, &changed)?;
            lock(&devices).insert(id, info.clone());
            Ok(())
        },
    ))?;
    let (devices, changed) = (Arc::clone(&known), Arc::clone(on_change));
    watcher.Updated(&TypedEventHandler::new(
        move |_, update: Ref<DeviceInformationUpdate>| {
            let update = update.ok()?;
            let info = lock(&devices).get(&update.Id()?.to_string_lossy()).cloned();
            if let Some(info) = info {
                info.Update(update)?;
                tell(direction, &info, &changed)?;
            }
            Ok(())
        },
    ))?;
    let changed = Arc::clone(on_change);
    watcher.Removed(&TypedEventHandler::new(
        move |_, update: Ref<DeviceInformationUpdate>| {
            let id = update.ok()?.Id()?.to_string_lossy();
            lock(&known).remove(&id);
            changed(Change::Gone(direction, id));
            Ok(())
        },
    ))?;
    let changed = Arc::clone(on_change);
    watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _: Ref<IInspectable>| {
        changed(Change::Listed(direction));
        Ok(())
    }))?;
    let changed = Arc::clone(on_change);
    watcher.Stopped(&TypedEventHandler::new(move |_, _: Ref<IInspectable>| {
        changed(Change::Stopped(direction));
        Ok(())
    }))?;
    watcher.Start()?;
    Ok(Watching(watcher))
}

impl System for WinRt {
    fn follow(
        &mut self,
        direction: MidiDirection,
        on_change: OnChange,
    ) -> std::result::Result<(), String> {
        let watching = watch(direction, &on_change).map_err(|e| words(&e))?;
        self.watchers[direction_index(direction)] = Some(watching);
        Ok(())
    }

    fn open_input(
        &mut self,
        id: &str,
        on_bytes: OnBytes,
    ) -> std::result::Result<Box<dyn Send>, OpenError> {
        let port = open_input(id, on_bytes).map_err(|e| open_error(&e))?;
        Ok(Box::new(port))
    }

    fn open_output(&mut self, id: &str) -> std::result::Result<Arc<dyn OutPort>, OpenError> {
        let open = || -> Result<MidiOutPort> {
            MidiOutPort::FromIdAsync(&HSTRING::from(id))?.join()?.cast()
        };
        Ok(Arc::new(Output(open().map_err(|e| open_error(&e))?)))
    }
}

/// An open input port, which dropping this closes.
struct Input {
    port: MidiInPort,
    /// What removes the handler.
    token: i64,
}

impl Drop for Input {
    fn drop(&mut self) {
        // As for an output.
        let _ = self.port.RemoveMessageReceived(self.token);
        let _ = self.port.Close();
    }
}

/// Opens the input `id`.
fn open_input(id: &str, on_bytes: OnBytes) -> Result<Input> {
    let port = MidiInPort::FromIdAsync(&HSTRING::from(id))?.join()?;
    let times = Mutex::new(PortClock::new(clock::host_nanos()));
    let token = port.MessageReceived(&TypedEventHandler::new(
        move |_, args: Ref<MidiMessageReceivedEventArgs>| {
            let arrival = clock::host_nanos();
            let message = args.ok().and_then(|args| args.Message());
            let stamp = message.as_ref().ok().and_then(|m| m.Timestamp().ok());
            let host_nanos = match stamp {
                Some(stamp) => lock(&times).host_nanos(stamp.Duration, arrival),
                None => lock(&times).unstamped(arrival),
            };
            let read = message.and_then(|m| read(&m, |bytes| on_bytes(host_nanos, Some(bytes))));
            if read.is_err() {
                on_bytes(host_nanos, None);
            }
            Ok(())
        },
    ))?;
    Ok(Input { port, token })
}

/// Calls `each` with the bytes of `message`, [`CHUNK_BYTES`] or fewer at a time.
fn read(message: &IMidiMessage, mut each: impl FnMut(&[u8])) -> Result<()> {
    let reader = DataReader::FromBuffer(&message.RawData()?)?;
    let mut left = reader.UnconsumedBufferLength()? as usize;
    let mut chunk = [0_u8; CHUNK_BYTES];
    while left > 0 {
        let part = &mut chunk[..left.min(CHUNK_BYTES)];
        reader.ReadBytes(part)?;
        each(part);
        left -= part.len();
    }
    Ok(())
}

/// An open output port.
struct Output(MidiOutPort);

impl OutPort for Output {
    fn send(&self, message: &Message) -> std::result::Result<(), String> {
        let send = || -> Result<()> {
            let writer = DataWriter::new()?;
            writer.WriteBytes(message.bytes())?;
            self.0.SendBuffer(&writer.DetachBuffer()?)
        };
        send().map_err(|e| words(&e))
    }

    fn close(&self) {
        // A port whose device has gone may refuse, and is closed all the same.
        let _ = self.0.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Devices::Midi::{MidiNoteOnMessage, MidiSystemExclusiveMessage};

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// The bytes [`read`] finds in `message`, and in how many parts.
    fn bytes(message: &IMidiMessage) -> Result<(Vec<u8>, usize)> {
        let (mut all, mut parts) = (Vec::new(), 0);
        read(message, |part| {
            all.extend_from_slice(part);
            parts += 1;
        })?;
        Ok((all, parts))
    }

    #[test]
    fn test_read_gives_a_message_s_bytes_in_parts() -> TestResult {
        let note: IMidiMessage = MidiNoteOnMessage::CreateMidiNoteOnMessage(3, 60, 100)?.cast()?;
        assert_eq!(bytes(&note)?, (vec![0x93, 60, 100], 1));
        let mut long = vec![0xF0];
        long.extend((0..198).map(|i| (i % 128) as u8));
        long.push(0xF7);
        let writer = DataWriter::new()?;
        writer.WriteBytes(&long)?;
        let sysex: IMidiMessage =
            MidiSystemExclusiveMessage::CreateMidiSystemExclusiveMessage(&writer.DetachBuffer()?)?
                .cast()?;
        assert_eq!(bytes(&sysex)?, (long, 4));
        Ok(())
    }

    #[test]
    fn test_open_error_tells_a_port_in_use_from_other_failures() {
        let coded = |code| windows::core::Error::from_hresult(code);
        for code in [0x8007_0005_u32, 0x8007_0020, 0x8007_00AA] {
            assert_eq!(open_error(&coded(HRESULT(code as i32))), OpenError::InUse);
        }
        // What the `windows` crate makes of a null object.
        assert_eq!(open_error(&windows::core::Error::empty()), OpenError::InUse);
        let other = open_error(&coded(HRESULT(0x8007_0002_u32 as i32)));
        assert!(matches!(other, OpenError::Failed(m) if m.contains("0x80070002")));
    }

    #[test]
    fn test_open_an_endpoint_that_is_not_there_fails() {
        let mut system = WinRt::default();
        assert!(system.open_output("no such endpoint").is_err());
        assert!(
            system
                .open_input("no such endpoint", Box::new(|_, _| {}))
                .is_err()
        );
    }
}
