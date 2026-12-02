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
            "js" | "mjs" | "cjs" => ("javascript", Server::TypeScript),
            "jsx" => ("javascriptreact", Server::TypeScript),
            "ts" | "mts" | "cts" => ("typescript", Server::TypeScript),
            "tsx" => ("typescriptreact", Server::TypeScript),
            "py" | "pyi" | "pyw" => ("python", Server::Python),
            _ => return None,
        };
        Some(Self { id, server })
    }
}

/// Identifies a server family; related document languages can share a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Server {
    Rust,
    TypeScript,
    Python,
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
            Server::TypeScript => nearest(parent, &["tsconfig.json", "jsconfig.json"])
                .or_else(|| nearest(parent, &["package.json"]))
                .unwrap_or(parent),
            Server::Python => nearest(
                parent,
                &[
                    "pyrightconfig.json",
                    "pyproject.toml",
                    "setup.py",
                    "requirements.txt",
                    "Pipfile",
                ],
            )
            .or_else(|| parent.ancestors().find(|dir| dir.join(".venv").is_dir()))
            .unwrap_or(parent),
        };
        Some(Self {
            root: root.to_owned(),
            server: language.server,
        })
    }

    /// Provides the settings for a server's `workspace/configuration` requests.
    pub(super) fn configuration(&self) -> Value {
        if self.server != Server::Python {
            return Value::Null;
        }
        let mut python = json!({"analysis": {"diagnosticMode": "openFilesOnly"}});
        let binary = if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        };
        if let Some(interpreter) = [".venv", "venv"]
            .into_iter()
            .map(|folder| self.root.join(folder).join(binary))
            .find(|path| path.is_file())
        {
            // Pyright expects a filesystem path, not a verbatim Windows path.
            python["pythonPath"] = json!(display_path(&interpreter));
        }
        json!({"python": python})
    }
}

impl Server {
    /// Returns the local program name shown when a server is unavailable.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust-analyzer",
            Self::TypeScript => "typescript-language-server",
            Self::Python => "pyright-langserver",
        }
    }

    /// Builds the server command without starting a process.
    pub(super) fn command(self) -> Result<Command, Failure> {
        match self {
            Self::Rust => rust_command(),
            Self::TypeScript => node_server(self.name(), "typescript-language-server/lib/cli.mjs"),
            Self::Python => node_server(self.name(), "pyright/langserver.index.js"),
        }
    }

    pub(super) fn options(self, root: &Path) -> Value {
        match self {
            Self::Rust => json!({
                "checkOnSave": false,
                "cachePriming": {"enable": false},
                "numThreads": thread::available_parallelism().map_or(1, |count| count.get().min(2)),
                "cargo": {"buildScripts": {"enable": false}},
                "procMacro": {"enable": false}
            }),
            Self::TypeScript => {
                let mut options = json!({"hostInfo": "Noria"});
                let workspace = root
                    .ancestors()
                    .map(|dir| dir.join("node_modules/typescript/lib/tsserver.js"))
                    .find(|path| path.is_file());
                if let Some(path) = workspace.or_else(|| node_script("typescript/lib/tsserver.js"))
                {
                    options["tsserver"] = json!({"path": display_path(&path)});
                }
                options
            }
            Self::Python => Value::Null,
        }
    }

    /// Allows a bounded completion retry while a server loads its project.
    pub(super) fn may_index(self) -> bool {
        self == Self::Rust
    }
}

fn nearest<'a>(parent: &'a Path, markers: &[&str]) -> Option<&'a Path> {
    parent
        .ancestors()
        .find(|dir| markers.iter().any(|marker| dir.join(marker).is_file()))
}

fn rust_command() -> Result<Command, Failure> {
    let cargo = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .map(|home| home.join("bin"));
    let launched = executable("rust-analyzer", cargo).ok_or(Failure::Missing)?;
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

fn node_server(name: &str, entry: &str) -> Result<Command, Failure> {
    if let Some(program) = executable(name, []) {
        let mut command = Command::new(program);
        command.arg("--stdio");
        return Ok(command);
    }
    // Global npm on Windows emits .cmd shims. Run the installed CLI with
    // Node directly, including prefixes exposed through node_modules/.bin.
    let node = executable("node", []).ok_or(Failure::Missing)?;
    let script = node_script(entry).ok_or(Failure::Missing)?;
    let mut command = Command::new(node);
    command.arg(script).arg("--stdio");
    Ok(command)
}

fn node_script(entry: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let appdata = env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join("npm"));
    let prefix = env::var_os("npm_config_prefix").map(PathBuf::from);
    env::split_paths(&path)
        .chain(prefix)
        .chain(appdata)
        .chain(tools_dir())
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            let modules = if dir.file_name().is_some_and(|name| name == ".bin") {
                dir.parent()?.to_owned()
            } else {
                dir.join("node_modules")
            };
            let script = modules.join(entry);
            script.is_file().then_some(script)
        })
}

fn tools_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "Noria")
        .map(|project| project.data_local_dir().join("tools"))
}

fn display_path(path: &Path) -> String {
    let display = path.to_string_lossy();
    if let Some(unc) = display.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    display.strip_prefix(r"\\?\").unwrap_or(&display).to_owned()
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
