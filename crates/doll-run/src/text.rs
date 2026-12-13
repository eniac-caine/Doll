//! Module `text`: working with text and laying out numbers for reports.
//!
//! Lengths and positions count characters (Unicode scalar values), so the same text
//! gives the same answer on every machine.

use crate::stdlib::Stop;
use crate::value::Value;
use std::sync::Arc;

type L<T> = Result<T, Stop>;

fn internal() -> Stop {
    "Doll reached a calculation it can't do. This is a bug in Doll; please report it.".into()
}

fn text(v: &Value) -> L<&str> {
    match v {
        Value::Text(t) => Ok(t),
        _ => Err(internal()),
    }
}

fn count(name: &str, v: &Value) -> L<usize> {
    let n = match v {
        Value::Whole(n) => *n,
        Value::Decimal(d) => d.to_i64().ok_or_else(|| {
            format!(
                "`{name}` needs a whole number of characters, but this is {}.",
                d.to_plain(0)
            )
        })?,
        _ => return Err(internal()),
    };
    usize::try_from(n).map_err(|_| {
        format!("`{name}` needs a number of characters of zero or more, but this is {n}.")
    })
}

fn out(s: impl Into<String>) -> Value {
    Value::Text(Arc::from(s.into()))
}

/// Groups the whole part of a number written as `show` writes it in threes:
/// `-1234567.50 USD` becomes `-1,234,567.50 USD`.
pub fn thousands(shown: &str) -> String {
    let (sign, rest) = match shown.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", shown),
    };
    let digits_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (whole, tail) = rest.split_at(digits_end);
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped}{tail}")
}

pub fn call(name: &str, a: &[Value]) -> L<Value> {
    let arg = |i: usize| a.get(i).ok_or_else(internal);
    Ok(match name {
        "length" => Value::Whole(text(arg(0)?)?.chars().count() as i64),
        "upper" => out(text(arg(0)?)?.to_uppercase()),
        "lower" => out(text(arg(0)?)?.to_lowercase()),
        "trim" => out(text(arg(0)?)?.trim()),
        "contains" => Value::YesNo(text(arg(0)?)?.contains(text(arg(1)?)?)),
        "starts_with" => Value::YesNo(text(arg(0)?)?.starts_with(text(arg(1)?)?)),
        "ends_with" => Value::YesNo(text(arg(0)?)?.ends_with(text(arg(1)?)?)),
        "replace" => {
            let old = text(arg(1)?)?;
            if old.is_empty() {
                return Err("`replace` needs some text to look for, but this is empty.".into());
            }
            out(text(arg(0)?)?.replace(old, text(arg(2)?)?))
        }
        "left" => {
            let n = count(name, arg(1)?)?;
            out(text(arg(0)?)?.chars().take(n).collect::<String>())
        }
        "right" => {
            let t = text(arg(0)?)?;
            let n = count(name, arg(1)?)?;
            let skip = t.chars().count().saturating_sub(n);
            out(t.chars().skip(skip).collect::<String>())
        }
        // Padding never cuts text that is already wider.
        "pad_left" | "pad_right" => {
            let t = text(arg(0)?)?;
            let width = count(name, arg(1)?)?;
            let fill = " ".repeat(width.saturating_sub(t.chars().count()));
            if name == "pad_left" {
                out(format!("{fill}{t}"))
            } else {
                out(format!("{t}{fill}"))
            }
        }
        "join" => {
            let Value::List(items) = arg(0)? else {
                return Err(internal());
            };
            let parts = items.iter().map(text).collect::<L<Vec<&str>>>()?;
            out(parts.join(text(arg(1)?)?))
        }
        "parts" => {
            let t = text(arg(0)?)?;
            let sep = text(arg(1)?)?;
            if sep.is_empty() {
                return Err("`parts` needs a separator, but this is empty.".into());
            }
            Value::List(Arc::new(t.split(sep).map(out).collect()))
        }
        "thousands" => {
            let v = arg(0)?;
            match v {
                Value::Decimal(_)
                | Value::Whole(_)
                | Value::Approx(_)
                | Value::Money(..)
                | Value::Percent(_) => out(thousands(&v.to_string())),
                _ => return Err(internal()),
            }
        }
        _ => return Err(internal()),
    })
}

#[cfg(test)]
mod tests {
    use super::thousands;

    #[test]
    fn thousands_groups_the_whole_part_only() {
        assert_eq!(thousands("1234567.50 USD"), "1,234,567.50 USD");
        assert_eq!(thousands("-1234.5"), "-1,234.5");
        assert_eq!(thousands("999"), "999");
        assert_eq!(thousands("1000"), "1,000");
        assert_eq!(thousands("12345.6789%"), "12,345.6789%");
        assert_eq!(thousands("0.000001"), "0.000001");
    }
}
