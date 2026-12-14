//! The functions of the standard library modules and the always-available maths.
//!
//! Exact inputs give exact answers: `decimal` work is done with [`crate::hp`] and
//! rounded to 34 digits. `approximate` inputs use [`libm`] and [`crate::approx`].

use crate::approx;
use crate::decimal::{Dec, Rounding};
use crate::hp::{self, MathError};
use crate::value::{Record, Value, minor_units};
use doll_syntax::library::tagged;
use std::cmp::Ordering;
use std::sync::Arc;

/// Why a function has no answer. Becomes a "Problem on line …" unless `or else` or
/// `or stop` handles it.
pub type Stop = String;
type L<T> = Result<T, Stop>;

fn overflow<T>() -> L<T> {
    Err("This result is too large to hold exactly: decimals go up to about 10^6144.".into())
}

fn math<T>(r: Result<T, MathError>) -> L<T> {
    r.map_err(|e| match e {
        MathError::Domain(m) => m,
        MathError::Overflow => {
            "This result is too large to hold exactly: decimals go up to about 10^6144.".into()
        }
    })
}

fn arith<T>(r: Result<T, crate::decimal::ArithError>) -> L<T> {
    r.or_else(|e| match e {
        crate::decimal::ArithError::DivideByZero => Err("You can't divide by zero.".into()),
        crate::decimal::ArithError::Overflow => overflow(),
    })
}

/// A number taken out of a value: exact or approximate.
#[derive(Debug, Clone, Copy)]
enum Num {
    Exact(Dec),
    Approx(f64),
}

fn num(v: &Value) -> L<Num> {
    Ok(match v {
        Value::Decimal(d) | Value::Percent(d) | Value::Money(d, _) => Num::Exact(*d),
        Value::Whole(n) => Num::Exact(Dec::from_i64(*n)),
        Value::Approx(x) => Num::Approx(*x),
        _ => return Err(internal()),
    })
}

fn exact(v: &Value) -> L<Dec> {
    match num(v)? {
        Num::Exact(d) => Ok(d),
        Num::Approx(x) => Dec::from_f64(x).ok_or_else(internal),
    }
}

fn whole(v: &Value, what: &str) -> L<i64> {
    match v {
        Value::Whole(n) => Ok(*n),
        Value::Decimal(d) => d.to_i64().ok_or_else(|| {
            format!(
                "`{what}` needs a whole number, but this is {}.",
                d.to_plain(0)
            )
        }),
        _ => Err(internal()),
    }
}

fn internal() -> Stop {
    "Doll reached a calculation it can't do. This is a bug in Doll; please report it.".into()
}

fn finite(name: &str, x: f64, input: f64) -> L<Value> {
    if x.is_finite() {
        Ok(Value::Approx(x))
    } else {
        Err(format!("`{name}` has no answer for {input}."))
    }
}

/// The same kind of value as `like`, holding `d`. A whole number gives a decimal.
fn rewrap(like: &Value, d: Dec) -> Value {
    match like {
        Value::Money(_, c) => Value::Money(d, c.clone()),
        Value::Percent(_) => Value::Percent(d),
        _ => Value::Decimal(d),
    }
}

fn list(v: &Value) -> L<&[Value]> {
    match v {
        Value::List(items) => Ok(items),
        _ => Err(internal()),
    }
}

fn is_approx_list(items: &[Value]) -> bool {
    items.iter().any(|v| matches!(v, Value::Approx(_)))
}

