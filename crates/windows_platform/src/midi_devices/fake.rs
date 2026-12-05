//! [`FakeSystem`]: MIDI without Windows, for the tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use platform_interfaces::{Message, MidiDirection};

use super::system::{Change, OnBytes, OnChange, OpenError, OutPort, System};
use super::{direction_index, lock};
use crate::clock;

/// A message an output port sent, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sent {
    pub(super) id: String,
    pub(super) host_nanos: u64,
    pub(super) message: Message,
}

#[derive(Default)]
struct State {
    endpoints: Vec<(MidiDirection, String)>,
    followers: [Option<OnChange>; 2],
    /// Endpoints another program has.
    held: BTreeSet<String>,
    /// Endpoints whose ports fail to send.
    broken: BTreeSet<String>,
    /// How long each send takes.
    slow: Duration,
    /// The open inputs.
    inputs: BTreeMap<String, Arc<OnBytes>>,
    /// The open outputs.
    outputs: BTreeSet<String>,
    /// Each endpoint opened, in order.
    opened: Vec<String>,
    /// Ports opened while another was open on their endpoint.
    doubled: usize,
    sent: Vec<Sent>,
    /// Why nothing can be followed, if so.
    absent: Option<String>,
}

/// Fake MIDI. Clones share it.
#[derive(Clone, Default)]
pub(super) struct FakeSystem(Arc<Mutex<State>>);

/// The change that `id` is there, called by its id in capitals.
fn present(direction: MidiDirection, id: &str, online: bool) -> Change {
    Change::Present {
        direction,
        id: id.to_owned(),
        name: id.to_uppercase(),
        online,
    }
}

impl FakeSystem {
    /// A system that cannot list its endpoints, and says `why`.
    pub(super) fn absent(why: &str) -> Self {
        let system = FakeSystem::default();
        lock(&system.0).absent = Some(why.to_owned());
        system
    }

    fn tell(&self, direction: MidiDirection, change: Change) {
        let follower = lock(&self.0).followers[direction_index(direction)].clone();
        if let Some(follower) = follower {
            follower(change);
        }
    }

    /// Plugs in endpoint `id`.
    pub(super) fn plug(&self, direction: MidiDirection, id: &str) {
        lock(&self.0).endpoints.push((direction, id.to_owned()));
        self.tell(direction, present(direction, id, true));
    }

    /// Unplugs endpoint `id`. Its ports stay open, and useless, until they are closed.
    pub(super) fn unplug(&self, direction: MidiDirection, id: &str) {
        lock(&self.0).endpoints.retain(|(_, e)| e != id);
        self.tell(direction, Change::Gone(direction, id.to_owned()));
    }

    /// Says that endpoint `id` can or cannot be used.
    pub(super) fn set_online(&self, direction: MidiDirection, id: &str, online: bool) {
        self.tell(direction, present(direction, id, online));
    }

    /// Stops following `direction`, as Windows may by itself.
    pub(super) fn stop_following(&self, direction: MidiDirection) {
        self.tell(direction, Change::Stopped(direction));
    }

    /// Has another program take or give back endpoint `id`.
    pub(super) fn hold(&self, id: &str, held: bool) {
        let mut state = lock(&self.0);
        if held {
            state.held.insert(id.to_owned());
        } else {
            state.held.remove(id);
        }
    }

    /// Makes sends to endpoint `id` fail, or work again.
    pub(super) fn break_sends(&self, id: &str, broken: bool) {
        let mut state = lock(&self.0);
        if broken {
            state.broken.insert(id.to_owned());
        } else {
            state.broken.remove(id);
        }
    }

    /// Makes every send take `slow`.
    pub(super) fn slow_down(&self, slow: Duration) {
        lock(&self.0).slow = slow;
    }

    /// Has endpoint `id` receive `bytes` at `host_nanos`. Returns whether its port is open.
    pub(super) fn receive(&self, id: &str, host_nanos: u64, bytes: Option<&[u8]>) -> bool {
        let input = lock(&self.0).inputs.get(id).map(Arc::clone);
        input.is_some_and(|input| {
            input(host_nanos, bytes);
            true
        })
    }

