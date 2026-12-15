//! The package registry (Doll 0.12): an index of packages, kept as a Git repository.
//!
//! The index holds one file per package, `packages/<name>.toml`:
//!
//! ```toml
//! name = "rates"
//! description = "Central bank rates"
//! repository = "https://github.com/someone/rates"
//!
//! [[versions]]
//! version = "1.2.0"
//! tag = "v1.2.0"
//! commit = "…"        # the commit the tag pointed to when it was published
//! ```
//!
//! A package's code stays in its own repository; the index only says where each version
//! is. A dependency written `rates = "1.2"` takes the newest version that is
//! compatible: 1.2.0 or later, before 2.0.0. `doll.lock` then records the exact version
//! and commit, so later builds need neither the index nor the network.
//!
//! The index is the one at [`DEFAULT_REGISTRY`] unless `DOLL_REGISTRY` names another
//! Git repository, or a folder on this computer.

use crate::git;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item};

/// Where the public index is.
pub const DEFAULT_REGISTRY: &str = "https://github.com/eniac-caine/doll-registry";

/// The index to use: `DOLL_REGISTRY`, or else the public one.
pub fn location() -> String {
    std::env::var("DOLL_REGISTRY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_REGISTRY.to_string())
}

/// A version number: major, minor and patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.trim().split('.');
        let mut next = || -> Option<u64> {
            let p = parts.next()?;
            (!p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p == "0" || !p.starts_with('0')))
            .then(|| p.parse().ok())
            .flatten()
        };
        let v = Version(next()?, next()?, next()?);
        parts.next().is_none().then_some(v)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Which versions a dependency accepts: `"1.2"` takes any compatible version from 1.2.0
/// on, and `"=1.2.3"` only that one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    exact: bool,
    /// The parts written: one, two or three.
    parts: Vec<u64>,
}

impl Requirement {
    pub fn parse(text: &str) -> Option<Requirement> {
        let text = text.trim();
        let (exact, rest) = match text.strip_prefix('=') {
            Some(r) => (true, r.trim()),
            None => (false, text.strip_prefix('^').unwrap_or(text)),
        };
        let parts: Vec<u64> = rest
            .split('.')
            .map(|p| {
                (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| p.parse().ok())
                    .flatten()
            })
            .collect::<Option<_>>()?;
        if parts.is_empty() || parts.len() > 3 || (exact && parts.len() != 3) {
            return None;
        }
        Some(Requirement { exact, parts })
    }

    pub fn matches(&self, v: Version) -> bool {
        let at = |i: usize| self.parts.get(i).copied().unwrap_or(0);
        let lowest = Version(at(0), at(1), at(2));
        if self.exact {
            return v == lowest;
        }
        if v < lowest {
            return false;
        }
        // Compatible means the same first part that isn't zero, as with Cargo.
        match (self.parts.len(), lowest) {
            (_, Version(major, _, _)) if major > 0 => v.0 == major,
            (1, _) => v.0 == 0,
            (_, Version(0, minor, _)) if minor > 0 => v.0 == 0 && v.1 == minor,
            (2, _) => v.0 == 0 && v.1 == 0,
            _ => v == lowest,
        }
    }
}

/// One published version of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The Git tag that holds it.
    pub tag: String,
    /// The commit the tag pointed to when it was published, if the index records it.
    pub commit: Option<String>,
}

/// What the index says about one package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub description: String,
    pub repository: String,
    /// Oldest first.
    pub versions: Vec<Release>,
}

impl Entry {
    /// The newest version `req` accepts.
    pub fn best(&self, req: &Requirement) -> Option<&Release> {
        self.versions
            .iter()
            .filter(|r| req.matches(r.version))
            .max_by_key(|r| r.version)
    }

    pub fn newest(&self) -> Option<&Release> {
        self.versions.iter().max_by_key(|r| r.version)
    }

    /// The entry as the index file holds it.
    pub fn to_toml(&self) -> String {
        let q = |s: &str| toml_edit::Value::from(s).to_string();
        let mut out = format!(
            "name = {}\ndescription = {}\nrepository = {}\n",
            q(&self.name),
            q(&self.description),
            q(&self.repository)
        );
        let mut versions = self.versions.clone();
        versions.sort_by_key(|a| a.version);
        for r in &versions {
            out.push_str(&format!(
                "\n[[versions]]\nversion = {}\ntag = {}\n",
                q(&r.version.to_string()),
                q(&r.tag)
            ));
            if let Some(c) = &r.commit {
                out.push_str(&format!("commit = {}\n", q(c)));
            }
        }
        out
    }
}

/// An index, read from a folder.
pub struct Index {
    dir: PathBuf,
    /// Where it came from, for messages.
    pub location: String,
}

