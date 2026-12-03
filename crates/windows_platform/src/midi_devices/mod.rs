//! [`WindowsMidi`]: MIDI devices through the Windows Runtime (`docs/architecture/platform.md`
//! "Windows MIDI devices", ADR-0210).
//!
//! Two threads do what may wait. One follows the endpoints, and opens and closes the ports; the other
//! sends each message when it is due. Opening an input or output only says that it is wanted, so it
//! returns at once; why its port could not be opened comes later, from `take_error`.
//!
//! - `system`, `winrt`: what Windows does, as a trait and as it is.
//! - `ports`: the thread that follows the endpoints and opens the ports.
//! - `inlets`, `parser`, `port_clock`: the open inputs, the bytes they receive, and when.
//! - `outlets`, `queue`: the open outputs, and the messages waiting to be sent.

mod inlets;
mod outlets;
mod parser;
mod port_clock;
mod ports;
mod queue;
mod system;
mod winrt;

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use platform_interfaces::{
    Error, Message, MidiDevices, MidiDirection, MidiEndpointId, MidiEndpointInfo, MidiInput,
    MidiInputCallback, MidiOutput,
};

use crate::clock;
use inlets::{Inlets, Report};
use outlets::{OnFailure, Outlets};
use ports::{Command, Found, Ports};
use system::{OpenError, System};
use winrt::WinRt;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a pair that has something for each direction keeps it.
fn direction_index(direction: MidiDirection) -> usize {
    match direction {
        MidiDirection::Input => 0,
        MidiDirection::Output => 1,
    }
}

/// That a port could not be opened, in the user's terms.
#[derive(Debug)]
struct Refusal {
    in_use: bool,
    message: String,
}

impl Refusal {
    /// `error`, of the endpoint called `name`.
    fn new(name: &str, error: &OpenError) -> Self {
        let message = match error {
            OpenError::InUse => format!(
                "The MIDI port \"{name}\" could not be opened: another program may be using it. \
                 Close that program; Debussy keeps trying"
            ),
            OpenError::Failed(why) => {
                format!("The MIDI port \"{name}\" could not be opened: {why}")
            }
        };
        Refusal {
            in_use: *error == OpenError::InUse,
            message,
        }
    }

    /// It as the platform's error.
    fn error(&self) -> Error {
        let message = self.message.clone();
        if self.in_use {
            Error::NotAllowed(message)
        } else {
            Error::Platform(message)
        }
    }
}

/// What [`WindowsMidi`] and everything it opened share. The threads end with it.
#[derive(Debug)]
struct Core {
    found: Arc<Found>,
    inlets: Arc<Inlets>,
    outlets: Arc<Outlets>,
    commands: Sender<Command>,
}

impl Core {
    /// Has the ports looked at again, as one may be wanted that was not, or the other way round.
    fn look(&self) {
        // The thread ends only with this.
        let _ = self.commands.send(Command::Look);
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // Neither is waited for: every output has been closed, and one may be stuck in a driver.
        let _ = self.commands.send(Command::Quit);
        self.outlets.quit();
    }
}

/// MIDI devices through the Windows Runtime.
#[derive(Debug)]
pub struct WindowsMidi {
    core: Arc<Core>,
}

impl WindowsMidi {
    /// Starts finding the system's MIDI devices. Returns at once; the devices already there come to
    /// [`MidiDevices::endpoints`] within moments, as if they had just been plugged in.
    ///
    /// # Errors
    ///
    /// [`Error::Platform`] if Windows gives no thread or timer.
    pub fn new() -> Result<Self, Error> {
        WindowsMidi::over(WinRt::default())
    }

