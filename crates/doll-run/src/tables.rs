//! Working with tables (Doll 0.7): `where`, `sorted by`, `grouped by`, `each … in` and
//! `write … to`.

use crate::value::{Record, Value, minor_units};
use crate::{Interp, R, Slot, dates, internal, problem};
use doll_data::{Kind, Out, Place};
use doll_syntax::Span;
use doll_syntax::ast::{Expr, ExprKind, ReadPlace, SortKey, TypeKind, WriteData};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The record name of a group of `grouped by`. It holds the name mark, so no record a
/// program defines can have it; it shows as `Group`.
pub(crate) const GROUP: &str = "Group\u{1f}doll";

/// A value of `grouped by` in a form that is equal exactly when the values are, so
/// `1.5` and `1.50` fall in the same group.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum GroupKey {
    Number(String),
    Money(String, Arc<str>),
    Percent(String),
    Approximate(u64),
    Text(Arc<str>),
    YesNo(bool),
    Date(i64),
    Time(i64),
    Choice(Arc<str>),
}

/// Exact digits without trailing zeros after the point.
fn trimmed(digits: String) -> String {
    if !digits.contains('.') {
        return if digits == "-0" { "0".into() } else { digits };
    }
    let t = digits.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.to_string() }
}

fn group_key(v: &Value) -> Option<GroupKey> {
    Some(match v {
        Value::Decimal(d) => GroupKey::Number(trimmed(d.to_plain(0))),
        Value::Whole(n) => GroupKey::Number(n.to_string()),
        Value::Money(d, c) => GroupKey::Money(trimmed(d.to_plain(0)), c.clone()),
        Value::Percent(d) => GroupKey::Percent(trimmed(d.to_plain(0))),
        // `-0` and `0` are the same number.
        Value::Approx(x) => GroupKey::Approximate(if *x == 0.0 { 0 } else { x.to_bits() }),
        Value::Text(t) => GroupKey::Text(t.clone()),
        Value::YesNo(b) => GroupKey::YesNo(*b),
        Value::Date(d) => GroupKey::Date(*d),
        Value::Time(t) => GroupKey::Time(*t),
        Value::Choice(c) => GroupKey::Choice(c.clone()),
        Value::Jet(j) => return group_key(&j.value),
        _ => return None,
    })
}

