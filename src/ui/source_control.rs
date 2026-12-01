//! Renders repository status, commit input, and source control dialogs.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Color,
};

use crate::{
    app::{App, Focus, GitAction, GitDialog, Overlay, Repository, reveal},
    editor::text::{TextBuffer, clip_line, display_width},
    i18n::Language,
};

use super::{
    BAR, MUTED, PANE, Screen, TERMINAL_STYLE, TEXT, WARNING, buttons, buttons_in_row, dialog,
    label, pane, row, style, text::TextLine, workbench_border,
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
    let block = pane(" Git ↕ ", border, TERMINAL_STYLE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    let toolbar = [
        (GitAction::Expand, if git.expanded { " ↘ " } else { " ↗ " }),
        (GitAction::Toggle, " × "),
        (GitAction::Refresh, " ↻ "),
    ];
    let remote_action = if git.repo.as_ref().is_some_and(|repo| repo.upstream) {
        GitAction::Sync
    } else {
        GitAction::Publish
    };
    buttons_in_row(frame, row(inner, 0), toolbar, &mut screen.git_buttons);
    let footer = row(inner, inner.height - 1);
    if inner.height >= 2 {
        let branch = git.repo.as_ref().map_or_else(
            || language.text("git-no-repository"),
            |repo| {
                repo.branch
                    .as_deref()
                    .map_or_else(|| language.text("git-detached"), std::borrow::Cow::Borrowed)
            },
        );
        let divergence = git
            .repo
            .as_ref()
            .filter(|repo| repo.upstream)
            .map_or_else(String::new, |repo| {
                format!(" ↑{} ↓{}", repo.ahead, repo.behind)
            });
        label(
            frame,
            footer,
            &format!(" ⎇ {branch}{divergence}"),
            style(TEXT, BAR),
        );
        if git.repo.is_some() {
            screen.git_buttons.push((GitAction::SwitchBranch, footer));
        }
    }
    if inner.height < 3 {
        return;
    }
    let line = row(inner, 1);
    if git.repo.is_none() {
        let text = if git.needs_poll() {
            language.text("git-working")
        } else {
            git.notice.as_ref().map_or_else(
                || language.text("git-no-repository"),
                |notice| notice.render(language),
            )
        };
        label(frame, line, &text, TERMINAL_STYLE.fg(MUTED));
        if inner.height >= 4 && !git.needs_poll() && git.notice.is_none() {
            let init = language.text("git-init");
            buttons_in_row(
                frame,
                row(inner, 2),
                [(GitAction::Init, init)],
                &mut screen.git_buttons,
            );
        }
        return;
    }
    let commit = language.text("git-commit");
    let width = (display_width(&commit) as u16 + 2).min(line.width / 2);
    let [input, button] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(width)]).areas(line);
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
    label(frame, button, &format!(" {commit} "), style(TEXT, BAR));
    screen.git_buttons.push((GitAction::Commit, button));
    if inner.height >= 5 {
        let remote = language.text(remote_action.label());
        let actions = [
            (GitAction::StageAll, " ++ "),
            (GitAction::UnstageAll, " −− "),
            (remote_action, remote.as_ref()),
        ];
        buttons_in_row(frame, row(inner, 2), actions, &mut screen.git_buttons);
    }
    let Some(repo) = git.repo.as_ref() else {
        return;
    };
    let notice = if git.busy() {
        Some(language.text("git-working"))
    } else {
        git.notice.as_ref().map(|notice| notice.render(language))
    };
    let list_top = if inner.height >= 5 { 3 } else { 2 };
    let notice_height = u16::from(notice.is_some() && inner.height > list_top + 1);
    let height = inner.height.saturating_sub(list_top + notice_height + 1);
    screen.git_list = Rect::new(inner.x, inner.y + list_top, inner.width, height);
    if let Some(notice) = notice.filter(|_| notice_height != 0) {
        let row = row(inner, inner.height - 2);
        label(frame, row, &notice, TERMINAL_STYLE.fg(MUTED));
        screen.git_buttons.push((GitAction::Output, row));
    }
    let count = repo.files.len() + repo.commits.len() + 2;
    git.top = git.top.min(count.saturating_sub(usize::from(height)));
    draw_entries(frame, repo, language, git.top, screen);
}

fn draw_entries(
    frame: &mut Frame<'_>,
    repo: &Repository,
    language: Language,
    top: usize,
    screen: &mut Screen,
) {
    let list = screen.git_list;
    for line in 0..list.height {
        let index = top + usize::from(line);
        let area = row(list, line);
        if index == 0 || index == repo.files.len() + 1 {
            let (title, count) = if index == 0 {
                ("git-changes", repo.files.len())
            } else {
                ("git-history", repo.commits.len())
            };
            label(
                frame,
                area,
                &format!("{} ({count})", language.text(title)),
                style(TEXT, BAR),
            );
        } else if let Some((file_index, file)) = (1..=repo.files.len())
            .contains(&index)
            .then(|| (index - 1, &repo.files[index - 1]))
        {
            let [target, stage, unstage] = Layout::horizontal([
                Constraint::Min(0),
                Constraint::Length(u16::from(file.worktree != ' ')),
                Constraint::Length(u16::from(file.staged())),
            ])
            .areas(area);
            let path = file.path.to_string_lossy();
            let width = usize::from(target.width.saturating_sub(3));
            let path_width = display_width(&path);
            let name = if path_width > width && width > 0 {
                format!("…{}", clip_line(&path, path_width - width + 1, width - 1))
            } else {
                path.into_owned()
            };
            label(
                frame,
                target,
                &format!("{}{} {name}", file.index, file.worktree),
                TERMINAL_STYLE,
            );
            label(frame, stage, "+", style(TEXT, BAR));
            label(frame, unstage, "−", style(TEXT, BAR));
            screen.git_buttons.extend([
                (GitAction::Diff(file_index), target),
                (GitAction::Stage(file_index), stage),
                (GitAction::Unstage(file_index), unstage),
            ]);
        } else if let Some(commit) = repo.commits.get(index - repo.files.len() - 2) {
            label(frame, area, &commit.summary, TERMINAL_STYLE);
            screen
                .git_buttons
                .push((GitAction::ShowCommit(index - repo.files.len() - 2), area));
        }
    }
}

pub(super) fn draw_dialog(
    frame: &mut Frame<'_>,
    git: &mut GitDialog,
    language: Language,
    border: Color,
    screen: &mut Screen,
) {
    let (title, height) = match git {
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
