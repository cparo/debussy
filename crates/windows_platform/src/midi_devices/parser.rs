//! [`Parser`]: channel messages out of the bytes a MIDI input receives, the untrusted-input boundary
//! for live MIDI on Windows (`docs/architecture/platform.md` "MIDI devices").
//!
//! Windows gives one message at a time, by its own account, but what a device sent is in it. So the
//! bytes are read as a MIDI cable's are, with whatever came before: running status, real-time bytes
//! in the middle of a message, and messages that stop short.

use platform_interfaces::Message;

/// What the bytes so far amount to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// No status is in force, so a data byte belongs to nothing.
    Idle,
    /// In a SysEx, or in data that belongs to nothing. It has been counted.
    Skipping,
    /// A status and perhaps its first data byte: a message has begun.
    Begun(u8, Option<u8>),
    /// A message has ended, and more data would be another with the same status.
    Running(u8),
}

/// The state of one input's bytes.
#[derive(Debug)]
pub(super) struct Parser {
    state: State,
}

impl Parser {
    /// Before any byte.
    pub(super) fn new() -> Self {
        Parser { state: State::Idle }
    }

    /// Reads `bytes`, which follow those of the last call, and calls `each` for every message that
    /// ends in them: with the message if it is a valid channel message, or with `None` for anything
    /// else, which is once for
    /// - a system message, a SysEx being one however long it is,
    /// - a channel message cut short by another status,
    /// - a run of data bytes that belong to no message.
    ///
    /// Never allocates or panics, and calls `each` no more often than there are bytes, and once more
    /// for a message begun before them.
    pub(super) fn parse(&mut self, bytes: &[u8], mut each: impl FnMut(Option<Message>)) {
        for &byte in bytes {
            match byte {
                0x00..=0x7F => self.data(byte, &mut each),
                // Real-time messages are one byte each, and come between any others.
                0xF8..=0xFF => each(None),
                _ => self.status(byte, &mut each),
            }
        }
    }

    /// Takes a data byte.
    fn data(&mut self, byte: u8, each: &mut impl FnMut(Option<Message>)) {
        let (status, first) = match self.state {
            State::Skipping => return,
            State::Idle => {
                self.state = State::Skipping;
                each(None);
                return;
            }
            State::Begun(status, first) => (status, first),
            State::Running(status) => (status, None),
        };
        let message = match first {
            None => Message::from_bytes(&[status, byte]),
            Some(first) => Message::from_bytes(&[status, first, byte]),
        };
        // With one data byte, only the messages that take one are whole.
        self.state = if message.is_some() || first.is_some() {
            each(message);
            State::Running(status)
        } else {
            State::Begun(status, Some(byte))
        };
    }

