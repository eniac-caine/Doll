//! Strategies, their limits, backtests and tick sizes (Doll 0.11).
//!
//! A strategy decides with `buy` and `sell`; its orders are collected while it runs and
//! then checked against its limits in order, so the same orders are refused in a
//! backtest and live. A backtest feeds a strategy the bars one at a time: it only ever
//! sees bars that have already closed, and its orders fill on the next bar.

use crate::decimal::{Dec, Rounding};
use crate::stdlib::Stop;
use crate::value::{Record, Value};
use crate::{Interp, R, Slot, arith_error, internal, problem};
use doll_syntax::Span;
use doll_syntax::ast::{Block, Param, Side};
use doll_syntax::library::tagged;
use std::collections::HashMap;
use std::sync::Arc;

/// An order a strategy placed while deciding.
pub(crate) struct Order {
    side: Side,
    quantity: i64,
    price: Option<(Dec, Arc<str>)>,
    span: Span,
}

/// What a strategy has done so far while deciding.
#[derive(Default)]
pub(crate) struct Run {
    orders: Vec<Order>,
    position: Option<i64>,
    order: Option<i64>,
    loss: Option<(Dec, Arc<str>)>,
}

fn record(name: &str, fields: Vec<(&str, Value)>) -> Value {
    Value::Record(Arc::new(Record {
        name: Arc::from(tagged(name, "market").as_str()),
        fields: fields.into_iter().map(|(n, v)| (Arc::from(n), v)).collect(),
    }))
}

fn side_value(side: Side) -> Value {
    let option = match side {
        Side::Buy => "buying",
        Side::Sell => "selling",
    };
    Value::Choice(Arc::from(tagged(option, "market").as_str()))
}

fn list(items: Vec<Value>) -> Value {
    Value::List(Arc::new(items))
}

impl Order {
    fn value(&self) -> Value {
        record(
            "Order",
            vec![
                ("side", side_value(self.side)),
                ("quantity", Value::Whole(self.quantity)),
                (
                    "price",
                    match &self.price {
                        Some((d, c)) => Value::Money(*d, c.clone()),
                        None => Value::Missing,
                    },
                ),
            ],
        )
    }

    fn signed(&self) -> i64 {
        match self.side {
            Side::Buy => self.quantity,
            Side::Sell => -self.quantity,
        }
    }
}

fn field<'v>(r: &'v Record, name: &str, span: Span) -> R<&'v Value> {
    r.get(name).ok_or_else(|| internal(span))
}

fn whole(v: &Value, span: Span) -> R<i64> {
    match v {
        Value::Whole(n) => Ok(*n),
        Value::Decimal(d) => d.to_i64().ok_or_else(|| internal(span)),
        _ => Err(internal(span)),
    }
}

fn money(v: &Value, span: Span) -> R<(Dec, Arc<str>)> {
    match v {
        Value::Money(d, c) => Ok((*d, c.clone())),
        _ => Err(internal(span)),
    }
}

fn number(v: &Value, span: Span) -> R<Dec> {
    match v {
        Value::Decimal(d) => Ok(*d),
        Value::Whole(n) => Ok(Dec::from_i64(*n)),
        _ => Err(internal(span)),
    }
}

fn shown(d: Dec, c: &Arc<str>) -> String {
    Value::Money(d, c.clone()).to_string()
}

/// Whether going from `held` to `after` makes the position smaller without turning it
/// around.
fn reduces(held: i64, after: i64) -> bool {
    (after == 0 || after.signum() == held.signum()) && after.unsigned_abs() < held.unsigned_abs()
}

