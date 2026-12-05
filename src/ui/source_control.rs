//! Renders repository status, commit input, and source control dialogs.
//!
//! Changes and commit history share the panel's scrollable list. The renderer
//! distinguishes rows that can stage a file, expand a commit, or open a
//! comparison so input can dispatch the action represented by the cell.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier},
    text::Line,
    widgets::{Paragraph, Wrap},
};

use crate::{
    app::{
        App, Focus, GITHUB_CLI_INSTALL, GitAction, GitDialog, GithubSetupAction, HistoryRow,
        Overlay, Repository, github_login_command, reveal,
    },
    editor::text::{TextBuffer, clip_line, display_width},
    i18n::{Language, Message},
};

use super::{
    ACCENT, Axis, BAR, INK, MUTED, PANE, Screen, TERMINAL_STYLE, TEXT, WARNING, buttons,
    buttons_in_row, dialog, label, pane, pane_scrollbar, popup_content, row, style, text::TextLine,
    workbench_border,
};

pub(super) fn draw(frame: &mut Frame<'_>, app: &mut App, screen: &mut Screen) {
    let area = screen.git_panel;
    if area.is_empty() {
        return;
    }
    let language = app.language();
    let focused = app.focus == Focus::Git && matches!(app.overlay, Overlay::None);
    let border = workbench_border(app.settings.preferences.border_color, focused);
    let git = &mut app.git;
    let title = language.text("git-menu");
    let title = if display_width(&title) + 4 <= usize::from(area.width) {
        title.as_ref()
    } else {
        "Git"
    };
    let title = format!(" {title} ");
    let block = pane(&title, border, TERMINAL_STYLE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    let mut controls = row(inner, 0);
    if !screen.explorer_toggle.is_empty() && screen.explorer_toggle.y == controls.y {
        controls.width = screen.explorer_toggle.x.saturating_sub(controls.x);
    }
    draw_controls(frame, controls, git.expanded, screen);
    let line = row(inner, 1);
    if line.is_empty() {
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
        label(frame, line, &format!(" {text}"), TERMINAL_STYLE.fg(MUTED));
        if inner.height >= 3 && !git.needs_poll() && git.notice.is_none() {
            let init = language.text("git-init");
            buttons_in_row(
                frame,
                row(inner, 2),
                [(GitAction::Init, init)],
                &mut screen.git_buttons,
            );
        }
        return;
    };
    if inner.height >= 3 {
        draw_branch(frame, row(inner, inner.height - 1), repo, language, screen);
    }
    let commit = language.text("git-commit");
    let width = (display_width(&commit) as u16 + 2).min(line.width / 2);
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
            style(MUTED, BAR),
        );
    } else {
        field(frame, input, &git.message, &mut git.message_left, editing);
    }
    label(frame, button, &format!(" {commit} "), style(INK, ACCENT));
    screen.git_buttons.push((GitAction::Commit, button));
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
        label(frame, row, &notice, TERMINAL_STYLE.fg(MUTED));
        screen.git_buttons.push((GitAction::Output, row));
    }
    let last = git.list_len().saturating_sub(usize::from(height));
    git.top = git.top.min(last);
    if last > 0 && height >= 2 && inner.width >= 2 {
        screen.git_list.width -= 1;
        let track = Rect::new(screen.git_list.right(), screen.git_list.y, 1, height);
        screen.git_scroll = pane_scrollbar(frame, track, Axis::Vertical, git.top, last);
    }
    draw_entries(
        frame,
        repo,
        language,
        git.top,
        |hash| git.commit_files(hash),
        screen,
    );
}

fn draw_controls(frame: &mut Frame<'_>, area: Rect, expanded: bool, screen: &mut Screen) {
    let controls = [
        (GitAction::Toggle, "×"),
        (GitAction::Expand, if expanded { "↘" } else { "↗" }),
        (GitAction::Refresh, "↻"),
    ];
    let (button_width, gap) = if area.width >= 12 { (3, 1) } else { (1, 0) };
    let mut x = area.right();
    for (action, symbol) in controls {
        if x - area.x < button_width {
            break;
        }
        let button = Rect::new(x - button_width, area.y, button_width, 1);
        let text = if gap == 0 {
            symbol.to_owned()
        } else {
            format!(" {symbol} ")
        };
        label(frame, button, &text, style(TEXT, BAR));
        screen.git_buttons.push((action, button));
        x = button.x - gap;
    }
}

fn draw_branch(
    frame: &mut Frame<'_>,
    area: Rect,
    repo: &Repository,
    language: Language,
    screen: &mut Screen,
) {
    let (action, title) = if repo.upstream {
        (GitAction::Sync, language.text("git-sync-short"))
    } else {
        (GitAction::Publish, language.text("git-publish-short"))
    };
    let width = display_width(&title) as u16 + 2;
    let mut branch_area = area;
    if width + 8 <= area.width {
        branch_area.width -= width + 1;
        let button = Rect::new(area.right() - width, area.y, width, 1);
        label(frame, button, &format!(" {title} "), style(TEXT, BAR));
        screen.git_buttons.push((action, button));
    }
    let detached = language.text("git-detached");
    let branch = repo.branch.as_deref().unwrap_or(detached.as_ref());
    label(
        frame,
        branch_area,
        &truncate_end(&format!(" ⎇ {branch}"), branch_area.width),
        style(TEXT, BAR),
    );
    screen
        .git_buttons
        .push((GitAction::SwitchBranch, branch_area));
}

