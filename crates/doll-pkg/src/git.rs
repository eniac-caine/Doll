//! Fetching Git dependencies with the `git` command.
//!
//! Each dependency is checked out at one exact commit in
//! `.doll/git/<name>-<commit>` of the package being built. A locked commit that is
//! already there needs no network at all.

use crate::GitRef;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(args: &[&str], dir: Option<&Path>) -> Result<String, String> {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.arg("-C").arg(d);
    }
    cmd.args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE");
    let out = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "Git dependencies need the `git` command, and it isn't installed.".to_string()
        } else {
            format!("Can't run git: {e}.")
        }
    })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("git failed")
            .trim_start_matches("fatal: ")
            .to_string();
        Err(line)
    }
}

fn short(commit: &str) -> &str {
    &commit[..commit.len().min(12)]
}

fn is_commit(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Makes sure dependency `name` from `url` is checked out, and gives its folder and
/// exact commit. `locked` is the commit `doll.lock` records, if any.
pub(crate) fn fetch(
    root: &Path,
    name: &str,
    url: &str,
    reference: &GitRef,
    locked: Option<&str>,
) -> Result<(PathBuf, String), String> {
    let store = root.join(".doll").join("git");
    let cant = |why: String| format!("Can't fetch package `{name}` from {url}: {why}");
    if let Some(commit) = locked.filter(|c| is_commit(c)) {
        let dir = store.join(format!("{name}-{}", short(commit)));
        if dir.is_dir() && git(&["rev-parse", "HEAD"], Some(&dir)).ok().as_deref() == Some(commit) {
            return Ok((dir, commit.to_string()));
        }
    }
    fs::create_dir_all(&store).map_err(|e| cant(format!("can't make {}: {e}", store.display())))?;
    let tmp = store.join(format!(".fetching-{name}-{}", std::process::id()));
    if tmp.exists() {
        let _ = fs::remove_dir_all(&tmp);
    }
    let tmp_text = tmp.to_string_lossy().into_owned();
    git(&["clone", "--quiet", "--no-checkout", url, &tmp_text], None).map_err(cant)?;
    let result = (|| {
        let wanted = match locked.filter(|c| is_commit(c)) {
            Some(c) => format!("{c}^{{commit}}"),
            None => match reference {
                GitRef::Default => "HEAD^{commit}".to_string(),
                GitRef::Tag(t) => format!("refs/tags/{t}^{{commit}}"),
                GitRef::Branch(b) => format!("refs/remotes/origin/{b}^{{commit}}"),
                GitRef::Rev(r) => format!("{r}^{{commit}}"),
            },
        };
        let commit = git(&["rev-parse", "--verify", "--quiet", &wanted], Some(&tmp)).map_err(
            |_| match (locked, reference) {
                (Some(c), _) => format!("it has no commit {c}, which doll.lock asks for"),
                (None, GitRef::Tag(t)) => format!("it has no tag \"{t}\""),
                (None, GitRef::Branch(b)) => format!("it has no branch \"{b}\""),
                (None, GitRef::Rev(r)) => format!("it has no commit \"{r}\""),
                (None, GitRef::Default) => "it has no commits".to_string(),
            },
        )?;
        let dir = store.join(format!("{name}-{}", short(&commit)));
        if dir.is_dir() {
            if git(&["rev-parse", "HEAD"], Some(&dir)).ok().as_deref() == Some(commit.as_str()) {
                return Ok((dir, commit));
            }
            fs::remove_dir_all(&dir)
                .map_err(|e| format!("can't replace {}: {e}", dir.display()))?;
        }
        git(&["checkout", "--quiet", "--detach", &commit], Some(&tmp))?;
        fs::rename(&tmp, &dir).map_err(|e| format!("can't move it into place: {e}"))?;
        Ok((dir, commit))
    })();
    if tmp.exists() {
        let _ = fs::remove_dir_all(&tmp);
    }
    result.map_err(cant)
}

/// Keeps a copy of the Git repository at `url` in `dir`, up to date with its default
/// branch: a fresh clone the first time, then a fetch.
pub(crate) fn mirror(url: &str, dir: &Path) -> Result<(), String> {
    let same = dir.join(".git").is_dir()
        && git(&["remote", "get-url", "origin"], Some(dir))
            .ok()
            .as_deref()
            == Some(url);
    if same {
        git(&["fetch", "--quiet", "--depth", "1", "origin"], Some(dir))?;
        git(&["reset", "--quiet", "--hard", "FETCH_HEAD"], Some(dir))?;
        return Ok(());
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("can't make {}: {e}", parent.display()))?;
    }
    let tmp = dir.with_extension(format!("fetching-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let tmp_text = tmp.to_string_lossy().into_owned();
    git(&["clone", "--quiet", "--depth", "1", url, &tmp_text], None)?;
    let _ = fs::remove_dir_all(dir);
    fs::rename(&tmp, dir).map_err(|e| {
        let _ = fs::remove_dir_all(&tmp);
        format!("can't move it into place: {e}")
    })
}

/// The commit `reference` names in the repository at `dir`.
pub(crate) fn commit_of(dir: &Path, reference: &str) -> Result<String, String> {
    git(
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{reference}^{{commit}}"),
        ],
        Some(dir),
    )
}

/// The URL of the repository's `origin`.
pub(crate) fn origin(dir: &Path) -> Result<String, String> {
    git(&["remote", "get-url", "origin"], Some(dir))
}
