//! Module `dates` (Doll 0.8): day-count conventions, holiday calendars, business-day
//! rules, schedules and other calendar arithmetic used in finance.
//!
//! Every answer depends only on the inputs, so it is the same on every machine. The
//! built-in calendars follow each market's published rules; one-off closures that no
//! rule predicts can be added with a calendar made from a list of dates.

use crate::dates::{FIRST, LAST, add_months, from_civil, to_civil, weekday};
use crate::decimal::Dec;
use crate::stdlib::Stop;
use crate::value::Value;
use doll_syntax::days_in_month;
use std::collections::BTreeSet;
use std::sync::Arc;

type L<T> = Result<T, Stop>;

fn internal() -> Stop {
    "Doll reached a calculation it can't do. This is a bug in Doll; please report it.".into()
}

fn date(v: &Value) -> L<i64> {
    match v {
        Value::Date(d) => Ok(*d),
        _ => Err(internal()),
    }
}

fn whole(v: &Value) -> L<i64> {
    match v {
        Value::Whole(n) => Ok(*n),
        Value::Decimal(d) => d
            .to_i64()
            .ok_or_else(|| format!("This needs a whole number, but it is {}.", d.to_plain(0))),
        _ => Err(internal()),
    }
}

/// The option of a module choice, by its plain name.
fn option(v: &Value) -> L<String> {
    match v {
        Value::Choice(o) => Ok(doll_syntax::display_name(o)),
        _ => Err(internal()),
    }
}

fn time(v: &Value) -> L<i64> {
    match v {
        Value::Time(t) => Ok(*t),
        _ => Err(internal()),
    }
}

fn zone(v: &Value) -> L<doll_syntax::time::Zone> {
    match v {
        Value::Text(z) => doll_syntax::time::zone(z).ok_or_else(|| {
            format!("There's no time zone called \"{z}\"; zones are named like \"Europe/London\".")
        }),
        _ => Err(internal()),
    }
}

fn checked(d: i64) -> L<i64> {
    if (FIRST..=LAST).contains(&d) {
        Ok(d)
    } else {
        Err("The date would be outside the years 0001 to 9999.".into())
    }
}

// ===== day counts =====

/// Days between two dates under a convention (the numerator of the year fraction).
fn day_count(start: i64, end: i64, basis: &str) -> L<i64> {
    if basis.starts_with("thirty") {
        let (y1, m1, d1) = to_civil(start);
        let (y2, m2, d2) = to_civil(end);
        let (mut d1, mut d2) = (i64::from(d1), i64::from(d2));
        if basis == "thirty_360" {
            // 30/360 bond basis (ISDA 2006 4.16(f)).
            if d1 == 31 {
                d1 = 30;
            }
            if d2 == 31 && d1 >= 30 {
                d2 = 30;
            }
        } else {
            // 30E/360 Eurobond basis (ISDA 2006 4.16(g)).
            d1 = d1.min(30);
            d2 = d2.min(30);
        }
        Ok(360 * (i64::from(y2) - i64::from(y1)) + 30 * (i64::from(m2) - i64::from(m1)) + d2 - d1)
    } else {
        Ok(end - start)
    }
}

fn days_in_year(year: i32) -> i64 {
    if days_in_month(year, 2) == 29 {
        366
    } else {
        365
    }
}

fn year_fraction(start: i64, end: i64, basis: &str) -> L<Dec> {
    let div = |n: i64, d: i64| -> L<Dec> {
        Dec::from_i64(n)
            .checked_div(Dec::from_i64(d))
            .map_err(|_| internal())
    };
    match basis {
        "act_360" => div(end - start, 360),
        "act_365" => div(end - start, 365),
        "thirty_360" | "thirty_e_360" => div(day_count(start, end, basis)?, 360),
        "act_act" => {
            // ISDA: each year's days over that year's length.
            if end < start {
                return Ok(year_fraction(end, start, basis)?.negate());
            }
            let (y1, ..) = to_civil(start);
            let (y2, ..) = to_civil(end);
            if y1 == y2 {
                return div(end - start, days_in_year(y1));
            }
            let first = div(from_civil(y1 + 1, 1, 1) - start, days_in_year(y1))?;
            let last = div(end - from_civil(y2, 1, 1), days_in_year(y2))?;
            let middle = Dec::from_i64(i64::from(y2 - y1 - 1));
            first
                .checked_add(last)
                .and_then(|s| s.checked_add(middle))
                .map_err(|_| internal())
        }
        _ => Err(internal()),
    }
}

