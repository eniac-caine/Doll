//! The `doll` command.

use doll_syntax::ast::Program;
use doll_syntax::{Diagnostic, SourceFile, TokenKind, lex, parse};
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "\
Usage: doll <command> <file.doll>

Commands:
  run      Run a program
  check    Look for problems without running
  tokens   Show how Doll splits a file into tokens
  help     Show this message
  version  Show the Doll version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("version" | "--version" | "-V") => {
            println!("doll {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("tokens") => match args.get(1) {
            Some(path) => tokens(path),
            None => usage_error("`doll tokens` needs a file, such as `doll tokens shop.doll`."),
        },
        Some("check") => match args.get(1) {
            Some(path) => check(path),
            None => usage_error("`doll check` needs a file, such as `doll check shop.doll`."),
        },
        Some("run") => match args.get(1) {
            Some(path) => run(path),
            None => usage_error("`doll run` needs a file, such as `doll run shop.doll`."),
        },
        Some(cmd @ ("build" | "test")) => {
            eprintln!(
                "`doll {cmd}` isn't available yet: it arrives in a later version. Use `doll run` for now."
            );
            ExitCode::FAILURE
        }
        Some(other) => usage_error(&format!("`{other}` isn't a doll command.")),
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("{message}\n\n{USAGE}");
    ExitCode::FAILURE
}

fn read_source(path: &str) -> Result<SourceFile, ExitCode> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(SourceFile::new(path, text)),
        Err(e) => {
            eprintln!("Can't read {path}: {e}");
            Err(ExitCode::FAILURE)
        }
    }
}

fn tokens(path: &str) -> ExitCode {
    let file = match read_source(path) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let lexed = lex(&file.text);

    for token in &lexed.tokens {
        let (line, col) = file.line_col(token.span.start);
        let detail = match &token.kind {
            TokenKind::Eof => String::new(),
            TokenKind::Text(value) => format!("{value:?}"),
            _ => file.slice(token.span).to_string(),
        };
        println!("{line:>4}:{col:<4} {:<9} {detail}", token.kind.describe());
    }

    report(&file, &lexed.diagnostics)
}

/// Parses and type-checks a file. Kinds are checked only once the grammar is right:
/// a half-parsed program would give confusing follow-on problems.
fn check_source(file: &SourceFile) -> (Program, Vec<Diagnostic>) {
    let parsed = parse(&file.text);
    let problems = if parsed.diagnostics.is_empty() {
        doll_types::check(&parsed.program, &file.text)
    } else {
        parsed.diagnostics
    };
    (parsed.program, problems)
}

fn check(path: &str) -> ExitCode {
    let file = match read_source(path) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let (_, problems) = check_source(&file);
    let code = report(&file, &problems);
    if problems.is_empty() {
        println!("No problems found in {path}.");
    }
    code
}

fn run(path: &str) -> ExitCode {
    let file = match read_source(path) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let (program, problems) = check_source(&file);
    if !problems.is_empty() {
        return report(&file, &problems);
    }
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    match doll_run::run(&program, &mut out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            let _ = out.flush();
            eprintln!("{}", problem.render(&file));
            ExitCode::FAILURE
        }
    }
}

/// Prints problems in plain English. Returns success only if there were none.
fn report(file: &SourceFile, diagnostics: &[Diagnostic]) -> ExitCode {
    if diagnostics.is_empty() {
        return ExitCode::SUCCESS;
    }
    for d in diagnostics {
        eprintln!("{}", d.render(file));
    }
    let n = diagnostics.len();
    eprintln!("{n} problem{} found.", if n == 1 { "" } else { "s" });
    ExitCode::FAILURE
}
