use noj_core::Clock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The one allowed wall-clock read (CA-§8); everything else takes `Clock`.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc_millis(&self) -> i64 {
        // A pre-epoch system clock reports 0 (timestamps become 1970): acceptable for disposable timestamps.
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    }
}
