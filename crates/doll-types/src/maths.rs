//! Kinds for calculus, solving, matrices and signals (Doll 0.4).

use super::{Checker, NameKind, Val, max_places};
use crate::Ty;
use doll_syntax::Span;
use doll_syntax::ast::{BinaryOp, Bound, Expr, ExprKind, MatrixOp, Name, Search, SignalOp};

/// A number, an amount of money or a percentage: something a calculation can vary.
fn is_quantity(t: &Ty) -> bool {
    matches!(
        t,
        Ty::Decimal | Ty::Whole | Ty::Approximate | Ty::Money(_) | Ty::Percent | Ty::Unknown
    )
}

fn is_number(t: &Ty) -> bool {
    matches!(t, Ty::Decimal | Ty::Whole | Ty::Approximate | Ty::Unknown)
}

impl<'p> Checker<'p> {
    /// Checks `e` with `var` standing for a value of kind `ty`.
    fn with_var<T>(&mut self, vars: &[(&Name, Ty)], check: impl FnOnce(&mut Self) -> T) -> T {
        let mut scope = Vec::new();
        for (var, ty) in vars {
            scope.extend(self.loop_name(var, ty.clone(), NameKind::Counter));
        }
        self.scopes.push(scope.into_iter().collect());
        let result = check(self);
        self.scopes.pop();
        result
    }

    /// A value whose kind a variable takes: its kind, with a written number as a decimal.
    fn quantity(&mut self, e: &'p Expr, what: &str) -> Ty {
        self.quantity_val(e, what).ty
    }

    /// The kind two limits share. A written number takes the other limit's kind.
    fn limits(&mut self, low: &'p Expr, high: &'p Expr, what: &str) -> Ty {
        let a = self.quantity_val(low, what);
        let b = self.quantity_val(high, what);
        if a.lit != super::Lit::No && b.lit == super::Lit::No && super::accepts(&b.ty, &a) {
            return b.ty;
        }
        if super::accepts(&a.ty, &b) || super::accepts(&b.ty, &a) {
            return a.ty;
        }
        self.problem(
            format!(
                "Both {what} must be the same kind, but one is {} and the other is {}.",
                a.ty.describe(),
                b.ty.describe()
            ),
            high.span,
        );
        a.ty
    }

    fn quantity_val(&mut self, e: &'p Expr, what: &str) -> Val {
        let v = self.expr(e);
        let v = self.present(v, e.span);
        if !is_quantity(&v.ty) {
            self.problem(
                format!(
                    "{what} must be a number, an amount of money or a percentage, but this is {}.",
                    v.ty.describe()
                ),
                e.span,
            );
            return Val::unknown();
        }
        v
    }

    fn calculation(&mut self, e: &'p Expr) -> Val {
        let v = self.expr(e);
        let v = self.present(v, e.span);
        if !is_quantity(&v.ty) {
            self.problem(
                format!(
                    "This needs a calculation that gives a number, money or a percentage, but it gives {}.",
                    v.ty.describe()
                ),
                e.span,
            );
            return Val::unknown();
        }
        v
    }

    /// The kind of dE/dx: units divide.
    fn derivative_kind(&mut self, e: &Ty, x: &Ty, span: Span) -> Ty {
        use Ty::*;
        let approx = *e == Approximate || *x == Approximate;
        let exact_only = |t: &Ty| matches!(t, Money(_) | Percent);
        if approx && (exact_only(e) || exact_only(x)) {
            self.problem(
                "You can't mix approximate numbers with money or percentages in a derivative.",
                span,
            );
            return Unknown;
        }
        match (e, x) {
            (Unknown, _) | (_, Unknown) => Unknown,
            (Money(a), Money(b)) if a == b => Decimal,
            (Money(a), Money(b)) => {
                self.problem(
                    format!(
                        "A derivative of {} by {} would mix currencies.",
                        a.name(),
                        b.name()
                    ),
                    span,
                );
                Unknown
            }
            (Money(c), _) => Money(c.clone()),
            (_, Money(_)) => {
                self.problem_help(
                    format!(
                        "A derivative of {} by money would be a number per amount of money, which Doll doesn't have.",
                        e.describe()
                    ),
                    span,
                    "take the derivative by the amount's value: `value of` the money",
                );
                Unknown
            }
            (Percent, Percent) => Decimal,
            (Percent, _) => Percent,
            _ if approx => Approximate,
            _ => Decimal,
        }
    }