// ===== calendars =====

/// The date of Easter Sunday in the Gregorian calendar (the anonymous algorithm).
pub fn easter(year: i32) -> i64 {
    let y = year;
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    from_civil(y, month as u32, day as u32)
}

fn day(y: i32, m: u32, d: u32) -> i64 {
    from_civil(y, m, d)
}

/// The `n`th given weekday (Monday 1 … Sunday 7) of a month; `n` of 5 or more means the
/// last one.
fn nth_weekday(y: i32, m: u32, wd: u32, n: u32) -> i64 {
    if n >= 5 {
        let last = day(y, m, days_in_month(y, m));
        let back = (i64::from(weekday(last)) - i64::from(wd)).rem_euclid(7);
        return last - back;
    }
    let first = day(y, m, 1);
    let ahead = (i64::from(wd) - i64::from(weekday(first))).rem_euclid(7);
    first + ahead + 7 * i64::from(n - 1)
}

/// A holiday that falls on a Saturday is kept on the Friday before, one on a Sunday on
/// the Monday after (the United States' rule).
fn observed_us(d: i64) -> i64 {
    match weekday(d) {
        6 => d - 1,
        7 => d + 1,
        _ => d,
    }
}

/// A holiday on a weekend moves to the next Monday (the United Kingdom's rule).
fn next_monday_if_weekend(d: i64) -> i64 {
    match weekday(d) {
        6 => d + 2,
        7 => d + 1,
        _ => d,
    }
}

/// The days a built-in calendar is closed in `year`, as its rules give them. Some may
/// fall on a weekend, or in the next or previous year (an observed New Year's Day).
fn rule_holidays(calendar: &str, y: i32) -> Vec<i64> {
    let e = easter(y);
    match calendar {
        "weekends_only" => vec![],
        // TARGET2, the euro payment system (rules in force since 2002).
        "euro_target" => vec![
            day(y, 1, 1),
            e - 2,
            e + 1,
            day(y, 5, 1),
            day(y, 12, 25),
            day(y, 12, 26),
        ],
        // Federal holidays (5 U.S.C. 6103), with the Saturday/Sunday rule.
        "us_federal" => {
            let mut h = vec![
                observed_us(day(y, 1, 1)),
                nth_weekday(y, 1, 1, 3),
                nth_weekday(y, 2, 1, 3),
                nth_weekday(y, 5, 1, 5),
                observed_us(day(y, 7, 4)),
                nth_weekday(y, 9, 1, 1),
                nth_weekday(y, 10, 1, 2),
                observed_us(day(y, 11, 11)),
                nth_weekday(y, 11, 4, 4),
                observed_us(day(y, 12, 25)),
            ];
            if y >= 2021 {
                h.push(observed_us(day(y, 6, 19)));
            }
            h
        }
        // The New York Stock Exchange: no Columbus or Veterans Day, Good Friday closed,
        // and a Saturday New Year's Day isn't moved to the Friday before.
        "us_markets" => {
            let new_year = day(y, 1, 1);
            let mut h = vec![
                nth_weekday(y, 1, 1, 3),
                nth_weekday(y, 2, 1, 3),
                e - 2,
                nth_weekday(y, 5, 1, 5),
                observed_us(day(y, 7, 4)),
                nth_weekday(y, 9, 1, 1),
                nth_weekday(y, 11, 4, 4),
                observed_us(day(y, 12, 25)),
            ];
            if weekday(new_year) != 6 {
                h.push(observed_us(new_year));
            }
            if y >= 2022 {
                h.push(observed_us(day(y, 6, 19)));
            }
            h
        }
        // Bank holidays in England and Wales, with the one-off changes since 1995.
        "uk_bank" => {
            let mut h = vec![next_monday_if_weekend(day(y, 1, 1)), e - 2, e + 1];
            let early_may = match y {
                1995 | 2020 => day(y, 5, 8),
                _ => nth_weekday(y, 5, 1, 1),
            };
            let spring = match y {
                2002 | 2012 => day(y, 6, 4),
                2022 => day(y, 6, 2),
                _ => nth_weekday(y, 5, 1, 5),
            };
            h.extend([early_may, spring, nth_weekday(y, 8, 1, 5)]);
            // Christmas Day and Boxing Day, each moved past the weekend and each other.
            let christmas = day(y, 12, 25);
            let boxing = christmas + 1;
            match weekday(christmas) {
                5 => h.extend([christmas, boxing + 2]),
                6 => h.extend([christmas + 2, boxing + 2]),
                7 => h.extend([christmas + 2, boxing]),
                _ => h.extend([christmas, boxing]),
            }
            let extra: &[(i32, u32, u32)] = &[
                (1999, 12, 31),
                (2002, 6, 3),
                (2011, 4, 29),
                (2012, 6, 5),
                (2022, 6, 3),
                (2022, 9, 19),
                (2023, 5, 8),
            ];
            h.extend(
                extra
                    .iter()
                    .filter(|(ey, ..)| *ey == y)
                    .map(|&(ey, m, d)| day(ey, m, d)),
            );
            h
        }
        _ => vec![],
    }
}

