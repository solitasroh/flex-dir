//! Watch overflow backoff. Spec 01 §11.3, 03 §4.4.
//!
//! The cure for an overflow (a full reread) re-arms the watch, and a re-armed watch on some
//! paths overflows at once, so without a wait the two feed each other forever. Pure: the caller
//! holds the clock and passes intervals in.
use std::time::Duration;

/// Overflows closer than this (inclusive) count as one storm.
pub const WINDOW_MS: i64 = 3_000;
pub const CEILING: Duration = Duration::from_secs(30);
const FIRST_STEP: Duration = Duration::from_millis(500);
/// From this count on the status line says auto refresh slowed down.
pub const THROTTLE_AFTER: u32 = 2;

/// Wait before rereading on the `consecutive`-th overflow in a row (the first is 0).
pub fn delay(consecutive: u32) -> Duration {
    if consecutive == 0 {
        return Duration::ZERO;
    }
    let steps = (consecutive - 1).min(16);
    (FIRST_STEP * (1u32 << steps)).min(CEILING)
}

/// A negative interval (clock moved back) is consecutive: reading it as "far" would drop the
/// wait to zero and revive the storm.
pub fn is_consecutive(since_last_ms: i64) -> bool {
    since_last_ms <= WINDOW_MS
}

pub fn is_throttled(consecutive: u32) -> bool {
    consecutive >= THROTTLE_AFTER
}
