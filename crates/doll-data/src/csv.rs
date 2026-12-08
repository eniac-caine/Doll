//! CSV and TSV text, as in RFC 4180: quoted cells may hold the delimiter, line breaks
//! and doubled quotes (`""`).

use crate::{Cell, Row, Table};

/// Parses `text`. A `delimiter` of 0 means "find it": a comma, or a semicolon when the
/// first line has semicolons and no commas, as spreadsheets save in many countries.
pub(crate) fn parse(text: &str, delimiter: u8) -> Result<Table, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let delimiter = match delimiter {
        0 => {
            let first = text.lines().next().unwrap_or("");
            if !first.contains(',') && first.contains(';') {
                b';'
            } else {
                b','
            }
        }
        d => d,
    };
    let records = split(text, delimiter as char)?;
    let mut records = records.into_iter();
    let Some((_, header)) = records.next() else {
        return Ok(Table {
            columns: Vec::new(),
            rows: Vec::new(),
        });
    };
    let columns: Vec<String> = header
        .into_iter()
        .map(|(c, _)| c.trim().to_string())
        .collect();
    let mut rows = Vec::new();
    for (line, fields) in records {
        if fields.len() > columns.len() {
            return Err(format!(
                "line {line} has {} values, but the first line names only {} columns.",
                fields.len(),
                columns.len()
            ));
        }
        let cells = fields
            .into_iter()
            .map(|(value, _)| {
                if value.trim().is_empty() {
                    Cell::Empty
                } else {
                    Cell::Text(value)
                }
            })
            .collect();
        rows.push(Row {
            number: line,
            cells,
        });
    }
    Ok(Table { columns, rows })
}

/// Each record with the line it starts on, as (value, was quoted) pairs. Blank lines
/// are skipped.
type Record = (usize, Vec<(String, bool)>);

fn split(text: &str, delimiter: char) -> Result<Vec<Record>, String> {
    let mut records = Vec::new();
    let mut fields: Vec<(String, bool)> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut in_quotes = false;
    let mut line = 1;
    let mut start_line = 1;
    let mut chars = text.chars().peekable();
    let mut blank = true;
    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                '\r' => {}
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.trim().is_empty() && !quoted => {
                field.clear();
                in_quotes = true;
                quoted = true;
                blank = false;
            }
            '"' => {
                return Err(format!(
                    "line {line} has a `\"` in the middle of a value; put the whole value in quotes and double the quote: \"\"."
                ));
            }
            c if c == delimiter => {
                fields.push((std::mem::take(&mut field), quoted));
                quoted = false;
                blank = false;
            }
            '\r' => {}
            '\n' => {
                if !blank || !field.trim().is_empty() {
                    fields.push((std::mem::take(&mut field), quoted));
                    records.push((start_line, std::mem::take(&mut fields)));
                }
                field.clear();
                quoted = false;
                blank = true;
                line += 1;
                start_line = line;
            }
            c => {
                if quoted {
                    if !c.is_whitespace() {
                        return Err(format!(
                            "line {line} has text after a quoted value; put the whole value in the quotes."
                        ));
                    }
                } else {
                    field.push(c);
                    blank = false;
                }
            }
        }
    }
    if in_quotes {
        return Err(format!(
            "the quote that opens a value on line {start_line} is never closed."
        ));
    }
    if !blank || !field.trim().is_empty() {
        fields.push((field, quoted));
        records.push((start_line, fields));
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(c: &Cell) -> &str {
        match c {
            Cell::Text(t) => t,
            Cell::Empty => "",
            _ => "?",
        }
    }

    #[test]
    fn quotes_commas_and_lines() {
        let t = parse(
            "\u{feff}name,amount,note\r\n\"Rivera, A.\",\"1,200.50\",\"said \"\"hi\"\"\"\r\n\r\nChen,30,\"two\nlines\"\nOkafor,,\n",
            0,
        )
        .unwrap();
        assert_eq!(t.columns, ["name", "amount", "note"]);
        assert_eq!(t.rows.len(), 3);
        let r: Vec<&str> = t.rows[0].cells.iter().map(text).collect();
        assert_eq!(r, ["Rivera, A.", "1,200.50", "said \"hi\""]);
        assert_eq!(t.rows[1].number, 4);
        assert_eq!(text(&t.rows[1].cells[2]), "two\nlines");
        assert_eq!(t.rows[2].number, 6);
        assert_eq!(t.rows[2].cells[1], Cell::Empty);
    }

    #[test]
    fn semicolons_and_tabs() {
        let t = parse("a;b\n1,5;2\n", 0).unwrap();
        assert_eq!(t.columns, ["a", "b"]);
        assert_eq!(text(&t.rows[0].cells[0]), "1,5");
        let t = parse("a\tb\n1\t2", b'\t').unwrap();
        assert_eq!(text(&t.rows[0].cells[1]), "2");
    }

    #[test]
    fn problems() {
        assert!(
            parse("a,b\n1,2,3\n", 0)
                .unwrap_err()
                .contains("line 2 has 3 values")
        );
        assert!(
            parse("a\n\"open\n", 0)
                .unwrap_err()
                .contains("never closed")
        );
        assert!(parse("a\nx\"y\n", 0).unwrap_err().contains("middle"));
    }
}
