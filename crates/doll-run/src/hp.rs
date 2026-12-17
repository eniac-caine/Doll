//! High-precision maths for `decimal` values.
//!
//! Functions whose results have endless digits, such as `sqrt`, `exp`, `ln`, `sin` or
//! `erf`, are worked out in fixed point with far more digits than a `decimal` keeps
//! (at least 110), then rounded to 34 significant digits with banker's rounding. The
//! working precision grows when an input or result is very large or very small, so the
//! 34 digits that are kept are right.

use crate::decimal::{ArithError, Dec};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

/// Why a function has no answer for its input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathError {
    /// The input is outside the function's domain, such as `sqrt(-1)`.
    Domain(String),
    /// The result is too large for a `decimal`.
    Overflow,
}

impl From<ArithError> for MathError {
    fn from(e: ArithError) -> MathError {
        match e {
            ArithError::Inexact => MathError::Domain(crate::decimal::INEXACT.into()),
            _ => MathError::Overflow,
        }
    }
}

type M<T> = Result<T, MathError>;

/// Digits kept beyond the 34 of a `decimal`, as a safety margin.
const BASE_PRECISION: u32 = 110;

/// A fixed-point number: `v / 10^p`.
#[derive(Debug, Clone)]
struct Fx {
    v: BigInt,
    p: u32,
}

fn ten(p: u32) -> BigInt {
    BigInt::from(10u32).pow(p)
}

impl Fx {
    fn int(n: i64, p: u32) -> Fx {
        Fx {
            v: BigInt::from(n) * ten(p),
            p,
        }
    }

    /// Reads a `decimal` exactly, or as closely as `p` places allow.
    fn from_dec(d: Dec, p: u32) -> Fx {
        let text = d.to_plain(0);
        let (neg, body) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.as_str()),
        };
        let (int, frac) = body.split_once('.').unwrap_or((body, ""));
        let mut digits = String::with_capacity(int.len() + p as usize);
        digits.push_str(int);
        if frac.len() >= p as usize {
            digits.push_str(&frac[..p as usize]);
        } else {
            digits.push_str(frac);
            digits.push_str(&"0".repeat(p as usize - frac.len()));
        }
        let mut v: BigInt = digits.parse().unwrap_or_default();
        if neg {
            v = -v;
        }
        Fx { v, p }
    }

    /// Rounds to a `decimal`.
    fn to_dec(&self) -> M<Dec> {
        let neg = self.v.is_negative();
        let mut digits = self.v.abs().to_string();
        let p = self.p as usize;
        if digits.len() <= p {
            digits = format!("{}{digits}", "0".repeat(p + 1 - digits.len()));
        }
        let (int, frac) = digits.split_at(digits.len() - p);
        let text = format!("{}{int}.{frac}", if neg { "-" } else { "" });
        let text = text.trim_end_matches('0').trim_end_matches('.');
        Dec::parse(text).ok_or(MathError::Overflow)
    }

    fn is_zero(&self) -> bool {
        self.v.is_zero()
    }

    fn is_negative(&self) -> bool {
        self.v.is_negative()
    }

    fn neg(&self) -> Fx {
        Fx {
            v: -&self.v,
            p: self.p,
        }
    }

    fn abs(&self) -> Fx {
        Fx {
            v: self.v.abs(),
            p: self.p,
        }
    }

    fn add(&self, o: &Fx) -> Fx {
        Fx {
            v: &self.v + &o.v,
            p: self.p,
        }
    }

    fn sub(&self, o: &Fx) -> Fx {
        Fx {
            v: &self.v - &o.v,
            p: self.p,
        }
    }

    fn mul(&self, o: &Fx) -> Fx {
        Fx {
            v: (&self.v * &o.v) / ten(self.p),
            p: self.p,
        }
    }

    fn div(&self, o: &Fx) -> Fx {
        Fx {
            v: (&self.v * ten(self.p)) / &o.v,
            p: self.p,
        }
    }

    fn div_int(&self, n: i64) -> Fx {
        Fx {
            v: &self.v / n,
            p: self.p,
        }
    }

    fn mul_int(&self, n: i64) -> Fx {
        Fx {
            v: &self.v * n,
            p: self.p,
        }
    }

    /// Compares with a whole number.
    fn cmp_int(&self, n: i64) -> std::cmp::Ordering {
        self.v.cmp(&(BigInt::from(n) * ten(self.p)))
    }

    /// The value as an `f64`, for estimates.
    fn to_f64(&self) -> f64 {
        let text = self.to_dec().map(|d| d.to_f64()).unwrap_or(f64::NAN);
        if text.is_nan() {
            if self.is_negative() {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }
        } else {
            text
        }
    }

    /// Changes the number of places.
    fn with_places(&self, p: u32) -> Fx {
        let v = if p >= self.p {
            &self.v * ten(p - self.p)
        } else {
            &self.v / ten(self.p - p)
        };
        Fx { v, p }
    }
}

