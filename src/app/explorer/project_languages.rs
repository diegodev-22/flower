//! Infers explorer language hints from root-level manifests and source filenames.
//!
//! This is a hint for the project status, independent of the grammar used by
//! any open file. It never scans unexpanded directories or reads file contents.
//! A project can report several languages, even if its active tab uses a
//! different syntax or no syntax at all.

use std::{collections::BTreeSet, path::Path};

/// Returns sorted, distinct languages, preferring manifests to source filenames.
pub(super) fn languages<'a>(files: impl Iterator<Item = &'a Path>) -> Vec<&'static str> {
    let mut manifests = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let mut node_manifest = false;
    for file in files {
        let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let language = match name.to_ascii_lowercase().as_str() {
            "cargo.toml" => "Rust",
            "pyproject.toml" | "pipfile" | "requirements.txt" | "setup.py" => "Python",
            "go.mod" => "Go",
            "tsconfig.json" => "TypeScript",
            "package.json" => {
                node_manifest = true;
                continue;
            }
            "pom.xml" => "Java",
            "composer.json" => "PHP",
            "gemfile" => "Ruby",
            "package.swift" => "Swift",
            "pubspec.yaml" => "Dart",
            "mix.exs" => "Elixir",
            _ => {
                match file.extension().and_then(|extension| extension.to_str()) {
                    Some(extension) if extension.eq_ignore_ascii_case("csproj") => {
                        manifests.insert("C#");
                    }
                    Some(extension) if extension.eq_ignore_ascii_case("fsproj") => {
                        manifests.insert("F#");
                    }
                    Some(extension) => {
                        sources.extend(source_language(&extension.to_ascii_lowercase()));
                    }
                    None => {}
                }
                continue;
            }
        };
        manifests.insert(language);
    }
    if node_manifest {
        manifests.insert(
            if manifests.contains("TypeScript") || sources.contains("TypeScript") {
                "TypeScript"
            } else {
                "JavaScript"
            },
        );
    }
    if manifests.is_empty() {
        sources.into_iter().collect()
    } else {
        manifests.into_iter().collect()
    }
}

fn source_language(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "rs" => "Rust",
        "py" | "pyw" => "Python",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "go" => "Go",
        "java" => "Java",
        "kt" => "Kotlin",
        "c" => "C",
        "cc" | "cpp" | "cxx" | "hpp" => "C++",
        "cs" => "C#",
        "fs" => "F#",
        "php" => "PHP",
        "rb" => "Ruby",
        "swift" => "Swift",
        "dart" => "Dart",
        "ex" => "Elixir",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        _ => return None,
    })
}
