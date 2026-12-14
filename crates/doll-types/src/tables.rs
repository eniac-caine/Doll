//! Working with tables (Doll 0.7): the list phrases `where`, `sorted by`, `grouped by`
//! and `each … in`, and the `write … to` statement.
//!
//! Inside a list phrase, the calculation is worked out for each item. There `it` is the
//! item, and when the items are records, each field can be used by its name alone.

use super::data::{ending, readable};
use super::{Binding, Checker, NameKind, Val, stored_places};
use crate::Ty;
use doll_syntax::Span;
use doll_syntax::ast::{Expr, ExprKind, Name, ReadPlace, Type, TypeKind, WriteData};
use std::collections::HashMap;

/// File endings `write … to` can make.
const WRITABLE: &[&str] = &["csv", "tsv", "xlsx", "db", "sqlite", "sqlite3"];

impl<'p> Checker<'p> {
    /// Where a name would be hidden by a name inside a list phrase: a value named
    /// outside the phrase, not the item of an enclosing phrase.
    fn hidden(&self, name: &str) -> Option<Span> {
        self.lookup(name)
            .filter(|b| b.kind != NameKind::PerItem)
            .map(|b| b.span)
    }

    /// The names inside a list phrase over items of kind `elem`: `it`, and each field
    /// when the items are records or groups.
    fn item_scope(&self, elem: &Ty, places: Option<u32>, at: Span) -> HashMap<String, Binding> {
        let binding = |ty: Ty, places: Option<u32>, span: Span, hides: Option<Span>| Binding {
            ty,
            kind: NameKind::PerItem,
            span,
            decimals: None,
            places,
            shadows: hides,
        };
        let mut scope = HashMap::new();
        scope.insert(
            "it".to_string(),
            binding(elem.clone(), places, at, self.hidden("it")),
        );
        match elem {
            Ty::Record { name, currency } => {
                if let Some(def) = self.records.get(name) {
                    for f in &def.fields {
                        let ty = match currency {
                            Some(c) => f.ty.with_currency(c),
                            None => f.ty.clone(),
                        };
                        let places = match (f.decimals, &ty) {
                            (Some(n), _) => Some(stored_places(&ty, n)),
                            (None, Ty::Whole) => Some(0),
                            _ => None,
                        };
                        let hides = self.hidden(&f.name);
                        scope.insert(f.name.clone(), binding(ty, places, def.span, hides));
                    }
                }
            }
            Ty::Group { key, item } => {
                let items = Ty::List(item.clone());
                scope.insert(
                    "key".into(),
                    binding((**key).clone(), None, at, self.hidden("key")),
                );
                scope.insert(
                    "items".into(),
                    binding(items, places, at, self.hidden("items")),
                );
            }
            _ => {}
        }
        scope
    }

    /// Reports a name inside a list phrase that is both a field of the item and a value
    /// named outside the phrase.
    pub(crate) fn shadowed_name(&mut self, name: &str, hidden: Span, span: Span) {
        let line = self.line_of(hidden.start);
        if name == "it" {
            self.problem_help(
                format!(
                    "`it` stands for each item here, so it can't also be the value named on line {line}."
                ),
                span,
                format!("rename the value named on line {line}"),
            );
        } else {
            self.problem_help(
                format!(
                    "`{name}` here could be the field of each item or the value named on line {line}."
                ),
                span,
                format!(
                    "rename the value named on line {line}, or write `it.{name}` for the field"
                ),
            );
        }
    }

