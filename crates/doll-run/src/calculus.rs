//! Derivatives, integrals, solving and optimising (Doll 0.4).
//!
//! **Derivatives** use forward-mode automatic differentiation with second-order jets:
//! the variable is a number that carries its first derivative (1) and half its second
//! derivative (0), and every operation, formula and maths function carries them along
//! by the rules of calculus. There is no step size, so results are exact to the number
//! kind. Library functions without a rule of their own (finance and statistics) are
//! differentiated with a five-point difference, which on 34-digit decimals is accurate
//! to about 25 digits.
//!
//! **Integrals** use double-exponential (tanh-sinh) quadrature, refined level by level
//! until two levels agree to the tolerance, with a fixed limit on the work.
//!
//! **Solving** uses Brent's method within limits, or Newton's method with exact
//! derivatives from a start. **Optimising** narrows the interval by golden section and
//! then refines with Newton's method on the exact derivative.

use crate::decimal::{Dec, Rounding};
use crate::num::{N, Num, like, raw};
use crate::value::{Jet, Value};
use crate::{Interp, R, Slot, internal, problem};
use doll_syntax::Span;
use doll_syntax::ast::{BinaryOp, Expr, Name, Search};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

/// Turns a plain-number error into a problem at `span`.
macro_rules! at {
    ($span:expr, $e:expr) => {
        $e.map_err(|m: String| problem(m, $span))?
    };
}

/// A value as a jet: the value and its two derivative parts (zero for a constant).
fn split(v: &Value) -> (Value, Num, Num) {
    match v {
        Value::Jet(j) => (j.value.clone(), j.d1, j.d2),
        other => {
            let zero = Num::zero().like(raw(other).unwrap_or(Num::zero()));
            (other.clone(), zero, zero)
        }
    }
}

fn jet(value: Value, d1: Num, d2: Num) -> Value {
    Value::Jet(Arc::new(Jet { value, d1, d2 }))
}

/// A constant of a numerical method (a tolerance, the golden ratio). It is marked
/// inexact, so the points it leads to may round at the 34th digit like any approximation.
fn dec(text: &str) -> Num {
    Num::Exact(Dec::parse(text).unwrap_or(Dec::ZERO).approximate())
}

fn pi_like(k: Num) -> Num {
    match k {
        Num::Exact(_) => Num::Exact(crate::hp::pi_dec()),
        Num::Approx(_) => Num::Approx(std::f64::consts::PI),
    }
}

/// The chain rule for g = f(u): g1 = f'(u0)·u1, g2 = f'(u0)·u2 + f''(u0)/2·u1².
fn chain(fp: Num, fpp: Num, u1: Num, u2: Num) -> N<(Num, Num)> {
    let g1 = fp.mul(u1)?;
    let g2 = fp.mul(u2)?.add(fpp.half()?.mul(u1.mul(u1)?)?)?;
    Ok((g1, g2))
}

