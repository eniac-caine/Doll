//! `doll repl` (Doll 0.12): Doll one entry at a time, for people at a terminal and for
//! notebooks.
//!
//! The entries so far make one program. Each new entry is checked together with them, so
//! it can use every name they made, and the whole program runs again with the earlier
//! entries quiet: they show, write and draw nothing a second time. Doll programs give
//! the same result every run, so the values come back as they were; only data read from
//! files is read again. An entry that doesn't pass is not kept.
//!
//! An entry without a final `;` or `}` is shown, so `rate * 12` gives its value; it is
//! not kept. If it can't be shown, it is read as a statement, so `rate is 5%` works too.
//!
//! With `--json`, each line in is `{"code":"…"}` (or `{"command":"undo"}`, `"clear"`,
//! `"source"`), and each line out is
//! `{"output":"…","problem":null,"charts":[{"path":"…","svg":"…"}]}`.

use doll_load::{Files, Packages};
use doll_run::{Chart, Options};
use doll_syntax::{Diagnostic, SourceFile, Span};
use serde_json::{Value as Json, json};
use std::io::{self, BufRead, Write};

/// What one entry did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    /// What it showed.
    pub output: String,
    /// Why it wasn't kept, written for people; `None` if it was.
    pub problem: Option<String>,
    /// The charts it drew.
    pub charts: Vec<Chart>,
}

/// A program built up one entry at a time.
pub struct Repl {
    /// The path the entries are read from, as if they were one file there.
    main: String,
    packages: Packages,
    /// The entries kept so far.
    entries: Vec<String>,
    options: Options,
}

/// The entries as the main file, and every other file from disk.
struct Entries<'a> {
    main: &'a str,
    text: &'a str,
}

impl Files for Entries<'_> {
    fn read(&self, path: &str) -> io::Result<String> {
        if path == self.main {
            Ok(self.text.to_string())
        } else {
            std::fs::read_to_string(path)
        }
    }
}

impl Repl {
    /// A new, empty program whose entries act as the file `main` (which need not
    /// exist), with `packages` available to `use`.
    pub fn new(main: &str, packages: Packages) -> Repl {
        Repl {
            main: doll_load::normalise(main),
            packages,
            entries: Vec::new(),
            options: Options::default(),
        }
    }

    /// The entries kept so far, as one program.
    pub fn source(&self) -> String {
        self.entries.join("\n")
    }

    /// Forgets every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Forgets the last entry kept; `false` if there was none.
    pub fn undo(&mut self) -> bool {
        self.entries.pop().is_some()
    }

    /// Checks and runs `entry` after the entries so far, and keeps it if it passes.
    pub fn submit(&mut self, entry: &str) -> Reply {
        let entry = entry.trim();
        if entry.is_empty() {
            return Reply::default();
        }
        let ends = entry.ends_with(';') || entry.ends_with('}');
        let readings: Vec<Reading> = if ends {
            vec![Reading::plain(entry)]
        } else {
            // The calculation after the last statement is shown; the statements before it
            // are kept.
            let at = last_statement_end(entry);
            let (kept, shown) = entry.split_at(at);
            let shown_at = at + (shown.len() - shown.trim_start().len());
            vec![
                Reading {
                    text: format!("{}show {};", &entry[..shown_at], shown.trim()),
                    inserted_at: shown_at,
                    inserted: 5,
                    keep: kept.trim().to_string(),
                },
                Reading::plain(&format!("{entry};")),
            ]
        };
        let mut first_problem = None;
        for reading in &readings {
            match self.attempt(reading, entry) {
                Ok(reply) => return reply,
                Err(problem) => {
                    first_problem.get_or_insert(problem);
                }
            }
        }
        Reply {
            problem: first_problem,
            ..Reply::default()
        }
    }