    /// `where`, `sorted by`, `grouped by` and `each … in`.
    pub(crate) fn list_phrase(&mut self, e: &'p Expr) -> Val {
        let Some((list, _)) = e.kind.per_item() else {
            return Val::unknown();
        };
        let word = match &e.kind {
            ExprKind::Where { .. } => "where",
            ExprKind::Sorted { .. } => "sorted",
            ExprKind::Grouped { .. } => "grouped by",
            ExprKind::Keyed { .. } => "keyed by",
            _ => "each … in",
        };
        let l = self.expr(list);
        let l = self.present(l, list.span);
        let elem = match l.ty {
            Ty::List(t) => *t,
            Ty::Unknown => Ty::Unknown,
            other => {
                self.problem(
                    format!(
                        "`{word}` works on a list, but this is {}.",
                        other.describe()
                    ),
                    list.span,
                );
                Ty::Unknown
            }
        };
        let scope = self.item_scope(&elem, l.places, list.span);
        self.scopes.push(scope);
        let result = match &e.kind {
            ExprKind::Where { condition, .. } => {
                let v = self.expr(condition);
                let v = self.present(v, condition.span);
                self.expect_yes_no(&v, condition.span);
                Val::exact(Ty::List(Box::new(elem)), l.places)
            }
            ExprKind::Sorted { keys, .. } => {
                for k in keys {
                    match &k.key {
                        Some(key) => {
                            let v = self.expr(key);
                            self.orderable(&v.ty, key.span, "sorted by");
                        }
                        None => {
                            if let Ty::Record { name, .. } = &elem {
                                let field = self
                                    .records
                                    .get(name)
                                    .and_then(|d| d.fields.first())
                                    .map_or("amount".to_string(), |f| f.name.clone());
                                self.problem_help(
                                    format!("`{name}` records have no single order of their own."),
                                    e.span,
                                    format!(
                                        "say which field to sort by, such as `sorted by {field}`"
                                    ),
                                );
                            } else {
                                self.orderable(&elem, list.span, "sorted");
                            }
                        }
                    }
                }
                Val::exact(Ty::List(Box::new(elem)), l.places)
            }
            ExprKind::Grouped { key, .. } => {
                let v = self.expr(key);
                self.orderable(&v.ty, key.span, "grouped by");
                let group = Ty::Group {
                    key: Box::new(v.ty),
                    item: Box::new(elem),
                };
                Val::exact(Ty::List(Box::new(group)), l.places)
            }
            ExprKind::Each { value, .. } => {
                let v = self.expr(value);
                Val::exact(Ty::List(Box::new(v.ty)), v.places)
            }
            ExprKind::Keyed { key, .. } => self.keyed(key, elem, l.places),
            _ => Val::unknown(),
        };
        self.scopes.pop();
        result
    }

    /// Reports a kind that `sorted` or `grouped by` can't put in order.
    fn orderable(&mut self, ty: &Ty, span: Span, word: &str) {
        match ty {
            Ty::Decimal
            | Ty::Whole
            | Ty::Approximate
            | Ty::Money(_)
            | Ty::Percent
            | Ty::Text
            | Ty::Date
            | Ty::Time
            | Ty::Choice(_)
            | Ty::YesNo
            | Ty::Unknown => {}
            Ty::Maybe(_) => {
                let shown = self.text(span).to_string();
                self.problem_help(
                    format!("`{word}` needs a value for every item, but this might be missing."),
                    span,
                    format!("give a fallback, such as `({shown} or else …)`"),
                );
            }
            other => self.problem_help(
                format!(
                    "`{word}` needs numbers, money, percentages, text, dates, yes/no or choices, but this is {}.",
                    other.describe()
                ),
                span,
                "use one field of the item, such as `sorted by amount`",
            ),
        }
    }

    /// `key` and `items` of a group.
    pub(crate) fn group_field(
        &mut self,
        key: &Ty,
        item: &Ty,
        field: &Name,
        places: Option<u32>,
    ) -> Val {
        match field.text.as_str() {
            "key" => Val::of(key.clone()),
            "items" => Val::exact(Ty::List(Box::new(item.clone())), places),
            other => {
                self.problem_help(
                    format!("A group has no field called `{other}`."),
                    field.span,
                    "a group has two fields: `key`, the value its items share, and `items`",
                );
                Val::unknown()
            }
        }
    }

