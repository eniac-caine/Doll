//! The Doll type checker.
//!
//! It works out the kind of every value (`decimal`, `whole`, `approximate`, money in a
//! currency, percent, text, yes/no or a list) and reports calculations that make no
//! financial sense, such as adding USD to EUR. The rules are in `docs/types.md`.

mod ty;

pub use ty::{Currency, Ty};

use doll_syntax::ast::{
    Aggregate, BinaryOp, Block, Expr, ExprKind, Name, Param, Program, Stmt, StmtKind, UnaryOp,
};
use doll_syntax::{Diagnostic, Span};
use std::collections::{HashMap, HashSet};

/// Formulas every program can use without defining them.
const BUILTINS: &[&str] = &["quotient", "remainder"];

/// Checks a parsed program and returns its problems, sorted by position.
///
/// Only call this on a program that parsed without problems: a half-parsed program
/// gives confusing follow-on reports.
pub fn check(program: &Program, source: &str) -> Vec<Diagnostic> {
    let mut checker = Checker {
        src: source,
        diagnostics: Vec::new(),
        seen: HashSet::new(),
        formulas: HashMap::new(),
        top_names: HashMap::new(),
        scopes: vec![HashMap::new()],
        formula: None,
        stack: Vec::new(),
        cache: HashMap::new(),
        cycles: HashSet::new(),
    };
    checker.collect(program);
    checker.statements(&program.statements);
    let mut diagnostics = checker.diagnostics;
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    diagnostics
}

/// Whether a value was written directly as a number. Written numbers take whatever
/// kind the other side of a calculation needs (`docs/types.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lit {
    No,
    /// A number without a fraction, such as `360`.
    Int,
    /// A number with a fraction, such as `0.05`.
    Frac,
}

#[derive(Debug, Clone)]
struct Val {
    ty: Ty,
    lit: Lit,
}

impl Val {
    fn of(ty: Ty) -> Val {
        Val { ty, lit: Lit::No }
    }

    fn unknown() -> Val {
        Val::of(Ty::Unknown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameKind {
    /// Named with `is` or `are`.
    Fixed,
    /// Named with `starts at`.
    Changing,
    /// The counter of `for each … from … to`.
    Counter,
    /// The item of `for each … in`.
    Item,
    /// A formula input.
    Input,
}

#[derive(Debug, Clone)]
struct Binding {
    ty: Ty,
    kind: NameKind,
    span: Span,
}

#[derive(Clone, Copy)]
struct FormulaDef<'p> {
    name: &'p Name,
    params: &'p [Param],
    body: &'p Block,
}

struct FormulaCtx {
    name: String,
    answers: Vec<(Ty, Span)>,
}

struct Checker<'p> {
    src: &'p str,
    diagnostics: Vec<Diagnostic>,
    /// Problems already reported. A formula body is checked once for each way it is
    /// called, and each problem should be reported only once.
    seen: HashSet<(usize, usize, String)>,
    formulas: HashMap<&'p str, FormulaDef<'p>>,
    /// Every name given a value at the top level, and where.
    top_names: HashMap<&'p str, Span>,
    scopes: Vec<HashMap<String, Binding>>,
    /// The formula being checked, if any.
    formula: Option<FormulaCtx>,
    /// Formulas being worked out, innermost last; used to find formulas that call themselves.
    stack: Vec<String>,
    /// The answer kind of each formula for each combination of input kinds.
    cache: HashMap<(String, Vec<Ty>), Ty>,
    /// Formulas that use each other in a circle, already reported.
    cycles: HashSet<Vec<String>>,
}

impl<'p> Checker<'p> {
    // ----- reporting -----

    fn error(&mut self, d: Diagnostic) {
        if self
            .seen
            .insert((d.span.start, d.span.end, d.message.clone()))
        {
            self.diagnostics.push(d);
        }
    }

    fn text(&self, span: Span) -> &'p str {
        self.src.get(span.start..span.end).unwrap_or("")
    }

    fn line_of(&self, offset: usize) -> usize {
        self.src[..offset.min(self.src.len())].matches('\n').count() + 1
    }

    // ----- names -----

