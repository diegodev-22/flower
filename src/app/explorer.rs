//! Builds a navigable tree without reading directories until they are expanded.
//!
//! The visible rows are a snapshot of the filesystem. Refreshing the snapshot
//! keeps the expanded paths and restores the selection by path when possible.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use crate::editor::{SAVE_PREFIX, SAVE_SUFFIX, text::display_width};

use super::{file_name, project};

/// A file or directory in the flattened tree, with its indentation level.
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) depth: usize,
    pub(crate) directory: bool,
    pub(crate) expanded: bool,
    /// Whether each ancestor has more siblings below it in the displayed tree.
    pub(crate) continuing_ancestors: Vec<bool>,
    /// Whether this entry is the last visible child of its parent.
    pub(crate) last_sibling: bool,
}

impl Entry {
    /// Returns the tree connectors before this entry's icon or name.
    pub(crate) fn tree_prefix(&self) -> String {
        let mut prefix = String::with_capacity(self.continuing_ancestors.len() * 4 + 4);
        for &continues in &self.continuing_ancestors {
            prefix.push_str(if continues { "│   " } else { "    " });
        }
        prefix.push_str(if self.last_sibling {
            "└── "
        } else {
            "├── "
        });
        prefix
    }

    /// Returns a folder glyph that distinguishes expanded and collapsed folders.
    pub(crate) fn folder_icon(&self) -> Option<&'static str> {
        self.directory
            .then_some(if self.expanded { "📂" } else { "📁" })
    }

    /// Returns the entry name without its tree prefix or folder icon.
    pub(crate) fn name(&self) -> String {
        file_name(&self.path).into_owned()
    }

    /// Returns the complete display label used to measure horizontal scrolling.
    pub(crate) fn label(&self) -> String {
        let mut label = self.tree_prefix();
        if let Some(icon) = self.folder_icon() {
            label.push_str(icon);
            label.push(' ');
        }
        label.push_str(&self.name());
        label
    }
}

/// Holds the root, persisted expansion choices, and keyboard selection.
pub(crate) struct Explorer {
    pub(crate) root: PathBuf,
    pub(crate) selected: usize,
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) content_width: usize,
    pub(crate) reveal_selection: bool,
    pub(crate) rows: Vec<Entry>,
    pub(crate) languages: Vec<&'static str>,
    expanded: HashSet<PathBuf>,
}

impl Explorer {
    /// Creates the tree and verifies that the root can be listed.
    pub(super) fn open(root: PathBuf) -> io::Result<Self> {
        let mut explorer = Self {
            root,
            selected: 0,
            top: 0,
            left: 0,
            content_width: 0,
            reveal_selection: true,
            rows: Vec::new(),
            languages: Vec::new(),
            expanded: HashSet::new(),
        };
        explorer.refresh()?;
        Ok(explorer)
    }

    /// Rebuilds the visible tree without following symlinks or junctions.
    pub(super) fn refresh(&mut self) -> io::Result<()> {
        let mut pending = children(&self.root, 0, Vec::new(), &self.expanded)?;
        self.languages = project::languages(
            pending
                .iter()
                .filter(|entry| !entry.directory)
                .map(|entry| entry.path.as_path()),
        );
        let mut rows = Vec::new();
        let mut expanded = HashSet::new();
        while let Some(mut entry) = pending.pop() {
            if entry.expanded {
                // A disappearing subfolder should not hide its siblings.
                let mut continuing_ancestors = entry.continuing_ancestors.clone();
                continuing_ancestors.push(!entry.last_sibling);
                match children(
                    &entry.path,
                    entry.depth + 1,
                    continuing_ancestors,
                    &self.expanded,
                ) {
                    Ok(children) => {
                        expanded.insert(entry.path.clone());
                        pending.extend(children);
                    }
                    Err(_) => entry.expanded = false,
                }
            }
            rows.push(entry);
        }

        let previous_path = self.rows.get(self.selected).map(|entry| &entry.path);
        let selected = previous_path
            .and_then(|path| rows.iter().position(|entry| &entry.path == path))
            .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
        self.reveal_selection |= selected != self.selected;
        self.selected = selected;
        self.content_width = rows
            .iter()
            .map(|entry| display_width(&entry.label()))
            .max()
            .unwrap_or(0);
        self.rows = rows;
        self.expanded = expanded;
        self.top = self.top.min(self.rows.len().saturating_sub(1));
        Ok(())
    }

    /// Clamps the viewport and reveals the selection after keyboard navigation.
    pub(crate) fn prepare_view(&mut self, height: usize) {
        self.top = self.top.min(self.rows.len().saturating_sub(height.max(1)));
        if self.reveal_selection && height > 0 {
            self.top = self.top.min(self.selected);
            if self.selected - self.top >= height {
                self.top = self.selected + 1 - height;
            }
            self.reveal_selection = false;
        }
    }

    pub(super) fn select(&mut self, row: usize) {
        self.selected = row.min(self.rows.len().saturating_sub(1));
        self.reveal_selection = true;
    }

    pub(super) fn selected_entry(&self) -> Option<&Entry> {
        self.rows.get(self.selected)
    }

    /// Updates the selected directory after checking that it can be read.
    pub(super) fn set_expanded(&mut self, expand: bool) -> io::Result<()> {
        let Some(entry) = self.rows.get(self.selected).filter(|entry| entry.directory) else {
            return Ok(());
        };
        if expand {
            fs::read_dir(&entry.path)?;
            self.expanded.insert(entry.path.clone());
        } else {
            self.expanded.remove(&entry.path);
        }
        self.refresh()
    }

    /// Selects the parent of a file or a collapsed directory.
    pub(super) fn select_parent(&mut self) {
        let parent = self.selected_entry().and_then(|entry| entry.path.parent());
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| Some(row.path.as_path()) == parent)
        {
            self.select(index);
        }
    }
}

/// Returns siblings in reverse display order for a last-in, first-out traversal.
fn children(
    root: &Path,
    depth: usize,
    continuing_ancestors: Vec<bool>,
    expanded: &HashSet<PathBuf>,
) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(root)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if name_text.eq_ignore_ascii_case(".git")
            || (name_text.starts_with(SAVE_PREFIX) && name_text.ends_with(SAVE_SUFFIX))
        {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !(kind.is_dir() || kind.is_file()) || is_reparse_point(&entry) {
            continue;
        }
        let path = entry.path();
        entries.push(Entry {
            directory: kind.is_dir(),
            expanded: kind.is_dir() && expanded.contains(&path),
            depth,
            continuing_ancestors: continuing_ancestors.clone(),
            last_sibling: false,
            path,
        });
    }
    // Directories precede files; names are sorted without case so the tree
    // resembles the ordering of common file explorers on Windows.
    entries.sort_by_cached_key(|entry| {
        let name = entry.path.file_name().unwrap_or_default().to_string_lossy();
        (
            entry.directory,
            std::cmp::Reverse(name.to_lowercase()),
            std::cmp::Reverse(entry.path.clone()),
        )
    });
    // `pending` is a stack, so the first reversed entry is the last one drawn.
    if let Some(last) = entries.first_mut() {
        last.last_sibling = true;
    }
    Ok(entries)
}

#[cfg(windows)]
fn is_reparse_point(entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    entry
        .metadata()
        .is_ok_and(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

#[cfg(not(windows))]
fn is_reparse_point(_: &fs::DirEntry) -> bool {
    false
}
