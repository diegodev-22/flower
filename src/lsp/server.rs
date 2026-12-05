//! Maps source files to local language servers and their project roots.
//!
//! Launchers use absolute executable paths and never evaluate a project file as
//! a shell command. Process discovery and startup happen on the LSP worker.
//! Server selection is based on the source extension; project discovery
//! separately decides which files can share a server session.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
};

use serde_json::{Value, json};
use tempfile::TempDir;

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
            "c" => ("c", Server::Clang),
            "h" | "cc" | "cpp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" | "h++" | "ipp" | "tpp"
            | "ixx" | "cppm" => ("cpp", Server::Clang),
            "java" => ("java", Server::Java),
            "cs" => ("csharp", Server::CSharp),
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
    Clang,
    Java,
    CSharp,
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
            .or_else(|| {
                parent
                    .ancestors()
                    .find(|dir| [".venv", "venv"].iter().any(|name| dir.join(name).is_dir()))
            })
            .unwrap_or(parent),
            Server::Clang => nearest(
                parent,
                &["compile_commands.json", "compile_flags.txt", ".clangd"],
            )
            .or_else(|| nearest(parent, &["CMakeLists.txt", "Makefile", "meson.build"]))
            .or_else(|| repository_root(parent))
            .unwrap_or(parent),
            Server::Java => nearest(
                parent,
                &[
                    "pom.xml",
                    "settings.gradle",
                    "settings.gradle.kts",
                    "build.gradle",
                    "build.gradle.kts",
                    ".project",
                ],
            )
            .or_else(|| repository_root(parent))
            .unwrap_or(parent),
            Server::CSharp => parent
                .ancestors()
                .find(|dir| has_project_file(dir, &["sln", "slnx"]))
                .or_else(|| {
                    parent
                        .ancestors()
                        .find(|dir| has_project_file(dir, &["csproj"]))
                })
                .unwrap_or(parent),
        };
        Some(Self {
            root: root.to_owned(),
            server: language.server,
        })
    }

    /// Provides the settings for a server's `workspace/configuration` requests.
    pub(super) fn configuration(&self) -> Value {
        match self.server {
            Server::Python => {}
            Server::CSharp => return json!({"csharp":{"analyzersEnabled": false}}),
            _ => return Value::Null,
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

    /// Builds the server command and returns any files needed for its lifetime.
    pub(super) fn command(&self) -> Result<(Command, Option<TempDir>), Failure> {
        let command = match self.server {
            Server::Rust => rust_command()?,
            Server::TypeScript => {
                node_server(self.server.name(), "typescript-language-server/lib/cli.mjs")?
            }
            Server::Python => node_server(self.server.name(), "pyright/langserver.index.js")?,
            Server::Clang => {
                let mut command =
                    native_server(self.server, tools_dir().map(|dir| dir.join("clangd/bin")))?;
                command.args(["--background-index=false", "--limit-results=100", "-j=2"]);
                command
            }
            Server::Java => return java_command(),
            Server::CSharp => csharp_command()?,
        };
        Ok((command, None))
    }
}

impl Server {
    /// Returns the local program name shown when a server is unavailable.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust-analyzer",
            Self::TypeScript => "typescript-language-server",
            Self::Python => "pyright-langserver",
            Self::Clang => "clangd",
            Self::Java => "Eclipse JDT LS",
            Self::CSharp => "csharp-ls",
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
            Self::CSharp => json!({"csharp": {"analyzersEnabled": false}}),
            Self::Python | Self::Clang | Self::Java => Value::Null,
        }
    }

    /// Allows a bounded completion retry while a server loads its project.
    pub(super) fn may_index(self) -> bool {
        matches!(self, Self::Rust | Self::Java | Self::CSharp)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/lsp/server.rs"]
mod tests;

fn nearest<'a>(parent: &'a Path, markers: &[&str]) -> Option<&'a Path> {
    parent
        .ancestors()
        .find(|dir| markers.iter().any(|marker| dir.join(marker).is_file()))
}

fn repository_root(parent: &Path) -> Option<&Path> {
    parent.ancestors().find(|dir| dir.join(".git").exists())
}

