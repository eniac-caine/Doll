//! The kinds that built-in and standard library functions take and give.

use super::{Checker, Lit, Val};
use crate::{Currency, Ty};
use doll_syntax::ast::Expr;
use doll_syntax::library::tagged;
use doll_syntax::{Diagnostic, Span};

/// What an input must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arg {
    /// A decimal, whole or approximate number.
    Real,
    /// An approximate number, or a number written directly.
    ApproxReal,
    /// An exact number: decimal or whole.
    Exact,
    /// A whole number (a decimal must have no fraction when the program runs).
    Whole,
    /// A number, money or a percentage.
    Amount,
    Percent,
    Money,
    Date,
    /// `call` or `put`, from module `finance`.
    OptionKind,
    /// A list of numbers.
    Numbers,
    /// A list of numbers or money.
    Values,
    /// A list of numbers, money or percentages.
    Amounts,
    Percents,
    Moneys,
    Dates,
    /// A matrix of numbers.
    Matrix,
    Text,
    /// A list of texts.
    Texts,
    /// A choice of module `dates`, by name.
    DatesChoice(&'static str),
    /// A `Calendar` of module `dates`, or a list of holiday dates.
    Calendar,
    Time,
    /// The name of a time zone, as text.
    Zone,
    /// A time of day written as text: `"09:30"`.
    Clock,
}

/// What a function gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Res {
    /// Decimal, or approximate if an input is.
    Real,
    Approx,
    Decimal,
    Whole,
    Percent,
    /// In the currency of the money inputs.
    Money,
    /// The same kind as the first input.
    First,
    /// The item kind of the first input, a list.
    Item,
    Percents,
    Installments,
    Regression,
    /// A matrix like the first input.
    SameMatrix,
    /// A list of matrices like the first input.
    Matrices,
    /// A list of the first input's element kind.
    MatrixItems,
    Text,
    YesNo,
    Texts,
    Date,
    Dates,
    Weekday,
    Time,
}

struct Sig {
    args: &'static [Arg],
    res: Res,
    /// Must be handled with `or else` or `or stop`.
    fallible: bool,
}

const fn sig(args: &'static [Arg], res: Res) -> Sig {
    Sig {
        args,
        res,
        fallible: false,
    }
}

const fn may_fail(args: &'static [Arg], res: Res) -> Sig {
    Sig {
        args,
        res,
        fallible: true,
    }
}

use Arg as A;