    pub(super) fn maths_expr(&mut self, e: &'p Expr) -> Val {
        match &e.kind {
            ExprKind::Derivative {
                second,
                expr,
                var,
                at,
            } => {
                let x = self.quantity(at, "The value after `at`");
                let ev = self.with_var(&[(var, x.clone())], |c| c.calculation(expr));
                let mut ty = self.derivative_kind(&ev.ty, &x, e.span);
                if *second {
                    ty = self.derivative_kind(&ty, &x, e.span);
                }
                Val::of(ty)
            }
            ExprKind::Gradient { expr, vars, at } => {
                if vars.len() != at.len() {
                    self.problem(
                        format!(
                            "`gradient` has {} variables but {} values after `at`.",
                            vars.len(),
                            at.len()
                        ),
                        e.span,
                    );
                    return Val::unknown();
                }
                let kinds: Vec<Ty> = at
                    .iter()
                    .map(|a| self.quantity(a, "Each value after `at`"))
                    .collect();
                let pairs: Vec<(&Name, Ty)> = vars.iter().zip(kinds.iter().cloned()).collect();
                let ev = self.with_var(&pairs, |c| c.calculation(expr));
                let mut result: Option<Ty> = None;
                for x in &kinds {
                    let k = self.derivative_kind(&ev.ty, x, e.span);
                    match &result {
                        None => result = Some(k),
                        Some(r) if *r == k || k == Ty::Unknown => {}
                        Some(r) => {
                            self.problem(
                                format!(
                                    "The partial derivatives would be of different kinds ({} and {}), so they can't form one list.",
                                    r.describe(),
                                    k.describe()
                                ),
                                e.span,
                            );
                            return Val::unknown();
                        }
                    }
                }
                Val::of(Ty::List(Box::new(result.unwrap_or(Ty::Unknown))))
            }
            ExprKind::Integral {
                expr,
                var,
                from,
                to,
                tolerance,
            } => {
                let x = match (from, to) {
                    (Bound::Value(a), Bound::Value(b)) => self.limits(a, b, "limits"),
                    (Bound::Value(v), _) | (_, Bound::Value(v)) => {
                        self.quantity(v, "Each limit of an integral")
                    }
                    _ => Ty::Decimal,
                };
                if let Some(t) = tolerance {
                    let tv = self.expr(t);
                    if !matches!(tv.ty, Ty::Decimal | Ty::Approximate | Ty::Unknown) {
                        self.problem(
                            format!(
                                "A tolerance must be a plain number, such as `0.000001`, but this is {}.",
                                tv.ty.describe()
                            ),
                            t.span,
                        );
                    }
                }
                let ev = self.with_var(&[(var, x.clone())], |c| c.calculation(expr));
                let ty = self.multiply(
                    (&Val::of(ev.ty.clone()), expr.span),
                    (&Val::of(x), e.span),
                    e.span,
                );
                Val::of(Ty::Fallible(Box::new(ty)))
            }
            ExprKind::Solve {
                left,
                right,
                var,
                search,
            } => {
                let x = match search {
                    Search::Between(low, high) => self.limits(low, high, "ends"),
                    Search::StartingAt(v) => self.quantity(v, "The starting value"),
                };
                self.with_var(&[(var, x.clone())], |c| {
                    let l = c.calculation(left);
                    let r = c.calculation(right);
                    c.compare(BinaryOp::Equal, (l, left.span), (r, right.span), e.span);
                });
                Val::of(Ty::Fallible(Box::new(x)))
            }
            ExprKind::Optimise {
                expr,
                var,
                low,
                high,
                ..
            } => {
                let a = self.limits(low, high, "ends");
                self.with_var(&[(var, a.clone())], |c| c.calculation(expr));
                Val::of(Ty::Fallible(Box::new(a)))
            }
            ExprKind::Matrix(rows) => self.matrix_literal(rows),
            ExprKind::MatrixOp { op, args } => self.matrix_op(*op, args, e.span),
            ExprKind::Signal { op, args } => self.signal(*op, args, e.span),
            _ => Val::unknown(),
        }
    }

