//! Runs Doll programs.
//!
//! This is the interpreter behind `doll run` and the programs `doll build` makes. It
//! walks the syntax tree of a program that has already passed the type checker, so it
//! only checks what can't be known before running: dividing by zero, a list position
//! past the end, a fraction where a whole number is needed, results too large to hold,
//! and `or stop` on a missing value or a failed formula.

pub mod approx;
mod calculus;
mod calendars;
mod charts;
mod data;
pub mod dates;
pub mod decimal;
pub mod hp;
mod lookups;
mod market;
mod matrix;
pub mod num;
mod parallel;
pub mod rng;
mod session;
mod signal;
mod stdlib;
mod tables;
mod text;
mod value;

pub use decimal::{ArithError, Dec, Rounding};
pub use session::{FormulaInfo, Session};
pub use value::{Lookup, LookupError, Record, Value, minor_units};

use doll_syntax::ast::{
    Aggregate, BinaryOp, Block, Bound, DatePart, DateUnit, Distribution, Expr, ExprKind, Field,
    Name, Param, Program, RoundMode, Stmt, StmtKind, TypeKind, UnaryOp,
};
use doll_syntax::{Diagnostic, Span};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

type R<T> = Result<T, Diagnostic>;

/// How a program runs.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The folder that `read from` paths start from, together with the folder of the
    /// file that reads. Empty means the current folder.
    pub data_dir: PathBuf,
    /// Run every formula in the interpreter, without native code. The results are the
    /// same; this is for comparing and measuring.
    pub interpret_only: bool,
    /// Top-level statements that start before this place in the program's text run
    /// quietly: they show, write and draw nothing. `doll repl` uses this to bring back
    /// what earlier entries named without doing their work again where it shows.
    pub quiet_before: usize,
}

pub use charts::Chart;

/// What a run made besides what it showed.
#[derive(Debug, Clone, Default)]
pub struct Ran {
    /// The charts it drew, in order.
    pub charts: Vec<Chart>,
}

/// Compiles the formulas of `program` that can run as native machine code.
pub fn compile_native(program: &Program) -> doll_native::Native {
    // Native code only makes things faster. If compiling ever went wrong, the program
    // still runs, entirely in the interpreter.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        doll_native::Native::compile(program, &|n| Dec::parse(n).map(Dec::to_f64))
    }))
    .unwrap_or_default()
}

fn native_for(program: &Program, options: &Options) -> Option<Arc<doll_native::Native>> {
    (!options.interpret_only).then(|| Arc::new(compile_native(program)))
}

/// Runs a program that parsed and passed the type checker, writing what it shows to
/// `out`. Stops at the first problem.
pub fn run(program: &Program, out: &mut dyn Write) -> R<()> {
    run_with(program, out, &Options::default())
}

/// Runs a program with `options`.
pub fn run_with(program: &Program, out: &mut dyn Write, options: &Options) -> R<()> {
    run_collecting(program, out, options).map(|_| ())
}

/// Runs a program with `options`, and gives back the charts it drew.
pub fn run_collecting(program: &Program, out: &mut dyn Write, options: &Options) -> R<Ran> {
    let mut interp = Interp::new(program, out, options);
    for stmt in &program.statements {
        interp.quiet = stmt.span.start < options.quiet_before;
        interp
            .statements(std::slice::from_ref(stmt))
            .map_err(untag)?;
    }
    Ok(Ran {
        charts: interp.charts,
    })
}

/// The result of one `test`.
#[derive(Debug, Clone)]
pub struct TestResult {
    pub name: String,
    /// Why it failed; `None` if it passed.
    pub problem: Option<Diagnostic>,
}

/// Runs a program's tests. The program's own statements run first, without showing
/// anything, so tests can use its values; then each test runs on its own.
pub fn run_tests(program: &Program) -> R<Vec<TestResult>> {
    run_tests_with(program, &Options::default())
}

/// Runs a program's tests with `options`.
pub fn run_tests_with(program: &Program, options: &Options) -> R<Vec<TestResult>> {
    let mut sink = std::io::sink();
    let mut interp = Interp::new(program, &mut sink, options);
    interp.statements(&program.statements).map_err(untag)?;
    let mut results = Vec::new();
    for stmt in &program.statements {
        if let StmtKind::Test { name, body } = &stmt.kind {
            let depth = interp.scopes.len();
            let outcome = interp.block(body, None);
            interp.scopes.truncate(depth);
            results.push(TestResult {
                name: name.clone(),
                problem: outcome.err().map(untag),
            });
        }
    }
    Ok(results)
}

/// Shows names as people wrote them, without the tags that keep files apart.
fn untag(mut d: Diagnostic) -> Diagnostic {
    d.message = doll_syntax::untag(&d.message);
    d.help = d.help.as_deref().map(doll_syntax::untag);
    d
}

impl<'p, 'o> Interp<'p, 'o> {
    fn new(program: &'p Program, out: &'o mut dyn Write, options: &Options) -> Interp<'p, 'o> {
        Self::with_native(program, out, options, native_for(program, options))
    }

    fn with_native(
        program: &'p Program,
        out: &'o mut dyn Write,
        options: &Options,
        native: Option<Arc<doll_native::Native>>,
    ) -> Interp<'p, 'o> {
        let mut interp = Interp {
            formulas: HashMap::new(),
            records: HashMap::new(),
            options: HashSet::new(),
            choices: HashMap::new(),
            data_dir: options.data_dir.clone(),
            scopes: vec![HashMap::new()],
            out,
            today: dates::today(),
            now: dates::now(),
            formula_depth: 0,
            capture: None,
            effects: Vec::new(),
            in_worker: false,
            native,
            strategy: None,
            quiet: false,
            charts: Vec::new(),
        };
        for stmt in &program.statements {
            match &stmt.kind {
                StmtKind::Formula {
                    name,
                    params,
                    body,
                    strategy,
                    ..
                } => {
                    interp.formulas.entry(name.text.as_str()).or_insert((
                        params.as_slice(),
                        body,
                        *strategy,
                    ));
                }
                StmtKind::Record { name, fields } => {
                    interp
                        .records
                        .entry(name.text.as_str())
                        .or_insert(fields.as_slice());
                }
                StmtKind::Choice { name, options } => {
                    interp
                        .options
                        .extend(options.iter().map(|o| o.text.as_str()));
                    interp
                        .choices
                        .entry(name.text.as_str())
                        .or_insert(options.as_slice());
                }
                _ => {}
            }
        }
        interp
    }
}

enum Flow {
    Next,
    Answer(Value),
    Fail(Arc<str>),
}

/// A named value, and the decimal places it was declared with.
#[derive(Clone)]
struct Slot {
    value: Value,
    decimals: Option<u32>,
}

/// A formula's inputs and body, and whether it is a strategy.
type Callable<'p> = (&'p [Param], &'p Block, bool);

struct Interp<'p, 'o> {
    formulas: HashMap<&'p str, Callable<'p>>,
    records: HashMap<&'p str, &'p [Field]>,
    options: HashSet<&'p str>,
    /// Each choice and its options, for reading options from data.
    choices: HashMap<&'p str, &'p [Name]>,
    /// Where `read from` paths start.
    data_dir: PathBuf,
    scopes: Vec<HashMap<&'p str, Slot>>,
    out: &'o mut dyn Write,
    /// The date the program started, so `today` is the same throughout one run.
    today: i64,
    /// The moment the program started, so `now` is the same throughout one run.
    now: i64,
    /// How many formula calls are running, one inside another.
    formula_depth: usize,
    /// In an item of a parallel loop: `add` and `subtract` on names in scopes below
    /// this index are recorded in `effects` instead of done, so they can be done in
    /// list order afterwards.
    capture: Option<usize>,
    effects: Vec<parallel::Effect<'p>>,
    /// Working on items of a parallel loop on another thread: loops inside run one
    /// item at a time.
    in_worker: bool,
    /// Formulas compiled to machine code.
    native: Option<Arc<doll_native::Native>>,
    /// While a strategy decides: its orders and limits so far.
    strategy: Option<market::Run>,
    /// Running a statement that `doll repl` already ran: show, write and draw nothing.
    quiet: bool,
    /// The charts drawn so far.
    charts: Vec<charts::Chart>,
}

