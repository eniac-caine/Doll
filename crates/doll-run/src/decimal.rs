//! Exact decimal numbers with 34 significant digits, following IEEE 754 decimal128:
//! values such as 0.1 are stored exactly.
//!
//! `+ - *` on exact values are always exact: when the answer needs more than 34
//! significant digits they fail with [`ArithError::Inexact`] instead of rounding.
//! Division, powers and functions such as `sqrt` may have endless digits; they round at
//! the 34th digit with banker's rounding and mark the result inexact. Calculations on
//! an inexact value round in the same way, and `round … to N decimals` makes a value
//! exact again. So no value is ever rounded silently unless it came from one of those.

use std::cmp::Ordering;

/// Significant digits kept, as in IEEE 754 decimal128.
pub const PRECISION: u32 = 34;
/// The largest power of ten a value may reach, as in decimal128.
const MAX_EXPONENT: i64 = 6144;
/// Values smaller than this power of ten become zero.
const MIN_EXPONENT: i64 = -6176;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithError {
    /// The result is larger than decimal128 allows.
    Overflow,
    DivideByZero,
    /// The exact result of `+ - *` on exact values needs more than 34 significant digits.
    Inexact,
}

/// How a value exactly halfway between two results is rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// Halves go to the even digit (banker's rounding). The default.
    HalfEven,
    /// Halves go away from zero.
    HalfUp,
    /// Any remainder goes away from zero.
    Up,
    /// Any remainder is dropped.
    Down,
}

/// A 256-bit unsigned integer: enough for the product of two 34-digit numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct U256 {
    hi: u128,
    lo: u128,
}

const LOW64: u128 = u64::MAX as u128;

impl U256 {
    const ZERO: U256 = U256 { hi: 0, lo: 0 };

    fn from(x: u128) -> U256 {
        U256 { hi: 0, lo: x }
    }

    fn is_zero(self) -> bool {
        self.hi == 0 && self.lo == 0
    }

    /// The full product of two 128-bit numbers.
    fn product(a: u128, b: u128) -> U256 {
        let (a1, a0) = (a >> 64, a & LOW64);
        let (b1, b0) = (b >> 64, b & LOW64);
        let p00 = a0 * b0;
        let p01 = a0 * b1;
        let p10 = a1 * b0;
        let p11 = a1 * b1;
        let mid = (p00 >> 64) + (p01 & LOW64) + (p10 & LOW64);
        U256 {
            lo: (p00 & LOW64) | (mid << 64),
            hi: p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64),
        }
    }

    fn mul(self, b: u128) -> Option<U256> {
        let low = U256::product(self.lo, b);
        let high = U256::product(self.hi, b);
        if high.hi != 0 {
            return None;
        }
        Some(U256 {
            lo: low.lo,
            hi: low.hi.checked_add(high.lo)?,
        })
    }

    fn add(self, o: U256) -> Option<U256> {
        let (lo, carry) = self.lo.overflowing_add(o.lo);
        Some(U256 {
            lo,
            hi: self.hi.checked_add(o.hi)?.checked_add(carry as u128)?,
        })
    }

    /// `self - o`, where `self >= o`.
    fn sub(self, o: U256) -> U256 {
        let (lo, borrow) = self.lo.overflowing_sub(o.lo);
        U256 {
            lo,
            hi: self.hi - o.hi - borrow as u128,
        }
    }

    fn bit(self, i: u32) -> bool {
        if i >= 128 {
            (self.hi >> (i - 128)) & 1 == 1
        } else {
            (self.lo >> i) & 1 == 1
        }
    }

    fn set_bit(&mut self, i: u32) {
        if i >= 128 {
            self.hi |= 1 << (i - 128);
        } else {
            self.lo |= 1 << i;
        }
    }

    fn shl1(self) -> U256 {
        U256 {
            hi: (self.hi << 1) | (self.lo >> 127),
            lo: self.lo << 1,
        }
    }

    /// Quotient and remainder. The divisor must be below 2^255 and not zero.
    fn divrem(self, d: U256) -> (U256, U256) {
        if self.hi == 0 && d.hi == 0 {
            return (U256::from(self.lo / d.lo), U256::from(self.lo % d.lo));
        }
        let mut q = U256::ZERO;
        let mut r = U256::ZERO;
        for i in (0..256).rev() {
            r = r.shl1();
            if self.bit(i) {
                r.lo |= 1;
            }
            if r >= d {
                r = r.sub(d);
                q.set_bit(i);
            }
        }
        (q, r)
    }

    /// The number of decimal digits; zero has one digit.
    fn digits(self) -> u32 {
        let mut x = self;
        let mut n = 0;
        while x.hi != 0 {
            x = x.divrem(U256::from(10u128.pow(19))).0;
            n += 19;
        }
        n + x.lo.checked_ilog10().map_or(1, |d| d + 1)
    }
}

