//! Values a running program works with, and how `show` writes them.

use crate::decimal::Dec;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Value {
    Decimal(Dec),
    Whole(i64),
    Approx(f64),
    /// An amount and its currency code.
    Money(Dec, Arc<str>),
    /// Stored as a fraction: `8%` is `0.08`.
    Percent(Dec),
    Text(Arc<str>),
    YesNo(bool),
    List(Arc<Vec<Value>>),
    Record(Arc<Record>),
    /// An option of a choice, by name.
    Choice(Arc<str>),
    /// Days since 1970-01-01.
    Date(i64),
    /// Nanoseconds since 1970-01-01 00:00 UTC.
    Time(i64),
    Random(crate::rng::Rng),
    Matrix(Arc<Matrix>),
    /// Values found by their keys.
    Lookup(Arc<Lookup>),
    /// A number with its first derivative and half its second derivative, while
    /// `derivative of` works out a calculation.
    Jet(Arc<Jet>),
    Missing,
    /// The reason a formula gave with `fail`. It never outlives the `or else` or
    /// `or stop` that handles it.
    Failed(Arc<str>),
}

#[derive(Debug, Clone)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    /// Row by row.
    pub data: Vec<Value>,
}

impl Matrix {
    pub fn at(&self, r: usize, c: usize) -> &Value {
        &self.data[r * self.cols + c]
    }
}

#[derive(Debug, Clone)]
pub struct Jet {
    pub value: Value,
    /// d value / dx
    pub d1: crate::num::Num,
    /// (d² value / dx²) / 2
    pub d2: crate::num::Num,
}

#[derive(Debug)]
pub struct Record {
    pub name: Arc<str>,
    /// In the order the record declares them.
    pub fields: Vec<(Arc<str>, Value)>,
}

impl Record {
    pub fn get(&self, field: &str) -> Option<&Value> {
        self.fields
            .iter()
            .find(|(name, _)| &**name == field)
            .map(|(_, v)| v)
    }
}

/// Decimal places in the smallest unit of a currency (ISO 4217): cents for most,
/// none for yen, fils for dinars.
pub fn minor_units(currency: &str) -> u32 {
    match currency {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}

/// A value of `grouped by` in a form that is equal exactly when the values are, so
/// `1.5` and `1.50` fall in the same group.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum GroupKey {
    Number(String),
    Money(String, Arc<str>),
    Percent(String),
    Approximate(u64),
    Text(Arc<str>),
    YesNo(bool),
    Date(i64),
    Time(i64),
    Choice(Arc<str>),
}

/// Exact digits without trailing zeros after the point.
fn trimmed(digits: String) -> String {
    if !digits.contains('.') {
        return if digits == "-0" { "0".into() } else { digits };
    }
    let t = digits.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.to_string() }
}

pub(crate) fn group_key(v: &Value) -> Option<GroupKey> {
    Some(match v {
        Value::Decimal(d) => GroupKey::Number(trimmed(d.to_plain(0))),
        Value::Whole(n) => GroupKey::Number(n.to_string()),
        Value::Money(d, c) => GroupKey::Money(trimmed(d.to_plain(0)), c.clone()),
        Value::Percent(d) => GroupKey::Percent(trimmed(d.to_plain(0))),
        // `-0` and `0` are the same number.
        Value::Approx(x) => GroupKey::Approximate(if *x == 0.0 { 0 } else { x.to_bits() }),
        Value::Text(t) => GroupKey::Text(t.clone()),
        Value::YesNo(b) => GroupKey::YesNo(*b),
        Value::Date(d) => GroupKey::Date(*d),
        Value::Time(t) => GroupKey::Time(*t),
        Value::Choice(c) => GroupKey::Choice(c.clone()),
        Value::Jet(j) => return group_key(&j.value),
        _ => return None,
    })
}

/// Keys and their values, in the order they were given, found by key at once.
#[derive(Debug, Clone)]
pub struct Lookup {
    entries: Vec<(Value, Value)>,
    index: HashMap<GroupKey, usize>,
}

/// Why keys and values can't make a lookup.
#[derive(Debug, Clone)]
pub enum LookupError {
    /// This key is there twice.
    Twice(Value),
    /// A key of a kind that can't be one, such as a list.
    NotAKey,
}

impl Lookup {
    pub fn new(entries: Vec<(Value, Value)>) -> Result<Lookup, LookupError> {
        let mut index = HashMap::with_capacity(entries.len());
        for (i, (k, _)) in entries.iter().enumerate() {
            let key = group_key(k).ok_or(LookupError::NotAKey)?;
            if index.insert(key, i).is_some() {
                return Err(LookupError::Twice(k.clone()));
            }
        }
        Ok(Lookup { entries, index })
    }

    /// The value for `key`, if the lookup has it.
    pub fn get(&self, key: &Value) -> Option<&Value> {
        let i = *self.index.get(&group_key(key)?)?;
        Some(&self.entries[i].1)
    }

    pub fn entries(&self) -> &[(Value, Value)] {
        &self.entries
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Decimal(d) => write!(f, "{}", d.to_plain(0)),
            Value::Whole(n) => write!(f, "{n}"),
            Value::Approx(x) => write!(f, "{x}"),
            Value::Money(amount, currency) => {
                write!(f, "{} {currency}", amount.to_plain(minor_units(currency)))
            }
            Value::Percent(p) => write!(f, "{}%", p.times_100().to_plain(0)),
            Value::Text(t) => write!(f, "{t}"),
            Value::YesNo(b) => write!(f, "{}", if *b { "yes" } else { "no" }),
            Value::List(items) => {
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                Ok(())
            }
            // Written the way it is made: `Account with id "SB-1001", balance 10000.00 USD`.
            Value::Record(r) => {
                write!(f, "{} with ", doll_syntax::display_name(&r.name))?;
                for (i, (name, value)) in r.fields.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    match value {
                        Value::Text(t) => write!(f, "{name} {t:?}")?,
                        Value::List(_) | Value::Record(_) => write!(f, "{name} ({value})")?,
                        other => write!(f, "{name} {other}")?,
                    }
                }
                Ok(())
            }
            Value::Choice(option) => write!(f, "{}", doll_syntax::display_name(option)),
            Value::Date(d) => write!(f, "{}", crate::dates::format(*d)),
            Value::Time(t) => write!(f, "{}", doll_syntax::time::format_utc(*t)),
            Value::Random(_) => write!(f, "a random generator"),
            Value::Matrix(m) => {
                write!(f, "matrix {{ ")?;
                for r in 0..m.rows {
                    for c in 0..m.cols {
                        if c > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", m.at(r, c))?;
                    }
                    write!(f, "; ")?;
                }
                write!(f, "}}")
            }
            // Written the way it is made: `lookup { "EUR" to 1.08; }`.
            Value::Lookup(l) => {
                write!(f, "lookup {{ ")?;
                for (k, v) in l.entries() {
                    let quoted = |v: &Value| match v {
                        Value::Text(t) => format!("{t:?}"),
                        Value::List(_) | Value::Record(_) => format!("({v})"),
                        other => other.to_string(),
                    };
                    write!(f, "{} to {}; ", quoted(k), quoted(v))?;
                }
                write!(f, "}}")
            }
            Value::Jet(j) => write!(f, "{}", j.value),
            Value::Missing => write!(f, "missing"),
            Value::Failed(reason) => write!(f, "failed: {reason}"),
        }
    }
}
