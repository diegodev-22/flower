//! Detects project commands from manifests and reads explicit local overrides.
//!
//! Searches from the active file toward the open workspace root. A manifest
//! must identify a single project at a directory, or match the active file's
//! language when several toolchains share that directory.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::{Launch, Message, RunAction, command, extension, python, run_error, tool};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ProjectKind {
    Cargo,
    Node,
    Python,
    Native,
    Java,
    Dotnet,
}

impl ProjectKind {
    pub(super) fn for_file(path: &Path) -> Option<Self> {
        let language = crate::lsp::Language::for_path(path)?;
        use crate::lsp::Server;
        Some(match language.server {
            Server::Rust => Self::Cargo,
            Server::TypeScript => Self::Node,
            Server::Python => Self::Python,
            Server::Clang => Self::Native,
            Server::Java => Self::Java,
            Server::CSharp => Self::Dotnet,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    run: Option<ConfiguredCommand>,
    build: Option<ConfiguredCommand>,
    test: Option<ConfiguredCommand>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfiguredCommand {
    program: String,
    #[serde(default)]
    args: Vec<String>,
}

/// Resolves one project action without running build scripts during detection.
pub(super) fn launch(
    start: &Path,
    workspace: Option<&Path>,
    language: Option<ProjectKind>,
    action: RunAction,
) -> Result<Launch, Message> {
    let directories = || {
        start
            .ancestors()
            .take_while(|dir| workspace.is_none_or(|root| dir.starts_with(root)))
    };
    for root in directories() {
        let config = match read_json::<Config>(&root.join(".flower/run.json"))? {
            Some(config) => Some(config),
            None => read_json(&root.join(".noria/run.json"))?,
        };
        let Some(config) = config else {
            continue;
        };
        let configured = match action {
            RunAction::Project => config.run,
            RunAction::Build => config.build,
            RunAction::Test => config.test,
            _ => return Err(Message::new("run-no-project")),
        };
        if let Some(configured) = configured {
            return configured_launch(root, configured);
        }
    }

    for root in directories() {
        let local = projects_at(root)?;
        if let Some((_, project)) = local.iter().find(|(kind, _)| Some(*kind) == language) {
            return project_launch(root, project, action);
        }
        match local.as_slice() {
            [] => {}
            [(_, project)] => return project_launch(root, project, action),
            _ => return Err(Message::new("run-project-ambiguous")),
        }
    }
    Err(Message::new("run-no-project"))
}

fn configured_launch(root: &Path, configured: ConfiguredCommand) -> Result<Launch, Message> {
    let program = Path::new(&configured.program);
    let program = if program.components().count() > 1 || program.is_absolute() {
        let path = root.join(program);
        if !path.is_file() {
            return Err(Message::new("run-tool-missing").with("tool", configured.program));
        }
        path
    } else {
        tool(&[&configured.program])?
    };
    if cfg!(windows) && !matches!(extension(&program).as_str(), "exe" | "com") {
        return Err(Message::new("run-config-needs-executable"));
    }
    Ok(Launch::in_directory(
        root,
        command(program, configured.args),
    ))
}

enum Project {
    Cargo,
    Node,
    Python,
    CMake,
    Make,
    Gradle,
    Maven,
    Dotnet(Vec<PathBuf>),
}

fn projects_at(root: &Path) -> Result<Vec<(ProjectKind, Project)>, Message> {
    let has = |name: &str| root.join(name).is_file();
    let mut projects = Vec::new();
    if has("Cargo.toml") {
        projects.push((ProjectKind::Cargo, Project::Cargo));
    }
    if has("package.json") {
        projects.push((ProjectKind::Node, Project::Node));
    }
    if [
        "pyproject.toml",
        "setup.py",
        "requirements.txt",
        "Pipfile",
        "__main__.py",
        "main.py",
    ]
    .into_iter()
    .any(has)
    {
        projects.push((ProjectKind::Python, Project::Python));
    }
    if has("CMakeLists.txt") {
        projects.push((ProjectKind::Native, Project::CMake));
    } else if ["Makefile", "makefile", "GNUmakefile"].into_iter().any(has) {
        projects.push((ProjectKind::Native, Project::Make));
    }
    if [
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
    ]
    .into_iter()
    .any(has)
    {
        projects.push((ProjectKind::Java, Project::Gradle));
    } else if has("pom.xml") {
        projects.push((ProjectKind::Java, Project::Maven));
    }
    // .NET project filenames are not fixed. Pass the selected path explicitly
    // so dotnet doesn't choose a different target from the same directory.
    let entries = fs::read_dir(root).map_err(run_error)?;
    let mut dotnet = Vec::new();
    for entry in entries {
        let entry = entry.map_err(run_error)?;
        let path = entry.path();
        if matches!(extension(&path).as_str(), "csproj" | "sln" | "slnx") && path.is_file() {
            dotnet.push(Path::new(".").join(entry.file_name()));
        }
    }
    if !dotnet.is_empty() {
        projects.push((ProjectKind::Dotnet, Project::Dotnet(dotnet)));
    }
    Ok(projects)
}

fn project_launch(root: &Path, project: &Project, action: RunAction) -> Result<Launch, Message> {
    let not_configured = || Message::new("run-action-not-configured");
    let (tool_names, args): (&[&str], Vec<OsString>) = match project {
        Project::Cargo => (&["cargo"], vec![verb(action).into()]),
        Project::Node => {
            let script = match action {
                RunAction::Project => "start",
                _ => verb(action),
            };
            let manifest = read_json::<serde_json::Value>(&root.join("package.json"))?;
            if !manifest
                .as_ref()
                .and_then(|value| value["scripts"][script].as_str())
                .is_some_and(|script| !script.trim().is_empty())
            {
                return Err(not_configured());
            }
            (
                if cfg!(windows) {
                    &["npm.cmd", "npm"]
                } else {
                    &["npm"]
                },
                vec!["run".into(), script.into()],
            )
        }
        Project::Python => {
            let args: &[&str] = match action {
                RunAction::Project if root.join("__main__.py").is_file() => &["-u", "."],
                RunAction::Project if root.join("main.py").is_file() => &["-u", "./main.py"],
                RunAction::Test => &["-u", "-m", "unittest", "discover"],
                _ => return Err(not_configured()),
            };
            return Ok(Launch::in_directory(root, command(python(root)?, args)));
        }
        Project::CMake => {
            if action == RunAction::Project {
                return Err(not_configured());
            }
            if !root.join("build/CMakeCache.txt").is_file() {
                return Err(Message::new("run-cmake-not-configured"));
            }
            if action == RunAction::Build {
                (&["cmake"], vec!["--build".into(), "build".into()])
            } else {
                (
                    &["ctest"],
                    vec![
                        "--test-dir".into(),
                        "build".into(),
                        "--output-on-failure".into(),
                    ],
                )
            }
        }
        Project::Make if action == RunAction::Build => (&["make", "mingw32-make"], vec![]),
        Project::Make => return Err(not_configured()),
        Project::Gradle => (
            if cfg!(windows) {
                &["gradle.bat", "gradle"]
            } else {
                &["gradle"]
            },
            vec![verb(action).into()],
        ),
        Project::Maven => {
            let goal = match action {
                RunAction::Build => "compile",
                RunAction::Test => "test",
                _ => return Err(not_configured()),
            };
            (
                if cfg!(windows) {
                    &["mvn.cmd", "mvn"]
                } else {
                    &["mvn"]
                },
                vec![goal.into()],
            )
        }
        Project::Dotnet(targets) => {
            let projects = targets.iter().filter(|path| extension(path) == "csproj");
            let solutions = targets.iter().filter(|path| extension(path) != "csproj");
            let candidates: Vec<_> =
                if action == RunAction::Project || solutions.clone().next().is_none() {
                    projects.collect()
                } else {
                    solutions.collect()
                };
            let [target] = candidates.as_slice() else {
                if candidates.is_empty() {
                    return Err(not_configured());
                }
                return Err(Message::new("run-project-ambiguous"));
            };
            let mut args = vec![verb(action).into()];
            if action == RunAction::Project {
                args.push("--project".into());
            }
            args.push(target.as_os_str().into());
            (&["dotnet"], args)
        }
    };
    let program = tool(tool_names)?;
    #[cfg(windows)]
    if matches!(extension(&program).as_str(), "bat" | "cmd") {
        // Batch launchers are used only for known tools with fixed arguments
        // above; configured programs are launched directly as executables.
        return Ok(Launch::in_directory(
            root,
            super::windows_launcher(&program, &args, None)?,
        ));
    }
    Ok(Launch::in_directory(root, command(program, args)))
}

fn verb(action: RunAction) -> &'static str {
    match action {
        RunAction::Build => "build",
        RunAction::Test => "test",
        _ => "run",
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, Message> {
    let error = |detail: &dyn std::fmt::Display| {
        Message::error("run-config-error", detail).with("file", path.display().to_string())
    };
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
            .map(Some)
            .map_err(|err| error(&err)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(error(&err)),
    }
}