/// 10^n as a 256-bit number, for n up to 76.
fn pow10(n: u32) -> U256 {
    if n <= 38 {
        U256::from(10u128.pow(n))
    } else {
        U256::from(10u128.pow(38))
            .mul(10u128.pow(n - 38))
            .expect("10^76 fits in 256 bits")
    }
}

/// An exact decimal number: `coef × 10^-scale`, with at most 34 digits in `coef`.
#[derive(Debug, Clone, Copy)]
pub struct Dec {
    neg: bool,
    coef: u128,
    scale: i32,
    /// Set for values declared `with N decimals`: they are shown with all `scale`
    /// places, so `3.5000%` stays `3.5000%`. Results of calculations are not fixed.
    fixed: bool,
    /// Set when the value was rounded at the 34th digit (after division, a power or a
    /// function), so it may differ from the exact answer.
    inexact: bool,
}

impl Dec {
    pub const ZERO: Dec = Dec {
        neg: false,
        coef: 0,
        scale: 0,
        fixed: false,
        inexact: false,
    };

    pub fn from_i64(n: i64) -> Dec {
        Dec {
            neg: n < 0,
            coef: n.unsigned_abs() as u128,
            scale: 0,
            fixed: false,
            inexact: false,
        }
    }

    /// Whether the value was rounded at the 34th digit somewhere along the way.
    pub fn is_inexact(self) -> bool {
        self.inexact
    }

    /// The same value marked inexact: for constants and search points of numerical
    /// methods, which are approximations however many digits they have.
    pub fn approximate(self) -> Dec {
        Dec {
            inexact: true,
            ..self
        }
    }

    /// Like [`Dec::parse`], but `None` if the number has more than 34 significant digits,
    /// so reading it would round it.
    pub fn parse_exact(text: &str) -> Option<Dec> {
        Dec::parse(text).filter(|d| !d.inexact)
    }

    /// Reads digits with an optional `.` and fraction, such as `1000.50` or `-0.25`.
    /// Digits past the 34th are rounded with banker's rounding.
    pub fn parse(text: &str) -> Option<Dec> {
        let (neg, body) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (int, frac) = body.split_once('.').unwrap_or((body, ""));
        if int.is_empty() || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        // Keep the first 36 significant digits exactly and note whether any later digit
        // is non-zero; that is enough to round correctly to 34.
        let mut coef = U256::ZERO;
        let mut kept = 0u32;
        let mut dropped = 0i64;
        let mut sticky = false;
        for b in int.bytes().chain(frac.bytes()) {
            let digit = (b - b'0') as u128;
            if kept < PRECISION + 2 {
                coef = coef.mul(10)?.add(U256::from(digit))?;
                if !coef.is_zero() {
                    kept += 1;
                }
            } else {
                dropped += 1;
                sticky |= digit != 0;
            }
        }
        let scale = frac.len() as i64 - dropped;
        Dec::make(neg, coef, scale, sticky, Loss::Mark(false)).ok()
    }

