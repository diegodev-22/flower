//! Renders repository status, commit input, and source control dialogs.
//!
//! Changes and commit history share the panel's scrollable list. The renderer
//! distinguishes rows that can stage a file, expand a commit, or open a
//! comparison so input can dispatch the action represented by the cell.

use ratatui::{
    layout::{Constraint, Layout, Margin, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use crate::{
    app::{
        App, BRANCH_MENU_ACTIONS, BranchTarget, Focus, GITHUB_CLI_INSTALL, GitAction, GitDialog,
        GithubSetupAction, HISTORY_GRAPH_COLUMNS, HistoryRow, Overlay, Repository, SourceControl,
        github_login_command,
    },
    editor::text::{clip_line, display_width},
    i18n::{Language, Message},
    settings::{BorderColor, ExplorerSide, shortcuts::Shortcuts},
};

use super::{
    Axis, Screen, UiFrame, buttons, buttons_in_row, dialog, dialogs::field, label,
    menus::context_menu, pane, pane_scrollbar, popup, popup_content, row, style, text::wrap_line,
    toolbar_icons,
};

pub(super) fn draw(frame: &mut UiFrame<'_, '_>, app: &mut App, screen: &mut Screen) {
    let palette = frame.palette;
    let base = palette.canvas();
    let area = screen.git_panel;
    if area.is_empty() {
        return;
    }
    let border_color = app.settings.preferences.border_color;
    let language = app.language();
    let focused = app.focus == Focus::Git && matches!(app.overlay, Overlay::None);
    let border = palette.workbench_border(app.settings.preferences.border_color, focused);
    let git = &mut app.git;
    let title = language.text("git-menu");
    let title = if display_width(&title) + 4 <= usize::from(area.width) {
        title.as_ref()
    } else {
        "Git"
    };
    let title = format!(" {title} ");
    let block = pane(&title, border, base);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    let pointer = app.pointer.filter(|_| matches!(app.overlay, Overlay::None));
    let expand_icon = if app.settings.preferences.hide_explorer || app.search.open {
        ""
    } else if git.expanded {
        "↘"
    } else {
        "↗"
    };
    let hint = toolbar_icons(
        frame,
        row(inner, 0),
        pointer,
        &[
            (GitAction::Toggle, "×"),
            (GitAction::Expand, expand_icon),
            (GitAction::Refresh, "↻"),
        ],
        &mut screen.git_buttons,
    );
    if inner.height >= 3
        && let Some(repo) = &git.repo
    {
        draw_branch(
            frame,
            row(inner, inner.height - 1),
            repo,
            language,
            border_color,
            pointer,
            screen,
        );
    }
    let draw_hint = |frame: &mut UiFrame<'_, '_>, targets: &[(GitAction, Rect)]| {
        if let Some(point) = pointer
            && let Some((action, _)) = targets.iter().find(|(_, area)| area.contains(point))
        {
            label(
                frame,
                hint,
                &language.text(action.label()),
                base.fg(palette.muted),
            );
        }
    };
    let line = row(inner, 1);
    if line.is_empty() {
        draw_hint(frame, &screen.git_buttons);
        return;
    }
    let Some(repo) = git.repo.as_ref() else {
        let text = if git.needs_poll() {
            language.text("git-working")
        } else {
            git.notice.as_ref().map_or_else(
                || language.text("git-no-repository"),
                |notice| notice.render(language),
            )
        };
        label(frame, line, &format!(" {text}"), base.fg(palette.muted));
        if inner.height >= 3 && !git.needs_poll() && git.notice.is_none() {
            let init = language.text("git-init");
            buttons_in_row(
                frame,
                row(inner, 2),
                [(GitAction::Init, init)],
                &mut screen.git_buttons,
            );
        }
        draw_hint(frame, &screen.git_buttons);
        return;
    };
    let commit = language.text("git-commit");
    let full_width = display_width(&commit) as u16 + 2;
    let (width, commit) = if full_width <= line.width / 2 {
        (full_width, format!(" {commit} "))
    } else {
        let width = (line.width / 2).min(3);
        (
            width,
            format!("{:^width$}", "✓", width = usize::from(width)),
        )
    };
    let [input, _, button] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(u16::from(line.width >= 10)),
        Constraint::Length(width),
    ])
    .areas(line);
    let editing = focused && git.editing_message;
    screen.git_input = input;
    if !editing && git.message.as_str().is_empty() {
        label(
            frame,
            input,
            &language.text("git-message"),
            style(palette.muted, palette.bar),
        );
    } else {
        field(frame, input, &git.message, &mut git.message_left, editing);
    }
    label(
        frame,
        button,
        &commit,
        action_style(
            palette.border_button(palette.border(border_color)),
            button,
            pointer,
        ),
    );
    screen.git_buttons.push((GitAction::Commit, button));
    draw_hint(frame, &screen.git_buttons);
    if inner.height < 4 {
        return;
    }
    let notice = if git.busy() {
        Some(language.text("git-working"))
    } else {
        git.notice.as_ref().map(|notice| notice.render(language))
    };
    let list_top = if inner.height >= 9 { 3 } else { 2 };
    let notice_height = u16::from(notice.is_some() && inner.height > list_top + 1);
    let height = inner.height.saturating_sub(list_top + notice_height + 1);
    screen.git_list = Rect::new(inner.x, inner.y + list_top, inner.width, height);
    if let Some(notice) = notice.filter(|_| notice_height != 0) {
        let row = row(inner, inner.height - 2);
        label(frame, row, &notice, base.fg(palette.muted));
        screen.git_buttons.push((GitAction::Output, row));
    }
    let last = git.list_len().saturating_sub(usize::from(height));
    git.top = git.top.min(last);
    if last > 0 && height >= 2 && inner.width >= 2 {
        screen.git_list.width -= 1;
        let track = Rect::new(screen.git_list.right(), screen.git_list.y, 1, height);
        screen.git_scroll = pane_scrollbar(frame, track, Axis::Vertical, git.top, last);
    }
    draw_entries(frame, repo, language, git, border_color, screen);
}

