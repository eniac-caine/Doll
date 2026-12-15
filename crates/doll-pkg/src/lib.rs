//! Doll packages: a folder with a `doll.toml` that names the package and its
//! dependencies, and a `doll.lock` that records the exact version of every dependency,
//! so a build gives the same result on every machine and every year.
//!
//! ```toml
//! [package]
//! name = "loan_app"
//! version = "0.1.0"
//!
//! [dependencies]
//! loan_tools = { path = "../loan_tools" }
//! rates = { git = "https://github.com/someone/rates", tag = "v1.2.0" }
//! ```
//!
//! A package shares its names from `lib.doll`; `doll run` with no file runs `main.doll`.
//! Dependencies come from local folders, Git repositories (fetched with the `git`
//! command into `.doll/git/` of the package being built) or the package registry
//! (`rates = "1.2"`, see [`registry`]).

mod git;
pub mod registry;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

pub const MANIFEST: &str = "doll.toml";
pub const LOCK: &str = "doll.lock";
pub const LIB: &str = "lib.doll";
pub const MAIN: &str = "main.doll";

/// What `doll.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    /// In the order they are written.
    pub dependencies: Vec<(String, Source)>,
}

/// Where a dependency comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A folder, relative to the package that depends on it.
    Path(String),
    Git {
        url: String,
        reference: GitRef,
    },
    /// Versions from the package registry, such as `"1.2"`.
    Registry(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRef {
    /// Whatever the repository's default branch points to.
    Default,
    Tag(String),
    Branch(String),
    Rev(String),
}

impl GitRef {
    fn query(&self) -> String {
        match self {
            GitRef::Default => String::new(),
            GitRef::Tag(t) => format!("?tag={t}"),
            GitRef::Branch(b) => format!("?branch={b}"),
            GitRef::Rev(r) => format!("?rev={r}"),
        }
    }
}

/// A package and where each of its dependencies is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub dir: PathBuf,
    pub dependencies: BTreeMap<String, PathBuf>,
}

/// Every package a build needs, the one being built first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub packages: Vec<Package>,
}

/// The folder at or above `start` that holds a `doll.toml`.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        if d.join(MANIFEST).is_file() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// Checks a package name: lower-case letters, digits and `_`, starting with a letter,
/// and not a word or module name Doll already uses.
pub fn check_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && name.len() <= 64;
    if !ok {
        return Err(format!(
            "\"{name}\" can't be a package name: use lower-case letters, digits and `_`, starting with a letter, such as `loan_tools`."
        ));
    }
    if doll_syntax::Keyword::from_word(name).is_some() {
        return Err(format!(
            "`{name}` is a reserved word in Doll, so it can't name a package."
        ));
    }
    let library = doll_syntax::library::module(name).is_some()
        || doll_syntax::library::LATER_MODULES
            .iter()
            .any(|(m, _)| *m == name);
    if library {
        return Err(format!(
            "`{name}` is a standard library module, so a package can't have that name."
        ));
    }
    Ok(())
}

pub(crate) fn read_doc(path: &Path) -> Result<DocumentMut, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("Can't read {}: {e}.", path.display()))?;
    text.parse::<DocumentMut>()
        .map_err(|e| format!("{} isn't valid TOML: {}", path.display(), e.message()))
}

/// Reads the `doll.toml` in `dir`.
pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let doc = read_doc(&path)?;
    let shown = path.display();
    let package = doc
        .get("package")
        .and_then(Item::as_table_like)
        .ok_or_else(|| format!("{shown} needs a [package] section with the package's name."))?;
    let name = package
        .get("name")
        .and_then(Item::as_str)
        .ok_or_else(|| format!("{shown} needs `name = \"…\"` in [package]."))?
        .to_string();
    check_name(&name).map_err(|e| format!("{shown}: {e}"))?;
    let version = match package.get("version") {
        None => "0.0.0".to_string(),
        Some(v) => v
            .as_str()
            .ok_or_else(|| format!("{shown}: the version must be text, such as \"0.1.0\"."))?
            .to_string(),
    };
    let mut dependencies = Vec::new();
    if let Some(deps) = doc.get("dependencies") {
        let deps = deps
            .as_table_like()
            .ok_or_else(|| format!("{shown}: [dependencies] must be a table."))?;
        for (dep, item) in deps.iter() {
            check_name(dep).map_err(|e| format!("{shown}: {e}"))?;
            dependencies.push((dep.to_string(), source(item, dep, &shown.to_string())?));
        }
    }
    Ok(Manifest {
        name,
        version,
        dependencies,
    })
}

