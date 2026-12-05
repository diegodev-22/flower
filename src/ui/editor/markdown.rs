//! Renders Markdown as styled terminal text using CommonMark and GFM events.
//!
//! The preview never opens links or fetches images. HTML is displayed as
//! literal text, and control characters are sanitized before reaching the terminal.
//! Parsing and wrapping are cached separately, so resizing the pane can
//! reflow the preview without reparsing the document.

use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    editor::text::{TextBuffer, display_width},
    i18n::Language,
};

use crate::ui::{Axis, EditorViewTarget, MUTED, TERMINAL_STYLE, label, pane_scrollbar, row};

const MAX_PREVIEW_BYTES: usize = 512 * 1024;
const HEADING: Color = Color::Rgb(139, 217, 232);
const LINK: Color = Color::Rgb(157, 202, 253);
const CODE: Color = Color::Rgb(167, 223, 161);

/// Caches parsed lines by buffer revision and wrapped rows by terminal width.
#[derive(Default)]
pub(crate) struct MarkdownPreview {
    revision: Option<usize>,
    logical: Vec<Line<'static>>,
    width: Option<u16>,
    rows: Vec<Line<'static>>,
    /// The first wrapped row visible in the pane.
    pub(crate) top: usize,
}

impl MarkdownPreview {
    /// Marks the cache stale when the file is replaced with a fresh buffer.
    pub(crate) fn invalidate(&mut self) {
        self.revision = None;
    }

    /// Rebuilds parsed lines on an edit, and wrapped rows on an edit or resize.
    fn prepare(&mut self, buffer: &TextBuffer, width: u16) {
        if self.revision != Some(buffer.revision()) {
            self.logical = MarkdownLines::parse(buffer.as_str());
            self.revision = Some(buffer.revision());
            self.width = None;
        }
        if self.width != Some(width) {
            self.rows.clear();
            for line in &self.logical {
                wrap_line(line, usize::from(width), &mut self.rows);
            }
            self.width = Some(width);
        }
    }

    /// Draws the preview and records its vertical scrolling range and hit targets.
    pub(super) fn draw(
        &mut self,
        frame: &mut Frame<'_>,
        buffer: &TextBuffer,
        target: &mut EditorViewTarget,
        language: Language,
        focused: bool,
    ) {
        let area = target.area;
        let title = if focused { HEADING } else { MUTED };
        label(
            frame,
            row(area, 0),
            &language.text("editor-markdown-preview"),
            TERMINAL_STYLE.fg(title).add_modifier(Modifier::BOLD),
        );
        target.preview_last = Some(0);
        if area.width < 7 || area.height < 2 {
            return;
        }
        if buffer.as_str().len() > MAX_PREVIEW_BYTES {
            label(
                frame,
                row(area, 1),
                &language.text("editor-markdown-too-large"),
                TERMINAL_STYLE,
            );
            return;
        }
        // Reserve a margin and a scrollbar column so the text never shifts with overflow.
        let body = Rect::new(area.x + 1, area.y + 1, area.width - 2, area.height - 1);
        self.prepare(buffer, body.width);
        let last = self.rows.len().saturating_sub(usize::from(body.height));
        self.top = self.top.min(last);
        target.preview_last = Some(last);
        let output = frame.buffer_mut();
        for (offset, line) in self
            .rows
            .iter()
            .skip(self.top)
            .take(usize::from(body.height))
            .enumerate()
        {
            output.set_line(body.x, body.y + offset as u16, line, body.width);
        }
        if last > 0 && body.height >= 2 {
            let track = Rect::new(body.right(), body.y, 1, body.height);
            target.scroll = pane_scrollbar(frame, track, Axis::Vertical, self.top, last);
        }
    }
}

#[derive(Default)]
struct MarkdownLines {
    lines: Vec<Line<'static>>,
    line: Vec<Span<'static>>,
    inline: Vec<Style>,
    lists: Vec<Option<u64>>,
    quotes: usize,
    heading: bool,
    code: bool,
    table_head: bool,
    table: Option<MarkdownTable>,
}

/// Measures column widths once per table. Long cells still wrap in narrow panes.
struct MarkdownTable {
    alignments: Vec<Alignment>,
    widths: Vec<usize>,
    rows: Vec<Vec<Line<'static>>>,
    row: Vec<Line<'static>>,
}