fn has_project_file(dir: &Path, extensions: &[&str]) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry.path().extension().is_some_and(|extension| {
                extensions
                    .iter()
                    .any(|candidate| extension.eq_ignore_ascii_case(candidate))
            }) && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
    })
}

fn native_server(
    server: Server,
    paths: impl IntoIterator<Item = PathBuf>,
) -> Result<Command, Failure> {
    executable(server.name(), paths)
        .map(Command::new)
        .ok_or(Failure::Missing)
}

fn csharp_command() -> Result<Command, Failure> {
    let tools = tools_dir();
    let global = env::home_dir().map(|home| home.join(".dotnet/tools"));
    let bundled = tools.as_ref().map(|dir| dir.join("dotnet-tools"));
    let mut command = native_server(Server::CSharp, global.into_iter().chain(bundled))?;
    command.env("DOTNET_CLI_TELEMETRY_OPTOUT", "1");
    if let Some(runtime) = tools
        .map(|dir| dir.join("dotnet"))
        .filter(|dir| dir.is_dir())
    {
        command.env("DOTNET_ROOT", &runtime);
        command.env("DOTNET_ROOT_X64", &runtime);
        prepend_path(&mut command, &runtime);
    }
    Ok(command)
}

fn java_command() -> Result<(Command, Option<TempDir>), Failure> {
    let tools = tools_dir();
    let home = env::var_os("JDTLS_HOME")
        .map(PathBuf::from)
        .or_else(|| tools.as_ref().map(|dir| dir.join("jdtls")))
        .filter(|path| path.is_absolute() && path.is_dir())
        .ok_or(Failure::Missing)?;
    let java_home = env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .or_else(|| tools.map(|dir| dir.join("jdk")))
        .map(|dir| dir.join("bin"));
    let java = executable("java", java_home).ok_or(Failure::Missing)?;
    let launcher = fs::read_dir(home.join("plugins"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                name.starts_with("org.eclipse.equinox.launcher_") && name.ends_with(".jar")
            })
        })
        .max()
        .ok_or(Failure::Missing)?;
    let platform = if cfg!(windows) {
        "config_win"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") && home.join("config_mac_arm").is_dir() {
            "config_mac_arm"
        } else {
            "config_mac"
        }
    } else if cfg!(target_arch = "aarch64") && home.join("config_linux_arm").is_dir() {
        "config_linux_arm"
    } else {
        "config_linux"
    };
    // A separate workspace and configuration avoid lock contention between Noria instances.
    let session = tempfile::Builder::new().prefix("noria-jdtls-").tempdir()?;
    let config = session.path().join("config");
    fs::create_dir(&config)?;
    fs::copy(
        home.join(platform).join("config.ini"),
        config.join("config.ini"),
    )?;
    let mut command = Command::new(java);
    command
        .env_remove("CLIENT_PORT")
        .env_remove("CLIENT_HOST")
        .args([
            "-Declipse.application=org.eclipse.jdt.ls.core.id1",
            "-Dosgi.bundles.defaultStartLevel=4",
            "-Declipse.product=org.eclipse.jdt.ls.core.product",
            "-Xmx1G",
            "--add-modules=ALL-SYSTEM",
            "--add-opens=java.base/java.util=ALL-UNNAMED",
            "--add-opens=java.base/java.lang=ALL-UNNAMED",
            "-jar",
        ])
        .arg(launcher)
        .arg("-install")
        .arg(home)
        .arg("-configuration")
        .arg(config)
        .arg("-data")
        .arg(session.path().join("workspace"));
    Ok((command, Some(session)))
}

fn rust_command() -> Result<Command, Failure> {
    let cargo = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .map(|home| home.join("bin"));
    let launched = executable("rust-analyzer", cargo).ok_or(Failure::Missing)?;
    let mut command = Command::new(&launched);
    // A rustup proxy may be found even when the terminal has a stale PATH.
    if let Some(bin) = launched.parent() {
        prepend_path(&mut command, bin);
    }
    Ok(command)
}

fn prepend_path(command: &mut Command, directory: &Path) {
    let path = env::var_os("PATH").unwrap_or_default();
    if let Ok(path) =
        env::join_paths(std::iter::once(directory.to_owned()).chain(env::split_paths(&path)))
    {
        command.env("PATH", path);
    }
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