fn signature(module: &str, name: &str) -> Option<Sig> {
    const OPTION: &[Arg] = &[
        A::OptionKind,
        A::Money,
        A::Money,
        A::Percent,
        A::Percent,
        A::Exact,
    ];
    const BOND: &[Arg] = &[A::Money, A::Percent, A::Percent, A::Whole, A::Whole];
    const DAY_COUNT: Arg = A::DatesChoice("DayCount");
    Some(match (module, name) {
        // always available
        ("", "sqrt" | "exp" | "log") => sig(&[A::Real], Res::Real),
        ("", "power") => sig(&[A::Real, A::Real], Res::Real),
        ("", "abs") => sig(&[A::Amount], Res::First),
        ("", "quotient" | "remainder") => sig(&[A::Whole, A::Whole], Res::Whole),
        // maths
        (
            "maths",
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "asinh"
            | "acosh" | "atanh" | "degrees" | "radians" | "cbrt" | "ln" | "log10" | "log2" | "erf"
            | "erfc" | "normal_cdf" | "normal_pdf" | "inverse_normal_cdf",
        ) => sig(&[A::Real], Res::Real),
        ("maths", "atan2") => sig(&[A::Real, A::Real], Res::Real),
        ("maths", "root") => sig(&[A::Real, A::Whole], Res::Real),
        ("maths", "factorial") => sig(&[A::Whole], Res::Decimal),
        ("maths", "choose" | "gcd" | "lcm") => sig(&[A::Whole, A::Whole], Res::Whole),
        ("maths", "floor" | "ceiling" | "truncate") => sig(&[A::Real], Res::First),
        ("maths", "sign") => sig(&[A::Real], Res::Whole),
        ("maths", "math_gamma") => sig(&[A::ApproxReal], Res::Approx),
        ("maths", "beta") => sig(&[A::ApproxReal, A::ApproxReal], Res::Approx),
        // stats
        ("stats", "percentile") => sig(&[A::Amounts, A::Percent], Res::Item),
        ("stats", "zscore") => sig(&[A::Real, A::Numbers], Res::Real),
        ("stats", "correlation" | "covariance") => sig(&[A::Values, A::Values], Res::Real),
        ("stats", "regression") => sig(&[A::Values, A::Values], Res::Regression),
        ("stats", "t_cdf" | "chi_square_cdf") => sig(&[A::ApproxReal, A::Real], Res::Approx),
        // finance
        ("finance", "pmt" | "pv" | "fv") => sig(&[A::Percent, A::Whole, A::Money], Res::Money),
        ("finance", "compound") => sig(&[A::Money, A::Percent, A::Exact], Res::Money),
        ("finance", "npv") => sig(&[A::Percent, A::Moneys], Res::Money),
        ("finance", "irr") => may_fail(&[A::Moneys], Res::Percent),
        ("finance", "xnpv") => sig(&[A::Percent, A::Moneys, A::Dates], Res::Money),
        ("finance", "xirr") => may_fail(&[A::Moneys, A::Dates], Res::Percent),
        ("finance", "amortisation") => sig(&[A::Money, A::Percent, A::Whole], Res::Installments),
        ("finance", "bond_price") => sig(BOND, Res::Money),
        ("finance", "duration" | "convexity") => sig(BOND, Res::Decimal),
        ("finance", "bond_yield") => may_fail(
            &[A::Money, A::Money, A::Percent, A::Whole, A::Whole],
            Res::Percent,
        ),
        ("finance", "accrued_interest") => {
            sig(&[A::Money, A::Percent, A::Date, A::Date], Res::Money)
        }
        ("finance", "black_scholes" | "vega" | "theta" | "rho") => sig(OPTION, Res::Money),
        ("finance", "delta" | "finance_gamma") => sig(OPTION, Res::Decimal),
        ("finance", "implied_volatility") => may_fail(
            &[
                A::OptionKind,
                A::Money,
                A::Money,
                A::Money,
                A::Percent,
                A::Exact,
            ],
            Res::Percent,
        ),
        ("finance", "returns") => sig(&[A::Values], Res::Percents),
        // market
        ("market", "round_to_tick" | "tick_below" | "tick_above") => {
            sig(&[A::Amount, A::Amount], Res::First)
        }
        ("market", "on_tick") => sig(&[A::Amount, A::Amount], Res::YesNo),
        ("market", "ticks_between") => sig(&[A::Amount, A::Amount, A::Amount], Res::Whole),
        ("finance", "drawdown") => sig(&[A::Values], Res::Percent),
        ("finance", "volatility") => sig(&[A::Percents], Res::Percent),
        ("finance", "sharpe") => sig(&[A::Percents, A::Percent], Res::Decimal),
        ("finance", "value_at_risk") => sig(&[A::Percents, A::Percent], Res::Percent),
        // matrix
        ("matrix", "cholesky" | "eigenvectors") => may_fail(&[A::Matrix], Res::SameMatrix),
        ("matrix", "eigenvalues") => may_fail(&[A::Matrix], Res::MatrixItems),
        ("matrix", "lu" | "qr" | "svd") => sig(&[A::Matrix], Res::Matrices),
        // text
        ("text", "length") => sig(&[A::Text], Res::Whole),
        ("text", "upper" | "lower" | "trim") => sig(&[A::Text], Res::Text),
        ("text", "contains" | "starts_with" | "ends_with") => sig(&[A::Text, A::Text], Res::YesNo),
        ("text", "replace") => sig(&[A::Text, A::Text, A::Text], Res::Text),
        ("text", "left" | "right" | "pad_left" | "pad_right") => {
            sig(&[A::Text, A::Whole], Res::Text)
        }
        ("text", "join") => sig(&[A::Texts, A::Text], Res::Text),
        ("text", "parts") => sig(&[A::Text, A::Text], Res::Texts),
        ("text", "thousands") => sig(&[A::Amount], Res::Text),
        // dates
        ("dates", "year_fraction") => sig(&[A::Date, A::Date, DAY_COUNT], Res::Decimal),
        ("dates", "day_count") => sig(&[A::Date, A::Date, DAY_COUNT], Res::Whole),
        ("dates", "is_holiday" | "is_business_day") => sig(&[A::Date, A::Calendar], Res::YesNo),
        ("dates", "adjust") => sig(
            &[A::Date, A::Calendar, A::DatesChoice("BusinessDayRule")],
            Res::Date,
        ),
        ("dates", "add_business_days") => sig(&[A::Date, A::Whole, A::Calendar], Res::Date),
        ("dates", "business_days_between") => sig(&[A::Date, A::Date, A::Calendar], Res::Whole),
        ("dates", "holidays") => sig(&[A::Calendar, A::Whole], Res::Dates),
        ("dates", "schedule") => sig(&[A::Date, A::Date, A::DatesChoice("Frequency")], Res::Dates),
        ("dates", "end_of_month" | "start_of_month") => sig(&[A::Date], Res::Date),
        ("dates", "weekday") => sig(&[A::Date], Res::Weekday),
        ("dates", "easter") => sig(&[A::Whole], Res::Date),
        ("dates", "date_in") => sig(&[A::Time, A::Zone], Res::Date),
        ("dates", "hour_in" | "minute_in") => sig(&[A::Time, A::Zone], Res::Whole),
        ("dates", "text_in") => sig(&[A::Time, A::Zone], Res::Text),
        ("dates", "at") => sig(&[A::Date, A::Clock, A::Zone], Res::Time),
        _ => return None,
    })
}