fn problem(message: impl Into<String>, span: Span) -> Diagnostic {
    Diagnostic::new(message, span)
}

/// A problem the type checker should have prevented.
fn internal(span: Span) -> Diagnostic {
    problem(
        "Doll reached a calculation it can't do. This is a bug in Doll; please report it.",
        span,
    )
}

fn arith_error(e: ArithError, span: Span) -> Diagnostic {
    match e {
        ArithError::DivideByZero => problem("You can't divide by zero.", span),
        ArithError::Overflow => problem(
            "This result is too large to hold exactly: decimals go up to about 10^6144.",
            span,
        ),
        ArithError::Inexact => problem(decimal::INEXACT, span).with_help(decimal::INEXACT_HELP),
    }
}

fn whole_overflow(span: Span) -> Diagnostic {
    problem(
        "This result is too large for a whole number, which goes up to 9223372036854775807.",
        span,
    )
    .with_help("use a decimal number instead")
}

fn finite(x: f64, span: Span) -> R<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(problem(
            "This calculation has no valid approximate result: it isn't a number, or is infinite.",
            span,
        ))
    }
}

/// Money is never silently inexact: an amount so large that its smallest unit (such as
/// the cent) would be rounded away stops the program.
fn exact_money(v: Value, span: Span) -> R<Value> {
    if let Value::Money(d, c) = &v
        && !d.keeps_places(minor_units(c))
    {
        return Err(problem(
            format!(
                "This amount is too large to keep every {} exactly.",
                unit_name(c)
            ),
            span,
        ));
    }
    Ok(v)
}

fn unit_name(currency: &str) -> &'static str {
    match minor_units(currency) {
        0 => "unit",
        _ => "cent",
    }
}

/// Whether an expression is a number written directly, such as `1` or `-0.5`.
fn is_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Number(_) => true,
        ExprKind::Unary {
            op: UnaryOp::Negate,
            operand,
        } => is_literal(operand),
        _ => false,
    }
}

/// The exact value of a plain number or percentage.
fn exact(v: &Value) -> Option<Dec> {
    match v {
        Value::Decimal(d) | Value::Percent(d) => Some(*d),
        Value::Whole(n) => Some(Dec::from_i64(*n)),
        _ => None,
    }
}

/// Makes both sides the same number kind. Written numbers take the other side's kind;
/// otherwise a whole number becomes a decimal.
fn adapt(l: Value, r: Value, l_lit: bool, r_lit: bool) -> (Value, Value) {
    use Value::*;
    match (&l, &r) {
        (Whole(_), Decimal(d)) if r_lit && d.to_i64().is_some() => {
            (l, Whole(d.to_i64().unwrap_or(0)))
        }
        (Decimal(d), Whole(_)) if l_lit && d.to_i64().is_some() => {
            (Whole(d.to_i64().unwrap_or(0)), r)
        }
        (Whole(w), Decimal(_)) => (Decimal(Dec::from_i64(*w)), r),
        (Decimal(_), Whole(w)) => (l, Decimal(Dec::from_i64(*w))),
        (Approx(_), Decimal(d)) if r_lit => (l, Approx(d.to_f64())),
        (Decimal(d), Approx(_)) if l_lit => (Approx(d.to_f64()), r),
        _ => (l, r),
    }
}

/// Converts a value to the kind a formula input, record field or changing value
/// expects, when the type checker allowed the difference.
fn coerce(v: Value, to: &TypeKind) -> Value {
    match (v, to) {
        (Value::Missing, _) => Value::Missing,
        // A derivative's variable keeps its derivative; only the number kind changes.
        (Value::Jet(j), TypeKind::Approximate) => Value::Jet(Arc::new(value::Jet {
            value: coerce(j.value.clone(), to),
            d1: num::Num::Approx(j.d1.f()),
            d2: num::Num::Approx(j.d2.f()),
        })),
        (v @ Value::Jet(_), _) => v,
        (v, TypeKind::Maybe(inner)) => coerce(v, &inner.kind),
        (Value::Decimal(d), TypeKind::Whole) if d.to_i64().is_some() => {
            Value::Whole(d.to_i64().unwrap_or(0))
        }
        (Value::Whole(w), TypeKind::Decimal) => Value::Decimal(Dec::from_i64(w)),
        (Value::Decimal(d), TypeKind::Approximate) => Value::Approx(d.to_f64()),
        (Value::Whole(w), TypeKind::Approximate) => Value::Approx(w as f64),
        (v, _) => v,
    }
}

/// The kind of an existing number, for keeping a changing value's kind.
fn kind_of(v: &Value) -> Option<TypeKind> {
    match v {
        Value::Decimal(_) => Some(TypeKind::Decimal),
        Value::Whole(_) => Some(TypeKind::Whole),
        Value::Approx(_) => Some(TypeKind::Approximate),
        _ => None,
    }
}

/// Gives a value exactly `places` decimal places, for `with N decimals`. Percentages
/// count percentage points.
fn fix(v: Value, places: u32, what: &str, span: Span) -> R<Value> {
    let too_many = |shown: String| {
        problem(
            format!("{what} is declared with {places} decimals, but {shown} has more."),
            span,
        )
        .with_help(format!(
            "round it first, with `round … to {places} decimals`"
        ))
    };
    Ok(match v {
        Value::Decimal(d) => {
            Value::Decimal(d.fixed(places).ok_or_else(|| too_many(d.to_plain(0)))?)
        }
        Value::Money(d, c) => match d.fixed(places) {
            Some(f) => Value::Money(f, c),
            None => return Err(too_many(format!("{} {c}", d.to_plain(0)))),
        },
        Value::Percent(d) => match d.times_100().fixed(places) {
            Some(f) => Value::Percent(f.div_100()),
            None => return Err(too_many(format!("{}%", d.times_100().to_plain(0)))),
        },
        Value::Jet(j) => Value::Jet(Arc::new(value::Jet {
            value: fix(j.value.clone(), places, what, span)?,
            d1: j.d1,
            d2: j.d2,
        })),
        other => other,
    })
}

fn rounding(mode: RoundMode) -> Rounding {
    match mode {
        RoundMode::HalfEven => Rounding::HalfEven,
        RoundMode::HalfUp => Rounding::HalfUp,
        RoundMode::Up => Rounding::Up,
        RoundMode::Down => Rounding::Down,
    }
}