/// The working precision for an input: enough places to hold its smallest digit, and
/// at least `BASE_PRECISION`.
fn precision_for(d: Dec) -> u32 {
    let text = d.to_plain(0);
    let places = text.split_once('.').map_or(0, |(_, f)| f.len() as u32);
    BASE_PRECISION.max(places + 50)
}

// ===== constants =====

/// `atan(1/n)` for a whole `n > 1`.
fn atan_inverse(n: i64, p: u32) -> Fx {
    let x = Fx::int(1, p).div_int(n);
    let x2 = x.mul(&x);
    let mut term = x.clone();
    let mut sum = x;
    let mut k = 1i64;
    loop {
        term = term.mul(&x2).neg();
        let t = term.div_int(2 * k + 1);
        if t.is_zero() {
            break;
        }
        sum = sum.add(&t);
        k += 1;
    }
    sum
}

/// π, by Machin's formula.
fn pi(p: u32) -> Fx {
    let q = p + 10;
    let v = atan_inverse(5, q)
        .mul_int(16)
        .sub(&atan_inverse(239, q).mul_int(4));
    v.with_places(p)
}

fn ln2(p: u32) -> Fx {
    // ln 2 = 2 atanh(1/3)
    let q = p + 10;
    atanh_series(&Fx::int(1, q).div_int(3))
        .mul_int(2)
        .with_places(p)
}

fn ln10(p: u32) -> Fx {
    let q = p + 10;
    let ln_1_25 = atanh_series(&Fx::int(1, q).div_int(9)).mul_int(2); // ln(10/8)
    ln_1_25.add(&ln2(q).mul_int(3)).with_places(p)
}

pub fn pi_dec() -> Dec {
    pi(BASE_PRECISION).to_dec().unwrap_or(Dec::ZERO)
}

pub fn e_dec() -> Dec {
    exp_fx(&Fx::int(1, BASE_PRECISION))
        .to_dec()
        .unwrap_or(Dec::ZERO)
}

// ===== series =====

/// `atanh(s)` for small `|s|`: `s + s³/3 + s⁵/5 + …`
fn atanh_series(s: &Fx) -> Fx {
    let s2 = s.mul(s);
    let mut power = s.clone();
    let mut sum = s.clone();
    let mut k = 1i64;
    loop {
        power = power.mul(&s2);
        let t = power.div_int(2 * k + 1);
        if t.is_zero() {
            break;
        }
        sum = sum.add(&t);
        k += 1;
    }
    sum
}