/// A calendar: a built-in one by name, or weekends plus a list of dates.
enum Calendar {
    Named(String),
    Dates(BTreeSet<i64>),
}

impl Calendar {
    fn of(v: &Value) -> L<Calendar> {
        match v {
            Value::Choice(_) => Ok(Calendar::Named(option(v)?)),
            Value::List(items) => Ok(Calendar::Dates(
                items.iter().map(date).collect::<L<BTreeSet<i64>>>()?,
            )),
            _ => Err(internal()),
        }
    }

    fn is_holiday(&self, d: i64) -> bool {
        match self {
            Calendar::Dates(set) => set.contains(&d),
            Calendar::Named(name) => {
                let (y, ..) = to_civil(d);
                // An observed holiday can come from the year before or after.
                [y - 1, y, y + 1]
                    .into_iter()
                    .filter(|y| (1..=9999).contains(y))
                    .any(|y| rule_holidays(name, y).contains(&d))
            }
        }
    }

    fn is_business_day(&self, d: i64) -> bool {
        weekday(d) <= 5 && !self.is_holiday(d)
    }

    /// The weekday holidays in `year`, in order.
    fn holidays(&self, year: i32) -> Vec<i64> {
        let first = from_civil(year, 1, 1);
        let last = from_civil(year, 12, 31);
        let set: BTreeSet<i64> = match self {
            Calendar::Dates(set) => set.range(first..=last).copied().collect(),
            Calendar::Named(name) => [year - 1, year, year + 1]
                .into_iter()
                .filter(|y| (1..=9999).contains(y))
                .flat_map(|y| rule_holidays(name, y))
                .filter(|d| (first..=last).contains(d))
                .collect(),
        };
        set.into_iter().filter(|d| weekday(*d) <= 5).collect()
    }

    /// The next business day from `d` in direction `step` (1 or -1), not counting `d`.
    fn next(&self, d: i64, step: i64) -> L<i64> {
        let mut x = d;
        // A year has far fewer than 400 days without a business day.
        for _ in 0..400 {
            x = checked(x + step)?;
            if self.is_business_day(x) {
                return Ok(x);
            }
        }
        Err("This calendar has no business days near this date.".into())
    }
}