/// Shows commit metadata beside the pointer without changing the row's click target.
pub(super) fn draw_commit_tooltip(
    frame: &mut UiFrame<'_, '_>,
    app: &App,
    screen: &mut Screen,
    border: Color,
) {
    let palette = frame.palette;
    let Some((index, point)) = app.hovered_git_commit(screen) else {
        return;
    };
    let Some(commit) = app
        .git
        .repo
        .as_ref()
        .and_then(|repo| repo.history.rows.get(index))
        .and_then(|row| row.commit.as_ref())
    else {
        return;
    };
    if !app.git.hover.is_visible(&commit.hash) {
        return;
    }
    let bounds = frame.area();
    if bounds.height < 3 {
        return;
    }
    let language = app.language();
    let short_hash = commit.hash.get(..12).unwrap_or(&commit.hash);
    let title = format!("{} · {short_hash}", language.text("git-commit-details"));
    let details = app.git.hover.details(&commit.hash);
    let message = details
        .flatten()
        .map_or(commit.summary.as_str(), |details| &details.message);
    let muted = style(palette.muted, palette.pane);
    let text = |value: &str| clip_line(value, 0, display_width(value));
    let metadata = format!("{} · {}", commit.author, commit.author_date);
    let header = Line::from(Span::styled(text(&metadata), muted));
    let body: Vec<_> = message
        .lines()
        .map(|line| Line::from(Span::styled(text(line), style(palette.text, palette.pane))))
        .collect();
    let footer = match details {
        Some(Some(details)) => {
            let count = |id, count: u64| Message::new(id).with("count", count).render(language);
            Line::from(vec![
                Span::styled(
                    count("git-commit-files-changed", details.files as u64),
                    muted,
                ),
                Span::styled(", ", muted),
                Span::styled(
                    count("git-commit-insertions", details.insertions),
                    style(palette.added, palette.pane),
                ),
                Span::styled(", ", muted),
                Span::styled(
                    count("git-commit-deletions", details.deletions),
                    style(palette.removed, palette.pane),
                ),
            ])
        }
        Some(None) => Line::from(Span::styled(
            language.text("git-commit-stats-unavailable"),
            muted,
        )),
        None => Line::from(Span::styled(
            language.text("git-commit-stats-loading"),
            muted,
        )),
    };
    let content_width = body.iter().map(Line::width).fold(
        header
            .width()
            .max(footer.width())
            .max(display_width(&title)),
        usize::max,
    );
    let width = (content_width + 6).min(82) as u16;
    let Some((x, width)) =
        commit_tooltip_columns(bounds, point, width, app.settings.preferences.explorer_side)
    else {
        return;
    };
    let mut area = Rect::new(x, bounds.y, width, bounds.height);
    let content = popup_content(area.inner(Margin::new(1, 1)));
    let columns = usize::from(content.width);
    let mut rows = Vec::new();
    wrap_line(&header, columns, &mut rows);
    let header_rows = rows.len();
    for line in &body {
        wrap_line(line, columns, &mut rows);
    }
    let footer_start = rows.len();
    rows.push(Line::default());
    wrap_line(&footer, columns, &mut rows);
    let visible = rows.len().min(usize::from(content.height));
    area.height = visible as u16 + 2;
    area.y = point
        .y
        .saturating_sub(1)
        .clamp(bounds.top(), bounds.bottom() - area.height);
    let last = rows.len() - visible;
    screen.git_tooltip_last = last;
    screen.git_tooltip_area = area;
    let title = if last > 0 {
        format!("↕ {title}")
    } else {
        title
    };
    let inner = popup_content(popup(frame, area, &title, border));
    let top = app.git.hover.top(&commit.hash).min(last);
    // Keep author and statistics in view whenever there's room for both and
    // at least one message row. On tiny terminals, scroll the entire tooltip.
    let fixed_rows = header_rows + rows.len() - footer_start;
    let scroll = if fixed_rows < visible {
        header_rows..footer_start
    } else {
        0..rows.len()
    };
    let displayed = rows[..scroll.start]
        .iter()
        .chain(&rows[scroll.start + top..scroll.end - (last - top)])
        .chain(&rows[scroll.end..]);
    for (offset, line) in displayed.enumerate() {
        frame
            .buffer_mut()
            .set_line(inner.x, inner.y + offset as u16, line, inner.width);
    }
}