fn exp_fx(x: &Fx) -> Fx {
    if x.is_zero() {
        return Fx::int(1, x.p);
    }
    // Halve until small, sum the series, then square back up.
    let guard = 20;
    let mut y = x.with_places(x.p + guard);
    let half = Fx::int(1, y.p).div_int(2);
    let mut halvings = 0;
    while y.abs().v > half.v {
        y = y.div_int(2);
        halvings += 1;
    }
    let mut term = Fx::int(1, y.p);
    let mut sum = term.clone();
    let mut n = 1i64;
    loop {
        term = term.mul(&y).div_int(n);
        if term.is_zero() {
            break;
        }
        sum = sum.add(&term);
        n += 1;
    }
    for _ in 0..halvings {
        sum = sum.mul(&sum);
    }
    sum.with_places(x.p)
}

/// Natural log of a positive fixed-point number.
fn ln_fx(x: &Fx) -> Fx {
    let p = x.p;
    let q = p + 15;
    let x = x.with_places(q);
    // x = m · 2^k with m in [0.5, 1).
    let one = ten(q);
    let mut k: i64 = x.v.bits() as i64 - one.bits() as i64;
    let mut m = if k >= 0 {
        Fx {
            v: &x.v >> (k as usize),
            p: q,
        }
    } else {
        Fx {
            v: &x.v << ((-k) as usize),
            p: q,
        }
    };
    let half = Fx::int(1, q).div_int(2);
    while m.v >= one {
        m = m.div_int(2);
        k += 1;
    }
    while m.v < half.v {
        m = m.mul_int(2);
        k -= 1;
    }
    let one_fx = Fx::int(1, q);
    let s = m.sub(&one_fx).div(&m.add(&one_fx));
    let ln_m = atanh_series(&s).mul_int(2);
    ln_m.add(&ln2(q).mul_int(k)).with_places(p)
}

/// sin and cos together.
fn sin_cos_fx(x: &Fx) -> (Fx, Fx) {
    // Reduce into [-π, π] using π with enough digits for the size of x.
    let int_digits = x.abs().v.to_string().len() as u32;
    let q = x.p + int_digits.saturating_sub(x.p) + 20;
    let xq = x.with_places(q);
    let two_pi = pi(q).mul_int(2);
    let turns = {
        let t = xq.div(&two_pi);
        // round to nearest whole number
        let (whole, rest) = t.v.div_rem(&ten(q));
        let mut whole = whole;
        if rest.abs() * 2 >= ten(q) {
            whole += if rest.is_negative() { -1 } else { 1 };
        }
        whole
    };
    let r = Fx {
        v: &xq.v - &two_pi.v * &turns,
        p: q,
    };
    let r2 = r.mul(&r);
    // sin
    let mut term = r.clone();
    let mut sin = r.clone();
    let mut n = 1i64;
    loop {
        term = term.mul(&r2).neg().div_int((2 * n) * (2 * n + 1));
        if term.is_zero() {
            break;
        }
        sin = sin.add(&term);
        n += 1;
    }
    // cos
    let mut term = Fx::int(1, q);
    let mut cos = term.clone();
    let mut n = 1i64;
    loop {
        term = term.mul(&r2).neg().div_int((2 * n - 1) * (2 * n));
        if term.is_zero() {
            break;
        }
        cos = cos.add(&term);
        n += 1;
    }
    (sin.with_places(x.p), cos.with_places(x.p))
}

fn atan_fx(x: &Fx) -> Fx {
    if x.is_negative() {
        return atan_fx(&x.neg()).neg();
    }
    let p = x.p;
    let q = p + 15;
    let x = x.with_places(q);
    if x.cmp_int(1) == std::cmp::Ordering::Greater {
        let half_pi = pi(q).div_int(2);
        return half_pi.sub(&atan_fx(&Fx::int(1, q).div(&x))).with_places(p);
    }
    // Halve the angle until x is small: atan(x) = 2 atan(x / (1 + sqrt(1 + x²))).
    let mut y = x;
    let mut doublings = 0u32;
    let small = Fx::int(1, q).div_int(10);
    while y.v > small.v {
        let root = sqrt_fx(&Fx::int(1, q).add(&y.mul(&y)));
        y = y.div(&Fx::int(1, q).add(&root));
        doublings += 1;
    }
    let y2 = y.mul(&y);
    let mut term = y.clone();
    let mut sum = y;
    let mut k = 1i64;
    loop {
        term = term.mul(&y2).neg();
        let t = term.div_int(2 * k + 1);
        if t.is_zero() {
            break;
        }
        sum = sum.add(&t);
        k += 1;
    }
    sum.mul_int(1i64 << doublings).with_places(p)
}

