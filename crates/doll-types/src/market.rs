//! Strategies and backtests (Doll 0.11).
//!
//! A `strategy` is a formula with a fixed shape: it takes the bars so far and the
//! current position, and decides with `buy` and `sell` instead of answering. Its
//! `limit` lines, at the top, are checked every time it decides, so a backtest and live
//! trading refuse the same orders. `backtest s over bars for instrument starting with
//! cash` runs a strategy over past bars.

use super::{Checker, FormulaDef, Lit, Val};
use crate::{Currency, Ty};
use doll_syntax::Span;
use doll_syntax::ast::{Expr, ExprKind, Name, Side, StmtKind};
use doll_syntax::library::tagged;

const SHAPE: &str = "write `strategy name(bars as list of Bar, position as Position) { … }`";

/// The name a record of module `market` has inside a program.
pub(crate) fn market(name: &str) -> String {
    tagged(name, "market")
}

impl<'p> Checker<'p> {
    fn in_strategy(&self) -> bool {
        self.formula.as_ref().is_some_and(|f| f.strategy)
    }

    /// A record of module `market` in `currency`, as `resolve` would give it.
    fn market_record(&self, name: &str, currency: Option<Currency>) -> Ty {
        let name = market(name);
        let has_money = self.records.get(&name).is_some_and(|r| r.has_money);
        Ty::Record {
            name,
            currency: if has_money { currency } else { None },
        }
    }

    /// What a strategy gives when called with inputs of kinds `tys`: a `Decision` in the
    /// currency of its position.
    pub(crate) fn decision(&self, tys: &[Ty]) -> Ty {
        let currency = match tys.get(1) {
            Some(Ty::Record { currency, .. }) => currency.clone(),
            _ => Some(Currency::Input),
        };
        self.market_record("Decision", currency)
    }

