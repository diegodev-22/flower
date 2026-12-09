//! Compares incremental layout against fresh measurement after mixed edits.
//!
//! A rebuilt viewport is the reference for wrap boundaries, row mappings,
//! and unwrapped widths after each edit.

use super::{TextBuffer, Viewport};

#[test]
fn reflows_edits_without_shifting_the_wrong_rows_or_losing_widths() {
    for wrap in [Some(12), None] {
        let mut buffer = TextBuffer::new(String::from(
            "first\r\n\t雪  middle data\r\n\r\nretained suffix wider than every other line\r\n",
        ));
        let mut viewport = Viewport::default();
        viewport.update(&buffer, wrap);

        buffer.move_to(1, 4, false);
        buffer.paste("new row\n   another one\n");
        check_fresh_layout(&buffer, &mut viewport, wrap);

        buffer.move_to(0, 2, false);
        buffer.move_to(2, 5, true);
        buffer.delete_selection();
        check_fresh_layout(&buffer, &mut viewport, wrap);

        buffer.history_step(false);
        check_fresh_layout(&buffer, &mut viewport, wrap);
        buffer.history_step(true);
        check_fresh_layout(&buffer, &mut viewport, wrap);

        buffer.move_to(buffer.line_count() - 2, 0, false);
        buffer.move_to(buffer.line_count() - 1, 0, true);
        buffer.insert("last");
        check_fresh_layout(&buffer, &mut viewport, wrap);
    }
}

fn check_fresh_layout(buffer: &TextBuffer, incremental: &mut Viewport, wrap: Option<usize>) {
    let rebuilt = TextBuffer::new(buffer.as_str().to_owned());
    assert!(buffer.lines().eq(rebuilt.lines()));
    incremental.update(buffer, wrap);
    let mut fresh = Viewport::default();
    fresh.update(&rebuilt, wrap);
    assert_eq!(incremental.row_count, fresh.row_count);
    assert_eq!(incremental.content_width, fresh.content_width);
    for row in 0..fresh.row_count {
        assert_eq!(incremental.row(row), fresh.row(row));
    }
}