    /// Tries `text` as the next entry. A problem found before running is `Err`, so
    /// another reading can be tried; once it runs, the reply is final.
    fn attempt(&mut self, reading: &Reading, entry: &str) -> Result<Reply, String> {
        let text = reading.text.as_str();
        // Where a place in the text read is in the entry as typed.
        let typed = |at: usize| -> usize {
            let at = if at >= reading.inserted_at + reading.inserted {
                at - reading.inserted
            } else {
                at.min(reading.inserted_at)
            };
            at.min(entry.len())
        };
        let before = self.source();
        let joined = if before.is_empty() {
            text.to_string()
        } else {
            format!("{before}\n{text}")
        };
        let files = Entries {
            main: &self.main,
            text: &joined,
        };
        let loaded = doll_load::load_with(&self.main, &files, &self.packages)
            .map_err(|e| format!("Can't read the entries: {e}."))?;
        // The main file comes last in the joined text of the program.
        let base = loaded.map.starts().last().copied().unwrap_or(0);
        let start = base
            + if before.is_empty() {
                0
            } else {
                before.len() + 1
            };
        let render = |d: &Diagnostic| -> String {
            if d.span.start >= start {
                let local = Diagnostic {
                    message: d.message.clone(),
                    span: Span::new(
                        typed(d.span.start - start),
                        typed(d.span.end - start).max(typed(d.span.start - start)),
                    ),
                    help: d.help.clone(),
                };
                local.render(&SourceFile::new("this entry", entry))
            } else {
                loaded.map.render(d)
            }
        };
        let problems = loaded.check();
        if !problems.is_empty() {
            let text: Vec<String> = problems.iter().map(render).collect();
            return Err(text.join("\n"));
        }
        let options = Options {
            quiet_before: start,
            ..self.options.clone()
        };
        let mut out = Vec::new();
        let result = doll_run::run_collecting(&loaded.program, &mut out, &options);
        let output = String::from_utf8_lossy(&out).into_owned();
        Ok(match result {
            Ok(ran) => {
                // A calculation that was only shown has nothing to keep.
                if !reading.keep.is_empty() {
                    self.entries.push(reading.keep.clone());
                }
                Reply {
                    output,
                    problem: None,
                    charts: ran.charts,
                }
            }
            Err(problem) => Reply {
                output,
                problem: Some(render(&problem)),
                charts: Vec::new(),
            },
        })
    }
}

/// One way to read an entry: the text to check and run, where text was put into the
/// entry as typed, and what to keep if it runs.
struct Reading {
    text: String,
    inserted_at: usize,
    inserted: usize,
    keep: String,
}

impl Reading {
    fn plain(text: &str) -> Reading {
        Reading {
            text: text.to_string(),
            inserted_at: 0,
            inserted: 0,
            keep: text.to_string(),
        }
    }
}

/// Where the last complete statement of `text` ends: just after its final `;` or `}`
/// outside any block, or 0 if there is none.
fn last_statement_end(text: &str) -> usize {
    let lexed = doll_syntax::lex(text);
    let mut depth = 0i64;
    let mut end = 0;
    for t in &lexed.tokens {
        match t.kind {
            doll_syntax::TokenKind::LBrace => depth += 1,
            doll_syntax::TokenKind::RBrace => {
                depth -= 1;
                if depth == 0 {
                    end = t.span.end;
                }
            }
            doll_syntax::TokenKind::Semicolon if depth == 0 => end = t.span.end,
            _ => {}
        }
    }
    end.min(text.len())
}