fn adjust(d: i64, cal: &Calendar, rule: &str) -> L<i64> {
    if cal.is_business_day(d) {
        return Ok(d);
    }
    let month = |x: i64| to_civil(x).1;
    Ok(match rule {
        "following" => cal.next(d, 1)?,
        "preceding" => cal.next(d, -1)?,
        "modified_following" => {
            let f = cal.next(d, 1)?;
            if month(f) == month(d) {
                f
            } else {
                cal.next(d, -1)?
            }
        }
        "modified_preceding" => {
            let p = cal.next(d, -1)?;
            if month(p) == month(d) {
                p
            } else {
                cal.next(d, 1)?
            }
        }
        _ => return Err(internal()),
    })
}

// ===== schedules =====

fn end_of_month(d: i64) -> i64 {
    let (y, m, _) = to_civil(d);
    from_civil(y, m, days_in_month(y, m))
}

/// `start`, then every period after it while before `end`, then `end`. When `start` is
/// the last day of its month, month-based periods keep to month ends.
fn schedule(start: i64, end: i64, frequency: &str) -> L<Vec<i64>> {
    if end < start {
        return Err("`schedule` needs the end on or after the start.".into());
    }
    let months = match frequency {
        "weekly" => 0,
        "monthly" => 1,
        "quarterly" => 3,
        "half_yearly" => 6,
        "yearly" => 12,
        _ => return Err(internal()),
    };
    let keep_month_end = months > 0 && start == end_of_month(start);
    let mut out = vec![start];
    let mut k: i64 = 1;
    loop {
        let next = if months == 0 {
            start + 7 * k
        } else {
            let moved = add_months(start, months * k)
                .ok_or_else(|| "The schedule would go past the year 9999.".to_string())?;
            if keep_month_end {
                end_of_month(moved)
            } else {
                moved
            }
        };
        if next >= end {
            break;
        }
        out.push(next);
        k += 1;
    }
    if end > start {
        out.push(end);
    }
    Ok(out)
}

// ===== the module =====

