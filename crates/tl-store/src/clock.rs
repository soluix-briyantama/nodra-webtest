use std::time::{SystemTime, UNIX_EPOCH};
use tl_core::Clock;

/// The one allowed wall-clock read (CA-§8); everything else takes `Clock`.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc_millis(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    }
}