    fn collect(&mut self, program: &'p Program) {
        for stmt in &program.statements {
            match &stmt.kind {
                StmtKind::Formula { name, params, body } => {
                    if BUILTINS.contains(&name.text.as_str()) {
                        self.error(
                            Diagnostic::new(
                                format!("`{}` is already a built-in formula.", name.text),
                                name.span,
                            )
                            .with_help("choose a different name"),
                        );
                    } else if let Some(first) = self.formulas.get(name.text.as_str()) {
                        let line = self.line_of(first.name.span.start);
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "There's already a formula called `{}`, on line {line}.",
                                    name.text
                                ),
                                name.span,
                            )
                            .with_help("give one of them a different name"),
                        );
                    } else {
                        self.formulas
                            .insert(&name.text, FormulaDef { name, params, body });
                    }
                }
                StmtKind::Binding { name, .. }
                | StmtKind::ListBinding { name, .. }
                | StmtKind::Variable { name, .. } => {
                    self.top_names.entry(&name.text).or_insert(name.span);
                }
                _ => {}
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
            .cloned()
    }

    /// Reports a name that can't be used for a new value. Returns whether it is free.
    fn name_is_free(&mut self, name: &Name, kind: NameKind) -> bool {
        if self.formulas.contains_key(name.text.as_str()) || BUILTINS.contains(&name.text.as_str())
        {
            self.error(
                Diagnostic::new(
                    format!("`{}` is already the name of a formula.", name.text),
                    name.span,
                )
                .with_help("choose a different name"),
            );
            return false;
        }
        if let Some(existing) = self.lookup(&name.text) {
            let line = self.line_of(existing.span.start);
            let help = match kind {
                NameKind::Fixed => {
                    "choose a different name. If the value needs to change, name it with `starts at` and change it with `becomes`"
                }
                NameKind::Changing => "to change it, write `becomes` instead of `starts at`",
                _ => "choose a different name",
            };
            self.error(
                Diagnostic::new(
                    format!("`{}` already has a value, named on line {line}.", name.text),
                    name.span,
                )
                .with_help(help),
            );
            return false;
        }
        true
    }

    fn declare(&mut self, name: &Name, ty: Ty, kind: NameKind) {
        if self.name_is_free(name, kind) {
            self.scopes.last_mut().expect("a scope").insert(
                name.text.clone(),
                Binding {
                    ty,
                    kind,
                    span: name.span,
                },
            );
        }
    }

    fn unknown_name(&mut self, text: &str, span: Span) {
        let defined_at = self.top_names.get(text).copied();
        if let (Some(ctx), Some(_)) = (&self.formula, defined_at) {
            let formula = ctx.name.clone();
            self.error(
                Diagnostic::new(
                    format!(
                        "A formula can only use its inputs and the values it names itself, and `{text}` is named outside `{formula}`."
                    ),
                    span,
                )
                .with_help(format!("add `{text}` as an input of `{formula}`")),
            );
            return;
        }
        if let Some(def) = defined_at.filter(|d| d.start > span.start && self.formula.is_none()) {
            let line = self.line_of(def.start);
            self.error(
                Diagnostic::new(format!("`{text}` is used before it is named."), span).with_help(
                    format!("move this after line {line}, where `{text}` is named"),
                ),
            );
            return;
        }
        let help = match self.suggest(text) {
            Some(near) => format!("did you mean `{near}`?"),
            None => format!("name it first, such as `{text} is …;`"),
        };
        self.error(
            Diagnostic::new(format!("I don't know what `{text}` is."), span).with_help(help),
        );
    }

    /// The closest visible name, if one is close enough to be a typing mistake.
    fn suggest(&self, text: &str) -> Option<String> {
        let names = self
            .scopes
            .iter()
            .flat_map(|s| s.keys().map(String::as_str))
            .chain(self.formulas.keys().copied())
            .chain(BUILTINS.iter().copied());
        let limit = if text.len() <= 3 { 1 } else { 2 };
        names
            .map(|n| (edit_distance(text, n), n))
            .filter(|(d, _)| *d <= limit)
            .min()
            .map(|(_, n)| n.to_string())
    }

    /// The kind of a name that may change, or a report of why it can't.
    fn changeable(&mut self, name: &Name) -> Option<Ty> {
        let Some(binding) = self.lookup(&name.text) else {
            self.unknown_name(&name.text, name.span);
            return None;
        };
        let n = &name.text;
        let (message, help) = match binding.kind {
            NameKind::Changing => return Some(binding.ty),
            NameKind::Fixed => {
                let line = self.line_of(binding.span.start);
                (
                    format!("`{n}` was named with `is`, so it can't change."),
                    format!("if it needs to change, write `{n} starts at …;` on line {line}"),
                )
            }
            NameKind::Counter => (
                format!("`{n}` counts the loop, so it can't be changed."),
                "use a separate value that `starts at` something".to_string(),
            ),
            NameKind::Item => (
                format!("`{n}` stands for each item of the list in turn, so it can't be changed."),
                "use a separate value that `starts at` something".to_string(),
            ),
            NameKind::Input => (
                format!("`{n}` is an input to the formula, so it can't be changed."),
                format!("name a new value from it, such as `new_{n} is {n} …;`"),
            ),
        };
        self.error(Diagnostic::new(message, name.span).with_help(help));
        None
    }

    // ----- statements -----

    /// Checks statements in order. Returns whether they always give a formula's answer.
    fn statements(&mut self, stmts: &'p [Stmt]) -> bool {
        let mut answered = false;
        let mut reported = false;
        for stmt in stmts {
            if answered && !reported {
                self.error(
                    Diagnostic::new(
                        "This line can never run, because the formula has already given its answer.",
                        stmt.span,
                    )
                    .with_help("remove it, or move it before `answer`"),
                );
                reported = true;
            }
            answered |= self.stmt(stmt);
        }
        answered
    }

    fn block(&mut self, block: &'p Block, names: Vec<(String, Binding)>) -> bool {
        self.scopes.push(names.into_iter().collect());
        let answered = self.statements(&block.statements);
        self.scopes.pop();
        answered
    }

    fn loop_name(&mut self, name: &Name, ty: Ty, kind: NameKind) -> Vec<(String, Binding)> {
        if self.name_is_free(name, kind) {
            vec![(
                name.text.clone(),
                Binding {
                    ty,
                    kind,
                    span: name.span,
                },
            )]
        } else {
            Vec::new()
        }
    }

    fn stmt(&mut self, stmt: &'p Stmt) -> bool {
        match &stmt.kind {
            StmtKind::Binding { name, value } => {
                let v = self.expr(value);
                self.declare(name, v.ty, NameKind::Fixed);
            }
            StmtKind::Variable { name, value } => {
                let v = self.expr(value);
                self.declare(name, v.ty, NameKind::Changing);
            }
            StmtKind::ListBinding { name, items } => {
                let mut elem: Option<Ty> = None;
                for item in items {
                    let v = self.expr(item);
                    elem = Some(match elem {
                        None => v.ty,
                        Some(first) => self.list_item(first, v, item.span),
                    });
                }
                let ty = Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)));
                self.declare(name, ty, NameKind::Fixed);
            }
            StmtKind::Reassign { name, value } => {
                let v = self.expr(value);
                if let Some(target) = self.changeable(name) {
                    self.assign(name, &target, &v, value.span);
                }
            }
            StmtKind::Add { amount, target } | StmtKind::Subtract { amount, target } => {
                let v = self.expr(amount);
                if let Some(t) = self.changeable(target) {
                    let op = if matches!(stmt.kind, StmtKind::Add { .. }) {
                        BinaryOp::Add
                    } else {
                        BinaryOp::Subtract
                    };
                    // `add x to total` is `total + x`.
                    let result = self.arith(
                        op,
                        (Val::of(t.clone()), target.span),
                        (v, amount.span),
                        stmt.span,
                    );
                    self.assign(target, &t, &result, amount.span);
                }
            }
            StmtKind::If {
                branches,
                otherwise,
            } => {
                let mut all = true;
                for (condition, body) in branches {
                    let v = self.expr(condition);
                    self.expect_yes_no(&v, condition.span);
                    all &= self.block(body, Vec::new());
                }
                return match otherwise {
                    Some(body) => self.block(body, Vec::new()) && all,
                    None => false,
                };
            }
            StmtKind::Check {
                subject,
                arms,
                otherwise,
            } => return self.check_stmt(stmt, subject, arms, otherwise.as_ref()),
            StmtKind::Repeat { count, body } => {
                let v = self.expr(count);
                self.expect_count(&v, count.span, "The number of repeats");
                self.block(body, Vec::new());
            }
            StmtKind::ForRange {
                var,
                from,
                to,
                body,
            } => {
                for bound in [from, to] {
                    let v = self.expr(bound);
                    self.expect_count(&v, bound.span, "Each end of the range");
                }
                let names = self.loop_name(var, Ty::Whole, NameKind::Counter);
                self.block(body, names);
            }
            StmtKind::ForIn { var, list, body } => {
                let v = self.expr(list);
                let elem = match v.ty {
                    Ty::List(t) => *t,
                    Ty::Unknown => Ty::Unknown,
                    other => {
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "`for each … in` goes through a list, but this is {}.",
                                    other.describe()
                                ),
                                list.span,
                            )
                            .with_help("to count, write `for each n from 1 to 10`"),
                        );
                        Ty::Unknown
                    }
                };
                let names = self.loop_name(var, elem, NameKind::Item);
                self.block(body, names);
            }
            StmtKind::Formula { name, .. } => {
                if let Some(def) = self.formulas.get(name.text.as_str()).copied()
                    && std::ptr::eq(def.name, name)
                {
                    self.define_formula(def);
                }
            }
            StmtKind::Answer(value) => {
                let v = self.expr(value);
                if let Some(ctx) = &mut self.formula {
                    ctx.answers.push((v.ty, value.span));
                }
                return true;
            }
            StmtKind::Show(values) => {
                if self.formula.is_some() {
                    self.error(
                        Diagnostic::new(
                            "A formula can't show anything; it only gives an answer.",
                            stmt.span,
                        )
                        .with_help("show the answer where the formula is used"),
                    );
                }
                for value in values {
                    self.expr(value);
                }
            }
        }
        false
    }

    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        subject: &'p Expr,
        arms: &'p [doll_syntax::ast::WhenArm],
        otherwise: Option<&'p Block>,
    ) -> bool {
        let s = self.expr(subject);
        let (mut has_yes, mut has_no) = (false, false);
        let mut all = true;
        for arm in arms {
            for pattern in &arm.patterns {
                let low = self.expr(&pattern.low);
                match &pattern.high {
                    None => {
                        if let ExprKind::YesNo(b) = pattern.low.kind {
                            has_yes |= b;
                            has_no |= !b;
                        }
                        self.compare(
                            BinaryOp::Equal,
                            (s.clone(), subject.span),
                            (low, pattern.low.span),
                            pattern.low.span,
                        );
                    }
                    Some(high_expr) => {
                        let high = self.expr(high_expr);
                        let span = Span::new(pattern.low.span.start, high_expr.span.end);
                        if matches!(s.ty, Ty::Text | Ty::YesNo) {
                            self.error(Diagnostic::new(
                                format!(
                                    "A range like `a to b` needs numbers, money or percentages, but this `check` is on {}.",
                                    s.ty.describe()
                                ),
                                span,
                            ));
                            continue;
                        }
                        for (v, e) in [(low, &pattern.low), (high, high_expr)] {
                            self.compare(
                                BinaryOp::LessEqual,
                                (s.clone(), subject.span),
                                (v, e.span),
                                e.span,
                            );
                        }
                    }
                }
            }
            all &= self.block(&arm.body, Vec::new());
        }
        match otherwise {
            Some(body) => self.block(body, Vec::new()) && all,
            None => {
                let covered = s.ty == Ty::YesNo && has_yes && has_no;
                if !covered && s.ty != Ty::Unknown {
                    self.error(
                        Diagnostic::new(
                            format!(
                                "This `check` doesn't handle every possible value of `{}`.",
                                self.text(subject.span)
                            ),
                            stmt.span,
                        )
                        .with_help("add `otherwise { … }` as the last case"),
                    );
                }
                covered && all
            }
        }
    }

    fn assign(&mut self, name: &Name, target: &Ty, v: &Val, span: Span) {
        if !accepts(target, v) {
            self.error(Diagnostic::new(
                format!(
                    "`{}` holds {}, so it can't become {}.",
                    name.text,
                    target.describe(),
                    v.ty.describe()
                ),
                span,
            ));
        }
    }

    fn list_item(&mut self, first: Ty, v: Val, span: Span) -> Ty {
        if accepts(&first, &v) {
            return first;
        }
        if first == Ty::Whole && v.ty == Ty::Decimal {
            return Ty::Decimal;
        }
        self.error(Diagnostic::new(
            format!(
                "Every item of a list must be the same kind, but this is {} and the first item is {}.",
                v.ty.describe(),
                first.describe()
            ),
            span,
        ));
        first
    }

    fn expect_yes_no(&mut self, v: &Val, span: Span) {
        if !matches!(v.ty, Ty::YesNo | Ty::Unknown) {
            self.error(Diagnostic::new(
                format!(
                    "A condition must be yes or no, but this is {}.",
                    v.ty.describe()
                ),
                span,
            ));
        }
    }

    fn expect_count(&mut self, v: &Val, span: Span, what: &str) {
        if !matches!(v.ty, Ty::Whole | Ty::Decimal | Ty::Unknown) {
            self.error(Diagnostic::new(
                format!(
                    "{what} must be a whole number, but this is {}.",
                    v.ty.describe()
                ),
                span,
            ));
        }
    }

    // ----- formulas -----

    fn define_formula(&mut self, def: FormulaDef<'p>) {
        let mut seen = HashSet::new();
        let mut tys = Vec::new();
        for p in def.params {
            if !seen.insert(p.name.text.as_str()) {
                self.error(Diagnostic::new(
                    format!("`{}` is already an input of this formula.", p.name.text),
                    p.name.span,
                ));
            }
            tys.push(
                p.ty.as_ref()
                    .map_or(Ty::Unknown, |t| Ty::from_type(t, &Currency::Input)),
            );
        }
        self.run_formula(def, tys);
    }

    /// Checks a formula's body with the given input kinds and returns its answer kind.
    fn run_formula(&mut self, def: FormulaDef<'p>, tys: Vec<Ty>) -> Ty {
        let inputs = def
            .params
            .iter()
            .zip(tys)
            .map(|(p, ty)| {
                (
                    p.name.text.clone(),
                    Binding {
                        ty,
                        kind: NameKind::Input,
                        span: p.name.span,
                    },
                )
            })
            .collect();
        let saved_scopes = std::mem::replace(&mut self.scopes, vec![inputs]);
        let saved_ctx = self.formula.replace(FormulaCtx {
            name: def.name.text.clone(),
            answers: Vec::new(),
        });
        self.stack.push(def.name.text.clone());

        let always = self.statements(&def.body.statements);

        self.stack.pop();
        let ctx = std::mem::replace(&mut self.formula, saved_ctx).expect("formula context");
        self.scopes = saved_scopes;

        if !always {
            self.error(
                Diagnostic::new(
                    format!("`{}` doesn't always give an answer.", def.name.text),
                    def.name.span,
                )
                .with_help("make sure every way through it ends with `answer …;`"),
            );
        }

        let mut result: Option<Ty> = None;
        for (ty, span) in ctx.answers {
            result = Some(match result {
                None => ty,
                Some(r) if r == ty || ty == Ty::Unknown => r,
                Some(Ty::Unknown) => ty,
                Some(Ty::Whole | Ty::Decimal) if matches!(ty, Ty::Whole | Ty::Decimal) => {
                    Ty::Decimal
                }
                Some(r) => {
                    self.error(Diagnostic::new(
                        format!(
                            "This answer is {}, but an earlier answer is {}.",
                            ty.describe(),
                            r.describe()
                        ),
                        span,
                    ));
                    r
                }
            });
        }
        result.unwrap_or(Ty::Unknown)
    }

    fn call(&mut self, callee: &Name, args: &'p [Expr], span: Span) -> Val {
        let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
        let name = callee.text.as_str();

        if BUILTINS.contains(&name) {
            if args.len() != 2 {
                self.error(Diagnostic::new(
                    format!("`{name}` takes 2 inputs, but this gives {}.", args.len()),
                    span,
                ));
            }
            for (arg, v) in args.iter().zip(&vals) {
                if !matches!(v.ty, Ty::Whole | Ty::Decimal | Ty::Unknown) {
                    self.error(Diagnostic::new(
                        format!(
                            "`{name}` works on whole numbers, but this is {}.",
                            v.ty.describe()
                        ),
                        arg.span,
                    ));
                }
            }
            return Val::of(Ty::Whole);
        }

        let Some(def) = self.formulas.get(name).copied() else {
            if self.lookup(name).is_some() {
                self.error(Diagnostic::new(
                    format!("`{name}` is a value, not a formula."),
                    callee.span,
                ));
            } else {
                let help = match self.suggest(name) {
                    Some(near) => format!("did you mean `{near}`?"),
                    None => format!("define it with `formula {name}(…) {{ … }}`"),
                };
                self.error(
                    Diagnostic::new(format!("There's no formula called `{name}`."), callee.span)
                        .with_help(help),
                );
            }
            return Val::unknown();
        };

        if let Some(pos) = self.stack.iter().position(|f| f == name) {
            // Report each circle once, whichever formula it is found from.
            let mut members = self.stack[pos..].to_vec();
            members.sort();
            if !self.cycles.insert(members) {
                return Val::unknown();
            }
            let message = if pos + 1 == self.stack.len() {
                format!("A formula can't use itself, so `{name}` can't be used here.")
            } else {
                let chain = self.stack[pos..].join(" → ");
                format!(
                    "`{name}` can't be used here: it would end up using itself ({chain} → {name})."
                )
            };
            self.error(
                Diagnostic::new(message, callee.span)
                    .with_help("use `repeat` or `for each` to work something out step by step"),
            );
            return Val::unknown();
        }

        if args.len() != def.params.len() {
            let n = def.params.len();
            self.error(Diagnostic::new(
                format!(
                    "`{name}` takes {n} input{}, but this gives {}.",
                    if n == 1 { "" } else { "s" },
                    args.len()
                ),
                span,
            ));
            return Val::unknown();
        }

        let mut ok = true;
        let mut currency: Option<Currency> = None;
        let mut tys = Vec::new();
        for ((param, arg), v) in def.params.iter().zip(args).zip(&vals) {
            let Some(declared) = &param.ty else {
                tys.push(v.ty.clone());
                continue;
            };
            let expected = Ty::from_type(declared, &Currency::Input);
            if !accepts(&expected, v) {
                let mut d = Diagnostic::new(
                    format!(
                        "`{}` should be {}, but this is {}.",
                        param.name.text,
                        expected.describe(),
                        v.ty.describe()
                    ),
                    arg.span,
                );
                if expected == Ty::Percent && v.lit != Lit::No {
                    d = d.with_help(format!("did you mean `{}%`?", self.text(arg.span)));
                }
                self.error(d);
                ok = false;
                continue;
            }
            if expected.currency().is_some()
                && let Some(c) = v.ty.currency()
            {
                match &currency {
                    None => currency = Some(c.clone()),
                    Some(first) if first != c => {
                        self.error(Diagnostic::new(
                            format!(
                                "All money inputs to `{name}` must be in the same currency, but this is in {} and an earlier one is in {}.",
                                c.name(),
                                first.name()
                            ),
                            arg.span,
                        ).with_help("convert it first, with `convert … to … at …`"));
                        ok = false;
                    }
                    Some(_) => {}
                }
            }
            tys.push(match (&expected, &v.ty) {
                (_, Ty::Unknown) => expected.clone(),
                (Ty::Decimal | Ty::Whole | Ty::Approximate, _) => expected.clone(),
                _ => v.ty.clone(),
            });
        }
        if !ok {
            return Val::unknown();
        }

        let key = (name.to_string(), tys);
        if let Some(ty) = self.cache.get(&key) {
            return Val::of(ty.clone());
        }
        let answer = self.run_formula(def, key.1.clone());
        self.cache.insert(key, answer.clone());
        Val::of(answer)
    }

    // ----- expressions -----

    fn expr(&mut self, e: &'p Expr) -> Val {
        match &e.kind {
            ExprKind::Number(n) => Val {
                ty: Ty::Decimal,
                lit: if n.contains('.') { Lit::Frac } else { Lit::Int },
            },
            ExprKind::Money { currency, .. } => {
                Val::of(Ty::Money(Currency::Code(currency.clone())))
            }
            ExprKind::Percent(_) => Val::of(Ty::Percent),
            ExprKind::Text(_) => Val::of(Ty::Text),
            ExprKind::YesNo(_) => Val::of(Ty::YesNo),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(b) => Val::of(b.ty),
                None => {
                    self.unknown_name(n, e.span);
                    Val::unknown()
                }
            },
            ExprKind::Unary { op, operand } => {
                let v = self.expr(operand);
                match op {
                    UnaryOp::Not => {
                        self.expect_yes_no(&v, operand.span);
                        Val::of(Ty::YesNo)
                    }
                    UnaryOp::Negate => match v.ty {
                        Ty::Decimal
                        | Ty::Whole
                        | Ty::Approximate
                        | Ty::Money(_)
                        | Ty::Percent
                        | Ty::Unknown => v,
                        other => {
                            self.error(Diagnostic::new(
                                format!(
                                    "`-` works on numbers, money and percentages, not on {}.",
                                    other.describe()
                                ),
                                e.span,
                            ));
                            Val::unknown()
                        }
                    },
                }
            }
            ExprKind::Binary { op, left, right } => {
                let l = self.expr(left);
                let r = self.expr(right);
                match op {
                    BinaryOp::And | BinaryOp::Or => {
                        self.expect_yes_no(&l, left.span);
                        self.expect_yes_no(&r, right.span);
                        Val::of(Ty::YesNo)
                    }
                    BinaryOp::Equal
                    | BinaryOp::NotEqual
                    | BinaryOp::Less
                    | BinaryOp::Greater
                    | BinaryOp::LessEqual
                    | BinaryOp::GreaterEqual => {
                        self.compare(*op, (l, left.span), (r, right.span), e.span);
                        Val::of(Ty::YesNo)
                    }
                    _ => self.arith(*op, (l, left.span), (r, right.span), e.span),
                }
            }
            ExprKind::As { value, ty } => {
                let v = self.expr(value);
                self.convert_as(v, value.span, ty, e.span)
            }
            ExprKind::Call { callee, args } => self.call(callee, args, e.span),
            ExprKind::Round { value, places, .. } => {
                let v = self.expr(value);
                match v.ty {
                    Ty::Decimal | Ty::Whole | Ty::Money(_) | Ty::Percent | Ty::Unknown => {
                        Val::of(v.ty)
                    }
                    Ty::Approximate => {
                        self.error(
                            Diagnostic::new(
                                "`round` gives an exact result, so it needs an exact number, not an approximate one.",
                                value.span,
                            )
                            .with_help(format!(
                                "write `round {} as decimal to {places} decimals`",
                                self.text(value.span)
                            )),
                        );
                        Val::of(Ty::Decimal)
                    }
                    other => {
                        self.error(Diagnostic::new(
                            format!(
                                "`round` works on numbers, money and percentages, not on {}.",
                                other.describe()
                            ),
                            value.span,
                        ));
                        Val::unknown()
                    }
                }
            }
            ExprKind::Convert {
                value,
                currency,
                rate,
            } => {
                let v = self.expr(value);
                let r = self.expr(rate);
                match &v.ty {
                    Ty::Money(Currency::Code(from)) if from == currency => {
                        self.error(Diagnostic::new(
                            format!(
                                "This is already in {currency}, so there's nothing to convert."
                            ),
                            e.span,
                        ));
                    }
                    Ty::Money(_) | Ty::Unknown => {}
                    other => {
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "`convert` changes money from one currency to another, but this is {}.",
                                    other.describe()
                                ),
                                value.span,
                            )
                            .with_help(format!(
                                "to make an amount, write it with a currency, such as `100 {currency}`"
                            )),
                        );
                    }
                }
                if !matches!(r.ty, Ty::Decimal | Ty::Whole | Ty::Unknown) {
                    self.error(Diagnostic::new(
                        format!(
                            "An exchange rate must be an exact plain number, such as `0.92`, but this is {}.",
                            r.ty.describe()
                        ),
                        rate.span,
                    ));
                }
                Val::of(Ty::Money(Currency::Code(currency.clone())))
            }
            ExprKind::Split { value, parts } => {
                let v = self.expr(value);
                let p = self.expr(parts);
                self.expect_count(&p, parts.span, "The number of parts");
                match v.ty {
                    Ty::Money(c) => Val::of(Ty::List(Box::new(Ty::Money(c)))),
                    Ty::Unknown => Val::unknown(),
                    other => {
                        self.error(Diagnostic::new(
                            format!(
                                "`split` shares out an amount of money, but this is {}.",
                                other.describe()
                            ),
                            value.span,
                        ));
                        Val::unknown()
                    }
                }
            }
            ExprKind::Item { index, list } => {
                let i = self.expr(index);
                self.expect_count(&i, index.span, "A list position");
                let l = self.expr(list);
                match l.ty {
                    Ty::List(t) => Val::of(*t),
                    Ty::Unknown => Val::unknown(),
                    other => {
                        self.error(Diagnostic::new(
                            format!(
                                "`item … of` needs a list, but this is {}.",
                                other.describe()
                            ),
                            list.span,
                        ));
                        Val::unknown()
                    }
                }
            }
            ExprKind::Aggregate { kind, list } => {
                let l = self.expr(list);
                self.aggregate(*kind, l, list.span)
            }
            ExprKind::ValueOf(inner) => {
                let v = self.expr(inner);
                match v.ty {
                    Ty::Money(_) | Ty::Unknown => Val::of(Ty::Decimal),
                    other => {
                        self.error(Diagnostic::new(
                            format!(
                                "`value of` takes the number out of an amount of money, but this is {}.",
                                other.describe()
                            ),
                            inner.span,
                        ));
                        Val::unknown()
                    }
                }
            }
        }
    }

    fn aggregate(&mut self, kind: Aggregate, list: Val, span: Span) -> Val {
        let word = kind.word();
        let elem = match list.ty {
            Ty::List(t) => *t,
            Ty::Unknown => return Val::unknown(),
            other => {
                self.error(Diagnostic::new(
                    format!(
                        "`{word} of` needs a list, but this is {}.",
                        other.describe()
                    ),
                    span,
                ));
                return Val::unknown();
            }
        };
        if kind == Aggregate::Count {
            return Val::of(Ty::Whole);
        }
        match elem {
            Ty::Whole if kind == Aggregate::Average => Val::of(Ty::Decimal),
            Ty::Decimal
            | Ty::Whole
            | Ty::Approximate
            | Ty::Money(_)
            | Ty::Percent
            | Ty::Unknown => Val::of(elem),
            other => {
                self.error(Diagnostic::new(
                    format!(
                        "`{word} of` works on numbers, money and percentages, but this is a list of {}.",
                        other.plural()
                    ),
                    span,
                ));
                Val::unknown()
            }
        }
    }

    fn convert_as(
        &mut self,
        v: Val,
        vspan: Span,
        target: &doll_syntax::ast::Type,
        span: Span,
    ) -> Val {
        let to = Ty::from_type(target, &Currency::Input);
        let shown = self.text(vspan);
        let problem: Option<(String, Option<String>)> = match (&v.ty, &to) {
            (Ty::Unknown, _) => None,
            (a, b) if a == b => None,
            (Ty::Money(_), Ty::Money(_)) => None,
            (a, b) if a.is_number() && b.is_number() => None,
            (Ty::Percent, Ty::Decimal) => None,
            (Ty::Money(_), Ty::Approximate) => Some((
                "Money must stay exact, so it can't become approximate.".into(),
                Some(format!("use `value of {shown} as approximate`")),
            )),
            (Ty::Percent, Ty::Approximate) => Some((
                "A percentage must stay exact, so it can't become approximate.".into(),
                Some(format!("use `{shown} as decimal as approximate`")),
            )),
            (Ty::Money(_), b) if b.is_number() => Some((
                format!("Money can't become {} with `as`.", b.describe()),
                Some(format!("use `value of {shown}` to take out the number")),
            )),
            (a, Ty::Money(_)) if a.is_number() => Some((
                "A number can't become money by itself: it needs a currency.".into(),
                Some(format!(
                    "multiply it by an amount, such as `{shown} * 1 USD`"
                )),
            )),
            (a, Ty::Percent) if a.is_number() => Some((
                "A number can't become a percentage with `as`.".into(),
                Some(format!("multiply it by `1%`, such as `{shown} * 1%`")),
            )),
            (a, b) => Some((
                format!(
                    "{} can't be turned into {}.",
                    capitalise(&a.describe()),
                    b.describe()
                ),
                None,
            )),
        };
        match problem {
            None => Val::of(match (&v.ty, &to) {
                (Ty::Money(c), Ty::Money(_)) => Ty::Money(c.clone()),
                (Ty::Unknown, Ty::Money(_)) => Ty::Unknown,
                _ => to,
            }),
            Some((message, help)) => {
                let mut d = Diagnostic::new(message, span);
                if let Some(h) = help {
                    d = d.with_help(h);
                }
                self.error(d);
                Val::unknown()
            }
        }
    }

    // ----- calculations -----

    /// Reports mixing approximate and exact numbers, pointing at the exact side.
    fn mix_error(&mut self, exact: Span, span: Span) {
        self.error(
            Diagnostic::new(
                "You can't mix approximate and exact values without saying so.",
                span,
            )
            .with_help(format!("write `({} as approximate)`", self.text(exact))),
        );
    }

    /// Combines two plain numbers. Written numbers take the kind of the other side.
    fn numbers(&mut self, (l, ls): (&Val, Span), (r, rs): (&Val, Span), span: Span) -> Ty {
        match (&l.ty, &r.ty) {
            (a, b) if a == b => a.clone(),
            (Ty::Whole, Ty::Decimal) if r.lit == Lit::Int => Ty::Whole,
            (Ty::Decimal, Ty::Whole) if l.lit == Lit::Int => Ty::Whole,
            (Ty::Whole, Ty::Decimal) | (Ty::Decimal, Ty::Whole) => Ty::Decimal,
            (Ty::Approximate, _) if r.lit != Lit::No => Ty::Approximate,
            (_, Ty::Approximate) if l.lit != Lit::No => Ty::Approximate,
            (Ty::Approximate, _) => {
                self.mix_error(rs, span);
                Ty::Unknown
            }
            _ => {
                self.mix_error(ls, span);
                Ty::Unknown
            }
        }
    }

    fn arith(&mut self, op: BinaryOp, left: (Val, Span), right: (Val, Span), span: Span) -> Val {
        let (l, ls) = left;
        let (r, rs) = right;
        if l.ty == Ty::Unknown || r.ty == Ty::Unknown {
            return Val::unknown();
        }
        let verb = match op {
            BinaryOp::Add => "add",
            BinaryOp::Subtract => "subtract",
            BinaryOp::Multiply => "multiply",
            BinaryOp::Divide => "divide",
            _ => "raise",
        };
        for (v, s) in [(&l, ls), (&r, rs)] {
            if matches!(v.ty, Ty::Text | Ty::YesNo | Ty::List(_)) {
                let mut d = Diagnostic::new(
                    format!(
                        "You can't {verb} {}: calculations work on numbers, money and percentages.",
                        v.ty.describe()
                    ),
                    s,
                );
                if v.ty == Ty::Text && op == BinaryOp::Add {
                    d = d.with_help(
                        "to show several values together, separate them with commas: `show a, b;`",
                    );
                } else if matches!(v.ty, Ty::List(_)) {
                    d = d.with_help(
                        "use `total of`, `average of` or `item … of` to work with a list",
                    );
                }
                self.error(d);
                return Val::unknown();
            }
        }
        let ty = match op {
            BinaryOp::Add | BinaryOp::Subtract => self.add_sub(op, (&l, ls), (&r, rs), span),
            BinaryOp::Multiply => self.multiply((&l, ls), (&r, rs), span),
            BinaryOp::Divide => self.divide((&l, ls), (&r, rs), span),
            _ => self.power((&l, ls), (&r, rs), span),
        };
        Val::of(ty)
    }

    /// Reports money mixed with a plain number in `+`, `-` or a comparison.
    fn money_and_number(&mut self, money: &Currency, number: (&Val, Span), span: Span, what: &str) {
        let (v, s) = number;
        let shown = self.text(s);
        let d = if v.lit != Lit::No {
            let code = match money {
                Currency::Code(c) => c.as_str(),
                Currency::Input => "USD",
            };
            Diagnostic::new(format!("Is {shown} an amount of money?"), s)
                .with_help(format!("write `{shown} {code}`"))
        } else if v.ty == Ty::Percent {
            Diagnostic::new(format!("You can't {what} money and a percentage."), span).with_help(
                format!("to work out {shown} of an amount, multiply: `amount * {shown}`"),
            )
        } else {
            Diagnostic::new(
                format!("You can't {what} money and {}.", v.ty.describe()),
                span,
            )
            .with_help("a plain number has no currency; multiply it by an amount such as `1 USD` to make it money")
        };
        self.error(d);
    }

    fn currency_mismatch(&mut self, a: &Currency, message: String, rs: Span, span: Span) {
        let shown = self.text(rs);
        self.error(Diagnostic::new(message, span).with_help(format!(
            "convert one of them first, such as `convert {shown} to {} at rate`",
            a.name()
        )));
    }

    fn add_sub(
        &mut self,
        op: BinaryOp,
        (l, ls): (&Val, Span),
        (r, rs): (&Val, Span),
        span: Span,
    ) -> Ty {
        let what = if op == BinaryOp::Add {
            "add"
        } else {
            "subtract"
        };
        match (&l.ty, &r.ty) {
            (Ty::Money(a), Ty::Money(b)) => {
                if a == b {
                    return Ty::Money(a.clone());
                }
                let message = if op == BinaryOp::Add {
                    format!("You can't add {} and {}.", a.name(), b.name())
                } else {
                    format!("You can't subtract {} from {}.", b.name(), a.name())
                };
                self.currency_mismatch(a, message, rs, span);
                Ty::Unknown
            }
            (Ty::Money(c), _) => {
                self.money_and_number(c, (r, rs), span, what);
                Ty::Unknown
            }
            (_, Ty::Money(c)) => {
                self.money_and_number(c, (l, ls), span, what);
                Ty::Unknown
            }
            (Ty::Percent, Ty::Percent) => Ty::Percent,
            (Ty::Percent, Ty::Approximate) => {
                self.mix_error(ls, span);
                Ty::Unknown
            }
            (Ty::Approximate, Ty::Percent) => {
                self.mix_error(rs, span);
                Ty::Unknown
            }
            (Ty::Percent, _) | (_, Ty::Percent) => Ty::Decimal,
            _ => self.numbers((l, ls), (r, rs), span),
        }
    }

    fn multiply(&mut self, (l, ls): (&Val, Span), (r, rs): (&Val, Span), span: Span) -> Ty {
        match (&l.ty, &r.ty) {
            (Ty::Money(_), Ty::Money(_)) => {
                self.error(
                    Diagnostic::new("Multiplying money by money has no meaning.", span)
                        .with_help("to use the number in an amount, write `value of …`"),
                );
                Ty::Unknown
            }
            (Ty::Money(_), Ty::Approximate) | (Ty::Approximate, Ty::Money(_)) => {
                let money = if matches!(l.ty, Ty::Money(_)) { ls } else { rs };
                self.error(
                    Diagnostic::new(
                        "Money must stay exact, so it can't be multiplied by an approximate number.",
                        span,
                    )
                    .with_help(format!(
                        "to use it in a model, write `value of {} as approximate`",
                        self.text(money)
                    )),
                );
                Ty::Unknown
            }
            (Ty::Money(c), _) | (_, Ty::Money(c)) => Ty::Money(c.clone()),
            (Ty::Percent, Ty::Percent) => Ty::Percent,
            (Ty::Percent, Ty::Approximate) => {
                self.mix_error(ls, span);
                Ty::Unknown
            }
            (Ty::Approximate, Ty::Percent) => {
                self.mix_error(rs, span);
                Ty::Unknown
            }
            // 8% of 50 is the plain number 4.
            (Ty::Percent, _) | (_, Ty::Percent) => Ty::Decimal,
            _ => self.numbers((l, ls), (r, rs), span),
        }
    }

    fn divide(&mut self, (l, ls): (&Val, Span), (r, rs): (&Val, Span), span: Span) -> Ty {
        match (&l.ty, &r.ty) {
            (Ty::Money(a), Ty::Money(b)) => {
                if a == b {
                    return Ty::Decimal;
                }
                let message = format!("You can't divide {} by {}.", a.name(), b.name());
                self.currency_mismatch(a, message, rs, span);
                Ty::Unknown
            }
            (Ty::Money(_), Ty::Approximate) => {
                self.error(
                    Diagnostic::new(
                        "Money must stay exact, so it can't be divided by an approximate number.",
                        span,
                    )
                    .with_help(format!(
                        "to use it in a model, write `value of {} as approximate`",
                        self.text(ls)
                    )),
                );
                Ty::Unknown
            }
            (Ty::Money(c), _) => Ty::Money(c.clone()),
            (_, Ty::Money(_)) => {
                self.error(Diagnostic::new(
                    format!("You can't divide {} by money.", l.ty.describe()),
                    span,
                ));
                Ty::Unknown
            }
            (Ty::Percent, Ty::Percent) => Ty::Decimal,
            (Ty::Percent, Ty::Approximate) => {
                self.mix_error(ls, span);
                Ty::Unknown
            }
            (Ty::Approximate, Ty::Percent) => {
                self.mix_error(rs, span);
                Ty::Unknown
            }
            // A yearly rate divided by 12 is still a rate.
            (Ty::Percent, _) => Ty::Percent,
            (_, Ty::Percent) => Ty::Decimal,
            _ => match self.numbers((l, ls), (r, rs), span) {
                Ty::Whole => Ty::Decimal,
                other => other,
            },
        }
    }

    fn power(&mut self, (l, ls): (&Val, Span), (r, rs): (&Val, Span), span: Span) -> Ty {
        let problem = match (&l.ty, &r.ty) {
            (Ty::Money(_), _) => Some(("You can't raise money to a power.".to_string(), None)),
            (_, Ty::Money(_)) => Some(("A power can't be money.".to_string(), None)),
            (Ty::Percent, _) => Some((
                "You can't raise a percentage to a power.".to_string(),
                Some(format!(
                    "for growth, write `(1 + {}) ^ {}`",
                    self.text(ls),
                    self.text(rs)
                )),
            )),
            (_, Ty::Percent) => Some((
                "A power must be a plain number, not a percentage.".to_string(),
                None,
            )),
            _ => None,
        };
        if let Some((message, help)) = problem {
            let mut d = Diagnostic::new(message, span);
            if let Some(h) = help {
                d = d.with_help(h);
            }
            self.error(d);
            return Ty::Unknown;
        }
        match self.numbers((l, ls), (r, rs), span) {
            Ty::Whole => Ty::Decimal,
            other => other,
        }
    }

    fn compare(&mut self, op: BinaryOp, left: (Val, Span), right: (Val, Span), span: Span) {
        let (l, ls) = left;
        let (r, rs) = right;
        let equality = matches!(op, BinaryOp::Equal | BinaryOp::NotEqual);
        match (&l.ty, &r.ty) {
            (Ty::Unknown, _) | (_, Ty::Unknown) => {}
            (Ty::Money(a), Ty::Money(b)) => {
                if a != b {
                    let message = format!("You can't compare {} with {}.", a.name(), b.name());
                    self.currency_mismatch(a, message, rs, span);
                }
            }
            (Ty::Money(c), _) => self.money_and_number(c, (&r, rs), span, "compare"),
            (_, Ty::Money(c)) => self.money_and_number(c, (&l, ls), span, "compare"),
            (Ty::Percent, Ty::Percent) => {}
            (Ty::Percent, n) | (n, Ty::Percent) if n.is_number() => {
                let (plain, ps) = if l.ty == Ty::Percent {
                    (&r, rs)
                } else {
                    (&l, ls)
                };
                let mut d =
                    Diagnostic::new("You can't compare a percentage with a plain number.", span);
                if plain.lit != Lit::No {
                    d = d.with_help(format!("did you mean `{}%`?", self.text(ps)));
                }
                self.error(d);
            }
            (a, b) if a.is_number() && b.is_number() => {
                self.numbers((&l, ls), (&r, rs), span);
            }
            (Ty::Text, Ty::Text) | (Ty::YesNo, Ty::YesNo) => {
                if !equality {
                    self.error(Diagnostic::new(
                        format!(
                            "Only `==` and `!=` work on {}; `{}` needs numbers, money or percentages.",
                            l.ty.plural(),
                            op.symbol()
                        ),
                        span,
                    ));
                }
            }
            (Ty::List(_), _) | (_, Ty::List(_)) => {
                self.error(
                    Diagnostic::new("Lists can't be compared directly.", span)
                        .with_help("compare their items, or `total of` them"),
                );
            }
            (a, b) => {
                self.error(Diagnostic::new(
                    format!("You can't compare {} with {}.", a.describe(), b.describe()),
                    span,
                ));
            }
        }
    }
}

/// Whether a value can go where a value of kind `expected` is needed.
fn accepts(expected: &Ty, v: &Val) -> bool {
    match (expected, &v.ty) {
        (Ty::Unknown, _) | (_, Ty::Unknown) => true,
        (a, b) if a == b => true,
        (Ty::Money(Currency::Input), Ty::Money(_)) => true,
        // Whole numbers become decimals exactly.
        (Ty::Decimal, Ty::Whole) => true,
        // Written numbers take whatever kind is needed.
        (Ty::Whole, Ty::Decimal) => v.lit == Lit::Int,
        (Ty::Approximate, Ty::Decimal | Ty::Whole) => v.lit != Lit::No,
        (Ty::List(a), Ty::List(b)) => accepts(a, &Val::of((**b).clone())),
        _ => false,
    }
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The number of single-character edits that turn `a` into `b`.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = if ca == *cb {
                prev
            } else {
                1 + prev.min(row[j]).min(cur)
            };
            prev = cur;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests;