impl<'p> Interp<'p, '_> {
    /// Gives `it` and the item's fields their values for the next item.
    fn bind_item(&mut self, item: &Value) {
        let fields = match item {
            Value::Record(r) if &*r.name != GROUP => self.records.get(&*r.name).copied(),
            _ => None,
        };
        let scope = self.scopes.last_mut().expect("a scope");
        scope.clear();
        let slot = |value: Value| Slot {
            value,
            decimals: None,
        };
        scope.insert("it", slot(item.clone()));
        if let Value::Record(r) = item {
            if &*r.name == GROUP {
                for name in ["key", "items"] {
                    if let Some(v) = r.get(name) {
                        scope.insert(name, slot(v.clone()));
                    }
                }
            } else if let Some(fields) = fields {
                for f in fields {
                    if let Some(v) = r.get(&f.name.text) {
                        scope.insert(f.name.text.as_str(), slot(v.clone()));
                    }
                }
            }
        }
    }

    /// Works out `calc` for each item, with `it` and the item's fields named.
    fn for_items<T>(
        &mut self,
        items: &[Value],
        mut calc: impl FnMut(&mut Self, &Value) -> R<T>,
    ) -> R<Vec<T>> {
        self.scopes.push(HashMap::new());
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            self.bind_item(item);
            match calc(self, item) {
                Ok(v) => out.push(v),
                Err(e) => {
                    self.scopes.pop();
                    return Err(e);
                }
            }
        }
        self.scopes.pop();
        Ok(out)
    }

    fn list_of(&mut self, e: &'p Expr) -> R<Arc<Vec<Value>>> {
        match self.expr(e)? {
            Value::List(items) => Ok(items),
            _ => Err(internal(e.span)),
        }
    }

    pub(crate) fn list_phrase(&mut self, e: &'p Expr) -> R<Value> {
        Ok(match &e.kind {
            ExprKind::Where { list, condition } => {
                let items = self.list_of(list)?;
                let keep = self.for_items(&items, |s, _| s.yes_no(condition))?;
                let kept: Vec<Value> = items
                    .iter()
                    .zip(keep)
                    .filter(|(_, k)| *k)
                    .map(|(v, _)| v.clone())
                    .collect();
                Value::List(Arc::new(kept))
            }
            ExprKind::Each { value, list } => {
                let items = self.list_of(list)?;
                Value::List(Arc::new(self.for_items(&items, |s, _| s.expr(value))?))
            }
            ExprKind::Sorted { list, keys } => {
                let items = self.list_of(list)?;
                self.sorted(&items, keys, e.span)?
            }
            ExprKind::Grouped { list, key } => {
                let items = self.list_of(list)?;
                let keys = self.for_items(&items, |s, _| s.expr(key))?;
                let mut index: HashMap<GroupKey, usize> = HashMap::new();
                let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
                for (item, k) in items.iter().zip(keys) {
                    let g = group_key(&k).ok_or_else(|| internal(key.span))?;
                    match index.get(&g) {
                        Some(&i) => groups[i].1.push(item.clone()),
                        None => {
                            index.insert(g, groups.len());
                            groups.push((k, vec![item.clone()]));
                        }
                    }
                }
                let groups = groups
                    .into_iter()
                    .map(|(k, members)| {
                        Value::Record(Arc::new(Record {
                            name: Arc::from(GROUP),
                            fields: vec![
                                (Arc::from("key"), k),
                                (Arc::from("items"), Value::List(Arc::new(members))),
                            ],
                        }))
                    })
                    .collect();
                Value::List(Arc::new(groups))
            }
            _ => return Err(internal(e.span)),
        })
    }

    /// The order of two values of one kind for `sorted`: choices in the order their
    /// options are written, text by its characters.
    fn order(&self, a: &Value, b: &Value, options: &HashMap<&str, usize>) -> Ordering {
        let strip = |v: &Value| match v {
            Value::Jet(j) => j.value.clone(),
            other => other.clone(),
        };
        match (strip(a), strip(b)) {
            (Value::Choice(x), Value::Choice(y)) => {
                let at = |c: &str| options.get(c).copied().unwrap_or(usize::MAX);
                at(&x).cmp(&at(&y))
            }
            (x, y) => self
                .compare(&x, &y, false, false, Span::new(0, 0))
                .unwrap_or(Ordering::Equal),
        }
    }

    fn sorted(&mut self, items: &[Value], keys: &'p [SortKey], span: Span) -> R<Value> {
        let mut columns: Vec<Vec<Value>> = Vec::with_capacity(keys.len());
        for k in keys {
            columns.push(match &k.key {
                Some(key) => self.for_items(items, |s, _| s.expr(key))?,
                None => items.to_vec(),
            });
        }
        let mut options: HashMap<&str, usize> = HashMap::new();
        for opts in self.choices.values() {
            for (i, o) in opts.iter().enumerate() {
                options.insert(o.text.as_str(), i);
            }
        }
        // A sort key is never missing: the type checker asks for a fallback.
        if columns
            .iter()
            .flatten()
            .any(|v| matches!(v, Value::Missing | Value::Failed(_)))
        {
            return Err(internal(span));
        }
        let mut order: Vec<usize> = (0..items.len()).collect();
        // A stable sort: items with equal keys keep their order.
        order.sort_by(|&a, &b| {
            for (k, column) in keys.iter().zip(&columns) {
                let o = self.order(&column[a], &column[b], &options);
                let o = if k.descending { o.reverse() } else { o };
                if o != Ordering::Equal {
                    return o;
                }
            }
            Ordering::Equal
        });
        Ok(Value::List(Arc::new(
            order.into_iter().map(|i| items[i].clone()).collect(),
        )))
    }

    // ===== write … to =====

    pub(crate) fn write_data(&mut self, w: &'p WriteData, span: Span) -> R<()> {
        let Value::Text(path) = self.expr(&w.path)? else {
            return Err(internal(w.path.span));
        };
        let items = self.list_of(&w.value)?;
        let written = Path::new(&*path);
        let full: PathBuf = if written.is_absolute() {
            written.to_path_buf()
        } else if w.folder.is_empty() {
            self.data_dir.join(&*path)
        } else {
            self.data_dir.join(format!("{}/{path}", w.folder))
        };
        let place = w.place.as_ref().map(|(kind, name)| match kind {
            ReadPlace::Sheet => Place::Sheet(name),
            _ => Place::Table(name),
        });

        // The kind of each item: from the type checker, or else from the first item.
        let kind = w.item_kind.get().cloned().or_else(|| {
            items.iter().find_map(|v| match v {
                Value::Record(r) => Some(TypeKind::Named(r.name.to_string())),
                Value::Missing => None,
                other => single_kind(other),
            })
        });
        let kind = match kind {
            Some(TypeKind::Maybe(inner)) => inner.kind,
            Some(k) => k,
            None => TypeKind::Text,
        };
        let (columns, rows) = match &kind {
            TypeKind::Named(name) if self.records.contains_key(name.as_str()) => {
                let fields = self.records[name.as_str()];
                let columns: Vec<(String, Kind)> = fields
                    .iter()
                    .map(|f| (f.name.text.clone(), column_kind(&f.ty.kind)))
                    .collect();
                let mut rows = Vec::with_capacity(items.len());
                for item in items.iter() {
                    let Value::Record(r) = item else {
                        return Err(internal(w.value.span));
                    };
                    let mut row = Vec::with_capacity(fields.len());
                    for f in fields {
                        let v = r.get(&f.name.text).ok_or_else(|| internal(w.value.span))?;
                        row.push(out(v).ok_or_else(|| internal(w.value.span))?);
                    }
                    rows.push(row);
                }
                (columns, rows)
            }
            single => {
                let name = w.column.clone().unwrap_or_else(|| "value".into());
                let mut rows = Vec::with_capacity(items.len());
                for item in items.iter() {
                    rows.push(vec![out(item).ok_or_else(|| internal(w.value.span))?]);
                }
                (vec![(name, column_kind(single))], rows)
            }
        };
        doll_data::write(&full, place, &columns, &rows).map_err(|reason| problem(reason, span))
    }
}