fn sqrt_fx(x: &Fx) -> Fx {
    Fx {
        v: (&x.v * ten(x.p)).sqrt(),
        p: x.p,
    }
}

/// erf by its Taylor series, with enough digits to survive the cancellation.
fn erf_series(x: &Fx) -> Fx {
    let x2 = x.mul(x);
    let mut term = x.clone();
    let mut sum = x.clone();
    let mut n = 1i64;
    loop {
        term = term.mul(&x2).neg().div_int(n);
        let t = term.div_int(2 * n + 1);
        if t.is_zero() {
            break;
        }
        sum = sum.add(&t);
        n += 1;
    }
    let two_over_root_pi = Fx::int(2, x.p).div(&sqrt_fx(&pi(x.p)));
    sum.mul(&two_over_root_pi)
}

/// erfc(x) for x ≥ 10, by its asymptotic series.
fn erfc_asymptotic(x: &Fx) -> Fx {
    let p = x.p;
    let x2 = x.mul(x);
    let mut term = Fx::int(1, p);
    let mut sum = term.clone();
    let two_x2 = x2.mul_int(2);
    let mut n = 1i64;
    loop {
        let next = term.mul_int(-(2 * n - 1)).div(&two_x2);
        if next.abs().v >= term.abs().v || next.is_zero() {
            break;
        }
        term = next;
        sum = sum.add(&term);
        n += 1;
    }
    let front = exp_fx(&x2.neg()).div(&x.mul(&sqrt_fx(&pi(p))));
    front.mul(&sum)
}

// ===== public functions on decimals =====

fn fx(d: Dec) -> Fx {
    Fx::from_dec(d, precision_for(d))
}

fn domain<T>(message: impl Into<String>) -> M<T> {
    Err(MathError::Domain(message.into()))
}

pub fn sqrt(d: Dec) -> M<Dec> {
    if d.is_negative() {
        return domain(format!(
            "`sqrt` needs a number of zero or more, but this is {}.",
            d.to_plain(0)
        ));
    }
    sqrt_fx(&fx(d)).to_dec()
}

pub fn exp(d: Dec) -> M<Dec> {
    let x = d.to_f64();
    if x > 14_200.0 {
        return Err(MathError::Overflow);
    }
    if x < -14_300.0 {
        return Ok(Dec::ZERO);
    }
    let mut p = precision_for(d);
    if x < 0.0 {
        p += (-x / std::f64::consts::LN_10).ceil() as u32 + 5;
    }
    exp_fx(&Fx::from_dec(d, p)).to_dec()
}

pub fn ln(d: Dec) -> M<Dec> {
    if d.is_negative() || d.is_zero() {
        return domain(format!(
            "A logarithm needs a number above zero, but this is {}.",
            d.to_plain(0)
        ));
    }
    ln_fx(&fx(d)).to_dec()
}

pub fn log10(d: Dec) -> M<Dec> {
    ln(d)?;
    let x = fx(d);
    ln_fx(&x).div(&ln10(x.p)).to_dec()
}

pub fn log2(d: Dec) -> M<Dec> {
    ln(d)?;
    let x = fx(d);
    ln_fx(&x).div(&ln2(x.p)).to_dec()
}