    fn matrix_literal(&mut self, rows: &'p [Vec<Expr>]) -> Val {
        let mut elem: Option<Ty> = None;
        let mut places = Some(0);
        let width = rows[0].len();
        for (i, row) in rows.iter().enumerate() {
            if row.len() != width {
                let span = Span::new(row[0].span.start, row[row.len() - 1].span.end);
                self.problem(
                    format!(
                        "Row {} has {} items, but row 1 has {width}: every row of a matrix must be the same length.",
                        i + 1,
                        row.len()
                    ),
                    span,
                );
            }
            for item in row {
                let v = self.expr(item);
                let v = self.present(v, item.span);
                if !matches!(
                    v.ty,
                    Ty::Decimal | Ty::Whole | Ty::Approximate | Ty::Money(_) | Ty::Unknown
                ) {
                    self.problem(
                        format!(
                            "A matrix holds numbers or money, but this is {}.",
                            v.ty.describe()
                        ),
                        item.span,
                    );
                    continue;
                }
                places = max_places(places, v.places);
                elem = Some(match elem {
                    None => v.ty.clone(),
                    Some(first) => self.list_item(first, v, item.span),
                });
            }
        }
        Val::exact(Ty::Matrix(Box::new(elem.unwrap_or(Ty::Unknown))), places)
    }

    fn matrix_arg(&mut self, e: &'p Expr) -> Ty {
        let v = self.expr(e);
        let v = self.present(v, e.span);
        match v.ty {
            Ty::Matrix(t) => *t,
            Ty::Unknown => Ty::Unknown,
            other => {
                self.problem(
                    format!("This needs a matrix, but it is {}.", other.describe()),
                    e.span,
                );
                Ty::Unknown
            }
        }
    }

    /// A list used as a vector: its item kind.
    fn vector_arg(&mut self, e: &'p Expr) -> Ty {
        let v = self.expr(e);
        let v = self.present(v, e.span);
        match v.ty {
            Ty::List(t)
                if matches!(
                    *t,
                    Ty::Decimal
                        | Ty::Whole
                        | Ty::Approximate
                        | Ty::Money(_)
                        | Ty::Percent
                        | Ty::Unknown
                ) =>
            {
                *t
            }
            Ty::Unknown => Ty::Unknown,
            other => {
                self.problem(
                    format!(
                        "This needs a list of numbers or money, but it is {}.",
                        other.describe()
                    ),
                    e.span,
                );
                Ty::Unknown
            }
        }
    }

    fn count_arg(&mut self, e: &'p Expr, what: &str) {
        let v = self.expr(e);
        let v = self.present(v, e.span);
        self.expect_count(&v, e.span, what);
    }

    fn numbers_only(&mut self, t: &Ty, what: &str, span: Span) -> Ty {
        if is_number(t) {
            return if *t == Ty::Whole {
                Ty::Decimal
            } else {
                t.clone()
            };
        }
        self.problem(
            format!(
                "{what} works on numbers, but this is a matrix of {}.",
                t.plural()
            ),
            span,
        );
        Ty::Unknown
    }

    /// The kind of `a * b` for element kinds, reporting problems.
    fn times(&mut self, a: &Ty, b: &Ty, span: Span) -> Ty {
        self.multiply(
            (&Val::of(a.clone()), span),
            (&Val::of(b.clone()), span),
            span,
        )
    }

