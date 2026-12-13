//! Writes tables for `write … to` in Doll programs: CSV and TSV text, Excel workbooks
//! (.xlsx) and SQLite databases.
//!
//! No digit is ever lost. Text files hold numbers exactly as Doll shows them. Excel holds
//! numbers in binary, so a number Excel can't hold exactly is written as text instead.
//! SQLite holds decimals as text, which SQL still calculates with.
//!
//! Every file is written in full or not at all: text files and workbooks are written to a
//! temporary file first and then moved into place, and a database table is replaced in
//! one transaction.

use crate::{Format, Place, plain_number};
use std::path::{Path, PathBuf};

/// What a column holds, so a database column gets the right type even when it is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Decimal,
    Whole,
    Approximate,
    Percent,
    YesNo,
    Date,
}

/// One value to write.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Empty,
    Text(String),
    /// Exact digits, as Doll shows the number: `1234.50`.
    Decimal(String),
    Whole(i64),
    Approximate(f64),
    /// A percentage: its percentage points (`8.25`) and its fraction (`0.0825`), both
    /// exact.
    Percent {
        points: String,
        fraction: String,
    },
    YesNo(bool),
    Date(i32, u32, u32),
}

/// Writes `rows` under `columns` to `path`, replacing the file, or in a database only
/// the table. The error is a sentence for people.
pub fn write(
    path: &Path,
    place: Option<Place>,
    columns: &[(String, Kind)],
    rows: &[Vec<Out>],
) -> Result<(), String> {
    let shown = path.display();
    let format = Format::of(path).ok_or_else(|| {
        format!("Doll can't write {shown}: it writes .csv, .tsv, .xlsx, .db and .sqlite files.")
    })?;
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("Can't make the folder {}: {e}.", folder.display()))?;
    }
    match (format, place) {
        (Format::Csv, None) => text_table(path, b',', columns, rows),
        (Format::Tsv, None) => text_table(path, b'\t', columns, rows),
        (Format::Spreadsheet, place @ (None | Some(Place::Sheet(_)))) => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext != "xlsx" {
                return Err(format!(
                    "Doll can't write {shown}: it writes spreadsheets as .xlsx files."
                ));
            }
            let sheet = match place {
                Some(Place::Sheet(s)) => s,
                _ => "Sheet1",
            };
            workbook(path, sheet, columns, rows)
        }
        (Format::Database, Some(Place::Table(table))) => database(path, table, columns, rows),
        (Format::Database, _) => Err(format!(
            "Say which table of {shown} to fill: `table \"name\"`."
        )),
        (_, Some(p)) => Err(format!(
            "{shown} has no {}.",
            match p {
                Place::Sheet(_) => "sheets",
                Place::Table(_) => "tables",
                Place::Query(_) => "queries",
            }
        )),
    }
}

/// A file next to `path` to write first, then move into place.
fn temporary(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".doll-writing");
    path.with_file_name(name)
}

/// Moves the finished temporary file over `path`.
fn finish(temp: &Path, path: &Path) -> Result<(), String> {
    std::fs::rename(temp, path).map_err(|e| {
        let _ = std::fs::remove_file(temp);
        format!("Can't write {}: {e}.", path.display())
    })
}

// ===== CSV and TSV =====

/// A cell of a text table, quoted when it holds the separator, a quote, a line break or
/// spaces at either end.
fn text_cell(s: &str, delimiter: u8) -> String {
    let needs_quotes = s
        .bytes()
        .any(|b| b == delimiter || b == b'"' || b == b'\n' || b == b'\r')
        || s.starts_with(' ')
        || s.ends_with(' ');
    if needs_quotes {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn shown_value(v: &Out) -> String {
    match v {
        Out::Empty => String::new(),
        Out::Text(t) => t.clone(),
        Out::Decimal(d) => d.clone(),
        Out::Whole(n) => n.to_string(),
        Out::Approximate(x) => format!("{x}"),
        Out::Percent { points, .. } => format!("{points}%"),
        Out::YesNo(b) => if *b { "yes" } else { "no" }.into(),
        Out::Date(y, m, d) => format!("{y:04}-{m:02}-{d:02}"),
    }
}

fn text_table(
    path: &Path,
    delimiter: u8,
    columns: &[(String, Kind)],
    rows: &[Vec<Out>],
) -> Result<(), String> {
    let sep = (delimiter as char).to_string();
    let mut out = String::new();
    let header: Vec<String> = columns
        .iter()
        .map(|(name, _)| text_cell(name, delimiter))
        .collect();
    out.push_str(&header.join(&sep));
    out.push('\n');
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| text_cell(&shown_value(v), delimiter))
            .collect();
        out.push_str(&cells.join(&sep));
        out.push('\n');
    }
    // Excel opens a CSV file as UTF-8 only when it starts with a byte order mark, so
    // one is added when the text needs it.
    if !out.is_ascii() {
        out.insert(0, '\u{feff}');
    }
    let temp = temporary(path);
    std::fs::write(&temp, out).map_err(|e| format!("Can't write {}: {e}.", path.display()))?;
    finish(&temp, path)
}

