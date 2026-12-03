//! The host clock, which audio and MIDI share: the performance counter in nanoseconds, cut to whole
//! units of 100 ns (`docs/architecture/platform.md` "MIDI devices", ADR-0205).
//!
//! WASAPI gives the counter in those units, and `cpal` passes on what it is given, so a time made
//! here any other way would differ from a stream's by the rounding.

use crate::sys::performance_counter;

/// Units of 100 ns in a second.
const UNITS_PER_SECOND: u128 = 10_000_000;

/// The host clock now: the clock of `Buffers::host_nanos`.
pub(crate) fn host_nanos() -> u64 {
    let (ticks, frequency) = performance_counter();
    nanos_of_counter(ticks, frequency)
}

/// The host time of a performance counter value that counts `frequency` a second. Values below 0,
/// which Windows never gives, are 0.
fn nanos_of_counter(ticks: i64, frequency: i64) -> u64 {
    let ticks = u128::try_from(ticks).unwrap_or(0);
    let frequency = u128::try_from(frequency).unwrap_or(1).max(1);
    nanos_of_units(ticks * UNITS_PER_SECOND / frequency)
}

/// A performance counter value, or a length of time, that Windows gives in units of 100 ns, in
/// nanoseconds.
pub(crate) fn nanos_of_units(units: u128) -> u64 {
    u64::try_from(units * 100).unwrap_or(u64::MAX)
}

/// The host time of an instant `cpal` gives a stream's callback.
pub(crate) fn nanos_of_instant(instant: cpal::StreamInstant) -> u64 {
    u64::try_from(instant.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn test_nanos_of_counter_is_cut_to_100_ns() {
        // The usual 10 MHz: each tick is a unit.
        assert_eq!(nanos_of_counter(123_456_789, 10_000_000), 12_345_678_900);
        // 3 MHz: 1 tick is 333.3 ns, so 3 units.
        assert_eq!(nanos_of_counter(1, 3_000_000), 300);
        assert_eq!(nanos_of_counter(3, 3_000_000), 1_000);
        // A year of uptime at 10 MHz is exact.
        let year = 365 * 24 * 3_600;
        assert_eq!(
            nanos_of_counter(year * 10_000_000 + 1, 10_000_000),
            year as u64 * 1_000_000_000 + 100
        );
        assert_eq!(nanos_of_counter(-5, 10_000_000), 0);
        // A frequency of 0 is taken as 1 a second.
        assert_eq!(nanos_of_counter(5, 0), 5_000_000_000);
    }

    #[test]
    fn test_nanos_of_instant_keeps_what_cpal_gives() {
        let instant = cpal::StreamInstant::new(12, 345_678_900);
        assert_eq!(nanos_of_instant(instant), 12_345_678_900);
    }

    #[test]
    fn test_host_nanos_runs_with_the_system_s_clock() {
        let (before, started) = (host_nanos(), Instant::now());
        std::thread::sleep(Duration::from_millis(50));
        let (after, elapsed) = (host_nanos(), started.elapsed());
        let counted = Duration::from_nanos(after - before);
        // The two are read a moment apart.
        assert!(counted.abs_diff(elapsed) < Duration::from_millis(20));
        assert_eq!(after % 100, 0);
    }
}