impl<'p> Interp<'p, '_> {
    /// `buy quantity [at price];` or `sell …`
    pub(crate) fn place(
        &mut self,
        side: Side,
        quantity: Value,
        price: Option<Value>,
        span: Span,
    ) -> R<()> {
        let quantity = self.whole_of(&quantity, span, side.word())?;
        let price = match price {
            Some(Value::Money(d, c)) => Some((d, c)),
            Some(_) => return Err(internal(span)),
            None => None,
        };
        let run = self.strategy.as_mut().ok_or_else(|| internal(span))?;
        run.orders.push(Order {
            side,
            quantity,
            price,
            span,
        });
        Ok(())
    }

    /// `limit position to 100;`
    pub(crate) fn set_limit(&mut self, what: &str, value: Value, span: Span) -> R<()> {
        let above_zero = match &value {
            Value::Whole(n) => *n > 0,
            Value::Decimal(d) | Value::Money(d, _) => !d.is_zero() && !d.is_negative(),
            _ => return Err(internal(span)),
        };
        if !above_zero {
            return Err(problem(
                format!("A limit must be above zero, but this is {value}."),
                span,
            ));
        }
        let run = self.strategy.as_mut().ok_or_else(|| internal(span))?;
        match what {
            "position" => run.position = Some(whole(&value, span)?),
            "order" => run.order = Some(whole(&value, span)?),
            "loss" => run.loss = Some(money(&value, span)?),
            _ => return Err(internal(span)),
        }
        Ok(())
    }

    /// Runs a strategy's body with its inputs in `scope`, then checks its orders against
    /// its limits and the `position` it was given.
    pub(crate) fn run_strategy(
        &mut self,
        body: &'p Block,
        scope: HashMap<&'p str, Slot>,
        position: &Value,
        span: Span,
    ) -> R<Value> {
        let saved = std::mem::replace(&mut self.scopes, vec![scope]);
        let saved_capture = self.capture.take();
        let saved_run = self.strategy.replace(Run::default());
        self.formula_depth += 1;
        let flow = self.statements(&body.statements);
        self.formula_depth -= 1;
        let run = std::mem::replace(&mut self.strategy, saved_run).unwrap_or_default();
        self.capture = saved_capture;
        self.scopes = saved;
        flow?;
        decide(run, position, span)
    }

    /// The inputs of a strategy, ready to run it.
    fn strategy_scope(params: &'p [Param], bars: Value, position: Value) -> HashMap<&'p str, Slot> {
        params
            .iter()
            .zip([bars, position])
            .map(|(p, value)| {
                (
                    p.name.text.as_str(),
                    Slot {
                        value,
                        decimals: None,
                    },
                )
            })
            .collect()
    }

    /// `backtest strategy over bars for instrument starting with cash`
    pub(crate) fn backtest(
        &mut self,
        strategy: &str,
        bars: Value,
        instrument: Value,
        cash: Value,
        span: Span,
    ) -> R<Value> {
        let (params, body, _) = *self.formulas.get(strategy).ok_or_else(|| internal(span))?;
        let Value::List(bars) = bars else {
            return Err(internal(span));
        };
        let Value::Record(instrument) = instrument else {
            return Err(internal(span));
        };
        let (start, currency) = money(&cash, span)?;
        let (tick, _) = money(field(&instrument, "tick", span)?, span)?;
        let multiplier = number(field(&instrument, "multiplier", span)?, span)?;
        let (commission, _) = money(field(&instrument, "commission", span)?, span)?;
        if tick.is_zero() || tick.is_negative() {
            return Err(problem(
                format!(
                    "The instrument's tick must be above zero, but it is {}.",
                    shown(tick, &currency)
                ),
                span,
            ));
        }
        let m = |d: Dec| Value::Money(d, currency.clone());
        let ar = |r: Result<Dec, crate::ArithError>| r.map_err(|e| arith_error(e, span));

        let mut book = Book {
            cash: start,
            quantity: 0,
            average: Dec::from_i64(0),
            multiplier,
            commission,
            fills: Vec::new(),
        };
        let mut pending: Vec<Value> = Vec::new();
        let mut equity: Vec<Value> = Vec::with_capacity(bars.len());
        let mut peak = start;
        let mut drawdown = Dec::from_i64(0);
        let mut refused = 0i64;
        let mut finish = start;
        let mut last_time: Option<i64> = None;

        for (t, bar) in bars.iter().enumerate() {
            let Value::Record(bar) = bar else {
                return Err(internal(span));
            };
            let time = match field(bar, "time", span)? {
                Value::Time(n) => *n,
                _ => return Err(internal(span)),
            };
            if let Some(prev) = last_time
                && time <= prev
            {
                return Err(problem(
                    format!(
                        "Bar {} is at {}, which isn't after bar {t}: bars must be in time order.",
                        t + 1,
                        Value::Time(time)
                    ),
                    span,
                )
                .with_help("sort them first, with `bars sorted by time`"));
            }
            last_time = Some(time);
            let price = |name: &str| -> R<Dec> { Ok(money(field(bar, name, span)?, span)?.0) };
            let (open, high, low, close) = (
                price("open")?,
                price("high")?,
                price("low")?,
                price("close")?,
            );

            // Orders placed on the bar before fill on this one.
            for order in pending.drain(..) {
                let Value::Record(o) = &order else {
                    return Err(internal(span));
                };
                let buying = matches!(field(o, "side", span)?, Value::Choice(c) if doll_syntax::display_name(c) == "buying");
                let quantity = whole(field(o, "quantity", span)?, span)?;
                let at = match field(o, "price", span)? {
                    Value::Missing => Some(open),
                    Value::Money(limit, _) => {
                        let on_tick = ar(limit.checked_div(tick))?.is_integer();
                        if !on_tick {
                            refused += 1;
                            None
                        } else if buying && low.compare(*limit).is_le() {
                            Some(if open.compare(*limit).is_lt() {
                                open
                            } else {
                                *limit
                            })
                        } else if !buying && high.compare(*limit).is_ge() {
                            Some(if open.compare(*limit).is_gt() {
                                open
                            } else {
                                *limit
                            })
                        } else {
                            None
                        }
                    }
                    _ => return Err(internal(span)),
                };
                if let Some(at) = at {
                    book.fill(time, buying, quantity, at, &currency, span)?;
                }
            }

            let value = ar(book
                .cash
                .checked_add(ar(
                    ar(Dec::from_i64(book.quantity).checked_mul(close))?.checked_mul(multiplier)
                )?))?;
            equity.push(m(value));
            finish = value;
            if value.compare(peak).is_gt() {
                peak = value;
            }
            if !peak.is_zero() && !peak.is_negative() {
                let fall = ar(ar(peak.checked_sub(value))?.checked_div(peak))?;
                if fall.compare(drawdown).is_gt() {
                    drawdown = fall;
                }
            }

            // Orders on the last bar would have no bar to fill on.
            if t + 1 == bars.len() {
                break;
            }
            let position = record(
                "Position",
                vec![
                    ("quantity", Value::Whole(book.quantity)),
                    ("average_price", m(book.average)),
                    ("profit", m(ar(value.checked_sub(start))?)),
                ],
            );
            let so_far = Value::List(Arc::new(bars[..=t].to_vec()));
            let scope = Self::strategy_scope(params, so_far, position.clone());
            let Value::Record(decision) = self.run_strategy(body, scope, &position, span)? else {
                return Err(internal(span));
            };
            if let Value::List(r) = field(&decision, "refused", span)? {
                refused += r.len() as i64;
            }
            if let Value::List(orders) = field(&decision, "orders", span)? {
                pending.extend(orders.iter().cloned());
            }
        }

        let profit = ar(finish.checked_sub(start))?;
        let growth = if start.is_zero() {
            Dec::from_i64(0)
        } else {
            ar(profit.checked_div(start))?
        };
        Ok(record(
            "Backtest",
            vec![
                ("start", m(start)),
                ("finish", m(finish)),
                ("profit", m(profit)),
                ("growth", Value::Percent(growth)),
                ("drawdown", Value::Percent(drawdown)),
                ("fills", list(book.fills)),
                ("equity", list(equity)),
                ("refused", Value::Whole(refused)),
            ],
        ))
    }
}

