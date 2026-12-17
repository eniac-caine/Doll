//! `read from` (Doll 0.5): turns the cells of a table into Doll values of the kinds the
//! program declares. Anything that doesn't fit makes the phrase fail with a reason that
//! names the file, the row and the column, so `or stop` and `or else` handle it.

use crate::decimal::Dec;
use crate::value::{Record, Value};
use crate::{Interp, R, dates, internal};
use doll_data::{Cell, Place, Table};
use doll_syntax::Span;
use doll_syntax::ast::{ReadData, ReadPlace, TypeKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A column name or field name in a form that matches loosely: `Customer Name`,
/// `customer-name` and `customer_name` are the same.
fn key(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

/// Plain digits for a written number: `1,234.50`, `+3`, `(12.5)` (a negative amount, as
/// accountants write it) and `-0.25` are numbers; `1,23` isn't.
fn number_text(s: &str) -> Option<String> {
    let s = s.trim();
    let (negative, body) =
        if let Some(inner) = s.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            (true, inner.trim())
        } else if let Some(rest) = s.strip_prefix('-') {
            (true, rest.trim_start())
        } else if let Some(rest) = s.strip_prefix('+') {
            (false, rest.trim_start())
        } else {
            (false, s)
        };
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    // Thousands separators must group digits in threes.
    let int = if int.contains(',') {
        let groups: Vec<&str> = int.split(',').collect();
        let ok = !groups[0].is_empty()
            && groups[0].len() <= 3
            && groups[1..].iter().all(|g| g.len() == 3);
        if !ok {
            return None;
        }
        groups.concat()
    } else {
        int.to_string()
    };
    let int = if int.is_empty() && frac.is_some() {
        "0".to_string()
    } else {
        int
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&int);
    if let Some(f) = frac {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out.push('.');
        out.push_str(f);
    }
    Some(out)
}

fn decimal(s: &str) -> Option<Dec> {
    // A number with more than 34 significant digits isn't read: it would be rounded.
    Dec::parse_exact(&number_text(s)?)
}

/// The currencies a symbol can stand for.
fn symbol_fits(symbol: char, currency: &str) -> bool {
    match symbol {
        '$' => currency.ends_with('D') || currency == "MXN",
        '€' => currency == "EUR",
        '£' => currency == "GBP",
        '¥' => currency == "JPY" || currency == "CNY",
        '₹' => currency == "INR",
        _ => false,
    }
}

/// Reads an amount such as `1,234.50`, `USD 1234.50`, `1234.50 USD`, `-$12` or
/// `($12.00)` in `currency`.
fn money(s: &str, currency: &str) -> Result<Dec, String> {
    let shown = s.trim();
    let mut t = shown;
    let mut negative = false;
    if let Some(inner) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        negative = true;
        t = inner.trim();
    }
    let is_code = |c: &str| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase());
    let mut code: Option<&str> = None;
    if t.len() > 3 && t.is_char_boundary(t.len() - 3) && is_code(&t[t.len() - 3..]) {
        code = Some(&t[t.len() - 3..]);
        t = t[..t.len() - 3].trim_end();
    } else if t.len() > 3 && t.is_char_boundary(3) && is_code(&t[..3]) {
        code = Some(&t[..3]);
        t = t[3..].trim_start();
    }
    if let Some(c) = code
        && c != currency
    {
        return Err(format!("\"{shown}\" is in {c}, not {currency}"));
    }
    if let Some(rest) = t.strip_prefix('-') {
        negative = !negative;
        t = rest.trim_start();
    }
    if let Some(symbol) = t.chars().next().filter(|c| "$€£¥₹".contains(*c)) {
        if !symbol_fits(symbol, currency) {
            return Err(format!("\"{shown}\" isn't an amount in {currency}"));
        }
        t = t[symbol.len_utf8()..].trim_start();
    }
    let d = decimal(t).ok_or_else(|| format!("\"{shown}\" isn't an amount"))?;
    Ok(if negative { d.negate() } else { d })
}

fn yes_no(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "yes" | "y" | "true" | "t" | "1" => Some(true),
        "no" | "n" | "false" | "f" | "0" => Some(false),
        _ => None,
    }
}