// ===== Excel =====

/// Exact digits without trailing zeros after the point, for comparing numbers.
fn trimmed(digits: &str) -> String {
    let t = if digits.contains('.') {
        digits.trim_end_matches('0').trim_end_matches('.')
    } else {
        digits
    };
    match t {
        "-0" | "" => "0".into(),
        other => other.to_string(),
    }
}

/// The number as Excel holds it, if Excel holds it exactly.
fn exact_float(digits: &str) -> Option<f64> {
    let x: f64 = digits.parse().ok()?;
    (plain_number(x)? == trimmed(digits)).then_some(x)
}

/// The places after the point in exact digits.
fn places(digits: &str) -> usize {
    digits.split_once('.').map_or(0, |(_, f)| f.len())
}

fn number_format(places: usize, suffix: &str) -> String {
    if places == 0 {
        format!("0{suffix}")
    } else {
        format!("0.{}{suffix}", "0".repeat(places))
    }
}

fn workbook(
    path: &Path,
    sheet: &str,
    columns: &[(String, Kind)],
    rows: &[Vec<Out>],
) -> Result<(), String> {
    use rust_xlsxwriter::{ExcelDateTime, Format as Style, Workbook};
    let shown = path.display();
    // Writing makes a new workbook, so refuse to drop sheets that are already there.
    if path.exists() {
        use calamine::{Reader, open_workbook_auto};
        let book = open_workbook_auto(path).map_err(|e| {
            format!("{shown} is already there and isn't a workbook Doll can read ({e}), so Doll won't replace it.")
        })?;
        let others: Vec<String> = book
            .sheet_names()
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(sheet))
            .collect();
        if !others.is_empty() {
            return Err(format!(
                "{shown} also has the sheet{} {}, which writing would remove; write to a new file.",
                if others.len() == 1 { "" } else { "s" },
                others
                    .iter()
                    .map(|n| format!("\"{n}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    const MAX_ROWS: usize = 1_048_575;
    if rows.len() > MAX_ROWS {
        return Err(format!(
            "{} rows don't fit in a sheet, which holds {MAX_ROWS} under its header; write a .csv or .db file instead.",
            rows.len()
        ));
    }
    if columns.len() > 16_384 {
        return Err("A sheet holds at most 16384 columns.".into());
    }
    let err = |e: rust_xlsxwriter::XlsxError| format!("Can't write {shown}: {e}.");
    let mut book = Workbook::new();
    let ws = book.add_worksheet();
    ws.set_name(sheet)
        .map_err(|e| format!("\"{sheet}\" can't name a sheet: {e}."))?;
    let bold = Style::new().set_bold();
    for (c, (name, _)) in columns.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, name, &bold)
            .map_err(err)?;
    }
    ws.set_freeze_panes(1, 0).map_err(err)?;
    let date_style = Style::new().set_num_format("yyyy-mm-dd");
    for (r, row) in rows.iter().enumerate() {
        let r = (r + 1) as u32;
        for (c, v) in row.iter().enumerate() {
            let c = c as u16;
            match v {
                Out::Empty => {}
                Out::Text(t) => {
                    ws.write_string(r, c, t).map_err(err)?;
                }
                Out::Decimal(d) => match exact_float(d) {
                    Some(x) => {
                        let style = Style::new().set_num_format(number_format(places(d), ""));
                        ws.write_number_with_format(r, c, x, &style).map_err(err)?;
                    }
                    None => {
                        ws.write_string(r, c, d).map_err(err)?;
                    }
                },
                Out::Whole(n) => {
                    if n.unsigned_abs() <= 1 << 53 {
                        ws.write_number(r, c, *n as f64).map_err(err)?;
                    } else {
                        ws.write_string(r, c, n.to_string()).map_err(err)?;
                    }
                }
                Out::Approximate(x) => {
                    ws.write_number(r, c, *x).map_err(err)?;
                }
                Out::Percent { points, fraction } => match exact_float(fraction) {
                    Some(x) => {
                        let style = Style::new().set_num_format(number_format(places(points), "%"));
                        ws.write_number_with_format(r, c, x, &style).map_err(err)?;
                    }
                    None => {
                        ws.write_string(r, c, format!("{points}%")).map_err(err)?;
                    }
                },
                Out::YesNo(b) => {
                    ws.write_boolean(r, c, *b).map_err(err)?;
                }
                Out::Date(y, m, d) => {
                    let date =
                        ExcelDateTime::from_ymd(*y as u16, *m as u8, *d as u8).map_err(|e| {
                            format!("{y:04}-{m:02}-{d:02} can't go in a workbook: {e}.")
                        })?;
                    ws.write_datetime_with_format(r, c, &date, &date_style)
                        .map_err(err)?;
                }
            }
        }
    }
    ws.autofit();
    let temp = temporary(path);
    book.save(&temp).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        err(e)
    })?;
    finish(&temp, path)
}

// ===== SQLite =====

fn quoted_name(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn database(
    path: &Path,
    table: &str,
    columns: &[(String, Kind)],
    rows: &[Vec<Out>],
) -> Result<(), String> {
    use rusqlite::types::Value as Sql;
    use rusqlite::{Connection, params_from_iter};
    let shown = path.display();
    let err = |e: rusqlite::Error| format!("Can't write table \"{table}\" of {shown}: {e}.");
    let mut conn =
        Connection::open(path).map_err(|e| format!("Can't open the database {shown}: {e}."))?;
    let tx = conn.transaction().map_err(err)?;
    let is_view: bool = tx
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'view' AND name = ?1 COLLATE NOCASE",
            [table],
            |r| r.get::<_, i64>(0),
        )
        .map_err(err)?
        > 0;
    if is_view {
        return Err(format!(
            "\"{table}\" in {shown} is a view, which Doll won't replace; write to another table."
        ));
    }
    let definition: Vec<String> = columns
        .iter()
        .map(|(name, kind)| {
            let ty = match kind {
                Kind::Whole | Kind::YesNo => "INTEGER",
                Kind::Approximate => "REAL",
                // Decimals stay exact as text; SQL still calculates with them.
                _ => "TEXT",
            };
            format!("{} {ty}", quoted_name(name))
        })
        .collect();
    tx.execute_batch(&format!(
        "DROP TABLE IF EXISTS {t}; CREATE TABLE {t} ({});",
        definition.join(", "),
        t = quoted_name(table)
    ))
    .map_err(err)?;
    {
        let marks = vec!["?"; columns.len()].join(", ");
        let mut insert = tx
            .prepare(&format!(
                "INSERT INTO {} VALUES ({marks})",
                quoted_name(table)
            ))
            .map_err(err)?;
        for row in rows {
            let values = row.iter().map(|v| match v {
                Out::Empty => Sql::Null,
                Out::Text(t) => Sql::Text(t.clone()),
                Out::Decimal(d) => Sql::Text(d.clone()),
                Out::Whole(n) => Sql::Integer(*n),
                Out::Approximate(x) => Sql::Real(*x),
                Out::Percent { fraction, .. } => Sql::Text(fraction.clone()),
                Out::YesNo(b) => Sql::Integer(i64::from(*b)),
                Out::Date(y, m, d) => Sql::Text(format!("{y:04}-{m:02}-{d:02}")),
            });
            insert.execute(params_from_iter(values)).map_err(err)?;
        }
    }
    tx.commit().map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_cells_are_quoted_only_when_needed() {
        assert_eq!(text_cell("plain", b','), "plain");
        assert_eq!(text_cell("Rivera, A.", b','), "\"Rivera, A.\"");
        assert_eq!(text_cell("said \"hi\"", b','), "\"said \"\"hi\"\"\"");
        assert_eq!(text_cell("a,b", b'\t'), "a,b");
        assert_eq!(text_cell(" padded", b','), "\" padded\"");
    }

    #[test]
    fn excel_gets_numbers_only_when_they_are_exact() {
        assert_eq!(exact_float("1234.50"), Some(1234.5));
        assert_eq!(exact_float("0.1"), Some(0.1));
        assert_eq!(exact_float("-0.00"), Some(-0.0));
        // 17 significant digits: Excel would round them.
        assert_eq!(exact_float("12345678901234567"), None);
        assert_eq!(exact_float("0.12345678901234567"), None);
        assert_eq!(number_format(2, ""), "0.00");
        assert_eq!(number_format(0, "%"), "0%");
    }
}
