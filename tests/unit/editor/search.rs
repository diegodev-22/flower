//! Checks sparse offsets, Unicode matching, and ordinal lookup.

use super::*;

#[test]
fn looks_up_matches_across_sparse_checkpoints() -> Result<(), regex::Error> {
    let text = "caféine CAFÉ café ".repeat(300);
    let index = MatchIndex::build(&text, "café", false, true, &AtomicBool::new(false))?;
    assert_eq!(index.count, 600);
    for ordinal in [0, 127, 128, 255, 597, 599] {
        let range = index.occurrence(&text, ordinal).unwrap();
        assert_eq!(
            &text[range.clone()],
            if ordinal % 2 == 0 { "CAFÉ" } else { "café" }
        );
        assert_eq!(
            index.starting_at(&text, range.start + 1),
            Some((ordinal, range))
        );
    }
    assert_eq!(
        index
            .starting_at(&text, text.len())
            .map(|(ordinal, _)| ordinal),
        Some(0)
    );
    assert!(index.occurrence(&text, index.count).is_none());
    Ok(())
}

#[test]
fn treats_pattern_metacharacters_as_literal_text() -> Result<(), regex::Error> {
    let text = "a.b axb A.B";
    let index = MatchIndex::build(text, "a.b", true, false, &AtomicBool::new(false))?;
    assert_eq!(index.count, 1);
    assert_eq!(index.occurrence(text, 0), Some(0..3));
    Ok(())
}