/// f'(u) and f''(u) for the functions with a rule; `value` is f(u).
fn rule(name: &str, u: Num, value: Num) -> Option<N<(Num, Num)>> {
    let one = Num::int(1).like(u);
    let two = Num::int(2).like(u);
    let zero = Num::zero().like(u);
    let derivatives = |f: &dyn Fn() -> N<(Num, Num)>| Some(f());
    match name {
        "sqrt" => derivatives(&|| {
            let fp = one.div(two.mul(value)?)?;
            Ok((fp, fp.neg().div(two.mul(u)?)?))
        }),
        "exp" => Some(Ok((value, value))),
        "log" | "ln" => derivatives(&|| Ok((one.div(u)?, one.div(u.mul(u)?)?.neg()))),
        "log10" | "log2" => derivatives(&|| {
            let base = if name == "log10" { 10 } else { 2 };
            let k = Num::int(base).like(u).ln()?;
            let fp = one.div(u.mul(k)?)?;
            Ok((fp, fp.div(u)?.neg()))
        }),
        "sin" => derivatives(&|| Ok((u.apply(crate::hp::cos, libm::cos)?, value.neg()))),
        "cos" => derivatives(&|| Ok((u.apply(crate::hp::sin, libm::sin)?.neg(), value.neg()))),
        "tan" => derivatives(&|| {
            let sec2 = one.add(value.mul(value)?)?;
            Ok((sec2, two.mul(value)?.mul(sec2)?))
        }),
        "sinh" => derivatives(&|| Ok((u.apply(crate::hp::cosh, libm::cosh)?, value))),
        "cosh" => derivatives(&|| Ok((u.apply(crate::hp::sinh, libm::sinh)?, value))),
        "tanh" => derivatives(&|| {
            let s = one.sub(value.mul(value)?)?;
            Ok((s, two.mul(value)?.mul(s)?.neg()))
        }),
        "asin" | "acos" => derivatives(&|| {
            let w = one.sub(u.mul(u)?)?;
            let fp = one.div(w.sqrt()?)?;
            let fpp = u.mul(fp)?.div(w)?;
            Ok(if name == "asin" {
                (fp, fpp)
            } else {
                (fp.neg(), fpp.neg())
            })
        }),
        "atan" => derivatives(&|| {
            let w = one.add(u.mul(u)?)?;
            Ok((one.div(w)?, two.mul(u)?.div(w.mul(w)?)?.neg()))
        }),
        "asinh" | "acosh" => derivatives(&|| {
            let w = if name == "asinh" {
                u.mul(u)?.add(one)?
            } else {
                u.mul(u)?.sub(one)?
            };
            let fp = one.div(w.sqrt()?)?;
            Ok((fp, u.mul(fp)?.div(w)?.neg()))
        }),
        "atanh" => derivatives(&|| {
            let w = one.sub(u.mul(u)?)?;
            Ok((one.div(w)?, two.mul(u)?.div(w.mul(w)?)?))
        }),
        "erf" | "erfc" => derivatives(&|| {
            // erf' = 2/√π · e^(−u²); erf'' = −2u · erf'
            let fp = two.div(pi_like(u).sqrt()?)?.mul(u.mul(u)?.neg().exp()?)?;
            let fpp = two.mul(u)?.mul(fp)?.neg();
            Ok(if name == "erf" {
                (fp, fpp)
            } else {
                (fp.neg(), fpp.neg())
            })
        }),
        "normal_cdf" => derivatives(&|| {
            let pdf = u.apply(crate::hp::normal_pdf, crate::approx::normal_pdf)?;
            Ok((pdf, u.mul(pdf)?.neg()))
        }),
        "normal_pdf" => derivatives(&|| Ok((u.mul(value)?.neg(), u.mul(u)?.sub(one)?.mul(value)?))),
        "cbrt" => derivatives(&|| {
            // f' = 1/(3c²), f'' = −2/(9c⁵)
            let c2 = value.mul(value)?;
            let fp = one.div(Num::int(3).like(u).mul(c2)?)?;
            let c5 = c2.mul(c2)?.mul(value)?;
            Ok((fp, two.div(Num::int(9).like(u).mul(c5)?)?.neg()))
        }),
        "degrees" => derivatives(&|| Ok((Num::int(180).like(u).div(pi_like(u))?, zero))),
        "radians" => derivatives(&|| Ok((pi_like(u).div(Num::int(180).like(u))?, zero))),
        "abs" => Some(Ok((if u.is_negative() { one.neg() } else { one }, zero))),
        _ => None,
    }
}