/// A date written `2026-12-03`, perhaps with a time after it, which is ignored.
fn date(s: &str) -> Option<i64> {
    let s = s.trim();
    let head = s.get(0..10)?;
    let rest = &s[10..];
    if !(rest.is_empty() || rest.starts_with('T') || rest.starts_with(' ')) {
        return None;
    }
    let b = head.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year: i32 = head[0..4].parse().ok()?;
    let month: u32 = head[5..7].parse().ok()?;
    let day: u32 = head[8..10].parse().ok()?;
    valid_date(year, month, day)
}

fn valid_date(year: i32, month: u32, day: u32) -> Option<i64> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    let days = dates::from_civil(year, month, day);
    (dates::to_civil(days) == (year, month, day)).then_some(days)
}

/// How a cell reads, for messages.
fn shown(cell: &Cell) -> String {
    match cell {
        Cell::Empty => "an empty cell".into(),
        Cell::Text(t) => format!("\"{}\"", t.trim()),
        Cell::Number(n) => n.clone(),
        Cell::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Cell::Date(y, m, d) => format!("{y:04}-{m:02}-{d:02}"),
    }
}

impl<'p> Interp<'p, '_> {
    pub(crate) fn read_data(&mut self, r: &'p ReadData, span: Span) -> R<Value> {
        let Value::Text(path) = self.expr(&r.path)? else {
            return Err(internal(span));
        };
        let written = Path::new(&*path);
        let full: PathBuf = if written.is_absolute() {
            written.to_path_buf()
        } else if r.folder.is_empty() {
            self.data_dir.join(&*path)
        } else {
            self.data_dir.join(format!("{}/{path}", r.folder))
        };
        let place = r.place.as_ref().map(|(kind, name)| match kind {
            ReadPlace::Sheet => Place::Sheet(name),
            ReadPlace::Table => Place::Table(name),
            ReadPlace::Query => Place::Query(name),
        });
        let table = match doll_data::read(&full, place) {
            Ok(t) => t,
            Err(reason) => return Ok(Value::Failed(reason.into())),
        };
        let file = full.display().to_string();
        let result = match &r.ty.kind {
            TypeKind::Named(name) if self.records.contains_key(name.as_str()) => {
                self.read_records(&table, name, r.currency.as_deref(), &file)
            }
            kind => read_column(&table, kind, r, &file, self),
        };
        Ok(match result {
            Ok(items) => Value::List(Arc::new(items)),
            Err(reason) => Value::Failed(reason.into()),
        })
    }

    fn read_records(
        &self,
        table: &Table,
        record: &str,
        currency: Option<&str>,
        file: &str,
    ) -> Result<Vec<Value>, String> {
        let fields = self.records[record];
        let shown_record = doll_syntax::display_name(record);
        // Which column fills each field.
        let mut columns = Vec::with_capacity(fields.len());
        for field in fields {
            let want = key(&field.name.text);
            let found: Vec<usize> = table
                .columns
                .iter()
                .enumerate()
                .filter(|(_, c)| key(c) == want)
                .map(|(i, _)| i)
                .collect();
            match found.as_slice() {
                [one] => columns.push(Some(*one)),
                [] if matches!(field.ty.kind, TypeKind::Maybe(_)) => columns.push(None),
                [] => {
                    return Err(format!(
                        "{file} has no column for field `{}` of `{shown_record}`; its columns are {}.",
                        field.name.text,
                        list(&table.columns)
                    ));
                }
                many => {
                    return Err(format!(
                        "{file} has {} columns for field `{}`: {}.",
                        many.len(),
                        field.name.text,
                        list(
                            &many
                                .iter()
                                .map(|i| table.columns[*i].clone())
                                .collect::<Vec<_>>()
                        )
                    ));
                }
            }
        }
        let mut out = Vec::with_capacity(table.rows.len());
        for row in &table.rows {
            let mut values = Vec::with_capacity(fields.len());
            for (field, column) in fields.iter().zip(&columns) {
                let cell = column
                    .and_then(|c| row.cells.get(c))
                    .unwrap_or(&Cell::Empty);
                let where_ = || match column {
                    Some(c) => {
                        format!("{file}, row {}, column `{}`", row.number, table.columns[*c])
                    }
                    None => format!("{file}, row {}", row.number),
                };
                let v = self
                    .cell_value(cell, &field.ty.kind, currency)
                    .and_then(|v| fixed(v, field.ty.decimals))
                    .map_err(|why| format!("{}: {why}.", where_()))?;
                values.push((Arc::from(field.name.text.as_str()), v));
            }
            out.push(Value::Record(Arc::new(Record {
                name: Arc::from(record),
                fields: values,
            })));
        }
        Ok(out)
    }

    /// One cell as a value of `kind`. The error says why it doesn't fit.
    fn cell_value(
        &self,
        cell: &Cell,
        kind: &TypeKind,
        currency: Option<&str>,
    ) -> Result<Value, String> {
        if let TypeKind::Maybe(inner) = kind {
            return match cell {
                Cell::Empty => Ok(Value::Missing),
                c => self.cell_value(c, &inner.kind, currency),
            };
        }
        let text = match cell {
            Cell::Empty => {
                return Err(
                    "the cell is empty; if a value may be left out, declare it `… or missing`"
                        .into(),
                );
            }
            Cell::Text(t) => t.as_str(),
            Cell::Number(n) => n.as_str(),
            Cell::Bool(_) | Cell::Date(..) => "",
        };
        let not_a = |what: &str| format!("{} isn't {what}", shown(cell));
        Ok(match kind {
            TypeKind::Decimal => match cell {
                Cell::Text(_) | Cell::Number(_) => {
                    Value::Decimal(decimal(text).ok_or_else(|| not_a("a number"))?)
                }
                _ => return Err(not_a("a number")),
            },
            TypeKind::Whole => {
                let d = match cell {
                    Cell::Text(_) | Cell::Number(_) => decimal(text),
                    _ => None,
                }
                .ok_or_else(|| not_a("a whole number"))?;
                match d.is_integer().then(|| d.to_i64()).flatten() {
                    Some(n) => Value::Whole(n),
                    None => return Err(not_a("a whole number")),
                }
            }
            TypeKind::Approximate => {
                let x = match cell {
                    Cell::Text(_) | Cell::Number(_) => {
                        number_text(text).and_then(|t| t.parse::<f64>().ok())
                    }
                    _ => None,
                }
                .filter(|x| x.is_finite())
                .ok_or_else(|| not_a("a number"))?;
                Value::Approx(x)
            }
            TypeKind::Money => {
                let currency = currency.unwrap_or("");
                let d = match cell {
                    Cell::Text(_) | Cell::Number(_) => money(text, currency)?,
                    _ => return Err(not_a("an amount")),
                };
                Value::Money(d, Arc::from(currency))
            }
            TypeKind::Percent => {
                let d = match cell {
                    Cell::Text(t) if t.trim().ends_with('%') => {
                        let t = t.trim().trim_end_matches('%');
                        decimal(t).map(Dec::div_100)
                    }
                    // A plain number is a fraction, as spreadsheets store 8% as 0.08.
                    Cell::Text(_) | Cell::Number(_) => decimal(text),
                    _ => None,
                }
                .ok_or_else(|| not_a("a percentage"))?;
                Value::Percent(d)
            }
            TypeKind::Text => Value::Text(Arc::from(match cell {
                Cell::Text(t) => t.clone(),
                other => shown(other),
            })),
            TypeKind::YesNo => match cell {
                Cell::Bool(b) => Value::YesNo(*b),
                Cell::Text(_) | Cell::Number(_) => {
                    Value::YesNo(yes_no(text).ok_or_else(|| not_a("yes or no"))?)
                }
                _ => return Err(not_a("yes or no")),
            },
            TypeKind::Date => match cell {
                Cell::Date(y, m, d) => {
                    Value::Date(valid_date(*y, *m, *d).ok_or_else(|| not_a("a date"))?)
                }
                Cell::Text(_) => Value::Date(date(text).ok_or_else(|| {
                    format!(
                        "{} isn't a date written year-month-day, such as 2026-12-03",
                        shown(cell)
                    )
                })?),
                _ => return Err(not_a("a date")),
            },
            TypeKind::Time => match cell {
                Cell::Text(t) => Value::Time(doll_syntax::time::parse_iso(t).ok_or_else(|| {
                    format!(
                        "{} isn't a time written with its zone offset, such as 2026-12-13T14:30:00Z",
                        shown(cell)
                    )
                })?),
                _ => {
                    return Err(format!(
                        "{} isn't a time; times are read from text such as 2026-12-13T14:30:00Z",
                        shown(cell)
                    ));
                }
            },
            TypeKind::Named(choice) => {
                let options = self.choices.get(choice.as_str()).copied().unwrap_or(&[]);
                let want = key(text);
                let found = match cell {
                    Cell::Text(_) => options
                        .iter()
                        .find(|o| key(&doll_syntax::display_name(&o.text)) == want),
                    _ => None,
                };
                match found {
                    Some(o) => Value::Choice(Arc::from(o.text.as_str())),
                    None => {
                        let names: Vec<String> = options
                            .iter()
                            .map(|o| doll_syntax::display_name(&o.text))
                            .collect();
                        return Err(format!(
                            "{} isn't an option of `{}`; the options are {}",
                            shown(cell),
                            doll_syntax::display_name(choice),
                            names.join(", ")
                        ));
                    }
                }
            }
            _ => return Err("this kind can't be read from data".into()),
        })
    }
}