fn describe_arg(arg: Arg) -> &'static str {
    match arg {
        Arg::Real => "a number",
        Arg::ApproxReal => "an approximate number",
        Arg::Exact => "an exact number",
        Arg::Whole => "a whole number",
        Arg::Amount => "a number, an amount of money or a percentage",
        Arg::Percent => "a percentage",
        Arg::Money => "an amount of money",
        Arg::Date => "a date",
        Arg::OptionKind => "`call` or `put`",
        Arg::Numbers => "a list of numbers",
        Arg::Values => "a list of numbers or amounts of money",
        Arg::Amounts => "a list of numbers, amounts of money or percentages",
        Arg::Percents => "a list of percentages",
        Arg::Moneys => "a list of amounts of money",
        Arg::Dates => "a list of dates",
        Arg::Matrix => "a matrix of numbers",
        Arg::Text => "text",
        Arg::Texts => "a list of texts",
        Arg::DatesChoice("DayCount") => {
            "a day count: `act_360`, `act_365`, `act_act`, `thirty_360` or `thirty_e_360`"
        }
        Arg::DatesChoice("BusinessDayRule") => {
            "a rule: `following`, `modified_following`, `preceding` or `modified_preceding`"
        }
        Arg::DatesChoice("Frequency") => {
            "how often: `weekly`, `monthly`, `quarterly`, `half_yearly` or `yearly`"
        }
        Arg::DatesChoice(_) => "an option of module `dates`",
        Arg::Calendar => {
            "a calendar (`weekends_only`, `euro_target`, `us_federal`, `us_markets`, `uk_bank`) or a list of holiday dates"
        }
        Arg::Time => "a time",
        Arg::Zone => "a time zone written as text, such as `\"Europe/London\"`",
        Arg::Clock => "a time of day written as text, such as `\"09:30\"`",
    }
}

