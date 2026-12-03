//! [`PortClock`]: when a MIDI input's messages arrived, on the host clock, from the timestamps
//! Windows gives them, which count from when the port was made (ADR-0212).

use crate::clock;

/// The longest a message may have taken to reach Debussy by its timestamp, in nanoseconds. One older
/// than that is placed when it got here. Live input is placed a block late, and a block lasts about
/// as long as this, so a message later than that has lost its place anyway.
const MAX_DELIVERY_NANOS: u64 = 10_000_000;

/// One open port's timestamps.
#[derive(Debug)]
pub(super) struct PortClock {
    /// The host time at which the timestamps are taken to start.
    origin: u64,
    /// The host time of the last message.
    last: u64,
}

impl PortClock {
    /// The clock of a port that has just been opened, at host time `opened`.
    ///
    /// The port was made at some moment before that, so times made from this are never early by the
    /// choice of origin, and late by no more than the opening took.
    pub(super) fn new(opened: u64) -> Self {
        PortClock {
            origin: opened,
            last: 0,
        }
    }

    /// The host time of a message stamped `timestamp`, in units of 100 ns, that reached Debussy at
    /// host time `arrival`.
    ///
    /// It is the timestamp's, unless that is after `arrival`, which cannot be, or more than
    /// [`MAX_DELIVERY_NANOS`] before it; then it is `arrival`. So it is never later than `arrival`,
    /// nor earlier than it by more than that limit, whatever the port's clock does in the long run.
    /// But it is never before the message before it, which comes first if two calls overlap.
    pub(super) fn host_nanos(&mut self, timestamp: i64, arrival: u64) -> u64 {
        let since = clock::nanos_of_units(u128::try_from(timestamp).unwrap_or(0));
        let stamped = self.origin.saturating_add(since);
        let late = arrival.checked_sub(stamped);
        let time = if late.is_some_and(|late| late <= MAX_DELIVERY_NANOS) {
            stamped
        } else {
            arrival
        };
        self.in_order(time)
    }

    /// The host time of a message without a readable timestamp, that reached Debussy at host time
    /// `arrival`: that, and never before the message before it.
    pub(super) fn unstamped(&mut self, arrival: u64) -> u64 {
        self.in_order(arrival)
    }

    /// `time`, or the last message's if that is later. It is the last message's from now on.
    fn in_order(&mut self, time: u64) -> u64 {
        self.last = self.last.max(time);
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;
    const OPENED: u64 = 5_000 * MS;

    /// `nanos` as a timestamp.
    fn units(nanos: u64) -> i64 {
        (nanos / 100) as i64
    }

    #[test]
    fn test_host_nanos_keeps_the_spacing_of_messages_that_arrive_unevenly() {
        let mut clock = PortClock::new(OPENED);
        for (sent, delivery) in [(100, 1), (110, 4), (120, 2), (130, 9)] {
            let sent = sent * MS;
            let arrival = OPENED + sent + delivery * MS;
            assert_eq!(clock.host_nanos(units(sent), arrival), OPENED + sent);
        }
    }

    #[test]
    fn test_host_nanos_is_never_after_the_arrival() {
        // The port was really made 30 ms before the opening returned.
        let mut clock = PortClock::new(OPENED);
        let made = OPENED - 30 * MS;
        for k in 1..100 {
            let sent = made + k * 50 * MS;
            let arrival = sent + 300_000;
            assert_eq!(clock.host_nanos(units(sent - made), arrival), arrival);
        }
    }

    #[test]
    fn test_host_nanos_error_does_not_grow_with_a_clock_that_drifts() {
        // A day of a port clock that runs slow or fast by 100 parts in a million: 8.6 s by the end.
        for (per_million, fast) in [(100, false), (100, true)] {
            let mut clock = PortClock::new(OPENED);
            let mut worst = 0;
            for second in 1..86_400_u64 {
                let real = second * 1_000 * MS;
                let drift = real / 1_000_000 * per_million;
                let stamped = if fast { real + drift } else { real - drift };
                let arrival = OPENED + real + MS;
                let time = clock.host_nanos(units(stamped), arrival);
                worst = worst.max(time.abs_diff(OPENED + real));
            }
            assert!(worst <= MAX_DELIVERY_NANOS, "{worst}");
        }
    }

    #[test]
    fn test_host_nanos_never_goes_back() {
        let mut clock = PortClock::new(OPENED);
        // The first came too late to be believed, so it is placed at its arrival; the second was
        // stamped before that.
        let first = clock.host_nanos(units(100 * MS), OPENED + 150 * MS);
        assert_eq!(first, OPENED + 150 * MS);
        let second = clock.host_nanos(units(145 * MS), OPENED + 151 * MS);
        assert_eq!(second, first);
    }

    #[test]
    fn test_unstamped_is_the_arrival_and_holds_back_the_next_message() {
        let mut clock = PortClock::new(OPENED);
        let first = clock.unstamped(OPENED + 105 * MS);
        assert_eq!(first, OPENED + 105 * MS);
        // Stamped before that, and believable by itself.
        let second = clock.host_nanos(units(100 * MS), OPENED + 106 * MS);
        assert_eq!(second, first);
        let third = clock.host_nanos(units(107 * MS), OPENED + 108 * MS);
        assert_eq!(third, OPENED + 107 * MS);
        // An arrival read before the last message's.
        assert_eq!(clock.unstamped(OPENED + 106 * MS), third);
    }

    #[test]
    fn test_host_nanos_takes_any_timestamp() {
        let mut clock = PortClock::new(OPENED);
        for timestamp in [i64::MIN, -1, i64::MAX, 0] {
            assert_eq!(
                clock.host_nanos(timestamp, OPENED + 500 * MS),
                OPENED + 500 * MS
            );
        }
        // An arrival before the opening, which cannot be.
        assert_eq!(PortClock::new(OPENED).host_nanos(0, 5), 5);
    }
}