fn sort(items: &[Value]) -> L<Vec<Num>> {
    let mut nums = items.iter().map(num).collect::<L<Vec<_>>>()?;
    nums.sort_by(|a, b| match (a, b) {
        (Num::Exact(a), Num::Exact(b)) => a.compare(*b),
        (Num::Approx(a), Num::Approx(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        _ => Ordering::Equal,
    });
    Ok(nums)
}

// ===== statistics, also used by list phrases =====

fn mean_exact(xs: &[Dec]) -> L<Dec> {
    let mut sum = Dec::ZERO;
    for x in xs {
        sum = arith(sum.checked_add(*x))?;
    }
    arith(sum.checked_div(Dec::from_i64(xs.len() as i64)))
}

/// Sample variance (dividing by n − 1).
fn variance_exact(xs: &[Dec]) -> L<Dec> {
    if xs.len() < 2 {
        return Err(format!(
            "A variance needs at least 2 items, but the list has {}.",
            xs.len()
        ));
    }
    let m = mean_exact(xs)?;
    let mut sum = Dec::ZERO;
    for x in xs {
        let d = arith(x.checked_sub(m))?;
        sum = arith(sum.checked_add(arith(d.checked_mul(d))?))?;
    }
    arith(sum.checked_div(Dec::from_i64(xs.len() as i64 - 1)))
}

fn mean_f(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}

fn variance_f(xs: &[f64]) -> L<f64> {
    if xs.len() < 2 {
        return Err(format!(
            "A variance needs at least 2 items, but the list has {}.",
            xs.len()
        ));
    }
    let m = mean_f(xs);
    Ok(xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (xs.len() as f64 - 1.0))
}

fn exacts(items: &[Value]) -> L<Vec<Dec>> {
    items.iter().map(exact).collect()
}

fn floats(items: &[Value]) -> L<Vec<f64>> {
    items
        .iter()
        .map(|v| {
            Ok(match num(v)? {
                Num::Exact(d) => d.to_f64(),
                Num::Approx(x) => x,
            })
        })
        .collect()
}

/// Linear interpolation between sorted items, as spreadsheets' PERCENTILE.INC does.
fn percentile_of(items: &[Value], p: Dec) -> L<Value> {
    if items.is_empty() {
        return Err("A percentile needs at least one item, but the list is empty.".into());
    }
    if p.is_negative() || p.compare(Dec::from_i64(1)) == Ordering::Greater {
        return Err(format!(
            "A percentile must be from 0% to 100%, but this is {}%.",
            p.times_100().to_plain(0)
        ));
    }
    let sorted = sort(items)?;
    let like = &items[0];
    let n = sorted.len() as i64;
    let rank = arith(p.checked_mul(Dec::from_i64(n - 1)))?;
    let lo = rank
        .round(0, Rounding::Down)
        .to_i64()
        .unwrap_or(0)
        .clamp(0, n - 1);
    let hi = (lo + 1).min(n - 1);
    let frac = arith(rank.checked_sub(Dec::from_i64(lo)))?;
    Ok(match (sorted[lo as usize], sorted[hi as usize]) {
        (Num::Exact(a), Num::Exact(b)) => {
            let v = arith(a.checked_add(arith(arith(b.checked_sub(a))?.checked_mul(frac))?))?;
            rewrap(like, v)
        }
        (Num::Approx(a), Num::Approx(b)) => Value::Approx(a + (b - a) * frac.to_f64()),
        _ => return Err(internal()),
    })
}

/// `median of`, `standard deviation of`, `variance of`, `range of`, `quartiles of`.
pub fn list_statistic(word: &str, items: &[Value]) -> L<Value> {
    if items.is_empty() {
        return Err(format!(
            "`{word} of` needs at least one item, but the list is empty."
        ));
    }
    let like = &items[0];
    let approximate = is_approx_list(items);
    match word {
        "median" => percentile_of(items, Dec::parse("0.5").unwrap_or(Dec::ZERO)),
        "quartiles" => {
            let qs = ["0.25", "0.5", "0.75"]
                .iter()
                .map(|q| percentile_of(items, Dec::parse(q).unwrap_or(Dec::ZERO)))
                .collect::<L<Vec<_>>>()?;
            Ok(Value::List(Arc::new(qs)))
        }
        "variance" => {
            if approximate {
                Ok(Value::Approx(variance_f(&floats(items)?)?))
            } else {
                Ok(Value::Decimal(variance_exact(&exacts(items)?)?))
            }
        }
        "standard deviation" => {
            if approximate {
                Ok(Value::Approx(libm::sqrt(variance_f(&floats(items)?)?)))
            } else {
                let v = variance_exact(&exacts(items)?)?;
                Ok(rewrap(like, math(hp::sqrt(v))?))
            }
        }
        "range" => {
            let sorted = sort(items)?;
            match (sorted[0], sorted[sorted.len() - 1]) {
                (Num::Exact(a), Num::Exact(b)) => {
                    let d = arith(b.checked_sub(a))?;
                    Ok(match like {
                        Value::Whole(_) => Value::Whole(d.to_i64().ok_or_else(internal)?),
                        _ => rewrap(like, d),
                    })
                }
                (Num::Approx(a), Num::Approx(b)) => Ok(Value::Approx(b - a)),
                _ => Err(internal()),
            }
        }
        _ => Err(internal()),
    }
}

// ===== dispatch =====

/// Calls function `name` of `module` (empty for the always-available ones).
pub fn call(module: &str, name: &str, args: &[Value]) -> L<Value> {
    match module {
        "" | "maths" => maths(name, args),
        "stats" => stats(name, args),
        "finance" => finance(name, args),
        "text" => crate::text::call(name, args),
        "dates" => crate::calendars::call(name, args),
        "market" => crate::market::call(name, args),
        _ => Err(internal()),
    }
}

/// A function of one real number: exact through `exact`, approximate through `approx`.
fn real1(
    name: &str,
    v: &Value,
    exact: fn(Dec) -> Result<Dec, MathError>,
    approx: fn(f64) -> f64,
) -> L<Value> {
    match num(v)? {
        Num::Exact(d) => Ok(Value::Decimal(math(exact(d))?)),
        Num::Approx(x) => finite(name, approx(x), x),
    }
}

fn maths(name: &str, a: &[Value]) -> L<Value> {
    let first = a.first().ok_or_else(internal)?;
    match name {
        "sqrt" => {
            if let Num::Approx(x) = num(first)?
                && x < 0.0
            {
                return Err(format!(
                    "`sqrt` needs a number of zero or more, but this is {x}."
                ));
            }
            real1(name, first, hp::sqrt, libm::sqrt)
        }
        "exp" => real1(name, first, hp::exp, libm::exp),
        "log" | "ln" => {
            if let Num::Approx(x) = num(first)?
                && x <= 0.0
            {
                return Err(format!(
                    "A logarithm needs a number above zero, but this is {x}."
                ));
            }
            real1(name, first, hp::ln, libm::log)
        }
        "log10" => {
            if let Num::Approx(x) = num(first)?
                && x <= 0.0
            {
                return Err(format!(
                    "A logarithm needs a number above zero, but this is {x}."
                ));
            }
            real1(name, first, hp::log10, libm::log10)
        }
        "log2" => {
            if let Num::Approx(x) = num(first)?
                && x <= 0.0
            {
                return Err(format!(
                    "A logarithm needs a number above zero, but this is {x}."
                ));
            }
            real1(name, first, hp::log2, libm::log2)
        }
        "power" => match (num(first)?, num(&a[1])?) {
            (Num::Exact(x), Num::Exact(y)) => Ok(Value::Decimal(math(hp::power(x, y))?)),
            (x, y) => {
                let (x, y) = (to_f(x), to_f(y));
                finite(name, libm::pow(x, y), x)
            }
        },
        "abs" => Ok(match first {
            Value::Decimal(d) => Value::Decimal(if d.is_negative() { d.negate() } else { *d }),
            Value::Percent(d) => Value::Percent(if d.is_negative() { d.negate() } else { *d }),
            Value::Money(d, c) => {
                Value::Money(if d.is_negative() { d.negate() } else { *d }, c.clone())
            }
            Value::Whole(n) => Value::Whole(
                n.checked_abs()
                    .ok_or_else(|| "This result is too large for a whole number.".to_string())?,
            ),
            Value::Approx(x) => Value::Approx(x.abs()),
            _ => return Err(internal()),
        }),
        "quotient" | "remainder" => {
            let x = whole(first, name)?;
            let y = whole(&a[1], name)?;
            if y == 0 {
                return Err("You can't divide by zero.".into());
            }
            let r = if name == "quotient" {
                x.checked_div(y)
            } else {
                x.checked_rem(y)
            };
            r.map(Value::Whole)
                .ok_or_else(|| "This result is too large for a whole number.".into())
        }
        "sin" => real1(name, first, hp::sin, libm::sin),
        "cos" => real1(name, first, hp::cos, libm::cos),
        "tan" => real1(name, first, hp::tan, libm::tan),
        "asin" => real1(name, first, hp::asin, libm::asin),
        "acos" => real1(name, first, hp::acos, libm::acos),
        "atan" => real1(name, first, hp::atan, libm::atan),
        "sinh" => real1(name, first, hp::sinh, libm::sinh),
        "cosh" => real1(name, first, hp::cosh, libm::cosh),
        "tanh" => real1(name, first, hp::tanh, libm::tanh),
        "asinh" => real1(name, first, hp::asinh, libm::asinh),
        "acosh" => real1(name, first, hp::acosh, libm::acosh),
        "atanh" => real1(name, first, hp::atanh, libm::atanh),
        "degrees" => real1(name, first, hp::degrees, |x| {
            x * 180.0 / std::f64::consts::PI
        }),
        "radians" => real1(name, first, hp::radians, |x| {
            x * std::f64::consts::PI / 180.0
        }),
        "cbrt" => real1(name, first, hp::cbrt, libm::cbrt),
        "erf" => real1(name, first, hp::erf, libm::erf),
        "erfc" => real1(name, first, hp::erfc, libm::erfc),
        "normal_cdf" => real1(name, first, hp::normal_cdf, approx::normal_cdf),
        "normal_pdf" => real1(name, first, hp::normal_pdf, approx::normal_pdf),
        "inverse_normal_cdf" => {
            if let Num::Approx(p) = num(first)?
                && !(p > 0.0 && p < 1.0)
            {
                return Err(format!(
                    "`inverse_normal_cdf` needs a probability between 0 and 1, but this is {p}."
                ));
            }
            real1(
                name,
                first,
                hp::inverse_normal_cdf,
                approx::inverse_normal_cdf,
            )
        }
        "atan2" => match (num(first)?, num(&a[1])?) {
            (Num::Exact(y), Num::Exact(x)) => Ok(Value::Decimal(math(hp::atan2(y, x))?)),
            (y, x) => Ok(Value::Approx(libm::atan2(to_f(y), to_f(x)))),
        },
        "root" => {
            let n = whole(&a[1], name)?;
            match num(first)? {
                Num::Exact(x) => Ok(Value::Decimal(math(hp::root(x, n))?)),
                Num::Approx(x) => {
                    if n < 1 || (x < 0.0 && n % 2 == 0) {
                        return Err(format!("`root` has no answer for root {n} of {x}."));
                    }
                    let r = libm::pow(x.abs(), 1.0 / n as f64);
                    Ok(Value::Approx(if x < 0.0 { -r } else { r }))
                }
            }
        }
        "factorial" => Ok(Value::Decimal(math(hp::factorial(whole(first, name)?))?)),
        "choose" => Ok(Value::Whole(math(hp::choose(
            whole(first, name)?,
            whole(&a[1], name)?,
        ))?)),
        "gcd" | "lcm" => {
            use num_integer::Integer;
            let x = whole(first, name)?;
            let y = whole(&a[1], name)?;
            let r = if name == "gcd" {
                Some(x.gcd(&y))
            } else if x == 0 || y == 0 {
                Some(0)
            } else {
                (x / x.gcd(&y)).checked_mul(y).map(i64::abs)
            };
            r.map(Value::Whole)
                .ok_or_else(|| "This result is too large for a whole number.".into())
        }
        "floor" | "ceiling" | "truncate" => match first {
            Value::Whole(n) => Ok(Value::Whole(*n)),
            Value::Approx(x) => Ok(Value::Approx(match name {
                "floor" => libm::floor(*x),
                "ceiling" => libm::ceil(*x),
                _ => libm::trunc(*x),
            })),
            Value::Decimal(d) => {
                let mode = match (name, d.is_negative()) {
                    ("floor", true) | ("ceiling", false) => Rounding::Up,
                    _ => Rounding::Down,
                };
                Ok(Value::Decimal(d.round(0, mode)))
            }
            _ => Err(internal()),
        },
        "sign" => Ok(Value::Whole(match num(first)? {
            Num::Exact(d) if d.is_zero() => 0,
            Num::Exact(d) if d.is_negative() => -1,
            Num::Exact(_) => 1,
            Num::Approx(x) => {
                if x < 0.0 {
                    -1
                } else if x > 0.0 {
                    1
                } else {
                    0
                }
            }
        })),
        "math_gamma" => {
            let x = to_f(num(first)?);
            if x <= 0.0 && x.fract() == 0.0 {
                return Err(format!("`math_gamma` has no answer for {x}."));
            }
            finite(name, libm::tgamma(x), x)
        }
        "beta" => {
            let (x, y) = (to_f(num(first)?), to_f(num(&a[1])?));
            if x <= 0.0 || y <= 0.0 {
                return Err(format!(
                    "`beta` needs numbers above zero, but this is beta({x}, {y})."
                ));
            }
            finite(name, approx::beta(x, y), x)
        }
        _ => Err(internal()),
    }
}

fn to_f(n: Num) -> f64 {
    match n {
        Num::Exact(d) => d.to_f64(),
        Num::Approx(x) => x,
    }
}

fn stats(name: &str, a: &[Value]) -> L<Value> {
    match name {
        "normal_cdf" | "normal_pdf" | "inverse_normal_cdf" => maths(name, a),
        "percentile" => percentile_of(list(&a[0])?, exact(&a[1])?),
        "zscore" => {
            let items = list(&a[1])?;
            let x = num(&a[0])?;
            if is_approx_list(items) || matches!(x, Num::Approx(_)) {
                let xs = floats(items)?;
                let sd = libm::sqrt(variance_f(&xs)?);
                if sd == 0.0 {
                    return Err("`zscore` needs a list whose items aren't all the same.".into());
                }
                return Ok(Value::Approx((to_f(x) - mean_f(&xs)) / sd));
            }
            let xs = exacts(items)?;
            let sd = math(hp::sqrt(variance_exact(&xs)?))?;
            if sd.is_zero() {
                return Err("`zscore` needs a list whose items aren't all the same.".into());
            }
            let x = exact(&a[0])?;
            Ok(Value::Decimal(arith(
                arith(x.checked_sub(mean_exact(&xs)?))?.checked_div(sd),
            )?))
        }
        "correlation" | "covariance" | "regression" => {
            let (xs, ys) = (list(&a[0])?, list(&a[1])?);
            if xs.len() != ys.len() {
                return Err(format!(
                    "`{name}` needs two lists of the same length, but these have {} and {} items.",
                    xs.len(),
                    ys.len()
                ));
            }
            if xs.len() < 2 {
                return Err(format!("`{name}` needs at least 2 pairs of values."));
            }
            if is_approx_list(xs) || is_approx_list(ys) {
                let (xs, ys) = (floats(xs)?, floats(ys)?);
                let (mx, my) = (mean_f(&xs), mean_f(&ys));
                let n1 = xs.len() as f64 - 1.0;
                let cov = xs
                    .iter()
                    .zip(&ys)
                    .map(|(x, y)| (x - mx) * (y - my))
                    .sum::<f64>()
                    / n1;
                let (vx, vy) = (variance_f(&xs)?, variance_f(&ys)?);
                return match name {
                    "covariance" => Ok(Value::Approx(cov)),
                    "correlation" => {
                        if vx == 0.0 || vy == 0.0 {
                            return Err(
                                "`correlation` needs lists whose items aren't all the same.".into(),
                            );
                        }
                        Ok(Value::Approx(cov / libm::sqrt(vx * vy)))
                    }
                    _ => {
                        if vx == 0.0 {
                            return Err(
                                "`regression` needs x values that aren't all the same.".into()
                            );
                        }
                        let slope = cov / vx;
                        let r2 = if vy == 0.0 {
                            1.0
                        } else {
                            cov * cov / (vx * vy)
                        };
                        regression(
                            Dec::from_f64(my - slope * mx).ok_or_else(internal)?,
                            Dec::from_f64(slope).ok_or_else(internal)?,
                            Dec::from_f64(r2).ok_or_else(internal)?,
                        )
                    }
                };
            }
            let (xs, ys) = (exacts(xs)?, exacts(ys)?);
            let (mx, my) = (mean_exact(&xs)?, mean_exact(&ys)?);
            let mut sum = Dec::ZERO;
            for (x, y) in xs.iter().zip(&ys) {
                let p = arith(arith(x.checked_sub(mx))?.checked_mul(arith(y.checked_sub(my))?))?;
                sum = arith(sum.checked_add(p))?;
            }
            let cov = arith(sum.checked_div(Dec::from_i64(xs.len() as i64 - 1)))?;
            let (vx, vy) = (variance_exact(&xs)?, variance_exact(&ys)?);
            match name {
                "covariance" => Ok(Value::Decimal(cov)),
                "correlation" => {
                    if vx.is_zero() || vy.is_zero() {
                        return Err(
                            "`correlation` needs lists whose items aren't all the same.".into()
                        );
                    }
                    let denominator = math(hp::sqrt(arith(vx.checked_mul(vy))?))?;
                    Ok(Value::Decimal(arith(cov.checked_div(denominator))?))
                }
                _ => {
                    if vx.is_zero() {
                        return Err("`regression` needs x values that aren't all the same.".into());
                    }
                    let slope = arith(cov.checked_div(vx))?;
                    let intercept = arith(my.checked_sub(arith(slope.checked_mul(mx))?))?;
                    let r2 = if vy.is_zero() {
                        Dec::from_i64(1)
                    } else {
                        arith(arith(cov.checked_mul(cov))?.checked_div(arith(vx.checked_mul(vy))?))?
                    };
                    regression(intercept, slope, r2)
                }
            }
        }
        "t_cdf" | "chi_square_cdf" => {
            let x = to_f(num(&a[0])?);
            let dof = to_f(num(&a[1])?);
            if dof <= 0.0 {
                return Err(format!(
                    "`{name}` needs degrees of freedom above zero, but this is {dof}."
                ));
            }
            let r = if name == "t_cdf" {
                approx::t_cdf(x, dof)
            } else {
                approx::chi_square_cdf(x, dof)
            };
            finite(name, r, x)
        }
        _ => Err(internal()),
    }
}

fn regression(intercept: Dec, slope: Dec, r2: Dec) -> L<Value> {
    Ok(Value::Record(Arc::new(Record {
        name: Arc::from(tagged("Regression", "stats").as_str()),
        fields: vec![
            (Arc::from("intercept"), Value::Decimal(intercept)),
            (Arc::from("slope"), Value::Decimal(slope)),
            (Arc::from("r_squared"), Value::Decimal(r2)),
        ],
    })))
}

// ===== finance =====

fn money(v: &Value) -> L<(Dec, Arc<str>)> {
    match v {
        Value::Money(d, c) => Ok((*d, c.clone())),
        _ => Err(internal()),
    }
}

fn one() -> Dec {
    Dec::from_i64(1)
}

/// (1 + r)^n for any n.
fn growth(r: Dec, n: Dec) -> L<Dec> {
    math(hp::power(arith(one().checked_add(r))?, n))
}

fn d(x: i64) -> Dec {
    Dec::from_i64(x)
}

fn checked_count(v: &Value, what: &str) -> L<i64> {
    let n = whole(v, what)?;
    if n < 1 {
        return Err(format!(
            "`{what}` needs at least 1 period, but this is {n}."
        ));
    }
    Ok(n)
}

/// Net present value of `flows`, the first at time 0, at a rate per period.
fn npv_exact(r: Dec, flows: &[Dec]) -> L<Dec> {
    let base = arith(one().checked_add(r))?;
    if base.is_zero() {
        return Err("A rate of -100% makes every later amount worth nothing.".into());
    }
    let mut sum = Dec::ZERO;
    let mut factor = one();
    for f in flows {
        sum = arith(sum.checked_add(arith(f.checked_div(factor))?))?;
        factor = arith(factor.checked_mul(base))?;
    }
    Ok(sum)
}

fn npv_f(r: f64, flows: &[f64], times: &[f64]) -> f64 {
    flows
        .iter()
        .zip(times)
        .map(|(f, t)| f / libm::pow(1.0 + r, *t))
        .sum()
}

/// Finds the rate that makes `value(rate)` zero: a scan for a change of sign near zero,
/// bisection in `f64`, then Newton's method with exact decimals.
fn solve_rate(
    f: &dyn Fn(f64) -> f64,
    exact: &dyn Fn(Dec) -> L<Dec>,
    low: f64,
    high: f64,
) -> L<Option<Dec>> {
    // Points spread out from zero in both directions.
    let mut points = vec![0.0];
    let mut step = 0.001;
    while step < high {
        points.push(step);
        step *= 1.25;
    }
    points.push(high);
    let mut neg = -0.001;
    while neg > low {
        points.push(neg);
        neg *= 1.25;
    }
    points.push(low);
    points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    // The bracket closest to zero.
    let mut best: Option<(f64, f64)> = None;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (fa, fb) = (f(a), f(b));
        if fa.is_finite() && fb.is_finite() && (fa == 0.0 || fa.signum() != fb.signum()) {
            let distance = a.abs().min(b.abs());
            if best.is_none_or(|(x, y)| distance < x.abs().min(y.abs())) {
                best = Some((a, b));
            }
        }
    }
    let Some((mut a, mut b)) = best else {
        return Ok(None);
    };
    for _ in 0..200 {
        let m = 0.5 * (a + b);
        if f(a).signum() == f(m).signum() {
            a = m;
        } else {
            b = m;
        }
    }
    let mut r = Dec::from_f64(0.5 * (a + b)).ok_or_else(internal)?;
    // Newton with a numerical derivative, in exact decimals.
    let h = Dec::parse("0.000000000001").ok_or_else(internal)?;
    for _ in 0..6 {
        let v = exact(r)?;
        let v2 = exact(arith(r.checked_add(h))?)?;
        let slope = arith(arith(v2.checked_sub(v))?.checked_div(h))?;
        if slope.is_zero() {
            break;
        }
        let step = arith(v.checked_div(slope))?;
        r = arith(r.checked_sub(step))?;
    }
    // Keep 20 significant figures of the rate: more than any finance figure needs, and
    // free of the noise below the solver's tolerance.
    Ok(Some(r.round(22, Rounding::HalfEven)))
}

struct BlackScholes {
    call: bool,
    s: Dec,
    k: Dec,
    r: Dec,
    sigma: Dec,
    t: Dec,
    d1: Dec,
    d2: Dec,
    discount: Dec,
    root_t: Dec,
}

fn black_scholes(a: &[Value]) -> L<(BlackScholes, Arc<str>)> {
    let call = match &a[0] {
        Value::Choice(o) => doll_syntax::display_name(o) == "call",
        _ => return Err(internal()),
    };
    let (s, cur) = money(&a[1])?;
    let (k, _) = money(&a[2])?;
    let r = exact(&a[3])?;
    let sigma = exact(&a[4])?;
    let t = exact(&a[5])?;
    for (v, what) in [
        (s, "spot price"),
        (k, "strike price"),
        (sigma, "volatility"),
        (t, "time in years"),
    ] {
        if v.is_negative() || v.is_zero() {
            return Err(format!(
                "The {what} must be above zero, but it is {}.",
                v.to_plain(0)
            ));
        }
    }
    let root_t = math(hp::sqrt(t))?;
    let sig_root_t = arith(sigma.checked_mul(root_t))?;
    let half_var = arith(arith(sigma.checked_mul(sigma))?.checked_div(d(2)))?;
    let ln_sk = math(hp::ln(arith(s.checked_div(k))?))?;
    let d1 = arith(
        arith(ln_sk.checked_add(arith(arith(r.checked_add(half_var))?.checked_mul(t))?))?
            .checked_div(sig_root_t),
    )?;
    let d2 = arith(d1.checked_sub(sig_root_t))?;
    let discount = math(hp::exp(arith(r.checked_mul(t))?.negate()))?;
    Ok((
        BlackScholes {
            call,
            s,
            k,
            r,
            sigma,
            t,
            d1,
            d2,
            discount,
            root_t,
        },
        cur,
    ))
}

fn bs_price(b: &BlackScholes) -> L<Dec> {
    let n = |x: Dec| math(hp::normal_cdf(x));
    let kd = arith(b.k.checked_mul(b.discount))?;
    if b.call {
        arith(arith(b.s.checked_mul(n(b.d1)?))?.checked_sub(arith(kd.checked_mul(n(b.d2)?))?))
    } else {
        arith(
            arith(kd.checked_mul(n(b.d2.negate())?))?
                .checked_sub(arith(b.s.checked_mul(n(b.d1.negate())?))?),
        )
    }
}

fn bs_price_f(call: bool, s: f64, k: f64, r: f64, sigma: f64, t: f64) -> f64 {
    let rt = t.sqrt();
    let d1 = ((s / k).ln() + (r + sigma * sigma / 2.0) * t) / (sigma * rt);
    let d2 = d1 - sigma * rt;
    let disc = (-r * t).exp();
    if call {
        s * approx::normal_cdf(d1) - k * disc * approx::normal_cdf(d2)
    } else {
        k * disc * approx::normal_cdf(-d2) - s * approx::normal_cdf(-d1)
    }
}

fn installment(
    n: i64,
    payment: Dec,
    interest: Dec,
    principal: Dec,
    balance: Dec,
    c: &Arc<str>,
) -> Value {
    let m = |d: Dec| Value::Money(d, c.clone());
    Value::Record(Arc::new(Record {
        name: Arc::from(tagged("Installment", "finance").as_str()),
        fields: vec![
            (Arc::from("number"), Value::Whole(n)),
            (Arc::from("payment"), m(payment)),
            (Arc::from("interest"), m(interest)),
            (Arc::from("principal"), m(principal)),
            (Arc::from("balance"), m(balance)),
        ],
    }))
}

/// The bond's cash flows per period: coupon each period, and the face value at the end.
fn bond_flows(
    face: &Value,
    coupon_rate: &Value,
    years: &Value,
    frequency: &Value,
) -> L<(Dec, Dec, i64, i64, Arc<str>)> {
    let (face, cur) = money(face)?;
    let coupon_rate = exact(coupon_rate)?;
    let years = checked_count(years, "years")?;
    let frequency = checked_count(frequency, "frequency")?;
    let coupon = arith(arith(face.checked_mul(coupon_rate))?.checked_div(d(frequency)))?;
    let periods = years.checked_mul(frequency).ok_or_else(internal)?;
    Ok((face, coupon, periods, frequency, cur))
}

fn bond_price_exact(face: Dec, coupon: Dec, n: i64, per: Dec) -> L<Dec> {
    let base = arith(one().checked_add(per))?;
    let mut price = Dec::ZERO;
    let mut factor = one();
    for t in 1..=n {
        factor = arith(factor.checked_mul(base))?;
        let mut flow = coupon;
        if t == n {
            flow = arith(flow.checked_add(face))?;
        }
        price = arith(price.checked_add(arith(flow.checked_div(factor))?))?;
    }
    Ok(price)
}

fn finance(name: &str, a: &[Value]) -> L<Value> {
    match name {
        "pmt" | "pv" | "fv" => {
            let r = exact(&a[0])?;
            let n = checked_count(&a[1], "periods")?;
            let (amount, c) = money(&a[2])?;
            let v = if r.is_zero() {
                match name {
                    "pmt" => arith(amount.checked_div(d(n)))?,
                    _ => arith(amount.checked_mul(d(n)))?,
                }
            } else {
                let g = arith(arith(one().checked_add(r))?.pow(n))?;
                match name {
                    // payment = amount · r / (1 − (1 + r)^−n)
                    "pmt" => {
                        let ginv = arith(one().checked_div(g))?;
                        arith(
                            arith(amount.checked_mul(r))?
                                .checked_div(arith(one().checked_sub(ginv))?),
                        )?
                    }
                    "pv" => {
                        let ginv = arith(one().checked_div(g))?;
                        arith(
                            arith(amount.checked_mul(arith(one().checked_sub(ginv))?))?
                                .checked_div(r),
                        )?
                    }
                    _ => arith(
                        arith(amount.checked_mul(arith(g.checked_sub(one()))?))?.checked_div(r),
                    )?,
                }
            };
            Ok(Value::Money(v, c))
        }
        "compound" => {
            let (amount, c) = money(&a[0])?;
            let r = exact(&a[1])?;
            let n = exact(&a[2])?;
            Ok(Value::Money(arith(amount.checked_mul(growth(r, n)?))?, c))
        }
        "npv" => {
            let r = exact(&a[0])?;
            let flows = list(&a[1])?;
            let c = match flows.first() {
                Some(Value::Money(_, c)) => c.clone(),
                _ => return Err("`npv` needs at least one cash flow.".into()),
            };
            Ok(Value::Money(npv_exact(r, &exacts(flows)?)?, c))
        }
        "irr" | "xirr" => {
            let flows = exacts(list(&a[0])?)?;
            let times: Vec<Dec> = if name == "xirr" {
                year_fractions(list(&a[1])?, flows.len())?
            } else {
                (0..flows.len() as i64).map(d).collect()
            };
            if !flows.iter().any(|f| f.is_negative())
                || !flows.iter().any(|f| !f.is_negative() && !f.is_zero())
            {
                return Ok(Value::Failed(Arc::from(
                    "the cash flows need both money paid and money received to have a rate of return",
                )));
            }
            let ff: Vec<f64> = flows.iter().map(|f| f.to_f64()).collect();
            let tf: Vec<f64> = times.iter().map(|t| t.to_f64()).collect();
            let exact_npv = |r: Dec| -> L<Dec> {
                let mut sum = Dec::ZERO;
                for (f, t) in flows.iter().zip(&times) {
                    sum = arith(sum.checked_add(arith(f.checked_div(growth(r, *t)?))?))?;
                }
                Ok(sum)
            };
            match solve_rate(&|r| npv_f(r, &ff, &tf), &exact_npv, -0.999, 100.0)? {
                Some(r) => Ok(Value::Percent(r)),
                None => Ok(Value::Failed(Arc::from(
                    "no rate between -99.9% and 10000% makes the net present value zero",
                ))),
            }
        }
        "xnpv" => {
            let r = exact(&a[0])?;
            let items = list(&a[1])?;
            let flows = exacts(items)?;
            let c = match items.first() {
                Some(Value::Money(_, c)) => c.clone(),
                _ => return Err("`xnpv` needs at least one cash flow.".into()),
            };
            let times = year_fractions(list(&a[2])?, flows.len())?;
            let mut sum = Dec::ZERO;
            for (f, t) in flows.iter().zip(&times) {
                sum = arith(sum.checked_add(arith(f.checked_div(growth(r, *t)?))?))?;
            }
            Ok(Value::Money(sum, c))
        }
        "amortisation" => {
            let (amount, c) = money(&a[0])?;
            let r = exact(&a[1])?;
            let n = checked_count(&a[2], "periods")?;
            let places = minor_units(&c);
            let payment = match finance("pmt", &[a[1].clone(), Value::Whole(n), a[0].clone()])? {
                Value::Money(p, _) => p.round(places, Rounding::HalfEven),
                _ => return Err(internal()),
            };
            let mut balance = amount;
            let mut rows = Vec::with_capacity(n as usize);
            for i in 1..=n {
                let interest = arith(balance.checked_mul(r))?.round(places, Rounding::HalfEven);
                let mut principal = arith(payment.checked_sub(interest))?;
                if i == n {
                    // The last payment clears what is left, so no cent is lost.
                    principal = balance;
                }
                let paid = arith(interest.checked_add(principal))?;
                balance = arith(balance.checked_sub(principal))?;
                rows.push(installment(i, paid, interest, principal, balance, &c));
            }
            Ok(Value::List(Arc::new(rows)))
        }
        "bond_price" | "duration" | "convexity" => {
            let (face, coupon, n, frequency, c) = bond_flows(&a[0], &a[1], &a[3], &a[4])?;
            let per = arith(exact(&a[2])?.checked_div(d(frequency)))?;
            let price = bond_price_exact(face, coupon, n, per)?;
            if name == "bond_price" {
                return Ok(Value::Money(price, c));
            }
            let base = arith(one().checked_add(per))?;
            let mut sum = Dec::ZERO;
            let mut factor = one();
            for t in 1..=n {
                factor = arith(factor.checked_mul(base))?;
                let mut flow = coupon;
                if t == n {
                    flow = arith(flow.checked_add(face))?;
                }
                let weight = if name == "duration" {
                    d(t)
                } else {
                    arith(d(t).checked_mul(d(t + 1)))?
                };
                sum = arith(
                    sum.checked_add(arith(arith(flow.checked_mul(weight))?.checked_div(factor))?),
                )?;
            }
            let v = if name == "duration" {
                arith(arith(sum.checked_div(price))?.checked_div(d(frequency)))?
            } else {
                let base2 = arith(base.checked_mul(base))?;
                arith(
                    arith(arith(sum.checked_div(base2))?.checked_div(price))?
                        .checked_div(d(frequency * frequency)),
                )?
            };
            Ok(Value::Decimal(v))
        }
        "bond_yield" => {
            let (price, _) = money(&a[0])?;
            let (face, coupon, n, frequency, _) = bond_flows(&a[1], &a[2], &a[3], &a[4])?;
            let (pf, ff, cf) = (price.to_f64(), face.to_f64(), coupon.to_f64());
            let fq = frequency as f64;
            let f = |y: f64| {
                let per = y / fq;
                let mut p = 0.0;
                for t in 1..=n {
                    let mut flow = cf;
                    if t == n {
                        flow += ff;
                    }
                    p += flow / libm::pow(1.0 + per, t as f64);
                }
                p - pf
            };
            let exact_f = |y: Dec| -> L<Dec> {
                let per = arith(y.checked_div(d(frequency)))?;
                arith(bond_price_exact(face, coupon, n, per)?.checked_sub(price))
            };
            match solve_rate(&f, &exact_f, -0.99 * fq, 100.0)? {
                Some(y) => Ok(Value::Percent(y)),
                None => Ok(Value::Failed(Arc::from("no yield gives that price"))),
            }
        }
        "accrued_interest" => {
            let (face, c) = money(&a[0])?;
            let rate = exact(&a[1])?;
            let (Value::Date(last), Value::Date(settle)) = (&a[2], &a[3]) else {
                return Err(internal());
            };
            let days = settle - last;
            if days < 0 {
                return Err("The settlement date must be on or after the last coupon date.".into());
            }
            let v = arith(
                arith(arith(face.checked_mul(rate))?.checked_mul(d(days)))?.checked_div(d(365)),
            )?;
            Ok(Value::Money(v, c))
        }
        "black_scholes" | "delta" | "finance_gamma" | "vega" | "theta" | "rho" => {
            let (b, c) = black_scholes(a)?;
            let n = |x: Dec| math(hp::normal_cdf(x));
            let pdf = math(hp::normal_pdf(b.d1))?;
            let hundred = d(100);
            Ok(match name {
                "black_scholes" => Value::Money(bs_price(&b)?, c),
                "delta" => Value::Decimal(if b.call {
                    n(b.d1)?
                } else {
                    arith(n(b.d1)?.checked_sub(one()))?
                }),
                "finance_gamma" => Value::Decimal(arith(pdf.checked_div(arith(
                    arith(b.s.checked_mul(b.sigma))?.checked_mul(b.root_t),
                )?))?),
                // Per percentage point of volatility.
                "vega" => Value::Money(
                    arith(
                        arith(arith(b.s.checked_mul(pdf))?.checked_mul(b.root_t))?
                            .checked_div(hundred),
                    )?,
                    c,
                ),
                // Per calendar day.
                "theta" => {
                    let decay = arith(
                        arith(arith(b.s.checked_mul(pdf))?.checked_mul(b.sigma))?
                            .checked_div(arith(b.root_t.checked_mul(d(2)))?),
                    )?
                    .negate();
                    let carry = arith(arith(b.r.checked_mul(b.k))?.checked_mul(b.discount))?;
                    let v = if b.call {
                        arith(decay.checked_sub(arith(carry.checked_mul(n(b.d2)?))?))?
                    } else {
                        arith(decay.checked_add(arith(carry.checked_mul(n(b.d2.negate())?))?))?
                    };
                    Value::Money(arith(v.checked_div(d(365)))?, c)
                }
                // Per percentage point of the rate.
                _ => {
                    let base = arith(arith(b.k.checked_mul(b.t))?.checked_mul(b.discount))?;
                    let v = if b.call {
                        arith(base.checked_mul(n(b.d2)?))?
                    } else {
                        arith(base.checked_mul(n(b.d2.negate())?))?.negate()
                    };
                    Value::Money(arith(v.checked_div(hundred))?, c)
                }
            })
        }
        "implied_volatility" => {
            let call = match &a[0] {
                Value::Choice(o) => doll_syntax::display_name(o) == "call",
                _ => return Err(internal()),
            };
            let (price, _) = money(&a[1])?;
            let (s, cur) = money(&a[2])?;
            let (k, _) = money(&a[3])?;
            let r = exact(&a[4])?;
            let t = exact(&a[5])?;
            let (pf, sf, kf, rf, tf) = (
                price.to_f64(),
                s.to_f64(),
                k.to_f64(),
                r.to_f64(),
                t.to_f64(),
            );
            let f = |v: f64| bs_price_f(call, sf, kf, rf, v, tf) - pf;
            let exact_f = |v: Dec| -> L<Dec> {
                if !v.is_negative() && !v.is_zero() {
                    let args = [
                        a[0].clone(),
                        Value::Money(s, cur.clone()),
                        Value::Money(k, cur.clone()),
                        Value::Percent(r),
                        Value::Percent(v),
                        Value::Decimal(t),
                    ];
                    let (b, _) = black_scholes(&args)?;
                    arith(bs_price(&b)?.checked_sub(price))
                } else {
                    Ok(Dec::ZERO)
                }
            };
            match solve_rate(&f, &exact_f, 0.000_001, 10.0)? {
                Some(v) if !v.is_negative() && !v.is_zero() => Ok(Value::Percent(v)),
                _ => Ok(Value::Failed(Arc::from(
                    "no volatility gives that option price",
                ))),
            }
        }
        "returns" => {
            let prices = exacts(list(&a[0])?)?;
            let mut out = Vec::new();
            for w in prices.windows(2) {
                if w[0].is_zero() {
                    return Err("A return can't be worked out from a price of zero.".into());
                }
                out.push(Value::Percent(arith(
                    arith(w[1].checked_div(w[0]))?.checked_sub(one()),
                )?));
            }
            Ok(Value::List(Arc::new(out)))
        }
        "volatility" => {
            let rs = exacts(list(&a[0])?)?;
            Ok(Value::Percent(math(hp::sqrt(variance_exact(&rs)?))?))
        }
        "drawdown" => {
            let prices = exacts(list(&a[0])?)?;
            let mut peak: Option<Dec> = None;
            let mut worst = Dec::ZERO;
            for p in prices {
                if peak.is_none_or(|k| p.compare(k) == Ordering::Greater) {
                    peak = Some(p);
                }
                if let Some(k) = peak
                    && !k.is_zero()
                {
                    let fall = arith(arith(k.checked_sub(p))?.checked_div(k))?;
                    if fall.compare(worst) == Ordering::Greater {
                        worst = fall;
                    }
                }
            }
            Ok(Value::Percent(worst))
        }
        "sharpe" => {
            let rs = exacts(list(&a[0])?)?;
            let rf = exact(&a[1])?;
            let sd = math(hp::sqrt(variance_exact(&rs)?))?;
            if sd.is_zero() {
                return Err("`sharpe` needs returns that aren't all the same.".into());
            }
            Ok(Value::Decimal(arith(
                arith(mean_exact(&rs)?.checked_sub(rf))?.checked_div(sd),
            )?))
        }
        "value_at_risk" => {
            let confidence = exact(&a[1])?;
            if confidence.is_negative()
                || confidence.is_zero()
                || confidence.compare(one()) != Ordering::Less
            {
                return Err(format!(
                    "The confidence must be between 0% and 100%, but it is {}%.",
                    confidence.times_100().to_plain(0)
                ));
            }
            let tail = arith(one().checked_sub(confidence))?;
            match percentile_of(list(&a[0])?, tail)? {
                Value::Percent(p) if p.is_negative() => Ok(Value::Percent(p.negate())),
                Value::Percent(_) => Ok(Value::Percent(Dec::ZERO)),
                _ => Err(internal()),
            }
        }
        _ => Err(internal()),
    }
}

/// Years from the first date to each date, counting 365 days to a year.
fn year_fractions(dates_list: &[Value], n: usize) -> L<Vec<Dec>> {
    if dates_list.len() != n {
        return Err(format!(
            "Every cash flow needs a date, but there are {n} cash flows and {} dates.",
            dates_list.len()
        ));
    }
    let days: Vec<i64> = dates_list
        .iter()
        .map(|v| match v {
            Value::Date(d) => Ok(*d),
            _ => Err(internal()),
        })
        .collect::<L<_>>()?;
    let first = *days.first().ok_or("There are no cash flows.")?;
    days.iter()
        .map(|day| arith(d(day - first).checked_div(d(365))))
        .collect()
}
