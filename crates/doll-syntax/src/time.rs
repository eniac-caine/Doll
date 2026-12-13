//! Times and time zones (Doll 0.8). A time is a moment, held as nanoseconds since
//! 1970-01-01 00:00 UTC, so it runs from 1677-09-21 to 2262-04-11. The zone database
//! is built into Doll, so every machine gives the same answer for a given Doll version.

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// A time zone.
pub type Zone = TimeZone;

/// Coordinated Universal Time.
pub fn utc() -> Zone {
    TimeZone::UTC
}

/// The zone called `name`, such as `"Europe/London"` or `"UTC"`.
pub fn zone(name: &str) -> Option<TimeZone> {
    if name == "UTC" {
        return Some(TimeZone::UTC);
    }
    TimeZone::get(name).ok()
}

/// Every zone name Doll knows, for suggestions.
pub fn zone_names() -> Vec<String> {
    jiff::tz::db().available().map(|n| n.to_string()).collect()
}

/// The moment a clock in `tz` shows `nanos` after midnight on a date. A clock time
/// skipped when the clocks go forward moves forward by the gap; one that happens twice
/// when they go back is the first of the two (as in Java and `jiff`'s "compatible").
pub fn moment(tz: &TimeZone, year: i32, month: u32, day: u32, nanos: u64) -> Result<i64, String> {
    let (secs, frac) = (nanos / 1_000_000_000, nanos % 1_000_000_000);
    let dt = DateTime::new(
        i16::try_from(year).map_err(|_| "That year is out of range.".to_string())?,
        month as i8,
        day as i8,
        (secs / 3600) as i8,
        (secs / 60 % 60) as i8,
        (secs % 60) as i8,
        frac as i32,
    )
    .map_err(|e| format!("That isn't a real date and time: {e}."))?;
    let ts = tz.to_ambiguous_timestamp(dt).compatible().map_err(|_| {
        "That time is outside what Doll can hold: 1677-09-21 to 2262-04-11.".to_string()
    })?;
    nanos_of(ts)
}

fn nanos_of(ts: Timestamp) -> Result<i64, String> {
    i64::try_from(ts.as_nanosecond()).map_err(|_| {
        "That time is outside what Doll can hold: 1677-09-21 to 2262-04-11.".to_string()
    })
}

fn timestamp(nanos: i64) -> Timestamp {
    Timestamp::from_nanosecond(i128::from(nanos)).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The local date and time a clock in `tz` shows at a moment: year, month, day, and
/// nanoseconds after midnight.
pub fn local(tz: &TimeZone, nanos: i64) -> (i32, u32, u32, u64) {
    let dt = tz.to_datetime(timestamp(nanos));
    let of_day = ((i64::from(dt.hour()) * 60 + i64::from(dt.minute())) * 60
        + i64::from(dt.second()))
        * 1_000_000_000
        + i64::from(dt.subsec_nanosecond());
    (
        i32::from(dt.year()),
        dt.month() as u32,
        dt.day() as u32,
        of_day as u64,
    )
}

/// The offset from UTC in `tz` at a moment, in seconds.
pub fn offset_seconds(tz: &TimeZone, nanos: i64) -> i32 {
    tz.to_offset(timestamp(nanos)).seconds()
}

/// `14:30`, `14:30:05` or `14:30:05.25` as nanoseconds after midnight, written as
/// clock text.
pub fn clock(text: &str) -> Option<u64> {
    let t = text.trim();
    let b = t.as_bytes();
    let two = |at: usize| -> Option<u64> {
        let s = t.get(at..at + 2)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    if b.len() < 5 || b[2] != b':' {
        return None;
    }
    let (h, m) = (two(0)?, two(3)?);
    let (s, frac) = match b.len() {
        5 => (0, 0),
        8 if b[5] == b':' => (two(6)?, 0),
        n if n > 9 && n <= 18 && b[5] == b':' && b[8] == b'.' => {
            let f = &t[9..];
            if !f.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            (two(6)?, format!("{f:0<9}").parse().ok()?)
        }
        _ => return None,
    };
    (h < 24 && m < 60 && s < 60).then_some(((h * 60 + m) * 60 + s) * 1_000_000_000 + frac)
}

/// A moment written as ISO 8601 with its offset or `Z`: `2026-12-13T14:30:00Z`,
/// `2026-12-13 09:30:00-05:00`.
pub fn parse_iso(text: &str) -> Option<i64> {
    let ts: Timestamp = text.trim().replace(' ', "T").parse().ok()?;
    nanos_of(ts).ok()
}

/// A moment as ISO 8601 in UTC, with as many fraction digits as it needs:
/// `2026-12-13T14:30:00Z`, `2026-12-13T14:30:00.25Z`.
pub fn format_utc(nanos: i64) -> String {
    let (y, mo, d, of_day) = local(&TimeZone::UTC, nanos);
    format!("{y:04}-{mo:02}-{d:02}T{}Z", clock_text(of_day))
}

/// A moment as a clock in `tz` shows it, with the offset: `2026-12-13 09:30:00 -05:00`.
pub fn format_in(tz: &TimeZone, nanos: i64) -> String {
    let (y, mo, d, of_day) = local(tz, nanos);
    let off = offset_seconds(tz, nanos);
    let sign = if off < 0 { '-' } else { '+' };
    let off = off.unsigned_abs();
    format!(
        "{y:04}-{mo:02}-{d:02} {} {sign}{:02}:{:02}",
        clock_text(of_day),
        off / 3600,
        off / 60 % 60
    )
}

fn clock_text(of_day: u64) -> String {
    let secs = of_day / 1_000_000_000;
    let frac = of_day % 1_000_000_000;
    let mut s = format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
    if frac > 0 {
        let digits = format!("{frac:09}");
        s.push('.');
        s.push_str(digits.trim_end_matches('0'));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_in_zones() {
        let ny = zone("America/New_York").unwrap();
        let t = moment(
            &ny,
            2026,
            12,
            13,
            9 * 3_600_000_000_000 + 30 * 60_000_000_000,
        )
        .unwrap();
        assert_eq!(format_utc(t), "2026-12-13T14:30:00Z");
        assert_eq!(format_in(&ny, t), "2026-12-13 09:30:00 -05:00");
        // 02:30 on 2026-03-08 doesn't happen in New York: it moves forward to 03:30.
        let gap = moment(&ny, 2026, 3, 8, 2 * 3_600_000_000_000 + 30 * 60_000_000_000).unwrap();
        assert_eq!(format_in(&ny, gap), "2026-03-08 03:30:00 -04:00");
        // 01:30 on 2026-11-01 happens twice: the first is meant.
        let twice = moment(&ny, 2026, 11, 1, 3_600_000_000_000 + 30 * 60_000_000_000).unwrap();
        assert_eq!(format_in(&ny, twice), "2026-11-01 01:30:00 -04:00");
        assert!(zone("Mars/Olympus").is_none());
    }

    #[test]
    fn text_forms() {
        assert_eq!(clock("09:30"), Some(34_200_000_000_000));
        assert_eq!(clock("09:30:05.25"), Some(34_205_250_000_000));
        assert_eq!(clock("24:00"), None);
        assert_eq!(clock("9:30"), None);
        let t = parse_iso("2026-12-13T09:30:00-05:00").unwrap();
        assert_eq!(format_utc(t), "2026-12-13T14:30:00Z");
        assert_eq!(
            parse_iso("2026-12-13 14:30:00.000000001Z")
                .map(format_utc)
                .as_deref(),
            Some("2026-12-13T14:30:00.000000001Z")
        );
        assert_eq!(parse_iso("2026-12-13"), None);
    }
}