fn source(item: &Item, dep: &str, shown: &str) -> Result<Source, String> {
    if let Some(v) = item.as_str() {
        return Ok(Source::Registry(v.to_string()));
    }
    let table = item.as_table_like().ok_or_else(|| {
        format!("{shown}: dependency `{dep}` must say where it comes from, such as `{{ path = \"../{dep}\" }}`.")
    })?;
    let text = |key: &str| -> Result<Option<String>, String> {
        match table.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_str()
                .map(|s| Some(s.to_string()))
                .ok_or_else(|| format!("{shown}: `{key}` of dependency `{dep}` must be text.")),
        }
    };
    let known = ["path", "git", "tag", "branch", "rev", "version"];
    if let Some((key, _)) = table.iter().find(|(k, _)| !known.contains(k)) {
        return Err(format!(
            "{shown}: dependency `{dep}` has `{key}`, which Doll doesn't know; use `path` or `git` (with `tag`, `branch` or `rev`)."
        ));
    }
    match (text("path")?, text("git")?) {
        (Some(_), Some(_)) => Err(format!(
            "{shown}: dependency `{dep}` gives both `path` and `git`; choose one."
        )),
        (Some(p), None) => Ok(Source::Path(p)),
        (None, Some(url)) => {
            let refs: Vec<GitRef> = [
                text("tag")?.map(GitRef::Tag),
                text("branch")?.map(GitRef::Branch),
                text("rev")?.map(GitRef::Rev),
            ]
            .into_iter()
            .flatten()
            .collect();
            match refs.len() {
                0 => Ok(Source::Git {
                    url,
                    reference: GitRef::Default,
                }),
                1 => Ok(Source::Git {
                    url,
                    reference: refs.into_iter().next().expect("one"),
                }),
                _ => Err(format!(
                    "{shown}: dependency `{dep}` gives more than one of `tag`, `branch` and `rev`; choose one."
                )),
            }
        }
        (None, None) => match text("version")? {
            Some(v) => Ok(Source::Registry(v)),
            None => Err(format!(
                "{shown}: dependency `{dep}` must say where it comes from: `path = \"…\"` or `git = \"…\"`."
            )),
        },
    }
}