/// The account of a backtest.
struct Book {
    cash: Dec,
    quantity: i64,
    average: Dec,
    multiplier: Dec,
    commission: Dec,
    fills: Vec<Value>,
}

impl Book {
    fn fill(
        &mut self,
        time: i64,
        buying: bool,
        quantity: i64,
        price: Dec,
        currency: &Arc<str>,
        span: Span,
    ) -> R<()> {
        let ar = |r: Result<Dec, crate::ArithError>| r.map_err(|e| arith_error(e, span));
        let signed = if buying { quantity } else { -quantity };
        let commission = ar(self.commission.checked_mul(Dec::from_i64(quantity)))?;
        let paid = ar(ar(Dec::from_i64(signed).checked_mul(price))?.checked_mul(self.multiplier))?;
        self.cash = ar(ar(self.cash.checked_sub(paid))?.checked_sub(commission))?;
        let held = self.quantity;
        let after = held.checked_add(signed).ok_or_else(|| internal(span))?;
        self.average = if held == 0 || held.signum() == signed.signum() {
            // Adding to the position: the average price of everything held.
            let before = ar(self.average.checked_mul(Dec::from_i64(held.abs())))?;
            let added = ar(price.checked_mul(Dec::from_i64(quantity)))?;
            ar(ar(before.checked_add(added))?.checked_div(Dec::from_i64(after.abs())))?
        } else if after == 0 {
            Dec::from_i64(0)
        } else if after.signum() == held.signum() {
            self.average
        } else {
            // Turned around: what is held now was all bought or sold at this price.
            price
        };
        self.quantity = after;
        self.fills.push(record(
            "Fill",
            vec![
                ("time", Value::Time(time)),
                (
                    "side",
                    side_value(if buying { Side::Buy } else { Side::Sell }),
                ),
                ("quantity", Value::Whole(quantity)),
                ("price", Value::Money(price, currency.clone())),
                ("commission", Value::Money(commission, currency.clone())),
            ],
        ));
        Ok(())
    }
}