pub fn call(name: &str, a: &[Value]) -> L<Value> {
    let arg = |i: usize| a.get(i).ok_or_else(internal);
    let dates = |v: Vec<i64>| Value::List(Arc::new(v.into_iter().map(Value::Date).collect()));
    Ok(match name {
        "year_fraction" => Value::Decimal(year_fraction(
            date(arg(0)?)?,
            date(arg(1)?)?,
            &option(arg(2)?)?,
        )?),
        "day_count" => Value::Whole(day_count(
            date(arg(0)?)?,
            date(arg(1)?)?,
            &option(arg(2)?)?,
        )?),
        "is_holiday" => Value::YesNo(Calendar::of(arg(1)?)?.is_holiday(date(arg(0)?)?)),
        "is_business_day" => Value::YesNo(Calendar::of(arg(1)?)?.is_business_day(date(arg(0)?)?)),
        "adjust" => Value::Date(adjust(
            date(arg(0)?)?,
            &Calendar::of(arg(1)?)?,
            &option(arg(2)?)?,
        )?),
        "add_business_days" => {
            let cal = Calendar::of(arg(2)?)?;
            let mut d = date(arg(0)?)?;
            let n = whole(arg(1)?)?;
            let step = n.signum();
            for _ in 0..n.unsigned_abs() {
                d = cal.next(d, step)?;
            }
            Value::Date(d)
        }
        "business_days_between" => {
            // Counts from the first date up to, but not including, the second.
            let cal = Calendar::of(arg(2)?)?;
            let (a, b) = (date(arg(0)?)?, date(arg(1)?)?);
            let (lo, hi, sign) = if a <= b { (a, b, 1) } else { (b, a, -1) };
            if hi - lo > 400 * 366 {
                return Err("`business_days_between` works on up to 400 years.".into());
            }
            let n = (lo..hi).filter(|d| cal.is_business_day(*d)).count() as i64;
            Value::Whole(sign * n)
        }
        "holidays" => {
            let year = whole(arg(1)?)?;
            let year = i32::try_from(year)
                .ok()
                .filter(|y| (1..=9999).contains(y))
                .ok_or_else(|| {
                    format!("`holidays` needs a year from 1 to 9999, but this is {year}.")
                })?;
            dates(Calendar::of(arg(0)?)?.holidays(year))
        }
        "schedule" => dates(schedule(date(arg(0)?)?, date(arg(1)?)?, &option(arg(2)?)?)?),
        "end_of_month" => Value::Date(end_of_month(date(arg(0)?)?)),
        "start_of_month" => {
            let (y, m, _) = to_civil(date(arg(0)?)?);
            Value::Date(from_civil(y, m, 1))
        }
        "weekday" => {
            const NAMES: [&str; 7] = [
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
                "sunday",
            ];
            let name = NAMES[(weekday(date(arg(0)?)?) - 1) as usize];
            Value::Choice(Arc::from(
                doll_syntax::library::tagged(name, "dates").as_str(),
            ))
        }
        "easter" => {
            let year = whole(arg(0)?)?;
            let year = i32::try_from(year)
                .ok()
                .filter(|y| (1583..=9999).contains(y))
                .ok_or_else(|| {
                    format!("`easter` needs a year from 1583 to 9999, but this is {year}.")
                })?;
            Value::Date(easter(year))
        }
        "date_in" => {
            let (y, m, d, _) = doll_syntax::time::local(&zone(arg(1)?)?, time(arg(0)?)?);
            Value::Date(from_civil(y, m, d))
        }
        "hour_in" | "minute_in" => {
            let (.., of_day) = doll_syntax::time::local(&zone(arg(1)?)?, time(arg(0)?)?);
            let minutes = (of_day / 60_000_000_000) as i64;
            Value::Whole(if name == "hour_in" {
                minutes / 60
            } else {
                minutes % 60
            })
        }
        "text_in" => Value::Text(Arc::from(doll_syntax::time::format_in(
            &zone(arg(1)?)?,
            time(arg(0)?)?,
        ))),
        "at" => {
            let (y, m, d) = to_civil(date(arg(0)?)?);
            let Value::Text(clock) = arg(1)? else {
                return Err(internal());
            };
            let nanos = doll_syntax::time::clock(clock).ok_or_else(|| {
                format!("\"{clock}\" isn't a time of day; write it like \"09:30\".")
            })?;
            Value::Time(doll_syntax::time::moment(&zone(arg(2)?)?, y, m, d, nanos)?)
        }
        _ => return Err(internal()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> i64 {
        from_civil(y, m, dd)
    }

    #[test]
    fn easter_dates() {
        assert_eq!(easter(2024), d(2024, 3, 31));
        assert_eq!(easter(2025), d(2025, 4, 20));
        assert_eq!(easter(2026), d(2026, 4, 5));
        assert_eq!(easter(2027), d(2027, 3, 28));
        assert_eq!(easter(2000), d(2000, 4, 23));
        assert_eq!(easter(1961), d(1961, 4, 2));
    }

    #[test]
    fn thirty_360_rules() {
        // Bond basis: the 31st becomes the 30th, the end only if the start is too.
        assert_eq!(
            day_count(d(2026, 1, 31), d(2026, 3, 31), "thirty_360").unwrap(),
            60
        );
        assert_eq!(
            day_count(d(2026, 1, 15), d(2026, 3, 31), "thirty_360").unwrap(),
            76
        );
        assert_eq!(
            day_count(d(2026, 1, 15), d(2026, 3, 31), "thirty_e_360").unwrap(),
            75
        );
        assert_eq!(
            day_count(d(2026, 2, 28), d(2026, 3, 31), "thirty_e_360").unwrap(),
            32
        );
        assert_eq!(
            day_count(d(2026, 1, 1), d(2027, 1, 1), "act_360").unwrap(),
            365
        );
    }

    #[test]
    fn act_act_isda() {
        // 2003-11-01 to 2004-05-01: 61/365 + 121/366 (the ISDA example).
        let f = year_fraction(d(2003, 11, 1), d(2004, 5, 1), "act_act").unwrap();
        let want = Dec::from_i64(61)
            .checked_div(Dec::from_i64(365))
            .unwrap()
            .checked_add(Dec::from_i64(121).checked_div(Dec::from_i64(366)).unwrap())
            .unwrap();
        assert_eq!(f.compare(want), std::cmp::Ordering::Equal);
        assert_eq!(
            year_fraction(d(2026, 1, 1), d(2028, 1, 1), "act_act")
                .unwrap()
                .to_plain(0),
            "2"
        );
    }

    #[test]
    fn published_holidays() {
        let named = |n: &str| Calendar::Named(n.into());
        let us = named("us_federal");
        // 2021-12-31: New Year's Day 2022 fell on a Saturday.
        assert!(us.is_holiday(d(2021, 12, 31)));
        assert_eq!(
            us.holidays(2026),
            vec![
                d(2026, 1, 1),
                d(2026, 1, 19),
                d(2026, 2, 16),
                d(2026, 5, 25),
                d(2026, 6, 19),
                d(2026, 7, 3),
                d(2026, 9, 7),
                d(2026, 10, 12),
                d(2026, 11, 11),
                d(2026, 11, 26),
                d(2026, 12, 25),
            ]
        );
        let nyse = named("us_markets");
        assert!(!nyse.is_holiday(d(2021, 12, 31)));
        assert!(nyse.is_holiday(d(2026, 4, 3))); // Good Friday
        assert!(!nyse.is_holiday(d(2026, 10, 12))); // Columbus Day: open
        let uk = named("uk_bank");
        assert_eq!(
            uk.holidays(2022),
            vec![
                d(2022, 1, 3),
                d(2022, 4, 15),
                d(2022, 4, 18),
                d(2022, 5, 2),
                d(2022, 6, 2),
                d(2022, 6, 3),
                d(2022, 8, 29),
                d(2022, 9, 19),
                d(2022, 12, 26),
                d(2022, 12, 27),
            ]
        );
        let target = named("euro_target");
        assert_eq!(
            target.holidays(2026),
            vec![
                d(2026, 1, 1),
                d(2026, 4, 3),
                d(2026, 4, 6),
                d(2026, 5, 1),
                d(2026, 12, 25),
            ]
        );
    }

    #[test]
    fn business_day_rules() {
        let target = Calendar::Named("euro_target".into());
        // 2026-05-30 is a Saturday; the next business day is in June.
        let sat = d(2026, 5, 30);
        assert_eq!(adjust(sat, &target, "following").unwrap(), d(2026, 6, 1));
        assert_eq!(
            adjust(sat, &target, "modified_following").unwrap(),
            d(2026, 5, 29)
        );
        assert_eq!(adjust(sat, &target, "preceding").unwrap(), d(2026, 5, 29));
        // 2026-05-01 (a holiday, Friday): preceding would leave May.
        assert_eq!(
            adjust(d(2026, 5, 1), &target, "modified_preceding").unwrap(),
            d(2026, 5, 4)
        );
    }

    #[test]
    fn schedules_keep_month_ends() {
        assert_eq!(
            schedule(d(2026, 1, 31), d(2026, 7, 31), "quarterly").unwrap(),
            vec![d(2026, 1, 31), d(2026, 4, 30), d(2026, 7, 31)]
        );
        assert_eq!(
            schedule(d(2026, 1, 15), d(2026, 3, 1), "monthly").unwrap(),
            vec![d(2026, 1, 15), d(2026, 2, 15), d(2026, 3, 1)]
        );
        assert_eq!(
            schedule(d(2026, 1, 1), d(2026, 1, 1), "yearly").unwrap(),
            vec![d(2026, 1, 1)]
        );
    }
}
