//! Checks that LSP selection distinguishes languages and nested subprojects.
//!
//! Temporary project markers verify the choice of server and its workspace
//! root without requiring any server executables.

use std::{fs, io};

use super::{Language, Project, Server};

#[test]
fn selects_each_server_and_prefers_nested_project_markers() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("package.json"), "{}")?;
    let project = root.path().join("nested");
    let src = project.join("src");
    fs::create_dir_all(&src)?;

    for (name, id, server, marker) in [
        (
            "script.JS",
            "javascript",
            Server::TypeScript,
            "tsconfig.json",
        ),
        (
            "component.tsx",
            "typescriptreact",
            Server::TypeScript,
            "tsconfig.json",
        ),
        ("module.py", "python", Server::Python, "pyproject.toml"),
        ("module.c", "c", Server::Clang, "compile_commands.json"),
        ("module.cpp", "cpp", Server::Clang, "compile_commands.json"),
        ("Sample.java", "java", Server::Java, "build.gradle.kts"),
        ("Sample.cs", "csharp", Server::CSharp, "Sample.csproj"),
        ("lib.rs", "rust", Server::Rust, "Cargo.toml"),
    ] {
        fs::write(project.join(marker), "")?;
        let path = src.join(name);
        let language = Language::for_path(&path).expect("supported extension");
        assert_eq!(language.id, id);
        assert_eq!(language.server, server);
        assert_eq!(
            Project::for_file(&path, language)
                .expect("project root")
                .root,
            project
        );
    }
    Ok(())
}
