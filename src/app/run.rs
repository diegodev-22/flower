//! Resolves explicit Run menu actions into local terminal commands.
//!
//! File runs use the saved source on disk. Project runs use a recognized
//! manifest or an explicit project command. Nothing is launched on open,
//! save, or session restore.

mod project;

use std::{
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use portable_pty::CommandBuilder;
use tempfile::TempDir;

use crate::i18n::Message;

use super::{App, ConsoleAction, Overlay};

/// An action in the Run menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunAction {
    File,
    Project,
    Build,
    Test,
    Rerun,
    Stop,
}

impl RunAction {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::File => "run-file",
            Self::Project => "run-project",
            Self::Build => "run-build",
            Self::Test => "run-test",
            Self::Rerun => "run-again",
            Self::Stop => "run-stop",
        }
    }
}

/// The last requested target, resolved again before each launch.
#[derive(Clone)]
pub(super) enum Request {
    File(PathBuf),
    Project {
        start: PathBuf,
        workspace: Option<PathBuf>,
        language: Option<project::ProjectKind>,
        action: RunAction,
    },
}

struct Launch {
    cwd: PathBuf,
    command: CommandBuilder,
    artifacts: Option<TempDir>,
}

impl Launch {
    fn in_directory(cwd: &Path, command: CommandBuilder) -> Self {
        Self {
            cwd: cwd.to_path_buf(),
            command,
            artifacts: None,
        }
    }
}

impl App {
    /// Dispatches a Run menu action and reports errors without replacing the editor.
    pub(super) fn run_action(&mut self, action: RunAction) {
        self.overlay = Overlay::None;
        let result = match action {
            RunAction::Stop => self.stop_run(),
            RunAction::Rerun => self
                .last_run
                .clone()
                .ok_or_else(|| Message::new("run-no-previous"))
                .and_then(|request| self.start_run(request, true)),
            _ => self
                .run_request(action)
                .and_then(|request| self.start_run(request, false)),
        };
        if let Err(message) = result {
            self.set_status(Some(message));
        }
    }

    fn run_request(&self, action: RunAction) -> Result<Request, Message> {
        let active = self.active_text().map(|tab| tab.document.path.as_path());
        if action == RunAction::File {
            if self.git.comparison.is_some() || self.editor_is_preview(self.editor_side) {
                return Err(Message::new("run-no-file"));
            }
            return active
                .map(|path| Request::File(path.to_path_buf()))
                .ok_or_else(|| Message::new("run-no-file"));
        }
        let workspace = self
            .explorer
            .as_ref()
            .map(|explorer| explorer.root.as_path());
        let active = active.filter(|path| workspace.is_none_or(|root| path.starts_with(root)));
        let start = active
            .and_then(Path::parent)
            .or(workspace)
            .unwrap_or(&self.cwd);
        Ok(Request::Project {
            start: start.to_path_buf(),
            workspace: workspace.map(Path::to_path_buf),
            language: active.and_then(project::ProjectKind::for_file),
            action,
        })
    }

    fn start_run(&mut self, request: Request, restart: bool) -> Result<(), Message> {
        let previous = self.run_console_index();
        if !restart
            && previous.is_some_and(|index| self.consoles.sessions[index].console.exit.is_none())
        {
            return Err(Message::new("run-already-running"));
        }
        let launch = match &request {
            Request::File(path) => {
                self.require_saved(|tab_path| tab_path == path)?;
                file_launch(path)?
            }
            Request::Project {
                start,
                workspace,
                language,
                action,
            } => {
                // Dependencies may live in another package in the same workspace.
                if let Some(workspace) = workspace {
                    self.require_saved(|path| path.starts_with(workspace))?;
                }
                let launch = project::launch(start, workspace.as_deref(), *language, *action)?;
                self.require_saved(|path| path.starts_with(&launch.cwd))?;
                launch
            }
        };
        if let Some(index) = previous {
            self.consoles.sessions[index]
                .console
                .stop()
                .map_err(run_error)?;
        }
        self.launch_run_console(&launch.cwd, launch.command, launch.artifacts)
            .map_err(run_error)?;
        self.last_run = Some(request);
        Ok(())
    }

    fn stop_run(&mut self) -> Result<(), Message> {
        let index = self
            .run_console_index()
            .ok_or_else(|| Message::new("run-not-running"))?;
        let running = self.consoles.sessions[index]
            .console
            .stop()
            .map_err(run_error)?;
        self.consoles.visible = true;
        self.console_action(ConsoleAction::Select(index));
        self.set_status(Some(Message::new(if running {
            "run-stopped"
        } else {
            "run-not-running"
        })));
        Ok(())
    }

    fn require_saved(&self, matches: impl Fn(&Path) -> bool) -> Result<(), Message> {
        if let Some(tab) = self
            .tabs
            .iter()
            .find(|tab| tab.is_dirty() && matches(tab.path()))
        {
            return Err(Message::new("run-save-first")
                .with("file", super::file_name(tab.path()).into_owned()));
        }
        Ok(())
    }
}

