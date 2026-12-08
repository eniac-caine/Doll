//! The `doll` command.

mod bundle;

use doll_load::{DiskFiles, Files, Loaded, MemoryFiles, PackageRoot, Packages};
use doll_syntax::{Diagnostic, SourceFile, TokenKind, lex};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: doll <command> [file.doll]

Commands:
  run      Run a program (add `--interpret` to run every formula without native code)
  check    Look for problems without running
  test     Run the tests in a program and the files it uses
  build    Make a standalone program that runs without Doll installed
           (add `--output <path>` to choose where it goes)
  new      Make a new package: `doll new loan_tools`
  add      Add a dependency to this package:
           `doll add rates --path ../rates`
           `doll add rates --git <url> [--tag v1 | --branch main | --rev <commit>]`
  update   Move Git dependencies to their latest commits and rewrite doll.lock
  welcome  Show the welcome and how to start
  upgrade  Show how to move to the newest Doll
  tokens   Show how Doll splits a file into tokens
  help     Show this message
  version  Show the Doll version

Inside a package (a folder with a doll.toml), run, check, test and build work on its
main.doll when no file is given.
";

fn main() -> ExitCode {
    // A program made by `doll build` carries its files; run that instead of the command.
    match bundle::embedded() {
        Ok(Some(program)) => {
            let main = program.files[0].0.clone();
            let memory = MemoryFiles {
                files: program.files.into_iter().collect(),
            };
            // Data files sit next to the program.
            let data_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let target = Target {
                main,
                packages: program.packages,
            };
            return run_files(
                &target,
                &memory,
                &doll_run::Options {
                    data_dir,
                    ..Default::default()
                },
            );
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("This program is damaged and can't start: {e}");
            return ExitCode::FAILURE;
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = args.get(1).map(String::as_str);
    match args.first().map(String::as_str) {
        None | Some("welcome") => {
            welcome();
            ExitCode::SUCCESS
        }
        Some("help" | "--help" | "-h") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("upgrade") => {
            upgrade();
            ExitCode::SUCCESS
        }
        Some("version" | "--version" | "-V") => {
            println!("doll {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("tokens") => match file {
            Some(path) => tokens(path),
            None => usage_error("`doll tokens` needs a file, such as `doll tokens shop.doll`."),
        },
        Some("check") => with_target(file, "check", check),
        Some("run") => {
            let interpret_only = args[1..].iter().any(|a| a == "--interpret");
            let rest: Vec<&String> = args[1..].iter().filter(|a| *a != "--interpret").collect();
            match rest.as_slice() {
                [other, ..] if other.starts_with('-') => {
                    usage_error(&format!("`{other}` isn't an option of `doll run`."))
                }
                [_, extra, ..] => usage_error(&format!(
                    "`doll run` takes one file, but `{extra}` is a second."
                )),
                _ => with_target(rest.first().map(|f| f.as_str()), "run", |t| {
                    let options = doll_run::Options {
                        interpret_only,
                        ..Default::default()
                    };
                    run_files(t, &DiskFiles, &options)
                }),
            }
        }
        Some("test") => with_target(file, "test", test),
        Some("build") => {
            let (file, output) = match &args[1..] {
                [] => (None, None),
                [flag, out] if flag == "--output" || flag == "-o" => (None, Some(out)),
                [path] if !path.starts_with('-') => (Some(path.as_str()), None),
                [path, flag, out] if flag == "--output" || flag == "-o" => {
                    (Some(path.as_str()), Some(out))
                }
                [.., flag] if flag == "--output" || flag == "-o" => {
                    return usage_error("`--output` needs a path, such as `--output shop.exe`.");
                }
                [_, other, ..] | [other] => {
                    return usage_error(&format!("`{other}` isn't an option of `doll build`."));
                }
            };
            with_target(file, "build", |t| build(t, output))
        }
        Some("new") => match &args[1..] {
            [name] => new_package(name),
            _ => usage_error("`doll new` needs the package's name, such as `doll new loan_tools`."),
        },
        Some("add") => add(&args[1..]),
        Some("update") => update(),
        Some(other) => usage_error(&format!("`{other}` isn't a doll command.")),
    }
}

/// A program to work on: its main file and the packages it can use.
struct Target {
    main: String,
    packages: Packages,
}

/// Works out the program for `run`, `check`, `test` or `build`, fetching its
/// packages, then does `then` with it.
fn with_target(
    file: Option<&str>,
    command: &str,
    then: impl FnOnce(&Target) -> ExitCode,
) -> ExitCode {
    match target(file, command) {
        Ok(t) => then(&t),
        Err(code) => code,
    }
}

fn target(file: Option<&str>, command: &str) -> Result<Target, ExitCode> {
    let cwd = std::env::current_dir().map_err(|e| {
        eprintln!("Can't find the current folder: {e}");
        ExitCode::FAILURE
    })?;
    let main_path = match file {
        Some(f) => cwd.join(f),
        None => {
            let Some(root) = doll_pkg::find_root(&cwd) else {
                return Err(usage_error(&format!(
                    "`doll {command}` needs a file, such as `doll {command} shop.doll`, or a package: a folder with a doll.toml (`doll new`)."
                )));
            };
            let main = root.join(doll_pkg::MAIN);
            if !main.is_file() {
                eprintln!(
                    "This package has no {} for `doll {command}` to work on ({}).",
                    doll_pkg::MAIN,
                    root.display()
                );
                return Err(ExitCode::FAILURE);
            }
            main
        }
    };
    let root = main_path.parent().and_then(doll_pkg::find_root);
    let Some(root) = root else {
        return Ok(Target {
            main: file.map_or_else(|| shown(&cwd, &main_path), str::to_string),
            packages: Packages::default(),
        });
    };
    let resolved = doll_pkg::resolve(&root, false).map_err(|e| {
        eprintln!("{e}");
        ExitCode::FAILURE
    })?;
    let roots = resolved
        .packages
        .iter()
        .map(|p| PackageRoot {
            dir: shown(&cwd, &p.dir),
            deps: p
                .dependencies
                .iter()
                .map(|(name, dir)| (name.clone(), shown(&cwd, dir)))
                .collect(),
        })
        .collect();
    Ok(Target {
        main: shown(&cwd, &main_path),
        packages: Packages { roots },
    })
}

/// A path as the loader writes it: relative to the current folder where it can be,
/// with `/` separators.
fn shown(cwd: &Path, path: &Path) -> String {
    let path = doll_load::normalise(&cwd.join(path).to_string_lossy());
    let cwd = doll_load::normalise(&cwd.to_string_lossy());
    if path == cwd {
        return String::new();
    }
    let a: Vec<&str> = cwd.split('/').collect();
    let b: Vec<&str> = path.split('/').collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // Nothing in common, such as another drive: keep the whole path.
    if common == 0 {
        return path;
    }
    let mut parts: Vec<&str> = vec![".."; a.len() - common];
    parts.extend(&b[common..]);
    parts.join("/")
}

fn new_package(name: &str) -> ExitCode {
    let cwd = std::env::current_dir().unwrap_or_default();
    match doll_pkg::create(&cwd, name) {
        Ok(_) => {
            println!(
                "Made package `{name}` in {name}/: doll.toml, lib.doll (what it shares) and main.doll (what `doll run` runs)."
            );
            println!("Try it: cd {name} && doll run");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn add(args: &[String]) -> ExitCode {
    let help = "Write `doll add rates --path ../rates` or `doll add rates --git <url> [--tag v1 | --branch main | --rev <commit>]`.";
    let Some((name, rest)) = args.split_first() else {
        return usage_error(&format!("`doll add` needs a package name. {help}"));
    };
    let mut path = None;
    let mut git = None;
    let mut reference = doll_pkg::GitRef::Default;
    let mut i = 0;
    while i < rest.len() {
        let Some(value) = rest.get(i + 1).cloned() else {
            return usage_error(&format!("`{}` needs a value. {help}", rest[i]));
        };
        match rest[i].as_str() {
            "--path" => path = Some(value),
            "--git" => git = Some(value),
            "--tag" => reference = doll_pkg::GitRef::Tag(value),
            "--branch" => reference = doll_pkg::GitRef::Branch(value),
            "--rev" => reference = doll_pkg::GitRef::Rev(value),
            other => {
                return usage_error(&format!("`{other}` isn't an option of `doll add`. {help}"));
            }
        }
        i += 2;
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let Some(root) = doll_pkg::find_root(&cwd) else {
        eprintln!(
            "`doll add` works inside a package: a folder with a doll.toml. Make one with `doll new`."
        );
        return ExitCode::FAILURE;
    };
    let source = match (path, git) {
        (Some(p), None) if reference == doll_pkg::GitRef::Default => {
            // Written relative to the package, wherever the command runs.
            let full = cwd.join(&p);
            let rel = shown(&root, &full);
            doll_pkg::Source::Path(if rel.is_empty() { ".".into() } else { rel })
        }
        (None, Some(url)) => doll_pkg::Source::Git { url, reference },
        (Some(_), None) => {
            return usage_error(&format!(
                "`--tag`, `--branch` and `--rev` go with `--git`. {help}"
            ));
        }
        (Some(_), Some(_)) => {
            return usage_error(&format!("Give `--path` or `--git`, not both. {help}"));
        }
        (None, None) => return usage_error(&format!("Say where `{name}` comes from. {help}")),
    };
    let old = match doll_pkg::add_dependency(&root, name, &source) {
        Ok(old) => old,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match doll_pkg::resolve(&root, false) {
        Ok(_) => {
            let from = match &source {
                doll_pkg::Source::Path(p) => p.clone(),
                doll_pkg::Source::Git { url, .. } => url.clone(),
                doll_pkg::Source::Registry(v) => v.clone(),
            };
            println!("Added `{name}` from {from}. Use it with `use {name};`.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            // Put doll.toml back as it was.
            let _ = std::fs::write(root.join(doll_pkg::MANIFEST), old);
            eprintln!("{e}");
            eprintln!("doll.toml is unchanged.");
            ExitCode::FAILURE
        }
    }
}

fn update() -> ExitCode {
    let cwd = std::env::current_dir().unwrap_or_default();
    let Some(root) = doll_pkg::find_root(&cwd) else {
        eprintln!("`doll update` works inside a package: a folder with a doll.toml.");
        return ExitCode::FAILURE;
    };
    match doll_pkg::resolve(&root, true) {
        Ok(r) => {
            let n = r.packages.len() - 1;
            println!(
                "Updated: {n} {} up to date in doll.lock.",
                if n == 1 {
                    "dependency is"
                } else {
                    "dependencies are"
                }
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Doll's emblem: a gold bar with two ribbons.
const LOGO: &str = include_str!("logo.txt");

/// Where people learn Doll.
const GUIDE: &str = "https://github.com/eniac-caine/Doll/blob/main/docs/getting-started.md";

fn welcome() {
    let version = env!("CARGO_PKG_VERSION");
    print!(
        "{LOGO}
  Welcome to Doll {version}: the programming language for money.
  Exact decimals, checked currencies, plain English.

  Your first program
  ------------------
    doll new hello        make a project called hello
    cd hello
    doll run              prints   1 + 1 = 2

  The program is in hello/main.doll:

    show \"1 + 1 =\", 1 + 1;

  Change it and run it again. Try these:

    price is 19.99 USD;
    show \"Three cost\", price * 3;     // Three cost 59.97 USD
    show 0.1 + 0.2;                   // 0.3, exactly

  Every day
  ---------
    doll run              run the program (or: doll run file.doll)
    doll test             run its tests
    doll check            find problems without running
    doll build            make a program that runs without Doll
    doll help             every command

  Guide: {GUIDE}

"
    );
}

fn upgrade() {
    println!(
        "You have Doll {}. To move to the newest Doll, run the installer again:

  macOS and Linux:
    curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh

  Windows (PowerShell):
    irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex

It replaces this doll with the newest release and keeps your projects as they are.",
        env!("CARGO_PKG_VERSION")
    );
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
fn load_checked(target: &Target, files: &dyn Files) -> Option<Loaded> {
    let path = target.main.as_str();
    let loaded = match doll_load::load_with(path, files, &target.packages) {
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

fn check(target: &Target) -> ExitCode {
    match load_checked(target, &DiskFiles) {
        Some(_) => {
            println!("No problems found in {}.", target.main);
            ExitCode::SUCCESS
        }
        None => ExitCode::FAILURE,
    }
}

fn run_files(target: &Target, files: &dyn Files, options: &doll_run::Options) -> ExitCode {
    let Some(loaded) = load_checked(target, files) else {
        return ExitCode::FAILURE;
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let result = doll_run::run_with(&loaded.program, &mut out, options);
    let _ = out.flush();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{}", loaded.map.render(&problem));
            ExitCode::FAILURE
        }
    }
}

fn test(target: &Target) -> ExitCode {
    let path = target.main.as_str();
    let Some(loaded) = load_checked(target, &DiskFiles) else {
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

fn build(target: &Target, output: Option<&String>) -> ExitCode {
    let path = target.main.as_str();
    let Some(loaded) = load_checked(target, &DiskFiles) else {
        eprintln!("Nothing was built.");
        return ExitCode::FAILURE;
    };
    // Inside the program, files are named relative to the main file's folder, so
    // messages say `rates.doll`, not the folder the program was built in.
    let main_dir = folder(&loaded.files[0].0);
    let files: Vec<(String, String)> = loaded
        .files
        .iter()
        .map(|(name, text)| (relative(&main_dir, name), text.clone()))
        .collect();
    let packages = Packages {
        roots: target
            .packages
            .roots
            .iter()
            .map(|r| PackageRoot {
                dir: relative(&main_dir, &r.dir),
                deps: r
                    .deps
                    .iter()
                    .map(|(n, d)| (n.clone(), relative(&main_dir, d)))
                    .collect(),
            })
            .collect(),
    };
    let out_path = match output {
        Some(out) => PathBuf::from(out),
        None => default_output(Path::new(path)),
    };
    match bundle::write(&out_path, &files, &packages) {
        Ok(()) => {
            println!(
                "Built {}. It runs on its own: Doll doesn't need to be installed.",
                out_path.display()
            );
            // The machine code is made again each time the program starts, so it suits
            // the computer it runs on.
            let native = doll_run::compile_native(&loaded.program);
            let n = native.compiled_names().len();
            if n > 0 {
                println!(
                    "{n} formula{} run{} as native machine code.",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "s" } else { "" }
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Can't build {}: {e}", out_path.display());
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