/// Opens toward the editor when possible, flipping or clipping within the terminal.
fn commit_tooltip_columns(
    bounds: Rect,
    point: Position,
    desired_width: u16,
    sidebar: ExplorerSide,
) -> Option<(u16, u16)> {
    if !bounds.contains(point) {
        return None;
    }
    let left = point.x - bounds.left();
    let right = bounds.right() - point.x - 1;
    let prefer_right = sidebar == ExplorerSide::Left;
    let (preferred, opposite) = if prefer_right {
        (right, left)
    } else {
        (left, right)
    };
    let use_preferred = preferred >= desired_width || preferred >= opposite;
    let show_right = if use_preferred {
        prefer_right
    } else {
        !prefer_right
    };
    let (x, width) = if show_right {
        (point.x + 1, desired_width.min(right))
    } else {
        let width = desired_width.min(left);
        (point.x - width, width)
    };
    (width >= 4).then_some((x, width))
}

fn draw_branch(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    repo: &Repository,
    language: Language,
    border_color: BorderColor,
    pointer: Option<Position>,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let detached = language.text("git-detached");
    let branch = repo.branch.as_deref().unwrap_or(detached.as_ref());
    let branch_width = display_width(branch);
    let actions = if repo.upstream {
        [
            repo.history
                .has_pending_push()
                .then(|| (GitAction::Push, language.text("git-push-short"), "↑")),
            Some((GitAction::Sync, language.text("git-sync-short"), "↔")),
        ]
    } else {
        [
            repo.branch
                .as_ref()
                .map(|_| (GitAction::Publish, language.text("git-publish-short"), "↑")),
            None,
        ]
    };
    // Keep a meaningful part of the branch name before allocating space to
    // action labels. Compact buttons keep the same click targets and semantics.
    let count = actions.iter().flatten().count();
    let available = usize::from(area.width);
    let label_space = available.saturating_sub((branch_width + 5).clamp(8, 16));
    let full_actions = actions
        .iter()
        .flatten()
        .map(|(_, title, _)| display_width(title) + 3)
        .sum::<usize>();
    let icon_width = if available.saturating_sub(7) >= count * 4 {
        3
    } else {
        1
    };
    let mut branch_area = area;
    for (action, title, icon) in actions.into_iter().flatten() {
        let (text, width) = if full_actions <= label_space {
            (format!(" {title} "), display_width(&title) as u16 + 2)
        } else {
            (format!("{icon:^icon_width$}"), icon_width as u16)
        };
        if branch_area.width < width + 1 + 7 {
            continue;
        }
        branch_area.width -= width + 1;
        let button = Rect::new(branch_area.right() + 1, area.y, width, 1);
        let button_style = if matches!(action, GitAction::Push | GitAction::Publish) {
            action_style(
                palette.border_button(palette.border(border_color)),
                button,
                pointer,
            )
        } else {
            palette.toolbar_button(pointer.is_some_and(|point| button.contains(point)))
        };
        label(frame, button, &text, button_style);
        screen.git_buttons.push((action, button));
    }
    let columns = usize::from(branch_area.width.saturating_sub(5));
    let title = if columns == 0 {
        format!("┬ {branch}")
    } else if branch_width > columns {
        // Preserve the distinguishing end of names such as feature/linux-support.
        let tail = clip_line(branch, branch_width - columns + 1, columns - 1);
        format!(" ┬ …{tail} ▾")
    } else {
        format!(" ┬ {branch} ▾")
    };
    label(
        frame,
        branch_area,
        &title,
        palette
            .toolbar_button(pointer.is_some_and(|point| branch_area.contains(point)))
            .add_modifier(Modifier::BOLD),
    );
    screen
        .git_buttons
        .push((GitAction::SwitchBranch, branch_area));
}

