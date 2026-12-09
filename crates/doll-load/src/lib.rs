//! Loads a Doll program: its main file, every file it uses, and the standard library
//! modules it uses, checks each `use`, and joins them into one program.
//!
//! Each file's text is placed in one combined text, so every span in the program points
//! to exactly one place in one file ([`SourceMap`]). Names defined in a used file get a
//! tag ([`doll_syntax::TAG`]) that makes them unique, and every reference is rewritten
//! to the tagged name it means. The type checker and the interpreter then work on one
//! ordinary program, and messages show names without tags.

mod rename;

use doll_syntax::ast::{Program, Stmt, StmtKind, UseSource};
use doll_syntax::library;
use doll_syntax::{Diagnostic, SourceFile, Span, parse_at};
use std::collections::HashMap;
use std::io;

/// Where source files come from.
pub trait Files {
    fn read(&self, path: &str) -> io::Result<String>;
}

/// Files on disk.
pub struct DiskFiles;

impl Files for DiskFiles {
    fn read(&self, path: &str) -> io::Result<String> {
        std::fs::read_to_string(path)
    }
}

/// Files held in memory, by path, such as those inside a built program.
#[derive(Default)]
pub struct MemoryFiles {
    pub files: HashMap<String, String>,
}

impl Files for MemoryFiles {
    fn read(&self, path: &str) -> io::Result<String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not in this program"))
    }
}

/// The packages a program can use: for each package folder, where each of its
/// dependencies is. Paths are normalised, with `/` separators, like file paths.
#[derive(Debug, Clone, Default)]
pub struct Packages {
    pub roots: Vec<PackageRoot>,
}

/// One package and its dependencies.
#[derive(Debug, Clone, Default)]
pub struct PackageRoot {
    /// The package's folder; empty for the current folder.
    pub dir: String,
    /// Each dependency's name and folder.
    pub deps: HashMap<String, String>,
}

/// The file a package shares its names from.
pub const PACKAGE_LIB: &str = "lib.doll";

/// Whether `file` is inside folder `dir`.
fn inside(dir: &str, file: &str) -> bool {
    if dir.is_empty() {
        !file.starts_with("../") && !file.starts_with('/') && file.chars().nth(1) != Some(':')
    } else {
        file.starts_with(&format!("{dir}/"))
    }
}

impl Packages {
    /// The package that `file` belongs to: the innermost package folder holding it.
    pub fn owner(&self, file: &str) -> Option<&PackageRoot> {
        self.roots
            .iter()
            .filter(|r| inside(&r.dir, file))
            .max_by_key(|r| r.dir.len() + usize::from(!r.dir.is_empty()))
    }
}

/// The texts of all files of a program, joined, and where each one starts.
#[derive(Debug, Clone, Default)]
pub struct SourceMap {
    pub text: String,
    files: Vec<(String, usize, usize)>,
}

impl SourceMap {
    fn add(&mut self, name: &str, text: &str) -> usize {
        let start = self.text.len();
        self.text.push_str(text);
        self.text.push('\n');
        self.files.push((name.to_string(), start, text.len()));
        start
    }

    /// Where each file starts in the joined text.
    pub fn starts(&self) -> Vec<usize> {
        self.files.iter().map(|f| f.1).collect()
    }

    /// The file holding `offset` in the joined text: its path, and where it starts.
    pub fn locate(&self, offset: usize) -> Option<(&str, usize)> {
        self.file_at(offset)
            .map(|(name, start, _)| (name.as_str(), *start))
    }

    fn file_at(&self, offset: usize) -> Option<&(String, usize, usize)> {
        self.files
            .iter()
            .rev()
            .find(|(_, start, _)| *start <= offset)
    }

