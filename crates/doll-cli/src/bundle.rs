//! Standalone programs made by `doll build`.
//!
//! A built program is a copy of the `doll` executable with the program's files added at
//! the end:
//!
//! ```text
//! [doll executable] [payload] [length of payload: u64] [MAGIC]
//! payload  = files packages
//! files    = [count: u64] { [name] [text] }
//! packages = [count: u64] { [folder] [count: u64] { [name] [folder] } }
//! ```
//!
//! Each name, text and folder is written as its length (u64) and its UTF-8 bytes.
//! Paths are relative to the main file's folder.
//!
//! The main file comes first. When it starts, `doll` looks for this trailer on its own
//! file. If it is there, it checks and runs the attached program with the same
//! interpreter as `doll run`, so a built program always gives exactly the same results.

use doll_load::{PackageRoot, Packages};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"DOLLPRG3";
const TRAILER: u64 = 8 + 8;
/// No program is anywhere near this large; anything bigger is damage.
const MAX_PAYLOAD: u64 = 512 * 1024 * 1024;

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "its program data is incomplete")
}

/// A program inside a built executable.
pub struct Program {
    /// Main file first.
    pub files: Vec<(String, String)>,
    pub packages: Packages,
}

/// The program attached to the running executable, if any.
pub fn embedded() -> io::Result<Option<Program>> {
    let exe = std::env::current_exe()?;
    let mut file = File::open(exe)?;
    let len = file.metadata()?.len();
    if len < TRAILER {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-(TRAILER as i64)))?;
    let mut trailer = [0u8; TRAILER as usize];
    file.read_exact(&mut trailer)?;
    if &trailer[8..] != MAGIC {
        return Ok(None);
    }
    let size = u64::from_le_bytes(trailer[0..8].try_into().expect("8 bytes"));
    if size > MAX_PAYLOAD || size + TRAILER > len {
        return Err(damaged());
    }
    file.seek(SeekFrom::End(-((size + TRAILER) as i64)))?;
    let mut payload = vec![0u8; size as usize];
    file.read_exact(&mut payload)?;
    decode(&payload).map(Some)
}

fn decode(bytes: &[u8]) -> io::Result<Program> {
    let mut at = 0usize;
    let next_number = |at: &mut usize| -> io::Result<usize> {
        let end = at.checked_add(8).ok_or_else(damaged)?;
        let b = bytes.get(*at..end).ok_or_else(damaged)?;
        *at = end;
        let v = u64::from_le_bytes(b.try_into().map_err(|_| damaged())?);
        usize::try_from(v).map_err(|_| damaged())
    };
    let next_text = |at: &mut usize, n: usize| -> io::Result<String> {
        let end = at.checked_add(n).ok_or_else(damaged)?;
        let b = bytes.get(*at..end).ok_or_else(damaged)?;
        *at = end;
        String::from_utf8(b.to_vec()).map_err(|_| damaged())
    };
    let text = |at: &mut usize| -> io::Result<String> {
        let n = next_number(at)?;
        next_text(at, n)
    };
    let count = next_number(&mut at)?;
    let mut files = Vec::new();
    for _ in 0..count.min(100_000) {
        let name = text(&mut at)?;
        let body = text(&mut at)?;
        files.push((name, body));
    }
    if files.is_empty() {
        return Err(damaged());
    }
    let mut packages = Packages::default();
    let roots = next_number(&mut at)?;
    for _ in 0..roots.min(100_000) {
        let dir = text(&mut at)?;
        let deps = next_number(&mut at)?;
        let mut root = PackageRoot {
            dir,
            deps: Default::default(),
        };
        for _ in 0..deps.min(100_000) {
            let name = text(&mut at)?;
            let folder = text(&mut at)?;
            root.deps.insert(name, folder);
        }
        packages.roots.push(root);
    }
    Ok(Program { files, packages })
}

/// Writes a standalone program to `target`: this executable plus `files`, main first.
pub fn write(target: &Path, files: &[(String, String)], packages: &Packages) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    if same_file(&exe, target) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "that is the doll command itself; choose another name with `--output`",
        ));
    }
    // A built program always runs its own program, so this is the plain runtime.
    let runtime = std::fs::read(&exe)?;

    let mut payload = Vec::new();
    let number = |p: &mut Vec<u8>, n: usize| p.extend_from_slice(&(n as u64).to_le_bytes());
    let text = |p: &mut Vec<u8>, t: &str| {
        number(p, t.len());
        p.extend_from_slice(t.as_bytes());
    };
    number(&mut payload, files.len());
    for (name, body) in files {
        text(&mut payload, name);
        text(&mut payload, body);
    }
    number(&mut payload, packages.roots.len());
    for root in &packages.roots {
        text(&mut payload, &root.dir);
        number(&mut payload, root.deps.len());
        let mut deps: Vec<_> = root.deps.iter().collect();
        deps.sort();
        for (name, folder) in deps {
            text(&mut payload, name);
            text(&mut payload, folder);
        }
    }

    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = File::create(target)?;
    out.write_all(&runtime)?;
    out.write_all(&payload)?;
    out.write_all(&(payload.len() as u64).to_le_bytes())?;
    out.write_all(MAGIC)?;
    out.flush()?;
    drop(out);
    make_executable(target)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}