/// `x ^ y` for any `y`; a fractional `y` needs `x > 0`.
pub fn power(x: Dec, y: Dec) -> M<Dec> {
    if let Some(n) = y.to_i64() {
        return Ok(x.pow(n)?);
    }
    if x.is_zero() {
        return if y.is_negative() {
            domain("0 can't be raised to a negative power.")
        } else {
            Ok(Dec::ZERO)
        };
    }
    if x.is_negative() {
        return domain(format!(
            "A negative number can't be raised to a power with a fraction ({}).",
            y.to_plain(0)
        ));
    }
    let p = precision_for(x).max(precision_for(y));
    let lx = ln_fx(&Fx::from_dec(x, p + 20));
    let exponent = lx.mul(&Fx::from_dec(y, p + 20));
    let estimate = exponent.to_f64();
    if estimate > 14_200.0 {
        return Err(MathError::Overflow);
    }
    if estimate < -14_300.0 {
        return Ok(Dec::ZERO);
    }
    let extra = if estimate < 0.0 {
        (-estimate / std::f64::consts::LN_10).ceil() as u32 + 5
    } else {
        0
    };
    let exponent = exponent.with_places(p + 20 + extra);
    exp_fx(&exponent).to_dec()
}

/// The `n`th root, for a whole `n ≥ 1`.
pub fn root(x: Dec, n: i64) -> M<Dec> {
    if n < 1 {
        return domain(format!(
            "`root` needs a root of 1 or more, but this is {n}."
        ));
    }
    if x.is_zero() {
        return Ok(Dec::ZERO);
    }
    if x.is_negative() && n % 2 == 0 {
        return domain(format!(
            "A negative number has no even root, but this asks for root {n} of {}.",
            x.to_plain(0)
        ));
    }
    let p = precision_for(x) + 20;
    let a = Fx::from_dec(x, p).abs();
    let r = exp_fx(&ln_fx(&a).div_int(n));
    let r = if x.is_negative() { r.neg() } else { r };
    r.to_dec()
}

pub fn cbrt(x: Dec) -> M<Dec> {
    root(x, 3)
}

pub fn sin(d: Dec) -> M<Dec> {
    sin_cos_fx(&fx(d)).0.to_dec()
}

pub fn cos(d: Dec) -> M<Dec> {
    sin_cos_fx(&fx(d)).1.to_dec()
}

pub fn tan(d: Dec) -> M<Dec> {
    let (s, c) = sin_cos_fx(&fx(d));
    if c.is_zero() {
        return Err(MathError::Overflow);
    }
    s.div(&c).to_dec()
}

pub fn atan(d: Dec) -> M<Dec> {
    atan_fx(&fx(d)).to_dec()
}

pub fn asin(d: Dec) -> M<Dec> {
    let x = fx(d);
    match x.abs().cmp_int(1) {
        std::cmp::Ordering::Greater => domain(format!(
            "`asin` needs a number from -1 to 1, but this is {}.",
            d.to_plain(0)
        )),
        std::cmp::Ordering::Equal => {
            let half_pi = pi(x.p).div_int(2);
            (if x.is_negative() {
                half_pi.neg()
            } else {
                half_pi
            })
            .to_dec()
        }
        std::cmp::Ordering::Less => {
            let one = Fx::int(1, x.p);
            let c = sqrt_fx(&one.sub(&x.mul(&x)));
            atan_fx(&x.div(&c)).to_dec()
        }
    }
}

pub fn acos(d: Dec) -> M<Dec> {
    let x = fx(d);
    if x.abs().cmp_int(1) == std::cmp::Ordering::Greater {
        return domain(format!(
            "`acos` needs a number from -1 to 1, but this is {}.",
            d.to_plain(0)
        ));
    }
    let half_pi = pi(x.p).div_int(2);
    let a = if x.abs().cmp_int(1) == std::cmp::Ordering::Equal {
        if x.is_negative() {
            half_pi.neg()
        } else {
            half_pi.clone()
        }
    } else {
        let one = Fx::int(1, x.p);
        atan_fx(&x.div(&sqrt_fx(&one.sub(&x.mul(&x)))))
    };
    half_pi.sub(&a).to_dec()
}