    /// Rounds a coefficient to 34 digits and checks the exponent range.
    /// `sticky` means a non-zero remainder was already dropped below `coef`. `loss` says
    /// whether losing digits is an error or marks the result inexact.
    fn make(
        neg: bool,
        coef: U256,
        scale: i64,
        sticky: bool,
        loss: Loss,
    ) -> Result<Dec, ArithError> {
        let mut coef = coef;
        let mut scale = scale;
        let mut lost = sticky;
        let digits = coef.digits();
        if digits > PRECISION {
            let drop = digits - PRECISION;
            let (q, r) = coef.divrem(pow10(drop));
            lost |= !r.is_zero();
            if lost && loss == Loss::Refuse {
                return Err(ArithError::Inexact);
            }
            coef = q;
            if round_up(q, r, pow10(drop), sticky, Rounding::HalfEven) {
                coef = coef.add(U256::from(1)).expect("no overflow below 10^35");
                if coef == pow10(PRECISION) {
                    coef = pow10(PRECISION - 1);
                    scale -= 1;
                }
            }
            scale -= drop as i64;
        }
        if lost && loss == Loss::Refuse {
            return Err(ArithError::Inexact);
        }
        let inexact = lost || loss == Loss::Mark(true);
        let coef = coef.lo;
        if coef == 0 {
            return Ok(Dec {
                neg: false,
                coef: 0,
                scale: scale.clamp(-6000, 6000) as i32,
                fixed: false,
                inexact,
            });
        }
        let exponent = coef.ilog10() as i64 - scale;
        if exponent > MAX_EXPONENT {
            return Err(ArithError::Overflow);
        }
        if exponent < MIN_EXPONENT {
            if loss == Loss::Refuse {
                return Err(ArithError::Inexact);
            }
            return Ok(Dec {
                inexact: true,
                ..Dec::ZERO
            });
        }
        Ok(Dec {
            neg,
            coef,
            scale: scale as i32,
            fixed: false,
            inexact,
        })
    }

    /// How `+ - *` treat lost digits: an error for two exact values, otherwise the
    /// result is marked inexact.
    fn loss(self, o: Dec) -> Loss {
        if self.inexact || o.inexact {
            Loss::Mark(true)
        } else {
            Loss::Refuse
        }
    }

    /// The same value with exactly `places` decimal places, shown with all of them;
    /// `None` if it needs more places, or would need more than 34 digits.
    pub fn fixed(self, places: u32) -> Option<Dec> {
        let d = self.reduced();
        let places = places as i32;
        if d.scale > places {
            return None;
        }
        let coef = d
            .coef
            .checked_mul(10u128.checked_pow((places - d.scale) as u32)?)?;
        if coef >= 10u128.pow(PRECISION) {
            return None;
        }
        Some(Dec {
            neg: d.neg,
            coef,
            scale: places,
            fixed: true,
            inexact: d.inexact,
        })
    }

    /// Whether every digit down to `places` decimal places is kept. Fails only for
    /// amounts so large that 34 digits can't reach down to the smallest unit.
    pub fn keeps_places(self, places: u32) -> bool {
        self.coef < 10u128.pow(PRECISION - 1) || self.scale >= places as i32
    }

    pub fn is_zero(self) -> bool {
        self.coef == 0
    }

    pub fn is_negative(self) -> bool {
        self.neg && self.coef != 0
    }

    pub fn negate(self) -> Dec {
        Dec {
            neg: !self.neg && self.coef != 0,
            ..self
        }
    }

    /// `self + o`; fails with [`ArithError::Inexact`] rather than round two exact values.
    pub fn checked_add(self, o: Dec) -> Result<Dec, ArithError> {
        self.add_with(o, self.loss(o))
    }

    fn add_with(self, o: Dec, loss: Loss) -> Result<Dec, ArithError> {
        let scale = self.scale.max(o.scale);
        let a = align(self, scale);
        let b = align(o, scale);
        let (a, b) = match (a, b) {
            (Some(a), Some(b)) => (a, b),
            // One side is so much larger that the other can't change its 34 digits.
            (None, _) | (_, None) => {
                let (big, small) = if a.is_none() { (self, o) } else { (o, self) };
                if small.is_zero() {
                    return Ok(big);
                }
                if loss == Loss::Refuse {
                    return Err(ArithError::Inexact);
                }
                return Ok(Dec {
                    inexact: true,
                    ..big
                });
            }
        };
        let (neg, coef) = if self.neg == o.neg {
            (self.neg, a.add(b).ok_or(ArithError::Overflow)?)
        } else if a >= b {
            (self.neg, a.sub(b))
        } else {
            (o.neg, b.sub(a))
        };
        Dec::make(neg, coef, scale as i64, false, loss)
    }