fn is_real(t: &Ty) -> bool {
    matches!(t, Ty::Decimal | Ty::Whole | Ty::Approximate | Ty::Unknown)
}

fn fits(arg: Arg, v: &Val) -> bool {
    let item = |t: &Ty, f: &dyn Fn(&Ty) -> bool| match t {
        Ty::List(inner) => f(inner),
        Ty::Unknown => true,
        _ => false,
    };
    let t = &v.ty;
    match arg {
        Arg::Real => is_real(t),
        Arg::ApproxReal => matches!(t, Ty::Approximate | Ty::Unknown) || v.lit != Lit::No,
        Arg::Exact | Arg::Whole => matches!(t, Ty::Decimal | Ty::Whole | Ty::Unknown),
        Arg::Amount => is_real(t) || matches!(t, Ty::Money(_) | Ty::Percent),
        Arg::Percent => matches!(t, Ty::Percent | Ty::Unknown),
        Arg::Money => matches!(t, Ty::Money(_) | Ty::Unknown),
        Arg::Date => matches!(t, Ty::Date | Ty::Unknown),
        Arg::OptionKind => match t {
            Ty::Choice(name) => *name == tagged("OptionKind", "finance"),
            Ty::Unknown => true,
            _ => false,
        },
        Arg::Numbers => item(t, &is_real),
        Arg::Values => item(t, &|i| is_real(i) || matches!(i, Ty::Money(_))),
        Arg::Amounts => item(t, &|i| {
            is_real(i) || matches!(i, Ty::Money(_) | Ty::Percent)
        }),
        Arg::Percents => item(t, &|i| matches!(i, Ty::Percent | Ty::Unknown)),
        Arg::Moneys => item(t, &|i| matches!(i, Ty::Money(_) | Ty::Unknown)),
        Arg::Dates => item(t, &|i| matches!(i, Ty::Date | Ty::Unknown)),
        Arg::Matrix => match t {
            Ty::Matrix(inner) => is_real(inner),
            Ty::Unknown => true,
            _ => false,
        },
        Arg::Text => matches!(t, Ty::Text | Ty::Unknown),
        Arg::Texts => item(t, &|i| matches!(i, Ty::Text | Ty::Unknown)),
        Arg::DatesChoice(choice) => match t {
            Ty::Choice(name) => *name == tagged(choice, "dates"),
            Ty::Unknown => true,
            _ => false,
        },
        Arg::Time => matches!(t, Ty::Time | Ty::Unknown),
        Arg::Zone | Arg::Clock => matches!(t, Ty::Text | Ty::Unknown),
        Arg::Calendar => match t {
            Ty::Choice(name) => *name == tagged("Calendar", "dates"),
            Ty::List(inner) => matches!(**inner, Ty::Date | Ty::Unknown),
            Ty::Unknown => true,
            _ => false,
        },
    }
}

/// Whether a value is approximate, or a list of approximate numbers.
fn approximate(t: &Ty) -> bool {
    match t {
        Ty::Approximate => true,
        Ty::List(inner) => approximate(inner),
        _ => false,
    }
}

