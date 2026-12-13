//! Reads tables of data for `read from` in Doll programs: CSV and TSV text files,
//! spreadsheets (Excel and OpenDocument) and SQLite databases. Writes them for
//! `write … to` (see [`write()`]).
//!
//! Every format becomes the same [`Table`]: column names and rows of [`Cell`]s. Numbers
//! are kept as decimal text, so the interpreter turns them into exact decimals and no
//! digit is lost on the way. The interpreter decides what each cell must be.

mod csv;
mod write;

pub use write::{Kind, Out, write};

use std::path::Path;

/// One value of a table, before the program says what kind it should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Text(String),
    /// A number stored as a number, written as plain decimal digits: `-1234.5`.
    Number(String),
    Bool(bool),
    /// A date stored as a date: year, month, day.
    Date(i32, u32, u32),
}

/// One row, with the number people see for it: the line of a CSV file or the row of a
/// spreadsheet (the header is row 1), or the position in a query's results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub number: usize,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

/// Where in a file the data is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    Sheet(&'a str),
    Table(&'a str),
    Query(&'a str),
}

/// What kind of file a path is, from its ending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Csv,
    Tsv,
    Spreadsheet,
    Database,
}

impl Format {
    pub fn of(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "csv" => Format::Csv,
            "tsv" => Format::Tsv,
            "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => Format::Spreadsheet,
            "db" | "sqlite" | "sqlite3" => Format::Database,
            _ => return None,
        })
    }
}

/// Reads the table at `path`. The error is a sentence for people.
pub fn read(path: &Path, place: Option<Place>) -> Result<Table, String> {
    let shown = path.display();
    let format = Format::of(path).ok_or_else(|| {
        format!("Doll can't read {shown}: it reads .csv, .tsv, .xlsx, .xls, .ods, .db and .sqlite files.")
    })?;
    if !path.exists() {
        return Err(format!("There is no file {shown}."));
    }
    match (format, place) {
        (Format::Csv | Format::Tsv, None) => {
            let bytes = std::fs::read(path).map_err(|e| format!("Can't read {shown}: {e}."))?;
            let text = String::from_utf8(bytes)
                .map_err(|_| format!("{shown} isn't UTF-8 text; save it as CSV UTF-8."))?;
            let delimiter = if format == Format::Tsv { b'\t' } else { 0 };
            csv::parse(&text, delimiter).map_err(|e| format!("{shown}: {e}"))
        }
        (Format::Spreadsheet, None) => spreadsheet(path, None),
        (Format::Spreadsheet, Some(Place::Sheet(name))) => spreadsheet(path, Some(name)),
        (Format::Database, None) => database(path, None),
        (Format::Database, Some(p @ (Place::Table(_) | Place::Query(_)))) => {
            database(path, Some(p))
        }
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

/// Plain decimal digits for a number stored in binary, with at most 15 significant
/// digits: what a spreadsheet shows, so `0.1 + 0.2` reads as `0.3`.
pub fn plain_number(x: f64) -> Option<String> {
    if !x.is_finite() {
        return None;
    }
    if x == 0.0 {
        return Some("0".into());
    }
    let sci = format!("{:.14e}", x);
    let (mantissa, exponent) = sci.split_once('e')?;
    let exponent: i32 = exponent.parse().ok()?;
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    // The point goes after digit number `exponent + 1`.
    let point = exponent + 1;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if point <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-point) as usize));
        out.push_str(digits);
    } else if point as usize >= digits.len() {
        out.push_str(digits);
        out.extend(std::iter::repeat_n('0', point as usize - digits.len()));
    } else {
        out.push_str(&digits[..point as usize]);
        out.push('.');
        out.push_str(&digits[point as usize..]);
    }
    Some(out)
}

fn spreadsheet(path: &Path, sheet: Option<&str>) -> Result<Table, String> {
    use calamine::{Data, Reader, open_workbook_auto};
    let shown = path.display();
    let mut book = open_workbook_auto(path).map_err(|e| format!("Can't read {shown}: {e}."))?;
    let names = book.sheet_names();
    let name = match sheet {
        Some(s) => names
            .iter()
            .find(|n| n.as_str() == s)
            .or_else(|| names.iter().find(|n| n.eq_ignore_ascii_case(s)))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "{shown} has no sheet called \"{s}\"; its sheets are {}.",
                    quoted(&names)
                )
            })?,
        None => names
            .first()
            .cloned()
            .ok_or_else(|| format!("{shown} has no sheets."))?,
    };
    let range = book
        .worksheet_range(&name)
        .map_err(|e| format!("Can't read sheet \"{name}\" of {shown}: {e}."))?;
    let first_row = range.start().map_or(0, |(r, _)| r as usize);
    let mut rows = range.rows().enumerate();
    // The first row with anything in it holds the column names.
    let mut columns = Vec::new();
    for (_, row) in rows.by_ref() {
        if row.iter().all(|c| matches!(c, Data::Empty)) {
            continue;
        }
        columns = row
            .iter()
            .map(|c| match c {
                Data::Empty => String::new(),
                Data::Float(x) => plain_number(*x).unwrap_or_default(),
                other => other.to_string(),
            })
            .collect();
        break;
    }
    let mut out = Vec::new();
    for (i, row) in rows {
        let number = first_row + i + 1;
        let cells: Vec<Cell> = row
            .iter()
            .map(|c| match c {
                Data::Empty => Ok(Cell::Empty),
                Data::String(s) if s.trim().is_empty() => Ok(Cell::Empty),
                Data::String(s) => Ok(Cell::Text(s.clone())),
                Data::Int(n) => Ok(Cell::Number(n.to_string())),
                Data::Float(x) => Ok(plain_number(*x).map_or(Cell::Empty, Cell::Number)),
                Data::Bool(b) => Ok(Cell::Bool(*b)),
                Data::DateTime(d) if d.is_datetime() => {
                    let (y, m, day, ..) = d.to_ymd_hms_milli();
                    Ok(Cell::Date(y as i32, m as u32, day as u32))
                }
                Data::DateTime(d) => Ok(plain_number(d.as_f64()).map_or(Cell::Empty, Cell::Number)),
                Data::DateTimeIso(s) | Data::DurationIso(s) => Ok(Cell::Text(s.clone())),
                Data::Error(e) => Err(format!(
                    "{shown}, sheet \"{name}\", row {number}: a cell holds the spreadsheet error {e}."
                )),
            })
            .collect::<Result<_, _>>()?;
        if cells.iter().all(|c| *c == Cell::Empty) {
            continue;
        }
        out.push(Row { number, cells });
    }
    Ok(Table { columns, rows: out })
}

