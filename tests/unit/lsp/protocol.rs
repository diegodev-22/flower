//! Checks that LSP frames preserve UTF-8 byte lengths and message boundaries.
//!
//! In-memory streams exercise consecutive, oversized, and truncated frames
//! without launching a language server.

use super::{read_message, write_message};
use serde_json::json;

#[test]
fn reads_consecutive_messages_with_multibyte_text() -> std::io::Result<()> {
    let first = json!({"text": "ñ雪🦀"});
    let second = json!({"id": 7});
    let mut output = Vec::new();
    write_message(&mut output, &first)?;
    write_message(&mut output, &second)?;
    let mut input = output.as_slice();
    assert_eq!(read_message(&mut input)?, first);
    assert_eq!(read_message(&mut input)?, second);
    assert!(input.is_empty());
    Ok(())
}

#[test]
fn rejects_oversized_and_truncated_messages() {
    for frame in [
        b"Content-Length: 999999999\r\n\r\n".as_slice(),
        b"Content-Length: 10\r\n\r\n{}",
        b"Content-Length: 10\n",
    ] {
        assert!(read_message(&mut { frame }).is_err());
    }
}