/// Checks a strategy's orders, in order, against its limits and `position`, and makes
/// its `Decision`.
fn decide(run: Run, position: &Value, span: Span) -> R<Value> {
    let Value::Record(p) = position else {
        return Err(internal(span));
    };
    let mut held = whole(field(p, "quantity", span)?, span)?;
    let (profit, currency) = money(field(p, "profit", span)?, span)?;
    if let Some((_, c)) = &run.loss
        && *c != currency
    {
        return Err(problem(
            format!("The loss limit is in {c}, but the position is in {currency}."),
            span,
        ));
    }
    let mut orders = Vec::new();
    let mut refused = Vec::new();
    for o in &run.orders {
        if let Some((_, c)) = &o.price
            && *c != currency
        {
            return Err(problem(
                format!("This price is in {c}, but the position is in {currency}."),
                o.span,
            ));
        }
        let after = held.saturating_add(o.signed());
        let smaller = reduces(held, after);
        let reason = if o.quantity <= 0 {
            Some(format!(
                "The quantity must be above zero, but this is {}.",
                o.quantity
            ))
        } else if let Some(n) = run.order
            && o.quantity > n
        {
            Some(format!(
                "This order is for {}, above the order limit of {n}.",
                o.quantity
            ))
        } else if let Some(n) = run.position
            && after.unsigned_abs() > n.unsigned_abs()
            && !smaller
        {
            Some(format!(
                "This order would make the position {after}, beyond the position limit of {n}."
            ))
        } else if let Some((limit, c)) = &run.loss
            && !smaller
            && profit.negate().compare(*limit).is_ge()
        {
            Some(format!(
                "The loss is {}, at or beyond the loss limit of {}: only orders that make the position smaller are allowed.",
                shown(profit.negate(), &currency),
                shown(*limit, c)
            ))
        } else {
            None
        };
        match reason {
            None => {
                held = after;
                orders.push(o.value());
            }
            Some(reason) => refused.push(record(
                "Refusal",
                vec![
                    ("order", o.value()),
                    ("reason", Value::Text(Arc::from(reason.as_str()))),
                ],
            )),
        }
    }
    Ok(record(
        "Decision",
        vec![("orders", list(orders)), ("refused", list(refused))],
    ))
}

