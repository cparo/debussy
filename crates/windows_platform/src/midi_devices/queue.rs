//! [`Queue`]: the MIDI messages waiting to be sent, in the order they are due (ADR-0211).

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use platform_interfaces::{Kind, Message};

/// The most messages that may wait, on all ports together: four times what one MIDI output's queue
/// from the audio thread holds (`midi::OUT_QUEUE_CAPACITY`).
pub(super) const CAPACITY: usize = 4 * 4096;

/// How many of [`CAPACITY`] only messages that silence something may take, so that a note that got
/// in can also be ended.
pub(super) const RESERVED: usize = CAPACITY / 4;

/// Whether `message` starts a note.
pub(super) fn starts_a_note(message: &Message) -> bool {
    matches!(message.kind(), Kind::NoteOn { velocity, .. } if velocity > 0)
}

/// Whether `message` ends a note or a hold: a note off, the sustain pedal let go, or a channel mode
/// message, All Notes Off among them.
fn silences(message: &Message) -> bool {
    match message.kind() {
        Kind::NoteOff { .. } | Kind::NoteOn { velocity: 0, .. } => true,
        Kind::ControlChange { controller, value } => {
            controller >= 120 || (controller == 64 && value < 64)
        }
        _ => false,
    }
}

/// A waiting message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    /// The host time it is due at.
    due: u64,
    /// Its place among all that were ever queued, which orders those due at once.
    arrival: u64,
    /// The output that sent it.
    pub(super) output: u64,
    pub(super) message: Message,
}

impl Ord for Entry {
    /// The sooner is the greater, as [`BinaryHeap`] gives the greatest first.
    fn cmp(&self, other: &Self) -> Ordering {
        (other.due, other.arrival).cmp(&(self.due, self.arrival))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The waiting messages.
#[derive(Debug, Default)]
pub(super) struct Queue {
    entries: BinaryHeap<Entry>,
    arrivals: u64,
}

impl Queue {
    /// Adds `messages` from output `output`, all due at host time `due`. Returns `false`, adding
    /// none, if there is no room for all of them.
    pub(super) fn push(&mut self, output: u64, due: u64, messages: &[Message]) -> bool {
        let room = if messages.iter().all(silences) {
            CAPACITY
        } else {
            CAPACITY - RESERVED
        };
        if self.entries.len().saturating_add(messages.len()) > room {
            return false;
        }
        for &message in messages {
            self.entries.push(Entry {
                due,
                arrival: self.arrivals,
                output,
                message,
            });
            self.arrivals += 1;
        }
        true
    }

    /// When the first is due, if any is waiting.
    pub(super) fn next_due(&self) -> Option<u64> {
        self.entries.peek().map(|entry| entry.due)
    }

    /// Takes the first, if it is due at host time `now`.
    pub(super) fn pop_due(&mut self, now: u64) -> Option<Entry> {
        if self.next_due()? > now {
            return None;
        }
        self.entries.pop()
    }

    /// Takes every message of output `output`, in the order they are due.
    pub(super) fn take(&mut self, output: u64) -> Vec<Message> {
        let (mut taken, kept): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| entry.output == output);
        self.entries = kept.into();
        taken.sort_unstable_by_key(|entry| (entry.due, entry.arrival));
        taken.into_iter().map(|entry| entry.message).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn on(note: u8) -> Result<Message, &'static str> {
        Message::note_on(0, note, 100).ok_or("bad note")
    }

    fn off(note: u8) -> Result<Message, &'static str> {
        Message::note_off(0, note, 0).ok_or("bad note")
    }

    #[test]
    fn test_pop_due_follows_due_times_then_arrival() -> TestResult {
        let mut queue = Queue::default();
        assert!(queue.push(1, 300, &[on(1)?]));
        assert!(queue.push(2, 100, &[on(2)?, on(3)?]));
        assert!(queue.push(1, 300, &[off(1)?]));
        assert!(queue.push(1, 100, &[on(4)?]));
        assert!(queue.push(1, 200, &[on(5)?]));
        assert_eq!(queue.next_due(), Some(100));
        assert!(queue.pop_due(99).is_none());
        let mut sent = Vec::new();
        while let Some(entry) = queue.pop_due(200) {
            sent.push(entry.message);
        }
        assert_eq!(sent, [on(2)?, on(3)?, on(4)?, on(5)?]);
        assert_eq!(queue.next_due(), Some(300));
        assert_eq!(queue.pop_due(u64::MAX).map(|e| e.message), Some(on(1)?));
        assert_eq!(queue.pop_due(u64::MAX).map(|e| e.message), Some(off(1)?));
        assert!(queue.pop_due(u64::MAX).is_none() && queue.next_due().is_none());
        Ok(())
    }

    #[test]
    fn test_take_leaves_the_other_outputs_messages() -> TestResult {
        let mut queue = Queue::default();
        for (output, due, note) in [(1, 30, 1), (2, 20, 2), (1, 10, 3), (1, 30, 4), (2, 5, 5)] {
            assert!(queue.push(output, due, &[on(note)?]));
        }
        assert_eq!(queue.take(1), [on(3)?, on(1)?, on(4)?]);
        assert!(queue.take(1).is_empty());
        assert_eq!(queue.take(2), [on(5)?, on(2)?]);
        assert_eq!(queue.next_due(), None);
        Ok(())
    }

    #[test]
    fn test_push_keeps_room_for_what_silences() -> TestResult {
        let mut queue = Queue::default();
        let bend = Message::pitch_bend(0, 0).ok_or("bad bend")?;
        for _ in 0..CAPACITY - RESERVED {
            assert!(queue.push(1, 0, &[on(1)?]));
        }
        assert!(!queue.push(1, 0, &[on(1)?]));
        assert!(!queue.push(1, 0, &[bend]));
        // All or none.
        assert!(!queue.push(1, 0, &[off(1)?, on(1)?]));
        let silence = [
            Message::sustain_off(0).ok_or("bad")?,
            Message::all_notes_off(0).ok_or("bad")?,
            Message::note_on(0, 1, 0).ok_or("bad")?,
            off(1)?,
        ];
        for _ in 0..RESERVED / silence.len() {
            assert!(queue.push(1, 0, &silence));
        }
        assert!(!queue.push(1, 0, &[off(1)?]), "the bound holds for all");
        assert_eq!(queue.take(1).len(), CAPACITY);
        Ok(())
    }

    #[test]
    fn test_starts_a_note_is_a_note_on_that_sounds() -> TestResult {
        assert!(starts_a_note(&on(1)?));
        assert!(!starts_a_note(&off(1)?));
        assert!(!starts_a_note(&Message::note_on(0, 1, 0).ok_or("bad")?));
        assert!(!starts_a_note(&Message::sustain_off(0).ok_or("bad")?));
        Ok(())
    }
}