/// A single kind, one value per row, from one column.
fn read_column(
    table: &Table,
    kind: &TypeKind,
    r: &ReadData,
    file: &str,
    interp: &Interp<'_, '_>,
) -> Result<Vec<Value>, String> {
    let column = match &r.column {
        Some(name) => {
            let want = key(name);
            table
                .columns
                .iter()
                .position(|c| key(c) == want)
                .ok_or_else(|| {
                    format!(
                        "{file} has no column \"{name}\"; its columns are {}.",
                        list(&table.columns)
                    )
                })?
        }
        None if table.columns.len() == 1 => 0,
        None => {
            return Err(format!(
                "{file} has {} columns, so say which to read: `column \"{}\"`.",
                table.columns.len(),
                table.columns.first().map_or("", String::as_str)
            ));
        }
    };
    table
        .rows
        .iter()
        .map(|row| {
            let cell = row.cells.get(column).unwrap_or(&Cell::Empty);
            interp
                .cell_value(cell, kind, r.currency.as_deref())
                .and_then(|v| fixed(v, r.ty.decimals))
                .map_err(|why| {
                    format!(
                        "{file}, row {}, column `{}`: {why}.",
                        row.number, table.columns[column]
                    )
                })
        })
        .collect()
}

/// Applies `with N decimals`: the value must not need more places.
fn fixed(v: Value, places: Option<u32>) -> Result<Value, String> {
    let Some(n) = places else {
        return Ok(v);
    };
    let too_many = |s: String| format!("{s} has more than {n} decimals");
    Ok(match v {
        Value::Decimal(d) => Value::Decimal(d.fixed(n).ok_or_else(|| too_many(d.to_plain(0)))?),
        Value::Money(d, c) => match d.fixed(n) {
            Some(f) => Value::Money(f, c),
            None => return Err(too_many(format!("{} {c}", d.to_plain(0)))),
        },
        Value::Percent(d) => match d.times_100().fixed(n) {
            Some(f) => Value::Percent(f.div_100()),
            None => return Err(too_many(format!("{}%", d.times_100().to_plain(0)))),
        },
        other => other,
    })
}