impl Index {
    /// Opens the index at `location`: a folder as it is, or a Git repository fetched into
    /// `cache` (brought up to date when `refresh` is set, or when it isn't there yet).
    /// If the network fails, a copy already in `cache` is used.
    pub fn open(location: &str, cache: &Path, refresh: bool) -> Result<Index, String> {
        let folder = Path::new(location);
        if folder.is_dir() {
            return Ok(Index {
                dir: folder.to_path_buf(),
                location: location.to_string(),
            });
        }
        let have = cache.join("packages").is_dir() || cache.join(".git").is_dir();
        if (!have || refresh)
            && let Err(e) = git::mirror(location, cache)
            && !have
        {
            return Err(format!(
                "Can't fetch the package registry from {location}: {e}"
            ));
        }
        Ok(Index {
            dir: cache.to_path_buf(),
            location: location.to_string(),
        })
    }

    /// The entry for package `name`, if the index has one.
    pub fn entry(&self, name: &str) -> Result<Option<Entry>, String> {
        let path = self.dir.join(entry_path(name));
        if !path.is_file() {
            return Ok(None);
        }
        read_entry(&path).map(Some)
    }

    /// Every entry whose name or description has all of `words`, by name.
    pub fn search(&self, words: &[String]) -> Result<Vec<Entry>, String> {
        let dir = self.dir.join("packages");
        let mut found = Vec::new();
        let Ok(list) = fs::read_dir(&dir) else {
            return Ok(found);
        };
        let mut paths: Vec<PathBuf> = list
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        paths.sort();
        for path in paths {
            let entry = read_entry(&path)?;
            let text = format!("{} {}", entry.name, entry.description).to_lowercase();
            if words.iter().all(|w| text.contains(&w.to_lowercase())) {
                found.push(entry);
            }
        }
        Ok(found)
    }
}

/// Where the index is kept on this computer: `.doll/registry` in the home folder.
pub fn cache() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join(".doll").join("registry")
}

fn read_entry(path: &Path) -> Result<Entry, String> {
    let shown = path.display();
    let text = fs::read_to_string(path).map_err(|e| format!("Can't read {shown}: {e}."))?;
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("{shown} isn't valid TOML: {}", e.message()))?;
    let field = |k: &str| doc.get(k).and_then(Item::as_str).map(str::to_string);
    let name = field("name").ok_or_else(|| format!("{shown} needs `name`."))?;
    let repository = field("repository").ok_or_else(|| format!("{shown} needs `repository`."))?;
    let mut versions = Vec::new();
    if let Some(list) = doc.get("versions").and_then(Item::as_array_of_tables) {
        for t in list.iter() {
            let get = |k: &str| t.get(k).and_then(Item::as_str).map(str::to_string);
            let text =
                get("version").ok_or_else(|| format!("{shown}: each version needs `version`."))?;
            let version = Version::parse(&text)
                .ok_or_else(|| format!("{shown}: \"{text}\" isn't a version such as \"1.2.0\"."))?;
            versions.push(Release {
                version,
                tag: get("tag").unwrap_or_else(|| format!("v{version}")),
                commit: get("commit"),
            });
        }
    }
    versions.sort_by_key(|a| a.version);
    Ok(Entry {
        name,
        description: field("description").unwrap_or_default(),
        repository,
        versions,
    })
}

/// The index entry that publishes the package in `root`, with what `index` already
/// says about it. The package must be in a Git repository with an `origin`, with its
/// version tagged `v<version>`.
pub fn entry_to_publish(root: &Path, index: &Index) -> Result<Entry, String> {
    let manifest = crate::read_manifest(root)?;
    let name = manifest.name;
    let version = Version::parse(&manifest.version).ok_or_else(|| {
        format!(
            "The version in doll.toml is \"{}\"; a published version has three numbers, such as \"1.2.0\".",
            manifest.version
        )
    })?;
    if !root.join(crate::LIB).is_file() {
        return Err(format!(
            "`{name}` has no {}, so it would share nothing.",
            crate::LIB
        ));
    }
    let repository = git::origin(root).map_err(|_| {
        "Publishing needs the package in a Git repository with an `origin` that others can fetch, such as one on GitHub.".to_string()
    })?;
    let tag = format!("v{version}");
    let commit = git::commit_of(root, &format!("refs/tags/{tag}")).map_err(|_| {
        format!("Tag the version first: `git tag {tag}`, then `git push origin {tag}`.")
    })?;
    let description = crate::read_doc(&root.join(crate::MANIFEST))?
        .get("package")
        .and_then(|p| p.get("description"))
        .and_then(Item::as_str)
        .unwrap_or_default()
        .to_string();
    let mut entry = match index.entry(&name)? {
        Some(e) => {
            if e.repository != repository {
                return Err(format!(
                    "`{name}` is already in the registry from {}, not {repository}; choose another name.",
                    e.repository
                ));
            }
            if e.versions.iter().any(|r| r.version == version) {
                return Err(format!(
                    "`{name}` {version} is already published; raise the version in doll.toml to publish again."
                ));
            }
            e
        }
        None => Entry {
            name: name.clone(),
            description: String::new(),
            repository,
            versions: Vec::new(),
        },
    };
    if !description.is_empty() {
        entry.description = description;
    }
    entry.versions.push(Release {
        version,
        tag,
        commit: Some(commit),
    });
    entry.versions.sort_by_key(|a| a.version);
    Ok(entry)
}

/// The file in the index that holds package `name`.
pub fn entry_path(name: &str) -> String {
    format!("packages/{name}.toml")
}
