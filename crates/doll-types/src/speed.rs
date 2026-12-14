//! Rules for speed (Doll 0.6): `realtime` formulas and `for each … at the same time`.
//!
//! A `realtime` formula must always be predictably fast: it can't make new lists, divide
//! exact numbers, or use phrases whose work depends on the data.
//!
//! The items of a parallel loop run at the same time, yet the result must be exactly
//! what running them one after another gives. So the body may only change values named
//! outside it with `add` and `subtract` (applied in list order afterwards), and may not
//! read a value it changes that way.

use super::{BUILTINS, Checker, Val};
use crate::Ty;
use doll_syntax::Span;
use doll_syntax::ast::{Aggregate, BinaryOp, Expr, ExprKind, Name};

/// Library functions that never divide or loop: fine in a realtime formula for any
/// number kind.
const PLAIN_FUNCTIONS: &[&str] = &["quotient", "remainder", "abs", "min", "max"];

/// While checking the body of a parallel loop.
#[derive(Debug, Clone, Default)]
pub(crate) struct Parallel {
    /// Scopes below this index are outside the loop.
    base: usize,
    /// Names outside the loop that the body adds to or subtracts from, with the scope
    /// that holds them.
    changed: Vec<(String, usize, Span)>,
    /// Names outside the loop that the body reads.
    reads: Vec<(String, usize, Span)>,
}

impl<'p> Checker<'p> {
    /// The scope that holds `name`, if any.
    fn depth_of(&self, name: &str) -> Option<usize> {
        self.scopes.iter().rposition(|s| s.contains_key(name))
    }

    /// Checks the body of a parallel loop with `check`.
    pub(crate) fn parallel_body(&mut self, check: impl FnOnce(&mut Self)) {
        let outer = self.parallel.replace(Parallel {
            base: self.scopes.len(),
            ..Parallel::default()
        });
        check(self);
        let inner = std::mem::replace(&mut self.parallel, outer).unwrap_or_default();
        let mut reported = Vec::new();
        for (name, depth, span) in &inner.reads {
            if reported.contains(name) {
                continue;
            }
            if inner
                .changed
                .iter()
                .any(|(n, d, _)| n == name && d == depth)
            {
                reported.push(name.clone());
                self.problem_help(
                    format!(
                        "`{name}` changes inside this loop, so it can't be read inside it: the items run at the same time."
                    ),
                    *span,
                    format!("read `{name}` after the loop, or remove `at the same time`"),
                );
            }
        }
        // What an inner loop changes or reads outside an outer one counts for both.
        if let Some(outer) = &mut self.parallel {
            let base = outer.base;
            outer
                .changed
                .extend(inner.changed.into_iter().filter(|(_, d, _)| *d < base));
            outer
                .reads
                .extend(inner.reads.into_iter().filter(|(_, d, _)| *d < base));
        }
    }

    /// Notes a name read inside a parallel loop.
    pub(crate) fn note_read(&mut self, name: &str, span: Span) {
        let Some(base) = self.parallel.as_ref().map(|p| p.base) else {
            return;
        };
        if let Some(d) = self.depth_of(name).filter(|d| *d < base)
            && let Some(p) = &mut self.parallel
        {
            p.reads.push((name.to_string(), d, span));
        }
    }

    /// Whether `name` may change here, inside a parallel loop. `adding` is true for
    /// `add` and `subtract`, false for `becomes` and taking random numbers.
    pub(crate) fn parallel_change(&mut self, name: &Name, adding: bool) -> bool {
        let Some(base) = self.parallel.as_ref().map(|p| p.base) else {
            return true;
        };
        let Some(d) = self.depth_of(&name.text).filter(|d| *d < base) else {
            return true;
        };
        if adding {
            if let Some(p) = &mut self.parallel {
                p.changed.push((name.text.clone(), d, name.span));
            }
            return true;
        }
        let n = &name.text;
        self.problem_help(
            format!("Every item of this loop would change `{n}` at the same time, so it can't change here."),
            name.span,
            format!("`add … to {n}` and `subtract … from {n}` work: they are applied in the order of the list. Otherwise remove `at the same time`"),
        );
        false
    }

    /// A random generator named outside a parallel loop can't be used inside it.
    pub(crate) fn parallel_random(&mut self, generator: &Name) {
        let Some(base) = self.parallel.as_ref().map(|p| p.base) else {
            return;
        };
        if self.depth_of(&generator.text).is_some_and(|d| d < base) {
            self.problem_help(
                format!(
                    "Every item of this loop would take numbers from `{}` at the same time, so the numbers would come in a different order each run.",
                    generator.text
                ),
                generator.span,
                "make a generator for each item inside the loop: `g starts at random with seed …;`",
            );
        }
    }