fn draw_entries<'a>(
    frame: &mut Frame<'_>,
    repo: &Repository,
    language: Language,
    top: usize,
    commit_files: impl Fn(&str) -> Option<&'a [crate::app::CommitFile]>,
    screen: &mut Screen,
) {
    let list = screen.git_list;
    let history = repo.history_row();
    let graph_limit = (list.width / 4).clamp(1, 5);
    // The gutter ends on a lane column, leaving room for complete corners.
    let graph_limit = graph_limit - (graph_limit + 1) % 2;
    let graph_width = repo
        .history
        .iter()
        .map(|row| {
            let base = row.graph.len() + usize::from(row.graph.ends_with(['/', '\\']));
            row.join
                .into_iter()
                .chain(row.fork)
                .fold(base, |width, column| width.max(column + 1))
        })
        .max()
        .unwrap_or_default()
        .min(usize::from(graph_limit)) as u16;
    let history_lane_colors = history_lane_colors(&repo.history);
    let mut history_rows = repo
        .history
        .iter()
        .enumerate()
        .flat_map(|(index, row)| {
            let children = row
                .commit
                .as_ref()
                .and_then(|commit| commit_files(&commit.hash));
            std::iter::once((index, None)).chain(
                (0..children.map_or(0, |files| files.len().max(1)))
                    .map(move |file| (index, Some(file))),
            )
        })
        .skip(top.saturating_sub(history + 1));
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
                TERMINAL_STYLE.add_modifier(Modifier::BOLD),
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
            label(frame, target, &format!("{status} {name}"), TERMINAL_STYLE);
            label(frame, stage, stage_label, style(TEXT, BAR));
            label(frame, unstage, unstage_label, style(TEXT, BAR));
            screen.git_buttons.extend([
                (GitAction::Diff(file_index), target),
                (GitAction::Stage(file_index), stage),
                (GitAction::Unstage(file_index), unstage),
            ]);
        } else {
            if let Some((history_index, child)) = history_rows.next() {
                let row = &repo.history[history_index];
                let text_area = area.inner(Margin::new(1, 0));
                if let Some(file_index) = child {
                    let Some(files) = row
                        .commit
                        .as_ref()
                        .and_then(|commit| commit_files(&commit.hash))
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
                let lane_colors = history_lane_colors
                    .get(history_index)
                    .map_or(&[][..], Vec::as_slice);
                let title_area = draw_graph(frame, text_area, row, graph_width, lane_colors);
                if let Some(commit) = &row.commit {
                    draw_commit_summary(frame, title_area, &commit.summary, &commit.author);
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

fn draw_commit_file(frame: &mut Frame<'_>, area: Rect, file: &crate::app::CommitFile) {
    let color = match file.status {
        'A' => Color::Green,
        'D' => Color::Red,
        _ => WARNING,
    };
    label(
        frame,
        area,
        &file.status.to_string(),
        TERMINAL_STYLE.fg(color),
    );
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
    label(frame, target, &name, TERMINAL_STYLE);
}

/// Gives each fork a new color and carries it along its lane until the join.
fn history_lane_colors(history: &[HistoryRow]) -> Vec<Vec<usize>> {
    let mut active_lanes = vec![0];
    let mut next_color = 1;
    let mut rows = Vec::with_capacity(history.len());

    for row in history {
        let graph = row.graph.as_bytes();
        let max_lane = graph
            .iter()
            .enumerate()
            .map(|(column, &line)| graph_lane(column, line))
            .chain(row.join.map(|column| column / 2))
            .chain(row.fork.map(|column| column / 2))
            .max()
            .unwrap_or_default();
        let mut colors = (0..=max_lane)
            .map(|lane| active_lanes.get(lane).copied().unwrap_or_default())
            .collect::<Vec<_>>();

        let fork = row.fork.map(|column| {
            let color = next_color;
            next_color += 1;
            (column / 2, color)
        });
        if let Some((lane, color)) = fork
            && row.join.is_none_or(|column| column / 2 != lane)
        {
            colors.resize(colors.len().max(lane + 1), 0);
            colors[lane] = color;
        }
        rows.push(colors);

        let join_lane = row.join.map(|column| column / 2);
        if let Some(lane) = join_lane
            && lane > 0
            && lane < active_lanes.len()
        {
            active_lanes.remove(lane);
        }
        if let Some((mut lane, color)) = fork {
            if join_lane.is_some_and(|joined| joined < lane) {
                lane -= 1;
            }
            active_lanes.resize(active_lanes.len().max(lane), 0);
            active_lanes.insert(lane, color);
        }
    }
    rows
}

/// Renders Git's ASCII graph in a bounded gutter and returns the space for text.
fn draw_graph(
    frame: &mut Frame<'_>,
    area: Rect,
    row: &HistoryRow,
    width: u16,
    lane_colors: &[usize],
) -> Rect {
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
        frame.buffer_mut()[(area.x + column as u16, area.y)]
            .set_symbol(symbol)
            .set_style(
                TERMINAL_STYLE.fg(branch_color(lane_colors.get(lane).copied().unwrap_or(lane))),
            );
    }
    let offset = width + u16::from(width != 0);
    Rect::new(area.x + offset, area.y, area.width - offset, area.height)
}

/// Produces a vivid terminal color from a branch's stable color index.
fn branch_color(index: usize) -> Color {
    if index == 0 {
        return Color::Rgb(218, 153, 95);
    }

    let hue = (index * 137 % 360) as u16;
    let rising = (207 * (hue % 60) / 60) as u8;
    let falling = 255 - rising;
    match hue / 60 {
        0 => Color::Rgb(255, 48 + rising, 48),
        1 => Color::Rgb(falling, 255, 48),
        2 => Color::Rgb(48, 255, 48 + rising),
        3 => Color::Rgb(48, falling, 255),
        4 => Color::Rgb(48 + rising, 48, 255),
        _ => Color::Rgb(255, 48, falling),
    }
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
fn draw_commit_summary(frame: &mut Frame<'_>, area: Rect, summary: &str, author: &str) {
    let title = truncate_end(summary, area.width);
    label(frame, area, &title, TERMINAL_STYLE);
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
        TERMINAL_STYLE.fg(Color::Rgb(145, 150, 159)),
    );
}

fn draw_empty(frame: &mut Frame<'_>, area: Rect, language: Language, message: &'static str) {
    let text = truncate_end(&format!(" {}", language.text(message)), area.width);
    label(frame, area, &text, TERMINAL_STYLE.fg(MUTED));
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
    frame: &mut Frame<'_>,
    git: &mut GitDialog,
    language: Language,
    border: Color,
    screen: &mut Screen,
) {
    let (title, height) = match git {
        GitDialog::GithubSetup { feedback } => {
            draw_github_setup(frame, feedback.as_ref(), language, border, screen);
            return;
        }
        GitDialog::Branch { .. } => (GitAction::CreateBranch.label(), 7),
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
        GitDialog::GithubSetup { .. } => {}
        GitDialog::Branch { input, left } => {
            label(
                frame,
                row(body, 0),
                &language.text("git-branch-name"),
                style(TEXT, PANE),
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
                    style(MUTED, BAR)
                } else {
                    style(TEXT, PANE)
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
                    Color::Green
                } else if line.starts_with('-') {
                    Color::Red
                } else if line.starts_with("@@") {
                    WARNING
                } else {
                    TEXT
                };
                let target = row(body, index as u16);
                label(
                    frame,
                    target,
                    &clip_line(line, *left, usize::from(target.width)),
                    style(color, PANE),
                );
            }
        }
    }
    buttons(
        frame,
        row(inner, inner.height.saturating_sub(1)),
        &language.text("button-apply"),
        &language.text("button-cancel"),
        screen,
    );
}

/// Shows the ordered installation and sign-in steps with individual copy targets.
fn draw_github_setup(
    frame: &mut Frame<'_>,
    feedback: Option<&Message>,
    language: Language,
    border: Color,
    screen: &mut Screen,
) {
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
            format!(" {} [1] ", language.text(copy_install)),
        ),
        (
            GithubSetupAction::CopySignIn,
            format!(" {} [2] ", language.text("github-cli-copy-sign-in")),
        ),
        (
            GithubSetupAction::Close,
            format!(" {} [Esc] ", language.text("button-close")),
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
    let command_style = style(TEXT, BAR);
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
        .style(style(TEXT, PANE))
        .wrap(Wrap { trim: true }),
        body,
    );
    if let Some(feedback) = feedback.filter(|_| actions_start > 0) {
        label(
            frame,
            row(inner, body.height),
            &feedback.render(language),
            style(TEXT, PANE),
        );
    }
}

fn field(frame: &mut Frame<'_>, area: Rect, input: &TextBuffer, left: &mut usize, focused: bool) {
    if area.is_empty() {
        return;
    }
    let (_, column) = input.position();
    *left = reveal(*left, column, usize::from(area.width));
    TextLine {
        text: input.as_str(),
        start: 0,
        line_byte_offset: 0,
        column_origin: 0,
        has_ending: false,
        selection: input.selection().as_ref(),
        syntax: &[],
        left: *left,
        base: style(TEXT, BAR),
    }
    .draw(frame, area);
    if focused {
        frame.set_cursor_position((area.x + (column - *left) as u16, area.y));
    }
}
