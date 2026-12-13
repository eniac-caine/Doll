//! Kinds for reading data with `read from` (Doll 0.5).

use super::{Checker, Val};
use crate::{Currency, Ty};
use doll_syntax::Span;
use doll_syntax::ast::{ExprKind, ReadData, ReadPlace, TypeKind};

/// File endings `read from` understands, by what they hold.
pub(crate) const SPREADSHEETS: &[&str] = &["xlsx", "xlsm", "xlsb", "xls", "ods"];
pub(crate) const DATABASES: &[&str] = &["db", "sqlite", "sqlite3"];
pub(crate) const TEXT_TABLES: &[&str] = &["csv", "tsv"];

/// The ending of a path, in lower case.
pub(crate) fn ending(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next()?;
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// Whether a single cell can become this kind.
pub(crate) fn readable(t: &Ty) -> bool {
    match t {
        Ty::Maybe(inner) => readable(inner),
        Ty::Decimal
        | Ty::Whole
        | Ty::Approximate
        | Ty::Money(_)
        | Ty::Percent
        | Ty::Text
        | Ty::YesNo
        | Ty::Date
        | Ty::Time
        | Ty::Choice(_)
        | Ty::Unknown => true,
        _ => false,
    }
}

impl<'p> Checker<'p> {
    pub(crate) fn read_data(&mut self, r: &'p ReadData, span: Span) -> Val {
        if let Some(ctx) = &self.formula {
            let formula = ctx.name.clone();
            self.problem_help(
                "A formula can't read data, because its answer would depend on files.",
                span,
                format!("read the data outside `{formula}` and pass it in as an input"),
            );
        }

        let path = self.expr(&r.path);
        let path = self.present(path, r.path.span);
        if !matches!(path.ty, Ty::Text | Ty::Unknown) {
            self.problem(
                format!(
                    "The file to read must be text, such as `\"sales.csv\"`, but this is {}.",
                    path.ty.describe()
                ),
                r.path.span,
            );
        }

        // What the file holds, when its name is written out.
        if let ExprKind::Text(p) = &r.path.kind {
            match ending(p) {
                Some(e)
                    if SPREADSHEETS.contains(&e.as_str())
                        || DATABASES.contains(&e.as_str())
                        || TEXT_TABLES.contains(&e.as_str()) =>
                {
                    if let Some((place, _)) = &r.place {
                        let fits = match place {
                            ReadPlace::Sheet => SPREADSHEETS.contains(&e.as_str()),
                            ReadPlace::Table | ReadPlace::Query => DATABASES.contains(&e.as_str()),
                        };
                        if !fits {
                            let help = match place {
                                ReadPlace::Sheet => {
                                    "`sheet` is for spreadsheets such as .xlsx files"
                                }
                                _ => {
                                    "`table` and `query` are for databases such as .db and .sqlite files"
                                }
                            };
                            self.problem_help(
                                format!("A .{e} file has no {}.", place.word()),
                                r.path.span,
                                help,
                            );
                        }
                    }
                }
                _ => self.problem_help(
                    format!("Doll can't read \"{p}\": it reads CSV, Excel and SQLite files."),
                    r.path.span,
                    "the file must end in .csv, .tsv, .xlsx, .xls, .ods, .db or .sqlite",
                ),
            }
        }

        let currency = match &r.currency {
            Some(c) => Currency::Code(c.clone()),
            None => Currency::Input,
        };
        let item = match &r.ty.kind {
            TypeKind::Named(name) if self.records.contains_key(name) => {
                let def = self.records[name].clone();
                if let Some(column) = &r.column {
                    self.problem_help(
                        format!(
                            "`{name}` is a record, so each column fills the field with its name; `column \"{column}\"` isn't needed."
                        ),
                        span,
                        "`column` picks one column, when reading a single kind such as `as money in USD`",
                    );
                }
                for f in &def.fields {
                    if !readable(&f.ty) {
                        self.problem_help(
                            format!(
                                "Field `{}` of `{name}` is {}, which a cell of data can't hold.",
                                f.name,
                                f.ty.describe()
                            ),
                            r.ty.span,
                            "data fields can be numbers, money, percentages, text, yes/no, dates, choices, or any of these `or missing`",
                        );
                    }
                }
                if def.has_money && r.currency.is_none() {
                    self.problem_help(
                        format!("`{name}` holds money, so say which currency it's in."),
                        span,
                        format!("add the currency after the record: `as {name} in USD`"),
                    );
                    return Val::unknown();
                }
                if !def.has_money && r.currency.is_some() {
                    self.problem(
                        format!("`{name}` holds no money, so it needs no currency."),
                        span,
                    );
                }
                self.resolve(&r.ty, &currency)
            }
            _ => {
                let t = self.resolve(&r.ty, &currency);
                if !readable(&t) {
                    self.problem_help(
                        format!("Data can't be read as {}.", t.describe()),
                        r.ty.span,
                        "read a record (one per row), or one kind such as `money in USD` with `column \"…\"`",
                    );
                    return Val::unknown();
                }
                if t.currency().is_some() && r.currency.is_none() {
                    self.problem_help(
                        "Say which currency this money is in.",
                        span,
                        "add it after the kind: `as money in USD`",
                    );
                    return Val::unknown();
                }
                if t.currency().is_none() && r.currency.is_some() {
                    self.problem(
                        format!("{} need no currency.", super::capitalise(&t.plural())),
                        span,
                    );
                }
                t
            }
        };
        Val::of(Ty::Fallible(Box::new(Ty::List(Box::new(item)))))
    }
}