impl<'p> Interp<'p, '_> {
    // ===== names =====

    fn get(&self, name: &str, span: Span) -> R<Value> {
        if let Some(slot) = self.scopes.iter().rev().find_map(|s| s.get(name)) {
            return Ok(slot.value.clone());
        }
        if let Some(option) = self.options.get(name) {
            return Ok(Value::Choice(Arc::from(*option)));
        }
        match name {
            "pi" => Ok(Value::Decimal(hp::pi_dec())),
            "e" => Ok(Value::Decimal(hp::e_dec())),
            "today" => Ok(Value::Date(self.today)),
            "now" => Ok(Value::Time(self.now)),
            _ => Err(internal(span)),
        }
    }

    fn define(&mut self, name: &'p Name, v: Value, decimals: Option<u32>) -> R<()> {
        let v = match decimals {
            Some(n) => fix(v, n, &format!("`{}`", name.text), name.span)?,
            None => v,
        };
        self.scopes
            .last_mut()
            .expect("a scope")
            .insert(&name.text, Slot { value: v, decimals });
        Ok(())
    }

    fn set(&mut self, name: &str, v: Value, span: Span) -> R<()> {
        let slot = self
            .scopes
            .iter_mut()
            .rev()
            .find_map(|s| s.get_mut(name))
            .ok_or_else(|| internal(span))?;
        let v = match kind_of(&slot.value) {
            Some(kind) => coerce(v, &kind),
            None => v,
        };
        slot.value = match slot.decimals {
            Some(n) => fix(v, n, &format!("`{name}`"), span)?,
            None => v,
        };
        Ok(())
    }

    // ===== statements =====

    fn statements(&mut self, stmts: &'p [Stmt]) -> R<Flow> {
        for stmt in stmts {
            match self.stmt(stmt)? {
                Flow::Next => {}
                done => return Ok(done),
            }
        }
        Ok(Flow::Next)
    }

    fn block(&mut self, block: &'p Block, name: Option<(&'p str, Value)>) -> R<Flow> {
        let mut scope = HashMap::new();
        if let Some((n, v)) = name {
            scope.insert(
                n,
                Slot {
                    value: v,
                    decimals: None,
                },
            );
        }
        self.scopes.push(scope);
        let flow = self.statements(&block.statements);
        self.scopes.pop();
        flow
    }

    fn stmt(&mut self, stmt: &'p Stmt) -> R<Flow> {
        match &stmt.kind {
            StmtKind::Binding {
                name,
                value,
                decimals,
            }
            | StmtKind::Variable {
                name,
                value,
                decimals,
            } => {
                let v = self.expr(value)?;
                self.define(name, v, *decimals)?;
            }
            StmtKind::ListBinding { name, items } => {
                let mut values = items.iter().map(|e| self.expr(e)).collect::<R<Vec<_>>>()?;
                // One item that is already a list names that list.
                if let [Value::List(list)] = values.as_slice() {
                    let list = Value::List(list.clone());
                    self.define(name, list, None)?;
                    return Ok(Flow::Next);
                }
                // Mixed whole and decimal items all become decimals.
                if values.iter().any(|v| matches!(v, Value::Decimal(_)))
                    && values.iter().any(|v| matches!(v, Value::Whole(_)))
                {
                    values = values
                        .into_iter()
                        .map(|v| coerce(v, &TypeKind::Decimal))
                        .collect();
                }
                self.define(name, Value::List(Arc::new(values)), None)?;
            }
            StmtKind::Reassign { name, value } => {
                let v = self.expr(value)?;
                self.set(&name.text, v, value.span)?;
            }
            StmtKind::Add { amount, target } | StmtKind::Subtract { amount, target } => {
                let op = if matches!(stmt.kind, StmtKind::Add { .. }) {
                    BinaryOp::Add
                } else {
                    BinaryOp::Subtract
                };
                if let Some(base) = self.capture
                    && self
                        .scopes
                        .iter()
                        .rposition(|s| s.contains_key(target.text.as_str()))
                        .is_some_and(|d| d < base)
                {
                    let v = self.expr(amount)?;
                    self.effects.push(parallel::Effect {
                        target,
                        op,
                        amount: v,
                        literal: is_literal(amount),
                        stmt_span: stmt.span,
                        amount_span: amount.span,
                    });
                    return Ok(Flow::Next);
                }
                let current = self.get(&target.text, target.span)?;
                let v = self.expr(amount)?;
                let result = self.binary(op, current, v, false, is_literal(amount), stmt.span)?;
                self.set(&target.text, result, amount.span)?;
            }
            StmtKind::If {
                branches,
                otherwise,
            } => {
                for (condition, body) in branches {
                    if self.yes_no(condition)? {
                        return self.block(body, None);
                    }
                }
                if let Some(body) = otherwise {
                    return self.block(body, None);
                }
            }
            StmtKind::Check {
                subject,
                arms,
                otherwise,
            } => {
                let s = self.expr(subject)?;
                let s_lit = is_literal(subject);
                for arm in arms {
                    for pattern in &arm.patterns {
                        let low = self.expr(&pattern.low)?;
                        let low_lit = is_literal(&pattern.low);
                        let matched = match &pattern.high {
                            None => {
                                self.compare(&s, &low, s_lit, low_lit, pattern.low.span)?
                                    == Ordering::Equal
                            }
                            Some(high_expr) => {
                                let high = self.expr(high_expr)?;
                                self.compare(&s, &low, s_lit, low_lit, pattern.low.span)?
                                    != Ordering::Less
                                    && self.compare(
                                        &s,
                                        &high,
                                        s_lit,
                                        is_literal(high_expr),
                                        high_expr.span,
                                    )? != Ordering::Greater
                            }
                        };
                        if matched {
                            return self.block(&arm.body, None);
                        }
                    }
                }
                if let Some(body) = otherwise {
                    return self.block(body, None);
                }
            }
            StmtKind::Repeat { count, body } => {
                let n = self.count(count, "repeat")?;
                if n < 0 {
                    return Err(problem(
                        format!("`repeat` needs a count of zero or more, but this is {n}."),
                        count.span,
                    ));
                }
                for _ in 0..n {
                    match self.block(body, None)? {
                        Flow::Next => {}
                        done => return Ok(done),
                    }
                }
            }
            StmtKind::RepeatUntil {
                limit,
                condition,
                body,
                otherwise,
            } => {
                let n = self.count(limit, "repeat at most")?;
                if n < 0 {
                    return Err(problem(
                        format!("`repeat at most` needs a count of zero or more, but this is {n}."),
                        limit.span,
                    ));
                }
                let mut passes = 0;
                while !self.yes_no(condition)? {
                    if passes == n {
                        return match otherwise {
                            Some(b) => self.block(b, None),
                            None => Err(problem(
                                format!(
                                    "This loop ran {n} {}, its limit, and its condition is still no.",
                                    if n == 1 { "time" } else { "times" }
                                ),
                                condition.span,
                            )
                            .with_help("raise the limit, or add `otherwise { … }` after the loop to say what happens then")),
                        };
                    }
                    match self.block(body, None)? {
                        Flow::Next => {}
                        done => return Ok(done),
                    }
                    passes += 1;
                }
            }
            StmtKind::ForRange {
                var,
                from,
                to,
                body,
            } => {
                let a = self.count(from, "for each … from")?;
                let b = self.count(to, "for each … to")?;
                for i in a..=b {
                    match self.block(body, Some((&var.text, Value::Whole(i))))? {
                        Flow::Next => {}
                        done => return Ok(done),
                    }
                }
            }
            StmtKind::ForIn {
                var,
                list,
                body,
                parallel,
            } => {
                let Value::List(items) = self.expr(list)? else {
                    return Err(internal(list.span));
                };
                if *parallel && self.formula_depth == 0 && !self.in_worker && items.len() > 1 {
                    return self.for_each_parallel(&var.text, &items, body);
                }
                for item in items.iter() {
                    match self.block(body, Some((&var.text, item.clone())))? {
                        Flow::Next => {}
                        done => return Ok(done),
                    }
                }
            }
            StmtKind::Formula { .. } | StmtKind::Record { .. } | StmtKind::Choice { .. } => {}
            StmtKind::Use(_) | StmtKind::Test { .. } => {}
            StmtKind::Expect(condition) => self.expect(condition)?,
            StmtKind::Answer(value) => return Ok(Flow::Answer(self.expr(value)?)),
            StmtKind::Order {
                side,
                quantity,
                price,
            } => {
                let q = self.expr(quantity)?;
                let p = match price {
                    Some(p) => Some(self.expr(p)?),
                    None => None,
                };
                self.place(*side, q, p, stmt.span)?;
            }
            StmtKind::Limit { what, value } => {
                let v = self.expr(value)?;
                self.set_limit(&what.text, v, value.span)?;
            }
            StmtKind::Fail(reason) => {
                return match self.expr(reason)? {
                    Value::Text(t) => Ok(Flow::Fail(t)),
                    _ => Err(internal(reason.span)),
                };
            }
            StmtKind::Write(w) => {
                if !self.quiet {
                    self.write_data(w, stmt.span)?
                }
            }
            StmtKind::Chart(c) => self.chart(c)?,
            StmtKind::Show(values) => {
                if self.quiet {
                    return Ok(Flow::Next);
                }
                let mut line = String::new();
                for (i, e) in values.iter().enumerate() {
                    if i > 0 {
                        line.push(' ');
                    }
                    line.push_str(&self.expr(e)?.to_string());
                }
                writeln!(self.out, "{line}").map_err(|e| {
                    problem(format!("Doll couldn't write its output: {e}."), stmt.span)
                })?;
            }
        }
        Ok(Flow::Next)
    }

    /// `expect condition;` stops the test if the condition is `no`, saying what each
    /// side of a comparison was.
    fn expect(&mut self, condition: &'p Expr) -> R<()> {
        if let ExprKind::Binary { op, left, right } = &condition.kind
            && matches!(
                op,
                BinaryOp::Equal
                    | BinaryOp::NotEqual
                    | BinaryOp::Less
                    | BinaryOp::Greater
                    | BinaryOp::LessEqual
                    | BinaryOp::GreaterEqual
            )
        {
            let l = self.expr(left)?;
            let r = self.expr(right)?;
            let ord = self.compare(&l, &r, is_literal(left), is_literal(right), condition.span)?;
            let holds = match op {
                BinaryOp::Equal => ord == Ordering::Equal,
                BinaryOp::NotEqual => ord != Ordering::Equal,
                BinaryOp::Less => ord == Ordering::Less,
                BinaryOp::Greater => ord == Ordering::Greater,
                BinaryOp::LessEqual => ord != Ordering::Greater,
                _ => ord != Ordering::Less,
            };
            if !holds {
                return Err(problem(
                    format!(
                        "This expectation isn't met: the left side is {l} and the right side is {r}."
                    ),
                    condition.span,
                ));
            }
            return Ok(());
        }
        if !self.yes_no(condition)? {
            return Err(problem("This expectation isn't met.", condition.span));
        }
        Ok(())
    }

    fn yes_no(&mut self, e: &'p Expr) -> R<bool> {
        match self.expr(e)? {
            Value::YesNo(b) => Ok(b),
            _ => Err(internal(e.span)),
        }
    }

    /// A whole number from a whole or decimal value; a fraction is a problem.
    fn count(&mut self, e: &'p Expr, what: &str) -> R<i64> {
        let v = self.expr(e)?;
        self.whole_of(&v, e.span, what)
    }

    fn whole_of(&self, v: &Value, span: Span, what: &str) -> R<i64> {
        match v {
            Value::Jet(j) => self.whole_of(&j.value, span, what),
            Value::Whole(n) => Ok(*n),
            Value::Decimal(d) => d.to_i64().ok_or_else(|| {
                problem(
                    format!(
                        "`{what}` needs a whole number, but this is {}.",
                        d.to_plain(0)
                    ),
                    span,
                )
                .with_help("round it first, such as `round x to 0 decimals`")
            }),
            _ => Err(internal(span)),
        }
    }

    // ===== expressions =====

    fn expr(&mut self, e: &'p Expr) -> R<Value> {
        let span = e.span;
        Ok(match &e.kind {
            ExprKind::Number(n) => Value::Decimal(Dec::parse(n).ok_or_else(|| internal(span))?),
            ExprKind::Money { amount, currency } => Value::Money(
                Dec::parse(amount).ok_or_else(|| internal(span))?,
                Arc::from(currency.as_str()),
            ),
            ExprKind::Percent(p) => {
                Value::Percent(Dec::parse(p).ok_or_else(|| internal(span))?.div_100())
            }
            ExprKind::Text(t) => Value::Text(Arc::from(t.as_str())),
            ExprKind::YesNo(b) => Value::YesNo(*b),
            ExprKind::Name(n) => self.get(n, span)?,
            ExprKind::Unary { op, operand } => {
                let v = self.expr(operand)?;
                match (op, v) {
                    (UnaryOp::Not, Value::YesNo(b)) => Value::YesNo(!b),
                    (UnaryOp::Negate, Value::Decimal(d)) => Value::Decimal(d.negate()),
                    (UnaryOp::Negate, Value::Whole(n)) => {
                        Value::Whole(n.checked_neg().ok_or_else(|| whole_overflow(span))?)
                    }
                    (UnaryOp::Negate, Value::Approx(x)) => Value::Approx(-x),
                    (UnaryOp::Negate, Value::Money(d, c)) => Value::Money(d.negate(), c),
                    (UnaryOp::Negate, Value::Percent(d)) => Value::Percent(d.negate()),
                    (UnaryOp::Negate, j @ Value::Jet(_)) => {
                        let zero = num::like(&j, num::Num::zero());
                        self.binary(BinaryOp::Subtract, zero, j, true, false, span)?
                    }
                    _ => return Err(internal(span)),
                }
            }
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::And => Value::YesNo(self.yes_no(left)? && self.yes_no(right)?),
                BinaryOp::Or => Value::YesNo(self.yes_no(left)? || self.yes_no(right)?),
                BinaryOp::Equal
                | BinaryOp::NotEqual
                | BinaryOp::Less
                | BinaryOp::Greater
                | BinaryOp::LessEqual
                | BinaryOp::GreaterEqual => {
                    let l = self.expr(left)?;
                    let r = self.expr(right)?;
                    let ord = self.compare(&l, &r, is_literal(left), is_literal(right), span)?;
                    Value::YesNo(match op {
                        BinaryOp::Equal => ord == Ordering::Equal,
                        BinaryOp::NotEqual => ord != Ordering::Equal,
                        BinaryOp::Less => ord == Ordering::Less,
                        BinaryOp::Greater => ord == Ordering::Greater,
                        BinaryOp::LessEqual => ord != Ordering::Greater,
                        _ => ord != Ordering::Less,
                    })
                }
                _ => {
                    let l = self.expr(left)?;
                    let r = self.expr(right)?;
                    self.binary(*op, l, r, is_literal(left), is_literal(right), span)?
                }
            },
            ExprKind::As { value, ty } => {
                if let ExprKind::Missing = value.kind {
                    return Ok(Value::Missing);
                }
                let v = self.expr(value)?;
                self.convert_as(v, &ty.kind, span)?
            }
            ExprKind::Call { callee, args } => {
                let values = args.iter().map(|a| self.expr(a)).collect::<R<Vec<_>>>()?;
                if is_library(&callee.text) {
                    self.library(&callee.text, values, args, span)?
                        .map_err(|stop| problem(stop, span))?
                } else {
                    self.call(&callee.text, values, args, span)?
                }
            }
            ExprKind::Round {
                mode,
                value,
                places,
            } => {
                let mode = rounding(*mode);
                let v = match self.expr(value)? {
                    Value::Jet(j) => j.value.clone(),
                    other => other,
                };
                match v {
                    Value::Decimal(d) => Value::Decimal(d.round(*places, mode)),
                    Value::Money(d, c) => Value::Money(d.round(*places, mode), c),
                    // Percentages round in percentage points: 3.456% to 2 decimals is 3.46%.
                    Value::Percent(d) => {
                        Value::Percent(d.times_100().round(*places, mode).div_100())
                    }
                    v @ Value::Whole(_) => v,
                    _ => return Err(internal(span)),
                }
            }
            ExprKind::Convert {
                value,
                currency,
                rate,
            } => {
                let v = self.expr(value)?;
                let r = self.expr(rate)?;
                if matches!(v, Value::Jet(_)) || matches!(r, Value::Jet(_)) {
                    return Err(not_differentiable("convert", span));
                }
                match (v, exact(&r)) {
                    (Value::Money(a, _), Some(rate)) => exact_money(
                        Value::Money(
                            a.checked_mul(rate).map_err(|e| arith_error(e, span))?,
                            Arc::from(currency.as_str()),
                        ),
                        span,
                    )?,
                    _ => return Err(internal(span)),
                }
            }
            ExprKind::Split { value, parts } => {
                let v = self.expr(value)?;
                if matches!(v, Value::Jet(_)) {
                    return Err(not_differentiable("split", span));
                }
                let n = self.count(parts, "split … into")?;
                self.split(v, n, value.span, parts.span)?
            }
            ExprKind::Item { index, list } => {
                let i = self.count(index, "item")?;
                let Value::List(items) = self.expr(list)? else {
                    return Err(internal(list.span));
                };
                let len = items.len();
                if i < 1 || i as u64 > len as u64 {
                    return Err(problem(
                        format!(
                            "There's no item {i}: the list has {len} item{}, numbered from 1.",
                            if len == 1 { "" } else { "s" }
                        ),
                        index.span,
                    ));
                }
                items[(i - 1) as usize].clone()
            }
            ExprKind::Aggregate { kind, list } => match self.expr(list)? {
                Value::List(items) => self.aggregate(*kind, &items, span)?,
                Value::Lookup(l) if *kind == Aggregate::Count => {
                    Value::Whole(l.entries().len() as i64)
                }
                _ => return Err(internal(list.span)),
            },
            ExprKind::Lookup(_) | ExprKind::LookupKey { .. } | ExprKind::LookupPart { .. } => {
                self.lookup_expr(e)?
            }
            ExprKind::Backtest {
                strategy,
                bars,
                instrument,
                cash,
            } => {
                let b = self.expr(bars)?;
                let i = self.expr(instrument)?;
                let c = self.expr(cash)?;
                self.backtest(&strategy.text, b, i, c, span)?
            }
            ExprKind::TextOf(inner) => match self.expr(inner)? {
                Value::Jet(j) => Value::Text(Arc::from(j.value.to_string())),
                v => Value::Text(Arc::from(v.to_string())),
            },
            ExprKind::ValueOf(inner) => match self.expr(inner)? {
                Value::Money(d, _) => Value::Decimal(d),
                Value::Jet(j) => match &j.value {
                    Value::Money(d, _) => Value::Jet(Arc::new(value::Jet {
                        value: Value::Decimal(*d),
                        d1: j.d1,
                        d2: j.d2,
                    })),
                    _ => return Err(internal(span)),
                },
                _ => return Err(internal(span)),
            },
            ExprKind::Field { value, field } => match self.expr(value)? {
                Value::Record(r) => r.get(&field.text).cloned().ok_or_else(|| internal(span))?,
                _ => return Err(internal(span)),
            },
            ExprKind::Construct { record, fields } => self.construct(record, fields, span)?,
            ExprKind::Where { .. }
            | ExprKind::Sorted { .. }
            | ExprKind::Grouped { .. }
            | ExprKind::Keyed { .. }
            | ExprKind::Each { .. } => self.list_phrase(e)?,
            ExprKind::Missing => Value::Missing,
            ExprKind::Date { year, month, day } => {
                Value::Date(dates::from_civil(*year, *month, *day))
            }
            ExprKind::DateShift {
                amount,
                unit,
                later,
                date,
            } => {
                let n = self.count(amount, unit.word())?;
                let n = if *later { n } else { -n };
                let d = match self.expr(date)? {
                    Value::Date(d) => d,
                    Value::Time(t) => {
                        let step = unit.nanos().ok_or_else(|| internal(span))?;
                        return n
                            .checked_mul(step)
                            .and_then(|by| t.checked_add(by))
                            .map(Value::Time)
                            .ok_or_else(|| {
                                problem(
                                    "This time would be outside what Doll can hold: 1677-09-21 to 2262-04-11.",
                                    span,
                                )
                            });
                    }
                    _ => return Err(internal(date.span)),
                };
                let moved = match unit {
                    DateUnit::Days => d.checked_add(n),
                    DateUnit::Weeks => n.checked_mul(7).and_then(|w| d.checked_add(w)),
                    DateUnit::Months => dates::add_months(d, n),
                    DateUnit::Years => n.checked_mul(12).and_then(|m| dates::add_months(d, m)),
                    _ => return Err(internal(span)),
                };
                match moved {
                    Some(m) if (dates::FIRST..=dates::LAST).contains(&m) => Value::Date(m),
                    _ => {
                        return Err(problem(
                            "This date would be outside the years 0001 to 9999.",
                            span,
                        ));
                    }
                }
            }
            ExprKind::Time {
                year,
                month,
                day,
                nanos,
                zone,
            } => {
                let tz = match zone {
                    None => doll_syntax::time::utc(),
                    Some(z) => doll_syntax::time::zone(z).ok_or_else(|| internal(span))?,
                };
                Value::Time(
                    doll_syntax::time::moment(&tz, *year, *month, *day, *nanos)
                        .map_err(|why| problem(why, span))?,
                )
            }
            ExprKind::SecondsBetween { from, to } => {
                let (Value::Time(a), Value::Time(b)) = (self.expr(from)?, self.expr(to)?) else {
                    return Err(internal(span));
                };
                let diff = Dec::parse(&(i128::from(b) - i128::from(a)).to_string())
                    .ok_or_else(|| internal(span))?;
                Value::Decimal(
                    diff.checked_div(Dec::from_i64(1_000_000_000))
                        .map_err(|e| arith_error(e, span))?,
                )
            }
            ExprKind::DaysBetween { from, to } => {
                let (Value::Date(a), Value::Date(b)) = (self.expr(from)?, self.expr(to)?) else {
                    return Err(internal(span));
                };
                Value::Whole(b - a)
            }
            ExprKind::BusinessDay(date) => match self.expr(date)? {
                Value::Date(d) => Value::YesNo(dates::weekday(d) <= 5),
                _ => return Err(internal(span)),
            },
            ExprKind::DatePart { part, date } => match self.expr(date)? {
                Value::Date(d) => {
                    let (y, m, day) = dates::to_civil(d);
                    Value::Whole(match part {
                        DatePart::Year => i64::from(y),
                        DatePart::Month => i64::from(m),
                        DatePart::Day => i64::from(day),
                    })
                }
                _ => return Err(internal(span)),
            },
            ExprKind::NewRandom(seed) => {
                let s = self.count(seed, "random with seed")?;
                Value::Random(rng::Rng::new(s))
            }
            ExprKind::Derivative {
                second,
                expr,
                var,
                at,
            } => {
                let x = self.expr(at)?;
                let (value, d1, d2) = self.derivative(expr, &[(var, x.clone())], 0, span)?;
                let d = if *second {
                    d2.add(d2).map_err(|m| problem(m, span))?
                } else {
                    d1
                };
                Self::derivative_value(&value, &x, d)
            }
            ExprKind::Gradient { expr, vars, at } => {
                let xs = at.iter().map(|a| self.expr(a)).collect::<R<Vec<_>>>()?;
                let pairs: Vec<(&Name, Value)> = vars.iter().zip(xs.iter().cloned()).collect();
                let mut out = Vec::new();
                for (i, x) in xs.iter().enumerate() {
                    let (value, d1, _) = self.derivative(expr, &pairs, i, span)?;
                    out.push(Self::derivative_value(&value, x, d1));
                }
                Value::List(Arc::new(out))
            }
            ExprKind::Integral {
                expr,
                var,
                from,
                to,
                tolerance,
            } => {
                let from = match from {
                    Bound::Value(e) => Some(self.expr(e)?),
                    Bound::MinusInfinity => None,
                    Bound::Infinity => {
                        return Err(problem("The lower limit can't be `infinity`.", span));
                    }
                };
                let to = match to {
                    Bound::Value(e) => Some(self.expr(e)?),
                    Bound::Infinity => None,
                    Bound::MinusInfinity => {
                        return Err(problem("The upper limit can't be `-infinity`.", span));
                    }
                };
                let tolerance = match tolerance {
                    Some(t) => Some(num::raw(&self.expr(t)?).ok_or_else(|| internal(span))?),
                    None => None,
                };
                match self.integral(expr, var, from, to, tolerance, span)? {
                    Ok(v) => v,
                    Err(reason) => Value::Failed(Arc::from(reason.as_str())),
                }
            }
            ExprKind::Solve {
                left,
                right,
                var,
                search,
            } => match self.solve(left, right, var, search, span)? {
                Ok(v) => v,
                Err(reason) => Value::Failed(Arc::from(reason.as_str())),
            },
            ExprKind::Optimise {
                maximise,
                expr,
                var,
                low,
                high,
            } => match self.optimise(*maximise, expr, var, low, high, span)? {
                Ok(v) => v,
                Err(reason) => Value::Failed(Arc::from(reason.as_str())),
            },
            ExprKind::Matrix(rows) => self.matrix_literal(rows)?,
            ExprKind::MatrixOp { op, args } => self.matrix_op(*op, args, span)?,
            ExprKind::Signal { op, args } => self.signal(*op, args, span)?,
            ExprKind::Read(r) => self.read_data(r, span)?,
            ExprKind::NextRandom {
                distribution,
                generator,
            } => {
                let slot = self
                    .scopes
                    .iter_mut()
                    .rev()
                    .find_map(|s| s.get_mut(generator.text.as_str()))
                    .ok_or_else(|| internal(span))?;
                let Value::Random(r) = &mut slot.value else {
                    return Err(internal(span));
                };
                Value::Approx(match distribution {
                    Distribution::Normal => r.normal(),
                    Distribution::Uniform => r.uniform(),
                })
            }
            ExprKind::IsMissing { value, negated } => {
                let missing = matches!(self.expr(value)?, Value::Missing);
                Value::YesNo(missing != *negated)
            }
            ExprKind::OrElse { value, fallback } => match self.expr_or_stop(value)? {
                Ok(Value::Missing | Value::Failed(_)) | Err(_) => self.expr(fallback)?,
                Ok(v) => v,
            },
            ExprKind::OrStop(value) => match self
                .expr_or_stop(value)?
                .map_err(|stop| problem(stop, span))?
            {
                Value::Failed(reason) => {
                    let who = match &value.kind {
                        ExprKind::Call { callee, .. } => format!("`{}`", callee.text),
                        ExprKind::Integral { .. } => "The integral".into(),
                        ExprKind::Solve { .. } => "`solve`".into(),
                        ExprKind::Optimise { maximise: true, .. } => "`maximise`".into(),
                        ExprKind::Optimise { .. } => "`minimise`".into(),
                        ExprKind::MatrixOp { op, .. } => format!("`{}`", op.word()),
                        ExprKind::Read(_) => {
                            return Err(problem(format!("The data can't be read. {reason}"), span));
                        }
                        _ => "A formula".into(),
                    };
                    return Err(problem(format!("{who} failed: {reason}"), span));
                }
                Value::Missing => {
                    return Err(problem(
                        format!(
                            "`{}` is missing, so the program stops here.",
                            expr_text(value)
                        ),
                        span,
                    ));
                }
                v => v,
            },
        })
    }

    /// Evaluates an expression; a call to one of Doll's own functions that has no
    /// answer for its inputs gives `Err(reason)` instead of stopping the program.
    fn expr_or_stop(&mut self, e: &'p Expr) -> R<Result<Value, stdlib::Stop>> {
        if let ExprKind::Call { callee, args } = &e.kind
            && is_library(&callee.text)
        {
            let values = args.iter().map(|a| self.expr(a)).collect::<R<Vec<_>>>()?;
            return self.library(&callee.text, values, args, e.span);
        }
        self.expr(e).map(Ok)
    }

    fn library(
        &mut self,
        name: &str,
        values: Vec<Value>,
        exprs: &'p [Expr],
        span: Span,
    ) -> R<Result<Value, stdlib::Stop>> {
        if name != "min" && name != "max" && values.iter().any(|v| matches!(v, Value::Jet(_))) {
            let name_owned = name.to_string();
            let mut plain =
                |me: &mut Self, vals: Vec<Value>| me.library_plain(&name_owned, vals, exprs, span);
            return self.jet_library(name, values, &mut plain, span);
        }
        self.library_plain(name, values, exprs, span)
    }

    fn library_plain(
        &mut self,
        name: &str,
        values: Vec<Value>,
        exprs: &'p [Expr],
        span: Span,
    ) -> R<Result<Value, stdlib::Stop>> {
        if name == "min" || name == "max" {
            let mut best = values[0].clone();
            let mut best_lit = is_literal(&exprs[0]);
            for (v, e) in values.iter().zip(exprs).skip(1) {
                let lit = is_literal(e);
                let ord = self.compare(v, &best, lit, best_lit, span)?;
                let better = if name == "max" {
                    ord == Ordering::Greater
                } else {
                    ord == Ordering::Less
                };
                // Keep the kind both sides share, as calculations do.
                let (b, c) = adapt(best.clone(), v.clone(), best_lit, lit);
                if better {
                    best = c;
                    best_lit = lit;
                } else {
                    best = b;
                }
            }
            return Ok(Ok(best));
        }
        let (module, base) = match doll_syntax::library::split_tagged(name) {
            Some((m, b)) => (m, b),
            None => ("", name),
        };
        if module == "matrix" {
            return Ok(Ok(match matrix::module_function(base, &values[0], span)? {
                Ok(v) => v,
                Err(reason) => Value::Failed(Arc::from(reason.as_str())),
            }));
        }
        let result = stdlib::call(module, base, &values);
        Ok(match result {
            Ok(v) => Ok(exact_money(v, span)?),
            Err(stop) => Err(stop),
        })
    }

    fn call(&mut self, name: &str, args: Vec<Value>, exprs: &'p [Expr], span: Span) -> R<Value> {
        if name == "quotient" || name == "remainder" {
            let a = self.whole_of(&args[0], exprs[0].span, name)?;
            let b = self.whole_of(&args[1], exprs[1].span, name)?;
            if b == 0 {
                return Err(problem("You can't divide by zero.", exprs[1].span));
            }
            let result = if name == "quotient" {
                a.checked_div(b)
            } else {
                a.checked_rem(b)
            };
            return result.map(Value::Whole).ok_or_else(|| whole_overflow(span));
        }
        let (params, body, strategy) = *self.formulas.get(name).ok_or_else(|| internal(span))?;
        if let Some(v) = self.call_native(name, params, &args) {
            return Ok(v);
        }
        let mut scope = HashMap::new();
        for ((param, v), arg) in params.iter().zip(args).zip(exprs) {
            let (v, decimals) = match &param.ty {
                Some(t) => {
                    let v = coerce(v, &t.kind);
                    let v = match t.decimals {
                        Some(n) => fix(v, n, &format!("`{}`", param.name.text), arg.span)?,
                        None => v,
                    };
                    (v, t.decimals)
                }
                None => (v, None),
            };
            scope.insert(param.name.text.as_str(), Slot { value: v, decimals });
        }
        if strategy {
            let position = params
                .get(1)
                .and_then(|p| scope.get(p.name.text.as_str()))
                .map(|s| s.value.clone())
                .ok_or_else(|| internal(span))?;
            return self.run_strategy(body, scope, &position, span);
        }
        let saved = std::mem::replace(&mut self.scopes, vec![scope]);
        let saved_capture = self.capture.take();
        self.formula_depth += 1;
        let flow = self.statements(&body.statements);
        self.formula_depth -= 1;
        self.capture = saved_capture;
        self.scopes = saved;
        match flow? {
            Flow::Answer(v) => Ok(v),
            Flow::Fail(reason) => Ok(Value::Failed(reason)),
            Flow::Next => Err(internal(span)),
        }
    }

    fn construct(&mut self, record: &Name, given: &'p [(Name, Expr)], span: Span) -> R<Value> {
        let fields = *self
            .records
            .get(record.text.as_str())
            .ok_or_else(|| internal(span))?;
        let mut values: HashMap<&str, (Value, Span)> = HashMap::new();
        for (name, value) in given {
            let v = self.expr(value)?;
            values.insert(&name.text, (v, value.span));
        }
        let mut out = Vec::with_capacity(fields.len());
        for field in fields {
            let (v, vspan) = values
                .remove(field.name.text.as_str())
                .ok_or_else(|| internal(span))?;
            let v = coerce(v, &field.ty.kind);
            let v = match field.ty.decimals {
                Some(n) => fix(v, n, &format!("`{}`", field.name.text), vspan)?,
                None => v,
            };
            out.push((Arc::from(field.name.text.as_str()), v));
        }
        Ok(Value::Record(Arc::new(Record {
            name: Arc::from(record.text.as_str()),
            fields: out,
        })))
    }

    fn convert_as(&self, v: Value, to: &TypeKind, span: Span) -> R<Value> {
        Ok(match (v, to) {
            (Value::Missing, _) => Value::Missing,
            (Value::Matrix(m), to) if !matches!(to, TypeKind::Matrix(_)) => {
                let data = m
                    .data
                    .iter()
                    .map(|e| self.convert_as(e.clone(), to, span))
                    .collect::<R<Vec<_>>>()?;
                Value::Matrix(Arc::new(value::Matrix {
                    rows: m.rows,
                    cols: m.cols,
                    data,
                }))
            }
            (Value::Jet(j), to) => {
                let value = self.convert_as(j.value.clone(), to, span)?;
                let approx = matches!(value, Value::Approx(_));
                let k = |n: num::Num| {
                    if approx { num::Num::Approx(n.f()) } else { n }
                };
                Value::Jet(Arc::new(value::Jet {
                    value,
                    d1: k(j.d1),
                    d2: k(j.d2),
                }))
            }
            (v, TypeKind::Maybe(inner)) => self.convert_as(v, &inner.kind, span)?,
            (Value::Decimal(d), TypeKind::Whole) => Value::Whole(d.to_i64().ok_or_else(|| {
                problem(
                    format!(
                        "{} can't become a whole number: it has a fraction, or is too large.",
                        d.to_plain(0)
                    ),
                    span,
                )
                .with_help("round it first, such as `round x to 0 decimals as whole`")
            })?),
            (Value::Decimal(d), TypeKind::Approximate) => Value::Approx(d.to_f64()),
            (Value::Whole(n), TypeKind::Decimal) => Value::Decimal(Dec::from_i64(n)),
            (Value::Whole(n), TypeKind::Approximate) => Value::Approx(n as f64),
            (Value::Approx(x), TypeKind::Decimal) => {
                Value::Decimal(Dec::from_f64(x).ok_or_else(|| internal(span))?)
            }
            (Value::Approx(x), TypeKind::Whole) => {
                if x.fract() != 0.0 || x.abs() >= 9.2e18 {
                    return Err(problem(
                        format!(
                            "{x} can't become a whole number: it has a fraction, or is too large."
                        ),
                        span,
                    ));
                }
                Value::Whole(x as i64)
            }
            (Value::Percent(d), TypeKind::Decimal) => Value::Decimal(d),
            (v, _) => v,
        })
    }

    fn split(&self, v: Value, n: i64, vspan: Span, nspan: Span) -> R<Value> {
        let Value::Money(amount, currency) = v else {
            return Err(internal(vspan));
        };
        if n < 1 {
            return Err(problem(
                format!("`split` needs at least 1 part, but this is {n}."),
                nspan,
            ));
        }
        let unit = Dec::from_i64(10i64.pow(minor_units(&currency)));
        let smallest = amount
            .checked_mul(unit)
            .ok()
            .and_then(|d| d.to_i64())
            .ok_or_else(|| {
                problem(
                    format!(
                        "`split` shares out whole {}s, but {} {currency} has a smaller fraction.",
                        unit_name(&currency),
                        amount.to_plain(0)
                    ),
                    vspan,
                )
                .with_help("round it first, such as `round x to 2 decimals`")
            })?;
        // Share out the smallest units; the first parts take any that are left over,
        // so the parts always add up to the amount.
        let base = smallest / n;
        let left = smallest % n;
        let step = if smallest < 0 { -1 } else { 1 };
        let parts = (0..n)
            .map(|i| {
                let units = base + if i < left.abs() { step } else { 0 };
                let part = Dec::from_i64(units).checked_div(unit).unwrap_or(Dec::ZERO);
                Value::Money(part, currency.clone())
            })
            .collect();
        Ok(Value::List(Arc::new(parts)))
    }

    fn aggregate(&mut self, kind: Aggregate, items: &[Value], span: Span) -> R<Value> {
        match kind {
            Aggregate::First => return Ok(items.first().cloned().unwrap_or(Value::Missing)),
            Aggregate::Last => return Ok(items.last().cloned().unwrap_or(Value::Missing)),
            _ => {}
        }
        if kind == Aggregate::Count {
            return Ok(Value::Whole(items.len() as i64));
        }
        if kind.needs_stats() && items.iter().any(|v| matches!(v, Value::Jet(_))) {
            return Err(not_differentiable(&format!("{} of", kind.word()), span));
        }
        if matches!(
            kind,
            Aggregate::Median
                | Aggregate::StandardDeviation
                | Aggregate::Variance
                | Aggregate::Range
                | Aggregate::Quartiles
        ) {
            return stdlib::list_statistic(kind.word(), items).map_err(|stop| problem(stop, span));
        }
        let Some(first) = items.first().cloned() else {
            return match kind {
                // An empty list has no largest or smallest item.
                Aggregate::Largest | Aggregate::Smallest => Ok(Value::Missing),
                _ => Err(problem(
                    format!(
                        "`{} of` needs at least one item, but the list is empty.",
                        kind.word()
                    ),
                    span,
                )),
            };
        };
        let mut acc = first;
        for item in &items[1..] {
            acc = match kind {
                Aggregate::Total | Aggregate::Average => {
                    self.binary(BinaryOp::Add, acc, item.clone(), false, false, span)?
                }
                Aggregate::Largest => {
                    if self.compare(item, &acc, false, false, span)? == Ordering::Greater {
                        item.clone()
                    } else {
                        acc
                    }
                }
                _ => {
                    if self.compare(item, &acc, false, false, span)? == Ordering::Less {
                        item.clone()
                    } else {
                        acc
                    }
                }
            };
        }
        if kind == Aggregate::Average {
            let n = Value::Decimal(Dec::from_i64(items.len() as i64));
            acc = self.binary(BinaryOp::Divide, acc, n, false, true, span)?;
        }
        Ok(acc)
    }

    // ===== calculations =====

    /// Calls the machine code of formula `name`, if it has some and these inputs suit
    /// it. `None` means the interpreter works the call out (it gives the same answer,
    /// and says what is wrong if anything is).
    fn call_native(&self, name: &str, params: &[Param], args: &[Value]) -> Option<Value> {
        let compiled = self.native.as_ref()?.get(name)?;
        let mut raw = Vec::with_capacity(args.len());
        for (p, v) in params.iter().zip(args) {
            let kind = &p.ty.as_ref()?.kind;
            raw.push(match coerce(v.clone(), kind) {
                Value::Whole(n) => n as u64,
                Value::Approx(x) => x.to_bits(),
                Value::YesNo(b) => u64::from(b),
                _ => return None,
            });
        }
        let answer = compiled.call(&raw)?;
        Some(match compiled.answer {
            doll_native::Kind::Whole => Value::Whole(answer as i64),
            doll_native::Kind::Approx => Value::Approx(f64::from_bits(answer)),
            doll_native::Kind::YesNo => Value::YesNo(answer != 0),
        })
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        l: Value,
        r: Value,
        l_lit: bool,
        r_lit: bool,
        span: Span,
    ) -> R<Value> {
        use Value::*;
        if let (Text(a), Text(b)) = (&l, &r) {
            return Ok(Text(Arc::from(format!("{a}{b}"))));
        }
        if matches!(l, Matrix(_)) || matches!(r, Matrix(_)) {
            return self.matrix_binary(op, l, r, l_lit, r_lit, span);
        }
        if matches!(l, Jet(_)) || matches!(r, Jet(_)) {
            return self.jet_binary(op, l, r, l_lit, r_lit, span);
        }
        let err = |e| arith_error(e, span);
        let (l, r) = adapt(l, r, l_lit, r_lit);
        let result = match (l, r) {
            (Decimal(a), Decimal(b)) => Decimal(self.decimal_op(op, a, b, span)?),
            (Whole(a), Whole(b)) => match op {
                BinaryOp::Add => Whole(a.checked_add(b).ok_or_else(|| whole_overflow(span))?),
                BinaryOp::Subtract => Whole(a.checked_sub(b).ok_or_else(|| whole_overflow(span))?),
                BinaryOp::Multiply => Whole(a.checked_mul(b).ok_or_else(|| whole_overflow(span))?),
                _ => Decimal(self.decimal_op(op, Dec::from_i64(a), Dec::from_i64(b), span)?),
            },
            (Approx(a), Approx(b)) => Approx(finite(
                match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Subtract => a - b,
                    BinaryOp::Multiply => a * b,
                    BinaryOp::Divide => a / b,
                    _ => a.powf(b),
                },
                span,
            )?),
            (Money(a, c), Money(b, _)) => match op {
                BinaryOp::Add => Money(a.checked_add(b).map_err(err)?, c),
                BinaryOp::Subtract => Money(a.checked_sub(b).map_err(err)?, c),
                BinaryOp::Divide => Decimal(a.checked_div(b).map_err(err)?),
                _ => return Err(internal(span)),
            },
            (Money(a, c), x) => {
                let f = exact(&x).ok_or_else(|| internal(span))?;
                match op {
                    BinaryOp::Multiply => Money(a.checked_mul(f).map_err(err)?, c),
                    BinaryOp::Divide => Money(a.checked_div(f).map_err(err)?, c),
                    _ => return Err(internal(span)),
                }
            }
            (x, Money(b, c)) if op == BinaryOp::Multiply => {
                let f = exact(&x).ok_or_else(|| internal(span))?;
                Money(f.checked_mul(b).map_err(err)?, c)
            }
            (Percent(a), Percent(b)) => match op {
                BinaryOp::Add => Percent(a.checked_add(b).map_err(err)?),
                BinaryOp::Subtract => Percent(a.checked_sub(b).map_err(err)?),
                BinaryOp::Multiply => Percent(a.checked_mul(b).map_err(err)?),
                BinaryOp::Divide => Decimal(a.checked_div(b).map_err(err)?),
                _ => return Err(internal(span)),
            },
            (Percent(a), x) => {
                let b = exact(&x).ok_or_else(|| internal(span))?;
                match op {
                    BinaryOp::Add => Decimal(a.checked_add(b).map_err(err)?),
                    BinaryOp::Subtract => Decimal(a.checked_sub(b).map_err(err)?),
                    BinaryOp::Multiply => Decimal(a.checked_mul(b).map_err(err)?),
                    BinaryOp::Divide => Percent(a.checked_div(b).map_err(err)?),
                    _ => return Err(internal(span)),
                }
            }
            (x, Percent(b)) => {
                let a = exact(&x).ok_or_else(|| internal(span))?;
                match op {
                    BinaryOp::Add => Decimal(a.checked_add(b).map_err(err)?),
                    BinaryOp::Subtract => Decimal(a.checked_sub(b).map_err(err)?),
                    BinaryOp::Multiply => Decimal(a.checked_mul(b).map_err(err)?),
                    BinaryOp::Divide => Decimal(a.checked_div(b).map_err(err)?),
                    _ => return Err(internal(span)),
                }
            }
            _ => return Err(internal(span)),
        };
        exact_money(result, span)
    }

    fn decimal_op(&self, op: BinaryOp, a: Dec, b: Dec, span: Span) -> R<Dec> {
        let err = |e| arith_error(e, span);
        match op {
            BinaryOp::Add => a.checked_add(b).map_err(err),
            BinaryOp::Subtract => a.checked_sub(b).map_err(err),
            BinaryOp::Multiply => a.checked_mul(b).map_err(err),
            BinaryOp::Divide => a.checked_div(b).map_err(err),
            _ => {
                if b.to_i64().is_some_and(|n| n < 0) && a.is_zero() {
                    return Err(arith_error(ArithError::DivideByZero, span));
                }
                hp::power(a, b).map_err(|e| match e {
                    hp::MathError::Domain(m) => problem(m, span),
                    hp::MathError::Overflow => arith_error(ArithError::Overflow, span),
                })
            }
        }
    }

    fn compare(&self, l: &Value, r: &Value, l_lit: bool, r_lit: bool, span: Span) -> R<Ordering> {
        use Value::*;
        // A comparison looks at values, not at their derivatives.
        let strip = |v: &Value| match v {
            Jet(j) => j.value.clone(),
            other => other.clone(),
        };
        let (l, r) = adapt(strip(l), strip(r), l_lit, r_lit);
        Ok(match (&l, &r) {
            (Decimal(a), Decimal(b)) | (Money(a, _), Money(b, _)) | (Percent(a), Percent(b)) => {
                a.compare(*b)
            }
            (Whole(a), Whole(b)) => a.cmp(b),
            (Approx(a), Approx(b)) => a.partial_cmp(b).ok_or_else(|| internal(span))?,
            (Text(a), Text(b)) | (Choice(a), Choice(b)) => a.cmp(b),
            (YesNo(a), YesNo(b)) => a.cmp(b),
            (Date(a), Date(b)) | (Time(a), Time(b)) => a.cmp(b),
            _ => return Err(internal(span)),
        })
    }
}

fn not_differentiable(what: &str, span: Span) -> Diagnostic {
    problem(
        format!("`{what}` can't be part of a calculation that is being differentiated."),
        span,
    )
    .with_help("work out the derivative of a calculation without it")
}

/// Whether `name` is one of Doll's own functions rather than a formula of the program.
fn is_library(name: &str) -> bool {
    doll_syntax::library::CORE_FUNCTIONS.contains(&name)
        && name != "quotient"
        && name != "remainder"
        || doll_syntax::library::split_tagged(name).is_some()
}

/// A short description of an expression for messages: its name, if it has one.
fn expr_text(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Field { value, field } => format!("{}.{}", expr_text(value), field.text),
        ExprKind::Aggregate { kind, list } => format!("{} of {}", kind.word(), expr_text(list)),
        _ => "This value".into(),
    }
}

#[cfg(test)]
mod tests;
