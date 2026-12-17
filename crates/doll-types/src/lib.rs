//! The Doll type checker.
//!
//! It works out the kind of every value (`decimal`, `whole`, `approximate`, money in a
//! currency, percent, text, yes/no, lists, records, choices and values that might be
//! missing) and reports calculations that make no financial sense, such as adding USD to
//! EUR. The rules are in `docs/types.md`.

mod charts;
mod data;
mod library;
mod lookups;
mod market;
mod maths;
mod speed;
mod tables;
mod ty;

pub use ty::{Currency, Ty};

use doll_syntax::ast::{
    Aggregate, BinaryOp, Block, Expr, ExprKind, Field, Name, Param, Program, Stmt, StmtKind, Type,
    TypeKind, UnaryOp, WhenArm,
};
use doll_syntax::{Diagnostic, Span};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Formulas every program can use without defining them.
const BUILTINS: &[&str] = doll_syntax::library::CORE_FUNCTIONS;

/// Words that name the built-in kinds.
const KIND_WORDS: &[&str] = &[
    "decimal",
    "whole",
    "approximate",
    "money",
    "percent",
    "text",
    "yes_no",
    "list",
    "date",
    "random",
    "matrix",
];

/// Checks a parsed program and returns its problems, sorted by position.
///
/// Only call this on a program that parsed without problems: a half-parsed program
/// gives confusing follow-on reports.
pub fn check(program: &Program, source: &str) -> Vec<Diagnostic> {
    check_files(program, source, &[0])
}

/// What the checker learned about a name where it is written, for editors: what it
/// is, and where it was defined. Spans are in the checked text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// Where the name is written.
    pub span: Span,
    /// What it is, such as "an amount in USD" or "a formula that gives a percentage".
    pub description: String,
    /// Where it was defined, if in the program.
    pub defined_at: Option<Span>,
}

/// Checks a program made from several files joined into one text. `starts` is where
/// each file begins in `source`, so line numbers in messages count from its own file.
pub fn check_files(program: &Program, source: &str, starts: &[usize]) -> Vec<Diagnostic> {
    check_with_facts(program, source, starts).0
}

/// Like [`check_files`], and also says what each name is where it is written.
pub fn check_with_facts(
    program: &Program,
    source: &str,
    starts: &[usize],
) -> (Vec<Diagnostic>, Vec<Fact>) {
    let mut checker = Checker {
        src: source,
        starts: starts.to_vec(),
        test_base: None,
        test_names: HashMap::new(),
        diagnostics: Vec::new(),
        seen: HashSet::new(),
        formulas: HashMap::new(),
        records: HashMap::new(),
        choices: HashMap::new(),
        options: HashMap::new(),
        top_names: HashMap::new(),
        scopes: vec![HashMap::new()],
        formula: None,
        parallel: None,
        reading: None,
        watches: Vec::new(),
        stack: Vec::new(),
        cache: HashMap::new(),
        cycles: HashSet::new(),
        facts: Vec::new(),
    };
    checker.collect(program);
    // The names that define things say what they define.
    let mut defs: Vec<(Span, String)> = Vec::new();
    for (name, def) in &checker.records {
        let fields: Vec<String> = def.fields.iter().map(|f| format!("`{}`", f.name)).collect();
        defs.push((
            def.span,
            format!("record `{name}`, with {}", fields.join(", ")),
        ));
    }
    for (name, (span, options)) in &checker.choices {
        let options: Vec<String> = options.iter().map(|o| format!("`{o}`")).collect();
        defs.push((*span, format!("choice `{name}`: {}", options.join(", "))));
    }
    for (name, def) in &checker.formulas {
        let what = if def.strategy { "strategy" } else { "formula" };
        defs.push((def.name.span, format!("{what} `{name}`")));
    }
    for (span, description) in defs {
        checker.fact(span, description, Some(span));
    }
    checker.statements(&program.statements);
    let mut diagnostics = checker.diagnostics;
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    // Names from other files carry a tag inside the program; people never see it.
    for d in &mut diagnostics {
        d.message = doll_syntax::untag(&d.message);
        d.help = d.help.as_deref().map(doll_syntax::untag);
    }
    // A formula's body is checked for each call; keep one fact per place.
    let mut seen = HashSet::new();
    let mut facts: Vec<Fact> = checker
        .facts
        .into_iter()
        .filter(|f| seen.insert((f.span.start, f.span.end)))
        .collect();
    for f in &mut facts {
        f.description = doll_syntax::untag(&f.description);
    }
    (diagnostics, facts)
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
    /// The most decimal places the value can have, if known. Percentages count the
    /// places of the fraction: `3.5%` is `0.035`, so 3 places.
    places: Option<u32>,
}

impl Val {
    fn of(ty: Ty) -> Val {
        Val {
            ty,
            lit: Lit::No,
            places: None,
        }
    }

    fn exact(ty: Ty, places: Option<u32>) -> Val {
        Val {
            ty,
            lit: Lit::No,
            places,
        }
    }

    fn unknown() -> Val {
        Val::of(Ty::Unknown)
    }
}

fn max_places(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    Some(a?.max(b?))
}

fn sum_places(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    a?.checked_add(b?)
}

/// The decimal places in a written number, such as 2 for `19.99`.
fn written_places(n: &str) -> u32 {
    n.split_once('.').map_or(0, |(_, f)| f.len() as u32)
}

/// The digits of a written number from its first non-zero digit to its last, such as 3
/// for `0.0120` and 1 for `1000`.
fn significant_digits(n: &str) -> usize {
    let digits: String = n.chars().filter(char::is_ascii_digit).collect();
    digits.trim_start_matches('0').trim_end_matches('0').len()
}

/// The places of the stored value for `with N decimals`: a percentage's places count
/// percentage points, so its fraction has two more.
fn stored_places(ty: &Ty, decimals: u32) -> u32 {
    match ty {
        Ty::Percent => decimals + 2,
        Ty::Maybe(inner) => stored_places(inner, decimals),
        _ => decimals,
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
    /// Inside a list phrase such as `where`: `it`, or a field of the item.
    PerItem,
}

#[derive(Debug, Clone)]
struct Binding {
    ty: Ty,
    kind: NameKind,
    span: Span,
    /// `with N decimals`, if declared.
    decimals: Option<u32>,
    places: Option<u32>,
    /// For a field inside a list phrase: where the value it hides is named, if the
    /// program has a value with the same name outside the phrase.
    shadows: Option<Span>,
}

#[derive(Clone, Copy)]
struct FormulaDef<'p> {
    name: &'p Name,
    params: &'p [Param],
    body: &'p Block,
    realtime: bool,
    /// A `strategy`, which decides with `buy` and `sell` instead of answering.
    strategy: bool,
}

#[derive(Debug, Clone)]
struct FieldDef {
    name: String,
    /// With `Currency::Input` for its money.
    ty: Ty,
    decimals: Option<u32>,
}

#[derive(Debug, Clone)]
struct RecordDef {
    span: Span,
    fields: Vec<FieldDef>,
    has_money: bool,
}

#[derive(Debug, Clone)]
struct Answer {
    ty: Ty,
    places: Option<u32>,
    can_fail: bool,
}

struct FormulaCtx {
    name: String,
    /// A `realtime formula`, which must always be fast.
    realtime: bool,
    /// A strategy, which can `buy`, `sell` and `limit`.
    strategy: bool,
    answers: Vec<(Ty, Option<u32>, Span)>,
    can_fail: bool,
}

type RecordAsts<'p> = Vec<(&'p Name, &'p Vec<Field>)>;

struct Checker<'p> {
    src: &'p str,
    /// Where each file starts in `src`.
    starts: Vec<usize>,
    /// While checking a test: the number of scopes outside it. Values there can't change.
    test_base: Option<usize>,
    /// Each test's name, and where it is.
    test_names: HashMap<String, Span>,
    diagnostics: Vec<Diagnostic>,
    /// Problems already reported. A formula body is checked once for each way it is
    /// called, and each problem should be reported only once.
    seen: HashSet<(usize, usize, String)>,
    formulas: HashMap<&'p str, FormulaDef<'p>>,
    records: HashMap<String, RecordDef>,
    /// Each choice, where it is defined, and its options in order.
    choices: HashMap<String, (Span, Vec<String>)>,
    /// Each option and the choice it belongs to.
    options: HashMap<String, String>,
    /// Every name given a value at the top level, and where.
    top_names: HashMap<&'p str, Span>,
    /// What each name is where it is written, for editors.
    facts: Vec<Fact>,
    scopes: Vec<HashMap<String, Binding>>,
    /// The formula being checked, if any.
    formula: Option<FormulaCtx>,
    /// While checking the body of `for each … at the same time`.
    parallel: Option<speed::Parallel>,
    /// While checking the condition of `repeat … until`: the names it reads.
    reading: Option<Vec<String>>,
    /// The `repeat … until` loops whose bodies are being checked, innermost last.
    watches: Vec<lookups::Watch>,
    /// Formulas being worked out, innermost last; used to find formulas that use themselves.
    stack: Vec<String>,
    /// The answer of each formula for each combination of input kinds.
    cache: HashMap<(String, Vec<Ty>), Answer>,
    /// Formulas that use each other in a circle, already reported.
    cycles: HashSet<Vec<String>>,
}

impl<'p> Checker<'p> {
    // ===== reporting =====

    fn fact(&mut self, span: Span, description: String, defined_at: Option<Span>) {
        self.facts.push(Fact {
            span,
            description,
            defined_at,
        });
    }

    fn error(&mut self, d: Diagnostic) {
        if self
            .seen
            .insert((d.span.start, d.span.end, d.message.clone()))
        {
            self.diagnostics.push(d);
        }
    }

    fn problem(&mut self, message: impl Into<String>, span: Span) {
        self.error(Diagnostic::new(message, span));
    }

    fn problem_help(&mut self, message: impl Into<String>, span: Span, help: impl Into<String>) {
        self.error(Diagnostic::new(message, span).with_help(help));
    }