    /// The MIDI devices of `system`.
    fn over(system: impl System) -> Result<Self, Error> {
        let failed = |e: &dyn std::fmt::Display| Error::Platform(e.to_string());
        let (commands, received) = mpsc::channel();
        let core = Core {
            found: Arc::default(),
            inlets: Arc::default(),
            outlets: Arc::new(Outlets::new().map_err(|e| failed(&e))?),
            commands,
        };
        let ports = Ports::new(
            system,
            Arc::clone(&core.found),
            Arc::clone(&core.inlets),
            Arc::clone(&core.outlets),
            core.commands.clone(),
        );
        // If a thread cannot be started, dropping `core` ends the other.
        std::thread::Builder::new()
            .name("midi-ports".to_owned())
            .spawn(move || ports.run(&received))
            .map_err(|e| failed(&e))?;
        let outlets = Arc::clone(&core.outlets);
        let commands = core.commands.clone();
        let on_failure: OnFailure = Box::new(move || {
            let _ = commands.send(Command::Look);
        });
        std::thread::Builder::new()
            .name("midi-send".to_owned())
            .spawn(move || outlets.run(&on_failure))
            .map_err(|e| failed(&e))?;
        Ok(WindowsMidi {
            core: Arc::new(core),
        })
    }

    /// Checks that there is an endpoint `id` of `direction`.
    fn check(&self, direction: MidiDirection, id: &MidiEndpointId) -> Result<(), Error> {
        match self.core.found.find(direction, &id.0) {
            Some(_) => Ok(()),
            None => Err(Error::MidiEndpointNotFound(id.0.clone())),
        }
    }
}

impl MidiDevices for WindowsMidi {
    fn endpoints(&self) -> Result<Vec<MidiEndpointInfo>, Error> {
        match lock(&self.core.found.error).as_ref() {
            Some(why) => Err(Error::Platform(format!("MIDI devices: {why}"))),
            None => Ok(lock(&self.core.found.endpoints).clone()),
        }
    }

    fn on_change(&self, listener: Box<dyn Fn() + Send + Sync>) {
        lock(&self.core.found.listeners).push(Arc::from(listener));
    }

    fn open_input(
        &self,
        id: &MidiEndpointId,
        callback: Box<dyn MidiInputCallback>,
    ) -> Result<Box<dyn MidiInput>, Error> {
        self.check(MidiDirection::Input, id)?;
        let (key, report) = self.core.inlets.add(&id.0, callback);
        self.core.look();
        Ok(Box::new(WindowsInput {
            id: id.clone(),
            key,
            report,
            core: Arc::clone(&self.core),
        }))
    }

    fn open_output(&self, id: &MidiEndpointId) -> Result<Box<dyn MidiOutput>, Error> {
        self.check(MidiDirection::Output, id)?;
        let key = self.core.outlets.add(&id.0);
        self.core.look();
        Ok(Box::new(WindowsOutput {
            id: id.clone(),
            key,
            core: Arc::clone(&self.core),
        }))
    }

    fn host_nanos(&self) -> u64 {
        clock::host_nanos()
    }
}

/// An open input.
struct WindowsInput {
    id: MidiEndpointId,
    key: u64,
    report: Arc<Report>,
    core: Arc<Core>,
}

impl MidiInput for WindowsInput {
    fn endpoint(&self) -> &MidiEndpointId {
        &self.id
    }

    fn take_error(&mut self) -> Option<Error> {
        self.report.take_error()
    }

    fn dropped(&self) -> u64 {
        self.report.dropped()
    }
}

impl Drop for WindowsInput {
    fn drop(&mut self) {
        self.core.inlets.remove(&self.id.0, self.key);
        self.core.look();
    }
}

/// An open output.
struct WindowsOutput {
    id: MidiEndpointId,
    key: u64,
    core: Arc<Core>,
}

impl MidiOutput for WindowsOutput {
    fn endpoint(&self) -> &MidiEndpointId {
        &self.id
    }

    fn send(&mut self, at_host_nanos: Option<u64>, messages: &[Message]) -> Result<(), Error> {
        self.core.outlets.send(self.key, at_host_nanos, messages)
    }

    fn take_error(&mut self) -> Option<Error> {
        self.core.outlets.take_error(self.key)
    }
}

impl Drop for WindowsOutput {
    fn drop(&mut self) {
        self.core.outlets.close(self.key);
        self.core.look();
    }
}

#[cfg(test)]
mod fake;
#[cfg(test)]
mod hardware_tests;
#[cfg(test)]
mod tests;