/// Highlights primary actions without replacing the chosen accent color.
fn action_style(style: Style, area: Rect, pointer: Option<Position>) -> Style {
    if pointer.is_some_and(|point| area.contains(point)) {
        style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        style
    }
}

fn draw_entries(
    frame: &mut UiFrame<'_, '_>,
    repo: &Repository,
    language: Language,
    git: &SourceControl,
    border_color: BorderColor,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let base = palette.canvas();
    let list = screen.git_list;
    let history = repo.history_row();
    let graph_limit = (list.width / 4).clamp(1, HISTORY_GRAPH_COLUMNS);
    // The gutter ends on a lane column, leaving room for complete corners.
    let graph_limit = graph_limit - (graph_limit + 1) % 2;
    let graph_width = repo.history.graph_width.min(graph_limit);
    let top = git.top;
    let (start, skip) = git.history_start(top.saturating_sub(history + 1));
    let mut history_rows = repo
        .history
        .rows
        .iter()
        .enumerate()
        .skip(start)
        .flat_map(|(index, row)| {
            let children = row
                .commit
                .as_ref()
                .and_then(|commit| git.commit_files(&commit.hash));
            std::iter::once((index, None)).chain(
                (0..children.map_or(0, |files| files.len().max(1)))
                    .map(move |file| (index, Some(file))),
            )
        })
        .skip(skip);
    for line in 0..list.height {
        let index = top + usize::from(line);
        let area = row(list, line);
        if index == 0 || index == history {
            let title = language.text(if index == 0 {
                "git-changes"
            } else {
                "git-history"
            });
            label(
                frame,
                area,
                &format!(" {title}"),
                base.add_modifier(Modifier::BOLD),
            );
        } else if index < history {
            let file_index = index - 1;
            let Some(file) = repo.files.get(file_index) else {
                if file_index == 0 {
                    draw_empty(frame, area, language, "git-no-changes");
                }
                continue;
            };
            let area = area.inner(Margin::new(1, 0));
            let (width, stage_label, unstage_label) = if area.width >= 12 {
                (3, " + ", " − ")
            } else {
                (1, "+", "−")
            };
            let [target, stage, unstage] = Layout::horizontal([
                Constraint::Min(0),
                Constraint::Length(width * u16::from(file.worktree != ' ')),
                Constraint::Length(width * u16::from(file.staged())),
            ])
            .areas(area);
            let path = file.path.to_string_lossy();
            let width = usize::from(target.width.saturating_sub(4));
            let path_width = display_width(&path);
            let name = if path_width > width && width > 0 {
                format!("…{}", clip_line(&path, path_width - width + 1, width - 1))
            } else {
                path.into_owned()
            };
            let status = if file.index == '?' && file.worktree == '?' {
                "U".to_owned()
            } else {
                format!("{}{}", file.index, file.worktree)
            };
            label(frame, target, &format!("{status} {name}"), base);
            label(frame, stage, stage_label, style(palette.text, palette.bar));
            label(
                frame,
                unstage,
                unstage_label,
                style(palette.text, palette.bar),
            );
            screen.git_buttons.extend([
                (GitAction::Diff(file_index), target),
                (GitAction::Stage(file_index), stage),
                (GitAction::Unstage(file_index), unstage),
            ]);
        } else {
            if let Some((history_index, child)) = history_rows.next() {
                let row = &repo.history.rows[history_index];
                let text_area = area.inner(Margin::new(1, 0));
                if let Some(file_index) = child {
                    let Some(files) = row
                        .commit
                        .as_ref()
                        .and_then(|commit| git.commit_files(&commit.hash))
                    else {
                        continue;
                    };
                    let width = graph_width.min(text_area.width.saturating_sub(2));
                    let inset = (width + u16::from(width != 0) + 2).min(text_area.width);
                    let target =
                        Rect::new(text_area.x + inset, text_area.y, text_area.width - inset, 1);
                    if let Some(file) = files.get(file_index) {
                        draw_commit_file(frame, target, file);
                        screen.git_buttons.push((
                            GitAction::CompareCommitFile(history_index, file_index),
                            area,
                        ));
                    } else {
                        draw_empty(frame, target, language, "git-no-commit-files");
                    }
                    continue;
                }
                let pending_color = row
                    .commit
                    .as_ref()
                    .filter(|commit| commit.pending_push)
                    .map(|_| palette.border(border_color));
                let title_area = draw_graph(frame, text_area, row, graph_width, pending_color);
                if let Some(commit) = &row.commit {
                    draw_commit_summary(
                        frame,
                        title_area,
                        &commit.summary,
                        &commit.author,
                        pending_color,
                    );
                    screen
                        .git_buttons
                        .push((GitAction::ShowCommit(history_index), area));
                }
            } else if index == history + 1 {
                draw_empty(frame, area, language, "git-no-commits");
            }
        }
    }
}