impl MarkdownTable {
    fn new(alignments: Vec<Alignment>) -> Self {
        Self {
            widths: vec![0; alignments.len()],
            alignments,
            rows: Vec::new(),
            row: Vec::new(),
        }
    }

    fn push_cell(&mut self, spans: Vec<Span<'static>>) {
        let line = Line::from(spans);
        if let Some(width) = self.widths.get_mut(self.row.len()) {
            // Avoid filling each row with padding when a single cell is very long.
            *width = (*width).max(line.width().min(24));
        }
        self.row.push(line);
    }

    fn finish(self, output: &mut MarkdownLines) {
        let divider = TERMINAL_STYLE.fg(MUTED);
        for row in self.rows {
            output.write("│ ", divider);
            for ((cell, width), alignment) in
                row.into_iter().zip(&self.widths).zip(&self.alignments)
            {
                let spaces = width.saturating_sub(cell.width());
                let left = match alignment {
                    Alignment::Right => spaces,
                    Alignment::Center => spaces / 2,
                    _ => 0,
                };
                output.write(&" ".repeat(left), divider);
                output.line.extend(cell.spans);
                output.write(&" ".repeat(spaces - left), divider);
                output.write(" │ ", divider);
            }
            output.line_break();
        }
        output.block_break();
    }
}

impl MarkdownLines {
    fn parse(text: &str) -> Vec<Line<'static>> {
        let options =
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
        let mut output = Self::default();
        for event in Parser::new_ext(text, options) {
            match event {
                Event::Start(tag) => output.start(tag),
                Event::End(tag) => output.end(tag),
                Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                    output.multiline(&text, output.style());
                }
                Event::Code(text) => output.write(&text, output.style().fg(CODE)),
                Event::SoftBreak => output.write(" ", output.style()),
                Event::HardBreak => output.line_break(),
                Event::Rule => {
                    output.write("────────────", TERMINAL_STYLE.fg(MUTED));
                    output.block_break();
                }
                Event::TaskListMarker(checked) => {
                    output.write(
                        if checked { "[x] " } else { "[ ] " },
                        TERMINAL_STYLE.fg(HEADING),
                    );
                }
                _ => {}
            }
        }
        if !output.line.is_empty() {
            output.line_break();
        }
        while output
            .lines
            .last()
            .is_some_and(|line| line.spans.is_empty())
        {
            output.lines.pop();
        }
        output.lines
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { .. } => self.heading = true,
            Tag::BlockQuote(_) => self.quotes += 1,
            Tag::CodeBlock(_) => self.code = true,
            Tag::Table(alignments) => {
                if !self.line.is_empty() {
                    self.line_break();
                }
                self.table = Some(MarkdownTable::new(alignments));
            }
            Tag::List(first) => {
                if !self.line.is_empty() {
                    self.line_break();
                }
                self.lists.push(first);
            }
            Tag::Item => {
                if let Some(number) = self.lists.last_mut().and_then(Option::as_mut) {
                    let marker = format!("{number}. ");
                    *number = number.saturating_add(1);
                    self.write(&marker, TERMINAL_STYLE.fg(MUTED));
                } else {
                    self.write("• ", TERMINAL_STYLE.fg(MUTED));
                }
            }
            Tag::TableHead => self.table_head = true,
            Tag::Strong => self.push_style(Style::new().add_modifier(Modifier::BOLD)),
            Tag::Emphasis => self.push_style(Style::new().add_modifier(Modifier::ITALIC)),
            Tag::Strikethrough => self.push_style(Style::new().add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { .. } => {
                self.push_style(Style::new().fg(LINK).add_modifier(Modifier::UNDERLINED))
            }
            Tag::Image { .. } => {
                self.push_style(Style::new().fg(MUTED).add_modifier(Modifier::ITALIC))
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong
            | TagEnd::Emphasis
            | TagEnd::Strikethrough
            | TagEnd::Link
            | TagEnd::Image => {
                self.inline.pop();
            }
            TagEnd::Heading(_) => {
                self.heading = false;
                self.block_break();
            }
            TagEnd::Paragraph if self.lists.is_empty() => self.block_break(),
            TagEnd::Paragraph | TagEnd::Item if !self.line.is_empty() => self.line_break(),
            TagEnd::BlockQuote(_) => {
                self.quotes -= 1;
                self.block_break();
            }
            TagEnd::CodeBlock => {
                self.code = false;
                self.block_break();
            }
            TagEnd::HtmlBlock => self.block_break(),
            TagEnd::TableCell => {
                if let Some(table) = &mut self.table {
                    table.push_cell(std::mem::take(&mut self.line));
                }
            }
            TagEnd::List(_) => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.block_break();
                }
            }
            TagEnd::TableHead | TagEnd::TableRow => {
                self.table_head = false;
                if let Some(table) = &mut self.table {
                    table.rows.push(std::mem::take(&mut table.row));
                }
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    table.finish(self);
                }
            }
            _ => {}
        }
    }

    fn style(&self) -> Style {
        let base = if self.heading {
            TERMINAL_STYLE.fg(HEADING).add_modifier(Modifier::BOLD)
        } else if self.table_head {
            TERMINAL_STYLE.add_modifier(Modifier::BOLD)
        } else if self.code {
            TERMINAL_STYLE.fg(CODE)
        } else {
            TERMINAL_STYLE
        };
        self.inline.last().map_or(base, |style| base.patch(*style))
    }

    fn push_style(&mut self, style: Style) {
        self.inline
            .push(self.inline.last().copied().unwrap_or_default().patch(style));
    }

    fn multiline(&mut self, text: &str, style: Style) {
        for line in text.split_inclusive('\n') {
            if let Some(line) = line.strip_suffix('\n') {
                self.write(line, style);
                self.line_break();
            } else {
                self.write(line, style);
            }
        }
    }

    fn write(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        if self.line.is_empty() && self.table.is_none() {
            let indent = self.lists.len().saturating_sub(1).min(6) * 2 + usize::from(self.code) * 2;
            if self.quotes > 0 || indent > 0 {
                let prefix = format!("{}{}", "│ ".repeat(self.quotes.min(6)), " ".repeat(indent));
                append(&mut self.line, &prefix, TERMINAL_STYLE.fg(MUTED));
            }
        }
        // Markdown entities and raw source can both contain terminal controls.
        if text.chars().any(char::is_control) {
            let mut safe = String::with_capacity(text.len());
            for character in text.chars() {
                match character {
                    '\t' => safe.push_str("    "),
                    '\r' => {}
                    character if character.is_control() => safe.push('�'),
                    character => safe.push(character),
                }
            }
            append(&mut self.line, &safe, style);
        } else {
            append(&mut self.line, text, style);
        }
    }

    fn line_break(&mut self) {
        self.lines.push(Line::from(std::mem::take(&mut self.line)));
    }

    fn block_break(&mut self) {
        if !self.line.is_empty() {
            self.line_break();
        }
        if self.lines.last().is_some_and(|line| !line.spans.is_empty()) {
            self.lines.push(Line::default());
        }
    }
}

