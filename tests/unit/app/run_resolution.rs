//! Checks project resolution without launching tools or reading global configuration.

use std::{fs, io};

use crate::i18n::Language;

use super::{
    RunAction,
    project::{self, ProjectKind},
};

#[test]
fn cargo_actions_resolve_from_a_source_subdirectory() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path();
    let source_dir = root.join("src");
    fs::create_dir(&source_dir)?;
    fs::write(root.join("Cargo.toml"), "")?;
    for (action, subcommand) in [
        (RunAction::Project, "run"),
        (RunAction::Build, "build"),
        (RunAction::Test, "test"),
    ] {
        let launch = project::launch(&source_dir, Some(root), Some(ProjectKind::Cargo), action)
            .expect("Cargo command resolves");
        assert_eq!(launch.cwd, root);
        assert_eq!(launch.command.get_argv()[1..], [subcommand]);
    }
    let result = project::launch(
        &source_dir,
        Some(&source_dir),
        Some(ProjectKind::Cargo),
        RunAction::Project,
    );
    assert!(
        result.is_err(),
        "never discovers a project above the open workspace"
    );
    Ok(())
}

#[test]
fn prefers_flower_run_config_and_falls_back_to_the_legacy_file() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path();
    fs::write(root.join("runner.exe"), "")?;
    for (directory, argument) in [(".noria", "legacy"), (".flower", "current")] {
        let config = root.join(directory);
        fs::create_dir(&config)?;
        fs::write(
            config.join("run.json"),
            format!(r#"{{"run":{{"program":"./runner.exe","args":["{argument}"]}}}}"#),
        )?;
        let launch = project::launch(root, Some(root), None, RunAction::Project)
            .expect("the project's run configuration resolves");
        assert_eq!(launch.cwd, root);
        assert_eq!(launch.command.get_argv()[1..], [argument]);
    }
    Ok(())
}

#[test]
fn projects_without_an_unambiguous_entry_point_require_a_configuration() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path();
    fs::write(root.join("first.csproj"), "")?;
    fs::write(root.join("second.csproj"), "")?;
    let result = project::launch(
        root,
        Some(root),
        Some(ProjectKind::Dotnet),
        RunAction::Project,
    );
    let message = result.err().expect("multiple targets must not launch");
    assert!(
        message
            .render(Language::English)
            .contains("Multiple project targets")
    );
    fs::write(root.join("CMakeLists.txt"), "")?;
    let result = project::launch(
        root,
        Some(root),
        Some(ProjectKind::Native),
        RunAction::Build,
    );
    let message = result.err().expect("CMake build directory is missing");
    assert!(
        message
            .render(Language::English)
            .contains("Configure CMake")
    );
    Ok(())
}