// ===== functions of module `market` =====

type L<T> = Result<T, Stop>;

fn amount(v: &Value) -> L<Dec> {
    match v {
        Value::Decimal(d) | Value::Money(d, _) | Value::Percent(d) => Ok(*d),
        Value::Whole(n) => Ok(Dec::from_i64(*n)),
        Value::Approx(x) => Dec::from_f64(*x).ok_or_else(|| format!("{x} isn't a price.")),
        _ => Err(
            "Doll reached a calculation it can't do. This is a bug in Doll; please report it."
                .into(),
        ),
    }
}

/// `price / tick`, after checking the tick.
fn in_ticks(price: Dec, tick: Dec) -> L<Dec> {
    if tick.is_zero() || tick.is_negative() {
        return Err(format!(
            "A tick must be above zero, but this is {}.",
            tick.to_plain(0)
        ));
    }
    price
        .checked_div(tick)
        .map_err(|_| "This result is too large to hold exactly.".to_string())
}

/// `value` with the amount `d`, keeping its currency.
fn like(value: &Value, d: Dec) -> Value {
    match value {
        Value::Money(_, c) => Value::Money(d, c.clone()),
        Value::Percent(_) => Value::Percent(d),
        Value::Approx(_) => Value::Approx(d.to_f64()),
        _ => Value::Decimal(d),
    }
}

pub(crate) fn call(name: &str, a: &[Value]) -> L<Value> {
    let arg = |i: usize| {
        a.get(i)
            .ok_or_else(|| "missing input".to_string())
            .and_then(amount)
    };
    let times = |n: Dec, tick: Dec| {
        n.checked_mul(tick)
            .map_err(|_| "This result is too large to hold exactly.".to_string())
    };
    match name {
        "round_to_tick" | "tick_below" | "tick_above" => {
            let (price, tick) = (arg(0)?, arg(1)?);
            let n = in_ticks(price, tick)?;
            let down = n.round(0, Rounding::Down);
            let n = match name {
                "round_to_tick" => n.round(0, Rounding::HalfEven),
                // Toward lower prices, also below zero.
                "tick_below" if n.is_negative() && !n.is_integer() => down
                    .checked_sub(Dec::from_i64(1))
                    .map_err(|_| "too large".to_string())?,
                "tick_below" => down,
                _ if !n.is_negative() && !n.is_integer() => down
                    .checked_add(Dec::from_i64(1))
                    .map_err(|_| "too large".to_string())?,
                _ => down,
            };
            Ok(like(&a[0], times(n, tick)?))
        }
        "on_tick" => {
            let n = in_ticks(arg(0)?, arg(1)?)?;
            Ok(Value::YesNo(n.is_integer()))
        }
        "ticks_between" => {
            let (from, to, tick) = (arg(0)?, arg(1)?, arg(2)?);
            let gap = to.checked_sub(from).map_err(|_| "too large".to_string())?;
            let n = in_ticks(gap, tick)?;
            if !n.is_integer() {
                return Err(format!(
                    "The gap from {} to {} isn't a whole number of ticks of {}.",
                    a[0], a[1], a[2]
                ));
            }
            n.to_i64()
                .map(Value::Whole)
                .ok_or_else(|| "This is too many ticks for a whole number.".to_string())
        }
        _ => Err(
            "Doll reached a calculation it can't do. This is a bug in Doll; please report it."
                .into(),
        ),
    }
}