/// Makes a new package `name` inside `parent`: `doll new`.
pub fn create(parent: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let dir = parent.join(name);
    if dir.exists() {
        return Err(format!(
            "{} already exists, so doll left it alone. Pick another name, such as `doll new {name}_app`.",
            dir.display()
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("Can't make {}: {e}.", dir.display()))?;
    let files = [
        (
            MANIFEST,
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n"),
        ),
        (
            LIB,
            format!(
                "// lib.doll: what other packages get with `use {name};`.\n\
                 // Only what is marked `shared` can be used from outside.\n\
                 \n\
                 shared formula monthly_payment(amount as money, yearly_rate as percent, months as whole) {{\n\
                 \x20   r is yearly_rate / 12;\n\
                 \x20   answer round amount * r / (1 - (1 + r) ^ -months) to 2 decimals;\n\
                 }}\n\
                 \n\
                 test \"a 30-year loan\" {{\n\
                 \x20   expect monthly_payment(200_000 USD, 6%, 360) == 1199.10 USD;\n\
                 }}\n"
            ),
        ),
        (
            MAIN,
            [
                "// main.doll: your program. Run it with `doll run`.",
                "",
                "show \"1 + 1 =\", 1 + 1;",
                "",
                "// `doll test` runs the tests.",
                "test \"adding works\" {",
                "    expect 1 + 1 == 2;",
                "}",
                "",
            ]
            .join("\n"),
        ),
        (".gitignore", ".doll/\n".to_string()),
    ];
    for (file, text) in files {
        let path = dir.join(file);
        fs::write(&path, text).map_err(|e| format!("Can't write {}: {e}.", path.display()))?;
    }
    Ok(dir)
}

/// Adds or replaces dependency `name` in the `doll.toml` in `root`, keeping the rest
/// of the file as it was. Gives the old text, to put back if the dependency doesn't work.
pub fn add_dependency(root: &Path, name: &str, source: &Source) -> Result<String, String> {
    check_name(name)?;
    let path = root.join(MANIFEST);
    let old =
        fs::read_to_string(&path).map_err(|e| format!("Can't read {}: {e}.", path.display()))?;
    let mut doc = read_doc(&path)?;
    let own = read_manifest(root)?.name;
    if own == name {
        return Err(format!("A package can't depend on itself (`{name}`)."));
    }
    if !doc.contains_key("dependencies") {
        doc.insert("dependencies", Item::Table(Table::new()));
    }
    let deps = doc["dependencies"]
        .as_table_like_mut()
        .ok_or_else(|| format!("{}: [dependencies] must be a table.", path.display()))?;
    let mut entry = InlineTable::new();
    match source {
        Source::Path(p) => {
            entry.insert("path", Value::from(p.as_str()));
        }
        Source::Git { url, reference } => {
            entry.insert("git", Value::from(url.as_str()));
            match reference {
                GitRef::Default => {}
                GitRef::Tag(t) => {
                    entry.insert("tag", Value::from(t.as_str()));
                }
                GitRef::Branch(b) => {
                    entry.insert("branch", Value::from(b.as_str()));
                }
                GitRef::Rev(r) => {
                    entry.insert("rev", Value::from(r.as_str()));
                }
            }
        }
        Source::Registry(v) => {
            entry.insert("version", Value::from(v.as_str()));
        }
    }
    deps.insert(name, Item::Value(Value::InlineTable(entry)));
    fs::write(&path, doc.to_string())
        .map_err(|e| format!("Can't write {}: {e}.", path.display()))?;
    Ok(old)
}

/// One line of `doll.lock`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Locked {
    name: String,
    version: String,
    /// `path+../dir` or `git+URL?tag=v1#COMMIT`.
    source: String,
}

impl Locked {
    /// For a Git dependency: the source as asked for, and the exact commit.
    fn git(&self) -> Option<(&str, &str)> {
        self.source.strip_prefix("git+")?.rsplit_once('#')
    }

    /// For a registry dependency: the repository, the version and the exact commit.
    fn registry(&self) -> Option<(&str, &str, &str)> {
        let (rest, commit) = self.source.strip_prefix("registry+")?.rsplit_once('#')?;
        let (url, version) = rest.rsplit_once("?version=")?;
        Some((url, version, commit))
    }
}

fn read_lock(root: &Path) -> Result<Vec<Locked>, String> {
    let path = root.join(LOCK);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let doc = read_doc(&path)?;
    let mut out = Vec::new();
    if let Some(list) = doc.get("package").and_then(Item::as_array_of_tables) {
        for t in list.iter() {
            let field = |k: &str| t.get(k).and_then(Item::as_str).unwrap_or("").to_string();
            out.push(Locked {
                name: field("name"),
                version: field("version"),
                source: field("source"),
            });
        }
    }
    Ok(out)
}

fn lock_text(entries: &[Locked]) -> String {
    let mut s = String::from(
        "# Written by doll: the exact version of every package this one uses, so every\n\
         # build gives the same results. Don't edit it; `doll update` refreshes it.\n\
         version = 1\n",
    );
    for e in entries {
        s.push_str(&format!(
            "\n[[package]]\nname = {}\nversion = {}\nsource = {}\n",
            Value::from(e.name.as_str()),
            Value::from(e.version.as_str()),
            Value::from(e.source.as_str()),
        ));
    }
    s
}

/// `to` written relative to `from`, with `/` separators.
fn relative(from: &Path, to: &Path) -> String {
    let a: Vec<_> = from.components().collect();
    let b: Vec<_> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return to.to_string_lossy().replace('\\', "/");
    }
    let mut parts: Vec<String> = vec!["..".into(); a.len() - common];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// Whether a Git URL is a folder on this computer, written relative to a package.
fn is_local(url: &str) -> bool {
    !url.contains("://")
        && !(url.contains('@') && url.contains(':'))
        && !Path::new(url).is_absolute()
}

/// Finds every package the package in `root` needs, fetching Git dependencies that
/// aren't here yet, and writes `doll.lock`. With `update`, Git dependencies move to
/// the latest commit of what they ask for instead of the locked one.
pub fn resolve(root: &Path, update: bool) -> Result<Resolved, String> {
    resolve_with(root, update, &registry::location(), &registry::cache())
}

/// [`resolve`], with the registry at `location`, kept in `cache` when it is a Git
/// repository.
pub fn resolve_with(
    root: &Path,
    update: bool,
    location: &str,
    cache: &Path,
) -> Result<Resolved, String> {
    let locked = if update { Vec::new() } else { read_lock(root)? };
    let mut locked_commits: HashMap<(String, String), String> = HashMap::new();
    let mut locked_registry = HashMap::new();
    for l in &locked {
        if let Some((asked, commit)) = l.git() {
            locked_commits.insert((l.name.clone(), asked.to_string()), commit.to_string());
        }
        if let Some((url, version, commit)) = l.registry() {
            locked_registry.insert(
                l.name.clone(),
                (url.to_string(), version.to_string(), commit.to_string()),
            );
        }
    }
    let mut state = State {
        root: root.to_path_buf(),
        locked: locked_commits,
        locked_registry,
        registry: (location.to_string(), cache.to_path_buf()),
        index: None,
        lock: Vec::new(),
        packages: Vec::new(),
        seen: HashMap::new(),
    };
    let manifest = read_manifest(root)?;
    state.visit(root.to_path_buf(), manifest, &mut Vec::new())?;
    state.lock.sort();
    state.lock.dedup();
    let text = lock_text(&state.lock);
    let path = root.join(LOCK);
    // Git may check the lock out with Windows line endings; that is no change.
    let current = fs::read_to_string(&path)
        .ok()
        .map(|t| t.replace("\r\n", "\n"));
    if state.lock.is_empty() && current.is_none() {
        // A package without dependencies needs no lock file.
    } else if current.as_deref() != Some(text.as_str()) {
        fs::write(&path, text).map_err(|e| format!("Can't write {}: {e}.", path.display()))?;
    }
    Ok(Resolved {
        packages: state.packages,
    })
}

struct State {
    root: PathBuf,
    locked: HashMap<(String, String), String>,
    /// Registry dependencies in `doll.lock`: repository, version and commit, by name.
    locked_registry: HashMap<String, (String, String, String)>,
    /// Where the registry is, and where its copy is kept.
    registry: (String, PathBuf),
    /// The registry, once a dependency needed it.
    index: Option<registry::Index>,
    lock: Vec<Locked>,
    packages: Vec<Package>,
    /// Packages already visited, by their real folder.
    seen: HashMap<PathBuf, usize>,
}

impl State {
    /// The registry, brought up to date the first time it is needed.
    fn index(&mut self) -> Result<&registry::Index, String> {
        if self.index.is_none() {
            let (location, cache) = &self.registry;
            self.index = Some(registry::Index::open(location, cache, true)?);
        }
        Ok(self.index.as_ref().expect("opened above"))
    }

    /// Fetches the version of registry dependency `name` that `text` asks for: its
    /// folder, how `doll.lock` records it, and the version.
    fn fetch_registry(
        &mut self,
        name: &str,
        text: &str,
    ) -> Result<(PathBuf, String, String), String> {
        let req = registry::Requirement::parse(text).ok_or_else(|| {
            format!(
                "`{name} = \"{text}\"` isn't a version Doll understands: write one such as \"1.2\", \"1.2.3\" or \"=1.2.3\"."
            )
        })?;
        let locked = self
            .locked_registry
            .get(name)
            .filter(|(_, v, _)| registry::Version::parse(v).is_some_and(|v| req.matches(v)))
            .cloned();
        let (url, version, reference, expected, locked_commit) = match locked {
            Some((url, version, commit)) => (url, version, GitRef::Default, None, Some(commit)),
            None => {
                let index = self.index()?;
                let entry = index.entry(name)?.ok_or_else(|| {
                    format!(
                        "There's no package called `{name}` in the registry ({}). `doll search {name}` looks for similar ones.",
                        index.location
                    )
                })?;
                let release = entry.best(&req).ok_or_else(|| {
                    let have: Vec<String> = entry
                        .versions
                        .iter()
                        .map(|r| r.version.to_string())
                        .collect();
                    format!(
                        "No version of `{name}` matches \"{text}\"; the registry has {}.",
                        if have.is_empty() {
                            "none".to_string()
                        } else {
                            have.join(", ")
                        }
                    )
                })?;
                (
                    entry.repository.clone(),
                    release.version.to_string(),
                    GitRef::Tag(release.tag.clone()),
                    release.commit.clone(),
                    None,
                )
            }
        };
        let (dir, commit) =
            git::fetch(&self.root, name, &url, &reference, locked_commit.as_deref())?;
        if let Some(expected) = expected
            && expected != commit
        {
            return Err(format!(
                "The registry says `{name}` {version} is commit {expected}, but its tag in {url} now points to {commit}. Doll won't use a tag that moved; ask the package's maker."
            ));
        }
        Ok((
            dir,
            format!("registry+{url}?version={version}#{commit}"),
            version,
        ))
    }

    fn visit(
        &mut self,
        dir: PathBuf,
        manifest: Manifest,
        chain: &mut Vec<String>,
    ) -> Result<(), String> {
        let real = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if self.seen.contains_key(&real) {
            return Ok(());
        }
        self.seen.insert(real, self.packages.len());
        let index = self.packages.len();
        self.packages.push(Package {
            name: manifest.name.clone(),
            dir: dir.clone(),
            dependencies: BTreeMap::new(),
        });
        chain.push(manifest.name.clone());
        for (name, source) in &manifest.dependencies {
            if chain.contains(name) {
                let mut circle = chain.clone();
                circle.push(name.clone());
                return Err(format!(
                    "These packages depend on each other in a circle: {}.",
                    circle.join(" → ")
                ));
            }
            let mut published = None;
            let (dep_dir, lock_source) = match source {
                Source::Path(p) => {
                    let d = dir.join(p);
                    let shown = relative(&self.root, &d);
                    (d, format!("path+{shown}"))
                }
                Source::Git { url, reference } => {
                    let url = if is_local(url) {
                        dir.join(url).to_string_lossy().replace('\\', "/")
                    } else {
                        url.clone()
                    };
                    let asked = format!("{url}{}", reference.query());
                    let locked = self.locked.get(&(name.clone(), asked.clone())).cloned();
                    let (d, commit) =
                        git::fetch(&self.root, name, &url, reference, locked.as_deref())?;
                    (d, format!("git+{asked}#{commit}"))
                }
                Source::Registry(v) => {
                    let (d, lock_source, version) = self.fetch_registry(name, v)?;
                    published = Some(version);
                    (d, lock_source)
                }
            };
            if !dep_dir.join(MANIFEST).is_file() {
                return Err(format!(
                    "Package `{name}` should be in {}, but there's no {MANIFEST} there.",
                    dep_dir.display()
                ));
            }
            let dep = read_manifest(&dep_dir)?;
            if dep.name != *name {
                return Err(format!(
                    "The package in {} is called `{}`, not `{name}`.",
                    dep_dir.display(),
                    dep.name
                ));
            }
            if let Some(version) = published
                && dep.version != version
            {
                return Err(format!(
                    "The registry has `{name}` {version}, but the doll.toml at that tag says version {}.",
                    dep.version
                ));
            }
            if !dep_dir.join(LIB).is_file() {
                return Err(format!(
                    "Package `{name}` has no {LIB}, so it shares nothing ({}).",
                    dep_dir.display()
                ));
            }
            self.lock.push(Locked {
                name: name.clone(),
                version: dep.version.clone(),
                source: lock_source,
            });
            self.packages[index]
                .dependencies
                .insert(name.clone(), dep_dir.clone());
            self.visit(dep_dir, dep, chain)?;
        }
        chain.pop();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