fn append(spans: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if let Some(span) = spans.last_mut().filter(|span| span.style == style) {
        span.content.to_mut().push_str(text);
    } else if !text.is_empty() {
        spans.push(Span::styled(text.to_owned(), style));
    }
}

/// Wraps at word boundaries where possible and splits oversized words by grapheme.
fn wrap_line(line: &Line<'static>, width: usize, rows: &mut Vec<Line<'static>>) {
    if line
        .spans
        .iter()
        .map(|span| display_width(&span.content))
        .sum::<usize>()
        <= width
    {
        rows.push(line.clone());
        return;
    }
    let mut column = 0;
    let mut current = Vec::new();
    for span in &line.spans {
        for word in span.content.split_word_bounds() {
            let cells = display_width(word);
            if column + cells <= width {
                append(&mut current, word, span.style);
                column += cells;
                continue;
            }
            if cells <= width && column > 0 && !word.trim().is_empty() {
                rows.push(Line::from(std::mem::take(&mut current)));
                append(&mut current, word, span.style);
                column = cells;
                continue;
            }
            for grapheme in word.graphemes(true) {
                let cells = display_width(grapheme);
                if column + cells > width {
                    rows.push(Line::from(std::mem::take(&mut current)));
                    column = 0;
                    if grapheme == " " {
                        continue;
                    }
                }
                append(&mut current, grapheme, span.style);
                column += cells;
            }
        }
    }
    if !current.is_empty() {
        rows.push(Line::from(current));
    }
}