    fn text(&self, span: Span) -> &'p str {
        self.src.get(span.start..span.end).unwrap_or("")
    }

    fn line_of(&self, offset: usize) -> usize {
        let offset = offset.min(self.src.len());
        let start = self
            .starts
            .iter()
            .copied()
            .filter(|s| *s <= offset)
            .max()
            .unwrap_or(0);
        self.src[start..offset].matches('\n').count() + 1
    }

    // ===== definitions =====

    fn collect(&mut self, program: &'p Program) {
        // Records and choices first, so every kind can be resolved.
        let mut record_asts: RecordAsts<'p> = Vec::new();
        for stmt in &program.statements {
            match &stmt.kind {
                StmtKind::Record { name, fields } if self.type_name_is_free(name) => {
                    self.records.insert(
                        name.text.clone(),
                        RecordDef {
                            span: name.span,
                            fields: Vec::new(),
                            has_money: false,
                        },
                    );
                    record_asts.push((name, fields));
                }
                StmtKind::Choice { name, options } => {
                    if !self.type_name_is_free(name) {
                        continue;
                    }
                    let mut list = Vec::new();
                    for option in options {
                        if let Some(other) = self.options.get(&option.text).cloned() {
                            let message = if other == name.text {
                                format!("`{}` is already an option of `{other}`.", option.text)
                            } else {
                                format!(
                                    "`{}` is already an option of `{other}`, so it can't also be an option of `{}`.",
                                    option.text, name.text
                                )
                            };
                            self.problem_help(
                                message,
                                option.span,
                                "give each option its own name",
                            );
                            continue;
                        }
                        self.options.insert(option.text.clone(), name.text.clone());
                        list.push(option.text.clone());
                    }
                    self.choices.insert(name.text.clone(), (name.span, list));
                }
                _ => {}
            }
        }

        // Which records hold money, directly or through other records.
        for (name, _) in &record_asts {
            let mut visiting = HashSet::new();
            let money = record_has_money(&name.text, &record_asts, &mut visiting);
            if let Some(def) = self.records.get_mut(&name.text) {
                def.has_money = money;
            }
        }

        // Fields.
        for (name, fields) in &record_asts {
            let mut seen = HashSet::new();
            let mut defs = Vec::new();
            for field in fields.iter() {
                if !seen.insert(field.name.text.as_str()) {
                    self.problem(
                        format!(
                            "`{}` already has a field called `{}`.",
                            name.text, field.name.text
                        ),
                        field.name.span,
                    );
                    continue;
                }
                let ty = self.resolve(&field.ty, &Currency::Input);
                self.check_decimals_kind(&ty, &field.ty);
                defs.push(FieldDef {
                    name: field.name.text.clone(),
                    ty,
                    decimals: field.ty.decimals,
                });
            }
            if let Some(def) = self.records.get_mut(&name.text) {
                def.fields = defs;
            }
        }

        // A record can't contain itself, or no record of it could ever be made.
        for (name, _) in &record_asts {
            let mut path = vec![name.text.clone()];
            if self.contains_itself(&name.text, &mut path) {
                let chain = path.join(" → ");
                self.problem_help(
                    format!(
                        "`{}` contains itself ({chain}), so no `{}` could ever be made.",
                        name.text, name.text
                    ),
                    name.span,
                    "make the field `… or missing`, or a list",
                );
            }
        }

        for stmt in &program.statements {
            match &stmt.kind {
                StmtKind::Formula {
                    name,
                    params,
                    body,
                    realtime,
                    strategy,
                } => {
                    if BUILTINS.contains(&name.text.as_str()) {
                        self.problem_help(
                            format!("`{}` is already a built-in formula.", name.text),
                            name.span,
                            "choose a different name",
                        );
                    } else if let Some(choice) = self.options.get(&name.text).cloned() {
                        self.problem_help(
                            format!("`{}` is already an option of `{choice}`.", name.text),
                            name.span,
                            "choose a different name",
                        );
                    } else if let Some(first) = self.formulas.get(name.text.as_str()) {
                        let line = self.line_of(first.name.span.start);
                        self.problem_help(
                            format!(
                                "There's already a formula called `{}`, on line {line}.",
                                name.text
                            ),
                            name.span,
                            "give one of them a different name",
                        );
                    } else {
                        self.formulas.insert(
                            &name.text,
                            FormulaDef {
                                name,
                                params,
                                body,
                                realtime: *realtime,
                                strategy: *strategy,
                            },
                        );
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

    /// Reports a record or choice name that is already taken.
    fn type_name_is_free(&mut self, name: &Name) -> bool {
        if KIND_WORDS.contains(&name.text.as_str()) {
            self.problem_help(
                format!("`{}` is already a kind of value.", name.text),
                name.span,
                "choose a different name; records and choices usually start with a capital letter, such as `Account`",
            );
            return false;
        }
        let existing = self
            .records
            .get(&name.text)
            .map(|r| r.span)
            .or_else(|| self.choices.get(&name.text).map(|c| c.0));
        if let Some(span) = existing {
            let line = self.line_of(span.start);
            self.problem_help(
                format!("`{}` is already defined, on line {line}.", name.text),
                name.span,
                "give one of them a different name",
            );
            return false;
        }
        true
    }

    /// Whether the last record on `path` leads back to `target` through direct fields.
    fn contains_itself(&self, target: &str, path: &mut Vec<String>) -> bool {
        let current = path.last().cloned().unwrap_or_default();
        let Some(def) = self.records.get(&current) else {
            return false;
        };
        for field in &def.fields {
            // Only direct fields matter: a list can be empty and a missing value can be missing.
            if let Ty::Record { name, .. } = &field.ty {
                if name == target {
                    path.push(name.clone());
                    return true;
                }
                if path.contains(name) {
                    continue;
                }
                path.push(name.clone());
                if self.contains_itself(target, path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }

    /// The kind a written type names. Money takes `currency`.
    fn resolve(&mut self, t: &Type, currency: &Currency) -> Ty {
        match &t.kind {
            TypeKind::Decimal => Ty::Decimal,
            TypeKind::Whole => Ty::Whole,
            TypeKind::Approximate => Ty::Approximate,
            TypeKind::Money => Ty::Money(currency.clone()),
            TypeKind::Percent => Ty::Percent,
            TypeKind::Text => Ty::Text,
            TypeKind::YesNo => Ty::YesNo,
            TypeKind::Date => Ty::Date,
            TypeKind::Time => Ty::Time,
            TypeKind::Matrix(inner) => Ty::Matrix(Box::new(self.resolve(inner, currency))),
            TypeKind::Random => Ty::Random,
            TypeKind::List(inner) => Ty::List(Box::new(self.resolve(inner, currency))),
            TypeKind::Lookup(key, value) => {
                let k = self.resolve(key, currency);
                self.keyable(&k, key.span, "A lookup");
                let v = self.resolve(value, currency);
                Ty::Lookup(Box::new(k), Box::new(v))
            }
            TypeKind::Maybe(inner) => match self.resolve(inner, currency) {
                Ty::Maybe(t) => Ty::Maybe(t),
                t => Ty::Maybe(Box::new(t)),
            },
            TypeKind::Named(name) => {
                if let Some(def) = self.records.get(name) {
                    Ty::Record {
                        name: name.clone(),
                        currency: def.has_money.then(|| currency.clone()),
                    }
                } else if self.choices.contains_key(name) {
                    Ty::Choice(name.clone())
                } else {
                    let candidates: Vec<&str> = KIND_WORDS
                        .iter()
                        .copied()
                        .chain(self.records.keys().map(String::as_str))
                        .chain(self.choices.keys().map(String::as_str))
                        .collect();
                    let help = match closest(name, candidates) {
                        Some(near) => format!("did you mean `{near}`?"),
                        None => "the kinds are `decimal`, `whole`, `approximate`, `money`, `percent`, `text`, `yes_no`, `list of …` and the names of records and choices".into(),
                    };
                    self.problem_help(format!("`{name}` isn't a kind of value."), t.span, help);
                    Ty::Unknown
                }
            }
        }
    }

    fn check_decimals_kind(&mut self, ty: &Ty, written: &Type) {
        let inner = match ty {
            Ty::Maybe(t) => t,
            t => t,
        };
        if written.decimals.is_some()
            && !matches!(
                inner,
                Ty::Decimal | Ty::Money(_) | Ty::Percent | Ty::Unknown
            )
        {
            self.problem(
                format!(
                    "Only decimal numbers, money and percentages can have a fixed number of decimal places, but these are {}.",
                    ty.plural()
                ),
                written.span,
            );
        }
    }

    // ===== names =====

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
            self.problem_help(
                format!("`{}` is already the name of a formula.", name.text),
                name.span,
                "choose a different name",
            );
            return false;
        }
        if let Some(choice) = self.options.get(&name.text).cloned() {
            self.problem_help(
                format!("`{}` is already an option of `{choice}`.", name.text),
                name.span,
                "choose a different name",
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
            self.problem_help(
                format!("`{}` already has a value, named on line {line}.", name.text),
                name.span,
                help,
            );
            return false;
        }
        true
    }

    fn declare(&mut self, name: &Name, val: &Val, kind: NameKind, decimals: Option<u32>) {
        self.fact(name.span, val.ty.describe(), Some(name.span));
        if self.name_is_free(name, kind) {
            self.scopes.last_mut().expect("a scope").insert(
                name.text.clone(),
                Binding {
                    ty: val.ty.clone(),
                    kind,
                    span: name.span,
                    decimals,
                    shadows: None,
                    places: match decimals {
                        Some(n) => Some(stored_places(&val.ty, n)),
                        None => val.places,
                    },
                },
            );
        }
    }

    fn unknown_name(&mut self, text: &str, span: Span) {
        let defined_at = self.top_names.get(text).copied();
        if let (Some(ctx), Some(_)) = (&self.formula, defined_at) {
            let formula = ctx.name.clone();
            self.problem_help(
                format!(
                    "A formula can only use its inputs and the values it names itself, and `{text}` is named outside `{formula}`."
                ),
                span,
                format!("add `{text}` as an input of `{formula}`"),
            );
            return;
        }
        if let Some(def) = defined_at.filter(|d| d.start > span.start && self.formula.is_none()) {
            let line = self.line_of(def.start);
            self.problem_help(
                format!("`{text}` is used before it is named."),
                span,
                format!("move this after line {line}, where `{text}` is named"),
            );
            return;
        }
        if self.records.contains_key(text) {
            self.problem_help(
                format!("`{text}` is a record: a kind of value, not a value."),
                span,
                format!("make one with `{text} with field value, …`"),
            );
            return;
        }
        if let Some((_, options)) = self.choices.get(text) {
            let example = options.first().cloned().unwrap_or_default();
            self.problem_help(
                format!("`{text}` is a choice: a kind of value, not a value."),
                span,
                format!("use one of its options, such as `{example}`"),
            );
            return;
        }
        let help = match self.suggest(text) {
            Some(near) => format!("did you mean `{near}`?"),
            None => format!("name it first, such as `{text} is …;`"),
        };
        self.problem_help(format!("I don't know what `{text}` is."), span, help);
    }

    /// The closest visible name, if one is close enough to be a typing mistake.
    fn suggest(&self, text: &str) -> Option<String> {
        let names: Vec<&str> = self
            .scopes
            .iter()
            .flat_map(|s| s.keys().map(String::as_str))
            .chain(self.formulas.keys().copied())
            .chain(self.options.keys().map(String::as_str))
            .chain(BUILTINS.iter().copied())
            .collect();
        closest(text, names)
    }

    /// A name that may change, or a report of why it can't.
    fn changeable(&mut self, name: &Name, adding: bool) -> Option<Binding> {
        self.note_loop_change(&name.text);
        if !self.parallel_change(name, adding) {
            return None;
        }
        if let Some(base) = self.test_base {
            let depth = self
                .scopes
                .iter()
                .rposition(|scope| scope.contains_key(&name.text));
            if depth.is_some_and(|d| d < base) {
                self.problem_help(
                    format!(
                        "A test can't change `{}`, which is named outside it.",
                        name.text
                    ),
                    name.span,
                    "name a new value inside the test instead, so every test starts from the same values",
                );
                return None;
            }
        }
        let Some(binding) = self.lookup(&name.text) else {
            if self.options.contains_key(&name.text) {
                self.problem(
                    format!(
                        "`{}` is an option of a choice, so it can't change.",
                        name.text
                    ),
                    name.span,
                );
            } else {
                self.unknown_name(&name.text, name.span);
            }
            return None;
        };
        let n = &name.text;
        let (message, help) = match binding.kind {
            NameKind::Changing => return Some(binding),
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
            NameKind::Item | NameKind::PerItem => (
                format!("`{n}` stands for each item of the list in turn, so it can't be changed."),
                "use a separate value that `starts at` something".to_string(),
            ),
            NameKind::Input => (
                format!("`{n}` is an input to the formula, so it can't be changed."),
                format!("name a new value from it, such as `new_{n} is {n} …;`"),
            ),
        };
        self.problem_help(message, name.span, help);
        None
    }

    // ===== statements =====

    /// Checks statements in order. Returns whether they always end a formula, with
    /// `answer` or `fail`.
    fn statements(&mut self, stmts: &'p [Stmt]) -> bool {
        let mut ended = false;
        let mut reported = false;
        for stmt in stmts {
            if ended && !reported {
                self.problem_help(
                    "This line can never run, because the formula has already finished.",
                    stmt.span,
                    "remove it, or move it before `answer` or `fail`",
                );
                reported = true;
            }
            ended |= self.stmt(stmt);
        }
        ended
    }

    fn block(&mut self, block: &'p Block, names: Vec<(String, Binding)>) -> bool {
        self.scopes.push(names.into_iter().collect());
        let ended = self.statements(&block.statements);
        self.scopes.pop();
        ended
    }

    fn loop_name(&mut self, name: &Name, ty: Ty, kind: NameKind) -> Vec<(String, Binding)> {
        if self.name_is_free(name, kind) {
            vec![(
                name.text.clone(),
                Binding {
                    places: if ty == Ty::Whole { Some(0) } else { None },
                    ty,
                    kind,
                    span: name.span,
                    decimals: None,
                    shadows: None,
                },
            )]
        } else {
            Vec::new()
        }
    }

    /// Reports a value that may have more decimal places than a declaration allows.
    fn check_places(&mut self, what: &str, declared: u32, ty: &Ty, v: &Val, value_span: Span) {
        let allowed = stored_places(ty, declared);
        if v.ty == Ty::Unknown || v.places.is_some_and(|p| p <= allowed) {
            return;
        }
        let shown = self.text(value_span);
        self.problem_help(
            format!("{what} is declared with {declared} decimals, but this value may have more."),
            value_span,
            format!("round it: `round {shown} to {declared} decimals`"),
        );
    }

    fn declaration(&mut self, name: &Name, value: &'p Expr, decimals: Option<u32>, kind: NameKind) {
        let v = self.expr(value);
        if let Some(n) = decimals {
            if matches!(v.ty, Ty::Decimal | Ty::Money(_) | Ty::Percent | Ty::Unknown) {
                self.check_places(&format!("`{}`", name.text), n, &v.ty, &v, value.span);
            } else {
                self.problem(
                    format!(
                        "Only decimal numbers, money and percentages can have a fixed number of decimal places, but this is {}.",
                        v.ty.describe()
                    ),
                    value.span,
                );
            }
        }
        self.declare(name, &v, kind, decimals);
    }

    fn stmt(&mut self, stmt: &'p Stmt) -> bool {
        match &stmt.kind {
            StmtKind::Binding {
                name,
                value,
                decimals,
            } => self.declaration(name, value, *decimals, NameKind::Fixed),
            StmtKind::Variable {
                name,
                value,
                decimals,
            } => self.declaration(name, value, *decimals, NameKind::Changing),
            StmtKind::ListBinding { name, items } => {
                self.realtime_list(stmt.span);
                // `shares are split 100 USD into 3;`: one item that is already a list
                // names that list.
                if let [only] = items.as_slice() {
                    let v = self.expr(only);
                    if let Ty::List(_) = v.ty {
                        self.declare(name, &v, NameKind::Fixed, None);
                        return false;
                    }
                    let ty = Ty::List(Box::new(v.ty.clone()));
                    self.declare(name, &Val::exact(ty, v.places), NameKind::Fixed, None);
                    return false;
                }
                let mut elem: Option<Ty> = None;
                let mut places = Some(0);
                for item in items {
                    let v = self.expr(item);
                    places = max_places(places, v.places);
                    elem = Some(match elem {
                        None => v.ty.clone(),
                        Some(first) => self.list_item(first, v, item.span),
                    });
                }
                let ty = Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)));
                self.declare(name, &Val::exact(ty, places), NameKind::Fixed, None);
            }
            StmtKind::Reassign { name, value } => match self.changeable(name, false) {
                Some(b) => {
                    let v = self.expr_expecting(value, &b.ty);
                    self.assign(name, &b, &v, value.span);
                    self.settle_currency(&name.text, &b, &v);
                }
                None => {
                    self.expr(value);
                }
            },
            StmtKind::Add { amount, target } | StmtKind::Subtract { amount, target } => {
                let v = self.expr(amount);
                if let Some(b) = self.changeable(target, true) {
                    let op = if matches!(stmt.kind, StmtKind::Add { .. }) {
                        BinaryOp::Add
                    } else {
                        BinaryOp::Subtract
                    };
                    let current = self.present(Val::exact(b.ty.clone(), b.places), target.span);
                    let v = self.present(v, amount.span);
                    // `add x to total` is `total + x`.
                    let result =
                        self.arith(op, (current, target.span), (v, amount.span), stmt.span);
                    self.assign(target, &b, &result, amount.span);
                }
            }
            StmtKind::If {
                branches,
                otherwise,
            } => {
                let mut all = true;
                // Names known to be present because earlier conditions were false.
                let mut present_after: Vec<String> = Vec::new();
                for (condition, body) in branches {
                    let scope = self.narrowed(&present_after);
                    self.scopes.push(scope);
                    let v = self.expr(condition);
                    let v = self.present(v, condition.span);
                    self.expect_yes_no(&v, condition.span);
                    let mut when_true = present_after.clone();
                    when_true.extend(narrowing(condition, true));
                    let names = self.narrowed(&when_true).into_iter().collect();
                    self.scopes.pop();
                    all &= self.block(body, names);
                    present_after.extend(narrowing(condition, false));
                }
                return match otherwise {
                    Some(body) => {
                        let names = self.narrowed(&present_after).into_iter().collect();
                        self.block(body, names) && all
                    }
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
                let v = self.present(v, count.span);
                self.expect_count(&v, count.span, "The number of repeats");
                self.block(body, Vec::new());
            }
            StmtKind::RepeatUntil {
                limit,
                condition,
                body,
                otherwise,
            } => self.repeat_until(limit, condition, body, otherwise.as_ref()),
            StmtKind::ForRange {
                var,
                from,
                to,
                body,
            } => {
                for bound in [from, to] {
                    let v = self.expr(bound);
                    let v = self.present(v, bound.span);
                    self.expect_count(&v, bound.span, "Each end of the range");
                }
                let names = self.loop_name(var, Ty::Whole, NameKind::Counter);
                self.block(body, names);
            }
            StmtKind::ForIn {
                var,
                list,
                body,
                parallel,
            } => {
                let v = self.expr(list);
                let v = self.present(v, list.span);
                let elem = match v.ty {
                    Ty::List(t) => *t,
                    Ty::Unknown => Ty::Unknown,
                    Ty::Lookup(..) => {
                        self.problem_help(
                            "`for each … in` goes through a list, but this is a lookup.",
                            list.span,
                            "go through its `keys of …` or its `values of …`",
                        );
                        Ty::Unknown
                    }
                    other => {
                        self.problem_help(
                            format!(
                                "`for each … in` goes through a list, but this is {}.",
                                other.describe()
                            ),
                            list.span,
                            "to count, write `for each n from 1 to 10`",
                        );
                        Ty::Unknown
                    }
                };
                let names = self.loop_name(var, elem, NameKind::Item);
                if *parallel {
                    self.parallel_body(|c| {
                        c.block(body, names);
                    });
                } else {
                    self.block(body, names);
                }
            }
            StmtKind::Formula { name, .. } => {
                if let Some(def) = self.formulas.get(name.text.as_str()).copied()
                    && std::ptr::eq(def.name, name)
                {
                    self.define_formula(def);
                }
            }
            StmtKind::Record { .. } | StmtKind::Choice { .. } => {}
            // The loader resolves `use` before checking.
            StmtKind::Use(_) => {}
            StmtKind::Test { name, body } => {
                if let Some(first) = self.test_names.get(name).copied() {
                    let line = self.line_of(first.start);
                    self.problem_help(
                        format!("There's already a test called \"{name}\", on line {line}."),
                        stmt.span,
                        "give each test its own name",
                    );
                } else {
                    self.test_names.insert(name.clone(), stmt.span);
                }
                let saved = self.test_base.replace(self.scopes.len());
                self.block(body, Vec::new());
                self.test_base = saved;
            }
            StmtKind::Expect(condition) => {
                let v = self.expr(condition);
                let v = self.present(v, condition.span);
                self.expect_yes_no(&v, condition.span);
            }
            StmtKind::Order {
                side,
                quantity,
                price,
            } => self.order(*side, quantity, price.as_ref(), stmt.span),
            StmtKind::Limit { what, value } => self.limit(what, value, stmt.span),
            StmtKind::Answer(value) => {
                if self.strategy_answers(stmt.span, "answer") {
                    self.expr(value);
                    return true;
                }
                let v = if let ExprKind::Missing = value.kind {
                    Val::exact(Ty::Maybe(Box::new(Ty::Unknown)), Some(0))
                } else {
                    self.expr(value)
                };
                if let Some(ctx) = &mut self.formula {
                    ctx.answers.push((v.ty, v.places, value.span));
                }
                return true;
            }
            StmtKind::Fail(reason) => {
                if self.strategy_answers(stmt.span, "fail") {
                    return true;
                }
                let v = self.expr(reason);
                if !matches!(v.ty, Ty::Text | Ty::Unknown) {
                    self.problem_help(
                        format!(
                            "`fail` needs a reason written as text, but this is {}.",
                            v.ty.describe()
                        ),
                        reason.span,
                        "write the reason in quotes, such as `fail \"A rate can't be negative\";`",
                    );
                }
                if let Some(ctx) = &mut self.formula {
                    ctx.can_fail = true;
                }
                return true;
            }
            StmtKind::Write(w) => self.write_data(w, stmt.span),
            StmtKind::Chart(c) => self.chart(c, stmt.span),
            StmtKind::Show(values) => {
                if self.formula.is_some() {
                    self.problem_help(
                        "A formula can't show anything; it only gives an answer.",
                        stmt.span,
                        "show the answer where the formula is used",
                    );
                }
                for value in values {
                    // Showing a value that might be missing is fine: it shows `missing`.
                    self.expr(value);
                }
            }
        }
        false
    }

    /// Bindings that treat each named value as present.
    fn narrowed(&self, names: &[String]) -> HashMap<String, Binding> {
        let mut scope = HashMap::new();
        for name in names {
            if let Some(mut b) = self.lookup(name)
                && let Ty::Maybe(inner) = b.ty
            {
                b.ty = *inner;
                scope.insert(name.clone(), b);
            }
        }
        scope
    }

    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        subject: &'p Expr,
        arms: &'p [WhenArm],
        otherwise: Option<&'p Block>,
    ) -> bool {
        let s = self.expr(subject);
        let s = self.present(s, subject.span);
        let (mut has_yes, mut has_no) = (false, false);
        let mut covered: BTreeSet<String> = BTreeSet::new();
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
                        if let (Ty::Choice(_), ExprKind::Name(option)) =
                            (&low.ty, &pattern.low.kind)
                            && !covered.insert(option.clone())
                        {
                            self.problem_help(
                                format!("`{option}` is already handled above."),
                                pattern.low.span,
                                "remove this case",
                            );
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
                        if matches!(
                            s.ty,
                            Ty::Text | Ty::YesNo | Ty::Choice(_) | Ty::Record { .. }
                        ) {
                            self.problem(
                                format!(
                                    "A range like `a to b` needs numbers, money or percentages, but this `check` is on {}.",
                                    s.ty.describe()
                                ),
                                span,
                            );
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
        if let Some(body) = otherwise {
            return self.block(body, Vec::new()) && all;
        }
        let shown = self.text(subject.span);
        match &s.ty {
            Ty::Unknown => false,
            Ty::YesNo if has_yes && has_no => all,
            Ty::Choice(choice) => {
                let options = self
                    .choices
                    .get(choice)
                    .map(|c| c.1.clone())
                    .unwrap_or_default();
                let left: Vec<String> = options
                    .into_iter()
                    .filter(|o| !covered.contains(o))
                    .collect();
                if left.is_empty() {
                    return all;
                }
                let listed = join(&left.iter().map(String::as_str).collect::<Vec<_>>(), "or");
                self.problem_help(
                    format!("You haven't said what to do when {shown} is {listed}."),
                    stmt.span,
                    format!(
                        "add `when {} {{ … }}`, or `otherwise {{ … }}` as the last case",
                        left[0]
                    ),
                );
                false
            }
            _ => {
                self.problem_help(
                    format!("This `check` doesn't handle every possible value of `{shown}`."),
                    stmt.span,
                    "add `otherwise { … }` as the last case",
                );
                false
            }
        }
    }

    fn assign(&mut self, name: &Name, target: &Binding, v: &Val, span: Span) {
        if !accepts(&target.ty, v) {
            self.problem(
                format!(
                    "`{}` holds {}, so it can't become {}.",
                    name.text,
                    target.ty.describe(),
                    v.ty.describe()
                ),
                span,
            );
            return;
        }
        if let Some(n) = target.decimals {
            self.check_places(&format!("`{}`", name.text), n, &target.ty, v, span);
        }
    }

    /// A value that started as `missing as money` takes the currency of the first amount
    /// it is given.
    fn settle_currency(&mut self, name: &str, b: &Binding, v: &Val) {
        if b.ty.currency() != Some(&Currency::Input) || self.formula.is_some() {
            return;
        }
        let Some(c) = v.ty.currency().filter(|c| **c != Currency::Input).cloned() else {
            return;
        };
        for scope in self.scopes.iter_mut().rev() {
            if let Some(slot) = scope.get_mut(name) {
                slot.ty = slot.ty.with_currency(&c);
                return;
            }
        }
    }

    fn list_item(&mut self, first: Ty, v: Val, span: Span) -> Ty {
        if accepts(&first, &v) {
            return first;
        }
        if first == Ty::Whole && v.ty == Ty::Decimal {
            return Ty::Decimal;
        }
        if let Ty::Maybe(_) = v.ty
            && accepts(&v.ty, &Val::of(first.clone()))
        {
            return v.ty;
        }
        self.problem(
            format!(
                "Every item of a list must be the same kind, but this is {} and the first item is {}.",
                v.ty.describe(),
                first.describe()
            ),
            span,
        );
        first
    }

    fn expect_yes_no(&mut self, v: &Val, span: Span) {
        if !matches!(v.ty, Ty::YesNo | Ty::Unknown) {
            self.problem(
                format!(
                    "A condition must be yes or no, but this is {}.",
                    v.ty.describe()
                ),
                span,
            );
        }
    }

    fn expect_date(&mut self, v: &Val, span: Span) {
        if !matches!(v.ty, Ty::Date | Ty::Unknown) {
            self.problem(
                format!("This needs a date, but it is {}.", v.ty.describe()),
                span,
            );
        }
    }

    fn expect_count(&mut self, v: &Val, span: Span, what: &str) {
        if !matches!(v.ty, Ty::Whole | Ty::Decimal | Ty::Unknown) {
            self.problem(
                format!(
                    "{what} must be a whole number, but this is {}.",
                    v.ty.describe()
                ),
                span,
            );
        }
    }

    // ===== formulas =====

    fn define_formula(&mut self, def: FormulaDef<'p>) {
        let mut seen = HashSet::new();
        let mut tys = Vec::new();
        for p in def.params {
            if !seen.insert(p.name.text.as_str()) {
                self.problem(
                    format!("`{}` is already an input of this formula.", p.name.text),
                    p.name.span,
                );
            }
            if let Some(choice) = self.options.get(&p.name.text).cloned() {
                self.problem_help(
                    format!("`{}` is already an option of `{choice}`.", p.name.text),
                    p.name.span,
                    "choose a different name",
                );
            }
            let ty = match &p.ty {
                Some(t) => {
                    let ty = self.resolve(t, &Currency::Input);
                    self.check_decimals_kind(&ty, t);
                    ty
                }
                None => Ty::Unknown,
            };
            tys.push(ty);
        }
        if def.strategy {
            self.strategy_shape(def);
        }
        self.run_formula(def, tys);
    }

    /// The answer of `def` for inputs of kinds `tys`, worked out once for each.
    fn answer_for(&mut self, def: FormulaDef<'p>, tys: Vec<Ty>) -> Answer {
        let key = (def.name.text.clone(), tys);
        match self.cache.get(&key) {
            Some(a) => a.clone(),
            None => {
                let a = self.run_formula(def, key.1.clone());
                self.cache.insert(key, a.clone());
                a
            }
        }
    }

    /// Checks a formula's body with the given input kinds and returns its answer.
    fn run_formula(&mut self, def: FormulaDef<'p>, tys: Vec<Ty>) -> Answer {
        let decision = def.strategy.then(|| self.decision(&tys));
        let inputs = def
            .params
            .iter()
            .zip(tys)
            .map(|(p, ty)| {
                let decimals = p.ty.as_ref().and_then(|t| t.decimals);
                (
                    p.name.text.clone(),
                    Binding {
                        places: match (decimals, &ty) {
                            (Some(n), _) => Some(stored_places(&ty, n)),
                            (None, Ty::Whole) => Some(0),
                            _ => None,
                        },
                        ty,
                        kind: NameKind::Input,
                        span: p.name.span,
                        decimals,
                        shadows: None,
                    },
                )
            })
            .collect();
        let saved_scopes = std::mem::replace(&mut self.scopes, vec![inputs]);
        let saved_parallel = self.parallel.take();
        let saved_ctx = self.formula.replace(FormulaCtx {
            name: def.name.text.clone(),
            realtime: def.realtime,
            strategy: def.strategy,
            answers: Vec::new(),
            can_fail: false,
        });
        self.stack.push(def.name.text.clone());

        let always = self.statements(&def.body.statements);

        self.stack.pop();
        let ctx = std::mem::replace(&mut self.formula, saved_ctx).expect("formula context");
        self.scopes = saved_scopes;
        self.parallel = saved_parallel;

        if let Some(ty) = decision {
            return Answer {
                ty,
                places: None,
                can_fail: false,
            };
        }
        if !always {
            self.problem_help(
                format!("`{}` doesn't always give an answer.", def.name.text),
                def.name.span,
                "make sure every way through it ends with `answer …;` or `fail …;`",
            );
        }

        let mut result: Option<Ty> = None;
        let mut places = Some(0);
        for (ty, p, span) in ctx.answers {
            places = max_places(places, p);
            result = Some(match result {
                None => ty,
                Some(r) => match unify(&r, &ty) {
                    Some(t) => t,
                    None => {
                        self.problem(
                            format!(
                                "This answer is {}, but an earlier answer is {}.",
                                ty.describe(),
                                r.describe()
                            ),
                            span,
                        );
                        r
                    }
                },
            });
        }
        Answer {
            ty: result.unwrap_or(Ty::Unknown),
            places,
            can_fail: ctx.can_fail,
        }
    }

    fn call(&mut self, callee: &Name, args: &'p [Expr], span: Span) -> Val {
        let name = callee.text.as_str();

        if BUILTINS.contains(&name) {
            return self.library_call("", name, args, span);
        }
        if let Some((module, base)) = doll_syntax::library::split_tagged(name) {
            let (module, base) = (module.to_string(), base.to_string());
            return self.library_call(&module, &base, args, span);
        }

        let Some(def) = self.formulas.get(name).copied() else {
            for a in args {
                self.expr(a);
            }
            if self.lookup(name).is_some() || self.options.contains_key(name) {
                self.problem(format!("`{name}` is a value, not a formula."), callee.span);
            } else {
                let help = match self.suggest(name) {
                    Some(near) => format!("did you mean `{near}`?"),
                    None => format!("define it with `formula {name}(…) {{ … }}`"),
                };
                self.problem_help(
                    format!("There's no formula called `{name}`."),
                    callee.span,
                    help,
                );
            }
            return Val::unknown();
        };

        if args.len() != def.params.len() {
            for a in args {
                self.expr(a);
            }
            let n = def.params.len();
            self.problem(
                format!(
                    "`{name}` takes {n} input{}, but this gives {}.",
                    if n == 1 { "" } else { "s" },
                    args.len()
                ),
                span,
            );
            return Val::unknown();
        }

        let mut ok = true;
        let mut currency: Option<Currency> = None;
        let mut tys = Vec::new();
        for (param, arg) in def.params.iter().zip(args) {
            let Some(declared) = &param.ty else {
                let v = self.expr(arg);
                tys.push(v.ty);
                continue;
            };
            let expected = self.resolve(declared, &Currency::Input);
            let v = self.expr_expecting(arg, &expected);
            if !accepts(&expected, &v) {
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
                } else if let Ty::Maybe(_) = v.ty {
                    d = d.with_help(
                        "check it first with `if … is missing`, or give a fallback with `or else`",
                    );
                }
                self.error(d);
                ok = false;
                continue;
            }
            if let Some(n) = declared.decimals {
                self.check_places(
                    &format!("`{}`", param.name.text),
                    n,
                    &expected,
                    &v,
                    arg.span,
                );
            }
            if expected.currency().is_some()
                && let Some(c) = v.ty.currency()
            {
                match &currency {
                    None => currency = Some(c.clone()),
                    Some(first) if first != c => {
                        self.problem_help(
                            format!(
                                "All money inputs to `{name}` must be in the same currency, but this is in {} and an earlier one is in {}.",
                                c.name(),
                                first.name()
                            ),
                            arg.span,
                            "convert it first, with `convert … to … at …`",
                        );
                        ok = false;
                    }
                    Some(_) => {}
                }
            }
            tys.push(match (&expected, &v.ty) {
                (_, Ty::Unknown) => expected.clone(),
                (Ty::Decimal | Ty::Whole | Ty::Approximate, _) => expected.clone(),
                (Ty::Maybe(_), _) => match v.ty.currency() {
                    Some(c) => expected.with_currency(c),
                    None => expected.clone(),
                },
                _ => v.ty.clone(),
            });
        }
        if !ok {
            return Val::unknown();
        }

        if let Some(pos) = self.stack.iter().position(|f| f == name) {
            // Report each circle once, whichever formula it is found from.
            let mut members = self.stack[pos..].to_vec();
            members.sort();
            if self.cycles.insert(members) {
                let message = if pos + 1 == self.stack.len() {
                    format!("A formula can't use itself, so `{name}` can't be used here.")
                } else {
                    let chain = self.stack[pos..].join(" → ");
                    format!(
                        "`{name}` can't be used here: it would end up using itself ({chain} → {name})."
                    )
                };
                self.problem_help(
                    message,
                    callee.span,
                    "use `repeat` or `for each` to work something out step by step",
                );
            }
            return Val::unknown();
        }

        let answer = self.answer_for(def, tys);
        let ty = if answer.can_fail {
            Ty::Fallible(Box::new(answer.ty))
        } else {
            answer.ty
        };
        Val::exact(ty, answer.places)
    }

    // ===== expressions =====

    /// Checks an expression. A formula that can fail must be handled right where it is
    /// used, so its answer is reported unless `or else` or `or stop` follows.
    fn expr(&mut self, e: &'p Expr) -> Val {
        let v = self.expr_raw(e);
        self.realtime_rules(e, &v);
        if let Ty::Fallible(inner) = v.ty {
            let name = match &e.kind {
                ExprKind::Call { callee, .. } => format!("`{}`", callee.text),
                ExprKind::Read(_) => "Reading data".into(),
                _ => "This formula".into(),
            };
            self.problem_help(
                format!("{name} can fail, but nothing here says what to do if it does."),
                e.span,
                "add `or else <value>` to use a fallback, or `or stop` to stop the program with the reason",
            );
            return Val { ty: *inner, ..v };
        }
        v
    }

    /// Checks an expression that goes where a value of kind `expected` is needed. A bare
    /// `missing` is allowed there if the kind may be missing.
    fn expr_expecting(&mut self, e: &'p Expr, expected: &Ty) -> Val {
        if let ExprKind::Missing = e.kind
            && let Ty::Maybe(_) = expected
        {
            return Val::exact(expected.clone(), Some(0));
        }
        self.expr(e)
    }

    /// Reports a value that might be missing where a value is needed.
    fn present(&mut self, v: Val, span: Span) -> Val {
        match v.ty {
            Ty::Maybe(inner) => {
                let shown = self.text(span);
                let subject = if is_simple_name(shown) {
                    format!("`{shown}`")
                } else {
                    "This value".into()
                };
                self.problem_help(
                    format!("{subject} might be missing."),
                    span,
                    "check it first with `if … is missing`, or give a fallback with `or else`",
                );
                Val { ty: *inner, ..v }
            }
            _ => v,
        }
    }

    fn expr_raw(&mut self, e: &'p Expr) -> Val {
        if let ExprKind::Number(n) | ExprKind::Money { amount: n, .. } | ExprKind::Percent(n) =
            &e.kind
        {
            let digits = significant_digits(n);
            if digits > 34 {
                self.problem_help(
                    format!(
                        "Doll keeps numbers exactly with up to 34 significant digits, but this one has {digits}."
                    ),
                    e.span,
                    "leave out digits that don't matter, or work in larger units",
                );
            }
        }
        match &e.kind {
            ExprKind::Number(n) => Val {
                ty: Ty::Decimal,
                lit: if n.contains('.') { Lit::Frac } else { Lit::Int },
                places: Some(written_places(n)),
            },
            ExprKind::Money { amount, currency } => Val::exact(
                Ty::Money(Currency::Code(currency.clone())),
                Some(written_places(amount)),
            ),
            ExprKind::Percent(p) => Val::exact(Ty::Percent, Some(written_places(p) + 2)),
            ExprKind::Text(_) => Val::of(Ty::Text),
            ExprKind::YesNo(_) => Val::of(Ty::YesNo),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(b) => {
                    if let Some(hidden) = b.shadows {
                        self.shadowed_name(n, hidden, e.span);
                    }
                    // A value brought in from another file, written with the same name as
                    // a field of the item.
                    let plain = doll_syntax::display_name(n);
                    if plain != *n
                        && self
                            .lookup(&plain)
                            .is_some_and(|p| p.kind == NameKind::PerItem)
                    {
                        self.shadowed_name(&plain, b.span, e.span);
                    }
                    self.fact(e.span, b.ty.describe(), Some(b.span));
                    self.note_read(n, e.span);
                    self.note_condition_read(n);
                    Val::exact(b.ty, b.places)
                }
                None => match self.options.get(n).cloned() {
                    Some(choice) => {
                        let defined_at = self.choices.get(&choice).map(|c| c.0);
                        self.fact(e.span, format!("an option of `{choice}`"), defined_at);
                        Val::of(Ty::Choice(choice.clone()))
                    }
                    None => match n.as_str() {
                        "pi" | "e" => Val::of(Ty::Decimal),
                        "today" => {
                            if let Some(ctx) = &self.formula {
                                let formula = ctx.name.clone();
                                self.problem_help(
                                    "A formula can't use `today`, because its answer would change from day to day.",
                                    e.span,
                                    format!("add the date as an input of `{formula}`"),
                                );
                            }
                            Val::of(Ty::Date)
                        }
                        "now" => {
                            if let Some(ctx) = &self.formula {
                                let formula = ctx.name.clone();
                                self.problem_help(
                                    "A formula can't use `now`, because its answer would change from moment to moment.",
                                    e.span,
                                    format!("add the time as an input of `{formula}`"),
                                );
                            }
                            Val::of(Ty::Time)
                        }
                        _ => {
                            self.unknown_name(n, e.span);
                            Val::unknown()
                        }
                    },
                },
            },
            ExprKind::Unary { op, operand } => {
                let v = self.expr(operand);
                let v = self.present(v, operand.span);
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
                            self.problem(
                                format!(
                                    "`-` works on numbers, money and percentages, not on {}.",
                                    other.describe()
                                ),
                                e.span,
                            );
                            Val::unknown()
                        }
                    },
                }
            }
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::And | BinaryOp::Or => {
                    let l = self.expr(left);
                    let l = self.present(l, left.span);
                    self.expect_yes_no(&l, left.span);
                    // `a is not missing and a > 1`: the right side knows `a` is there.
                    let names = narrowing(left, *op == BinaryOp::And);
                    let scope = self.narrowed(&names);
                    self.scopes.push(scope);
                    let r = self.expr(right);
                    self.scopes.pop();
                    let r = self.present(r, right.span);
                    self.expect_yes_no(&r, right.span);
                    Val::of(Ty::YesNo)
                }
                BinaryOp::Equal
                | BinaryOp::NotEqual
                | BinaryOp::Less
                | BinaryOp::Greater
                | BinaryOp::LessEqual
                | BinaryOp::GreaterEqual => {
                    if let ExprKind::Missing = right.kind {
                        self.problem_help(
                            "To ask whether a value is missing, write `is missing`.",
                            e.span,
                            format!("write `{} is missing`", self.text(left.span)),
                        );
                        return Val::of(Ty::YesNo);
                    }
                    let l = self.expr(left);
                    let l = self.present(l, left.span);
                    let r = self.expr(right);
                    let r = self.present(r, right.span);
                    self.compare(*op, (l, left.span), (r, right.span), e.span);
                    Val::of(Ty::YesNo)
                }
                _ => {
                    let l = self.expr(left);
                    let l = self.present(l, left.span);
                    let r = self.expr(right);
                    let r = self.present(r, right.span);
                    self.arith(*op, (l, left.span), (r, right.span), e.span)
                }
            },
            ExprKind::As { value, ty } => {
                let to = self.resolve(ty, &Currency::Input);
                if let ExprKind::Missing = value.kind {
                    return Val::exact(
                        match to {
                            Ty::Maybe(t) => Ty::Maybe(t),
                            Ty::Unknown => Ty::Unknown,
                            t => Ty::Maybe(Box::new(t)),
                        },
                        Some(0),
                    );
                }
                let v = self.expr(value);
                let v = if let Ty::Maybe(_) = to {
                    v
                } else {
                    self.present(v, value.span)
                };
                self.convert_as(v, value.span, to, e.span)
            }
            ExprKind::Call { callee, args } => {
                let v = self.call(callee, args, e.span);
                let gives = match &v.ty {
                    Ty::Unknown => String::new(),
                    Ty::Fallible(t) => format!(" that gives {} or fails", t.describe()),
                    t => format!(" that gives {}", t.describe()),
                };
                let (what, defined_at) = match self.formulas.get(callee.text.as_str()) {
                    Some(def) => ("a formula".to_string(), Some(def.name.span)),
                    None => match doll_syntax::library::split_tagged(&callee.text) {
                        Some((module, _)) => (format!("a formula from module `{module}`"), None),
                        None => ("a built-in formula".to_string(), None),
                    },
                };
                self.fact(callee.span, format!("{what}{gives}"), defined_at);
                v
            }
            ExprKind::Round { value, places, .. } => {
                let v = self.expr(value);
                let v = self.present(v, value.span);
                match v.ty {
                    Ty::Decimal | Ty::Money(_) => Val::exact(v.ty, Some(*places)),
                    Ty::Percent | Ty::Unknown => Val::exact(v.ty, Some(*places + 2)),
                    Ty::Whole => Val::exact(v.ty, Some(0)),
                    Ty::Approximate => {
                        self.problem_help(
                            "`round` gives an exact result, so it needs an exact number, not an approximate one.",
                            value.span,
                            format!(
                                "write `round {} as decimal to {places} decimals`",
                                self.text(value.span)
                            ),
                        );
                        Val::exact(Ty::Decimal, Some(*places))
                    }
                    other => {
                        self.problem(
                            format!(
                                "`round` works on numbers, money and percentages, not on {}.",
                                other.describe()
                            ),
                            value.span,
                        );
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
                let v = self.present(v, value.span);
                let r = self.expr(rate);
                let r = self.present(r, rate.span);
                match &v.ty {
                    Ty::Money(Currency::Code(from)) if from == currency => {
                        self.problem(
                            format!(
                                "This is already in {currency}, so there's nothing to convert."
                            ),
                            e.span,
                        );
                    }
                    Ty::Money(_) | Ty::Unknown => {}
                    other => {
                        self.problem_help(
                            format!(
                                "`convert` changes money from one currency to another, but this is {}.",
                                other.describe()
                            ),
                            value.span,
                            format!(
                                "to make an amount, write it with a currency, such as `100 {currency}`"
                            ),
                        );
                    }
                }
                if !matches!(r.ty, Ty::Decimal | Ty::Whole | Ty::Unknown) {
                    self.problem(
                        format!(
                            "An exchange rate must be an exact plain number, such as `0.92`, but this is {}.",
                            r.ty.describe()
                        ),
                        rate.span,
                    );
                }
                Val::exact(
                    Ty::Money(Currency::Code(currency.clone())),
                    sum_places(v.places, r.places),
                )
            }
            ExprKind::Split { value, parts } => {
                let v = self.expr(value);
                let v = self.present(v, value.span);
                let p = self.expr(parts);
                let p = self.present(p, parts.span);
                self.expect_count(&p, parts.span, "The number of parts");
                match v.ty {
                    Ty::Money(c) => {
                        let places = match &c {
                            Currency::Code(code) => Some(minor_units(code)),
                            Currency::Input => None,
                        };
                        Val::exact(Ty::List(Box::new(Ty::Money(c))), places)
                    }
                    Ty::Unknown => Val::unknown(),
                    other => {
                        self.problem(
                            format!(
                                "`split` shares out an amount of money, but this is {}.",
                                other.describe()
                            ),
                            value.span,
                        );
                        Val::unknown()
                    }
                }
            }
            ExprKind::Item { index, list } => {
                let i = self.expr(index);
                let i = self.present(i, index.span);
                self.expect_count(&i, index.span, "A list position");
                let l = self.expr(list);
                let l = self.present(l, list.span);
                match l.ty {
                    Ty::List(t) => Val::exact(*t, l.places),
                    Ty::Unknown => Val::unknown(),
                    other => {
                        self.problem(
                            format!(
                                "`item … of` needs a list, but this is {}.",
                                other.describe()
                            ),
                            list.span,
                        );
                        Val::unknown()
                    }
                }
            }
            ExprKind::Aggregate { kind, list } => {
                let l = self.expr(list);
                let l = self.present(l, list.span);
                self.aggregate(*kind, l, list.span)
            }
            ExprKind::ValueOf(inner) => {
                let v = self.expr(inner);
                let v = self.present(v, inner.span);
                match v.ty {
                    Ty::Money(_) | Ty::Unknown => Val::exact(Ty::Decimal, v.places),
                    other => {
                        self.problem(
                            format!(
                                "`value of` takes the number out of an amount of money, but this is {}.",
                                other.describe()
                            ),
                            inner.span,
                        );
                        Val::unknown()
                    }
                }
            }
            ExprKind::Field { value, field } => {
                let v = self.expr(value);
                let v = self.present(v, value.span);
                self.field(v, field, value.span)
            }
            ExprKind::TextOf(inner) => {
                // Like `show`, a missing value becomes the text `missing`.
                let v = self.expr(inner);
                if matches!(v.ty, Ty::Random) {
                    self.problem("A random generator can't be written as text.", inner.span);
                }
                Val::of(Ty::Text)
            }
            ExprKind::Construct { record, fields } => self.construct(record, fields, e.span),
            ExprKind::Derivative { .. }
            | ExprKind::Gradient { .. }
            | ExprKind::Integral { .. }
            | ExprKind::Solve { .. }
            | ExprKind::Optimise { .. }
            | ExprKind::Matrix(_)
            | ExprKind::MatrixOp { .. }
            | ExprKind::Signal { .. } => self.maths_expr(e),
            ExprKind::Read(r) => self.read_data(r, e.span),
            ExprKind::Where { .. }
            | ExprKind::Sorted { .. }
            | ExprKind::Grouped { .. }
            | ExprKind::Keyed { .. }
            | ExprKind::Each { .. } => self.list_phrase(e),
            ExprKind::Lookup(_) | ExprKind::LookupKey { .. } | ExprKind::LookupPart { .. } => {
                self.lookup_expr(e)
            }
            ExprKind::Backtest {
                strategy,
                bars,
                instrument,
                cash,
            } => self.backtest(strategy, bars, instrument, cash),
            ExprKind::Date { .. } => Val::of(Ty::Date),
            ExprKind::DateShift {
                amount, unit, date, ..
            } => {
                let a = self.expr(amount);
                let a = self.present(a, amount.span);
                self.expect_count(&a, amount.span, &format!("The number of {}", unit.word()));
                let d = self.expr(date);
                let d = self.present(d, date.span);
                match d.ty {
                    Ty::Time if unit.nanos().is_none() => {
                        self.problem_help(
                            format!("A time can't move by {}: they have no fixed length.", unit.word()),
                            e.span,
                            "move by days, hours, minutes or seconds, or move the date in a time zone with `date_in` and `at`",
                        );
                        Val::unknown()
                    }
                    Ty::Time => Val::of(Ty::Time),
                    _ if unit.nanos().is_some_and(|n| n < 86_400_000_000_000) => {
                        if !matches!(d.ty, Ty::Unknown) {
                            self.problem_help(
                                format!(
                                    "A date has no time of day, so it can't move by {}.",
                                    unit.word()
                                ),
                                e.span,
                                "use a time, such as `2026-12-13 09:30 UTC`",
                            );
                        }
                        Val::unknown()
                    }
                    _ => {
                        self.expect_date(&d, date.span);
                        Val::of(Ty::Date)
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
                    None => Some(jiff_utc()),
                    Some(z) => doll_syntax::time::zone(z),
                };
                match tz {
                    None => {
                        let z = zone.clone().unwrap_or_default();
                        let names = doll_syntax::time::zone_names();
                        let help = match closest(&z, names.iter().map(String::as_str)) {
                            Some(near) => format!("did you mean \"{near}\"?"),
                            None => "zones are named like \"Europe/London\", \"America/New_York\" or \"Asia/Kolkata\"".into(),
                        };
                        self.problem_help(
                            format!("There's no time zone called \"{z}\"."),
                            e.span,
                            help,
                        );
                    }
                    Some(tz) => {
                        if let Err(why) =
                            doll_syntax::time::moment(&tz, *year, *month, *day, *nanos)
                        {
                            self.problem(why, e.span);
                        }
                    }
                }
                Val::of(Ty::Time)
            }
            ExprKind::SecondsBetween { from, to } => {
                for side in [from, to] {
                    let t = self.expr(side);
                    let t = self.present(t, side.span);
                    if !matches!(t.ty, Ty::Time | Ty::Unknown) {
                        self.problem_help(
                            format!(
                                "`seconds between` needs two times, but this is {}.",
                                t.ty.describe()
                            ),
                            side.span,
                            "for dates, write `days between`",
                        );
                    }
                }
                Val::of(Ty::Decimal)
            }
            ExprKind::DaysBetween { from, to } => {
                for side in [from, to] {
                    let d = self.expr(side);
                    let d = self.present(d, side.span);
                    self.expect_date(&d, side.span);
                }
                Val::exact(Ty::Whole, Some(0))
            }
            ExprKind::BusinessDay(date) => {
                let d = self.expr(date);
                let d = self.present(d, date.span);
                self.expect_date(&d, date.span);
                Val::of(Ty::YesNo)
            }
            ExprKind::DatePart { date, .. } => {
                let d = self.expr(date);
                let d = self.present(d, date.span);
                self.expect_date(&d, date.span);
                Val::exact(Ty::Whole, Some(0))
            }
            ExprKind::NewRandom(seed) => {
                let s = self.expr(seed);
                let s = self.present(s, seed.span);
                self.expect_count(&s, seed.span, "A seed");
                Val::of(Ty::Random)
            }
            ExprKind::NextRandom { generator, .. } => {
                self.parallel_random(generator);
                self.note_condition_read(&generator.text);
                self.note_loop_change(&generator.text);
                match self.lookup(&generator.text) {
                    Some(b) if matches!(b.ty, Ty::Random | Ty::Unknown) => {
                        if b.kind != NameKind::Changing {
                            self.problem_help(
                                format!(
                                    "`{}` must be able to change, because each number taken from it moves it on.",
                                    generator.text
                                ),
                                generator.span,
                                format!("name it with `{} starts at random with seed …;`", generator.text),
                            );
                        }
                    }
                    Some(b) => self.problem_help(
                        format!(
                            "`next … from` needs a random generator, but `{}` is {}.",
                            generator.text,
                            b.ty.describe()
                        ),
                        generator.span,
                        "make one with `rng starts at random with seed 42;`",
                    ),
                    None => self.unknown_name(&generator.text, generator.span),
                }
                Val::of(Ty::Approximate)
            }
            ExprKind::Missing => {
                self.problem_help(
                    "Say what kind of value is missing.",
                    e.span,
                    "write `missing as money`, `missing as text` and so on",
                );
                Val::unknown()
            }
            ExprKind::IsMissing { value, .. } => {
                let v = self.expr(value);
                if !matches!(v.ty, Ty::Maybe(_) | Ty::Unknown) {
                    let shown = self.text(value.span);
                    self.problem(
                        format!("`{shown}` can never be missing, so there's nothing to check."),
                        e.span,
                    );
                }
                Val::of(Ty::YesNo)
            }
            ExprKind::OrElse { value, fallback } => {
                let v = self.expr_raw(value);
                let inner = match v.ty {
                    Ty::Maybe(t) | Ty::Fallible(t) => match *t {
                        // A failing formula that answers a missing value: `or else` covers both.
                        Ty::Maybe(t) => *t,
                        t => t,
                    },
                    Ty::Unknown => Ty::Unknown,
                    // Doll's own functions stop the program for inputs outside their
                    // domain, such as `sqrt(-1)`; `or else` gives a fallback instead.
                    other if stoppable(value) => other,
                    other => {
                        self.problem_help(
                            format!(
                                "`{}` is {} that can't be missing or fail, so `or else` isn't needed.",
                                self.text(value.span),
                                other.describe()
                            ),
                            e.span,
                            "remove `or else …`",
                        );
                        other
                    }
                };
                let f = self.expr_expecting(fallback, &inner);
                let f = self.present(f, fallback.span);
                if !accepts(&inner, &f) {
                    self.problem(
                        format!(
                            "The fallback should be {}, but this is {}.",
                            inner.describe(),
                            f.ty.describe()
                        ),
                        fallback.span,
                    );
                }
                let ty = match (&inner, f.ty.currency()) {
                    (Ty::Unknown, _) => f.ty,
                    // `missing as money or else 5 EUR` is in EUR.
                    (t, Some(c)) if t.currency() == Some(&Currency::Input) => t.with_currency(c),
                    _ => inner,
                };
                Val::exact(ty, max_places(v.places, f.places))
            }
            ExprKind::OrStop(value) => {
                let v = self.expr_raw(value);
                match v.ty {
                    Ty::Maybe(t) | Ty::Fallible(t) => match *t {
                        Ty::Maybe(t) => Val::exact(*t, v.places),
                        t => Val::exact(t, v.places),
                    },
                    Ty::Unknown => v,
                    other if stoppable(value) => Val::exact(other, v.places),
                    other => {
                        self.problem_help(
                            format!(
                                "`{}` is {} that can't be missing or fail, so `or stop` isn't needed.",
                                self.text(value.span),
                                other.describe()
                            ),
                            e.span,
                            "remove `or stop`",
                        );
                        Val::exact(other, v.places)
                    }
                }
            }
        }
    }

    fn field(&mut self, v: Val, field: &Name, span: Span) -> Val {
        if let Ty::Group { key, item } = &v.ty {
            return self.group_field(key, item, field, v.places);
        }
        let (record, currency) = match v.ty {
            Ty::Record { name, currency } => (name, currency),
            Ty::Unknown => return Val::unknown(),
            other => {
                self.problem(
                    format!(
                        "Only records have fields, but `{}` is {}.",
                        self.text(span),
                        other.describe()
                    ),
                    field.span,
                );
                return Val::unknown();
            }
        };
        let Some(def) = self.records.get(&record).cloned() else {
            return Val::unknown();
        };
        match def.fields.iter().find(|f| f.name == field.text) {
            Some(f) => {
                let ty = match &currency {
                    Some(c) => f.ty.with_currency(c),
                    None => f.ty.clone(),
                };
                let places = match (f.decimals, &ty) {
                    (Some(n), _) => Some(stored_places(&ty, n)),
                    (None, Ty::Whole) => Some(0),
                    _ => None,
                };
                Val::exact(ty, places)
            }
            None => {
                let names: Vec<&str> = def.fields.iter().map(|f| f.name.as_str()).collect();
                let help = match closest(&field.text, names.clone()) {
                    Some(near) => format!("did you mean `{near}`?"),
                    None => format!("its fields are {}", join(&names, "and")),
                };
                self.problem_help(
                    format!("`{record}` has no field called `{}`.", field.text),
                    field.span,
                    help,
                );
                Val::unknown()
            }
        }
    }

    fn construct(&mut self, record: &Name, fields: &'p [(Name, Expr)], span: Span) -> Val {
        if let Some(def) = self.records.get(&record.text) {
            let names: Vec<String> = def.fields.iter().map(|f| format!("`{}`", f.name)).collect();
            let description = format!("record `{}`, with {}", record.text, names.join(", "));
            let defined_at = Some(def.span);
            self.fact(record.span, description, defined_at);
        }
        let Some(def) = self.records.get(&record.text).cloned() else {
            for (_, value) in fields {
                self.expr(value);
            }
            if let Some((_, options)) = self.choices.get(&record.text) {
                let example = options.first().cloned().unwrap_or_default();
                self.problem_help(
                    format!("`{}` is a choice, not a record.", record.text),
                    record.span,
                    format!("use one of its options, such as `{example}`"),
                );
            } else {
                let candidates: Vec<&str> = self.records.keys().map(String::as_str).collect();
                let help = match closest(&record.text, candidates) {
                    Some(near) => format!("did you mean `{near}`?"),
                    None => format!(
                        "define it first with `record {} {{ field as kind; }}`",
                        record.text
                    ),
                };
                self.problem_help(
                    format!("There's no record called `{}`.", record.text),
                    record.span,
                    help,
                );
            }
            return Val::unknown();
        };
        let mut given = HashSet::new();
        let mut currency: Option<Currency> = None;
        let mut ok = true;
        for (name, value) in fields {
            let Some(f) = def.fields.iter().find(|f| f.name == name.text) else {
                self.expr(value);
                let names: Vec<&str> = def.fields.iter().map(|f| f.name.as_str()).collect();
                let help = match closest(&name.text, names.clone()) {
                    Some(near) => format!("did you mean `{near}`?"),
                    None => format!("its fields are {}", join(&names, "and")),
                };
                self.problem_help(
                    format!("`{}` has no field called `{}`.", record.text, name.text),
                    name.span,
                    help,
                );
                ok = false;
                continue;
            };
            if !given.insert(name.text.clone()) {
                self.expr(value);
                self.problem(format!("`{}` is given twice.", name.text), name.span);
                continue;
            }
            let v = self.expr_expecting(value, &f.ty);
            if !accepts(&f.ty, &v) {
                let mut d = Diagnostic::new(
                    format!(
                        "`{}` should be {}, but this is {}.",
                        f.name,
                        f.ty.describe(),
                        v.ty.describe()
                    ),
                    value.span,
                );
                if f.ty == Ty::Percent && v.lit != Lit::No {
                    d = d.with_help(format!("did you mean `{}%`?", self.text(value.span)));
                }
                self.error(d);
                ok = false;
                continue;
            }
            if let Some(n) = f.decimals {
                self.check_places(&format!("`{}`", f.name), n, &f.ty, &v, value.span);
            }
            if f.ty.currency().is_some()
                && let Some(c) = v.ty.currency()
            {
                match &currency {
                    None => currency = Some(c.clone()),
                    Some(first) if first != c => {
                        self.problem_help(
                            format!(
                                "All money in one `{}` must be in the same currency, but this is in {} and an earlier field is in {}.",
                                record.text,
                                c.name(),
                                first.name()
                            ),
                            value.span,
                            "convert it first, with `convert … to … at …`",
                        );
                        ok = false;
                    }
                    Some(_) => {}
                }
            }
        }
        let left: Vec<&str> = def
            .fields
            .iter()
            .filter(|f| !given.contains(&f.name))
            .map(|f| f.name.as_str())
            .collect();
        if !left.is_empty() {
            self.problem_help(
                format!(
                    "This `{}` is missing {}: every field must be given.",
                    record.text,
                    join(&left, "and")
                ),
                span,
                "if a field may be empty, declare it as `… or missing` and give it `missing`",
            );
            ok = false;
        }
        if !ok {
            return Val::unknown();
        }
        let currency = match currency {
            Some(c) => Some(c),
            None if def.has_money => Some(Currency::Input),
            None => None,
        };
        Val::of(Ty::Record {
            name: record.text.clone(),
            currency,
        })
    }

    fn aggregate(&mut self, kind: Aggregate, list: Val, span: Span) -> Val {
        let word = kind.word();
        let elem = match list.ty {
            Ty::List(t) => *t,
            Ty::Unknown => return Val::unknown(),
            Ty::Lookup(..) if kind == Aggregate::Count => return Val::exact(Ty::Whole, Some(0)),
            Ty::Lookup(..) => {
                self.problem_help(
                    format!("`{word} of` needs a list, but this is a lookup."),
                    span,
                    format!("write `{word} of values of …` for its values"),
                );
                return Val::unknown();
            }
            other => {
                self.problem(
                    format!(
                        "`{word} of` needs a list, but this is {}.",
                        other.describe()
                    ),
                    span,
                );
                return Val::unknown();
            }
        };
        if kind == Aggregate::Count {
            return Val::exact(Ty::Whole, Some(0));
        }
        // An empty list has no first or last item.
        if matches!(kind, Aggregate::First | Aggregate::Last) {
            return Val::exact(Ty::Maybe(Box::new(elem)), list.places);
        }
        if matches!(kind, Aggregate::Largest | Aggregate::Smallest) && elem == Ty::Date {
            return Val::of(Ty::Maybe(Box::new(Ty::Date)));
        }
        let ok = matches!(
            elem,
            Ty::Decimal | Ty::Whole | Ty::Approximate | Ty::Money(_) | Ty::Percent | Ty::Unknown
        );
        if !ok {
            self.problem(
                format!(
                    "`{word} of` works on numbers, money and percentages, but this is a list of {}.",
                    elem.plural()
                ),
                span,
            );
            return Val::unknown();
        }
        match kind {
            Aggregate::Average | Aggregate::Median | Aggregate::StandardDeviation => {
                Val::of(if elem == Ty::Whole { Ty::Decimal } else { elem })
            }
            // The variance of amounts of money is in squared units, so it is a plain number.
            Aggregate::Variance => Val::of(if elem == Ty::Approximate {
                Ty::Approximate
            } else {
                Ty::Decimal
            }),
            Aggregate::Quartiles => Val::of(Ty::List(Box::new(if elem == Ty::Whole {
                Ty::Decimal
            } else {
                elem
            }))),
            // An empty list has no largest or smallest item.
            Aggregate::Largest | Aggregate::Smallest => {
                Val::exact(Ty::Maybe(Box::new(elem)), list.places)
            }
            _ => Val::exact(elem, list.places),
        }
    }

    fn convert_as(&mut self, v: Val, vspan: Span, to: Ty, span: Span) -> Val {
        // `matrix { … } as approximate` converts every element.
        if let Ty::Matrix(elem) = &v.ty
            && !matches!(to, Ty::Matrix(_))
        {
            let inner = self.convert_as(Val::of((**elem).clone()), vspan, to, span);
            return match inner.ty {
                Ty::Unknown => Val::unknown(),
                t => Val::of(Ty::Matrix(Box::new(t))),
            };
        }
        let shown = self.text(vspan);
        let target = match &to {
            Ty::Maybe(t) => (**t).clone(),
            t => t.clone(),
        };
        let from = match &v.ty {
            Ty::Maybe(t) if matches!(to, Ty::Maybe(_)) => (**t).clone(),
            t => t.clone(),
        };
        let problem: Option<(String, Option<String>)> = match (&from, &target) {
            (Ty::Unknown, _) | (_, Ty::Unknown) => None,
            (a, b) if a == b => None,
            (Ty::Money(_), Ty::Money(_)) => None,
            (Ty::Record { name: a, .. }, Ty::Record { name: b, .. }) if a == b => None,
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
        if let Some((message, help)) = problem {
            let mut d = Diagnostic::new(message, span);
            if let Some(h) = help {
                d = d.with_help(h);
            }
            self.error(d);
            return Val::unknown();
        }
        let result = match (&from, &target) {
            (Ty::Money(_), Ty::Money(_)) | (Ty::Record { .. }, Ty::Record { .. }) => from.clone(),
            _ => target.clone(),
        };
        let places = match &result {
            Ty::Whole => Some(0),
            Ty::Approximate => None,
            _ => v.places,
        };
        let result = if let Ty::Maybe(_) = to {
            Ty::Maybe(Box::new(result))
        } else {
            result
        };
        Val::exact(result, places)
    }

    // ===== calculations =====

    /// Reports mixing approximate and exact numbers, pointing at the exact side.
    fn mix_error(&mut self, exact: Span, span: Span) {
        self.problem_help(
            "You can't mix approximate and exact values without saying so.",
            span,
            format!("write `({} as approximate)`", self.text(exact)),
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
        if matches!(l.ty, Ty::Matrix(_)) || matches!(r.ty, Ty::Matrix(_)) {
            return self.matrix_arith(op, (&l, ls), (&r, rs), span);
        }
        // `+` joins two texts.
        if op == BinaryOp::Add && (l.ty == Ty::Text || r.ty == Ty::Text) {
            if l.ty == r.ty {
                return Val::of(Ty::Text);
            }
            let (other, os) = if l.ty == Ty::Text { (&r, rs) } else { (&l, ls) };
            let shown = self.text(os).to_string();
            self.problem_help(
                format!(
                    "Only text can be added to text, but this is {}.",
                    other.ty.describe()
                ),
                os,
                format!("turn it into text first: `text of {shown}`"),
            );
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
            if matches!(
                v.ty,
                Ty::Text
                    | Ty::YesNo
                    | Ty::List(_)
                    | Ty::Record { .. }
                    | Ty::Choice(_)
                    | Ty::Date
                    | Ty::Random
            ) {
                let mut d = Diagnostic::new(
                    format!(
                        "You can't {verb} {}: calculations work on numbers, money and percentages.",
                        v.ty.describe()
                    ),
                    s,
                );
                if matches!(v.ty, Ty::List(_)) {
                    d = d.with_help(
                        "use `total of`, `average of` or `item … of` to work with a list",
                    );
                } else if matches!(v.ty, Ty::Record { .. }) {
                    d = d.with_help("use one of its fields, such as `account.balance`");
                } else if v.ty == Ty::Date {
                    d = d.with_help(
                        "to move a date, write `30 days after d`; to count the days between two dates, write `days between a and b`",
                    );
                } else if v.ty == Ty::Random {
                    d = d.with_help("take a number from it with `next normal from rng`");
                }
                self.error(d);
                return Val::unknown();
            }
        }
        let (ty, places) = match op {
            BinaryOp::Add | BinaryOp::Subtract => (
                self.add_sub(op, (&l, ls), (&r, rs), span),
                max_places(l.places, r.places),
            ),
            BinaryOp::Multiply => (
                self.multiply((&l, ls), (&r, rs), span),
                sum_places(l.places, r.places),
            ),
            BinaryOp::Divide => (self.divide((&l, ls), (&r, rs), span), None),
            _ => (self.power((&l, ls), (&r, rs), span), None),
        };
        let places = if ty == Ty::Whole { Some(0) } else { places };
        Val::exact(ty, places)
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
        self.problem_help(
            message,
            span,
            format!(
                "convert one of them first, such as `convert {shown} to {} at rate`",
                a.name()
            ),
        );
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
                self.problem_help(
                    "Multiplying money by money has no meaning.",
                    span,
                    "to use the number in an amount, write `value of …`",
                );
                Ty::Unknown
            }
            (Ty::Money(_), Ty::Approximate) | (Ty::Approximate, Ty::Money(_)) => {
                let money = if matches!(l.ty, Ty::Money(_)) { ls } else { rs };
                self.problem_help(
                    "Money must stay exact, so it can't be multiplied by an approximate number.",
                    span,
                    format!(
                        "to use it in a model, write `value of {} as approximate`",
                        self.text(money)
                    ),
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
                self.problem_help(
                    "Money must stay exact, so it can't be divided by an approximate number.",
                    span,
                    format!(
                        "to use it in a model, write `value of {} as approximate`",
                        self.text(ls)
                    ),
                );
                Ty::Unknown
            }
            (Ty::Money(c), _) => Ty::Money(c.clone()),
            (_, Ty::Money(_)) => {
                self.problem(
                    format!("You can't divide {} by money.", l.ty.describe()),
                    span,
                );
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
            (Ty::Choice(a), Ty::Choice(b)) => {
                if a != b {
                    self.problem(
                        format!("You can't compare a `{a}` option with a `{b}` option."),
                        span,
                    );
                } else if !equality {
                    self.problem(
                        format!(
                            "The options of `{a}` have no order; only `==` and `!=` work on them."
                        ),
                        span,
                    );
                }
            }
            (Ty::Date, Ty::Date) | (Ty::Time, Ty::Time) => {}
            (Ty::Text, Ty::Text) | (Ty::YesNo, Ty::YesNo) => {
                if !equality {
                    self.problem(
                        format!(
                            "Only `==` and `!=` work on {}; `{}` needs numbers, money or percentages.",
                            l.ty.plural(),
                            op.symbol()
                        ),
                        span,
                    );
                }
            }
            (Ty::Lookup(..), _) | (_, Ty::Lookup(..)) => {
                self.problem_help(
                    "Lookups can't be compared directly.",
                    span,
                    "compare the values of a key, such as `lookup \"EUR\" in a == lookup \"EUR\" in b`",
                );
            }
            (Ty::List(_), _) | (_, Ty::List(_)) => {
                self.problem_help(
                    "Lists can't be compared directly.",
                    span,
                    "compare their items, or `total of` them",
                );
            }
            (Ty::Record { .. }, _) | (_, Ty::Record { .. }) => {
                self.problem_help(
                    "Records can't be compared directly.",
                    span,
                    "compare their fields, such as `a.balance == b.balance`",
                );
            }
            (a, b) => {
                self.problem(
                    format!("You can't compare {} with {}.", a.describe(), b.describe()),
                    span,
                );
            }
        }
    }
}

/// Whether an expression calls one of Doll's own functions, which stop the program for
/// inputs outside their domain and so accept `or else` and `or stop`.
fn stoppable(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { callee, .. } if library::is_library_function(&callee.text))
}

/// Whether a record holds money, directly or through other records.
fn record_has_money(name: &str, records: &RecordAsts<'_>, visiting: &mut HashSet<String>) -> bool {
    if !visiting.insert(name.to_string()) {
        return false;
    }
    let Some((_, fields)) = records.iter().find(|(n, _)| n.text == name) else {
        return false;
    };
    fields
        .iter()
        .any(|f| type_has_money(&f.ty.kind, records, visiting))
}

fn type_has_money(
    kind: &TypeKind,
    records: &RecordAsts<'_>,
    visiting: &mut HashSet<String>,
) -> bool {
    match kind {
        TypeKind::Money => true,
        TypeKind::List(t) | TypeKind::Maybe(t) => type_has_money(&t.kind, records, visiting),
        TypeKind::Named(n) => record_has_money(n, records, visiting),
        _ => false,
    }
}

/// Names known to be present when `condition` is `when`.
fn narrowing(condition: &Expr, when: bool) -> Vec<String> {
    match &condition.kind {
        ExprKind::IsMissing { value, negated } if *negated == when => match &value.kind {
            ExprKind::Name(n) => vec![n.clone()],
            _ => Vec::new(),
        },
        ExprKind::Binary {
            op: BinaryOp::And,
            left,
            right,
        } if when => {
            let mut names = narrowing(left, true);
            names.extend(narrowing(right, true));
            names
        }
        ExprKind::Binary {
            op: BinaryOp::Or,
            left,
            right,
        } if !when => {
            let mut names = narrowing(left, false);
            names.extend(narrowing(right, false));
            names
        }
        ExprKind::Unary {
            op: UnaryOp::Not,
            operand,
        } => narrowing(operand, !when),
        _ => Vec::new(),
    }
}

/// Whether a value can go where a value of kind `expected` is needed.
fn accepts(expected: &Ty, v: &Val) -> bool {
    match (expected, &v.ty) {
        (Ty::Unknown, _) | (_, Ty::Unknown) => true,
        (a, b) if a == b => true,
        (Ty::Money(Currency::Input), Ty::Money(_)) => true,
        (
            Ty::Record {
                name: a,
                currency: Some(Currency::Input),
            },
            Ty::Record { name: b, .. },
        ) => a == b,
        // Whole numbers become decimals exactly.
        (Ty::Decimal, Ty::Whole) => true,
        // Written numbers take whatever kind is needed.
        (Ty::Whole, Ty::Decimal) => v.lit == Lit::Int,
        (Ty::Approximate, Ty::Decimal | Ty::Whole) => v.lit != Lit::No,
        (Ty::List(a), Ty::List(b)) => accepts(a, &Val::of((**b).clone())),
        (Ty::Lookup(ak, av), Ty::Lookup(bk, bv)) => {
            accepts(ak, &Val::of((**bk).clone())) && accepts(av, &Val::of((**bv).clone()))
        }
        (Ty::Maybe(a), Ty::Maybe(b)) => accepts(
            a,
            &Val {
                ty: (**b).clone(),
                ..v.clone()
            },
        ),
        (Ty::Maybe(a), _) => accepts(a, v),
        _ => false,
    }
}

/// The kind that covers two answers of a formula, if there is one.
fn unify(a: &Ty, b: &Ty) -> Option<Ty> {
    match (a, b) {
        (a, b) if a == b => Some(a.clone()),
        (Ty::Unknown, t) | (t, Ty::Unknown) => Some(t.clone()),
        (Ty::Whole, Ty::Decimal) | (Ty::Decimal, Ty::Whole) => Some(Ty::Decimal),
        (Ty::Maybe(a), Ty::Maybe(b)) => Some(Ty::Maybe(Box::new(unify(a, b)?))),
        (Ty::Maybe(a), t) | (t, Ty::Maybe(a)) => Some(Ty::Maybe(Box::new(unify(a, t)?))),
        _ => None,
    }
}

/// Decimal places in the smallest unit of a currency (ISO 4217).
fn minor_units(currency: &str) -> u32 {
    match currency {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}

fn is_simple_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// "`a`", "`a` and `b`", "`a`, `b` and `c`" (or with "or").
fn join(items: &[&str], word: &str) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("`{i}`")).collect();
    match quoted.len() {
        0 => String::new(),
        1 => quoted[0].clone(),
        n => format!("{} {word} {}", quoted[..n - 1].join(", "), quoted[n - 1]),
    }
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The candidate closest to `text`, if one is close enough to be a typing mistake.
fn closest<'a>(text: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let limit = if text.len() <= 3 { 1 } else { 2 };
    candidates
        .into_iter()
        .filter(|n| *n != text)
        .map(|n| (edit_distance(text, n), n))
        .filter(|(d, _)| *d <= limit)
        .min()
        .map(|(_, n)| n.to_string())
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

fn jiff_utc() -> doll_syntax::time::Zone {
    doll_syntax::time::utc()
}