fn draw_commit_file(frame: &mut UiFrame<'_, '_>, area: Rect, file: &crate::app::CommitFile) {
    let palette = frame.palette;
    let base = palette.canvas();
    let color = match file.status {
        'A' => palette.added,
        'D' => palette.removed,
        _ => palette.warning,
    };
    label(frame, area, &file.status.to_string(), base.fg(color));
    let inset = area.width.min(2);
    let target = Rect::new(area.x + inset, area.y, area.width - inset, 1);
    let path = file.path.to_string_lossy();
    let width = usize::from(target.width);
    let path_width = display_width(&path);
    let name = if path_width > width && width > 0 {
        format!("…{}", clip_line(&path, path_width - width + 1, width - 1))
    } else {
        path.into_owned()
    };
    label(frame, target, &name, base);
}

/// Renders Git's ASCII graph in a bounded gutter and returns the space for text.
fn draw_graph(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    row: &HistoryRow,
    width: u16,
    pending_color: Option<Color>,
) -> Rect {
    let palette = frame.palette;
    let base = palette.canvas();
    let width = width.min(area.width.saturating_sub(2));
    let visible = usize::from(width);
    let graph = row.graph.as_bytes();
    let node = if row.commit.as_ref().is_some_and(|commit| commit.merge) {
        "◉"
    } else {
        "●"
    };
    let join = row.join.filter(|&end| end < visible);
    let fork = row.fork.filter(|&end| end < visible);
    let hidden_node = graph
        .get(visible..)
        .is_some_and(|tail| tail.contains(&b'*'));
    for column in 0..visible {
        let line = graph.get(column).copied().unwrap_or(b' ');
        let (symbol, lane) = match (join == Some(column), fork == Some(column)) {
            (true, true) => ("┤", column / 2),
            (true, false) => ("╯", column / 2),
            (false, true) => ("╮", column / 2),
            _ if join == Some(column + 1) || fork == Some(column + 1) => ("─", column.div_ceil(2)),
            _ if line == b'*' => (node, column / 2),
            _ if column + 1 == visible && hidden_node => (node, column / 2),
            _ => (
                graph_symbol(graph, column, line, visible),
                graph_lane(column, line),
            ),
        };
        let is_commit_node = line == b'*' || (column + 1 == visible && hidden_node);
        let color = pending_color
            .filter(|_| is_commit_node)
            .unwrap_or_else(|| palette.branch(row.lane_colors[lane]));
        frame.buffer_mut()[(area.x + column as u16, area.y)]
            .set_symbol(symbol)
            .set_style(base.fg(color));
    }
    let offset = width + u16::from(width != 0);
    Rect::new(area.x + offset, area.y, area.width - offset, area.height)
}

