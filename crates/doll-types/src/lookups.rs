//! Lookups and bounded loops (Doll 0.10).
//!
//! A lookup finds values by their keys: `lookup { "EUR" to 1.08; }`, `accounts keyed by
//! id`, then `lookup "EUR" in rates`, which might be missing. Keys are numbers, text,
//! dates, times or choices: kinds whose equality is exact.
//!
//! `repeat at most N times until condition { … }` runs until the condition is `yes`,
//! but never more than N times, so every program still ends. Something inside the loop
//! must change a value the condition reads, or the loop could never end early.

use super::{Checker, Val, max_places};
use crate::Ty;
use doll_syntax::Span;
use doll_syntax::ast::{Block, Expr, ExprKind, LookupPart};

/// A `repeat … until` being checked: the names its condition reads, and whether the
/// body changes one of them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Watch {
    names: Vec<String>,
    changed: bool,
}

impl<'p> Checker<'p> {
    /// Reports a kind that can't be the key of a lookup. `what` says where it is.
    pub(crate) fn keyable(&mut self, ty: &Ty, span: Span, what: &str) {
        match ty {
            Ty::Whole | Ty::Decimal | Ty::Text | Ty::Date | Ty::Time | Ty::Choice(_) | Ty::Unknown => {}
            Ty::Maybe(_) => {
                let shown = self.text(span).to_string();
                self.problem_help(
                    format!("{what} needs a value for every key, but this might be missing."),
                    span,
                    format!("give a fallback, such as `({shown} or else …)`"),
                );
            }
            other => self.problem_help(
                format!(
                    "{what} needs keys that are numbers, text, dates, times or choices, but this is {}.",
                    other.describe()
                ),
                span,
                "use an id, a name, a date or a choice as the key",
            ),
        }
    }

    /// `lookup { … }`, `lookup key in table`, `keys of` and `values of`.
    pub(crate) fn lookup_expr(&mut self, e: &'p Expr) -> Val {
        match &e.kind {
            ExprKind::Lookup(entries) => self.lookup_literal(entries),
            ExprKind::LookupKey { key, table } => {
                let t = self.expr(table);
                let t = self.present(t, table.span);
                let k = self.expr(key);
                let k = self.present(k, key.span);
                match t.ty {
                    Ty::Lookup(key_ty, value_ty) => {
                        if !super::accepts(&key_ty, &k) {
                            self.problem(
                                format!(
                                    "The keys of this lookup are {}, but this is {}.",
                                    key_ty.plural(),
                                    k.ty.describe()
                                ),
                                key.span,
                            );
                        }
                        let value = match *value_ty {
                            Ty::Maybe(v) => Ty::Maybe(v),
                            v => Ty::Maybe(Box::new(v)),
                        };
                        Val::exact(value, t.places)
                    }
                    Ty::Unknown => Val::unknown(),
                    other => {
                        self.not_a_lookup("`lookup … in`", &other, table.span);
                        Val::unknown()
                    }
                }
            }
            ExprKind::LookupPart { part, table } => {
                let t = self.expr(table);
                let t = self.present(t, table.span);
                let word = match part {
                    LookupPart::Keys => "`keys of`",
                    LookupPart::Values => "`values of`",
                };
                match t.ty {
                    Ty::Lookup(k, v) => match part {
                        LookupPart::Keys => Val::of(Ty::List(k)),
                        LookupPart::Values => Val::exact(Ty::List(v), t.places),
                    },
                    Ty::Unknown => Val::unknown(),
                    other => {
                        self.not_a_lookup(word, &other, table.span);
                        Val::unknown()
                    }
                }
            }
            _ => Val::unknown(),
        }
    }

    fn not_a_lookup(&mut self, word: &str, ty: &Ty, span: Span) {
        let help = match ty {
            Ty::List(_) => {
                "make a lookup from a list with `keyed by`, such as `accounts keyed by id`"
            }
            _ => "make a lookup with `lookup { \"EUR\" to 1.08; }`, or from a list with `keyed by`",
        };
        self.problem_help(
            format!("{word} needs a lookup, but this is {}.", ty.describe()),
            span,
            help,
        );
    }

