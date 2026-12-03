//! [`Outlets`]: the open outputs, and the one thread that sends their messages when they are due
//! (ADR-0211). Windows' own send has no time, so the messages wait here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use platform_interfaces::Error;
use platform_interfaces::Message;

use super::queue::{Queue, starts_a_note};
use super::system::OutPort;
use super::{Refusal, lock};
use crate::clock;
use crate::sys::{Alarm, Failure, ProAudio};

/// The longest that closing an output waits for its last messages to be sent. Only a port that does
/// not take them makes it wait this long.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

/// Told that a port failed and is to be closed: see [`Outlets::take_unused`].
pub(super) type OnFailure = Box<dyn Fn() + Send>;

/// One open output.
#[derive(Debug)]
struct Output {
    /// The endpoint it is on.
    id: String,
    /// Whether messages of it were lost with its port, and it has not been told.
    interrupted: bool,
    /// The next answer of [`Outlets::take_error`].
    error: Option<Error>,
    /// Whether it has been told that the port could not be opened, since the port last was.
    refused: bool,
}

/// What the outputs, the sender and the thread that opens ports share.
#[derive(Default)]
struct State {
    queue: Queue,
    /// Every open output, by its key.
    outputs: BTreeMap<u64, Output>,
    next_key: u64,
    /// The open ports, by endpoint.
    ports: BTreeMap<String, Arc<dyn OutPort>>,
    /// Ports out of use that are still to be closed, on a thread that may wait.
    unused: Vec<Arc<dyn OutPort>>,
    /// Outputs to close, each with what to tell when its last message has been sent.
    closing: Vec<(u64, SyncSender<()>)>,
    quit: bool,
}

impl State {
    /// Takes away endpoint `id`'s port, with the messages waiting for it, and has its outputs told
    /// that they were interrupted.
    fn lose(&mut self, id: &str, why: &str) {
        self.unused.extend(self.ports.remove(id));
        for (key, output) in self.outputs.iter_mut().filter(|(_, o)| o.id == id) {
            self.queue.take(*key);
            output.refused = false;
            output.interrupted = true;
            output.error = Some(Error::StreamStopped(format!("MIDI output {id} {why}")));
        }
    }
}

/// A message on its way out.
struct Job {
    id: String,
    port: Arc<dyn OutPort>,
    message: Message,
}

/// The open outputs.
pub(super) struct Outlets {
    state: Mutex<State>,
    alarm: Alarm,
}

impl std::fmt::Debug for Outlets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Outlets").finish_non_exhaustive()
    }
}

impl Outlets {
    /// No outputs, and nothing sending yet: see [`Outlets::run`].
    ///
    /// # Errors
    ///
    /// If Windows gives no timer.
    pub(super) fn new() -> Result<Self, Failure> {
        Ok(Outlets {
            state: Mutex::default(),
            alarm: Alarm::new()?,
        })
    }

    /// Adds an output on endpoint `id`, and returns its key.
    pub(super) fn add(&self, id: &str) -> u64 {
        let mut state = lock(&self.state);
        let key = state.next_key;
        state.next_key += 1;
        let output = Output {
            id: id.to_owned(),
            interrupted: false,
            error: None,
            refused: false,
        };
        state.outputs.insert(key, output);
        key
    }

    /// Queues `messages` from output `key`, due at host time `at` or now.
    ///
    /// # Errors
    ///
    /// [`Error::StreamStopped`] while the port is not open, and once after messages were lost with
    /// it; [`Error::Platform`] if too many are waiting. None of `messages` is sent then.
    pub(super) fn send(
        &self,
        key: u64,
        at: Option<u64>,
        messages: &[Message],
    ) -> Result<(), Error> {
        let due = at.unwrap_or_else(clock::host_nanos);
        let mut state = lock(&self.state);
        let state = &mut *state;
        let stopped = |why: &str| Err(Error::StreamStopped(format!("the MIDI output {why}")));
        let Some(output) = state.outputs.get_mut(&key) else {
            return stopped("is closed");
        };
        let interrupted = std::mem::take(&mut output.interrupted);
        if interrupted {
            // This call tells of it, so `take_error` does not as well.
            output.error = None;
        }
        if !state.ports.contains_key(&output.id) {
            return stopped("is not open now");
        }
        if interrupted {
            return stopped("was interrupted");
        }
        let soonest = state.queue.next_due().is_none_or(|next| due < next);
        if !state.queue.push(key, due, messages) {
            return Err(Error::Platform(
                "too many MIDI messages are waiting to be sent".to_owned(),
            ));
        }
        if soonest {
            self.alarm.wake();
        }
        Ok(())
    }

    /// What has gone wrong with output `key` since the last call.
    pub(super) fn take_error(&self, key: u64) -> Option<Error> {
        let mut state = lock(&self.state);
        let output = state.outputs.get_mut(&key)?;
        let error = output.error.take();
        if error.is_some() {
            output.interrupted = false;
        }
        error
    }

    /// Closes output `key`. What it still has waiting is sent at once, in the order it was due, but
    /// for the notes that had not started. Returns when that is done, or after [`CLOSE_WAIT`].
    pub(super) fn close(&self, key: u64) {
        let (done, sent) = mpsc::sync_channel(1);
        lock(&self.state).closing.push((key, done));
        self.alarm.wake();
        // An error is a wait too long, or a sender that has ended; either way there is no more to do.
        let _ = sent.recv_timeout(CLOSE_WAIT);
    }

