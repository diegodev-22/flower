//! Reads and writes bounded Content-Length frames on LSP standard I/O.
//!
//! A blank CRLF line separates the headers from the JSON body. The declared
//! content length counts encoded bytes, so the next frame begins immediately
//! after the body whether or not the payload contains multibyte characters.

use std::io::{self, BufRead, Read, Write};

use serde_json::Value;

const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_HEADER_BYTES: u64 = 4096;

/// Reads one message and rejects malformed or oversized frames.
///
/// # Errors
///
/// Returns an error for incomplete headers or bodies, invalid lengths or
/// JSON, and underlying stream failures.
pub(super) fn read_message(input: &mut impl BufRead) -> io::Result<Value> {
    let mut length = None;
    let mut headers = (&mut *input).take(MAX_HEADER_BYTES);
    let mut line = Vec::new();
    loop {
        line.clear();
        if headers.read_until(b'\n', &mut line)? == 0 || !line.ends_with(b"\r\n") {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete LSP header",
            ));
        }
        if line == b"\r\n" {
            break;
        }
        if let Some((name, value)) = std::str::from_utf8(&line)
            .ok()
            .and_then(|line| line.split_once(':'))
            && name.eq_ignore_ascii_case("Content-Length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let length = length
        .filter(|length| *length <= MAX_MESSAGE_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid LSP Content-Length"))?;
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(io::Error::other)
}

/// Writes a complete message, with the length measured in UTF-8 bytes.
///
/// # Errors
///
/// Returns an error if the message cannot be serialized or the stream cannot
/// be written or flushed.
pub(super) fn write_message(output: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(message).map_err(io::Error::other)?;
    write!(output, "Content-Length: {}\r\n\r\n", body.len())?;
    output.write_all(&body)?;
    output.flush()
}

#[cfg(test)]
#[path = "../../tests/unit/lsp/protocol.rs"]
mod tests;
