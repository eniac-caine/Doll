//! Resolves every `use` and rewrites names, so a program of several files becomes one.

use crate::{Unit, UnitKind};
use doll_syntax::ast::{
    Block, Bound, Expr, ExprKind, MatrixOp, Name, Search, Stmt, StmtKind, Type, TypeKind,
};
use doll_syntax::library;
use doll_syntax::{Diagnostic, Span, TAG};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Formula,
    /// A function built into a standard library module.
    Native,
    Record,
    Choice,
    Option,
    Constant,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Formula | Kind::Native => "formula",
            Kind::Record => "record",
            Kind::Choice => "choice",
            Kind::Option => "option",
            Kind::Constant => "value",
        }
    }
}

#[derive(Debug, Clone)]
struct Item {
    /// The name inside the joined program.
    tagged: String,
    kind: Kind,
    /// For a choice: its options, which come with it.
    options: Vec<String>,
}

/// An imported name and the file or module it came from, for messages.
#[derive(Debug, Clone)]
struct Imported {
    item: Item,
    from: String,
}

pub(crate) struct Renamer<'u> {
    units: &'u [Unit],
    /// Every top-level name each unit defines.
    defs: Vec<HashMap<String, Item>>,
    /// The names each unit shares.
    exports: Vec<HashMap<String, Item>>,
}

fn tag_name(name: &str, tag: &str) -> String {
    if tag.is_empty() {
        name.to_string()
    } else {
        format!("{name}{TAG}{tag}")
    }
}

fn describe(unit: &Unit) -> String {
    match unit.kind {
        UnitKind::Module => format!("module `{}`", unit.name),
        _ => unit.name.clone(),
    }
}