    /// `write … to …;`
    pub(crate) fn write_data(&mut self, w: &'p WriteData, span: Span) {
        if let Some(ctx) = &self.formula {
            let formula = ctx.name.clone();
            self.problem_help(
                "A formula can't write data; it only gives an answer.",
                span,
                format!("write the answer of `{formula}` where the formula is used"),
            );
        }
        if self.parallel.is_some() {
            self.problem_help(
                "Data can't be written inside a loop whose items run at the same time.",
                span,
                "collect the results and write them after the loop",
            );
        }

        let v = self.expr(&w.value);
        let v = self.present(v, w.value.span);
        if let Ty::List(elem) = &v.ty
            && let Some(kind) = type_kind(elem)
        {
            let _ = w.item_kind.set(kind);
        }
        match &v.ty {
            Ty::List(elem) => match &**elem {
                Ty::Record { name, .. } => {
                    if let Some(column) = &w.column {
                        self.problem_help(
                            format!(
                                "`{name}` is a record, so each field becomes a column; `column \"{column}\"` isn't needed."
                            ),
                            span,
                            "`column` names the one column of a list of single values, such as amounts",
                        );
                    }
                    let fields = self.records.get(name).map(|d| d.fields.clone());
                    for f in fields.unwrap_or_default() {
                        if !readable(&f.ty) {
                            self.problem_help(
                                format!(
                                    "Field `{}` of `{name}` is {}, which a cell of data can't hold.",
                                    f.name,
                                    f.ty.describe()
                                ),
                                w.value.span,
                                "data fields can be numbers, money, percentages, text, yes/no, dates, choices, or any of these `or missing`",
                            );
                        }
                    }
                }
                other if !readable(other) => self.problem_help(
                    format!("A list of {} can't be written as data.", other.plural()),
                    w.value.span,
                    "write records (one row each), or a list of numbers, money, text, dates or other single values",
                ),
                _ => {}
            },
            Ty::Unknown => {}
            other => self.problem_help(
                format!(
                    "`write` writes a list, one row per item, but this is {}.",
                    other.describe()
                ),
                w.value.span,
                "make a list first, such as `results are total;`",
            ),
        }

        let path = self.expr(&w.path);
        let path = self.present(path, w.path.span);
        if !matches!(path.ty, Ty::Text | Ty::Unknown) {
            self.problem(
                format!(
                    "The file to write must be text, such as `\"report.csv\"`, but this is {}.",
                    path.ty.describe()
                ),
                w.path.span,
            );
        }
        let ExprKind::Text(p) = &w.path.kind else {
            return;
        };
        let Some(e) = ending(p).filter(|e| WRITABLE.contains(&e.as_str())) else {
            self.problem_help(
                format!("Doll can't write \"{p}\": it writes CSV, Excel and SQLite files."),
                w.path.span,
                "the file must end in .csv, .tsv, .xlsx, .db or .sqlite",
            );
            return;
        };
        let database = matches!(e.as_str(), "db" | "sqlite" | "sqlite3");
        match &w.place {
            Some((ReadPlace::Sheet, _)) if e != "xlsx" => self.problem_help(
                format!("A .{e} file has no sheets."),
                w.path.span,
                "`sheet` is for .xlsx files",
            ),
            Some((ReadPlace::Table, _)) if !database => self.problem_help(
                format!("A .{e} file has no tables."),
                w.path.span,
                "`table` is for databases such as .db and .sqlite files",
            ),
            None if database => self.problem_help(
                "Say which table of the database to fill.",
                span,
                "add the table after the file: `table \"sales\"`",
            ),
            _ => {}
        }
    }
}

/// The written form of a kind that a cell of data can hold, for the interpreter.
fn type_kind(t: &Ty) -> Option<TypeKind> {
    Some(match t {
        Ty::Decimal => TypeKind::Decimal,
        Ty::Whole => TypeKind::Whole,
        Ty::Approximate => TypeKind::Approximate,
        Ty::Money(_) => TypeKind::Money,
        Ty::Percent => TypeKind::Percent,
        Ty::Text => TypeKind::Text,
        Ty::YesNo => TypeKind::YesNo,
        Ty::Date => TypeKind::Date,
        Ty::Time => TypeKind::Time,
        Ty::Record { name, .. } | Ty::Choice(name) => TypeKind::Named(name.clone()),
        Ty::Maybe(inner) => TypeKind::Maybe(Box::new(Type {
            kind: type_kind(inner)?,
            decimals: None,
            span: Span::new(0, 0),
        })),
        _ => return None,
    })
}