    /// Formats a problem in the file it belongs to.
    pub fn render(&self, d: &Diagnostic) -> String {
        match self.file_at(d.span.start) {
            Some((name, start, len)) => {
                let file = SourceFile::new(name.clone(), &self.text[*start..*start + *len]);
                let local = Diagnostic {
                    message: d.message.clone(),
                    span: Span::new(
                        (d.span.start - start).min(*len),
                        (d.span.end.saturating_sub(*start)).min(*len),
                    ),
                    help: d.help.clone(),
                };
                local.render(&file)
            }
            None => format!("{}\n", d.message),
        }
    }
}

/// A loaded program.
pub struct Loaded {
    pub program: Program,
    pub map: SourceMap,
    /// Problems with grammar or with `use`. Empty if the program can be type-checked.
    pub problems: Vec<Diagnostic>,
    /// Every file of the program written by people, main file first: its path and text.
    pub files: Vec<(String, String)>,
}

impl Loaded {
    /// All problems: those found while loading, and otherwise the type checker's.
    pub fn check(&self) -> Vec<Diagnostic> {
        if !self.problems.is_empty() {
            return self.problems.clone();
        }
        doll_types::check_files(&self.program, &self.map.text, &self.map.starts())
    }

    /// All problems, as [`Loaded::check`], and what each name is where it is written
    /// (none if the program didn't load cleanly).
    pub fn check_with_facts(&self) -> (Vec<Diagnostic>, Vec<doll_types::Fact>) {
        if !self.problems.is_empty() {
            return (self.problems.clone(), Vec::new());
        }
        doll_types::check_with_facts(&self.program, &self.map.text, &self.map.starts())
    }
}