pub fn atan2(y: Dec, x: Dec) -> M<Dec> {
    let p = precision_for(y).max(precision_for(x));
    let (fy, fxv) = (Fx::from_dec(y, p), Fx::from_dec(x, p));
    let pi_v = pi(p);
    if fxv.is_zero() {
        return if fy.is_zero() {
            Ok(Dec::ZERO)
        } else if fy.is_negative() {
            pi_v.div_int(2).neg().to_dec()
        } else {
            pi_v.div_int(2).to_dec()
        };
    }
    let base = atan_fx(&fy.div(&fxv));
    let r = if !fxv.is_negative() {
        base
    } else if fy.is_negative() {
        base.sub(&pi_v)
    } else {
        base.add(&pi_v)
    };
    r.to_dec()
}

pub fn sinh(d: Dec) -> M<Dec> {
    hyperbolic(d, false)
}

pub fn cosh(d: Dec) -> M<Dec> {
    hyperbolic(d, true)
}

fn hyperbolic(d: Dec, cosh: bool) -> M<Dec> {
    if d.to_f64().abs() > 14_200.0 {
        return Err(MathError::Overflow);
    }
    let x = fx(d);
    let a = exp_fx(&x);
    let b = exp_fx(&x.neg());
    let r = if cosh { a.add(&b) } else { a.sub(&b) };
    r.div_int(2).to_dec()
}

pub fn tanh(d: Dec) -> M<Dec> {
    let x = d.to_f64();
    if x > 50.0 {
        return Ok(Dec::from_i64(1));
    }
    if x < -50.0 {
        return Ok(Dec::from_i64(-1));
    }
    let v = fx(d);
    let a = exp_fx(&v);
    let b = exp_fx(&v.neg());
    a.sub(&b).div(&a.add(&b)).to_dec()
}

pub fn asinh(d: Dec) -> M<Dec> {
    let x = fx(d);
    let a = x.abs();
    let r = ln_fx(&a.add(&sqrt_fx(&a.mul(&a).add(&Fx::int(1, x.p)))));
    (if x.is_negative() { r.neg() } else { r }).to_dec()
}

pub fn acosh(d: Dec) -> M<Dec> {
    let x = fx(d);
    if x.cmp_int(1) == std::cmp::Ordering::Less {
        return domain(format!(
            "`acosh` needs a number of 1 or more, but this is {}.",
            d.to_plain(0)
        ));
    }
    ln_fx(&x.add(&sqrt_fx(&x.mul(&x).sub(&Fx::int(1, x.p))))).to_dec()
}

pub fn atanh(d: Dec) -> M<Dec> {
    let x = fx(d);
    if x.abs().cmp_int(1) != std::cmp::Ordering::Less {
        return domain(format!(
            "`atanh` needs a number between -1 and 1, but this is {}.",
            d.to_plain(0)
        ));
    }
    let one = Fx::int(1, x.p);
    ln_fx(&one.add(&x).div(&one.sub(&x))).div_int(2).to_dec()
}

pub fn degrees(d: Dec) -> M<Dec> {
    let x = fx(d);
    x.mul_int(180).div(&pi(x.p)).to_dec()
}

pub fn radians(d: Dec) -> M<Dec> {
    let x = fx(d);
    x.mul(&pi(x.p)).div_int(180).to_dec()
}

pub fn erf(d: Dec) -> M<Dec> {
    let x = d.to_f64();
    if x >= 10.0 {
        return Ok(Dec::from_i64(1));
    }
    if x <= -10.0 {
        return Ok(Dec::from_i64(-1));
    }
    let p = precision_for(d) + (x * x * std::f64::consts::LOG10_E) as u32 + 10;
    erf_series(&Fx::from_dec(d, p)).to_dec()
}