/// Assigns a diagonal to the lane it continues toward on the next graph row.
fn graph_lane(column: usize, line: u8) -> usize {
    if line == b'\\' {
        column.div_ceil(2)
    } else {
        column / 2
    }
}

/// Connects an isolated Git diagonal to the neighboring lane with box drawing.
///
/// Dense crossings keep Git's diagonal strokes so unrelated lanes stay separate.
fn graph_symbol(graph: &[u8], column: usize, line: u8, visible: usize) -> &'static str {
    let turn_at = |middle: usize| {
        middle > 0
            && middle + 1 < visible
            && graph.get(middle - 1) == Some(&b'|')
            && matches!(graph.get(middle), Some(b'/' | b'\\'))
            && matches!(graph.get(middle + 1), None | Some(b' '))
    };
    match line {
        b'|' if turn_at(column + 1) => "├",
        b'|' => "│",
        b'/' | b'\\' if turn_at(column) => "─",
        b' ' if column > 0 && turn_at(column - 1) => match graph[column - 1] {
            b'/' => "╯",
            _ => "╮",
        },
        b'/' => "╱",
        b'\\' => "╲",
        b'-' | b'_' => "─",
        b'.' => "·",
        _ => " ",
    }
}

/// Gives the subject priority and adds muted author text only in spare cells.
fn draw_commit_summary(
    frame: &mut UiFrame<'_, '_>,
    area: Rect,
    summary: &str,
    author: &str,
    pending_color: Option<Color>,
) {
    let palette = frame.palette;
    let base = palette.canvas();
    let title = truncate_end(summary, area.width);
    label(
        frame,
        area,
        &title,
        pending_color.map_or(base, |color| base.fg(color)),
    );
    let offset = display_width(summary) + 1;
    if author.is_empty() || offset + 4 > usize::from(area.width) {
        return;
    }
    let offset = offset as u16;
    let width = area.width - offset;
    label(
        frame,
        Rect::new(area.x + offset, area.y, width, 1),
        &truncate_end(author, width),
        base.fg(palette.git_author),
    );
}

fn draw_empty(frame: &mut UiFrame<'_, '_>, area: Rect, language: Language, message: &'static str) {
    let palette = frame.palette;
    let text = truncate_end(&format!(" {}", language.text(message)), area.width);
    label(frame, area, &text, palette.canvas().fg(palette.muted));
}

/// Adds an ellipsis within the available terminal cells without splitting graphemes.
pub(super) fn truncate_end(text: &str, width: u16) -> String {
    let width = usize::from(width);
    if display_width(text) <= width {
        return clip_line(text, 0, width);
    }
    let ellipsis = &"..."[..width.min(3)];
    let prefix = clip_line(text, 0, width - ellipsis.len());
    format!("{}{ellipsis}", prefix.trim_end())
}

