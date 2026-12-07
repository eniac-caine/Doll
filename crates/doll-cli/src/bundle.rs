//! Standalone programs made by `doll build`.
//!
//! A built program is a copy of the `doll` executable with the program's files added at
//! the end:
//!
//! ```text
//! [doll executable] [files] [length of files: u64] [MAGIC]
//! files = [count: u64] { [name length: u64] [name] [text length: u64] [text] }
//! ```
//!
//! The main file comes first. When it starts, `doll` looks for this trailer on its own
//! file. If it is there, it checks and runs the attached program with the same
//! interpreter as `doll run`, so a built program always gives exactly the same results.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"DOLLPRG2";
const TRAILER: u64 = 8 + 8;
/// No program is anywhere near this large; anything bigger is damage.
const MAX_PAYLOAD: u64 = 512 * 1024 * 1024;

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "its program data is incomplete")
}

/// The files attached to the running executable, main file first, if any.
pub fn embedded() -> io::Result<Option<Vec<(String, String)>>> {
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

fn decode(bytes: &[u8]) -> io::Result<Vec<(String, String)>> {
    let mut at = 0usize;
    let mut take = |n: usize| -> io::Result<&[u8]> {
        let end = at.checked_add(n).ok_or_else(damaged)?;
        let slice = bytes.get(at..end).ok_or_else(damaged)?;
        at = end;
        Ok(slice)
    };
    let number = |b: &[u8]| -> io::Result<usize> {
        let v = u64::from_le_bytes(b.try_into().map_err(|_| damaged())?);
        usize::try_from(v).map_err(|_| damaged())
    };
    let count = number(take(8)?)?;
    let mut files = Vec::new();
    for _ in 0..count.min(100_000) {
        let n = number(take(8)?)?;
        let name = String::from_utf8(take(n)?.to_vec()).map_err(|_| damaged())?;
        let n = number(take(8)?)?;
        let text = String::from_utf8(take(n)?.to_vec()).map_err(|_| damaged())?;
        files.push((name, text));
    }
    if files.is_empty() {
        return Err(damaged());
    }
    Ok(files)
}

/// Writes a standalone program to `target`: this executable plus `files`, main first.
pub fn write(target: &Path, files: &[(String, String)]) -> io::Result<()> {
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
    payload.extend_from_slice(&(files.len() as u64).to_le_bytes());
    for (name, text) in files {
        payload.extend_from_slice(&(name.len() as u64).to_le_bytes());
        payload.extend_from_slice(name.as_bytes());
        payload.extend_from_slice(&(text.len() as u64).to_le_bytes());
        payload.extend_from_slice(text.as_bytes());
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