    /// Takes a status byte that is not a real-time message.
    fn status(&mut self, byte: u8, each: &mut impl FnMut(Option<Message>)) {
        let before = self.state;
        if matches!(before, State::Begun(..)) {
            each(None);
        }
        self.state = match byte {
            0x80..=0xEF => State::Begun(byte, None),
            // The end of a SysEx, which was counted at its start.
            0xF7 if before == State::Skipping => State::Idle,
            0xF7 => {
                each(None);
                State::Idle
            }
            // A SysEx begins, or a system common message, whose data is skipped with it.
            _ => {
                each(None);
                State::Skipping
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// What a new parser makes of `parts`, one call for each.
    fn parsed(parts: &[&[u8]]) -> Vec<Option<Message>> {
        let mut parser = Parser::new();
        let mut out = Vec::new();
        for part in parts {
            parser.parse(part, |m| out.push(m));
        }
        out
    }

    fn on(note: u8) -> Result<Option<Message>, &'static str> {
        Message::note_on(0, note, 100).map(Some).ok_or("bad note")
    }

    #[test]
    fn test_parse_every_channel_message() -> TestResult {
        for status in 0x80..=0xEF_u8 {
            let bytes = [status, 0x40, 0x7F];
            let len = if matches!(status & 0xF0, 0xC0 | 0xD0) {
                2
            } else {
                3
            };
            let message = Message::from_bytes(&bytes[..len]).ok_or("refused")?;
            assert_eq!(parsed(&[&bytes[..len]]), [Some(message)]);
            // Split anywhere, it is the same message.
            assert_eq!(parsed(&[&bytes[..1], &bytes[1..len]]), [Some(message)]);
        }
        Ok(())
    }

    #[test]
    fn test_parse_running_status_across_calls() -> TestResult {
        assert_eq!(
            parsed(&[&[0x90, 60, 100, 61, 100], &[62, 100], &[63], &[100]]),
            [on(60)?, on(61)?, on(62)?, on(63)?]
        );
        let program = |n| Message::program_change(1, n);
        assert_eq!(parsed(&[&[0xC1, 5, 6]]), [program(5), program(6)]);
        Ok(())
    }

    #[test]
    fn test_parse_real_time_bytes_inside_a_message_leave_it_whole() -> TestResult {
        assert_eq!(
            parsed(&[&[0x90, 0xF8, 60, 0xFE, 100, 0xFA, 61, 0xFF, 100]]),
            [None, None, on(60)?, None, None, on(61)?]
        );
        // The undefined ones too.
        assert_eq!(parsed(&[&[0xF9, 0xFD]]), [None, None]);
        Ok(())
    }

    #[test]
    fn test_parse_truncated_messages_are_counted_once() -> TestResult {
        assert_eq!(
            parsed(&[&[0x90, 60, 0x90, 61, 100]]),
            [None, on(61)?],
            "one data byte short"
        );
        assert_eq!(
            parsed(&[&[0x90], &[0x80], &[0x90, 60, 100]]),
            [None, None, on(60)?]
        );
        // Ended by a system message, which is counted as well.
        assert_eq!(parsed(&[&[0x90, 60, 0xF6]]), [None, None]);
        // Not ended yet.
        assert!(parsed(&[&[0x90, 60]]).is_empty());
        Ok(())
    }

    #[test]
    fn test_parse_stray_data_is_one_drop() -> TestResult {
        assert_eq!(
            parsed(&[&[1, 2, 3], &[4], &[0x90, 60, 100]]),
            [None, on(60)?]
        );
        Ok(())
    }

    #[test]
    fn test_parse_sysex_is_one_drop_however_it_is_split_or_ends() -> TestResult {
        let note: &[u8] = &[0x90, 60, 100];
        let whole: Vec<u8> = std::iter::once(0xF0)
            .chain((0..5_000).map(|i| (i % 128) as u8))
            .chain([0xF7])
            .collect();
        assert_eq!(parsed(&[&whole, note]), [None, on(60)?]);
        assert_eq!(
            parsed(&[&whole[..7], &whole[7..900], &whole[900..], note]),
            [None, on(60)?]
        );
        // With a clock in it.
        assert_eq!(parsed(&[&[0xF0, 1, 0xF8, 2, 0xF7]]), [None, None]);
        // Cut short by another message.
        assert_eq!(parsed(&[&[0xF0, 1, 2], note]), [None, on(60)?]);
        // It ends running status, and an end without a beginning is a drop.
        assert_eq!(
            parsed(&[note, &[0xF0, 1, 0xF7, 61, 100]]),
            [on(60)?, None, None]
        );
        assert_eq!(parsed(&[&[0xF7]]), [None]);
        Ok(())
    }

    #[test]
    fn test_parse_system_common_is_dropped_with_its_data() -> TestResult {
        for system in [
            &[0xF1, 5][..],
            &[0xF2, 1, 2],
            &[0xF3, 9],
            &[0xF4],
            &[0xF5],
            &[0xF6],
        ] {
            assert_eq!(parsed(&[system, &[0x90, 60, 100]]), [None, on(60)?]);
        }
        Ok(())
    }

    #[test]
    fn test_parse_random_bytes_never_panic_and_give_only_valid_messages() {
        // A fixed xorshift generator, so failures reproduce.
        let mut random: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random >> 32) as u32
        };
        let mut parser = Parser::new();
        let (mut kept, mut dropped, mut fed) = (0, 0, 0);
        for round in 0..20_000 {
            let len = (next() % 9) as usize;
            // Data bytes are made likelier every other round, so that messages are completed.
            let mask = if round % 2 == 0 { 0xFF } else { 0x9F };
            let bytes: Vec<u8> = (0..len).map(|_| (next() & mask) as u8).collect();
            let mut calls = 0;
            parser.parse(&bytes, |message| {
                calls += 1;
                match message {
                    Some(m) => {
                        assert!((0x80..=0xEF).contains(&m.status()));
                        assert_eq!(Message::from_bytes(m.bytes()), Some(m));
                        kept += 1;
                    }
                    None => dropped += 1,
                }
            });
            fed += len;
            assert!(calls <= 2 * len);
        }
        assert!(kept > 1_000 && dropped > 1_000 && kept + dropped <= 2 * fed);
    }
}
