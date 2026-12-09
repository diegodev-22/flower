//! Compiles text searches and indexes occurrences in an editor buffer.
//!
//! The document index stores a checkpoint every few matches rather than a
//! range for every occurrence. A lookup replays at most one checkpoint block.

use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

use regex::{Regex, RegexBuilder};

const CHECKPOINT_STRIDE: usize = 128;

/// Compiles a bounded Unicode pattern using the same options for all text searches.
pub(crate) fn compile(
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
) -> Result<Regex, regex::Error> {
    let expression = if regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let expression = if whole_word {
        format!(r"\b(?:{expression})\b")
    } else {
        expression
    };
    RegexBuilder::new(&expression)
        .case_insensitive(!case_sensitive)
        .size_limit(2 * 1024 * 1024)
        .build()
}

/// A sparse index into non-empty, non-overlapping matches of a literal query.
pub(crate) struct MatchIndex {
    pattern: Regex,
    checkpoints: Vec<usize>,
    pub(crate) count: usize,
}

impl MatchIndex {
    /// Indexes the supplied text. The query must be nonempty.
    ///
    /// # Errors
    ///
    /// Returns an error if the escaped query exceeds the regex engine's limits.
    pub(crate) fn build(
        text: &str,
        query: &str,
        case_sensitive: bool,
        whole_word: bool,
        canceled: &AtomicBool,
    ) -> Result<Self, regex::Error> {
        let pattern = compile(query, case_sensitive, whole_word, false)?;
        let mut checkpoints = Vec::new();
        let mut count = 0;
        for found in pattern.find_iter(text) {
            if count % CHECKPOINT_STRIDE == 0 {
                if canceled.load(Ordering::Relaxed) {
                    break;
                }
                checkpoints.push(found.start());
            }
            count += 1;
        }
        Ok(Self {
            pattern,
            checkpoints,
            count,
        })
    }

    /// Finds an occurrence by ordinal in the same buffer used to build the index.
    pub(crate) fn occurrence(&self, text: &str, index: usize) -> Option<Range<usize>> {
        if index >= self.count {
            return None;
        }
        self.block(text, index / CHECKPOINT_STRIDE)
            .nth(index % CHECKPOINT_STRIDE)
            .map(|(_, range)| range)
    }

    /// Selects the match containing or following the starting byte, wrapping if needed.
    pub(crate) fn starting_at(&self, text: &str, byte: usize) -> Option<(usize, Range<usize>)> {
        let block = self
            .checkpoints
            .partition_point(|&start| start <= byte)
            .saturating_sub(1);
        self.block(text, block)
            .find(|(_, range)| range.end > byte)
            .or_else(|| self.occurrence(text, 0).map(|range| (0, range)))
    }

    fn block<'a>(
        &'a self,
        text: &'a str,
        block: usize,
    ) -> impl Iterator<Item = (usize, Range<usize>)> + 'a {
        let mut offset = self.checkpoints.get(block).copied();
        let mut index = block * CHECKPOINT_STRIDE;
        std::iter::from_fn(move || {
            let start = offset?;
            if index >= self.count {
                return None;
            }
            // Match against the whole string, so Unicode word boundaries have
            // the same preceding context as they did during indexing.
            let found = self.pattern.find_at(text, start)?;
            offset = Some(found.end());
            let next = (index, found.range());
            index += 1;
            Some(next)
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/editor/search.rs"]
mod tests;