    /// The endpoints whose ports are open.
    pub(super) fn open(&self) -> Vec<String> {
        let state = lock(&self.0);
        let inputs = state.inputs.keys().cloned();
        inputs.chain(state.outputs.iter().cloned()).collect()
    }

    /// How many times endpoint `id` was opened.
    pub(super) fn times_opened(&self, id: &str) -> usize {
        lock(&self.0).opened.iter().filter(|o| *o == id).count()
    }

    /// Ports opened while another was open on their endpoint.
    pub(super) fn doubled(&self) -> usize {
        lock(&self.0).doubled
    }

    /// Everything sent.
    pub(super) fn sent(&self) -> Vec<Sent> {
        lock(&self.0).sent.clone()
    }

    /// Every message sent to endpoint `id`.
    pub(super) fn messages(&self, id: &str) -> Vec<Message> {
        let sent = self.sent();
        let to = sent.iter().filter(|s| s.id == id);
        to.map(|s| s.message).collect()
    }

    /// Why endpoint `id` cannot be opened, if it cannot.
    fn refusal(&self, direction: MidiDirection, id: &str) -> Option<OpenError> {
        let state = lock(&self.0);
        if state.held.contains(id) {
            Some(OpenError::InUse)
        } else if !state.endpoints.contains(&(direction, id.to_owned())) {
            Some(OpenError::Failed("it is not there".to_owned()))
        } else {
            None
        }
    }
}

impl System for FakeSystem {
    fn follow(&mut self, direction: MidiDirection, on_change: OnChange) -> Result<(), String> {
        let endpoints = {
            let mut state = lock(&self.0);
            if let Some(why) = &state.absent {
                return Err(why.clone());
            }
            state.followers[direction_index(direction)] = Some(Arc::clone(&on_change));
            state.endpoints.clone()
        };
        for (_, id) in endpoints.iter().filter(|(d, _)| *d == direction) {
            on_change(present(direction, id, true));
        }
        on_change(Change::Listed(direction));
        Ok(())
    }

    fn open_input(&mut self, id: &str, on_bytes: OnBytes) -> Result<Box<dyn Send>, OpenError> {
        if let Some(refusal) = self.refusal(MidiDirection::Input, id) {
            return Err(refusal);
        }
        let mut state = lock(&self.0);
        state.opened.push(id.to_owned());
        let before = state.inputs.insert(id.to_owned(), Arc::new(on_bytes));
        state.doubled += usize::from(before.is_some());
        Ok(Box::new(FakeInput {
            id: id.to_owned(),
            system: self.clone(),
        }))
    }

    fn open_output(&mut self, id: &str) -> Result<Arc<dyn OutPort>, OpenError> {
        if let Some(refusal) = self.refusal(MidiDirection::Output, id) {
            return Err(refusal);
        }
        let mut state = lock(&self.0);
        state.opened.push(id.to_owned());
        let new = state.outputs.insert(id.to_owned());
        state.doubled += usize::from(!new);
        Ok(Arc::new(FakeOutput {
            id: id.to_owned(),
            system: self.clone(),
        }))
    }
}

/// An open input.
struct FakeInput {
    id: String,
    system: FakeSystem,
}

impl Drop for FakeInput {
    fn drop(&mut self) {
        lock(&self.system.0).inputs.remove(&self.id);
    }
}

/// An open output.
struct FakeOutput {
    id: String,
    system: FakeSystem,
}

impl OutPort for FakeOutput {
    fn send(&self, message: &Message) -> Result<(), String> {
        let host_nanos = clock::host_nanos();
        let slow = lock(&self.system.0).slow;
        if !slow.is_zero() {
            std::thread::sleep(slow);
        }
        let mut state = lock(&self.system.0);
        if state.broken.contains(&self.id) {
            return Err("it is broken".to_owned());
        }
        state.sent.push(Sent {
            id: self.id.clone(),
            host_nanos,
            message: *message,
        });
        Ok(())
    }

    fn close(&self) {
        lock(&self.system.0).outputs.remove(&self.id);
    }
}