/// Answers JSON lines from `input` until it ends: `{"code":"…"}` runs an entry, and
/// `{"command":"undo"|"clear"|"source"}` works on the entries so far. The first line out
/// says the server is ready.
pub fn serve(repl: &mut Repl, input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    writeln!(
        out,
        "{}",
        json!({ "doll": env!("CARGO_PKG_VERSION"), "repl": 1 })
    )?;
    out.flush()?;
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let request: Json = match serde_json::from_str(&line) {
            Ok(j) => j,
            Err(e) => {
                writeln!(
                    out,
                    "{}",
                    json!({ "error": format!("This isn't JSON: {e}.") })
                )?;
                out.flush()?;
                continue;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Json::Null);
        let answer = if let Some(code) = request.get("code").and_then(Json::as_str) {
            let reply = repl.submit(code);
            let charts: Vec<Json> = reply
                .charts
                .iter()
                .map(|c| json!({ "path": c.path.to_string_lossy(), "svg": c.svg }))
                .collect();
            json!({
                "id": id,
                "output": reply.output,
                "problem": reply.problem,
                "charts": charts,
            })
        } else {
            match request.get("command").and_then(Json::as_str) {
                Some("undo") => json!({ "id": id, "done": repl.undo() }),
                Some("clear") => {
                    repl.clear();
                    json!({ "id": id, "done": true })
                }
                Some("source") => json!({ "id": id, "source": repl.source() }),
                Some(other) => {
                    json!({ "id": id, "error": format!("`{other}` isn't a command: use undo, clear or source.") })
                }
                None => {
                    json!({ "id": id, "error": "Send {\"code\":\"…\"} or {\"command\":\"…\"}." })
                }
            }
        };
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    Ok(())
}

/// Whether `text` is unfinished: it opens more `{` than it closes, outside text in
/// quotes and comments. A terminal keeps reading lines until it is finished.
pub fn unfinished(text: &str) -> bool {
    let lexed = doll_syntax::lex(text);
    let mut depth = 0i64;
    for t in &lexed.tokens {
        match t.kind {
            doll_syntax::TokenKind::LBrace => depth += 1,
            doll_syntax::TokenKind::RBrace => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repl() -> Repl {
        Repl::new("repl-test.doll", Packages::default())
    }

    #[test]
    fn entries_build_one_program() {
        let mut r = repl();
        assert_eq!(r.submit("rate is 5%;"), Reply::default());
        assert_eq!(r.submit("1_000 USD * rate").output, "50.00 USD\n");
        // Shown calculations aren't kept, and earlier shows don't come back.
        assert_eq!(r.submit("show \"once\";").output, "once\n");
        assert_eq!(r.submit("rate + 1%").output, "6%\n");
        assert_eq!(r.source(), "rate is 5%;\nshow \"once\";");
        // A statement typed without its `;` is still a statement.
        assert_eq!(r.submit("years is 3"), Reply::default());
        assert_eq!(r.submit("years + 1").output, "4\n");
        // Statements, then a calculation to show.
        let reply = r.submit(
            "formula double(x as decimal) {\n    answer x * 2;\n}\nhalf is 0.5;\ndouble(half)",
        );
        assert_eq!(reply.output, "1\n");
        assert!(r.source().ends_with("half is 0.5;"), "{}", r.source());
        assert!(r.undo());
        assert_eq!(
            r.submit("double(4)")
                .problem
                .map(|p| p.contains("`double`")),
            Some(true)
        );
        r.clear();
        assert_eq!(r.source(), "");
        assert!(!r.undo());
    }

    #[test]
    fn problems_point_into_the_entry() {
        let mut r = repl();
        r.submit("x is 3;");
        let reply = r.submit("y + 1");
        let problem = reply.problem.unwrap();
        assert!(problem.contains("line 1 of this entry"), "{problem}");
        assert!(problem.contains("    y + 1\n    ^"), "{problem}");
        assert_eq!(r.source(), "x is 3;");

        // A problem while running: what was shown first still comes back.
        let reply = r.submit("show \"before\";\nshow x / 0;");
        assert_eq!(reply.output, "before\n");
        assert!(reply.problem.unwrap().contains("divide by zero"));
        assert_eq!(r.source(), "x is 3;");
    }

    #[test]
    fn charts_come_back() {
        let dir = std::env::temp_dir().join(format!("doll-repl-{}", std::process::id()));
        let path = dir.join("p.svg").to_string_lossy().replace('\\', "/");
        let mut r = repl();
        r.submit("prices are 1, 3, 2;");
        let reply = r.submit(&format!("chart line of prices to \"{path}\";"));
        assert_eq!(reply.problem, None);
        assert_eq!(reply.charts.len(), 1);
        assert!(reply.charts[0].svg.starts_with("<svg"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), reply.charts[0].svg);
        // Run again quietly: not drawn a second time.
        std::fs::remove_file(&path).unwrap();
        assert!(r.submit("prices").charts.is_empty());
        assert!(!std::path::Path::new(&path).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn json_lines() {
        let mut r = repl();
        let input = "{\"id\":1,\"code\":\"a is 2;\"}\n{\"id\":2,\"code\":\"a * 3\"}\n{\"id\":3,\"command\":\"source\"}\nnot json\n";
        let mut out = Vec::new();
        serve(&mut r, input.as_bytes(), &mut out).unwrap();
        let lines: Vec<Json> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines[0]["repl"], 1);
        assert_eq!(lines[1]["output"], "");
        assert_eq!(lines[2]["output"], "6\n");
        assert_eq!(lines[2]["problem"], Json::Null);
        assert_eq!(lines[3]["source"], "a is 2;");
        assert!(lines[4]["error"].as_str().unwrap().contains("isn't JSON"));
    }

    #[test]
    fn unfinished_entries() {
        assert!(unfinished("formula f(x as decimal) {"));
        assert!(!unfinished("formula f(x as decimal) { answer x; }"));
        assert!(!unfinished("show \"{\";"));
        assert_eq!(last_statement_end("a is 1;\nb is { };\na + b"), 17);
        assert_eq!(last_statement_end("a + b"), 0);
    }
}