    pub fn checked_sub(self, o: Dec) -> Result<Dec, ArithError> {
        self.checked_add(o.negate())
    }

    /// `self × o`; fails with [`ArithError::Inexact`] rather than round two exact values.
    pub fn checked_mul(self, o: Dec) -> Result<Dec, ArithError> {
        self.mul_with(o, self.loss(o))
    }

    /// `self + o` for numerical methods and library functions whose results have
    /// unbounded scale: digits past the 34th are rounded and the result marked inexact.
    pub fn add_round(self, o: Dec) -> Result<Dec, ArithError> {
        self.add_with(o, Loss::Mark(self.inexact || o.inexact))
    }

    /// `self - o`, rounding like [`Dec::add_round`].
    pub fn sub_round(self, o: Dec) -> Result<Dec, ArithError> {
        self.add_round(o.negate())
    }

    /// `self × o`, rounding like [`Dec::add_round`].
    pub fn mul_round(self, o: Dec) -> Result<Dec, ArithError> {
        self.mul_with(o, Loss::Mark(self.inexact || o.inexact))
    }

    fn mul_with(self, o: Dec, loss: Loss) -> Result<Dec, ArithError> {
        Dec::make(
            self.neg != o.neg,
            U256::product(self.coef, o.coef),
            self.scale as i64 + o.scale as i64,
            false,
            loss,
        )
    }

    pub fn checked_div(self, o: Dec) -> Result<Dec, ArithError> {
        if o.is_zero() {
            return Err(ArithError::DivideByZero);
        }
        let ideal = self.scale as i64 - o.scale as i64;
        let loss = Loss::Mark(self.inexact || o.inexact);
        if self.is_zero() {
            return Dec::make(false, U256::ZERO, ideal.max(0), false, loss);
        }
        let da = U256::from(self.coef).digits();
        let db = U256::from(o.coef).digits();
        // Scale the dividend so the quotient has at least 35 digits.
        let k = (PRECISION + 1 + db).saturating_sub(da);
        let mut n = U256::from(self.coef);
        let mut left = k;
        while left > 0 {
            let step = left.min(38);
            n = n.mul(10u128.pow(step)).expect("at most 69 digits");
            left -= step;
        }
        let (mut q, r) = n.divrem(U256::from(o.coef));
        let mut scale = ideal + k as i64;
        let neg = self.neg != o.neg;
        if !r.is_zero() {
            return Dec::make(neg, q, scale, true, loss);
        }
        // Exact: drop trailing zeros down to the natural scale, so 7 / 2 is 3.5.
        while scale > ideal {
            let (q10, r10) = q.divrem(U256::from(10));
            if !r10.is_zero() {
                break;
            }
            q = q10;
            scale -= 1;
        }
        Dec::make(neg, q, scale, false, loss)
    }

    /// `self ^ n` for a whole number `n`. Like division, it may round at the 34th digit,
    /// and then marks the result inexact.
    pub fn pow(self, n: i64) -> Result<Dec, ArithError> {
        let mut result = Dec::from_i64(1);
        let mut base = self;
        let mut e = n.unsigned_abs();
        let mark = Loss::Mark(self.inexact);
        while e > 0 {
            if e & 1 == 1 {
                result = result.mul_with(base, mark)?;
            }
            e >>= 1;
            if e > 0 {
                base = base.mul_with(base, mark)?;
            }
        }
        if n < 0 {
            Dec::from_i64(1).checked_div(result)
        } else {
            Ok(result)
        }
    }

    /// Rounds to a number of decimal places.
    pub fn round(self, places: u32, mode: Rounding) -> Dec {
        let places = places as i32;
        if self.scale <= places {
            return self;
        }
        let drop = (self.scale - places) as u32;
        let coef = U256::from(self.coef);
        let (q, up) = if drop > 70 {
            (U256::ZERO, matches!(mode, Rounding::Up) && self.coef != 0)
        } else {
            let p = pow10(drop);
            let (q, r) = coef.divrem(p);
            (q, round_up(q, r, p, false, mode))
        };
        let q = if up {
            q.add(U256::from(1)).expect("small")
        } else {
            q
        };
        // At most 34 digits plus one carry; `make` handles the rare 35th digit.
        Dec::make(self.neg, q, places as i64, false, Loss::Mark(false)).unwrap_or(self)
    }