fn database(path: &Path, place: Option<Place>) -> Result<Table, String> {
    use rusqlite::types::ValueRef;
    use rusqlite::{Connection, OpenFlags};
    let shown = path.display();
    // Read-only: reading data never changes it.
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Can't open the database {shown}: {e}."))?;
    let tables = || -> Result<Vec<String>, String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY name")
            .map_err(|e| format!("Can't read the database {shown}: {e}."))?;
        stmt.query_map([], |row| row.get::<_, String>(0))
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("Can't read the database {shown}: {e}."))
    };
    let sql = match place {
        Some(Place::Query(q)) => q.to_string(),
        Some(Place::Table(t)) => {
            let names = tables()?;
            let found = names
                .iter()
                .find(|n| n.as_str() == t)
                .or_else(|| names.iter().find(|n| n.eq_ignore_ascii_case(t)))
                .ok_or_else(|| {
                    format!(
                        "{shown} has no table called \"{t}\"; its tables are {}.",
                        quoted(&names)
                    )
                })?;
            format!("SELECT * FROM \"{}\"", found.replace('"', "\"\""))
        }
        _ => {
            let names = tables()?;
            match names.as_slice() {
                [only] => format!("SELECT * FROM \"{}\"", only.replace('"', "\"\"")),
                [] => return Err(format!("The database {shown} has no tables.")),
                _ => {
                    return Err(format!(
                        "The database {shown} has {} tables, so say which: `table \"{}\"`, or give a `query`.",
                        names.len(),
                        names[0]
                    ));
                }
            }
        }
    };
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("The query on {shown} doesn't work: {e}."))?;
    if !stmt.readonly() {
        return Err("A query can only read data, not change it.".into());
    }
    let columns: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let width = columns.len();
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("The query on {shown} doesn't work: {e}."))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Can't read {shown}: {e}."))?
    {
        let number = out.len() + 1;
        let mut cells = Vec::with_capacity(width);
        for (i, column) in columns.iter().enumerate() {
            let v = row
                .get_ref(i)
                .map_err(|e| format!("Can't read {shown}: {e}."))?;
            cells.push(match v {
                ValueRef::Null => Cell::Empty,
                ValueRef::Integer(n) => Cell::Number(n.to_string()),
                // The shortest digits that give back the same number.
                ValueRef::Real(x) => {
                    if x.is_finite() {
                        Cell::Number(format!("{x}"))
                    } else {
                        Cell::Text(format!("{x}"))
                    }
                }
                ValueRef::Text(t) => {
                    let s = String::from_utf8_lossy(t).into_owned();
                    if s.trim().is_empty() {
                        Cell::Empty
                    } else {
                        Cell::Text(s)
                    }
                }
                ValueRef::Blob(_) => {
                    return Err(format!(
                        "{shown}, row {number}, column `{column}`: it holds binary data, which Doll can't read."
                    ));
                }
            });
        }
        out.push(Row { number, cells });
    }
    Ok(Table { columns, rows: out })
}

fn quoted(names: &[String]) -> String {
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
    fn spreadsheet_numbers_read_as_shown() {
        assert_eq!(plain_number(0.1 + 0.2).as_deref(), Some("0.3"));
        assert_eq!(plain_number(1234.5).as_deref(), Some("1234.5"));
        assert_eq!(plain_number(-0.000125).as_deref(), Some("-0.000125"));
        assert_eq!(plain_number(1e20).as_deref(), Some("100000000000000000000"));
        assert_eq!(plain_number(42.0).as_deref(), Some("42"));
        assert_eq!(plain_number(0.0).as_deref(), Some("0"));
        assert_eq!(plain_number(f64::NAN), None);
    }

    #[test]
    fn formats_come_from_the_ending() {
        assert_eq!(Format::of(Path::new("a/b.CSV")), Some(Format::Csv));
        assert_eq!(Format::of(Path::new("b.xlsx")), Some(Format::Spreadsheet));
        assert_eq!(Format::of(Path::new("b.sqlite3")), Some(Format::Database));
        assert_eq!(Format::of(Path::new("b.json")), None);
    }
}