impl<'p> Interp<'p, '_> {
    /// `+ - * / ^` where a side carries a derivative.
    pub(crate) fn jet_binary(
        &mut self,
        op: BinaryOp,
        l: Value,
        r: Value,
        l_lit: bool,
        r_lit: bool,
        span: Span,
    ) -> R<Value> {
        let (lv, l1, l2) = split(&l);
        let (rv, r1, r2) = split(&r);
        let value = self.binary(op, lv.clone(), rv.clone(), l_lit, r_lit, span)?;
        let (Some(a0), Some(b0), Some(q0)) = (raw(&lv), raw(&rv), raw(&value)) else {
            return Err(internal(span));
        };
        let (a0, b0) = (a0.like(q0), b0.like(q0));
        let (l1, l2, r1, r2) = (l1.like(q0), l2.like(q0), r1.like(q0), r2.like(q0));
        let parts = || -> N<(Num, Num)> {
            Ok(match op {
                BinaryOp::Add => (l1.add(r1)?, l2.add(r2)?),
                BinaryOp::Subtract => (l1.sub(r1)?, l2.sub(r2)?),
                BinaryOp::Multiply => (
                    l1.mul(b0)?.add(a0.mul(r1)?)?,
                    l2.mul(b0)?.add(l1.mul(r1)?)?.add(a0.mul(r2)?)?,
                ),
                BinaryOp::Divide => {
                    let q1 = l1.sub(q0.mul(r1)?)?.div(b0)?;
                    let q2 = l2.sub(q0.mul(r2)?)?.sub(q1.mul(r1)?)?.div(b0)?;
                    (q1, q2)
                }
                _ if r1.is_zero() && r2.is_zero() => {
                    // u^n with a constant n.
                    let one = Num::int(1).like(q0);
                    let n = b0;
                    let fp = n.mul(a0.pow(n.sub(one)?)?)?;
                    let fpp = n
                        .mul(n.sub(one)?)?
                        .mul(a0.pow(n.sub(Num::int(2).like(q0))?)?)?;
                    chain(fp, fpp, l1, l2)?
                }
                _ => {
                    // a^b = e^h with h = b ln a.
                    let ln_a = a0.ln()?;
                    let h1 = r1.mul(ln_a)?.add(b0.mul(l1)?.div(a0)?)?;
                    let two = Num::int(2).like(q0);
                    let inner = l2.div(a0)?.sub(l1.mul(l1)?.div(two.mul(a0.mul(a0)?)?)?)?;
                    let h2 = r2
                        .mul(ln_a)?
                        .add(r1.mul(l1)?.div(a0)?)?
                        .add(b0.mul(inner)?)?;
                    (q0.mul(h1)?, q0.mul(h2.add(h1.mul(h1)?.half()?)?)?)
                }
            })
        };
        let (d1, d2) = at!(span, parts());
        Ok(jet(value, d1, d2))
    }

    /// A library function where an input carries a derivative. `call` runs the
    /// function on plain values.
    #[allow(clippy::type_complexity)]
    pub(crate) fn jet_library(
        &mut self,
        name: &str,
        values: Vec<Value>,
        call: &mut dyn FnMut(&mut Self, Vec<Value>) -> R<Result<Value, String>>,
        span: Span,
    ) -> R<Result<Value, String>> {
        let base = doll_syntax::display_name(name);
        // One input, with a rule of its own.
        if values.len() == 1
            && let Value::Jet(j) = &values[0]
            && let Some(u) = raw(&j.value)
        {
            let value = match call(self, vec![j.value.clone()])? {
                Ok(v) => v,
                stop => return Ok(stop),
            };
            if let Some(q) = raw(&value)
                && let Some(derivatives) = rule(&base, u.like(q), q)
            {
                let (fp, fpp) = at!(span, derivatives);
                let (g1, g2) = at!(span, chain(fp, fpp, j.d1.like(q), j.d2.like(q)));
                return Ok(Ok(jet(value, g1, g2)));
            }
        }
        if base == "power" {
            return self
                .jet_binary(
                    BinaryOp::Power,
                    values[0].clone(),
                    values[1].clone(),
                    false,
                    false,
                    span,
                )
                .map(Ok);
        }
        // Anything else: a five-point difference along the path of the inputs,
        // u(t) = u0 + u1·t + u2·t².
        let exact = values
            .iter()
            .all(|v| !matches!(raw(v), Some(Num::Approx(_))));
        let h = if exact {
            dec("0.00000001")
        } else {
            Num::Approx(1e-3)
        };
        let mut g = Vec::new();
        for k in [-2, -1, 0, 1, 2] {
            let t = at!(span, h.mul(Num::int(k)));
            let mut args = Vec::new();
            for v in &values {
                args.push(match v {
                    Value::Jet(j) => {
                        let u = raw(&j.value).ok_or_else(|| internal(span))?;
                        let x = at!(
                            span,
                            u.add(at!(span, j.d1.mul(t)))
                                .and_then(|s| s.add(j.d2.mul(t.mul(t)?)?))
                        );
                        like(&j.value, x)
                    }
                    other => other.clone(),
                });
            }
            match call(self, args)? {
                Ok(v) => g.push(v),
                stop => return Ok(stop),
            }
        }
        let value = g[2].clone();
        let Some(n) = g.iter().map(raw).collect::<Option<Vec<Num>>>() else {
            return Err(problem(
                format!("`{base}` gives something that can't be differentiated."),
                span,
            ));
        };
        let parts = || -> N<(Num, Num)> {
            let twelve_h = Num::int(12).mul(h)?;
            let (eight, sixteen) = (Num::int(8), Num::int(16));
            let g1 = n[0]
                .sub(eight.mul(n[1])?)?
                .add(eight.mul(n[3])?)?
                .sub(n[4])?
                .div(twelve_h)?;
            let g2 = n[0]
                .neg()
                .add(sixteen.mul(n[1])?)?
                .sub(Num::int(30).mul(n[2])?)?
                .add(sixteen.mul(n[3])?)?
                .sub(n[4])?
                .div(twelve_h.mul(h)?)?;
            Ok((g1, g2.half()?))
        };
        let (d1, d2) = at!(span, parts());
        Ok(Ok(jet(value, d1, d2)))
    }

    /// Evaluates `e` with each name standing for its value.
    fn with_vars(&mut self, vars: &[(&'p Name, Value)], e: &'p Expr) -> R<Value> {
        let scope: HashMap<&'p str, Slot> = vars
            .iter()
            .map(|(name, value)| {
                (
                    name.text.as_str(),
                    Slot {
                        value: value.clone(),
                        decimals: None,
                    },
                )
            })
            .collect();
        self.scopes.push(scope);
        let result = self.expr(e);
        self.scopes.pop();
        result
    }

    fn with_var(&mut self, var: &'p Name, x: Value, e: &'p Expr) -> R<Value> {
        self.with_vars(&[(var, x)], e)
    }

    /// The value of `e` and its first derivative and half its second derivative by
    /// variable number `seed`.
    pub(crate) fn derivative(
        &mut self,
        e: &'p Expr,
        vars: &[(&'p Name, Value)],
        seed: usize,
        span: Span,
    ) -> R<(Value, Num, Num)> {
        let mut bound = Vec::new();
        for (i, (name, v)) in vars.iter().enumerate() {
            if i == seed {
                let x = raw(v).ok_or_else(|| internal(span))?;
                bound.push((
                    *name,
                    jet(v.clone(), Num::int(1).like(x), Num::zero().like(x)),
                ));
            } else {
                bound.push((*name, v.clone()));
            }
        }
        let result = self.with_vars(&bound, e)?;
        Ok(split(&result))
    }

    /// Wraps a derivative in the kind the type checker worked out: units divide.
    pub(crate) fn derivative_value(e: &Value, x: &Value, d: Num) -> Value {
        let decimal = Value::Decimal(Dec::ZERO);
        match (e, x) {
            _ if d.is_approx() => Value::Approx(d.f()),
            (Value::Money(..), Value::Money(..)) => like(&decimal, d),
            (Value::Money(_, c), _) => like(&Value::Money(Dec::ZERO, c.clone()), d),
            (Value::Percent(_), Value::Percent(_)) => like(&decimal, d),
            (Value::Percent(_), _) => like(&Value::Percent(Dec::ZERO), d),
            _ => like(&decimal, d),
        }
    }

    // ===== integrals =====

    /// The definite integral of `e` by `var`; a limit of `None` is infinite (`from` is
    /// then −∞ and `to` +∞). `Ok(Err(reason))` if the tolerance can't be met.
    pub(crate) fn integral(
        &mut self,
        e: &'p Expr,
        var: &'p Name,
        from: Option<Value>,
        to: Option<Value>,
        tolerance: Option<Num>,
        span: Span,
    ) -> R<Result<Value, String>> {
        // An approximate limit makes the whole integral approximate.
        let template = [&from, &to]
            .into_iter()
            .flatten()
            .find(|v| matches!(v, Value::Approx(_)))
            .or(from.as_ref())
            .or(to.as_ref())
            .cloned()
            .unwrap_or(Value::Decimal(Dec::ZERO));
        let exact = !matches!(raw(&template), Some(Num::Approx(_)));
        let k = if exact { Num::int(0) } else { Num::Approx(0.0) };
        let tol = match tolerance {
            Some(t) => t.like(k),
            None if exact => dec("0.00000000000000000001"),
            None => Num::Approx(1e-12),
        };
        if tol.cmp(Num::zero()) != Ordering::Greater {
            return Err(problem("A tolerance must be above zero.", span));
        }
        let lo = from.as_ref().and_then(raw).map(|n| n.like(k));
        let hi = to.as_ref().and_then(raw).map(|n| n.like(k));
        let (lo, hi, negate) = match (lo, hi) {
            (Some(a), Some(b)) if a.cmp(b) == Ordering::Greater => (Some(b), Some(a), true),
            other => (other.0, other.1, false),
        };
        let one = Num::int(1).like(k);
        let two = Num::int(2).like(k);
        if let (Some(a), Some(b)) = (lo, hi)
            && a.cmp(b) == Ordering::Equal
        {
            let f = self.with_var(var, template.clone(), e)?;
            return Ok(Ok(like(&integral_unit(&f, &template), Num::zero().like(k))));
        }
        // 1 − u and 1 + u, from the gap 1 − |u|.
        let sides = |u: Num, gap: Num| -> N<(Num, Num)> {
            let far = two.sub(gap)?;
            Ok(if u.is_negative() {
                (far, gap)
            } else {
                (gap, far)
            })
        };
        // x = φ(u) on (−1, 1), with weight φ'(u). `gap` is 1 − |u|, worked out without
        // cancellation, so points near a finite end keep all their digits.
        let map = |u: Num, gap: Num| -> N<(Num, Num)> {
            Ok(match (lo, hi) {
                (Some(a), Some(b)) => {
                    let half = b.sub(a)?.half()?;
                    let x = if u.is_negative() {
                        a.add(half.mul(gap)?)?
                    } else {
                        b.sub(half.mul(gap)?)?
                    };
                    (x, half)
                }
                // [a, ∞): x = a + (1 + u) / (1 − u), dx = 2 / (1 − u)²
                (Some(a), None) => {
                    let (minus, plus) = sides(u, gap)?;
                    (a.add(plus.div(minus)?)?, two.div(minus.mul(minus)?)?)
                }
                // (−∞, b]: x = b − (1 − u) / (1 + u), dx = 2 / (1 + u)²
                (None, Some(b)) => {
                    let (minus, plus) = sides(u, gap)?;
                    (b.sub(minus.div(plus)?)?, two.div(plus.mul(plus)?)?)
                }
                // (−∞, ∞): x = u / (1 − u²), dx = (1 + u²) / (1 − u²)²
                (None, None) => {
                    let (minus, plus) = sides(u, gap)?;
                    let w = minus.mul(plus)?;
                    (u.div(w)?, one.add(u.mul(u)?)?.div(w.mul(w)?)?)
                }
            })
        };
        let pi_half = at!(span, pi_like(k).half());
        let max_levels = if exact { 8 } else { 12 };
        let t_max: i64 = if exact { 4 } else { 3 };
        let mut h = one;
        let mut sum = Num::zero().like(k);
        let mut previous: Option<Num> = None;
        let mut unit: Option<Value> = None;
        for level in 0..=max_levels {
            // Level 0 takes every t = j·h; later levels add the odd multiples of the
            // halved step.
            let steps = (t_max as f64 / h.f()).round() as i64;
            let (mut j, stride) = if level == 0 {
                (-steps, 1)
            } else {
                (-steps + 1, 2)
            };
            while j <= steps {
                let t = at!(span, h.mul(Num::int(j).like(k)));
                let node = || -> N<(Num, Num, Num)> {
                    let s = pi_half.mul(t.apply(crate::hp::sinh, libm::sinh)?)?;
                    let c = t.apply(crate::hp::cosh, libm::cosh)?;
                    let u = s.apply(crate::hp::tanh, libm::tanh)?;
                    let cs = s.apply(crate::hp::cosh, libm::cosh)?;
                    // 1 − tanh|s| = 2 / (e^(2|s|) + 1)
                    let gap = two.div(two.mul(s.abs())?.exp()?.add(one)?)?;
                    Ok((u, pi_half.mul(c)?.div(cs.mul(cs)?)?, gap))
                };
                let (u, w, gap) = at!(span, node());
                // Points too close to an end to tell apart add nothing at this precision.
                if gap.cmp(Num::zero()) == Ordering::Greater && !w.is_zero() {
                    let (x, dx) = at!(span, map(u, gap));
                    // A calculation that can't be worked out inside the range (it jumps
                    // to infinity, say) makes the integral fail.
                    let fv = match self.with_var(var, like(&template, x), e) {
                        Ok(v) => v,
                        Err(problem) => {
                            return Ok(Err(format!(
                                "the calculation can't be worked out at {}: {}",
                                like(&template, x),
                                problem.message
                            )));
                        }
                    };
                    let f = raw(&fv).ok_or_else(|| internal(span))?;
                    if unit.is_none() {
                        unit = Some(integral_unit(&fv, &template));
                    }
                    sum = at!(
                        span,
                        f.mul(w).and_then(|a| a.mul(dx)).and_then(|a| sum.add(a))
                    );
                }
                j += stride;
            }
            let estimate = at!(span, sum.mul(h));
            if let Some(p) = previous
                && level >= 3
            {
                let diff = at!(span, estimate.sub(p)).abs();
                let target = if estimate.is_zero() {
                    tol
                } else {
                    at!(span, tol.mul(estimate.abs()))
                };
                if diff.cmp(target) != Ordering::Greater {
                    let v = if negate { estimate.neg() } else { estimate };
                    let unit = unit.unwrap_or_else(|| integral_unit(&template, &template));
                    return Ok(Ok(round_to_tolerance(like(&unit, v), tol)));
                }
            }
            previous = Some(estimate);
            h = at!(span, h.half());
        }
        Ok(Err(
            "the integral didn't settle to the tolerance within Doll's limit on work; the calculation may jump to infinity in the range".into(),
        ))
    }

    // ===== solving =====

    /// left − right at x.
    fn gap(
        &mut self,
        left: &'p Expr,
        right: &'p Expr,
        var: &'p Name,
        x: Value,
        span: Span,
    ) -> R<Num> {
        let l = self.with_var(var, x.clone(), left)?;
        let r = self.with_var(var, x, right)?;
        let (Some(a), Some(b)) = (raw(&l), raw(&r)) else {
            return Err(internal(span));
        };
        Ok(at!(span, a.like(b).sub(b.like(a))))
    }

    pub(crate) fn solve(
        &mut self,
        left: &'p Expr,
        right: &'p Expr,
        var: &'p Name,
        search: &'p Search,
        span: Span,
    ) -> R<Result<Value, String>> {
        match search {
            Search::Between(low, high) => {
                let a_v = self.expr(low)?;
                let b_v = self.expr(high)?;
                let template = if matches!(b_v, Value::Approx(_)) {
                    b_v.clone()
                } else {
                    a_v.clone()
                };
                let (Some(a), Some(b)) = (raw(&a_v), raw(&b_v)) else {
                    return Err(internal(span));
                };
                let (a, b) = (a.like(b), b.like(a));
                self.brent(left, right, var, &template, a, b, span)
            }
            Search::StartingAt(start) => {
                let x0 = self.expr(start)?;
                let template = x0.clone();
                let mut x = raw(&x0).ok_or_else(|| internal(span))?;
                let close = |step: Num, x: Num| match x {
                    Num::Exact(_) => {
                        let scale = if x.abs().cmp(Num::int(1)) == Ordering::Greater {
                            x.abs()
                        } else {
                            Num::int(1)
                        };
                        step.abs().cmp(
                            dec("0.000000000000000000000000000000001")
                                .mul(scale)
                                .unwrap_or(Num::zero()),
                        ) != Ordering::Greater
                    }
                    Num::Approx(v) => step.f().abs() <= 4.0 * f64::EPSILON * v.abs().max(1.0),
                };
                for _ in 0..100 {
                    let xv = like(&template, x);
                    let (lv, l1, _) = self.derivative(left, &[(var, xv.clone())], 0, span)?;
                    let (rv, r1, _) = self.derivative(right, &[(var, xv)], 0, span)?;
                    let (Some(a), Some(b)) = (raw(&lv), raw(&rv)) else {
                        return Err(internal(span));
                    };
                    let fx = at!(span, a.sub(b));
                    let slope = at!(span, l1.sub(r1));
                    if fx.is_zero() {
                        return Ok(Ok(like(&template, x)));
                    }
                    if slope.is_zero() {
                        return Ok(Err(
                            "Newton's method reached a point where the slope is zero".into(),
                        ));
                    }
                    let step = at!(span, fx.div(slope));
                    x = at!(span, x.sub(step));
                    if close(step, x) {
                        return Ok(Ok(like(&template, x)));
                    }
                }
                Ok(Err("Newton's method didn't settle within 100 steps".into()))
            }
        }
    }

    /// Brent's method on left − right between `a` and `b`.
    #[allow(clippy::too_many_arguments)]
    fn brent(
        &mut self,
        left: &'p Expr,
        right: &'p Expr,
        var: &'p Name,
        template: &Value,
        mut a: Num,
        mut b: Num,
        span: Span,
    ) -> R<Result<Value, String>> {
        let mut fa = self.gap(left, right, var, like(template, a), span)?;
        let mut fb = self.gap(left, right, var, like(template, b), span)?;
        if fa.is_zero() {
            return Ok(Ok(like(template, a)));
        }
        if fb.is_zero() {
            return Ok(Ok(like(template, b)));
        }
        if fa.is_negative() == fb.is_negative() {
            return Ok(Err(
                "the two sides aren't equal anywhere between the limits that Doll can find: the same side is larger at both ends".into(),
            ));
        }
        let eps = if a.is_approx() {
            Num::Approx(f64::EPSILON)
        } else {
            dec("0.0000000000000000000000000000000001")
        };
        let (mut c, mut fc) = (b, fb);
        let mut d = at!(span, b.sub(a));
        let mut e = d;
        for _ in 0..400 {
            if fb.is_negative() == fc.is_negative() {
                c = a;
                fc = fa;
                d = at!(span, b.sub(a));
                e = d;
            }
            if fc.abs().cmp(fb.abs()) == Ordering::Less {
                a = b;
                b = c;
                c = a;
                fa = fb;
                fb = fc;
                fc = fa;
            }
            let scale = if b.abs().cmp(Num::int(1)) == Ordering::Greater {
                b.abs()
            } else {
                Num::int(1).like(b)
            };
            let tol = at!(
                span,
                Num::int(2).like(b).mul(eps).and_then(|t| t.mul(scale))
            );
            let m = at!(span, c.sub(b).and_then(|x| x.half()));
            if m.abs().cmp(tol) != Ordering::Greater || fb.is_zero() {
                return Ok(Ok(like(template, b)));
            }
            if e.abs().cmp(tol) != Ordering::Less && fa.abs().cmp(fb.abs()) == Ordering::Greater {
                let interpolate = || -> N<(Num, Num)> {
                    let one = Num::int(1).like(b);
                    let two = Num::int(2).like(b);
                    let s = fb.div(fa)?;
                    if a.cmp(c) == Ordering::Equal {
                        Ok((two.mul(m)?.mul(s)?, one.sub(s)?))
                    } else {
                        let q = fa.div(fc)?;
                        let r = fb.div(fc)?;
                        let p = s.mul(
                            two.mul(m)?
                                .mul(q)?
                                .mul(q.sub(r)?)?
                                .sub(b.sub(a)?.mul(r.sub(one)?)?)?,
                        )?;
                        Ok((p, q.sub(one)?.mul(r.sub(one)?)?.mul(s.sub(one)?)?))
                    }
                };
                let (p, q) = at!(span, interpolate());
                let (p, q) = if p.is_negative() {
                    (p.neg(), q)
                } else {
                    (p, q.neg())
                };
                let three_mq = at!(span, Num::int(3).like(b).mul(m).and_then(|x| x.mul(q)));
                let tq = at!(span, tol.mul(q)).abs();
                let limit1 = at!(span, three_mq.sub(tq));
                let limit2 = at!(span, e.mul(q)).abs();
                let two_p = at!(span, Num::int(2).like(b).mul(p));
                if !q.is_zero()
                    && two_p.cmp(limit1) == Ordering::Less
                    && two_p.cmp(limit2) == Ordering::Less
                {
                    e = d;
                    d = at!(span, p.div(q));
                } else {
                    d = m;
                    e = m;
                }
            } else {
                d = m;
                e = m;
            }
            a = b;
            fa = fb;
            b = if d.abs().cmp(tol) == Ordering::Greater {
                at!(span, b.add(d))
            } else if m.is_negative() {
                at!(span, b.sub(tol))
            } else {
                at!(span, b.add(tol))
            };
            fb = self.gap(left, right, var, like(template, b), span)?;
        }
        Ok(Ok(like(template, b)))
    }

    /// `minimise` and `maximise` within limits: the value of the variable.
    pub(crate) fn optimise(
        &mut self,
        maximise: bool,
        e: &'p Expr,
        var: &'p Name,
        low: &'p Expr,
        high: &'p Expr,
        span: Span,
    ) -> R<Result<Value, String>> {
        let lo_v = self.expr(low)?;
        let hi_v = self.expr(high)?;
        let template = if matches!(hi_v, Value::Approx(_)) {
            hi_v.clone()
        } else {
            lo_v.clone()
        };
        let (Some(lo), Some(hi)) = (raw(&lo_v), raw(&hi_v)) else {
            return Err(internal(span));
        };
        let (lo, hi) = (lo.like(hi), hi.like(lo));
        if lo.cmp(hi) == Ordering::Greater {
            return Ok(Err("the first limit is above the second".into()));
        }
        let f = |me: &mut Self, x: Num| -> R<Num> {
            let v = me.with_var(var, like(&template, x), e)?;
            let n = raw(&v).ok_or_else(|| internal(span))?;
            Ok(if maximise { n.neg() } else { n })
        };
        // Golden section narrows the interval around the best point.
        let ratio = match lo {
            Num::Exact(_) => dec("0.6180339887498948482045868343656381"),
            Num::Approx(_) => Num::Approx(0.618_033_988_749_894_9),
        };
        let (mut a, mut b) = (lo, hi);
        let inner = |a: Num, b: Num| -> N<(Num, Num)> {
            let width = ratio.mul(b.sub(a)?)?;
            Ok((b.sub(width)?, a.add(width)?))
        };
        let (mut c, mut d) = at!(span, inner(a, b));
        let mut fc = f(self, c)?;
        let mut fd = f(self, d)?;
        for _ in 0..90 {
            if fc.cmp(fd) == Ordering::Less {
                b = d;
                d = c;
                fd = fc;
                c = at!(span, inner(a, b)).0;
                fc = f(self, c)?;
            } else {
                a = c;
                c = d;
                fc = fd;
                d = at!(span, inner(a, b)).1;
                fd = f(self, d)?;
            }
        }
        // Newton's method on the exact derivative, while it stays inside the limits.
        let mut x = at!(span, a.add(b).and_then(|s| s.half()));
        for _ in 0..8 {
            let (_, d1, d2) = self.derivative(e, &[(var, like(&template, x))], 0, span)?;
            let second = at!(span, d2.mul(Num::int(2).like(d2)));
            if second.is_zero() {
                break;
            }
            let next = at!(span, d1.div(second).and_then(|s| x.sub(s)));
            if next.cmp(lo) == Ordering::Less || next.cmp(hi) == Ordering::Greater {
                break;
            }
            x = next;
        }
        // An end of the range may be better than any point inside it.
        let mut best = (f(self, x)?, x);
        for end in [lo, hi] {
            let v = f(self, end)?;
            if v.cmp(best.0) == Ordering::Less {
                best = (v, end);
            }
        }
        Ok(Ok(like(&template, best.1)))
    }
}

/// The kind of an integral of `f` by `x`: units multiply.
fn integral_unit(f: &Value, x: &Value) -> Value {
    match (f, x) {
        (Value::Approx(_), _) | (_, Value::Approx(_)) => Value::Approx(0.0),
        (Value::Money(_, c), _) | (_, Value::Money(_, c)) => Value::Money(Dec::ZERO, c.clone()),
        (Value::Percent(_), Value::Percent(_)) => Value::Percent(Dec::ZERO),
        _ => Value::Decimal(Dec::ZERO),
    }
}

/// Integral results keep the digits the tolerance vouches for, plus four, so a result
/// of 9 isn't shown as 8.999999999999999999999999.
fn round_to_tolerance(v: Value, tol: Num) -> Value {
    let (Num::Exact(t), Some(Num::Exact(d))) = (tol, raw(&v)) else {
        return v;
    };
    let tol_places = t.to_plain(0).split_once('.').map_or(0, |(_, f)| f.len()) as i64;
    let whole_digits = d
        .round(0, Rounding::Down)
        .to_plain(0)
        .trim_start_matches('-')
        .len() as i64;
    let places = (tol_places + 4 - whole_digits.max(1) + 1).clamp(0, 33) as u32;
    like(&v, Num::Exact(d.round(places, Rounding::HalfEven)))
}