    pub fn is_integer(self) -> bool {
        self.scale <= 0
            || self
                .coef
                .is_multiple_of(10u128.pow(self.scale.min(38) as u32))
    }

    /// The value as a whole number, if it has no fraction and fits in 64 bits.
    pub fn to_i64(self) -> Option<i64> {
        if !self.is_integer() {
            return None;
        }
        let magnitude: u128 = if self.scale >= 0 {
            self.coef / 10u128.pow(self.scale.min(38) as u32)
        } else {
            self.coef
                .checked_mul(10u128.checked_pow((-self.scale) as u32)?)?
        };
        let value = i128::try_from(magnitude).ok()?;
        i64::try_from(if self.neg { -value } else { value }).ok()
    }

    pub fn to_f64(self) -> f64 {
        self.to_plain(0).parse().unwrap_or(f64::NAN)
    }

    /// The shortest decimal that reads back as the same `f64`, so `0.1` stays `0.1`.
    pub fn from_f64(x: f64) -> Option<Dec> {
        if !x.is_finite() {
            return None;
        }
        Dec::parse(&format!("{x}"))
    }

    /// Hundredths: `0.08` becomes `8`, for showing a percentage.
    pub fn times_100(self) -> Dec {
        Dec {
            scale: self.scale - 2,
            ..self
        }
    }

    /// Hundredths the other way: `8` becomes `0.08`.
    pub fn div_100(self) -> Dec {
        Dec {
            scale: self.scale + 2,
            ..self
        }
    }

    /// Without trailing zeros after the decimal point.
    fn reduced(self) -> Dec {
        let mut d = self;
        while d.scale > 0 && d.coef.is_multiple_of(10) && d.coef != 0 {
            d.coef /= 10;
            d.scale -= 1;
        }
        if d.coef == 0 {
            d.scale = 0;
        }
        d
    }

    /// Plain text with no exponent, without trailing zeros but with at least
    /// `min_places` decimal places, such as `64.77` or `0.3333…`.
    pub fn to_plain(self, min_places: u32) -> String {
        let d = if self.fixed { self } else { self.reduced() };
        let mut digits = d.coef.to_string();
        let mut scale = d.scale;
        if scale < 0 {
            digits.push_str(&"0".repeat((-scale) as usize));
            scale = 0;
        }
        let places = (scale as u32).max(min_places) as usize;
        digits.push_str(&"0".repeat(places - scale as usize));
        if digits.len() <= places {
            digits = format!("{}{digits}", "0".repeat(places + 1 - digits.len()));
        }
        let split = digits.len() - places;
        let mut out = String::new();
        if d.is_negative() {
            out.push('-');
        }
        out.push_str(&digits[..split]);
        if places > 0 {
            out.push('.');
            out.push_str(&digits[split..]);
        }
        out
    }

    pub fn compare(self, o: Dec) -> Ordering {
        // Only the sign of the difference matters, so it may round.
        match self.add_with(o.negate(), Loss::Mark(true)) {
            Ok(d) if d.is_zero() => Ordering::Equal,
            Ok(d) if d.is_negative() => Ordering::Less,
            Ok(_) => Ordering::Greater,
            // Only reachable near the edge of the range; fall back to signs.
            Err(_) => {
                if self.is_negative() {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            }
        }
    }
}

impl PartialEq for Dec {
    fn eq(&self, o: &Dec) -> bool {
        self.compare(*o) == Ordering::Equal
    }
}

/// What Doll says when exact `+ - *` would need more than 34 significant digits.
pub const INEXACT: &str =
    "This result needs more than 34 significant digits, so Doll can't keep it exact.";
/// The help that goes with [`INEXACT`].
pub const INEXACT_HELP: &str = "round a value first with `round … to N decimals`, or work in larger units (thousands instead of units)";

/// What to do when a result needs more than 34 significant digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Loss {
    /// Fail with [`ArithError::Inexact`].
    Refuse,
    /// Round, and mark the result inexact. `true` marks it inexact even if nothing is
    /// lost this time, because an input already was.
    Mark(bool),
}