impl<'u> Renamer<'u> {
    pub(crate) fn new(units: &'u [Unit], _order: &[usize]) -> Renamer<'u> {
        let mut defs = Vec::new();
        let mut exports = Vec::new();
        for unit in units {
            let mut d = HashMap::new();
            let mut e = HashMap::new();
            for stmt in &unit.program.statements {
                let mut add = |name: &str, kind: Kind, options: Vec<String>| {
                    let item = Item {
                        tagged: tag_name(name, &unit.tag),
                        kind,
                        options,
                    };
                    if stmt.shared {
                        e.insert(name.to_string(), item.clone());
                    }
                    d.entry(name.to_string()).or_insert(item);
                };
                match &stmt.kind {
                    StmtKind::Formula { name, .. } => add(&name.text, Kind::Formula, Vec::new()),
                    StmtKind::Record { name, .. } => add(&name.text, Kind::Record, Vec::new()),
                    StmtKind::Choice { name, options } => {
                        let names: Vec<String> = options.iter().map(|o| o.text.clone()).collect();
                        add(&name.text, Kind::Choice, names.clone());
                        for o in names {
                            add(&o, Kind::Option, Vec::new());
                        }
                    }
                    StmtKind::Binding { name, .. } | StmtKind::ListBinding { name, .. } => {
                        add(&name.text, Kind::Constant, Vec::new())
                    }
                    _ => {}
                }
            }
            if unit.kind == UnitKind::Module
                && let Some(m) = library::module(&unit.name)
            {
                for (f, owner) in m.functions {
                    e.insert(
                        f.to_string(),
                        Item {
                            tagged: library::tagged(f, owner),
                            kind: Kind::Native,
                            options: Vec::new(),
                        },
                    );
                }
            }
            defs.push(d);
            exports.push(e);
        }
        Renamer {
            units,
            defs,
            exports,
        }
    }

    /// The statements of unit `u`, with names resolved and `use`s removed.
    pub(crate) fn unit(&mut self, u: usize, diags: &mut Vec<Diagnostic>) -> Vec<Stmt> {
        let unit = &self.units[u];
        let mut statements = unit.program.statements.clone();

        // A used file only defines things; running it must never do anything.
        if unit.kind != UnitKind::Main {
            for s in &statements {
                let ok = matches!(
                    s.kind,
                    StmtKind::Formula { .. }
                        | StmtKind::Record { .. }
                        | StmtKind::Choice { .. }
                        | StmtKind::Binding { .. }
                        | StmtKind::ListBinding { .. }
                        | StmtKind::Test { .. }
                        | StmtKind::Use(_)
                );
                if !ok {
                    diags.push(
                        Diagnostic::new(
                            format!(
                                "{} is used by another file, so it can only define things: formulas, records, choices, tests and values named with `is`.",
                                unit.name
                            ),
                            s.span,
                        )
                        .with_help("statements such as `show` or `starts at` belong in the file you run"),
                    );
                }
            }
        }

        let mut ctx = Ctx {
            own: self.defs[u].clone(),
            imports: HashMap::new(),
            aliases: HashMap::new(),
            modules: HashSet::new(),
            in_formula: false,
            depth: 0,
            folder: match unit.name.rfind('/') {
                Some(i) => unit.name[..i].to_string(),
                None => String::new(),
            },
            is_main: unit.kind == UnitKind::Main,
            exports: &self.exports,
            units: self.units,
            diags,
            reported: HashSet::new(),
        };

        // Resolve the `use`s.
        let mut targets = unit.uses.iter();
        for s in &statements {
            let StmtKind::Use(use_) = &s.kind else {
                continue;
            };
            let Some(Some(target)) = targets.next() else {
                continue;
            };
            let target = *target;
            let from = describe(&self.units[target]);
            if self.units[target].kind == UnitKind::Module {
                ctx.modules.insert(self.units[target].name.clone());
            }
            let exports = &self.exports[target];
            if let Some(alias) = &use_.alias {
                ctx.add_alias(alias, target);
                continue;
            }
            if use_.names.is_empty() {
                let mut all: Vec<(&String, &Item)> = exports.iter().collect();
                all.sort_by(|a, b| a.0.cmp(b.0));
                for (name, item) in all {
                    ctx.import(name, item.clone(), &from, s.span);
                }
                continue;
            }
            for (name, alias) in &use_.names {
                match exports.get(&name.text) {
                    Some(item) => {
                        let local = alias.as_ref().unwrap_or(name);
                        ctx.import(&local.text, item.clone(), &from, local.span);
                        // A choice brings its options.
                        for option in &item.options {
                            if let Some(o) = exports.get(option) {
                                ctx.import(option, o.clone(), &from, local.span);
                            }
                        }
                    }
                    None => {
                        let private = self.defs[target].contains_key(&name.text)
                            && self.units[target].kind != UnitKind::Module;
                        let d = if private {
                            Diagnostic::new(
                                format!("`{}` isn't shared by {from}.", name.text),
                                name.span,
                            )
                            .with_help(format!(
                                "write `shared` before its definition in {from} to let other files use it"
                            ))
                        } else {
                            let mut names: Vec<&str> = exports.keys().map(String::as_str).collect();
                            names.sort();
                            let help = match closest(&name.text, &names) {
                                Some(near) => format!("did you mean `{near}`?"),
                                None => format!("{from} shares {}", list(&names)),
                            };
                            Diagnostic::new(format!("{from} has no `{}`.", name.text), name.span)
                                .with_help(help)
                        };
                        ctx.diags.push(d);
                    }
                }
            }
        }
        statements.retain(|s| !matches!(s.kind, StmtKind::Use(_)));
        for s in &mut statements {
            ctx.stmt(s, true);
        }
        statements
    }
}

struct Ctx<'a, 'd> {
    own: HashMap<String, Item>,
    imports: HashMap<String, Imported>,
    aliases: HashMap<String, usize>,
    /// Standard library modules this file uses, in any form.
    modules: HashSet<String>,
    in_formula: bool,
    /// 0 at the top level of the file.
    depth: usize,
    /// The folder of this file, for `read from`.
    folder: String,
    /// Whether this is the file being run.
    is_main: bool,
    exports: &'a [HashMap<String, Item>],
    units: &'a [Unit],
    diags: &'d mut Vec<Diagnostic>,
    /// Modules already reported as missing, so each is reported once.
    reported: HashSet<String>,
}

impl Ctx<'_, '_> {
    fn import(&mut self, name: &str, item: Item, from: &str, span: Span) {
        if let Some(own) = self.own.get(name) {
            self.diags.push(
                Diagnostic::new(
                    format!(
                        "`{name}` is defined in this file as a {} and is also brought in from {from}.",
                        own.kind.word()
                    ),
                    span,
                )
                .with_help("rename one, or bring it in under another name: `use x as y from …`"),
            );
            return;
        }
        if let Some(existing) = self.imports.get(name) {
            if existing.item.tagged != item.tagged {
                self.diags.push(
                    Diagnostic::new(
                        format!(
                            "`{name}` is brought in from both {} and {from}.",
                            existing.from
                        ),
                        span,
                    )
                    .with_help("list only the names you need with `use … from`, or use one of them with `as`"),
                );
            }
            return;
        }
        self.imports.insert(
            name.to_string(),
            Imported {
                item,
                from: from.to_string(),
            },
        );
    }

