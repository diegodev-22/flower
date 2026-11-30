//! Owns editable documents and their last known on-disk contents.
//!
//! Files must be UTF-8 text. Existing line endings are stored verbatim, and
//! each document remembers which line ending to insert when typing.

pub(crate) mod syntax;
pub(crate) mod text;
#[cfg(windows)]
mod windows;

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use text::TextBuffer;

/// Bounds the memory and I/O of opening and checking files in the first editor.
const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
const UTF8_BOM: &str = "\u{feff}";

pub(crate) const SAVE_PREFIX: &str = ".noria-save-";
pub(crate) const SAVE_SUFFIX: &str = ".tmp";

/// Describes the result of comparing an open document with the file on disk.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskChange {
    Unchanged,
    Reloaded,
    Conflict,
}

/// Keeps local edits separate from the last loaded or successfully saved text.
pub(crate) struct Document {
    pub(crate) path: PathBuf,
    pub(crate) buffer: TextBuffer,
    disk_text: String,
    pub(crate) disk_conflict: bool,
}

impl Document {
    /// Loads an existing file at its canonical path.
    ///
    /// # Errors
    ///
    /// Returns an I/O error for unreadable paths, non-files, invalid text, or
    /// files that exceed the editor's size limit.
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        let disk_text = read_text(&path)?;
        Ok(Self {
            path,
            buffer: TextBuffer::new(editable_text(&disk_text).to_owned()),
            disk_text,
            disk_conflict: false,
        })
    }

    /// Reports whether the buffer differs from the last synchronized version.
    pub(crate) fn is_dirty(&self) -> bool {
        self.buffer.was_edited() && self.buffer.as_str() != editable_text(&self.disk_text)
    }

    /// Reloads a clean document or preserves local edits when the disk changes.
    ///
    /// A missing, unreadable, or invalid replacement also raises a conflict:
    /// silently overwriting it would hide a change made outside Noria.
    pub(crate) fn refresh(&mut self) -> DiskChange {
        let Ok(current) = read_text(&self.path) else {
            self.disk_conflict = true;
            return DiskChange::Conflict;
        };

        if current == self.disk_text {
            self.disk_conflict = false;
            return DiskChange::Unchanged;
        }
        if self.is_dirty() {
            self.disk_conflict = true;
            return DiskChange::Conflict;
        }

        let (row, column) = self.buffer.position();
        self.buffer = TextBuffer::new(editable_text(&current).to_owned());
        self.buffer.move_to(row, column, false);
        self.disk_text = current;
        self.disk_conflict = false;
        DiskChange::Reloaded
    }

    /// Saves edits through a temporary file in the same directory.
    ///
    /// # Errors
    ///
    /// Returns an error if saving would replace a detected external change,
    /// the buffer exceeds the supported size, or the file cannot be written.
    /// The original file stays in place if preparing the replacement fails.
    pub(crate) fn save(&mut self) -> io::Result<()> {
        if !self.is_dirty() {
            return Ok(());
        }
        let prefix = if self.disk_text.starts_with(UTF8_BOM) {
            UTF8_BOM
        } else {
            ""
        };
        if self.buffer.as_str().len() + prefix.len() > MAX_FILE_BYTES {
            return Err(io::Error::other("Edited file exceeds the 8 MiB limit"));
        }

        let metadata = fs::symlink_metadata(&self.path)?;
        if !metadata.is_file() {
            return Err(io::Error::other(
                "The original path is no longer a regular file",
            ));
        }
        if metadata.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "File is read-only",
            ));
        }
        // A directory may allow replacement even when the file's own access
        // rules deny writes. Check write access without truncating the file.
        File::options().write(true).open(&self.path)?;
        let parent = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("File has no parent directory"))?;
        let mut pending = tempfile::Builder::new()
            .prefix(SAVE_PREFIX)
            .suffix(SAVE_SUFFIX)
            .tempfile_in(parent)?;
        #[cfg(windows)]
        windows::protect_replacement(&self.path, &metadata, &pending)?;
        pending.write_all(prefix.as_bytes())?;
        pending.write_all(self.buffer.as_str().as_bytes())?;
        pending.as_file().set_permissions(metadata.permissions())?;
        pending.as_file().sync_all()?;

        // Compare immediately before replacement to narrow the race with other
        // tools. The filesystem does not offer an atomic compare-and-replace.
        if self.refresh() == DiskChange::Conflict {
            return Err(io::Error::other(
                "File changed on disk; local edits were kept",
            ));
        }
        pending.persist(&self.path).map_err(|error| error.error)?;
        self.disk_text.clear();
        self.disk_text.push_str(prefix);
        self.disk_text.push_str(self.buffer.as_str());
        self.buffer.mark_saved();
        Ok(())
    }
}

/// Keeps a UTF-8 signature outside the editable content so it stays at byte zero.
fn editable_text(text: &str) -> &str {
    text.strip_prefix(UTF8_BOM).unwrap_or(text)
}

/// Reads bounded UTF-8 text without interpreting NUL-containing data as code.
fn read_text(path: &Path) -> io::Result<String> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Not a regular file",
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take((MAX_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("File exceeds the 8 MiB limit"));
    }
    if bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File contains binary data",
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "File is not UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_utf8_signature_and_preserves_line_endings() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("example.txt");
        fs::write(&path, "\u{feff}alpha\r\nbeta\n")?;
        let mut document = Document::open(path.canonicalize()?)?;
        document.buffer.insert("é");
        document.buffer.insert_newline();
        document.save()?;
        assert!(!document.is_dirty());
        assert_eq!(fs::read_to_string(path)?, "\u{feff}é\r\nalpha\r\nbeta\n");
        Ok(())
    }

    #[test]
    fn keeps_dirty_text_when_another_tool_replaces_the_file() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("example.txt");
        fs::write(&path, "before")?;
        let mut document = Document::open(path.canonicalize()?)?;
        fs::write(&path, "external")?;
        assert!(document.refresh() == DiskChange::Reloaded);

        document.buffer.insert("local ");
        fs::write(&path, "new external")?;
        assert!(document.save().is_err());
        assert!(document.disk_conflict);
        assert_eq!(document.buffer.as_str(), "local external");
        assert_eq!(fs::read_to_string(&path)?, "new external");
        fs::remove_file(&path)?;
        assert!(document.save().is_err());
        assert!(!path.exists());
        Ok(())
    }
}