pub(super) fn draw_dialog(
    frame: &mut UiFrame<'_, '_>,
    git: &mut GitDialog,
    language: Language,
    border: Color,
    shortcuts: &Shortcuts,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let (title, height) = match git {
        GitDialog::GithubSetup { feedback } => {
            draw_github_setup(
                frame,
                feedback.as_ref(),
                language,
                border,
                shortcuts,
                screen,
            );
            return;
        }
        GitDialog::BranchMenu {
            target,
            anchor,
            selected,
        } => {
            let labels = BRANCH_MENU_ACTIONS.map(|action| language.text(action.label()));
            context_menu(
                frame,
                &target.name,
                &labels,
                *anchor,
                *selected,
                border,
                &mut screen.git_choices,
            );
            return;
        }
        GitDialog::ConfirmDeleteBranch(target) => {
            draw_delete_branch(frame, target, language, border, screen);
            return;
        }
        GitDialog::Branch { rename, .. } => (
            if rename.is_some() {
                GitAction::RenameBranch
            } else {
                GitAction::CreateBranch
            }
            .label(),
            7,
        ),
        GitDialog::Choices { action, items, .. } => {
            (action.label(), (items.len() + 4).min(18) as u16)
        }
        GitDialog::Output { title, .. } => (*title, frame.area().height.saturating_sub(2).min(28)),
    };
    let inner = dialog(frame, (84, height), &language.text(title), border);
    let body = Rect {
        height: inner.height.saturating_sub(1),
        ..inner
    };
    screen.git_list = body;
    match git {
        GitDialog::GithubSetup { .. }
        | GitDialog::BranchMenu { .. }
        | GitDialog::ConfirmDeleteBranch(_) => {}
        GitDialog::Branch { input, left, .. } => {
            label(
                frame,
                row(body, 0),
                &language.text("git-branch-name"),
                style(palette.text, palette.pane),
            );
            screen.git_input = row(body, 1);
            field(frame, screen.git_input, input, left, true);
        }
        GitDialog::Choices {
            items, selected, ..
        } => {
            let top = (selected.saturating_add(1)).saturating_sub(usize::from(body.height));
            for (index, name) in items
                .iter()
                .enumerate()
                .skip(top)
                .take(usize::from(body.height))
            {
                let target = row(body, (index - top) as u16);
                let color = if index == *selected {
                    palette.selected_text()
                } else {
                    style(palette.text, palette.pane)
                };
                label(frame, target, name, color);
                screen.git_choices.push((index, target));
            }
        }
        GitDialog::Output {
            text, top, left, ..
        } => {
            for (index, line) in text
                .lines()
                .skip(*top)
                .take(usize::from(body.height))
                .enumerate()
            {
                let color = if line.starts_with('+') {
                    palette.added
                } else if line.starts_with('-') {
                    palette.removed
                } else if line.starts_with("@@") {
                    palette.warning
                } else {
                    palette.text
                };
                let target = row(body, index as u16);
                label(
                    frame,
                    target,
                    &clip_line(line, *left, usize::from(target.width)),
                    style(color, palette.pane),
                );
            }
        }
    }
    let accept = if matches!(
        git,
        GitDialog::Branch {
            rename: Some(_),
            ..
        }
    ) {
        "git-rename-branch"
    } else {
        "button-apply"
    };
    buttons(
        frame,
        row(inner, inner.height.saturating_sub(1)),
        &language.text(accept),
        &language.text("button-cancel"),
        border,
        screen,
    );
}

/// Fits the confirmation text above the buttons without hiding a deletion target.
fn draw_delete_branch(
    frame: &mut UiFrame<'_, '_>,
    target: &BranchTarget,
    language: Language,
    border: Color,
    screen: &mut Screen,
) {
    let width = frame.area().width.min(84);
    let columns = usize::from(width.saturating_sub(2)).max(1);
    let question = Message::new("git-delete-branch-question").with("branch", target.name.clone());
    let scope = match &target.remote {
        Some(remote) => Message::new("git-delete-branch-remote")
            .with("remote", remote.name.clone())
            .with(
                "branch",
                remote
                    .reference
                    .trim_start_matches("refs/heads/")
                    .to_owned(),
            ),
        None => Message::new("git-delete-branch-local"),
    };
    let mut text = Vec::new();
    for message in [question, scope] {
        wrap_line(
            &Line::from(message.render(language).into_owned()),
            columns,
            &mut text,
        );
    }
    let required = text.len();
    let height = required
        .saturating_add(4)
        .min(usize::from(frame.area().height)) as u16;
    let title = language.text(GitAction::DeleteBranch.label());
    let inner = dialog(frame, (width, height), &title, border);
    let body = Rect {
        height: inner.height.saturating_sub(1),
        ..inner
    };
    let palette = frame.palette;
    frame.render_widget(
        Paragraph::new(text).style(style(palette.warning, palette.pane)),
        body,
    );
    let controls = row(inner, inner.height.saturating_sub(1));
    let cancel = language.text("button-cancel");
    if usize::from(body.height) >= required {
        buttons(frame, controls, &title, &cancel, border, screen);
    } else {
        screen.cancel = controls;
        label(frame, controls, &cancel, style(palette.text, palette.bar));
    }
}

