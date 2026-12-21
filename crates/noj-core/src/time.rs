//! UTC timestamp formatting without a date crate.

/// `YYYY-MM-DDTHH:MM:SS.mmmZ`.
// ponytail: negative input clamps to the epoch; no pre-1970 timestamps are produced, widen if ever needed.
pub fn format_utc_millis(ms: i64) -> String {
    let ms = ms.max(0);
    let days = ms / 86_400_000;
    let rem = ms % 86_400_000;
    // civil-from-days (H. Hinnant)
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_utc_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            format_utc_millis(951_782_400_000),
            "2000-02-29T00:00:00.000Z"
        );
        assert_eq!(
            format_utc_millis(1_000_000_000_123),
            "2001-09-09T01:46:40.123Z"
        );
    }
}
