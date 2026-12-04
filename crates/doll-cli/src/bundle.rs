//! Standalone programs made by `doll build`.
//!
//! A built program is a copy of the `doll` executable with the program's source added
//! at the end:
//!
//! ```text
//! [doll executable] [source] [file name] [source length: u64] [name length: u64] [MAGIC]
//! ```
//!
//! When it starts, `doll` looks for this trailer on its own file. If it is there, it
//! checks and runs the attached program with the same interpreter as `doll run`, so a
//! built program always gives exactly the same results.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"DOLLPRG1";
const TRAILER: u64 = 8 + 8 + 8;
/// No Doll source file is anywhere near this large; anything bigger is damage.
const MAX_SOURCE: u64 = 256 * 1024 * 1024;

/// The file name and source attached to the running executable, if any.
pub fn embedded() -> io::Result<Option<(String, String)>> {
    let exe = std::env::current_exe()?;
    let mut file = File::open(exe)?;
    let len = file.metadata()?.len();
    if len < TRAILER {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-(TRAILER as i64)))?;
    let mut trailer = [0u8; TRAILER as usize];
    file.read_exact(&mut trailer)?;
    if &trailer[16..] != MAGIC {
        return Ok(None);
    }
    let source_len = u64::from_le_bytes(trailer[0..8].try_into().expect("8 bytes"));
    let name_len = u64::from_le_bytes(trailer[8..16].try_into().expect("8 bytes"));
    let damaged = || io::Error::new(io::ErrorKind::InvalidData, "its program data is incomplete");
    if source_len > MAX_SOURCE || name_len > 4096 {
        return Err(damaged());
    }
    let payload = source_len + name_len;
    if payload + TRAILER > len {
        return Err(damaged());
    }
    file.seek(SeekFrom::End(-((payload + TRAILER) as i64)))?;
    let mut source = vec![0u8; source_len as usize];
    file.read_exact(&mut source)?;
    let mut name = vec![0u8; name_len as usize];
    file.read_exact(&mut name)?;
    let source = String::from_utf8(source).map_err(|_| damaged())?;
    let name = String::from_utf8(name).map_err(|_| damaged())?;
    Ok(Some((name, source)))
}

/// Writes a standalone program to `target`: this executable plus `source`.
pub fn write(target: &Path, name: &str, source: &str) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    if same_file(&exe, target) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "that is the doll command itself; choose another name with `--output`",
        ));
    }
    // A built program always runs its own program, so this is the plain runtime.
    let runtime = std::fs::read(&exe)?;

    let mut out = File::create(target)?;
    out.write_all(&runtime)?;
    out.write_all(source.as_bytes())?;
    out.write_all(name.as_bytes())?;
    out.write_all(&(source.len() as u64).to_le_bytes())?;
    out.write_all(&(name.len() as u64).to_le_bytes())?;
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