    fn add_alias(&mut self, alias: &Name, target: usize) {
        if self.aliases.contains_key(&alias.text)
            || self.own.contains_key(&alias.text)
            || self.imports.contains_key(&alias.text)
        {
            self.diags.push(Diagnostic::new(
                format!(
                    "`{}` already means something else in this file.",
                    alias.text
                ),
                alias.span,
            ));
            return;
        }
        self.aliases.insert(alias.text.clone(), target);
    }

    fn lookup(&self, name: &str, kinds: &[Kind]) -> Option<String> {
        if let Some(item) = self.own.get(name)
            && kinds.contains(&item.kind)
        {
            return Some(item.tagged.clone());
        }
        if let Some(i) = self.imports.get(name)
            && kinds.contains(&i.item.kind)
        {
            return Some(i.item.tagged.clone());
        }
        None
    }

    /// `alias.member`, for a member of one of the given kinds.
    fn qualified(&mut self, text: &str, span: Span, kinds: &[Kind]) -> Option<String> {
        let (alias, member) = text.split_once('.')?;
        let Some(target) = self.aliases.get(alias).copied() else {
            self.diags.push(
                Diagnostic::new(
                    format!("`{alias}` isn't the name of a file or module used with `as`."),
                    span,
                )
                .with_help(format!(
                    "write `use \"{alias}.doll\" as {alias};` or `use {alias};` first"
                )),
            );
            return None;
        };
        let from = describe(&self.units[target]);
        match self.exports[target].get(member) {
            Some(item) if kinds.contains(&item.kind) => Some(item.tagged.clone()),
            Some(item) => {
                self.diags.push(Diagnostic::new(
                    format!(
                        "`{member}` in {from} is a {}, which can't be used here.",
                        item.kind.word()
                    ),
                    span,
                ));
                None
            }
            None => {
                self.diags.push(Diagnostic::new(
                    format!("{from} has no shared `{member}`."),
                    span,
                ));
                None
            }
        }
    }

    fn value_kinds(&self) -> &'static [Kind] {
        if self.in_formula {
            // A formula can't use outside values, so a name in it is never one of them.
            &[Kind::Option]
        } else {
            &[Kind::Option, Kind::Constant]
        }
    }

    /// A name given a new value inside a block or formula must not hide a name from
    /// another file.
    fn declare(&mut self, name: &Name) {
        let clash = self.aliases.contains_key(&name.text)
            || self.imports.get(&name.text).is_some_and(|i| {
                i.item.kind == Kind::Option || (i.item.kind == Kind::Constant && !self.in_formula)
            });
        if clash {
            let from = self
                .imports
                .get(&name.text)
                .map(|i| i.from.clone())
                .unwrap_or_else(|| "a `use`".into());
            self.diags.push(
                Diagnostic::new(
                    format!(
                        "`{}` already means something brought in from {from}.",
                        name.text
                    ),
                    name.span,
                )
                .with_help("choose a different name"),
            );
        }
    }

    fn rename_def(&self, name: &mut Name) {
        if let Some(item) = self.own.get(&name.text) {
            name.text = item.tagged.clone();
        }
    }

    fn needs_module(&mut self, module: &str, what: &str, span: Span) {
        if self.modules.contains(module) || !self.reported.insert(module.to_string()) {
            return;
        }
        self.diags.push(
            Diagnostic::new(format!("{what} comes from module `{module}`."), span)
                .with_help(format!("add `use {module};` at the top of the file")),
        );
    }

