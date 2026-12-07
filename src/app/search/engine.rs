//! Searches one workspace on a worker thread. Matching uses relative paths
//! and UTF-8 text, with bounded results and cooperative cancellation.

use std::{
    collections::{BinaryHeap, HashMap},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use ignore::{DirEntry, WalkBuilder};
use regex::{Regex, RegexBuilder};

use crate::editor::{MAX_FILE_BYTES, editable_text};

use super::{
    super::explorer::{hidden_entry_name, is_reparse_point},
    Match, SearchMode, SearchOptions, SearchResults, TextMatch,
};

const PATH_LIMIT: usize = 100;
const TEXT_LIMIT: usize = 250;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct RankedPath {
    rank: u8,
    length: usize,
    path: PathBuf,
    directory: bool,
}

pub(super) enum SearchError {
    Read(std::io::Error),
    Pattern,
}

pub(super) fn search(
    root: &Path,
    query: &str,
    options: SearchOptions,
    unsaved: HashMap<PathBuf, String>,
    canceled: &AtomicBool,
) -> Result<SearchResults, SearchError> {
    let pattern = (options.mode != SearchMode::Paths)
        .then(|| compile(query, options))
        .transpose()
        .map_err(|_| SearchError::Pattern)?;
    fs::read_dir(root).map_err(SearchError::Read)?;
    let path_query = normalize(query.trim());
    let path_query = if options.case_sensitive {
        path_query
    } else {
        path_query.to_lowercase()
    };
    let mut paths = BinaryHeap::with_capacity(PATH_LIMIT);
    let mut text_results = Vec::new();
    let mut limited = false;
    let mut bytes = Vec::new();
    let walk = WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(in_workspace)
        .build();
    for entry in walk {
        if canceled.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entry) = entry else { continue };
        let Ok(relative) = entry.path().strip_prefix(root) else {
            continue;
        };
        let Some(kind) = entry
            .file_type()
            .filter(|kind| kind.is_file() || kind.is_dir())
        else {
            continue;
        };
        if relative.as_os_str().is_empty() {
            continue;
        }
        if options.mode != SearchMode::Text
            && let Some((rank, length)) = path_rank(relative, &path_query, options.case_sensitive)
        {
            let candidate = RankedPath {
                rank,
                length,
                path: relative.to_path_buf(),
                directory: kind.is_dir(),
            };
            if paths.len() < PATH_LIMIT {
                paths.push(candidate);
            } else {
                limited = true;
                if let Some(mut last) = paths.peek_mut()
                    && candidate < *last
                {
                    *last = candidate;
                }
            }
        }
        if let Some(pattern) = &pattern
            && kind.is_file()
            && text_results.len() <= TEXT_LIMIT
            && let Some(text) = contents(&entry, &unsaved, &mut bytes)
        {
            find_matches(relative, text, pattern, &mut text_results, canceled);
            if text_results.len() > TEXT_LIMIT && options.mode == SearchMode::Text {
                break;
            }
        }
    }
    limited |= text_results.len() > TEXT_LIMIT;
    text_results.truncate(TEXT_LIMIT);
    let matches = paths
        .into_sorted_vec()
        .into_iter()
        .map(|entry| Match {
            path: entry.path,
            directory: entry.directory,
            text: None,
        })
        .chain(text_results)
        .collect();
    Ok(SearchResults { matches, limited })
}

fn in_workspace(entry: &DirEntry) -> bool {
    entry.depth() == 0
        || (!hidden_entry_name(&entry.file_name().to_string_lossy())
            && !entry.path_is_symlink()
            && !(cfg!(windows) && entry.metadata().is_ok_and(|meta| is_reparse_point(&meta))))
}

fn compile(query: &str, options: SearchOptions) -> Result<Regex, regex::Error> {
    let expression = if options.regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let expression = if options.whole_word {
        format!(r"\b(?:{expression})\b")
    } else {
        expression
    };
    RegexBuilder::new(&expression)
        .case_insensitive(!options.case_sensitive)
        .size_limit(2 * 1024 * 1024)
        .build()
}

fn normalize(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

/// Exact and prefix name matches beat path and fuzzy matches.
fn path_rank(path: &Path, query: &str, case_sensitive: bool) -> Option<(u8, usize)> {
    let raw = path.to_string_lossy();
    let mut path = normalize(&raw);
    if !case_sensitive {
        path = path.to_lowercase();
    }
    let name = path.rsplit('/').next()?;
    let rank = if name == query {
        0
    } else if name.starts_with(query) {
        1
    } else if name.contains(query) {
        2
    } else if path.contains(query) {
        3
    } else if fuzzy_name(name, query) {
        4
    } else {
        return None;
    };
    Some((rank, path.len()))
}

fn fuzzy_name(name: &str, query: &str) -> bool {
    let mut letters = name.chars();
    query
        .chars()
        .all(|wanted| letters.any(|found| found == wanted))
}

/// Reuses one bounded read buffer and uses editor snapshots in place of stale disk text.
fn contents<'a>(
    entry: &DirEntry,
    unsaved: &'a HashMap<PathBuf, String>,
    bytes: &'a mut Vec<u8>,
) -> Option<&'a str> {
    if let Some(text) = unsaved.get(entry.path()) {
        return (text.len() <= MAX_FILE_BYTES && !text.as_bytes().contains(&0)).then_some(text);
    }
    let file = File::open(entry.path()).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE_BYTES as u64 {
        return None;
    }
    bytes.clear();
    file.take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(bytes)
        .ok()?;
    if bytes.len() > MAX_FILE_BYTES || bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok().map(editable_text)
}

fn find_matches(
    path: &Path,
    text: &str,
    pattern: &Regex,
    hits: &mut Vec<Match>,
    canceled: &AtomicBool,
) {
    for (row, line) in text.lines().enumerate() {
        if canceled.load(Ordering::Relaxed) {
            return;
        }
        for matched in pattern.find_iter(line) {
            let end = line.floor_char_boundary((matched.start() + 160).min(line.len()));
            hits.push(Match {
                path: path.to_path_buf(),
                directory: false,
                text: Some(TextMatch {
                    row,
                    bytes: matched.range(),
                    preview: line[matched.start()..end].to_owned(),
                }),
            });
            if hits.len() > TEXT_LIMIT || canceled.load(Ordering::Relaxed) {
                return;
            }
        }
    }
}
