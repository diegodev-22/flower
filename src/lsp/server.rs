//! Maps source files to local language servers and their project roots.
//!
//! Launchers use absolute executable paths and never evaluate a project file as
//! a shell command. Process discovery and startup happen on the LSP worker.

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

use serde_json::{Value, json};

use super::Failure;

/// A document's LSP language ID and the server that understands it.
#[derive(Clone, Copy)]
pub(crate) struct Language {
    pub(crate) id: &'static str,
    pub(crate) server: Server,
}

impl Language {
    /// Detects supported source files independently of syntax highlighting.
    pub(crate) fn for_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        let (id, server) = match extension.as_str() {
            "rs" => ("rust", Server::Rust),
            _ => return None,
        };
        Some(Self { id, server })
    }
}

/// Identifies a server family; related document languages can share a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Server {
    Rust,
}

/// Identifies the project and server used by an LSP session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Project {
    pub(crate) root: PathBuf,
    pub(crate) server: Server,
}

impl Project {
    /// Finds the nearest project recognized by the document's server.
    pub(crate) fn for_file(path: &Path, language: Language) -> Option<Self> {
        let parent = path.parent()?;
        let root = match language.server {
            Server::Rust => parent
                .ancestors()
                .find(|dir| dir.join("Cargo.toml").is_file())?,
        };
        Some(Self {
            root: root.to_owned(),
            server: language.server,
        })
    }
}

impl Server {
    /// Returns the local program name shown when a server is unavailable.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust-analyzer",
        }
    }

    /// Builds the server command without starting a process.
    pub(super) fn command(self) -> Result<Command, Failure> {
        let cargo = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
            .map(|home| home.join("bin"));
        let launched = executable(self.name(), cargo).ok_or(Failure::Missing)?;
        let mut command = Command::new(&launched);
        // A rustup proxy may be found even when the terminal has a stale PATH.
        let path = env::var_os("PATH").unwrap_or_default();
        if let Ok(path) = env::join_paths(
            launched
                .parent()
                .into_iter()
                .map(Path::to_owned)
                .chain(env::split_paths(&path)),
        ) {
            command.env("PATH", path);
        }
        Ok(command)
    }

    pub(super) fn options(self) -> Value {
        match self {
            Self::Rust => json!({
                "checkOnSave": false,
                "cachePriming": {"enable": false},
                "numThreads": thread::available_parallelism().map_or(1, |count| count.get().min(2)),
                "cargo": {"buildScripts": {"enable": false}},
                "procMacro": {"enable": false}
            }),
        }
    }

    /// Allows a bounded completion retry while a server loads its project.
    pub(super) fn may_index(self) -> bool {
        self == Self::Rust
    }
}

fn executable(name: &str, extra: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut filename = OsString::from(name);
    if cfg!(windows) {
        filename.push(".exe");
    }
    env::split_paths(&path)
        .chain(extra)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&filename))
        .find(|path| path.is_file())
}