    /// `lookup { k to v; … }`: every key has one kind and every value one kind.
    fn lookup_literal(&mut self, entries: &'p [(Expr, Expr)]) -> Val {
        let mut key_ty: Option<(Ty, Span)> = None;
        let mut value_ty: Option<(Ty, Span)> = None;
        let mut places = Some(0);
        let mut written: Vec<(String, Span)> = Vec::new();
        for (key, value) in entries {
            let k = self.expr(key);
            let k = self.present(k, key.span);
            self.keyable(&k.ty, key.span, "A lookup");
            key_ty = Some(self.same_kind(key_ty, &k, key.span, "key"));
            let v = self.expr(value);
            places = max_places(places, v.places);
            value_ty = Some(self.same_kind(value_ty, &v, value.span, "value"));
            // The same key written twice is a mistake: the second would hide the first.
            if is_constant(key) {
                let shown = key.to_sexpr();
                if let Some((_, first)) = written.iter().find(|(s, _)| *s == shown) {
                    let line = self.line_of(first.start);
                    let text = self.text(key.span).to_string();
                    self.problem_help(
                        format!("The key {text} is already in this lookup, on line {line}."),
                        key.span,
                        "each key can have only one value; remove one of them",
                    );
                } else {
                    written.push((shown, key.span));
                }
            }
        }
        let k = key_ty.map_or(Ty::Unknown, |(t, _)| t);
        let v = value_ty.map_or(Ty::Unknown, |(t, _)| t);
        Val::exact(Ty::Lookup(Box::new(k), Box::new(v)), places)
    }

    /// The kind covering `so_far` and `v`, reporting one that doesn't fit.
    fn same_kind(
        &mut self,
        so_far: Option<(Ty, Span)>,
        v: &Val,
        span: Span,
        what: &str,
    ) -> (Ty, Span) {
        let Some((ty, first)) = so_far else {
            return (v.ty.clone(), span);
        };
        if let Some(both) = super::unify(&ty, &v.ty) {
            return (both, first);
        }
        if super::accepts(&ty, v) {
            return (ty, first);
        }
        let line = self.line_of(first.start);
        self.problem(
            format!(
                "Every {what} of a lookup must be the same kind: this is {}, but the first one, on line {line}, is {}.",
                v.ty.describe(),
                ty.describe()
            ),
            span,
        );
        (ty, first)
    }

    /// `keyed by` inside a list phrase: a lookup from each item's key to the item.
    pub(crate) fn keyed(&mut self, key: &'p Expr, elem: Ty, places: Option<u32>) -> Val {
        let v = self.expr(key);
        self.keyable(&v.ty, key.span, "`keyed by`");
        Val::exact(Ty::Lookup(Box::new(v.ty), Box::new(elem)), places)
    }

    // ===== repeat … until =====

    /// Notes a name read while a `repeat … until` condition is checked.
    pub(crate) fn note_condition_read(&mut self, name: &str) {
        if let Some(reading) = &mut self.reading {
            reading.push(name.to_string());
        }
    }

    /// Notes a name changed while the body of a `repeat … until` is checked.
    pub(crate) fn note_loop_change(&mut self, name: &str) {
        for w in &mut self.watches {
            if w.names.iter().any(|n| n == name) {
                w.changed = true;
            }
        }
    }

    /// `repeat at most limit times until condition { body } otherwise { … }`.
    pub(crate) fn repeat_until(
        &mut self,
        limit: &'p Expr,
        condition: &'p Expr,
        body: &'p Block,
        otherwise: Option<&'p Block>,
    ) {
        let v = self.expr(limit);
        let v = self.present(v, limit.span);
        self.expect_count(&v, limit.span, "The most times a loop may repeat");

        let outer = self.reading.replace(Vec::new());
        let c = self.expr(condition);
        let names = std::mem::replace(&mut self.reading, outer).unwrap_or_default();
        if let Some(outer) = &mut self.reading {
            outer.extend(names.iter().cloned());
        }
        let c = self.present(c, condition.span);
        self.expect_yes_no(&c, condition.span);

        self.watches.push(Watch {
            names: names.clone(),
            changed: false,
        });
        self.block(body, Vec::new());
        let watch = self.watches.pop().unwrap_or_default();
        if c.ty == Ty::YesNo && !watch.changed {
            if names.is_empty() {
                self.problem_help(
                    "This condition reads no named value, so it is the same on every pass of the loop.",
                    condition.span,
                    "end the loop when a value it changes is good enough, such as `until change < 0.0001`",
                );
            } else {
                let mut shown: Vec<String> = Vec::new();
                for n in &names {
                    let n = doll_syntax::display_name(n);
                    if !shown.contains(&n) {
                        shown.push(n);
                    }
                }
                let list = super::join(&shown.iter().map(String::as_str).collect::<Vec<_>>(), "or");
                let first = names[0].as_str();
                self.problem_help(
                    format!(
                        "Nothing inside this loop changes {list}, so the condition is the same on every pass."
                    ),
                    condition.span,
                    format!("change it inside the loop, such as `{first} becomes …;`"),
                );
            }
        }
        if let Some(body) = otherwise {
            self.block(body, Vec::new());
        }
    }
}

/// Whether a key is written as a constant, so two equal ones are surely the same key.
fn is_constant(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Number(_) | ExprKind::Text(_) | ExprKind::Date { .. } | ExprKind::Time { .. } => {
            true
        }
        ExprKind::Unary { operand, .. } => matches!(operand.kind, ExprKind::Number(_)),
        _ => false,
    }
}