/// Lexically normalises a path: `/` separators, no `.`, and `..` resolved where it can be.
pub fn normalise(path: &str) -> String {
    let path = path.replace('\\', "/");
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            p => parts.push(p),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// The path of `path` written in `from`, relative to the folder of `from`.
fn resolve(from: &str, path: &str) -> String {
    let path = path.replace('\\', "/");
    // A path with a drive letter or a leading `/` is already complete.
    if path.starts_with('/') || path.chars().nth(1) == Some(':') {
        return normalise(&path);
    }
    match from.rfind('/') {
        Some(i) => normalise(&format!("{}/{path}", &from[..i])),
        None => normalise(&path),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum UnitKind {
    Main,
    File,
    Module,
}

struct Unit {
    /// A path for files; a module name for modules.
    name: String,
    text: String,
    kind: UnitKind,
    /// What this unit's names are tagged with; empty for the main file.
    tag: String,
    /// Where the unit's own `use`s lead: one entry per `use`, in order.
    uses: Vec<Option<usize>>,
    program: Program,
}

/// Loads the program whose main file is `main`.
pub fn load(main: &str, files: &dyn Files) -> io::Result<Loaded> {
    load_with(main, files, &Packages::default())
}

/// Loads the program whose main file is `main`, with `packages` available to `use`.
pub fn load_with(main: &str, files: &dyn Files, packages: &Packages) -> io::Result<Loaded> {
    let main = normalise(main);
    let text = files.read(&main)?;
    let mut loader = Loader {
        files,
        packages,
        units: Vec::new(),
        by_name: HashMap::new(),
        problems: Vec::new(),
    };
    loader.add_unit(&main, text, UnitKind::Main);
    loader.discover(0, &mut Vec::new());
    Ok(loader.finish())
}

/// Loads a single program from text, with no other files available. Used by tests and
/// tools; standard library modules still work.
pub fn load_text(name: &str, text: &str) -> Loaded {
    let mut files = MemoryFiles::default();
    files.files.insert(normalise(name), text.to_string());
    load(name, &files).expect("the text was just added")
}

struct Loader<'f> {
    files: &'f dyn Files,
    packages: &'f Packages,
    units: Vec<Unit>,
    by_name: HashMap<(UnitKind, String), usize>,
    /// Problems found before the final parse, with spans local to their unit:
    /// (unit, span, message, help).
    problems: Vec<(usize, Diagnostic)>,
}

impl Loader<'_> {
    fn add_unit(&mut self, name: &str, text: String, kind: UnitKind) -> usize {
        let id = self.units.len();
        let tag = match kind {
            UnitKind::Main => String::new(),
            UnitKind::File => format!("f{id}"),
            UnitKind::Module => name.to_string(),
        };
        let program = doll_syntax::parse(&text).program;
        let key_kind = if kind == UnitKind::Main {
            UnitKind::File
        } else {
            kind
        };
        self.by_name.insert((key_kind, name.to_string()), id);
        self.units.push(Unit {
            name: name.to_string(),
            text,
            kind,
            tag,
            uses: Vec::new(),
            program,
        });
        id
    }

    /// Finds and loads everything `unit` uses, depth first. `stack` holds the files
    /// being loaded, to find circles.
    fn discover(&mut self, unit: usize, stack: &mut Vec<usize>) {
        stack.push(unit);
        let uses: Vec<(UseSource, Span)> = self.units[unit]
            .program
            .statements
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Use(u) => Some((u.source.clone(), s.span)),
                _ => None,
            })
            .collect();
        let mut targets = Vec::new();
        for (source, span) in uses {
            let target = match source {
                UseSource::Module(name) => self.module_unit(unit, &name.text, name.span, stack),
                UseSource::File {
                    path,
                    span: path_span,
                } => {
                    let full = resolve(&self.units[unit].name, &path);
                    self.file_unit(unit, &full, span, path_span, stack, &|reason| {
                        (
                            format!("Can't use \"{path}\": {reason} ({full})."),
                            "paths are relative to the file that contains the `use`".into(),
                        )
                    })
                }
            };
            targets.push(target);
        }
        self.units[unit].uses = targets;
        stack.pop();
    }

    /// Loads the file at `full`, or finds it already loaded. `missing` gives the
    /// message and help when it can't be read.
    fn file_unit(
        &mut self,
        unit: usize,
        full: &str,
        span: Span,
        path_span: Span,
        stack: &mut Vec<usize>,
        missing: &dyn Fn(&str) -> (String, String),
    ) -> Option<usize> {
        match self
            .by_name
            .get(&(UnitKind::File, full.to_string()))
            .copied()
        {
            Some(existing) => {
                if let Some(pos) = stack.iter().position(|u| *u == existing) {
                    let mut chain: Vec<String> = stack[pos..]
                        .iter()
                        .map(|u| self.units[*u].name.clone())
                        .collect();
                    chain.push(full.to_string());
                    self.problem(
                        unit,
                        span,
                        format!(
                            "These files use each other in a circle: {}.",
                            chain.join(" → ")
                        ),
                        Some("move what they both need into a third file that both use"),
                    );
                    None
                } else {
                    Some(existing)
                }
            }
            None => match self.files.read(full) {
                Ok(text) => {
                    let id = self.add_unit(full, text, UnitKind::File);
                    self.discover(id, stack);
                    Some(id)
                }
                Err(e) => {
                    let reason = if e.kind() == io::ErrorKind::NotFound {
                        "there is no such file".to_string()
                    } else {
                        e.to_string()
                    };
                    let (message, help) = missing(&reason);
                    self.problem(unit, path_span, message, Some(&help));
                    None
                }
            },
        }
    }

    fn module_unit(
        &mut self,
        unit: usize,
        name: &str,
        span: Span,
        stack: &mut Vec<usize>,
    ) -> Option<usize> {
        if let Some(id) = self.by_name.get(&(UnitKind::Module, name.to_string())) {
            return Some(*id);
        }
        // A package this file's package depends on.
        let package = self
            .packages
            .owner(&self.units[unit].name)
            .and_then(|root| root.deps.get(name))
            .cloned();
        if let Some(dir) = package {
            let lib = normalise(&format!("{dir}/{PACKAGE_LIB}"));
            return self.file_unit(unit, &lib, span, span, stack, &|reason| {
                (
                    format!("Can't use package `{name}`: its {PACKAGE_LIB} can't be read: {reason} ({lib})."),
                    format!("a package shares its names from {PACKAGE_LIB}, next to its doll.toml"),
                )
            });
        }
        match library::module(name) {
            Some(m) => Some(self.add_unit(name, m.prelude.to_string(), UnitKind::Module)),
            None => {
                let (message, help) = match library::LATER_MODULES.iter().find(|(n, _)| *n == name)
                {
                    Some((_, version)) => (
                        format!(
                            "Module `{name}` isn't available yet: it arrives in Doll {version}."
                        ),
                        None,
                    ),
                    None if self.packages.owner(&self.units[unit].name).is_some() => (
                        format!("There's no standard module or package called `{name}`."),
                        Some(format!(
                            "to use a package, add it with `doll add {name} --path …` or `--git …`; the modules are {}",
                            library::MODULES
                                .iter()
                                .map(|m| format!("`{}`", m.name))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                    ),
                    None => (
                        format!("There's no standard module called `{name}`."),
                        Some(format!(
                            "the modules are {}; to use a file, put its name in quotes: `use \"{name}.doll\";`; packages need a doll.toml (`doll new`)",
                            library::MODULES
                                .iter()
                                .map(|m| format!("`{}`", m.name))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                    ),
                };
                self.problems.push((
                    unit,
                    match help {
                        Some(h) => Diagnostic::new(message, span).with_help(h),
                        None => Diagnostic::new(message, span),
                    },
                ));
                None
            }
        }
    }

    fn problem(&mut self, unit: usize, span: Span, message: String, help: Option<&str>) {
        let mut d = Diagnostic::new(message, span);
        if let Some(h) = help {
            d = d.with_help(h);
        }
        self.problems.push((unit, d));
    }

    /// Lays the units out in one text, dependencies first, parses each in place, and
    /// joins them into one program.
    fn finish(mut self) -> Loaded {
        // Dependencies before the files that use them, so values are named before use.
        let mut order = Vec::new();
        let mut seen = vec![false; self.units.len()];
        fn visit(u: usize, units: &[Unit], seen: &mut Vec<bool>, order: &mut Vec<usize>) {
            if seen[u] {
                return;
            }
            seen[u] = true;
            for t in units[u].uses.iter().flatten() {
                visit(*t, units, seen, order);
            }
            order.push(u);
        }
        visit(0, &self.units, &mut seen, &mut order);

        let mut map = SourceMap::default();
        let mut bases = vec![0; self.units.len()];
        let mut diagnostics = Vec::new();
        for &u in &order {
            let unit = &self.units[u];
            let shown = match unit.kind {
                UnitKind::Module => format!("the `{}` module", unit.name),
                _ => unit.name.clone(),
            };
            bases[u] = map.add(&shown, &unit.text);
            let parsed = parse_at(&unit.text, bases[u]);
            diagnostics.extend(parsed.diagnostics);
            self.units[u].program = parsed.program;
        }
        for (u, mut d) in std::mem::take(&mut self.problems) {
            d.span = Span::new(d.span.start + bases[u], d.span.end + bases[u]);
            diagnostics.push(d);
        }

        let mut statements: Vec<Stmt> = Vec::new();
        if diagnostics.is_empty() {
            let mut renamer = rename::Renamer::new(&self.units, &order);
            for &u in &order {
                statements.extend(renamer.unit(u, &mut diagnostics));
            }
        }
        diagnostics.sort_by_key(|d| (d.span.start, d.span.end));

        let files = std::iter::once(0)
            .chain(order.iter().copied().filter(|u| *u != 0))
            .filter(|u| self.units[*u].kind != UnitKind::Module)
            .map(|u| (self.units[u].name.clone(), self.units[u].text.clone()))
            .collect();
        Loaded {
            program: Program { statements },
            map,
            problems: diagnostics,
            files,
        }
    }
}

#[cfg(test)]
mod tests;