/// The coefficient of `d` at a larger `scale`, if it fits in 76 digits.
fn align(d: Dec, scale: i32) -> Option<U256> {
    let diff = (scale - d.scale) as u32;
    let coef = U256::from(d.coef);
    if diff == 0 {
        return Some(coef);
    }
    if coef.digits() + diff > 76 {
        return None;
    }
    let mut c = coef;
    let mut left = diff;
    while left > 0 {
        let step = left.min(38);
        c = c.mul(10u128.pow(step))?;
        left -= step;
    }
    Some(c)
}

/// Whether dropping remainder `r` (out of `p`) from quotient `q` should round up.
fn round_up(q: U256, r: U256, p: U256, sticky: bool, mode: Rounding) -> bool {
    let exact = r.is_zero() && !sticky;
    match mode {
        Rounding::Down => false,
        Rounding::Up => !exact,
        Rounding::HalfUp | Rounding::HalfEven => {
            // Compare twice the remainder with p; p is at most 10^76, so 2r fits.
            match r.shl1().cmp(&p) {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => sticky || mode == Rounding::HalfUp || q.lo & 1 == 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec {
        Dec::parse(s).unwrap()
    }

    fn show(x: Result<Dec, ArithError>) -> String {
        x.unwrap().to_plain(0)
    }

    #[test]
    fn exact_addition() {
        assert_eq!(show(d("0.1").checked_add(d("0.2"))), "0.3");
        assert_eq!(show(d("19.99").checked_sub(d("20"))), "-0.01");
        assert_eq!(show(d("1.50").checked_add(d("1"))), "2.5");
    }

    #[test]
    fn division() {
        assert_eq!(show(d("7").checked_div(d("2"))), "3.5");
        assert_eq!(
            show(d("1").checked_div(d("3"))),
            "0.3333333333333333333333333333333333"
        );
        assert_eq!(
            show(d("2").checked_div(d("3"))),
            "0.6666666666666666666666666666666667"
        );
        assert_eq!(show(d("50").checked_div(d("200"))), "0.25");
        assert_eq!(
            d("1").checked_div(Dec::ZERO).unwrap_err(),
            ArithError::DivideByZero
        );
    }

    #[test]
    fn multiplication_rounds_at_34_digits() {
        let big = d("1234567890123456789012345678901234");
        assert_eq!(
            show(big.checked_mul(d("10"))),
            "12345678901234567890123456789012340"
        );
        assert_eq!(
            show(big.checked_mul(d("1.5"))),
            "1851851835185185183518518518351851" // 1851851835185185183518518518351851.0 exactly
        );
        assert_eq!(show(d("0.1").checked_mul(d("0.1"))), "0.01");
    }

    #[test]
    fn exact_values_never_lose_digits() {
        let a = d("123456789012345678.123456789");
        let b = d("987654321098765432.987654321");
        assert_eq!(a.checked_mul(b).unwrap_err(), ArithError::Inexact);
        let big = d("1234567890123456789012345678901234");
        assert_eq!(big.checked_add(d("0.5")).unwrap_err(), ArithError::Inexact);
        assert_eq!(
            big.checked_sub(d("0.0000000000000000000000000000000000000001"))
                .unwrap_err(),
            ArithError::Inexact
        );
        // Exact results with many trailing zeros are fine, and so is adding zero.
        assert_eq!(
            show(big.checked_add(d("6"))),
            "1234567890123456789012345678901240"
        );
        assert_eq!(
            show(big.checked_add(Dec::ZERO)),
            "1234567890123456789012345678901234"
        );
        assert!(!big.checked_mul(d("10")).unwrap().is_inexact());
        // Comparisons still work across very different sizes.
        assert_eq!(
            d("0.0000000000000000000000000000000000000001").compare(big),
            Ordering::Less
        );
        assert_eq!(
            big.compare(d("0.0000000000000000000000000000000000000001")),
            Ordering::Greater
        );
    }

    #[test]
    fn division_marks_results_inexact() {
        let third = d("1").checked_div(d("3")).unwrap();
        assert!(third.is_inexact());
        assert!(!d("7").checked_div(d("2")).unwrap().is_inexact());
        // An inexact value may round again, and stays marked.
        let x = third.checked_mul(d("3")).unwrap();
        assert!(x.is_inexact());
        assert_eq!(show(Ok(x)), "0.9999999999999999999999999999999999");
        // Rounding makes it exact again.
        let r = third.round(2, Rounding::HalfEven);
        assert!(!r.is_inexact());
        assert_eq!(show(Ok(r)), "0.33");
        // Powers round like division.
        assert!(d("1.005").pow(360).unwrap().is_inexact());
        assert!(!d("1.5").pow(2).unwrap().is_inexact());
    }

    #[test]
    fn reading_long_numbers() {
        assert!(
            Dec::parse("1.23456789012345678901234567890123456789")
                .unwrap()
                .is_inexact()
        );
        assert_eq!(
            Dec::parse_exact("1.23456789012345678901234567890123456789"),
            None
        );
        assert!(Dec::parse_exact("1000000000000000000000000000000000000000").is_some());
        assert!(Dec::parse_exact("0.1").is_some());
    }

    #[test]
    fn rounding_modes() {
        let x = d("2.345");
        assert_eq!(x.round(2, Rounding::HalfEven).to_plain(0), "2.34");
        assert_eq!(x.round(2, Rounding::HalfUp).to_plain(0), "2.35");
        assert_eq!(x.round(2, Rounding::Up).to_plain(0), "2.35");
        assert_eq!(x.round(2, Rounding::Down).to_plain(0), "2.34");
        assert_eq!(d("2.355").round(2, Rounding::HalfEven).to_plain(0), "2.36");
        assert_eq!(d("-2.345").round(2, Rounding::HalfUp).to_plain(0), "-2.35");
        assert_eq!(d("9.999").round(2, Rounding::HalfEven).to_plain(0), "10");
    }

    #[test]
    fn powers() {
        assert_eq!(show(d("1.05").pow(2)), "1.1025");
        assert_eq!(show(d("2").pow(-2)), "0.25");
        assert_eq!(show(d("10").pow(0)), "1");
        assert_eq!(d("10").pow(7000).unwrap_err(), ArithError::Overflow);
    }

    #[test]
    fn fixed_places() {
        let x = d("3.5").fixed(4).unwrap();
        assert_eq!(x.to_plain(0), "3.5000");
        assert_eq!(x.times_100().to_plain(0), "350.00");
        assert_eq!(d("10000.0").fixed(2).unwrap().to_plain(2), "10000.00");
        assert!(d("1.005").fixed(2).is_none());
        // A calculation on a fixed value isn't fixed.
        assert_eq!(show(x.checked_add(d("1"))), "4.5");
        assert!(d("12345678901234567890123456789012.34").keeps_places(2));
        assert!(!d("1234567890123456789012345678901234").keeps_places(2));
    }

    #[test]
    fn display() {
        assert_eq!(d("64.77").to_plain(2), "64.77");
        assert_eq!(d("64.7").to_plain(2), "64.70");
        assert_eq!(d("1280").to_plain(2), "1280.00");
        assert_eq!(d("0.05").to_plain(0), "0.05");
        assert_eq!(d("0.08").times_100().to_plain(0), "8");
    }

    #[test]
    fn conversions() {
        assert_eq!(d("42").to_i64(), Some(42));
        assert_eq!(d("42.5").to_i64(), None);
        assert_eq!(d("-3.000").to_i64(), Some(-3));
        assert_eq!(Dec::from_f64(0.1).unwrap().to_plain(0), "0.1");
        assert_eq!(d("0.25").to_f64(), 0.25);
        assert!(d("3.0").is_integer());
        assert_eq!(d("1.000").compare(d("1")), Ordering::Equal);
        assert_eq!(d("-1").compare(d("0.5")), Ordering::Less);
    }

    #[test]
    fn parsing_long_numbers_rounds() {
        assert_eq!(
            d("1.23456789012345678901234567890123456789").to_plain(0),
            "1.234567890123456789012345678901235"
        );
        assert!(Dec::parse("1.").is_some());
        assert!(Dec::parse(".5").is_none());
        assert!(Dec::parse("abc").is_none());
    }
}
