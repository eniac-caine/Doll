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
  hello    Make hello.doll, your first program, in this folder and run it
  run      Run a program (add `--interpret` to run every formula without native code)
  check    Look for problems without running
  fmt      Lay out .doll files the standard way: `doll fmt` does every file here,
           `doll fmt shop.doll` one file, `doll fmt --check` only reports
  test     Run the tests in a program and the files it uses
  build    Make a standalone program that runs without Doll installed
           (add `--output <path>` to choose where it goes)
  new      Make a new package: `doll new loan_tools`
  add      Add a dependency to this package:
           `doll add rates` (the newest version in the registry, or `rates@1.2`)
           `doll add rates --path ../rates`
           `doll add rates --git <url> [--tag v1 | --branch main | --rev <commit>]`
  update   Move Git dependencies to their latest commits and rewrite doll.lock
  search   Look for packages in the registry: `doll search bonds`
  publish  Show the registry entry that publishes this package's tagged version
           (add `--to <folder>` to write it into a copy of the registry)
  lsp      Start the language server that editors such as VS Code use
  serve    Let other programs call a file's formulas, as JSON lines on stdin and
           stdout (used by the `doll` package for Python and Excel)
  repl     Type Doll and see each result at once: `doll repl`, or `doll repl
           shop.doll` to start with a file (`--json` for notebooks)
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
        Some("hello") => match &args[1..] {
            [] => hello(),
            _ => usage_error("`doll hello` takes nothing after it: it makes hello.doll here."),
        },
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
        Some("fmt") => fmt(&args[1..]),
        Some("serve") => with_target(file, "serve", serve),
        Some("repl") => repl(&args[1..]),
        Some("lsp") => match doll_lsp::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("doll lsp stopped: {e}");
                ExitCode::FAILURE
            }
        },
        Some("update") => update(),
        Some("search") => search(&args[1..]),
        Some("publish") => publish(&args[1..]),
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
    let package_main = |root: &Path| {
        let main = root.join(doll_pkg::MAIN);
        if main.is_file() {
            Ok(main)
        } else {
            eprintln!(
                "This package has no {} for `doll {command}` to work on ({}).",
                doll_pkg::MAIN,
                root.display()
            );
            Err(ExitCode::FAILURE)
        }
    };
    // The file as the person would name it, for the no-package case.
    let mut given = file.map(str::to_string);
    let main_path = match file {
        Some(f) => {
            let path = cwd.join(f);
            let with_ext = cwd.join(format!("{f}.doll"));
            if path.is_dir() && path.join(doll_pkg::MANIFEST).is_file() {
                package_main(&path)?
            } else if (path.is_dir() || !path.exists())
                && !f.ends_with(".doll")
                && with_ext.is_file()
            {
                // `doll run hello` means hello.doll, even beside a folder called hello.
                given = Some(format!("{f}.doll"));
                with_ext
            } else if path.is_dir() {
                eprintln!(
                    "`{f}` is a folder, not a Doll file. Run a file in it, such as `doll {command} {f}/main.doll`, or make a project with `doll new`."
                );
                return Err(ExitCode::FAILURE);
            } else if path.exists() {
                path
            } else {
                eprintln!(
                    "Can't find `{f}` in {}.{}",
                    cwd.display(),
                    doll_files_hint(&cwd)
                );
                return Err(ExitCode::FAILURE);
            }
        }
        None => {
            let Some(root) = doll_pkg::find_root(&cwd) else {
                eprintln!(
                    "`doll {command}` needs a file, and this folder isn't a Doll project (it has no doll.toml).{}

  run a file:     doll {command} hello.doll
  or make one:    doll hello",
                    doll_files_hint(&cwd)
                );
                return Err(ExitCode::FAILURE);
            };
            package_main(&root)?
        }
    };
    let root = main_path.parent().and_then(doll_pkg::find_root);
    let Some(root) = root else {
        return Ok(Target {
            main: given.unwrap_or_else(|| shown(&cwd, &main_path)),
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
            println!(
                "{}",
                paint(&format!(
                    "Try it:  {{c}}cd {name}{{0}}  then  {{c}}doll run{{0}}"
                ))
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// `doll fmt [--check] [files or folders]`.
fn fmt(args: &[String]) -> ExitCode {
    let check = args.iter().any(|a| a == "--check");
    let mut paths: Vec<PathBuf> = Vec::new();
    for a in args.iter().filter(|a| *a != "--check") {
        if a.starts_with('-') {
            return usage_error(&format!("`{a}` isn't an option of `doll fmt`."));
        }
        paths.push(PathBuf::from(a));
    }
    if paths.is_empty() {
        paths.push(PathBuf::from("."));
    }
    let mut files = Vec::new();
    for p in &paths {
        if p.is_dir() {
            doll_files_in(p, &mut files);
        } else if p.is_file() {
            files.push(p.clone());
        } else {
            eprintln!("Can't find {}.", p.display());
            return ExitCode::FAILURE;
        }
    }
    files.sort();
    let (mut changed, mut broken) = (0, 0);
    for path in &files {
        let shown = path.display().to_string();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("Can't read {shown}: {e}");
                broken += 1;
                continue;
            }
        };
        match doll_syntax::format::format(&text) {
            Ok(neat) if neat == text => {}
            Ok(neat) => {
                changed += 1;
                if check {
                    println!("{shown} isn't formatted.");
                } else if let Err(e) = std::fs::write(path, neat) {
                    eprintln!("Can't write {shown}: {e}");
                    broken += 1;
                } else {
                    println!("Formatted {shown}");
                }
            }
            Err(d) => {
                eprintln!("{}", d.render(&SourceFile::new(shown, text)));
                broken += 1;
            }
        }
    }
    let total = files.len();
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    if check {
        if changed == 0 && broken == 0 {
            println!("All {total} file{} already formatted.", plural(total));
        } else if changed > 0 {
            println!(
                "Run `doll fmt` to format {changed} file{}.",
                plural(changed)
            );
        }
    } else if total == 0 {
        println!("No .doll files here.");
    } else if changed == 0 && broken == 0 {
        println!("All {total} file{} already formatted.", plural(total));
    }
    if broken > 0 || (check && changed > 0) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Every .doll file in `dir` and the folders inside it, except hidden ones (such as
/// .doll, where Git dependencies are kept) and `target`.
fn doll_files_in(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" {
                doll_files_in(&path, files);
            }
        } else if name.ends_with(".doll") {
            files.push(path.strip_prefix("./").unwrap_or(&path).to_path_buf());
        }
    }
}

fn add(args: &[String]) -> ExitCode {
    let help = "Write `doll add rates` (from the registry), `doll add rates --path ../rates` or `doll add rates --git <url> [--tag v1 | --branch main | --rev <commit>]`.";
    let Some((name, rest)) = args.split_first() else {
        return usage_error(&format!("`doll add` needs a package name. {help}"));
    };
    let (name, wanted) = match name.split_once('@') {
        Some((n, v)) => (n.to_string(), Some(v.to_string())),
        None => (name.clone(), None),
    };
    let name = &name;
    if wanted.is_some() && !rest.is_empty() {
        return usage_error(&format!(
            "`{name}@…` picks a version from the registry, so it takes no `--path` or `--git`."
        ));
    }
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
        (None, None) => {
            let index = match doll_pkg::registry::Index::open(
                &doll_pkg::registry::location(),
                &doll_pkg::registry::cache(),
                true,
            ) {
                Ok(i) => i,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let entry = match index.entry(name) {
                Ok(Some(e)) => e,
                Ok(None) => {
                    eprintln!(
                        "There's no package called `{name}` in the registry ({}). `doll search {name}` looks for similar ones, and `--path` or `--git` adds one from elsewhere.",
                        index.location
                    );
                    return ExitCode::FAILURE;
                }
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let version = match &wanted {
                Some(v) => match doll_pkg::registry::Requirement::parse(v) {
                    Some(req) if entry.best(&req).is_some() => v.clone(),
                    Some(_) => {
                        eprintln!("No version of `{name}` matches \"{v}\".");
                        return ExitCode::FAILURE;
                    }
                    None => {
                        return usage_error(&format!(
                            "\"{v}\" isn't a version: write one such as `{name}@1.2` or `{name}@=1.2.3`."
                        ));
                    }
                },
                None => match entry.newest() {
                    Some(r) => r.version.to_string(),
                    None => {
                        eprintln!("`{name}` has no published versions yet.");
                        return ExitCode::FAILURE;
                    }
                },
            };
            doll_pkg::Source::Registry(version)
        }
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
                doll_pkg::Source::Registry(v) => format!("the registry, version {v}"),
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

/// `doll search [words…]`
fn search(words: &[String]) -> ExitCode {
    let index = match doll_pkg::registry::Index::open(
        &doll_pkg::registry::location(),
        &doll_pkg::registry::cache(),
        true,
    ) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let found = match index.search(words) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if found.is_empty() {
        println!(
            "No packages in the registry match{}.",
            if words.is_empty() {
                String::new()
            } else {
                format!(" \"{}\"", words.join(" "))
            }
        );
        return ExitCode::SUCCESS;
    }
    let width = found.iter().map(|e| e.name.len()).max().unwrap_or(0);
    for e in &found {
        let newest = e
            .newest()
            .map(|r| r.version.to_string())
            .unwrap_or_default();
        println!("{:width$}  {:8}  {}", e.name, newest, e.description);
    }
    ExitCode::SUCCESS
}

/// `doll publish [--to <folder>]`
fn publish(args: &[String]) -> ExitCode {
    let to = match args {
        [] => None,
        [flag, dir] if flag == "--to" => Some(PathBuf::from(dir)),
        _ => {
            return usage_error(
                "Write `doll publish`, or `doll publish --to <copy of the registry>`.",
            );
        }
    };
    let cwd = std::env::current_dir().unwrap_or_default();
    let Some(root) = doll_pkg::find_root(&cwd) else {
        eprintln!("`doll publish` works inside a package: a folder with a doll.toml.");
        return ExitCode::FAILURE;
    };
    let location = match &to {
        Some(dir) => dir.to_string_lossy().into_owned(),
        None => doll_pkg::registry::location(),
    };
    let index = match doll_pkg::registry::Index::open(&location, &doll_pkg::registry::cache(), true)
    {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    // The package must pass its own checks before others can use it.
    let main = root.join(doll_pkg::LIB);
    if let Ok(t) = target(Some(&main.to_string_lossy()), "publish")
        && load_checked(&t, &DiskFiles).is_none()
    {
        eprintln!("Fix the problems in {} before publishing.", doll_pkg::LIB);
        return ExitCode::FAILURE;
    }
    let entry = match doll_pkg::registry::entry_to_publish(&root, &index) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let file = doll_pkg::registry::entry_path(&entry.name);
    let newest = entry.newest().expect("just added");
    match to {
        Some(dir) => {
            let path = dir.join(&file);
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, entry.to_toml()));
            match written {
                Ok(()) => {
                    println!(
                        "Wrote `{}` {} into {}. Commit it there and open a pull request to publish it.",
                        entry.name,
                        newest.version,
                        path.display()
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Can't write {}: {e}", path.display());
                    ExitCode::FAILURE
                }
            }
        }
        None => {
            println!(
                "`{}` {} is ready (tag {}). To publish it, put this in {file} of {} with a pull request:\n",
                entry.name, newest.version, newest.tag, index.location
            );
            print!("{}", entry.to_toml());
            ExitCode::SUCCESS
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
/// The Doll card, with colour tags that `paint` turns into colours or removes.
const LOGO: &str = include_str!("logo.txt");

/// The first program, which `doll hello` writes.
const HELLO: &str = include_str!("hello.doll");

/// Where people learn Doll.
const GUIDE: &str = "https://github.com/eniac-caine/Doll/blob/main/docs/getting-started.md";

const WELCOME: &str = "
  {w}doll {version} is installed.{0} we're so back.
  a programming language for money: exact decimals, real currencies, plain english.

  {m}>> start here{0}  {d}(takes 3 seconds, no cap){0}

     {c}doll hello{0}          makes hello.doll in this folder and runs it.
                         you'll see {w}1 + 1 = 2{0}. math is mathing.

  {m}>> then make it yours{0}

     open hello.doll in any editor, change stuff, then:
     {c}doll run hello.doll{0}

  {m}>> stuff doll just gets right{0}

     show 0.1 + 0.2;           {d}// 0.3. not 0.30000000000000004. you're welcome{0}
     latte is 4.50 USD;
     show latte * 3;           {d}// 13.50 USD, to the cent{0}
     {d}// and 10 USD + 5 EUR? doll says no before anything runs. icon behaviour.{0}

  {m}>> commands that slap{0}

     {c}doll hello{0}          start here
     {c}doll run{0} file.doll  run a program
     {c}doll test{0}           vibe check: run your tests
     {c}doll check{0}          find mistakes without running anything
     {c}doll fmt{0}            tidy up your code
     {c}doll new{0} my_app     start a proper project
     {c}doll build{0}          turn it into an app that runs without doll
     {c}doll help{0}           literally everything else

  {m}>> using VS Code?{0} the Doll extension gives colours, live errors, hover and
     a run button. the installer adds it when VS Code is there.

  {d}the guide:{0} {guide}
  {d}lost? type{0} {c}doll{0} {d}and this pops up again. now go make money make sense.{0}

";

fn welcome() {
    let text = format!("\n{LOGO}{WELCOME}")
        .replace("{version}", env!("CARGO_PKG_VERSION"))
        .replace("{guide}", GUIDE);
    print!("{}", paint(&text));
}

/// `doll hello`: writes hello.doll here, unless it is already here, and runs it.
fn hello() -> ExitCode {
    let path = Path::new("hello.doll");
    if path.exists() {
        println!("hello.doll is already here, so doll left it as it is. running it:\n");
    } else if let Err(e) = std::fs::write(path, HELLO) {
        eprintln!("Can't make hello.doll in this folder: {e}.");
        return ExitCode::FAILURE;
    } else {
        println!("made hello.doll, your first doll program. running it:\n");
    }
    let code = with_target(Some("hello.doll"), "run", |t| {
        run_files(t, &DiskFiles, &doll_run::Options::default())
    });
    if code == ExitCode::SUCCESS {
        println!(
            "{}",
            paint(
                "\nit works. now open hello.doll, change something, and run it again:\n\n    {c}doll run hello.doll{0}\n"
            )
        );
    }
    code
}

/// Turns the colour tags in `text` into terminal colours, or removes them when the
/// output isn't a terminal that shows colour (or NO_COLOR is set).
fn paint(text: &str) -> String {
    const TAGS: [(&str, &str); 8] = [
        ("{g}", "\x1b[38;5;178m"),   // gold: the card
        ("{y}", "\x1b[1;38;5;220m"), // bright gold: the $
        ("{m}", "\x1b[38;5;121m"),   // mint: the ribbon
        ("{s}", "\x1b[1;38;5;229m"), // sparkles
        ("{c}", "\x1b[1;38;5;220m"), // commands
        ("{w}", "\x1b[1m"),          // bold
        ("{d}", "\x1b[38;5;245m"),   // quiet grey
        ("{0}", "\x1b[0m"),
    ];
    let colour = colour_allowed();
    let mut out = text.to_string();
    for (tag, code) in TAGS {
        out = out.replace(tag, if colour { code } else { "" });
    }
    out
}

fn colour_allowed() -> bool {
    use std::io::IsTerminal;
    let wanted = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
        && !std::env::var("TERM").is_ok_and(|t| t == "dumb")
        && std::io::stdout().is_terminal();
    wanted && terminal_shows_colour()
}

/// Windows consoles show colour once asked to.
#[cfg(windows)]
fn terminal_shows_colour() -> bool {
    enable_ansi_support::enable_ansi_support().is_ok()
}

#[cfg(not(windows))]
fn terminal_shows_colour() -> bool {
    true
}

/// " Doll files here: a.doll, b.doll" for an error message, or "" when there are none.
fn doll_files_hint(dir: &Path) -> String {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".doll"))
        .collect();
    if names.is_empty() {
        return String::new();
    }
    names.sort();
    let more = names.len() > 6;
    names.truncate(6);
    format!(
        "\nDoll files here: {}{}",
        names.join(", "),
        if more { ", …" } else { "" }
    )
}

fn upgrade() {
    println!(
        "You're on Doll {}. For the newest one, run the installer again:

  macOS and Linux:
    curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh

  Windows (PowerShell):
    irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex

It swaps in the newest release. Your projects stay exactly as they are.",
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

/// `doll serve`: the formulas of a program, for other languages. Problems go out as
/// JSON too, so the program on the other end can show them.
fn serve(target: &Target) -> ExitCode {
    let path = target.main.as_str();
    let loaded = match doll_load::load_with(path, &DiskFiles, &target.packages) {
        Ok(l) => l,
        Err(e) => {
            println!(
                "{}",
                serde_json::json!({ "error": format!("Can't read {path}: {e}") })
            );
            return ExitCode::FAILURE;
        }
    };
    let ok = loaded.check().is_empty();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match doll_serve::serve(&loaded, stdin.lock(), stdout.lock()) {
        Ok(()) if ok => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

/// `doll repl [--json] [file.doll]`
fn repl(args: &[String]) -> ExitCode {
    use doll_serve::repl::{Repl, serve, unfinished};
    use std::io::BufRead;

    let json = args.iter().any(|a| a == "--json");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let (main, packages, start) = match rest.as_slice() {
        [] => {
            let cwd = std::env::current_dir().unwrap_or_default();
            let packages = match doll_pkg::find_root(&cwd) {
                Some(_) => match target(None, "repl") {
                    Ok(t) => t.packages,
                    Err(code) => return code,
                },
                None => Packages::default(),
            };
            ("repl.doll".to_string(), packages, None)
        }
        [other, ..] if other.starts_with('-') => {
            return usage_error(&format!("`{other}` isn't an option of `doll repl`."));
        }
        [file] => match target(Some(file), "repl") {
            Ok(t) => match std::fs::read_to_string(&t.main) {
                Ok(text) => (t.main, t.packages, Some(text)),
                Err(e) => {
                    eprintln!("Can't read {}: {e}", t.main);
                    return ExitCode::FAILURE;
                }
            },
            Err(code) => return code,
        },
        [_, extra, ..] => {
            return usage_error(&format!(
                "`doll repl` takes one file, but `{extra}` is a second."
            ));
        }
    };
    let mut session = Repl::new(&main, packages);
    let opening = start.map(|text| session.submit(&text));

    if json {
        if let Some(r) = &opening
            && let Some(problem) = &r.problem
        {
            println!("{}", serde_json::json!({ "error": problem }));
            return ExitCode::FAILURE;
        }
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        return match serve(&mut session, stdin.lock(), stdout.lock()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }

    println!(
        "{}",
        paint(&format!(
            "{{w}}Doll {}{{0}} {{d}}— type a statement, or a calculation to see its value. {{c}}:help{{0}}{{d}} for more, {{c}}:quit{{0}}{{d}} to leave.{{0}}",
            env!("CARGO_PKG_VERSION")
        ))
    );
    let report = |reply: &doll_serve::repl::Reply| {
        print!("{}", reply.output);
        for chart in &reply.charts {
            println!(
                "{}",
                paint(&format!("{{d}}drew {}{{0}}", chart.path.display()))
            );
        }
        if let Some(problem) = &reply.problem {
            eprintln!("{problem}");
        }
    };
    if let Some(reply) = &opening {
        report(reply);
        if reply.problem.is_some() {
            return ExitCode::FAILURE;
        }
    }
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    loop {
        print!("{}", paint("{c}doll>{0} "));
        let _ = std::io::stdout().flush();
        let Some(Ok(mut entry)) = lines.next() else {
            println!();
            return ExitCode::SUCCESS;
        };
        while unfinished(&entry) {
            print!("{}", paint("{d}  ...{0} "));
            let _ = std::io::stdout().flush();
            match lines.next() {
                Some(Ok(more)) => {
                    entry.push('\n');
                    entry.push_str(&more);
                }
                _ => break,
            }
        }
        let command = entry.trim();
        match command.split_whitespace().next() {
            Some(":quit" | ":q" | ":exit") => return ExitCode::SUCCESS,
            Some(":help") => println!("{REPL_HELP}"),
            Some(":clear") => {
                session.clear();
                println!("Forgot every entry.");
            }
            Some(":undo") => {
                if session.undo() {
                    println!("Forgot the last entry.");
                } else {
                    println!("There's nothing to forget.");
                }
            }
            Some(":source") => println!("{}", session.source()),
            Some(":save") => match command.split_whitespace().nth(1) {
                Some(path) => match std::fs::write(path, session.source() + "\n") {
                    Ok(()) => println!("Saved the entries in {path}."),
                    Err(e) => eprintln!("Can't save {path}: {e}"),
                },
                None => eprintln!("Say where: `:save notes.doll`."),
            },
            Some(other) if other.starts_with(':') => {
                eprintln!("`{other}` isn't a command here; `:help` lists them.")
            }
            _ => report(&session.submit(&entry)),
        }
    }
}

const REPL_HELP: &str = "\
Type a statement, such as `rate is 5%;`, and it is kept: later entries can use it.
Type a calculation without `;`, such as `1_000 USD * rate`, to see its value.
A `{` keeps reading lines until its `}`.

  :undo          forget the last entry
  :clear         forget every entry
  :source        show the entries so far
  :save f.doll   save the entries as a program
  :quit          leave (or press Ctrl+D, or Ctrl+Z then Enter on Windows)";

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