    fn ty(&mut self, t: &mut Type) {
        match &mut t.kind {
            TypeKind::Named(n) => {
                let kinds = [Kind::Record, Kind::Choice];
                let renamed = if n.contains('.') {
                    self.qualified(&n.clone(), t.span, &kinds)
                } else {
                    self.lookup(n, &kinds)
                };
                if let Some(r) = renamed {
                    *n = r;
                }
            }
            TypeKind::List(inner) | TypeKind::Maybe(inner) | TypeKind::Matrix(inner) => {
                self.ty(inner)
            }
            TypeKind::Lookup(key, value) => {
                self.ty(key);
                self.ty(value);
            }
            _ => {}
        }
    }

    fn block(&mut self, b: &mut Block) {
        self.depth += 1;
        for s in &mut b.statements {
            self.stmt(s, false);
        }
        self.depth -= 1;
    }

    fn stmt(&mut self, s: &mut Stmt, top: bool) {
        match &mut s.kind {
            StmtKind::Binding { name, value, .. } | StmtKind::Variable { name, value, .. } => {
                self.expr(value);
                if top {
                    self.rename_def(name);
                } else {
                    self.declare(name);
                }
            }
            StmtKind::ListBinding { name, items } => {
                for i in items {
                    self.expr(i);
                }
                if top {
                    self.rename_def(name);
                } else {
                    self.declare(name);
                }
            }
            StmtKind::Reassign { value, .. } => self.expr(value),
            StmtKind::Add { amount, .. } | StmtKind::Subtract { amount, .. } => self.expr(amount),
            StmtKind::If {
                branches,
                otherwise,
            } => {
                for (c, b) in branches {
                    self.expr(c);
                    self.block(b);
                }
                if let Some(b) = otherwise {
                    self.block(b);
                }
            }
            StmtKind::Check {
                subject,
                arms,
                otherwise,
            } => {
                self.expr(subject);
                for arm in arms {
                    for p in &mut arm.patterns {
                        self.expr(&mut p.low);
                        if let Some(h) = &mut p.high {
                            self.expr(h);
                        }
                    }
                    self.block(&mut arm.body);
                }
                if let Some(b) = otherwise {
                    self.block(b);
                }
            }
            StmtKind::Repeat { count, body } => {
                self.expr(count);
                self.block(body);
            }
            StmtKind::RepeatUntil {
                limit,
                condition,
                body,
                otherwise,
            } => {
                self.expr(limit);
                self.expr(condition);
                self.block(body);
                if let Some(b) = otherwise {
                    self.block(b);
                }
            }
            StmtKind::ForRange {
                var,
                from,
                to,
                body,
            } => {
                self.expr(from);
                self.expr(to);
                self.declare(var);
                self.block(body);
            }
            StmtKind::ForIn {
                var, list, body, ..
            } => {
                self.expr(list);
                self.declare(var);
                self.block(body);
            }
            StmtKind::Formula {
                name,
                params,
                body,
                strategy,
                ..
            } => {
                if *strategy {
                    self.needs_module("market", "`strategy`", name.span);
                }
                self.rename_def(name);
                let saved = self.in_formula;
                self.in_formula = true;
                for p in params.iter_mut() {
                    if let Some(t) = &mut p.ty {
                        self.ty(t);
                    }
                    self.declare(&p.name);
                }
                self.block(body);
                self.in_formula = saved;
            }
            StmtKind::Record { name, fields } => {
                self.rename_def(name);
                for f in fields {
                    self.ty(&mut f.ty);
                }
            }
            StmtKind::Choice { name, options } => {
                self.rename_def(name);
                for o in options {
                    self.rename_def(o);
                }
            }
            StmtKind::Answer(e) | StmtKind::Fail(e) | StmtKind::Expect(e) => self.expr(e),
            StmtKind::Order {
                quantity, price, ..
            } => {
                self.expr(quantity);
                if let Some(p) = price {
                    self.expr(p);
                }
            }
            StmtKind::Limit { value, .. } => self.expr(value),
            StmtKind::Show(values) => {
                for v in values {
                    self.expr(v);
                }
            }
            StmtKind::Test { body, .. } => self.block(body),
            StmtKind::Use(_) => {}
            StmtKind::Write(w) => {
                w.folder = self.folder.clone();
                self.expr(&mut w.value);
                self.expr(&mut w.path);
            }
            StmtKind::Chart(c) => {
                c.folder = self.folder.clone();
                for s in &mut c.series {
                    self.expr(&mut s.values);
                }
                for e in [&mut c.against, &mut c.title].into_iter().flatten() {
                    self.expr(e);
                }
                self.expr(&mut c.path);
            }
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let span = e.span;
        // `alias.member` for a shared value or option.
        if let ExprKind::Field { value, field } = &e.kind
            && let ExprKind::Name(alias) = &value.kind
            && self.aliases.contains_key(alias)
        {
            let text = format!("{alias}.{}", field.text);
            if let Some(r) = self.qualified(&text, span, &[Kind::Option, Kind::Constant]) {
                e.kind = ExprKind::Name(r);
            }
            return;
        }
        match &mut e.kind {
            ExprKind::Name(n) => {
                let kinds = self.value_kinds();
                if let Some(r) = self.lookup(n, kinds) {
                    *n = r;
                }
            }
            ExprKind::Call { callee, args } => {
                let kinds = [Kind::Formula, Kind::Native];
                let renamed = if callee.text.contains('.') {
                    self.qualified(&callee.text.clone(), callee.span, &kinds)
                } else {
                    self.lookup(&callee.text, &kinds)
                };
                match renamed {
                    Some(r) => callee.text = r,
                    None if !callee.text.contains('.') => {
                        // A library function used without its module.
                        if let Some(m) = library::MODULES
                            .iter()
                            .find(|m| m.functions.iter().any(|(f, _)| *f == callee.text))
                        {
                            self.diags.push(
                                Diagnostic::new(
                                    format!("`{}` comes from module `{}`.", callee.text, m.name),
                                    callee.span,
                                )
                                .with_help(format!(
                                    "add `use {};` or `use {} from {};` at the top of the file",
                                    m.name, callee.text, m.name
                                )),
                            );
                        }
                    }
                    None => {}
                }
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Construct { record, fields } => {
                let kinds = [Kind::Record];
                let renamed = if record.text.contains('.') {
                    self.qualified(&record.text.clone(), record.span, &kinds)
                } else {
                    self.lookup(&record.text, &kinds)
                };
                if let Some(r) = renamed {
                    record.text = r;
                }
                for (_, v) in fields {
                    self.expr(v);
                }
            }
            ExprKind::As { value, ty } => {
                self.expr(value);
                self.ty(ty);
            }
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::Binary { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            ExprKind::Round { value, .. } => self.expr(value),
            ExprKind::Convert { value, rate, .. } => {
                self.expr(value);
                self.expr(rate);
            }
            ExprKind::Split { value, parts } => {
                self.expr(value);
                self.expr(parts);
            }
            ExprKind::Item { index, list } => {
                self.expr(index);
                self.expr(list);
            }
            ExprKind::Aggregate { kind, list } => {
                if kind.needs_stats() {
                    let what = format!("`{} of`", kind.word());
                    self.needs_module("stats", &what, span);
                }
                self.expr(list);
            }
            ExprKind::ValueOf(inner)
            | ExprKind::TextOf(inner)
            | ExprKind::OrStop(inner)
            | ExprKind::BusinessDay(inner) => self.expr(inner),
            ExprKind::Field { value, .. } => self.expr(value),
            ExprKind::IsMissing { value, .. } => self.expr(value),
            ExprKind::OrElse { value, fallback } => {
                self.expr(value);
                self.expr(fallback);
            }
            ExprKind::DateShift { amount, date, .. } => {
                self.expr(amount);
                self.expr(date);
            }
            ExprKind::DaysBetween { from, to } | ExprKind::SecondsBetween { from, to } => {
                self.expr(from);
                self.expr(to);
            }
            ExprKind::DatePart { date, .. } => self.expr(date),
            ExprKind::NewRandom(seed) => {
                self.needs_module("random", "`random with seed`", span);
                self.expr(seed);
            }
            ExprKind::NextRandom { .. } => {
                self.needs_module("random", "`next … from`", span);
            }
            ExprKind::Derivative { expr, var, at, .. } => {
                self.expr(at);
                self.declare(var);
                self.expr(expr);
            }
            ExprKind::Gradient { expr, vars, at } => {
                for a in at {
                    self.expr(a);
                }
                for v in vars.iter() {
                    self.declare(v);
                }
                self.expr(expr);
            }
            ExprKind::Integral {
                expr,
                var,
                from,
                to,
                tolerance,
            } => {
                for b in [from, to] {
                    if let Bound::Value(v) = b {
                        self.expr(v);
                    }
                }
                if let Some(t) = tolerance {
                    self.expr(t);
                }
                self.declare(var);
                self.expr(expr);
            }
            ExprKind::Solve {
                left,
                right,
                var,
                search,
            } => {
                match search {
                    Search::Between(a, b) => {
                        self.expr(a);
                        self.expr(b);
                    }
                    Search::StartingAt(v) => self.expr(v),
                }
                self.declare(var);
                self.expr(left);
                self.expr(right);
            }
            ExprKind::Optimise {
                expr,
                var,
                low,
                high,
                ..
            } => {
                self.expr(low);
                self.expr(high);
                self.declare(var);
                self.expr(expr);
            }
            ExprKind::Matrix(rows) => {
                for row in rows {
                    for e in row {
                        self.expr(e);
                    }
                }
            }
            ExprKind::MatrixOp { op, args } => {
                if matches!(op, MatrixOp::CovarianceMatrix | MatrixOp::CorrelationMatrix) {
                    let what = format!("`{}`", op.word());
                    self.needs_module("stats", &what, span);
                }
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Signal { op, args } => {
                let what = format!("`{}`", op.word());
                self.needs_module("signal", &what, span);
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Read(r) => {
                if !self.is_main {
                    self.diags.push(
                        Diagnostic::new(
                            "A file that other files use can't read data: using a file never runs anything.",
                            span,
                        )
                        .with_help("read the data in the file you run, and pass it to formulas as an input"),
                    );
                }
                r.folder = self.folder.clone();
                self.expr(&mut r.path);
                self.ty(&mut r.ty);
            }
            ExprKind::Where { list, condition } => {
                self.expr(list);
                self.expr(condition);
            }
            ExprKind::Sorted { list, keys } => {
                self.expr(list);
                for k in keys {
                    if let Some(key) = &mut k.key {
                        self.expr(key);
                    }
                }
            }
            ExprKind::Grouped { list, key } | ExprKind::Keyed { list, key } => {
                self.expr(list);
                self.expr(key);
            }
            ExprKind::Lookup(entries) => {
                for (k, v) in entries {
                    self.expr(k);
                    self.expr(v);
                }
            }
            ExprKind::LookupKey { key, table } => {
                self.expr(key);
                self.expr(table);
            }
            ExprKind::LookupPart { table, .. } => self.expr(table),
            ExprKind::Backtest {
                strategy,
                bars,
                instrument,
                cash,
            } => {
                self.needs_module("market", "`backtest`", span);
                if let Some(r) = self.lookup(&strategy.text, &[Kind::Formula]) {
                    strategy.text = r;
                }
                self.expr(bars);
                self.expr(instrument);
                self.expr(cash);
            }
            ExprKind::Each { value, list } => {
                self.expr(list);
                self.expr(value);
            }
            ExprKind::Number(_)
            | ExprKind::Money { .. }
            | ExprKind::Percent(_)
            | ExprKind::Text(_)
            | ExprKind::YesNo(_)
            | ExprKind::Missing
            | ExprKind::Date { .. }
            | ExprKind::Time { .. } => {}
        }
    }
}

fn list(names: &[&str]) -> String {
    if names.is_empty() {
        return "nothing".into();
    }
    names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn closest<'a>(text: &str, names: &[&'a str]) -> Option<&'a str> {
    let limit = if text.len() <= 3 { 1 } else { 2 };
    names
        .iter()
        .map(|n| (distance(text, n), *n))
        .filter(|(d, _)| *d <= limit)
        .min()
        .map(|(_, n)| n)
}

fn distance(a: &str, b: &str) -> usize {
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
