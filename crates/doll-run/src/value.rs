//! Values a running program works with, and how `show` writes them.

use crate::decimal::Dec;
use std::fmt;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub enum Value {
    Decimal(Dec),
    Whole(i64),
    Approx(f64),
    /// An amount and its currency code.
    Money(Dec, Rc<str>),
    /// Stored as a fraction: `8%` is `0.08`.
    Percent(Dec),
    Text(Rc<str>),
    YesNo(bool),
    List(Rc<Vec<Value>>),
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
        }
    }
}