    fn matrix_op(&mut self, op: MatrixOp, args: &'p [Expr], span: Span) -> Val {
        let m = |t: Ty| Val::of(Ty::Matrix(Box::new(t)));
        let list = |t: Ty| Val::of(Ty::List(Box::new(t)));
        let fallible = |t: Ty| Val::of(Ty::Fallible(Box::new(t)));
        match op {
            MatrixOp::Identity => {
                self.count_arg(&args[0], "The size of a matrix");
                m(Ty::Decimal)
            }
            MatrixOp::Zeros => {
                self.count_arg(&args[0], "The number of rows");
                self.count_arg(&args[1], "The number of columns");
                m(Ty::Decimal)
            }
            MatrixOp::FromRows => {
                let mut elem: Option<Ty> = None;
                for row in args {
                    let t = self.vector_arg(row);
                    elem = Some(match elem {
                        None => t,
                        Some(first) => self.list_item(first, Val::of(t), row.span),
                    });
                }
                m(elem.unwrap_or(Ty::Unknown))
            }
            MatrixOp::Rows | MatrixOp::Columns => {
                self.matrix_arg(&args[0]);
                Val::exact(Ty::Whole, Some(0))
            }
            MatrixOp::Transpose => {
                let t = self.matrix_arg(&args[0]);
                m(t)
            }
            MatrixOp::Row | MatrixOp::Column => {
                self.count_arg(&args[0], "A row or column number");
                let t = self.matrix_arg(&args[1]);
                list(t)
            }
            MatrixOp::Element => {
                self.count_arg(&args[0], "A row number");
                self.count_arg(&args[1], "A column number");
                Val::of(self.matrix_arg(&args[2]))
            }
            MatrixOp::Determinant => {
                let t = self.matrix_arg(&args[0]);
                Val::of(self.numbers_only(&t, "`determinant of`", span))
            }
            MatrixOp::Inverse => {
                let t = self.matrix_arg(&args[0]);
                let t = self.numbers_only(&t, "`inverse of`", span);
                fallible(Ty::Matrix(Box::new(t)))
            }
            MatrixOp::LinearSolve => {
                let a = self.matrix_arg(&args[0]);
                let a = self.numbers_only(&a, "`solve … with`", span);
                let v = self.vector_arg(&args[1]);
                let x = self.divide(
                    (&Val::of(v), args[1].span),
                    (&Val::of(a), args[0].span),
                    span,
                );
                fallible(Ty::List(Box::new(x)))
            }
            MatrixOp::Dot => {
                let a = self.vector_arg(&args[0]);
                let b = self.vector_arg(&args[1]);
                Val::of(self.times(&a, &b, span))
            }
            MatrixOp::Norm => {
                let a = self.vector_arg(&args[0]);
                Val::of(if a == Ty::Whole { Ty::Decimal } else { a })
            }
            MatrixOp::Cross => {
                let a = self.vector_arg(&args[0]);
                let b = self.vector_arg(&args[1]);
                list(self.times(&a, &b, span))
            }
            MatrixOp::ElementwiseProduct | MatrixOp::ElementwiseQuotient => {
                let (a, b) = (self.expr(&args[0]), self.expr(&args[1]));
                let shape = |t: &Ty| match t {
                    Ty::Matrix(e) => Some((true, (**e).clone())),
                    Ty::List(e) => Some((false, (**e).clone())),
                    _ => None,
                };
                match (shape(&a.ty), shape(&b.ty)) {
                    (Some((ma, ea)), Some((mb, eb))) if ma == mb => {
                        let elem = if op == MatrixOp::ElementwiseProduct {
                            self.times(&ea, &eb, span)
                        } else {
                            self.divide((&Val::of(ea), span), (&Val::of(eb), span), span)
                        };
                        if ma { m(elem) } else { list(elem) }
                    }
                    _ if a.ty == Ty::Unknown || b.ty == Ty::Unknown => Val::unknown(),
                    _ => {
                        self.problem(
                            format!(
                                "`{}` needs two matrices or two lists, but these are {} and {}.",
                                op.word(),
                                a.ty.describe(),
                                b.ty.describe()
                            ),
                            span,
                        );
                        Val::unknown()
                    }
                }
            }
            MatrixOp::CovarianceMatrix | MatrixOp::CorrelationMatrix => {
                let t = self.matrix_arg(&args[0]);
                let ok = matches!(
                    t,
                    Ty::Decimal | Ty::Whole | Ty::Approximate | Ty::Money(_) | Ty::Unknown
                );
                if !ok {
                    self.problem(
                        format!("`{}` needs a matrix of numbers or money.", op.word()),
                        span,
                    );
                }
                m(if t == Ty::Approximate {
                    Ty::Approximate
                } else {
                    Ty::Decimal
                })
            }
        }
    }

