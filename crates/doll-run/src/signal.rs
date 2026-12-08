//! The phrases of module `signal` (Doll 0.4). Every step goes through Doll's own
//! arithmetic, so `decimal` series are exact and money keeps its currency.

use crate::decimal::Dec;
use crate::value::Value;
use crate::{Interp, R, internal, problem};
use doll_syntax::Span;
use doll_syntax::ast::{BinaryOp, Expr, SignalOp};
use std::sync::Arc;

impl<'p> Interp<'p, '_> {
    fn series(&mut self, e: &'p Expr) -> R<Arc<Vec<Value>>> {
        match self.expr(e)? {
            Value::List(items) => Ok(items),
            _ => Err(internal(e.span)),
        }
    }

    fn sum_of(&mut self, items: impl Iterator<Item = Value>, span: Span) -> R<Option<Value>> {
        let mut total: Option<Value> = None;
        for v in items {
            total = Some(match total {
                None => v,
                Some(t) => self.binary(BinaryOp::Add, t, v, false, false, span)?,
            });
        }
        Ok(total)
    }

    /// The full discrete convolution of `a` and `b`.
    fn convolve(&mut self, a: &[Value], b: &[Value], span: Span) -> R<Vec<Value>> {
        if a.is_empty() || b.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(a.len() + b.len() - 1);
        for k in 0..a.len() + b.len() - 1 {
            let mut terms = Vec::new();
            for (i, x) in a.iter().enumerate() {
                if k >= i && k - i < b.len() {
                    terms.push(self.binary(
                        BinaryOp::Multiply,
                        x.clone(),
                        b[k - i].clone(),
                        false,
                        false,
                        span,
                    )?);
                }
            }
            out.push(
                self.sum_of(terms.into_iter(), span)?
                    .ok_or_else(|| internal(span))?,
            );
        }
        Ok(out)
    }

    pub(crate) fn signal(&mut self, op: SignalOp, args: &'p [Expr], span: Span) -> R<Value> {
        let x = self.series(&args[0])?;
        let list = |v: Vec<Value>| Value::List(Arc::new(v));
        Ok(match op {
            SignalOp::Convolve => {
                let b = self.series(&args[1])?;
                list(self.convolve(&x, &b, span)?)
            }
            SignalOp::ConvolveSame => {
                let b = self.series(&args[1])?;
                let full = self.convolve(&x, &b, span)?;
                let start = (b.len().saturating_sub(1)) / 2;
                list(full.into_iter().skip(start).take(x.len()).collect())
            }
            SignalOp::Correlate => {
                // Cross-correlation is convolution with the second series reversed.
                let b = self.series(&args[1])?;
                let reversed: Vec<Value> = b.iter().rev().cloned().collect();
                list(self.convolve(&x, &reversed, span)?)
            }
            SignalOp::MovingAverage => {
                let n = self.count(&args[1], "moving average of … over")?;
                if n < 1 {
                    return Err(problem(
                        format!("A moving average needs at least 1 item, but this is {n}."),
                        args[1].span,
                    ));
                }
                let n = n as usize;
                let mut out = Vec::new();
                if n <= x.len() {
                    for start in 0..=x.len() - n {
                        let total = self
                            .sum_of(x[start..start + n].iter().cloned(), span)?
                            .ok_or_else(|| internal(span))?;
                        let count = Value::Decimal(Dec::from_i64(n as i64));
                        out.push(self.binary(BinaryOp::Divide, total, count, false, true, span)?);
                    }
                }
                list(out)
            }
            SignalOp::ExponentialAverage => {
                let w = self.expr(&args[1])?;
                let weight = match &w {
                    Value::Percent(d) | Value::Decimal(d) => *d,
                    _ => return Err(internal(span)),
                };
                if weight.is_negative()
                    || weight.is_zero()
                    || weight.compare(Dec::from_i64(1)) == std::cmp::Ordering::Greater
                {
                    return Err(problem(
                        "The weight must be above 0 and at most 1 (100%).",
                        args[1].span,
                    ));
                }
                let keep = Dec::from_i64(1)
                    .checked_sub(weight)
                    .map_err(|_| internal(span))?;
                let mut out: Vec<Value> = Vec::with_capacity(x.len());
                for (i, v) in x.iter().enumerate() {
                    let v = match v {
                        Value::Whole(n) => Value::Decimal(Dec::from_i64(*n)),
                        other => other.clone(),
                    };
                    let next = if i == 0 {
                        v
                    } else {
                        let a = self.binary(
                            BinaryOp::Multiply,
                            v,
                            Value::Decimal(weight),
                            false,
                            true,
                            span,
                        )?;
                        let b = self.binary(
                            BinaryOp::Multiply,
                            out[i - 1].clone(),
                            Value::Decimal(keep),
                            false,
                            true,
                            span,
                        )?;
                        self.binary(BinaryOp::Add, a, b, false, false, span)?
                    };
                    out.push(next);
                }
                list(out)
            }
            SignalOp::Difference => {
                let mut out = Vec::new();
                for w in x.windows(2) {
                    out.push(self.binary(
                        BinaryOp::Subtract,
                        w[1].clone(),
                        w[0].clone(),
                        false,
                        false,
                        span,
                    )?);
                }
                list(out)
            }
            SignalOp::CumulativeTotal => {
                let mut out: Vec<Value> = Vec::with_capacity(x.len());
                for v in x.iter() {
                    let next = match out.last() {
                        None => v.clone(),
                        Some(t) => {
                            self.binary(BinaryOp::Add, t.clone(), v.clone(), false, false, span)?
                        }
                    };
                    out.push(next);
                }
                list(out)
            }
            SignalOp::Lag => {
                let n = self.count(&args[1], "lag … by")?;
                if n < 0 {
                    return Err(problem(
                        format!("A lag must be 0 or more, but this is {n}."),
                        args[1].span,
                    ));
                }
                let n = (n as usize).min(x.len());
                let mut out = vec![Value::Missing; n];
                out.extend(x.iter().take(x.len() - n).cloned());
                list(out)
            }
        })
    }
}
