//! Checking `chart … to` (Doll 0.12).
//!
//! Every series is a list of numbers, percentages or money, and all of them measure the
//! same thing, so they can share one scale up the side. What goes along the bottom is
//! numbers, dates, times or text.

use super::Checker;
use super::data::ending;
use crate::Ty;
use crate::ty::Currency;
use doll_syntax::Span;
use doll_syntax::ast::{ChartData, ExprKind};

/// What the scale up the side of a chart measures.
#[derive(PartialEq)]
enum Measure {
    Number,
    Percent,
    Money(Currency),
}

impl Measure {
    fn of(t: &Ty) -> Option<Measure> {
        match t {
            t if t.is_number() => Some(Measure::Number),
            Ty::Percent => Some(Measure::Percent),
            Ty::Money(c) => Some(Measure::Money(c.clone())),
            _ => None,
        }
    }

    fn describe(&self) -> String {
        match self {
            Measure::Number => "numbers".into(),
            Measure::Percent => "percentages".into(),
            Measure::Money(c) => Ty::Money(c.clone()).plural(),
        }
    }
}

impl<'p> Checker<'p> {
    pub(crate) fn chart(&mut self, c: &'p ChartData, span: Span) {
        if let Some(ctx) = &self.formula {
            let formula = ctx.name.clone();
            self.problem_help(
                "A formula can't draw a chart; it only gives an answer.",
                span,
                format!("draw the chart where `{formula}` is used"),
            );
        }
        if self.parallel.is_some() {
            self.problem_help(
                "A chart can't be drawn inside a loop whose items run at the same time.",
                span,
                "collect the results and draw the chart after the loop",
            );
        }

        let mut measure: Option<(Measure, String)> = None;
        for s in &c.series {
            let v = self.expr(&s.values);
            let v = self.present(v, s.values.span);
            let elem = match &v.ty {
                Ty::List(e) => (**e).clone(),
                Ty::Unknown => continue,
                other => {
                    self.problem_help(
                        format!(
                            "A chart draws a list of values, but this is {}.",
                            other.describe()
                        ),
                        s.values.span,
                        "give a list, such as `each close in bars`",
                    );
                    continue;
                }
            };
            if elem == Ty::Unknown {
                continue;
            }
            let Some(m) = Measure::of(&elem) else {
                self.problem_help(
                    format!("A chart can't draw {}.", elem.plural()),
                    s.values.span,
                    "a chart draws numbers, percentages or money",
                );
                continue;
            };
            match &measure {
                Some((first, label)) if *first != m => {
                    let message = format!(
                        "This series is {}, but `{label}` is {}, so they can't share the scale up the side.",
                        m.describe(),
                        first.describe()
                    );
                    self.problem_help(message, s.values.span, "draw them as two charts");
                }
                Some(_) => {}
                None => measure = Some((m, s.label.clone())),
            }
        }

        if let Some(x) = &c.against {
            let v = self.expr(x);
            let v = self.present(v, x.span);
            match &v.ty {
                Ty::List(e)
                    if e.is_number()
                        || matches!(**e, Ty::Date | Ty::Time | Ty::Text | Ty::Unknown) => {}
                Ty::Unknown => {}
                Ty::List(e) => self.problem_help(
                    format!("A chart can't place its values along {}.", e.plural()),
                    x.span,
                    "put numbers, dates, times or text along the bottom",
                ),
                other => self.problem_help(
                    format!(
                        "`against` needs a list, one place for each value, but this is {}.",
                        other.describe()
                    ),
                    x.span,
                    "give a list, such as `each time in bars`",
                ),
            }
        }

        if let Some(t) = &c.title {
            let v = self.expr(t);
            let v = self.present(v, t.span);
            if !matches!(v.ty, Ty::Text | Ty::Unknown) {
                self.problem(
                    format!(
                        "A chart's title must be text, but this is {}.",
                        v.ty.describe()
                    ),
                    t.span,
                );
            }
        }

        let path = self.expr(&c.path);
        let path = self.present(path, c.path.span);
        if !matches!(path.ty, Ty::Text | Ty::Unknown) {
            self.problem(
                format!(
                    "The file to draw in must be text, such as `\"chart.svg\"`, but this is {}.",
                    path.ty.describe()
                ),
                c.path.span,
            );
        }
        if let ExprKind::Text(p) = &c.path.kind
            && ending(p).as_deref() != Some("svg")
        {
            self.problem_help(
                format!("Doll draws charts as .svg files, so it can't draw \"{p}\"."),
                c.path.span,
                "end the file's name in .svg; any web browser opens it",
            );
        }
    }
}