    /// `+ - * /` where a side is a matrix.
    pub(super) fn matrix_arith(
        &mut self,
        op: BinaryOp,
        (l, ls): (&Val, Span),
        (r, rs): (&Val, Span),
        span: Span,
    ) -> Val {
        let elem = |v: &Val| Val {
            ty: match &v.ty {
                Ty::Matrix(t) | Ty::List(t) => (**t).clone(),
                t => t.clone(),
            },
            ..v.clone()
        };
        let (le, re) = (elem(l), elem(r));
        let matrix = |t: Ty| Val::of(Ty::Matrix(Box::new(t)));
        match (op, &l.ty, &r.ty) {
            (BinaryOp::Add | BinaryOp::Subtract, Ty::Matrix(_), Ty::Matrix(_)) => {
                let t = self.add_sub(op, (&le, ls), (&re, rs), span);
                matrix(t)
            }
            (BinaryOp::Multiply, Ty::Matrix(_), Ty::Matrix(_)) => {
                // Each element is a sum of products.
                let t = self.multiply((&le, ls), (&re, rs), span);
                matrix(t)
            }
            (BinaryOp::Multiply, Ty::Matrix(_), Ty::List(_)) => {
                let t = self.multiply((&le, ls), (&re, rs), span);
                Val::of(Ty::List(Box::new(t)))
            }
            (BinaryOp::Multiply, Ty::Matrix(_), t) | (BinaryOp::Multiply, t, Ty::Matrix(_))
                if is_quantity(t) =>
            {
                let t = self.multiply((&le, ls), (&re, rs), span);
                matrix(t)
            }
            (BinaryOp::Divide, Ty::Matrix(_), t) if is_quantity(t) => {
                let t = self.divide((&le, ls), (&re, rs), span);
                matrix(t)
            }
            _ => {
                let help = match op {
                    BinaryOp::Divide => {
                        "to divide by a matrix, use `solve m with v` or `inverse of m`"
                    }
                    BinaryOp::Power => "to multiply a matrix by itself, write `m * m`",
                    _ => {
                        "matrices add and subtract with matrices, and multiply with matrices, lists and numbers"
                    }
                };
                self.problem_help(
                    format!(
                        "You can't {} {} and {}.",
                        match op {
                            BinaryOp::Add => "add",
                            BinaryOp::Subtract => "subtract",
                            BinaryOp::Multiply => "multiply",
                            BinaryOp::Divide => "divide",
                            _ => "raise",
                        },
                        l.ty.describe(),
                        r.ty.describe()
                    ),
                    span,
                    help,
                );
                Val::unknown()
            }
        }
    }

    fn signal(&mut self, op: SignalOp, args: &'p [Expr], span: Span) -> Val {
        let list = |t: Ty| Val::of(Ty::List(Box::new(t)));
        let a = self.vector_arg(&args[0]);
        let decimal = |t: Ty| if t == Ty::Whole { Ty::Decimal } else { t };
        match op {
            SignalOp::Convolve | SignalOp::ConvolveSame | SignalOp::Correlate => {
                let b = self.vector_arg(&args[1]);
                list(self.times(&a, &b, span))
            }
            SignalOp::MovingAverage => {
                self.count_arg(&args[1], "The number of items to average");
                list(decimal(a))
            }
            SignalOp::ExponentialAverage => {
                let w = self.expr(&args[1]);
                if !matches!(w.ty, Ty::Decimal | Ty::Percent | Ty::Unknown) {
                    self.problem(
                        format!(
                            "The weight must be a percentage or a decimal between 0 and 1, but this is {}.",
                            w.ty.describe()
                        ),
                        args[1].span,
                    );
                }
                list(decimal(a))
            }
            SignalOp::Difference | SignalOp::CumulativeTotal => list(a),
            SignalOp::Lag => {
                self.count_arg(&args[1], "The number of places to shift");
                list(Ty::Maybe(Box::new(a)))
            }
        }
    }
}