fn file_launch(path: &Path) -> Result<Launch, Message> {
    let cwd = path
        .parent()
        .filter(|_| path.is_file())
        .ok_or_else(|| Message::new("run-file-missing"))?;
    let file = Path::new(".").join(
        path.file_name()
            .ok_or_else(|| Message::new("run-no-file"))?,
    );
    let extension = extension(path);
    let command = match extension.as_str() {
        "py" | "pyw" => command(python(cwd)?, ["-u".as_ref(), file.as_os_str()]),
        "js" | "mjs" | "cjs" => command(tool(&["node"])?, [&file]),
        "ts" | "mts" | "cts" | "tsx" | "jsx" => {
            let tsx = cwd
                .ancestors()
                .map(|dir| dir.join("node_modules/tsx/dist/cli.mjs"))
                .find(|script| script.is_file());
            let node = tool(&["node"])?;
            if let Some(tsx) = tsx {
                command(node, [tsx, file])
            } else if matches!(extension.as_str(), "tsx" | "jsx") {
                return Err(Message::new("run-jsx-needs-tsx"));
            } else {
                command(node, [file])
            }
        }
        "java" => command(tool(&["java"])?, [file]),
        "cs" => command(
            tool(&["dotnet"])?,
            ["run".as_ref(), "--file".as_ref(), file.as_os_str()],
        ),
        "rs" | "c" | "cc" | "cpp" | "cxx" | "c++" => return compile_file(cwd, &file, &extension),
        _ => return Err(Message::new("run-file-unsupported")),
    };
    Ok(Launch::in_directory(cwd, command))
}

/// Compiles a standalone translation unit into a private temporary directory.
///
/// The integrated console shows compiler output and only runs the resulting
/// program on a successful build. The session owns the output directory.
fn compile_file(cwd: &Path, file: &Path, extension: &str) -> Result<Launch, Message> {
    let compilers: &[&str] = match extension {
        "rs" => &["rustc"],
        "c" => &["clang", "gcc", "cl"],
        _ => &["clang++", "g++", "cl"],
    };
    let compiler = tool(compilers)?;
    let artifacts = tempfile::tempdir().map_err(run_error)?;
    let output = artifacts.path().join(if cfg!(windows) {
        "program.exe"
    } else {
        "program"
    });
    let args = if compiler
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("cl"))
    {
        let mut object_flag = OsString::from("/Fo");
        object_flag.push(artifacts.path().join("program.obj"));
        let mut executable_flag = OsString::from("/Fe");
        executable_flag.push(&output);
        let mut args = vec![OsString::from("/nologo"), object_flag, executable_flag];
        if extension != "c" {
            args.push("/EHsc".into());
        }
        args.push(file.into());
        args
    } else {
        let mut args = Vec::new();
        if extension == "rs" {
            // A Rust crate name cannot contain spaces or punctuation from a filename.
            args.extend([
                "--edition=2024".into(),
                "--crate-name".into(),
                "flower_program".into(),
            ]);
        }
        args.extend([file.into(), "-o".into(), output.as_os_str().to_owned()]);
        args
    };

    #[cfg(windows)]
    let command = windows_launcher(&compiler, &args, Some(&output))?;
    #[cfg(not(windows))]
    let command = command(
        tool(&["sh"])?,
        [
            OsStr::new("-c"),
            OsStr::new(r#"compiler=$1 output=$2; shift 2; "$compiler" "$@" && exec "$output""#),
            OsStr::new("flower-run"),
            compiler.as_os_str(),
            output.as_os_str(),
        ]
        .into_iter()
        .chain(args.iter().map(OsString::as_os_str)),
    );
    Ok(Launch {
        cwd: cwd.to_path_buf(),
        command,
        artifacts: Some(artifacts),
    })
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn command(
    program: impl AsRef<OsStr>,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
) -> CommandBuilder {
    let mut command = CommandBuilder::new(program);
    command.args(args);
    command
}

fn python(start: &Path) -> Result<PathBuf, Message> {
    let interpreter = if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    };
    start
        .ancestors()
        .flat_map(|dir| [dir.join(".venv"), dir.join("venv")])
        .map(|dir| dir.join(interpreter))
        .find(|path| path.is_file())
        .map_or_else(
            || {
                tool(if cfg!(windows) {
                    &["python", "py"]
                } else {
                    &["python3", "python"]
                })
            },
            Ok,
        )
}

fn tool(names: &[&str]) -> Result<PathBuf, Message> {
    names
        .iter()
        .find_map(|name| find_tool(name))
        .ok_or_else(|| Message::new("run-tool-missing").with("tool", names.join(" / ")))
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let mut file = OsString::from(name);
    if cfg!(windows) && Path::new(name).extension().is_none() {
        file.push(".exe");
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
}

#[cfg(windows)]
fn windows_launcher(
    program: &Path,
    args: &[OsString],
    output: Option<&Path>,
) -> Result<CommandBuilder, Message> {
    // Keep paths and compiler arguments out of the PowerShell source. The
    // optional output is the executable in a private temporary directory.
    let script = "$ErrorActionPreference = 'Stop'; \
        $arguments = @(ConvertFrom-Json -InputObject $env:FLOWER_RUN_ARGS); \
        $program = $env:FLOWER_RUN_PROGRAM; $output = $env:FLOWER_RUN_OUTPUT; \
        Remove-Item Env:FLOWER_RUN_ARGS,Env:FLOWER_RUN_PROGRAM,Env:FLOWER_RUN_OUTPUT -ErrorAction SilentlyContinue; \
        & $program @arguments; \
        if ($LASTEXITCODE -ne 0 -or -not $output) { exit $LASTEXITCODE }; \
        & $output; exit $LASTEXITCODE";
    let args = args
        .iter()
        .map(|arg| {
            arg.to_str()
                .ok_or_else(|| Message::new("run-argument-encoding"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut command = command(
        tool(&["powershell"])?,
        [
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ],
    );
    command.env("FLOWER_RUN_PROGRAM", program);
    command.env(
        "FLOWER_RUN_ARGS",
        serde_json::to_string(&args).map_err(run_error)?,
    );
    command.env("FLOWER_RUN_OUTPUT", output.unwrap_or_else(|| Path::new("")));
    Ok(command)
}

fn run_error(error: impl std::fmt::Display) -> Message {
    Message::error("run-error", error)
}

#[cfg(test)]
#[path = "../../tests/unit/app/run_resolution.rs"]
mod tests;