fn list(names: &[String]) -> String {
    if names.is_empty() {
        return "none".into();
    }
    names
        .iter()
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_people_write_them() {
        assert_eq!(number_text("1,234.50").as_deref(), Some("1234.50"));
        assert_eq!(number_text("(12.5)").as_deref(), Some("-12.5"));
        assert_eq!(number_text(" +3 ").as_deref(), Some("3"));
        assert_eq!(number_text(".5").as_deref(), Some("0.5"));
        assert_eq!(number_text("1,23"), None);
        assert_eq!(number_text("12a"), None);
        assert_eq!(number_text("1."), None);
    }

    #[test]
    fn amounts() {
        let d = |s: &str| money(s, "USD").map(|d| d.to_plain(2));
        assert_eq!(d("USD 1,200.50").as_deref(), Ok("1200.50"));
        assert_eq!(d("1200.50 USD").as_deref(), Ok("1200.50"));
        assert_eq!(d("-$12").as_deref(), Ok("-12.00"));
        assert_eq!(d("($12.00)").as_deref(), Ok("-12.00"));
        assert!(d("12 EUR").unwrap_err().contains("is in EUR"));
        assert!(d("€12").unwrap_err().contains("isn't an amount in USD"));
    }

    #[test]
    fn keys_and_dates() {
        assert_eq!(key("Customer Name"), "customer_name");
        assert_eq!(key(" amount (USD) "), "amount_usd");
        assert!(date("2026-02-29").is_none());
        assert!(date("2028-02-29").is_some());
        assert!(date("2026-12-03T10:00:00").is_some());
        assert!(date("03/12/2026").is_none());
    }
}