pub fn erfc(d: Dec) -> M<Dec> {
    let x = d.to_f64();
    if x <= -10.0 {
        return Ok(Dec::from_i64(2));
    }
    if x > 120.0 {
        return Ok(Dec::ZERO);
    }
    let extra = if x > 0.0 {
        (x * x * std::f64::consts::LOG10_E) as u32 + 10
    } else {
        0
    };
    let p = precision_for(d) + 2 * extra;
    let v = Fx::from_dec(d, p);
    if x >= 10.0 {
        return erfc_asymptotic(&v).to_dec();
    }
    Fx::int(1, p).sub(&erf_series(&v)).to_dec()
}

pub fn normal_cdf(d: Dec) -> M<Dec> {
    // Φ(x) = erfc(-x / √2) / 2
    let p = precision_for(d) + 20;
    let x = Fx::from_dec(d, p);
    let arg = x.neg().div(&sqrt_fx(&Fx::int(2, p)));
    let arg = arg.to_dec()?;
    let e = erfc(arg)?;
    e.checked_div(Dec::from_i64(2)).map_err(Into::into)
}

pub fn normal_pdf(d: Dec) -> M<Dec> {
    let x = d.to_f64();
    let extra = (x * x * std::f64::consts::LOG10_E / 2.0) as u32 + 10;
    let p = precision_for(d) + extra;
    let v = Fx::from_dec(d, p);
    let e = exp_fx(&v.mul(&v).div_int(2).neg());
    let two_pi = pi(p).mul_int(2);
    e.div(&sqrt_fx(&two_pi)).to_dec()
}

pub fn inverse_normal_cdf(prob: Dec) -> M<Dec> {
    let pv = fx(prob);
    if pv.cmp_int(0) != std::cmp::Ordering::Greater || pv.cmp_int(1) != std::cmp::Ordering::Less {
        return domain(format!(
            "`inverse_normal_cdf` needs a probability between 0 and 1, but this is {}.",
            prob.to_plain(0)
        ));
    }
    // Start from a good estimate, then improve it with Newton's method.
    let pf = prob.to_f64();
    let mut x = if pf > 0.0 && pf < 1.0 {
        crate::approx::inverse_normal_cdf(pf)
    } else {
        // Too small for f64: use the tail approximation.
        let ln_p = ln(prob)?.to_f64();
        -(-2.0 * ln_p).sqrt()
    };
    if !x.is_finite() {
        x = 0.0;
    }
    let mut xd = Dec::from_f64(x).unwrap_or(Dec::ZERO);
    for _ in 0..8 {
        let c = normal_cdf(xd)?;
        let d = normal_pdf(xd)?;
        if d.is_zero() {
            break;
        }
        let step = c.checked_sub(prob)?.checked_div(d)?;
        xd = xd.checked_sub(step)?;
        if step.is_zero() {
            break;
        }
    }
    Ok(xd)
}

/// `n!` for a whole `n ≥ 0`, exact up to 34 digits.
pub fn factorial(n: i64) -> M<Dec> {
    if n < 0 {
        return domain(format!(
            "`factorial` needs a whole number of 0 or more, but this is {n}."
        ));
    }
    if n > 2000 {
        return Err(MathError::Overflow);
    }
    let mut v = BigInt::one();
    for k in 2..=n {
        v *= k;
    }
    Dec::parse(&v.to_string()).ok_or(MathError::Overflow)
}

