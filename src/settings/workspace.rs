//! Persists the last project path in the operating system's native encoding.
//!
//! The state is local to this platform. Windows paths use UTF-16LE and Unix
//! paths use bytes, so reopening does not depend on a lossy UTF-8 conversion.

use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use super::write_atomically;

const STATE_FILE: &str = "last-project";
// Allows the Windows extended-length path limit, including its UTF-16 encoding.
const MAX_PATH_BYTES: usize = 64 * 1024;

pub(super) fn load(folder: &Path) -> Option<PathBuf> {
    let mut bytes = Vec::new();
    File::open(folder.join(STATE_FILE))
        .ok()?
        .take((MAX_PATH_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_PATH_BYTES {
        return None;
    }
    let path = PathBuf::from(decode(&bytes)?);
    (path.is_absolute() && !path.as_os_str().as_encoded_bytes().contains(&0)).then_some(path)
}

pub(super) fn save(folder: &Path, path: &Path) -> io::Result<()> {
    let bytes = encode(path);
    if bytes.len() > MAX_PATH_BYTES {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    write_atomically(folder, STATE_FILE, &bytes)
}

#[cfg(windows)]
fn encode(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;

    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(windows)]
fn decode(bytes: &[u8]) -> Option<OsString> {
    use std::os::windows::ffi::OsStringExt;

    let (units, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let wide: Vec<_> = units.iter().copied().map(u16::from_le_bytes).collect();
    Some(OsString::from_wide(&wide))
}

#[cfg(unix)]
fn encode(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;

    path.as_os_str().as_bytes().to_vec()
}

#[cfg(unix)]
fn decode(bytes: &[u8]) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;

    Some(OsString::from_vec(bytes.to_vec()))
}
