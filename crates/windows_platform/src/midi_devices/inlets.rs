//! [`Inlets`]: the open inputs, by endpoint. One port serves every input open on its endpoint, such
//! as two armed tracks on one keyboard (ADR-0213).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use platform_interfaces::{Error, Message, MidiInputCallback, TimedMessage};

use super::parser::Parser;
use super::system::OnBytes;
use super::{Refusal, lock};

/// What one open input shares with its port.
#[derive(Debug, Default)]
pub(super) struct Report {
    /// Messages dropped since it opened.
    dropped: AtomicU64,
    trouble: Mutex<Trouble>,
}

/// What an input's user has been and is to be told.
#[derive(Debug, Default)]
struct Trouble {
    /// The next answer of [`Report::take_error`].
    error: Option<Error>,
    /// Whether it has been told that the port could not be opened, since the port last was.
    refused: bool,
}

impl Report {
    /// Messages dropped since it opened.
    pub(super) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// What has gone wrong since the last call.
    pub(super) fn take_error(&self) -> Option<Error> {
        lock(&self.trouble).error.take()
    }
}

/// One open input.
struct Listener {
    /// Which it is, among all.
    key: u64,
    callback: Box<dyn MidiInputCallback>,
    report: Arc<Report>,
}

/// The inputs open on one endpoint.
type Listeners = Arc<Mutex<Vec<Listener>>>;

/// Every open input, by its endpoint's id. An endpoint with none is left out.
#[derive(Default)]
pub(super) struct Inlets {
    endpoints: Mutex<BTreeMap<String, Listeners>>,
    /// The next [`Listener::key`].
    next: AtomicU64,
}

impl std::fmt::Debug for Inlets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inlets").finish_non_exhaustive()
    }
}

impl Inlets {
    /// Adds an input on endpoint `id`. Returns its key and its report.
    pub(super) fn add(&self, id: &str, callback: Box<dyn MidiInputCallback>) -> (u64, Arc<Report>) {
        let key = self.next.fetch_add(1, Ordering::Relaxed);
        let report = Arc::new(Report::default());
        let listener = Listener {
            key,
            callback,
            report: Arc::clone(&report),
        };
        let mut endpoints = lock(&self.endpoints);
        lock(endpoints.entry(id.to_owned()).or_default()).push(listener);
        (key, report)
    }

    /// Removes input `key` from endpoint `id`, dropping its callback. It is not called again.
    pub(super) fn remove(&self, id: &str, key: u64) {
        let mut endpoints = lock(&self.endpoints);
        let Some(listeners) = endpoints.get(id) else {
            return;
        };
        let (removed, empty) = {
            let mut listeners = lock(listeners);
            let at = listeners.iter().position(|l| l.key == key);
            let removed = at.map(|at| listeners.remove(at));
            (removed, listeners.is_empty())
        };
        if empty {
            endpoints.remove(id);
        }
        drop(endpoints);
        drop(removed);
    }

    /// The endpoints with an open input.
    pub(super) fn wanted(&self) -> BTreeSet<String> {
        lock(&self.endpoints).keys().cloned().collect()
    }

    /// What a newly opened port on endpoint `id` is to call with what it receives.
    ///
    /// It parses the bytes and gives every input each valid message. The rest, and what an input's
    /// callback refuses, counts as dropped by that input. It locks, for as long as that takes; the
    /// locks are also held while an input is added or removed.
    pub(super) fn receiver(self: &Arc<Self>, id: &str) -> OnBytes {
        let (inlets, id) = (Arc::clone(self), id.to_owned());
        let parser = Mutex::new(Parser::new());
        Box::new(move |host_nanos, bytes| {
            // First, so that the messages of two calls at once stay whole and in order.
            let mut parser = lock(&parser);
            let Some(listeners) = lock(&inlets.endpoints).get(&id).map(Arc::clone) else {
                return;
            };
            let mut listeners = lock(&listeners);
            let mut give = |message: Option<Message>| {
                for listener in listeners.iter_mut() {
                    let kept = message.is_some_and(|message| {
                        listener.callback.receive(TimedMessage {
                            host_nanos,
                            message,
                        })
                    });
                    if !kept {
                        listener.report.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }
            };
            match bytes {
                Some(bytes) => parser.parse(bytes, give),
                None => give(None),
            }
        })
    }

    /// Runs `each` on what every input on endpoint `id` is to be told.
    fn tell(&self, id: &str, each: impl Fn(&mut Trouble)) {
        let Some(listeners) = lock(&self.endpoints).get(id).map(Arc::clone) else {
            return;
        };
        for listener in lock(&listeners).iter() {
            each(&mut lock(&listener.report.trouble));
        }
    }

    /// Notes that endpoint `id`'s port is open.
    pub(super) fn opened(&self, id: &str) {
        self.tell(id, |trouble| {
            trouble.refused = false;
            // What was refused is no longer so, but a stop still happened.
            if !matches!(trouble.error, Some(Error::StreamStopped(_))) {
                trouble.error = None;
            }
        });
    }

    /// Notes that endpoint `id` went away.
    pub(super) fn gone(&self, id: &str) {
        self.tell(id, |trouble| {
            trouble.refused = false;
            trouble.error = Some(Error::StreamStopped(format!("MIDI input {id} went away")));
        });
    }

    /// Notes that endpoint `id`'s port cannot be opened, for the inputs not told yet.
    pub(super) fn refused(&self, id: &str, refusal: &Refusal) {
        self.tell(id, |trouble| {
            if !trouble.refused {
                trouble.refused = true;
                trouble.error = Some(refusal.error());
            }
        });
    }
}
