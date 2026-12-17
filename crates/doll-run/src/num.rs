//! A plain number, exact or approximate, for calculus and linear algebra.
//!
//! Exact numbers are `decimal`s (34 digits, with `hp` for functions); approximate ones
//! are `f64`s through `libm`. Mixing the two gives an approximate number.

use crate::decimal::{ArithError, Dec};
use crate::hp::{self, MathError};
use crate::value::Value;
use std::cmp::Ordering;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub enum Num {
    Exact(Dec),
    Approx(f64),
}

/// Why a calculation on plain numbers has no answer.
pub type NumError = String;
pub type N<T> = Result<T, NumError>;

pub fn arith<T>(r: Result<T, ArithError>) -> N<T> {
    r.map_err(|e| match e {
        ArithError::DivideByZero => "You can't divide by zero.".to_string(),
        ArithError::Overflow => {
            "This result is too large to hold exactly: decimals go up to about 10^6144.".to_string()
        }
        ArithError::Inexact => crate::decimal::INEXACT.to_string(),
    })
}

pub fn math<T>(r: Result<T, MathError>) -> N<T> {
    r.map_err(|e| match e {
        MathError::Domain(m) => m,
        MathError::Overflow => {
            "This result is too large to hold exactly: decimals go up to about 10^6144.".to_string()
        }
    })
}

fn finite(x: f64) -> N<Num> {
    if x.is_finite() {
        Ok(Num::Approx(x))
    } else {
        Err(
            "This calculation has no valid approximate result: it isn't a number, or is infinite."
                .into(),
        )
    }
}

// The arithmetic returns a `Result` (division by zero, overflow), so it can't be the
// standard operator traits.
#[allow(clippy::should_implement_trait)]
impl Num {
    pub fn int(n: i64) -> Num {
        Num::Exact(Dec::from_i64(n))
    }

    pub fn zero() -> Num {
        Num::int(0)
    }

    pub fn is_zero(self) -> bool {
        match self {
            Num::Exact(d) => d.is_zero(),
            Num::Approx(x) => x == 0.0,
        }
    }

    pub fn is_negative(self) -> bool {
        match self {
            Num::Exact(d) => d.is_negative(),
            Num::Approx(x) => x < 0.0,
        }
    }

    pub fn is_approx(self) -> bool {
        matches!(self, Num::Approx(_))
    }

    pub fn f(self) -> f64 {
        match self {
            Num::Exact(d) => d.to_f64(),
            Num::Approx(x) => x,
        }
    }

    /// The same number, approximate if `like` is.
    pub fn like(self, like: Num) -> Num {
        match (self, like) {
            (Num::Exact(d), Num::Approx(_)) => Num::Approx(d.to_f64()),
            _ => self,
        }
    }

    pub fn neg(self) -> Num {
        match self {
            Num::Exact(d) => Num::Exact(d.negate()),
            Num::Approx(x) => Num::Approx(-x),
        }
    }

    pub fn abs(self) -> Num {
        if self.is_negative() { self.neg() } else { self }
    }

    fn pair(
        self,
        o: Num,
        exact: fn(Dec, Dec) -> Result<Dec, ArithError>,
        approx: fn(f64, f64) -> f64,
    ) -> N<Num> {
        match (self, o) {
            (Num::Exact(a), Num::Exact(b)) => Ok(Num::Exact(arith(exact(a, b))?)),
            (a, b) => finite(approx(a.f(), b.f())),
        }
    }

    pub fn add(self, o: Num) -> N<Num> {
        self.pair(o, Dec::checked_add, |a, b| a + b)
    }

    pub fn sub(self, o: Num) -> N<Num> {
        self.pair(o, Dec::checked_sub, |a, b| a - b)
    }

    pub fn mul(self, o: Num) -> N<Num> {
        self.pair(o, Dec::checked_mul, |a, b| a * b)
    }

    pub fn div(self, o: Num) -> N<Num> {
        if o.is_zero() {
            return Err("You can't divide by zero.".into());
        }
        self.pair(o, Dec::checked_div, |a, b| a / b)
    }

    pub fn cmp(self, o: Num) -> Ordering {
        match (self, o) {
            (Num::Exact(a), Num::Exact(b)) => a.compare(b),
            (a, b) => a.f().partial_cmp(&b.f()).unwrap_or(Ordering::Equal),
        }
    }

    pub fn sqrt(self) -> N<Num> {
        match self {
            Num::Exact(d) => Ok(Num::Exact(math(hp::sqrt(d))?)),
            Num::Approx(x) if x < 0.0 => Err(format!(
                "`sqrt` needs a number of zero or more, but this is {x}."
            )),
            Num::Approx(x) => Ok(Num::Approx(libm::sqrt(x))),
        }
    }

    pub fn exp(self) -> N<Num> {
        match self {
            Num::Exact(d) => Ok(Num::Exact(math(hp::exp(d))?)),
            Num::Approx(x) => finite(libm::exp(x)),
        }
    }

    pub fn ln(self) -> N<Num> {
        match self {
            Num::Exact(d) => Ok(Num::Exact(math(hp::ln(d))?)),
            Num::Approx(x) if x <= 0.0 => Err(format!(
                "A logarithm needs a number above zero, but this is {x}."
            )),
            Num::Approx(x) => Ok(Num::Approx(libm::log(x))),
        }
    }

    /// `self ^ y` for any `y`.
    pub fn pow(self, y: Num) -> N<Num> {
        match (self, y) {
            (Num::Exact(a), Num::Exact(b)) => Ok(Num::Exact(math(hp::power(a, b))?)),
            (a, b) => finite(libm::pow(a.f(), b.f())),
        }
    }

    /// Applies a function of the maths library.
    pub fn apply(self, exact: fn(Dec) -> Result<Dec, MathError>, approx: fn(f64) -> f64) -> N<Num> {
        match self {
            Num::Exact(d) => Ok(Num::Exact(math(exact(d))?)),
            Num::Approx(x) => finite(approx(x)),
        }
    }

    pub fn half(self) -> N<Num> {
        self.div(Num::int(2))
    }
}

/// The plain number inside a value: a decimal, whole, approximate number, the amount of
/// money, or the fraction of a percentage.
pub fn raw(v: &Value) -> Option<Num> {
    Some(match v {
        Value::Decimal(d) | Value::Percent(d) | Value::Money(d, _) => Num::Exact(*d),
        Value::Whole(n) => Num::int(*n),
        Value::Approx(x) => Num::Approx(*x),
        Value::Jet(j) => return raw(&j.value),
        _ => return None,
    })
}

/// A value of the same kind as `like`, holding `n`. A whole number gives a decimal.
pub fn like(template: &Value, n: Num) -> Value {
    match (template, n) {
        (Value::Money(_, c), Num::Exact(d)) => Value::Money(d, c.clone()),
        (Value::Percent(_), Num::Exact(d)) => Value::Percent(d),
        (Value::Jet(j), n) => like(&j.value, n),
        (_, Num::Approx(x)) => Value::Approx(x),
        (Value::Approx(_), Num::Exact(d)) => Value::Approx(d.to_f64()),
        (_, Num::Exact(d)) => Value::Decimal(d),
    }
}

/// A value holding money in `currency`, or a plain number.
pub fn money_or_number(currency: Option<&Arc<str>>, n: Num) -> Value {
    match (currency, n) {
        (Some(c), Num::Exact(d)) => Value::Money(d, c.clone()),
        (_, Num::Approx(x)) => Value::Approx(x),
        (None, Num::Exact(d)) => Value::Decimal(d),
    }
}