impl<'p> Checker<'p> {
    /// Checks a call to a function of Doll's own: always-available ones (`module` is
    /// empty) or those of a standard library module.
    pub(super) fn library_call(
        &mut self,
        module: &str,
        name: &str,
        args: &'p [Expr],
        span: Span,
    ) -> Val {
        let shown = name;
        let vals: Vec<Val> = args
            .iter()
            .map(|a| {
                let v = self.expr(a);
                self.present(v, a.span)
            })
            .collect();

        if module.is_empty() && (name == "min" || name == "max") {
            return self.min_max(name, args, vals, span);
        }

        let Some(sig) = signature(module, name) else {
            return Val::unknown();
        };
        if args.len() != sig.args.len() {
            let n = sig.args.len();
            self.problem(
                format!(
                    "`{shown}` takes {n} input{}, but this gives {}.",
                    if n == 1 { "" } else { "s" },
                    args.len()
                ),
                span,
            );
            return Val::unknown();
        }

        let mut ok = true;
        let mut currency: Option<Currency> = None;
        let mut any_approx = false;
        let mut any_exact_named = None;
        for ((arg, expr), v) in sig.args.iter().zip(args).zip(&vals) {
            if !fits(*arg, v) {
                let mut d = Diagnostic::new(
                    format!(
                        "`{shown}` needs {} here, but this is {}.",
                        describe_arg(*arg),
                        v.ty.describe()
                    ),
                    expr.span,
                );
                if *arg == Arg::Percent && v.lit != Lit::No {
                    d = d.with_help(format!("did you mean `{}%`?", self.text(expr.span)));
                } else if *arg == Arg::ApproxReal {
                    d = d.with_help(format!(
                        "in Doll 0.3 `{shown}` works on approximate numbers: write `{} as approximate`",
                        self.text(expr.span)
                    ));
                } else if *arg == Arg::Money && is_real(&v.ty) && v.lit != Lit::No {
                    d = d.with_help(format!("write `{} USD`", self.text(expr.span)));
                }
                self.error(d);
                ok = false;
                continue;
            }
            // Zones and clock times written out are checked before the program runs.
            if let doll_syntax::ast::ExprKind::Text(written) = &expr.kind {
                if *arg == Arg::Zone && doll_syntax::time::zone(written).is_none() {
                    self.problem_help(
                        format!("There's no time zone called \"{written}\"."),
                        expr.span,
                        "zones are named like \"Europe/London\", \"America/New_York\" or \"Asia/Kolkata\"",
                    );
                    ok = false;
                }
                if *arg == Arg::Clock && doll_syntax::time::clock(written).is_none() {
                    self.problem_help(
                        format!("\"{written}\" isn't a time of day."),
                        expr.span,
                        "write hours and minutes with two digits each, such as \"09:30\" or \"16:00:00\"",
                    );
                    ok = false;
                }
            }
            if let Some(c) = v.ty.currency() {
                match &currency {
                    None => currency = Some(c.clone()),
                    Some(first) if first != c => {
                        self.problem_help(
                            format!(
                                "All money given to `{shown}` must be in the same currency, but this is in {} and an earlier input is in {}.",
                                c.name(),
                                first.name()
                            ),
                            expr.span,
                            "convert it first, with `convert … to … at …`",
                        );
                        ok = false;
                    }
                    Some(_) => {}
                }
            }
            if matches!(arg, Arg::Real | Arg::Numbers | Arg::Values) {
                if approximate(&v.ty) {
                    any_approx = true;
                } else if v.lit == Lit::No && v.ty != Ty::Unknown {
                    any_exact_named = Some(expr.span);
                }
            }
        }
        if !ok {
            return Val::unknown();
        }
        if any_approx && let Some(exact) = any_exact_named {
            self.mix_error(exact, span);
            return Val::unknown();
        }

        let real = if any_approx {
            Ty::Approximate
        } else {
            Ty::Decimal
        };
        let money = || Ty::Money(currency.clone().unwrap_or(Currency::Input));
        let ty = match sig.res {
            Res::Real => real,
            Res::Approx => Ty::Approximate,
            Res::Decimal => Ty::Decimal,
            Res::Whole => Ty::Whole,
            Res::Percent => Ty::Percent,
            Res::Money => money(),
            Res::First => match &vals[0].ty {
                // A written number is a decimal unless approximate is needed.
                Ty::Whole => Ty::Whole,
                t => t.clone(),
            },
            Res::Item => match &vals[0].ty {
                Ty::List(inner) if **inner == Ty::Whole => Ty::Decimal,
                Ty::List(inner) => (**inner).clone(),
                _ => Ty::Unknown,
            },
            Res::Percents => Ty::List(Box::new(Ty::Percent)),
            Res::Text => Ty::Text,
            Res::Date => Ty::Date,
            Res::Dates => Ty::List(Box::new(Ty::Date)),
            Res::Weekday => Ty::Choice(tagged("Weekday", "dates")),
            Res::Time => Ty::Time,
            Res::YesNo => Ty::YesNo,
            Res::Texts => Ty::List(Box::new(Ty::Text)),
            Res::Installments => Ty::List(Box::new(Ty::Record {
                name: tagged("Installment", "finance"),
                currency: Some(currency.clone().unwrap_or(Currency::Input)),
            })),
            Res::Regression => Ty::Record {
                name: tagged("Regression", "stats"),
                currency: None,
            },
            Res::SameMatrix | Res::Matrices | Res::MatrixItems => {
                let elem = match &vals[0].ty {
                    Ty::Matrix(e) if **e == Ty::Approximate => Ty::Approximate,
                    Ty::Matrix(_) => Ty::Decimal,
                    _ => Ty::Unknown,
                };
                match sig.res {
                    Res::SameMatrix => Ty::Matrix(Box::new(elem)),
                    Res::Matrices => Ty::List(Box::new(Ty::Matrix(Box::new(elem)))),
                    _ => Ty::List(Box::new(elem)),
                }
            }
        };
        let places = match &ty {
            Ty::Whole => Some(0),
            _ => None,
        };
        let ty = if sig.fallible {
            Ty::Fallible(Box::new(ty))
        } else {
            ty
        };
        Val::exact(ty, places)
    }

