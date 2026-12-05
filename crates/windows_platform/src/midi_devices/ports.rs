//! [`Ports`]: the thread that follows the endpoints and opens and closes the ports, so that no other
//! thread waits for Windows to do it (ADR-0213).

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use platform_interfaces::{MidiDirection, MidiEndpointId, MidiEndpointInfo};

use super::inlets::Inlets;
use super::outlets::Outlets;
use super::system::{Change, OnChange, System};
use super::{Refusal, direction_index, lock};

/// How long after a port could not be opened it is tried again, the first time: a device just
/// plugged in may not be ready.
const FIRST_RETRY: Duration = Duration::from_millis(500);

/// How long after that it is tried again, for as long as it is wanted.
const RETRY: Duration = Duration::from_secs(2);

/// Both directions.
const DIRECTIONS: [MidiDirection; 2] = [MidiDirection::Input, MidiDirection::Output];

/// Something for the thread to do.
pub(super) enum Command {
    /// Take note of a change, and tell the listeners.
    Change(Change),
    /// Open the ports now wanted, and close the others.
    Look,
    /// End.
    Quit,
}

/// Code that is told of changes.
type Listener = Arc<dyn Fn() + Send + Sync>;

/// What the thread knows of the endpoints, for other threads to read.
#[derive(Default)]
pub(super) struct Found {
    /// The endpoints there now.
    pub(super) endpoints: Mutex<Vec<MidiEndpointInfo>>,
    /// Why they cannot be followed, if they cannot.
    pub(super) error: Mutex<Option<String>>,
    pub(super) listeners: Mutex<Vec<Listener>>,
}

impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found").finish_non_exhaustive()
    }
}

impl Found {
    /// Endpoint `id` of `direction`, if it is there.
    pub(super) fn find(&self, direction: MidiDirection, id: &str) -> Option<MidiEndpointInfo> {
        let endpoints = lock(&self.endpoints);
        let mut all = endpoints.iter();
        all.find(|e| e.direction == direction && e.id.0 == id)
            .cloned()
    }

    /// Tells the listeners of a change.
    fn tell(&self) {
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            listener();
        }
    }
}

/// A port that could not be opened.
struct Failing {
    /// How often that was tried.
    tries: u32,
    /// When it is tried again.
    next: Instant,
}

/// The thread's own state.
pub(super) struct Ports<S> {
    system: S,
    found: Arc<Found>,
    inlets: Arc<Inlets>,
    outlets: Arc<Outlets>,
    /// The open inputs, by endpoint. The outputs are in `outlets`.
    inputs: BTreeMap<String, Box<dyn Send>>,
    failing: BTreeMap<(usize, String), Failing>,
    /// Whether every endpoint has been found since the last following began, by
    /// [`direction_index`].
    listed: [bool; 2],
    on_change: OnChange,
}

impl<S: System> Ports<S> {
    /// No ports yet. What `system` finds is sent back through `commands`.
    pub(super) fn new(
        system: S,
        found: Arc<Found>,
        inlets: Arc<Inlets>,
        outlets: Arc<Outlets>,
        commands: Sender<Command>,
    ) -> Self {
        Ports {
            system,
            found,
            inlets,
            outlets,
            inputs: BTreeMap::new(),
            failing: BTreeMap::new(),
            listed: [false; 2],
            on_change: Arc::new(move |change| {
                // Nobody listens once the thread has ended.
                let _ = commands.send(Command::Change(change));
            }),
        }
    }