/// Shows the ordered installation and sign-in steps with individual copy targets.
fn draw_github_setup(
    frame: &mut UiFrame<'_, '_>,
    feedback: Option<&Message>,
    language: Language,
    border: Color,
    shortcuts: &Shortcuts,
    screen: &mut Screen,
) {
    let palette = frame.palette;
    let (install, paste_install, copy_install, paste_sign_in) = if cfg!(windows) {
        (
            "github-cli-install-command",
            "github-cli-paste-install",
            "github-cli-copy-install",
            "github-cli-paste-sign-in",
        )
    } else {
        (
            "github-cli-install-link",
            "github-cli-open-guide",
            "github-cli-copy-link",
            "github-cli-run-sign-in",
        )
    };
    let inner = popup_content(dialog(
        frame,
        (82, 18),
        &language.text("github-cli-setup"),
        border,
    ));
    let actions = [
        (
            GithubSetupAction::CopyInstall,
            format!(
                " {} [{}] ",
                language.text(copy_install),
                shortcuts.display("shortcut-github-copy-install")
            ),
        ),
        (
            GithubSetupAction::CopySignIn,
            format!(
                " {} [{}] ",
                language.text("github-cli-copy-sign-in"),
                shortcuts.display("github-cli-copy-sign-in")
            ),
        ),
        (
            GithubSetupAction::Close,
            format!(
                " {} [{}] ",
                language.text("button-close"),
                shortcuts.display("shortcut-cancel")
            ),
        ),
    ];
    let [install_width, sign_in_width, close_width] = actions
        .each_ref()
        .map(|(_, title)| display_width(title) as u16);
    let inline = install_width + sign_in_width + close_width + 2 <= inner.width;
    let actions_start = inner.height.saturating_sub(if inline { 1 } else { 3 });
    let areas = if inline {
        let [install, _, sign_in, _, close, _] = Layout::horizontal([
            Constraint::Length(install_width),
            Constraint::Length(1),
            Constraint::Length(sign_in_width),
            Constraint::Length(1),
            Constraint::Length(close_width),
            Constraint::Min(0),
        ])
        .areas(row(inner, actions_start));
        [install, sign_in, close]
    } else {
        [0, 1, 2].map(|index| row(inner, actions_start + index))
    };
    for (action, area) in actions.into_iter().zip(areas) {
        buttons_in_row(frame, area, [action], &mut screen.github_setup_buttons);
    }

    let body = Rect {
        height: actions_start.saturating_sub(u16::from(feedback.is_some())),
        ..inner
    };
    let command_style = style(palette.text, palette.bar);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(language.text("github-cli-missing")),
            Line::default(),
            Line::from(language.text(install)),
            Line::styled(GITHUB_CLI_INSTALL, command_style),
            Line::from(language.text(paste_install)),
            Line::default(),
            Line::from(language.text("github-cli-sign-in-step")),
            Line::styled(github_login_command(), command_style),
            Line::from(language.text(paste_sign_in)),
            Line::from(language.text("github-cli-finish-sign-in")),
        ])
        .style(style(palette.text, palette.pane))
        .wrap(Wrap { trim: true }),
        body,
    );
    if let Some(feedback) = feedback.filter(|_| actions_start > 0) {
        label(
            frame,
            row(inner, body.height),
            &feedback.render(language),
            style(palette.text, palette.pane),
        );
    }
}
