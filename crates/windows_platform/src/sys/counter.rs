//! The performance counter, read directly: `cpal` gives its time only to a stream's callbacks and
//! to the holder of a stream.

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// The performance counter now, and how many it counts in a second. Both are above 0.
pub(crate) fn performance_counter() -> (i64, i64) {
    let (mut ticks, mut frequency) = (0, 0);
    // SAFETY: both pointers are to valid places for the numbers. Neither call fails on any Windows
    // since XP, and a failure would leave the 0 replaced below.
    unsafe {
        let _ = QueryPerformanceCounter(&mut ticks);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    (ticks.max(1), frequency.max(1))
}