    /// The thread: does what `commands` says until [`Command::Quit`], then closes every port.
    pub(super) fn run(mut self, commands: &Receiver<Command>) {
        for direction in DIRECTIONS {
            self.follow(direction);
        }
        loop {
            let command = match self.retry_in() {
                Some(wait) => commands.recv_timeout(wait),
                None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match command {
                Ok(Command::Change(change)) => self.change(change),
                Ok(Command::Look) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            }
            self.look();
        }
        self.close_unused();
    }

    /// Closes the outputs' ports that are out of use.
    fn close_unused(&self) {
        for port in self.outlets.take_unused() {
            port.close();
        }
    }

    /// How long until a port is to be tried again, if one is.
    fn retry_in(&self) -> Option<Duration> {
        let next = self.failing.values().map(|f| f.next).min()?;
        Some(next.saturating_duration_since(Instant::now()))
    }

    /// Starts following the endpoints of `direction`.
    fn follow(&mut self, direction: MidiDirection) {
        self.listed[direction_index(direction)] = false;
        if let Err(why) = self.system.follow(direction, Arc::clone(&self.on_change)) {
            *lock(&self.found.error) = Some(why);
            self.found.tell();
        }
    }

    /// Takes note of `change`, and tells the listeners if the endpoints are not as they were.
    fn change(&mut self, change: Change) {
        match change {
            Change::Present {
                direction,
                id,
                name,
                online,
            } => {
                let before = self.found.find(direction, &id);
                if !online && before.is_some_and(|e| e.online) {
                    self.lose(direction, &id);
                }
                let now = MidiEndpointInfo {
                    id: MidiEndpointId(id),
                    name,
                    direction,
                    online,
                };
                let mut endpoints = lock(&self.found.endpoints);
                let same = |e: &&mut MidiEndpointInfo| e.direction == direction && e.id == now.id;
                match endpoints.iter_mut().find(same) {
                    Some(before) if *before == now => return,
                    Some(before) => *before = now,
                    None => endpoints.push(now),
                }
            }
            Change::Gone(direction, id) => {
                self.lose(direction, &id);
                lock(&self.found.endpoints).retain(|e| e.direction != direction || e.id.0 != id);
            }
            Change::Listed(direction) => {
                self.listed[direction_index(direction)] = true;
                return;
            }
            Change::Stopped(direction) => {
                // Started again only if it got somewhere, so that it does not go on for ever. The
                // endpoints are then all found anew.
                if !self.listed[direction_index(direction)] {
                    *lock(&self.found.error) = Some("Windows stopped listing them".to_owned());
                } else {
                    let there = lock(&self.found.endpoints).clone();
                    for endpoint in there.iter().filter(|e| e.direction == direction) {
                        self.lose(direction, &endpoint.id.0);
                    }
                    lock(&self.found.endpoints).retain(|e| e.direction != direction);
                    self.follow(direction);
                }
            }
        }
        self.found.tell();
    }

    /// Closes the port of endpoint `id`, which cannot be used any more, and has its users told.
    fn lose(&mut self, direction: MidiDirection, id: &str) {
        match direction {
            MidiDirection::Input => {
                drop(self.inputs.remove(id));
                self.inlets.gone(id);
            }
            MidiDirection::Output => {
                self.outlets.gone(id);
                self.close_unused();
            }
        }
    }

    /// Closes the ports nobody uses, and opens those that are wanted and there, unless they could not
    /// be opened a moment ago.
    fn look(&mut self) {
        let wanted = [self.inlets.wanted(), self.outlets.wanted()];
        self.failing
            .retain(|(direction, id), _| wanted[*direction].contains(id));
        self.inputs.retain(|id, _| wanted[0].contains(id));
        self.close_unused();
        let open = self.outlets.open();
        for direction in DIRECTIONS {
            for id in &wanted[direction_index(direction)] {
                let is_open = match direction {
                    MidiDirection::Input => self.inputs.contains_key(id),
                    MidiDirection::Output => open.contains(id),
                };
                let there = self.found.find(direction, id).filter(|e| e.online);
                match there {
                    None => {
                        self.failing
                            .remove(&(direction_index(direction), id.clone()));
                    }
                    Some(endpoint) if !is_open => self.open(&endpoint),
                    Some(_) => {}
                }
            }
        }
    }

    /// Opens `endpoint`'s port, unless it could not be opened a moment ago.
    fn open(&mut self, endpoint: &MidiEndpointInfo) {
        let id = &endpoint.id.0;
        let key = (direction_index(endpoint.direction), id.clone());
        let tries = match self.failing.get(&key) {
            // An input or output opened since then is told at the next try.
            Some(failing) if failing.next > Instant::now() => return,
            Some(failing) => failing.tries,
            None => 0,
        };
        let result = match endpoint.direction {
            MidiDirection::Input => {
                let receiver = self.inlets.receiver(id);
                self.system.open_input(id, receiver).map(|port| {
                    self.inputs.insert(id.clone(), port);
                    self.inlets.opened(id);
                })
            }
            MidiDirection::Output => {
                let opened = self.system.open_output(id);
                opened.map(|port| self.outlets.opened(id, port))
            }
        };
        let Err(error) = result else {
            self.failing.remove(&key);
            return;
        };
        // The first time may be because the device is not ready.
        if tries > 0 {
            let refusal = Refusal::new(&endpoint.name, &error);
            match endpoint.direction {
                MidiDirection::Input => self.inlets.refused(id, &refusal),
                MidiDirection::Output => self.outlets.refused(id, &refusal),
            }
        }
        let wait = if tries == 0 { FIRST_RETRY } else { RETRY };
        let failing = Failing {
            tries: tries + 1,
            next: Instant::now() + wait,
        };
        self.failing.insert(key, failing);
    }
}
