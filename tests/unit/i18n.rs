//! Verifies Fluent catalog coverage and formatting in each supported locale.
//!
//! Checking both catalogs directly distinguishes missing translations or
//! invalid syntax from values that would otherwise use the English fallback.

use super::{ENGLISH, ENGLISH_CATALOG, Language, Message, SPANISH, SPANISH_CATALOG};

#[test]
fn catalogs_parse_and_define_the_same_messages() {
    let ids = |source: &'static str| -> Vec<&'static str> {
        let mut ids: Vec<_> = source
            .lines()
            .filter_map(|line| line.split_once(" = ").map(|(id, _)| id))
            .collect();
        ids.sort_unstable();
        ids
    };
    let keys = ids(ENGLISH);
    assert_eq!(keys, ids(SPANISH));
    let english = ENGLISH_CATALOG
        .as_ref()
        .expect("valid English Fluent catalog");
    let spanish = SPANISH_CATALOG
        .as_ref()
        .expect("valid Spanish Fluent catalog");
    for id in keys {
        assert!(english.get_message(id).is_some(), "{id}");
        assert!(spanish.get_message(id).is_some(), "{id}");
    }
    let status = Message::new("status-position")
        .with("syntax", "Rust")
        .with("row", 3)
        .with("column", 7)
        .with("mode", "INS");
    assert_eq!(
        status.render(Language::English),
        "Rust  |  Ln 3, Col 7  |  UTF-8  |  INS"
    );
    assert_eq!(
        status.render(Language::Spanish),
        "Rust  |  Lín. 3, col. 7  |  UTF-8  |  INS"
    );
}
