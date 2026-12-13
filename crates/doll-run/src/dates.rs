//! Calendar dates: days counted from 1970-01-01 in the proleptic Gregorian calendar.
//!
//! The conversions are Howard Hinnant's `days_from_civil` and `civil_from_days`.

use doll_syntax::days_in_month;

/// The earliest and latest dates Doll accepts: 0001-01-01 and 9999-12-31.
pub const FIRST: i64 = -719_162;
pub const LAST: i64 = 2_932_896;

pub fn from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn to_civil(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

/// Moves a date by whole months, keeping the day where it can: one month after
/// 31 January is the last day of February.
pub fn add_months(days: i64, months: i64) -> Option<i64> {
    let (y, m, d) = to_civil(days);
    let total = i64::from(y) * 12 + i64::from(m) - 1 + months;
    let year = i32::try_from(total.div_euclid(12)).ok()?;
    let month = (total.rem_euclid(12) + 1) as u32;
    if !(1..=9999).contains(&year) {
        return None;
    }
    let day = d.min(days_in_month(year, month));
    Some(from_civil(year, month, day))
}

/// Monday is 1, Sunday is 7.
pub fn weekday(days: i64) -> u32 {
    // 1970-01-01 was a Thursday.
    ((days + 3).rem_euclid(7) + 1) as u32
}

pub fn format(days: i64) -> String {
    let (y, m, d) = to_civil(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The moment now, from the system clock, in nanoseconds since 1970 (UTC).
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Today's date from the system clock (UTC).
pub fn today() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    secs.div_euclid(86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for days in [FIRST, -1, 0, 1, 20_000, 2_000_000, LAST] {
            let (y, m, d) = to_civil(days);
            assert_eq!(from_civil(y, m, d), days);
        }
        assert_eq!(to_civil(FIRST), (1, 1, 1));
        assert_eq!(to_civil(LAST), (9999, 12, 31));
        assert_eq!(format(from_civil(2026, 12, 3)), "2026-12-03");
    }

    #[test]
    fn months_and_weekdays() {
        let jan31 = from_civil(2024, 1, 31);
        assert_eq!(format(add_months(jan31, 1).unwrap()), "2024-02-29");
        assert_eq!(format(add_months(jan31, 13).unwrap()), "2025-02-28");
        assert_eq!(format(add_months(jan31, -2).unwrap()), "2023-11-30");
        assert_eq!(weekday(from_civil(2026, 12, 3)), 4); // Thursday
        assert_eq!(weekday(from_civil(2026, 12, 6)), 7); // Sunday
        let d = from_civil(2026, 12, 3) + 30;
        assert_eq!(format(d), "2027-01-02");
    }
}