    /// Checks a strategy's inputs and the `limit` lines at its top, once, where it is
    /// defined.
    pub(crate) fn strategy_shape(&mut self, def: FormulaDef<'p>) {
        let wanted = [
            Ty::List(Box::new(self.market_record("Bar", Some(Currency::Input)))),
            self.market_record("Position", Some(Currency::Input)),
        ];
        let mut ok = def.params.len() == 2;
        if ok {
            for (want, p) in wanted.iter().zip(def.params) {
                let got = p.ty.as_ref().map(|t| self.resolve(t, &Currency::Input));
                ok &= got.as_ref() == Some(want);
            }
        }
        if !ok {
            self.problem_help(
                "A strategy takes two inputs: the bars so far, as a `list of Bar`, and the current `Position`.",
                def.name.span,
                SHAPE,
            );
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut started = false;
        for stmt in &def.body.statements {
            let StmtKind::Limit { what, value } = &stmt.kind else {
                started = true;
                continue;
            };
            if started {
                self.problem_help(
                    "Limits go at the top of a strategy, before anything else.",
                    stmt.span,
                    "move this line up, so anyone reading the strategy sees its limits first",
                );
            }
            if seen.contains(&what.text.as_str()) {
                self.problem(
                    format!("The {} is already limited above.", what.text),
                    what.span,
                );
            }
            seen.push(&what.text);
            if !matches!(value.kind, ExprKind::Number(_) | ExprKind::Money { .. }) {
                self.problem_help(
                    "A limit must be written out, such as `100` or `5_000 USD`.",
                    value.span,
                    "limits are fixed when the strategy is written, so the same limits apply in a backtest and live",
                );
            }
        }
    }

    /// `buy quantity [at price];` or `sell …`
    pub(crate) fn order(
        &mut self,
        side: Side,
        quantity: &'p Expr,
        price: Option<&'p Expr>,
        span: Span,
    ) {
        let word = side.word();
        if !self.in_strategy() {
            self.problem_help(
                format!("`{word}` can only be used inside a strategy."),
                span,
                SHAPE,
            );
        } else if self.parallel.is_some() {
            self.problem(
                format!(
                    "A strategy can't `{word}` inside a loop that runs at the same time: its orders must come one after another."
                ),
                span,
            );
        }
        let q = self.expr(quantity);
        let q = self.present(q, quantity.span);
        if !(matches!(q.ty, Ty::Whole | Ty::Unknown) || q.lit == Lit::Int) {
            self.problem_help(
                format!(
                    "The quantity to {word} must be a whole number, but this is {}.",
                    q.ty.describe()
                ),
                quantity.span,
                "write a whole number such as `10`, or use `… as whole`",
            );
        }
        if let Some(p) = price {
            let v = self.expr(p);
            let v = self.present(v, p.span);
            if !matches!(v.ty, Ty::Money(_) | Ty::Unknown) {
                self.problem_help(
                    format!(
                        "The price to {word} at must be money, but this is {}.",
                        v.ty.describe()
                    ),
                    p.span,
                    format!("write `{word} 10 at 182.40 USD;`, or leave out `at …` to {word} at the market"),
                );
            }
        }
    }

    /// `limit position to 100;`
    pub(crate) fn limit(&mut self, what: &Name, value: &'p Expr, span: Span) {
        if !self.in_strategy() {
            self.problem_help(
                "`limit` can only be used at the top of a strategy.",
                span,
                SHAPE,
            );
        } else if self.scopes.len() > 1 {
            self.problem_help(
                "Limits go at the top of a strategy, not inside a block.",
                span,
                "a limit always applies, so it can't depend on a condition",
            );
        }
        let v = self.expr(value);
        if what.text == "loss" {
            if !matches!(v.ty, Ty::Money(_) | Ty::Unknown) {
                self.problem_help(
                    format!(
                        "The loss limit must be money, but this is {}.",
                        v.ty.describe()
                    ),
                    value.span,
                    "write `limit loss to 5_000 USD;`",
                );
            }
        } else if !(matches!(v.ty, Ty::Whole | Ty::Unknown) || v.lit == Lit::Int) {
            self.problem_help(
                format!(
                    "The {} limit must be a whole number, but this is {}.",
                    what.text,
                    v.ty.describe()
                ),
                value.span,
                format!("write `limit {} to 100;`", what.text),
            );
        }
    }

    /// `answer` and `fail` have no place in a strategy.
    pub(crate) fn strategy_answers(&mut self, span: Span, word: &str) -> bool {
        if !self.in_strategy() {
            return false;
        }
        self.problem_help(
            format!("A strategy can't `{word}`: it decides with `buy` and `sell`."),
            span,
            "when there is nothing to do, a strategy simply doesn't buy or sell",
        );
        true
    }

    /// `backtest strategy over bars for instrument starting with cash`
    pub(crate) fn backtest(
        &mut self,
        strategy: &Name,
        bars: &'p Expr,
        instrument: &'p Expr,
        cash: &'p Expr,
    ) -> Val {
        let b = self.expr(bars);
        let b = self.present(b, bars.span);
        let i = self.expr(instrument);
        let i = self.present(i, instrument.span);
        let c = self.expr(cash);
        let c = self.present(c, cash.span);

        let Some(def) = self.formulas.get(strategy.text.as_str()).copied() else {
            self.problem(
                format!("There's no strategy called `{}`.", strategy.text),
                strategy.span,
            );
            return Val::unknown();
        };
        if !def.strategy {
            self.problem_help(
                format!("`{}` is a formula, not a strategy.", strategy.text),
                strategy.span,
                "a backtest runs a `strategy`, which decides with `buy` and `sell`",
            );
            return Val::unknown();
        }
        if self.stack.contains(&strategy.text) {
            self.problem(
                format!("`{}` can't backtest itself.", strategy.text),
                strategy.span,
            );
            return Val::unknown();
        }

        let mut currencies: Vec<(Currency, Span)> = Vec::new();
        let mut ok = true;
        match &b.ty {
            Ty::Unknown => {}
            Ty::List(inner) if matches!(&**inner, Ty::Record { name, .. } if *name == market("Bar")) => {
                if let Some(c) = inner.currency() {
                    currencies.push((c.clone(), bars.span));
                }
            }
            other => {
                self.problem_help(
                    format!(
                        "A backtest runs over a list of `Bar`, but this is {}.",
                        other.describe()
                    ),
                    bars.span,
                    "read the bars with `read from \"bars.csv\" as Bar in USD or stop`",
                );
                ok = false;
            }
        }
        match &i.ty {
            Ty::Unknown => {}
            Ty::Record { name, .. } if *name == market("Instrument") => {
                if let Some(c) = i.ty.currency() {
                    currencies.push((c.clone(), instrument.span));
                }
            }
            other => {
                self.problem_help(
                    format!("A backtest needs an `Instrument`, but this is {}.", other.describe()),
                    instrument.span,
                    "make one with `Instrument with symbol \"ES\", tick 0.25 USD, multiplier 50, commission 2 USD`",
                );
                ok = false;
            }
        }
        match &c.ty {
            Ty::Unknown => {}
            Ty::Money(cur) => currencies.push((cur.clone(), cash.span)),
            other => {
                self.problem_help(
                    format!(
                        "A backtest starts with money, but this is {}.",
                        other.describe()
                    ),
                    cash.span,
                    "write `starting with 100_000 USD`",
                );
                ok = false;
            }
        }
        if let Some((first, _)) = currencies.first().cloned() {
            for (cur, span) in &currencies[1..] {
                if *cur != first {
                    self.problem(
                        format!(
                            "The bars, the instrument and the starting money must be in one currency, but this is in {} and an earlier one is in {}.",
                            cur.name(),
                            first.name()
                        ),
                        *span,
                    );
                    ok = false;
                }
            }
        }
        if !ok {
            return Val::unknown();
        }
        let currency = currencies
            .last()
            .map_or(Currency::Input, |(c, _)| c.clone());
        // The strategy's body is checked for bars in this currency.
        let tys = vec![
            Ty::List(Box::new(self.market_record("Bar", Some(currency.clone())))),
            self.market_record("Position", Some(currency.clone())),
        ];
        self.answer_for(def, tys);
        Val::of(self.market_record("Backtest", Some(currency)))
    }
}