    fn min_max(&mut self, name: &str, args: &'p [Expr], vals: Vec<Val>, span: Span) -> Val {
        if vals.len() < 2 {
            self.problem_help(
                format!(
                    "`{name}` needs at least 2 inputs, but this gives {}.",
                    vals.len()
                ),
                span,
                format!(
                    "to find the {name} of a list, write `{} of …`",
                    if name == "max" { "largest" } else { "smallest" }
                ),
            );
            return Val::unknown();
        }
        let mut acc = vals[0].clone();
        let mut acc_span = args[0].span;
        for (v, a) in vals.into_iter().zip(args).skip(1) {
            // Inputs combine the way comparisons do; the result is the common kind.
            let ok = matches!((&acc.ty, &v.ty), (Ty::Unknown, _) | (_, Ty::Unknown))
                || is_real(&acc.ty) && is_real(&v.ty)
                || acc.ty == v.ty
                || matches!((&acc.ty, &v.ty), (Ty::Money(_), Ty::Money(_)));
            self.compare(
                doll_syntax::ast::BinaryOp::Less,
                (acc.clone(), acc_span),
                (v.clone(), a.span),
                Span::new(acc_span.start, a.span.end),
            );
            if !ok {
                return Val::unknown();
            }
            acc = match (&acc.ty, &v.ty) {
                (Ty::Unknown, _) => v,
                (_, Ty::Unknown) => acc,
                (a_ty, b_ty) if is_real(a_ty) && is_real(b_ty) => {
                    let ty = self.numbers((&acc, acc_span), (&v, a.span), span);
                    Val {
                        ty,
                        lit: if acc.lit != Lit::No && v.lit != Lit::No {
                            acc.lit
                        } else {
                            Lit::No
                        },
                        places: super::max_places(acc.places, v.places),
                    }
                }
                _ => Val {
                    places: super::max_places(acc.places, v.places),
                    ..acc
                },
            };
            acc_span = Span::new(acc_span.start, a.span.end);
        }
        acc
    }
}

/// Whether `name` (as written in the program, possibly tagged) is a function of Doll's
/// own, which may stop the program for some inputs and so accepts `or else`.
pub(super) fn is_library_function(name: &str) -> bool {
    doll_syntax::library::CORE_FUNCTIONS.contains(&name)
        || doll_syntax::library::split_tagged(name).is_some()
}
