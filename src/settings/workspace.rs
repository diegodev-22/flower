//! Persists the last workbench for the instance that started on its own.
//!
//! Paths use Serde's native OS string encoding so they round-trip even when
//! they are not Unicode. The older path-only state is still readable.
//! Project and standalone snapshots are separate, so opening files without
//! a project does not replace the remembered project session.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(windows)]
use std::fs::TryLockError;
#[cfg(unix)]
use std::os::fd::AsRawFd;

use serde::{Deserialize, Serialize};

use super::write_atomically;

const PROJECT_SESSION: &str = "project-session.json";
const FILE_SESSION: &str = "file-session.json";
const MAX_SESSION_BYTES: usize = 8 * 1024 * 1024;
// Allows the Windows extended-length path limit, including its UTF-16 encoding.
const MAX_LEGACY_PATH_BYTES: usize = 64 * 1024;

/// The reopenable parts of the workbench, without document or process contents.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WorkspaceSession {
    pub(crate) project: Option<ProjectSession>,
    pub(crate) tabs: Vec<OsString>,
    pub(crate) active: Option<usize>,
    pub(crate) split_active: Option<usize>,
    pub(crate) editor_split_width: Option<u16>,
    /// Each slot is the preview's scroll row, if that pane was in preview mode.
    pub(crate) previews: [Option<usize>; 2],
    pub(crate) focus: SessionFocus,
    pub(crate) secondary_focused: bool,
    pub(crate) git: PanelSession,
    pub(crate) git_expanded: bool,
    pub(crate) terminal: PanelSession,
}

/// Stores the project root and the explorer paths that define the visible tree.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProjectSession {
    pub(crate) root: OsString,
    pub(crate) expanded: Vec<OsString>,
    pub(crate) selected: Option<OsString>,
}

/// Describes a docked panel and its requested height in terminal rows.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PanelSession {
    pub(crate) visible: bool,
    pub(crate) height: Option<u16>,
}

/// Identifies the focused pane when the session was saved.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SessionFocus {
    Explorer,
    #[default]
    Editor,
    Terminal,
    Git,
}

/// Holds an OS presence lock until this editor instance exits.
pub(crate) struct WorkspaceStore {
    folder: PathBuf,
    _presence: File,
    primary: bool,
    saved: Option<WorkspaceSession>,
}

impl WorkspaceStore {
    /// Registers this instance and grants persistence only if it starts alone.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if reliable instance detection is unavailable.
    pub(super) fn register(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let open_lock = |name| {
            File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(folder.join(name))
        };
        // Serialize the exclusive probe and conversion to a shared lock. All
        // instances keep the shared lock, even if the original editor exits.
        let startup = open_lock("session-startup.lock")?;
        lock_exclusive(&startup)?;
        let presence = open_lock("session-presence.lock")?;
        let primary = probe_exclusive(&presence)?;
        lock_shared(&presence)?;
        unlock(&startup)?;
        Ok(Self {
            folder: folder.to_path_buf(),
            _presence: presence,
            primary,
            saved: None,
        })
    }

    /// Reports whether this instance owns the remembered session.
    pub(crate) fn is_primary(&self) -> bool {
        self.primary
    }

    /// Loads the last project, falling back to the earlier path-only format.
    pub(crate) fn project(&self) -> Option<WorkspaceSession> {
        if !self.primary {
            return None;
        }
        self.load(PROJECT_SESSION)
            .filter(|session| {
                session
                    .project
                    .as_ref()
                    .is_some_and(|project| valid_path(Path::new(&project.root)))
            })
            .or_else(|| {
                let root = load_legacy_project(&self.folder)?;
                Some(WorkspaceSession {
                    project: Some(ProjectSession {
                        root: root.into_os_string(),
                        expanded: Vec::new(),
                        selected: None,
                    }),
                    ..WorkspaceSession::default()
                })
            })
    }

    /// Loads standalone tabs without changing the separate last project.
    pub(crate) fn files(&self) -> Option<WorkspaceSession> {
        self.load(FILE_SESSION)
            .filter(|session| session.project.is_none())
    }

    fn load(&self, name: &str) -> Option<WorkspaceSession> {
        if !self.primary {
            return None;
        }
        let bytes = read_bounded(&self.folder.join(name), MAX_SESSION_BYTES)?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Atomically replaces the saved session when its metadata has changed.
    ///
    /// # Errors
    ///
    /// Returns an error if the metadata exceeds the limit or cannot be written.
    /// The previous snapshot remains available on failure.
    pub(crate) fn save(&mut self, session: WorkspaceSession) -> io::Result<()> {
        if !self.primary || self.saved.as_ref() == Some(&session) {
            return Ok(());
        }
        let name = if session.project.is_some() {
            PROJECT_SESSION
        } else {
            FILE_SESSION
        };
        let bytes = serde_json::to_vec(&session)?;
        if bytes.len() > MAX_SESSION_BYTES {
            return Err(io::Error::other("Workspace session exceeds the size limit"));
        }
        write_atomically(&self.folder, name, &bytes)?;
        self.saved = Some(session);
        Ok(())
    }
}

impl Drop for WorkspaceStore {
    fn drop(&mut self) {
        // Release explicitly so inherited or duplicated descriptors cannot keep
        // a stale shared lock after the owning editor exits.
        let _ = unlock(&self._presence);
    }
}

/// Serializes session ownership checks across processes and threads.
fn lock_exclusive(file: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        // SAFETY: `file` remains alive for the duration of this call and owns
        // the descriptor passed to flock.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        file.lock()
    }
}

/// Reports whether this instance can claim the session before joining its readers.
fn probe_exclusive(file: &File) -> io::Result<bool> {
    #[cfg(unix)]
    {
        // flock locks are tied to the open file description, so separate handles
        // in this process still detect each other as concurrent instances.
        // SAFETY: `file` remains alive for the duration of this call and owns
        // the descriptor passed to flock.
        let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if result == 0 {
            unlock(file)?;
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EWOULDBLOCK) {
            return Ok(false);
        }
        Err(error)
    }
    #[cfg(windows)]
    {
        match file.try_lock() {
            Ok(()) => {
                file.unlock()?;
                Ok(true)
            }
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

/// Keeps this instance visible while allowing other instances to join it.
fn lock_shared(file: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        // SAFETY: `file` remains alive for the duration of this call and owns
        // the descriptor passed to flock.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        file.lock_shared()
    }
}

/// Releases the lock held by a session handle.
fn unlock(file: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        // SAFETY: `file` remains alive for the duration of this call and owns
        // the descriptor passed to flock.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        file.unlock()
    }
}

fn read_bounded(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= max_bytes).then_some(bytes)
}

fn load_legacy_project(folder: &Path) -> Option<PathBuf> {
    let bytes = read_bounded(&folder.join("last-project"), MAX_LEGACY_PATH_BYTES)?;
    let path = PathBuf::from(decode(&bytes)?);
    valid_path(&path).then_some(path)
}

fn valid_path(path: &Path) -> bool {
    path.is_absolute() && !path.as_os_str().as_encoded_bytes().contains(&0)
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
fn decode(bytes: &[u8]) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;

    Some(OsString::from_vec(bytes.to_vec()))
}