/// The kind of a single value, for a list written without the type checker.
fn single_kind(v: &Value) -> Option<TypeKind> {
    Some(match v {
        Value::Decimal(_) => TypeKind::Decimal,
        Value::Whole(_) => TypeKind::Whole,
        Value::Approx(_) => TypeKind::Approximate,
        Value::Money(..) => TypeKind::Money,
        Value::Percent(_) => TypeKind::Percent,
        Value::Text(_) | Value::Choice(_) => TypeKind::Text,
        Value::YesNo(_) => TypeKind::YesNo,
        Value::Date(_) => TypeKind::Date,
        Value::Time(_) => TypeKind::Time,
        _ => return None,
    })
}

fn column_kind(kind: &TypeKind) -> Kind {
    match kind {
        TypeKind::Maybe(inner) => column_kind(&inner.kind),
        TypeKind::Decimal | TypeKind::Money => Kind::Decimal,
        TypeKind::Whole => Kind::Whole,
        TypeKind::Approximate => Kind::Approximate,
        TypeKind::Percent => Kind::Percent,
        TypeKind::YesNo => Kind::YesNo,
        TypeKind::Date => Kind::Date,
        _ => Kind::Text,
    }
}

/// One value as a cell, written exactly as `show` writes it.
fn out(v: &Value) -> Option<Out> {
    Some(match v {
        Value::Missing => Out::Empty,
        Value::Decimal(d) => Out::Decimal(d.to_plain(0)),
        Value::Whole(n) => Out::Whole(*n),
        Value::Approx(x) => Out::Approximate(*x),
        Value::Money(d, c) => Out::Decimal(d.to_plain(minor_units(c))),
        Value::Percent(d) => Out::Percent {
            points: d.times_100().to_plain(0),
            fraction: d.to_plain(0),
        },
        Value::Text(t) => Out::Text(t.to_string()),
        Value::Choice(c) => Out::Text(doll_syntax::display_name(c)),
        Value::YesNo(b) => Out::YesNo(*b),
        // Exact to the nanosecond, as ISO 8601 text in UTC.
        Value::Time(t) => Out::Text(doll_syntax::time::format_utc(*t)),
        Value::Date(days) => {
            let (y, m, d) = dates::to_civil(*days);
            Out::Date(y, m, d)
        }
        Value::Jet(j) => return out(&j.value),
        _ => return None,
    })
}