/// The number of ways to choose `k` items from `n`.
pub fn choose(n: i64, k: i64) -> M<i64> {
    if n < 0 || k < 0 || k > n {
        return domain(format!(
            "`choose` needs 0 ≤ k ≤ n, but this is choose({n}, {k})."
        ));
    }
    let k = k.min(n - k);
    let mut v = BigInt::one();
    for i in 0..k {
        v = v * (n - i) / (i + 1);
    }
    v.to_i64().ok_or(MathError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec {
        Dec::parse(s).unwrap()
    }

    fn s(r: M<Dec>) -> String {
        r.unwrap().to_plain(0)
    }

    #[test]
    fn roots_and_powers() {
        assert_eq!(s(sqrt(d("2"))), "1.414213562373095048801688724209698");
        assert_eq!(s(sqrt(d("25"))), "5");
        assert_eq!(s(sqrt(d("0.0001"))), "0.01");
        assert_eq!(s(cbrt(d("27"))), "3");
        assert_eq!(s(cbrt(d("-8"))), "-2");
        assert_eq!(
            s(power(d("2"), d("0.5"))),
            "1.414213562373095048801688724209698"
        );
        assert_eq!(s(power(d("1.05"), d("2"))), "1.1025");
        assert!(matches!(sqrt(d("-1")), Err(MathError::Domain(_))));
        assert!(matches!(
            power(d("-8"), d("0.5")),
            Err(MathError::Domain(_))
        ));
    }

    #[test]
    fn exp_and_logs() {
        assert_eq!(s(exp(d("1"))), "2.718281828459045235360287471352662");
        assert_eq!(s(exp(d("0"))), "1");
        assert_eq!(s(exp(d("-1"))), "0.3678794411714423215955237701614609");
        assert_eq!(s(ln(d("10"))), "2.302585092994045684017991454684364");
        assert_eq!(s(log10(d("1000"))), "3");
        assert_eq!(s(log2(d("1024"))), "10");
        assert_eq!(s(ln(d("1"))), "0");
        assert!(matches!(ln(d("0")), Err(MathError::Domain(_))));
        assert_eq!(exp(d("100000")).unwrap_err(), MathError::Overflow);
    }

    #[test]
    fn trigonometry() {
        assert_eq!(pi_dec().to_plain(0), "3.141592653589793238462643383279503");
        let pi6 = pi_dec().checked_div(Dec::from_i64(6)).unwrap();
        assert_eq!(s(sin(pi6)), "0.5");
        assert_eq!(s(cos(d("0"))), "1");
        assert_eq!(s(atan(d("1"))), "0.7853981633974483096156608458198757");
        assert_eq!(
            s(atan2(d("1"), d("1"))),
            "0.7853981633974483096156608458198757"
        );
        assert_eq!(s(degrees(atan(d("1")).unwrap())), "45");
        assert_eq!(s(asin(d("1"))), "1.570796326794896619231321691639751");
        assert_eq!(s(acos(d("1"))), "0");
        assert_eq!(s(tanh(d("0"))), "0");
    }

    /// Within 15 significant digits of a known value.
    fn close(r: M<Dec>, expected: f64) {
        let got = r.unwrap().to_f64();
        assert!(
            (got - expected).abs() <= 1e-15 * expected.abs().max(1e-300),
            "{got} is not {expected}"
        );
    }

    #[test]
    fn special_functions() {
        assert_eq!(s(erf(d("1"))), "0.8427007929497148693412206350826093");
        close(erfc(d("10")), 2.088487583762545e-45);
        close(erfc(d("3")), 2.209049699858544e-5);
        assert_eq!(s(normal_cdf(d("0"))), "0.5");
        close(normal_cdf(d("1.96")), 0.9750021048517795);
        close(normal_cdf(d("-5")), 2.866515718791939e-7);
        close(inverse_normal_cdf(d("0.975")), 1.959963984540054);
        close(inverse_normal_cdf(d("0.001")), -3.090232306167813);
        assert_eq!(
            s(normal_pdf(d("0"))),
            "0.3989422804014326779399460599343819"
        );
        assert_eq!(s(factorial(20)), "2432902008176640000");
        assert_eq!(choose(10, 3).unwrap(), 120);
        close(sin(d("1000000")), -0.34999350217129294);
        close(sinh(d("1")), 1.1752011936438014);
        close(acosh(d("2")), 1.3169578969248166);
        close(atanh(d("0.5")), 0.5493061443340549);
    }
}