    /// The endpoints with an open output.
    pub(super) fn wanted(&self) -> BTreeSet<String> {
        let state = lock(&self.state);
        state.outputs.values().map(|o| o.id.clone()).collect()
    }

    /// When the next message is due.
    #[cfg(test)]
    pub(super) fn next_due(&self) -> Option<u64> {
        lock(&self.state).queue.next_due()
    }

    /// The endpoints whose port is open.
    pub(super) fn open(&self) -> Vec<String> {
        lock(&self.state).ports.keys().cloned().collect()
    }

    /// Takes endpoint `id`'s port, now open.
    pub(super) fn opened(&self, id: &str, port: Arc<dyn OutPort>) {
        let mut state = lock(&self.state);
        for output in state.outputs.values_mut().filter(|o| o.id == id) {
            output.refused = false;
            // What was refused is no longer so, but an interruption still happened.
            if !output.interrupted {
                output.error = None;
            }
        }
        state.ports.insert(id.to_owned(), port);
    }

    /// Takes the ports out of use, for the caller to close: those that failed or went away, and
    /// those no output is open on.
    pub(super) fn take_unused(&self) -> Vec<Arc<dyn OutPort>> {
        let mut state = lock(&self.state);
        let State {
            outputs,
            ports,
            unused,
            ..
        } = &mut *state;
        ports.retain(|id, port| {
            let used = outputs.values().any(|o| o.id == *id);
            if !used {
                unused.push(Arc::clone(port));
            }
            used
        });
        std::mem::take(unused)
    }

    /// Notes that endpoint `id` went away.
    pub(super) fn gone(&self, id: &str) {
        lock(&self.state).lose(id, "went away");
    }

    /// Notes that endpoint `id`'s port cannot be opened, for the outputs not told yet.
    pub(super) fn refused(&self, id: &str, refusal: &Refusal) {
        let mut state = lock(&self.state);
        let outputs = state.outputs.values_mut();
        for output in outputs.filter(|o| o.id == id && !o.refused) {
            output.refused = true;
            output.error = Some(refusal.error());
        }
    }

    /// Ends the sender.
    pub(super) fn quit(&self) {
        lock(&self.state).quit = true;
        self.alarm.wake();
    }

    /// The sender: sends each message when it is due, until [`Outlets::quit`], on the calling thread
    /// and at the priority Windows keeps for audio. `on_failure` is told of each port that fails.
    pub(super) fn run(&self, on_failure: &OnFailure) {
        // Without the priority it still sends, less punctually on a busy machine.
        let mut priority = ProAudio::load().ok();
        if let Some(priority) = &mut priority {
            priority.register();
        }
        let (mut jobs, mut closed) = (Vec::new(), Vec::new());
        loop {
            let next = {
                let mut state = lock(&self.state);
                if state.quit {
                    return;
                }
                collect(&mut state, &mut jobs, &mut closed);
                state.queue.next_due()
            };
            if jobs.is_empty() && closed.is_empty() {
                let left = next.map(|due| due.saturating_sub(clock::host_nanos()));
                self.alarm.wait(left.map(Duration::from_nanos));
                continue;
            }
            for job in jobs.drain(..) {
                if let Err(why) = job.port.send(&job.message) {
                    self.fail(&job, &why, on_failure);
                }
            }
            for done in closed.drain(..) {
                // Whoever closed it may have stopped waiting.
                let _ = done.send(());
            }
        }
    }

    /// Loses the port that failed to send `job`, unless it is lost already.
    fn fail(&self, job: &Job, why: &str, on_failure: &OnFailure) {
        let mut state = lock(&self.state);
        let current = state.ports.get(&job.id);
        if current.is_some_and(|port| Arc::ptr_eq(port, &job.port)) {
            state.lose(&job.id, &format!("failed: {why}"));
            drop(state);
            on_failure();
        }
    }
}

/// Takes out of `state` what is to be sent now: the messages that are due, then what the closing
/// outputs still have. Each of those is then gone, and what to tell for it is in `closed`.
fn collect(state: &mut State, jobs: &mut Vec<Job>, closed: &mut Vec<SyncSender<()>>) {
    let now = clock::host_nanos();
    while let Some(entry) = state.queue.pop_due(now) {
        if let Some(output) = state.outputs.get(&entry.output)
            && let Some(port) = state.ports.get(&output.id)
        {
            jobs.push(Job {
                id: output.id.clone(),
                port: Arc::clone(port),
                message: entry.message,
            });
        }
    }
    for (key, done) in std::mem::take(&mut state.closing) {
        let waiting = state.queue.take(key);
        if let Some(output) = state.outputs.remove(&key)
            && let Some(port) = state.ports.get(&output.id)
        {
            let waiting = waiting.into_iter().filter(|m| !starts_a_note(m));
            jobs.extend(waiting.map(|message| Job {
                id: output.id.clone(),
                port: Arc::clone(port),
                message,
            }));
        }
        closed.push(done);
    }
}
