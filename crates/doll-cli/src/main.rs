//! The `doll` command.

mod bundle;

use doll_load::{DiskFiles, Files, Loaded, MemoryFiles};
use doll_syntax::{Diagnostic, SourceFile, TokenKind, lex};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: doll <command> <file.doll>

Commands:
  run      Run a program
  check    Look for problems without running
  test     Run the tests in a program and the files it uses
  build    Make a standalone program that runs without Doll installed
           (add `--output <path>` to choose where it goes)
  tokens   Show how Doll splits a file into tokens
  help     Show this message
  version  Show the Doll version
";

fn main() -> ExitCode {
    // A program made by `doll build` carries its files; run that instead of the command.
    match bundle::embedded() {
        Ok(Some(files)) => {
            let main = files[0].0.clone();
            let memory = MemoryFiles {
                files: files.into_iter().collect(),
            };
            return run_files(&main, &memory);
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("This program is damaged and can't start: {e}");
            return ExitCode::FAILURE;
        }
    }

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
            Some(path) => run_files(path, &DiskFiles),
            None => usage_error("`doll run` needs a file, such as `doll run shop.doll`."),
        },
        Some("test") => match args.get(1) {
            Some(path) => test(path),
            None => usage_error("`doll test` needs a file, such as `doll test loan.doll`."),
        },
        Some("build") => match &args[1..] {
            [path] => build(path, None),
            [path, flag, out] if flag == "--output" || flag == "-o" => build(path, Some(out)),
            [_, flag] if flag == "--output" || flag == "-o" => {
                usage_error("`--output` needs a path, such as `--output shop.exe`.")
            }
            [_, other, ..] => usage_error(&format!("`{other}` isn't an option of `doll build`.")),
            [] => usage_error("`doll build` needs a file, such as `doll build shop.doll`."),
        },
        Some(other) => usage_error(&format!("`{other}` isn't a doll command.")),
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("{message}\n\n{USAGE}");
    ExitCode::FAILURE
}

fn tokens(path: &str) -> ExitCode {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Can't read {path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let file = SourceFile::new(path, text);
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

    let mut code = ExitCode::SUCCESS;
    for d in &lexed.diagnostics {
        eprintln!("{}", d.render(&file));
        code = ExitCode::FAILURE;
    }
    code
}

/// Loads a program and every file and module it uses, then checks it. Prints the
/// problems and gives `None` if there are any.
fn load_checked(path: &str, files: &dyn Files) -> Option<Loaded> {
    let loaded = match doll_load::load(path, files) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Can't read {path}: {e}");
            return None;
        }
    };
    let problems = loaded.check();
    if problems.is_empty() {
        Some(loaded)
    } else {
        report(&loaded, &problems);
        None
    }
}

fn check(path: &str) -> ExitCode {
    match load_checked(path, &DiskFiles) {
        Some(_) => {
            println!("No problems found in {path}.");
            ExitCode::SUCCESS
        }
        None => ExitCode::FAILURE,
    }
}

fn run_files(path: &str, files: &dyn Files) -> ExitCode {
    let Some(loaded) = load_checked(path, files) else {
        return ExitCode::FAILURE;
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let result = doll_run::run(&loaded.program, &mut out);
    let _ = out.flush();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{}", loaded.map.render(&problem));
            ExitCode::FAILURE
        }
    }
}

fn test(path: &str) -> ExitCode {
    let Some(loaded) = load_checked(path, &DiskFiles) else {
        return ExitCode::FAILURE;
    };
    let results = match doll_run::run_tests(&loaded.program) {
        Ok(r) => r,
        Err(problem) => {
            eprintln!("The program stopped before its tests could run:\n");
            eprintln!("{}", loaded.map.render(&problem));
            return ExitCode::FAILURE;
        }
    };
    if results.is_empty() {
        println!("No tests found in {path}.");
        return ExitCode::SUCCESS;
    }
    let mut failed = 0;
    for r in &results {
        match &r.problem {
            None => println!("✓ {}", r.name),
            Some(problem) => {
                failed += 1;
                println!("✗ {}", r.name);
                for line in loaded.map.render(problem).lines() {
                    println!("    {line}");
                }
            }
        }
    }
    let passed = results.len() - failed;
    let plural = |n: usize| if n == 1 { "test" } else { "tests" };
    if failed == 0 {
        println!("{passed} {} passed", plural(passed));
        ExitCode::SUCCESS
    } else {
        println!("{passed} {} passed, {failed} failed", plural(passed));
        ExitCode::FAILURE
    }
}

fn build(path: &str, output: Option<&String>) -> ExitCode {
    let Some(loaded) = load_checked(path, &DiskFiles) else {
        eprintln!("Nothing was built.");
        return ExitCode::FAILURE;
    };
    let target = match output {
        Some(out) => PathBuf::from(out),
        None => default_output(Path::new(path)),
    };
    // Inside the program, files are named relative to the main file's folder, so
    // messages say `rates.doll`, not the folder the program was built in.
    let main_dir = folder(&loaded.files[0].0);
    let files: Vec<(String, String)> = loaded
        .files
        .iter()
        .map(|(name, text)| (relative(&main_dir, name), text.clone()))
        .collect();
    match bundle::write(&target, &files) {
        Ok(()) => {
            println!(
                "Built {}. It runs on its own: Doll doesn't need to be installed.",
                target.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Can't build {}: {e}", target.display());
            ExitCode::FAILURE
        }
    }
}

/// The folder part of a normalised path, without the final `/`.
fn folder(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => path[..i].to_string(),
        None => String::new(),
    }
}

/// `path` relative to `dir`; both are normalised paths with `/` separators.
fn relative(dir: &str, path: &str) -> String {
    let split = |p: &str| -> Vec<String> {
        p.split('/')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    };
    let (base, target) = (split(dir), split(path));
    let common = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".into(); base.len() - common];
    parts.extend(target[common..].iter().cloned());
    parts.join("/")
}

/// `shop.doll` becomes `shop.exe` on Windows and `shop` elsewhere, next to the source.
fn default_output(source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "program".into());
    source.with_file_name(format!("{stem}{}", std::env::consts::EXE_SUFFIX))
}

/// Prints problems in plain English, each in its own file.
fn report(loaded: &Loaded, diagnostics: &[Diagnostic]) {
    for d in diagnostics {
        eprintln!("{}", loaded.map.render(d));
    }
    let n = diagnostics.len();
    eprintln!("{n} problem{} found.", if n == 1 { "" } else { "s" });
}