    /// Whether the formula being checked is `realtime`, and its name.
    fn realtime_formula(&self) -> Option<String> {
        self.formula
            .as_ref()
            .filter(|f| f.realtime)
            .map(|f| f.name.clone())
    }

    /// Reports a list made inside a realtime formula by `are`.
    pub(crate) fn realtime_list(&mut self, span: Span) {
        if let Some(f) = self.realtime_formula() {
            self.problem_help(
                format!("`{f}` is realtime, so it can't make a new list."),
                span,
                "pass the list in as an input, or remove `realtime`",
            );
        }
    }

    /// Checks one expression of a realtime formula, whose kind is `v`.
    pub(crate) fn realtime_rules(&mut self, e: &'p Expr, v: &Val) {
        let Some(f) = self.realtime_formula() else {
            return;
        };
        let exact = !matches!(v.ty, Ty::Approximate | Ty::Unknown);
        let collection = matches!(v.ty, Ty::List(_) | Ty::Matrix(_) | Ty::Lookup(..));
        let phrase = |what: &str| {
            (
                format!("`{f}` is realtime, so it can't use `{what}`."),
                "realtime formulas use plain calculations, comparisons, `check` and loops"
                    .to_string(),
            )
        };
        let problem: Option<(String, String)> = match &e.kind {
            // Reading a list, or one of its items, makes nothing new.
            ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::OrElse { .. } | ExprKind::OrStop(_) => None,
            _ if collection => Some((
                format!("`{f}` is realtime, so it can't make a new list."),
                "pass the list in as an input, or remove `realtime`".into(),
            )),
            ExprKind::Binary {
                op: BinaryOp::Divide,
                ..
            } if exact => Some((
                format!("`{f}` is realtime, so it can't divide exact numbers: that takes unpredictable time."),
                "use `whole` numbers with `quotient(…)` and `remainder(…)`, or `approximate` numbers".into(),
            )),
            ExprKind::Binary {
                op: BinaryOp::Power,
                ..
            } if exact => Some((
                format!("`{f}` is realtime, so it can't work out an exact power: that takes unpredictable time."),
                "use `approximate` numbers, or multiply".into(),
            )),
            ExprKind::Call { callee, .. } => {
                let name = callee.text.as_str();
                let library = BUILTINS.contains(&name)
                    || doll_syntax::library::split_tagged(name).is_some();
                if library {
                    let (module, base) =
                        doll_syntax::library::split_tagged(name).unwrap_or(("", name));
                    if module == "text" {
                        Some(phrase(base))
                    } else if PLAIN_FUNCTIONS.contains(&base) || !exact {
                        None
                    } else {
                        Some((
                            format!("`{f}` is realtime, so it can't work out `{base}` exactly: that takes unpredictable time."),
                            format!("use `approximate` numbers, such as `{base}(x as approximate)`"),
                        ))
                    }
                } else {
                    match self.formulas.get(name) {
                        Some(def) if !def.realtime => Some((
                            format!("`{f}` is realtime, so it can only use realtime formulas, and `{name}` isn't one."),
                            format!("mark it `realtime formula {name}(…)`"),
                        )),
                        _ => None,
                    }
                }
            }
            ExprKind::Aggregate { kind, .. } => match kind {
                Aggregate::Total
                | Aggregate::Count
                | Aggregate::Largest
                | Aggregate::Smallest
                | Aggregate::First
                | Aggregate::Last => None,
                Aggregate::Average if !exact => None,
                Aggregate::Average => Some((
                    format!("`{f}` is realtime, so it can't use `average of` on exact numbers: it divides."),
                    "use `total of` and `count of`, or `approximate` numbers".into(),
                )),
                other => Some(phrase(&format!("{} of", other.word()))),
            },
            ExprKind::Derivative { .. } => Some(phrase("derivative of")),
            ExprKind::Gradient { .. } => Some(phrase("gradient of")),
            ExprKind::Integral { .. } => Some(phrase("integral of")),
            ExprKind::Solve { .. } => Some(phrase("solve")),
            ExprKind::Optimise { maximise, .. } => {
                Some(phrase(if *maximise { "maximise" } else { "minimise" }))
            }
            ExprKind::NewRandom(_) => Some(phrase("random with seed")),
            ExprKind::NextRandom { .. } => Some(phrase("next … from")),
            ExprKind::Read(_) => Some(phrase("read from")),
            ExprKind::Backtest { .. } => Some(phrase("backtest")),
            ExprKind::TextOf(_) => Some(phrase("text of")),
            ExprKind::Split { .. } => Some(phrase("split")),
            ExprKind::MatrixOp { op, .. } => Some(phrase(op.word())),
            _ => None,
        };
        if let Some((message, help)) = problem {
            self.problem_help(message, e.span, help);
        }
    }
}
