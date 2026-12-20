//! Verifies panel placement, resize targets, and visibility in the workbench.
//!
//! Terminal and Git panels must resize independently while preserving the
//! neighboring pane's layout for restoration.

use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
    style::Color,
};

use super::{App, Settings, click, mouse, render, screen_contains};
use crate::app::{ConsoleAction, Focus, GitAction};
use crate::settings::{BorderColor, ExplorerSide, Theme};

#[test]
fn expands_git_over_the_explorer_and_restores_both_panels() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let project = root.join("project");
    fs::create_dir(&project)?;
    for index in 0..30 {
        fs::write(project.join(format!("file-{index:02}.txt")), "")?;
    }
    let settings = Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings, Some(&project));
    app.explorer_width = Some(29);
    app.git.height = Some(9);
    app.git_action(GitAction::Toggle);
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    let expanded = render(&mut terminal, &mut app);
    let (_, maximize) = expanded
        .git_buttons
        .iter()
        .find(|(action, _)| *action == GitAction::Expand)
        .expect("Git expand control is visible");
    click(&mut app, &expanded, *maximize);
    let maximized = render(&mut terminal, &mut app);
    assert!(maximized.explorer.is_empty());
    assert!(maximized.explorer_search.is_empty());
    assert!(maximized.explorer_new_folder.is_empty());
    assert!(maximized.explorer_new_file.is_empty());
    let restore = maximized
        .git_buttons
        .iter()
        .find(|(action, _)| *action == GitAction::Expand)
        .expect("Git restore control is visible")
        .1;
    click(&mut app, &maximized, restore);
    assert_eq!(
        render(&mut terminal, &mut app).git_panel,
        expanded.git_panel
    );
    Ok(())
}

#[test]
fn git_panel_notices_expire_after_five_seconds() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());

    let started = Instant::now();
    app.git
        .set_notice(Some(crate::i18n::Message::new("git-done")));
    let deadline = app
        .git
        .notice_deadline()
        .expect("Git panel notice has an expiration");
    assert!(deadline >= started + Duration::from_secs(5));
    assert!(app.git.notice.is_some());
    assert!(!app.git.expire_notice(deadline - Duration::from_millis(1)));

    assert!(app.git.expire_notice(deadline));
    assert!(app.git.notice.is_none());
    assert!(!app.git.expire_notice(deadline));
    Ok(())
}

#[test]
fn shows_panel_resize_arrows_only_while_hovering_the_top_border() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let settings = Settings::at(root.path().join("config"), root.path().join("state"));
    let mut app = App::start(root.path().to_path_buf(), settings, None);
    app.git.visible = true;
    app.consoles.visible = true;
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let symbol_at = |backend: &TestBackend, point: Position| {
        backend.buffer()[(point.x, point.y)].symbol().to_owned()
    };
    let terminal_hover = Position::new(
        screen.console_grid_divider.x + screen.console_grid_divider.width / 2,
        screen.console_grid_divider.y,
    );
    let git_hover = Position::new(screen.git_divider.right() - 2, screen.git_divider.y);
    let git_title = Position::new(screen.git_divider.x + 2, screen.git_divider.bottom() - 1);
    let title_at = |backend: &TestBackend, point: Position| {
        (point.x..point.x + 12)
            .map(|x| backend.buffer()[(x, point.y)].symbol())
            .collect::<String>()
    };
    assert_eq!(title_at(terminal.backend(), git_title), "Git / GitHub");
    let below_title = Position::new(git_title.x, git_title.y + 1);
    assert!(!title_at(terminal.backend(), below_title).contains("Git"));
    assert_ne!(symbol_at(terminal.backend(), terminal_hover), "↕");
    assert_ne!(symbol_at(terminal.backend(), git_hover), "↕");

    let redraw = app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: terminal_hover.x,
            row: terminal_hover.y,
            modifiers: KeyModifiers::NONE,
        }),
        &screen,
    );
    assert!(redraw, "entering the terminal divider redraws its hint");
    let screen = render(&mut terminal, &mut app);
    assert_eq!(symbol_at(terminal.backend(), terminal_hover), "↕");
    assert_ne!(symbol_at(terminal.backend(), git_hover), "↕");

    mouse(&mut app, &screen, MouseEventKind::Moved, git_hover);
    let screen = render(&mut terminal, &mut app);
    assert_ne!(symbol_at(terminal.backend(), terminal_hover), "↕");
    assert_eq!(symbol_at(terminal.backend(), git_hover), "↕");

    mouse(&mut app, &screen, MouseEventKind::Moved, git_title);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(title_at(terminal.backend(), git_title), "Git / GitHub");

    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        screen.editor.as_position(),
    );
    render(&mut terminal, &mut app);
    assert_ne!(symbol_at(terminal.backend(), terminal_hover), "↕");
    assert_ne!(symbol_at(terminal.backend(), git_hover), "↕");
    Ok(())
}

#[test]
fn resizes_the_panels_independently_and_restores_git_after_expanding() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let settings = Settings::at(root.path().join("config"), root.path().join("state"));
    let mut app = App::start(root.path().to_path_buf(), settings, None);
    app.git.visible = true;
    app.consoles.visible = true;
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert_eq!(screen.git_panel.width, screen.explorer.width);
    assert_eq!(screen.terminal_panel.width, screen.editor.width);
    assert_eq!(screen.git_panel.y, screen.explorer.bottom());
    assert_eq!(screen.terminal_panel.y, screen.editor.bottom());

    let start = Position::new(
        screen.console_grid_divider.x + screen.console_grid_divider.width / 2,
        screen.console_grid_divider.bottom() - 1,
    );
    let end = (start.x + 2, start.y - 4).into();
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        start,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        end,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        end,
    );
    let resized = render(&mut terminal, &mut app);
    assert_eq!(
        resized.terminal_panel.height,
        screen.terminal_panel.height + 4
    );
    assert_eq!(resized.git_panel, screen.git_panel);

    let git_start = Position::new(resized.git_divider.right() - 2, resized.git_divider.y);
    let git_end = Position::new(git_start.x, git_start.y + 2);
    mouse(
        &mut app,
        &resized,
        MouseEventKind::Down(MouseButton::Left),
        git_start,
    );
    mouse(
        &mut app,
        &resized,
        MouseEventKind::Drag(MouseButton::Left),
        git_end,
    );
    mouse(
        &mut app,
        &resized,
        MouseEventKind::Up(MouseButton::Left),
        git_end,
    );
    let resized_both = render(&mut terminal, &mut app);
    assert_eq!(resized_both.git_panel.height, resized.git_panel.height - 2);
    assert_eq!(resized_both.explorer.height, resized.explorer.height + 2);
    assert_eq!(resized_both.terminal_panel, resized.terminal_panel);

    let expand = |screen: &crate::ui::Screen| {
        screen
            .git_buttons
            .iter()
            .find(|(action, _)| *action == GitAction::Expand)
            .expect("Git panel has an expand button")
            .1
    };
    click(&mut app, &resized_both, expand(&resized_both));
    let expanded = render(&mut terminal, &mut app);
    assert!(expanded.explorer.is_empty());
    assert_eq!(expanded.git_panel.y, expanded.topbar.bottom());
    assert_eq!(expanded.terminal_panel, resized_both.terminal_panel);
    click(&mut app, &expanded, expand(&expanded));
    let restored = render(&mut terminal, &mut app);
    assert_eq!(restored.git_panel, resized_both.git_panel);

    terminal.backend_mut().resize(5, 4);
    let narrow = render(&mut terminal, &mut app);
    assert!(narrow.git_panel.is_empty());
    assert!(narrow.terminal_panel.is_empty());
    Ok(())
}

#[test]
fn aligns_terminal_controls_and_resizes_compact_split_sessions() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let settings = Settings::at(root.path().join("config"), root.path().join("state"));
    let mut app = App::start(root.path().to_path_buf(), settings, None);
    app.settings.preferences.theme = Theme::Terminal;
    app.settings.preferences.border_color = BorderColor::Pink;
    app.launch_console(false, None);
    app.launch_console(true, None);
    app.consoles.sessions[1].number = 10;

    let mut terminal = Terminal::new(TestBackend::new(100, 40)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert_eq!(
        screen.terminal_panel.height,
        (screen.editor.height + screen.terminal_panel.height) / 3
    );
    let button = |action| {
        screen
            .console_buttons
            .iter()
            .find(|(candidate, _)| *candidate == action)
            .expect("Terminal button is visible")
            .1
    };
    let active_button = button(ConsoleAction::Select(1));
    let active_cell = &terminal.backend().buffer()[(active_button.x, active_button.y)];
    assert_eq!(active_cell.bg, Color::Rgb(244, 155, 204));
    assert_eq!(active_cell.fg, Color::Black);
    assert_eq!(
        button(ConsoleAction::Toggle).right(),
        screen.terminal_panel.right() - 1
    );
    // The shell's platform-specific label changes both the row and list widths.
    let shell_width = if cfg!(windows) { 10 } else { 5 };
    assert_eq!(button(ConsoleAction::Select(0)).width, shell_width + 4);
    assert_eq!(button(ConsoleAction::Select(1)).width, shell_width + 5);
    assert_eq!(
        screen.console_list.width,
        shell_width + 7,
        "the session column fits the widest label and its controls"
    );
    assert_eq!(screen.console_grids.len(), 2);
    assert_eq!(
        screen.console_list_divider.right(),
        screen.console_list.x,
        "the session list has a visible separator on its left"
    );
    assert_eq!(
        screen.console_list_divider.height,
        screen.terminal_panel.height - 2
    );
    assert_eq!(
        button(ConsoleAction::Select(0)).x,
        screen.console_list.x + 1
    );
    assert_eq!(
        button(ConsoleAction::Select(0)).right(),
        button(ConsoleAction::Close(0)).x
    );
    assert_eq!(
        button(ConsoleAction::Close(1)).right(),
        screen.console_list.right()
    );
    assert_eq!(
        terminal.backend().buffer()[(screen.console_list.x, button(ConsoleAction::Select(0)).y)]
            .symbol(),
        "◫",
        "split sessions are marked in the right-hand session list"
    );
    assert_eq!(
        button(ConsoleAction::Select(0)).y,
        button(ConsoleAction::Toggle).y + 1,
        "session buttons appear directly below the toolbar"
    );
    assert_eq!(
        screen.console_split_divider.height,
        screen.terminal_panel.height - 2,
        "the split line spans the terminal panel's full inner height"
    );
    assert_eq!(screen.console_split_divider.y, screen.terminal_panel.y + 1);

    let divider = screen.console_split_divider;
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        divider.as_position(),
    );
    let hovered = render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[(divider.x, divider.y)].symbol(),
        "↔"
    );
    let first_grid = screen.console_grids[0].area;
    let target = Position::new(first_grid.x + 12, divider.y);
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Down(MouseButton::Left),
        divider.as_position(),
    );
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Drag(MouseButton::Left),
        target,
    );
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Up(MouseButton::Left),
        target,
    );
    assert_eq!(app.consoles.split_width, Some(25));
    let resized = render(&mut terminal, &mut app);
    assert_eq!(resized.console_grids[0].area.width, 25);

    terminal.backend_mut().resize(60, 40);
    let narrow = render(&mut terminal, &mut app);
    assert_eq!(
        narrow.console_grids.len(),
        1,
        "split sessions collapse rather than becoming unusably narrow"
    );
    assert_eq!(
        app.consoles.sessions[1].console.screen().size(),
        (
            std::num::NonZeroU16::new(narrow.console_grids[0].cells.height)
                .expect("the terminal grid has rows"),
            std::num::NonZeroU16::new(narrow.console_grids[0].cells.width)
                .expect("the terminal grid has columns")
        ),
        "the PTY tracks the resized cell area"
    );
    Ok(())
}

#[test]
fn keeps_a_shell_row_and_more_editor_space_in_a_short_window() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let mut app = App::new(root.path().to_path_buf());
    app.launch_console(false, None);
    let mut terminal = Terminal::new(TestBackend::new(80, 13)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    assert_eq!(screen.terminal_panel.height, 4);
    assert!(screen.editor.height > screen.terminal_panel.height);
    assert_eq!(screen.console_grids[0].cells.height, 1);
    let target = screen
        .console_buttons
        .iter()
        .find(|(action, _)| *action == ConsoleAction::Split)
        .expect("the split control is visible")
        .1;
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Moved,
        target.as_position(),
    );
    let hovered = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Split Terminal"));
    mouse(
        &mut app,
        &hovered,
        MouseEventKind::Moved,
        screen.editor.as_position(),
    );
    render(&mut terminal, &mut app);
    assert!(!screen_contains(&terminal, "Split Terminal"));
    Ok(())
}

#[test]
fn scrolls_an_alternate_screen_cli_with_page_keys_when_mouse_is_disabled() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let mut app = App::new(root.path().to_path_buf());
    let command = if cfg!(windows) {
        (
            "powershell.exe",
            &[
                "-NoProfile",
                "-Command",
                "[Console]::Out.Write([char]27 + '[?1049h'); Start-Sleep -Seconds 30",
            ][..],
        )
    } else {
        ("sh", &["-c", "printf '\\033[?1049h'; sleep 30"][..])
    };
    app.launch_console(false, Some(command));

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test backend initializes");
    render(&mut terminal, &mut app);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.consoles.drain();
        if app.consoles.sessions[0].console.screen().alternate_screen() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "alternate-screen mode was not received"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let screen = render(&mut terminal, &mut app);
    let grid = &screen.console_grids[0];
    app.focus = Focus::Editor;
    app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: grid.cells.x + 2,
            row: grid.cells.y + 2,
            modifiers: KeyModifiers::NONE,
        }),
        &screen,
    );
    assert!(app.focus == Focus::Terminal);
    assert_eq!(app.consoles.sessions[0].console.screen().scrollback(), 0);
    Ok(())
}

#[test]
fn scrolls_each_terminal_history_with_its_own_scrollbar() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let mut app = App::new(root.path().to_path_buf());
    let command: (&str, &[&str]) = if cfg!(windows) {
        (
            "powershell.exe",
            &[
                "-NoProfile",
                "-Command",
                "1..120 | ForEach-Object { Write-Output \"Line $_\" }; Write-Output 'FLOWER-END'",
            ],
        )
    } else {
        (
            "sh",
            &[
                "-c",
                "i=1; while [ \"$i\" -le 120 ]; do echo \"Line $i\"; i=$((i+1)); done; echo FLOWER-END",
            ],
        )
    };
    app.launch_console(false, Some(command));
    app.launch_console(true, Some(command));
    assert_eq!(app.consoles.sessions.len(), 2);
    let mut terminal = Terminal::new(TestBackend::new(100, 40)).expect("test backend initializes");
    render(&mut terminal, &mut app);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.consoles.drain();
        if app
            .consoles
            .sessions
            .iter()
            .all(|session| session.console.screen().contents().contains("FLOWER-END"))
        {
            break;
        }
        assert!(Instant::now() < deadline, "terminal history did not arrive");
        thread::sleep(Duration::from_millis(10));
    }

    let screen = render(&mut terminal, &mut app);
    let left = &screen.console_grids[0];
    let right = &screen.console_grids[1];
    for grid in [left, right] {
        assert_eq!(grid.scroll.track.right(), grid.area.right());
        assert_eq!(grid.scroll.track.height, grid.area.height);
        assert_eq!(grid.scroll.thumb.bottom(), grid.scroll.track.bottom());
    }

    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        left.scroll.thumb.as_position(),
    );
    let oldest = Position::new(right.scroll.track.x, left.scroll.track.y);
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Drag(MouseButton::Left),
        oldest,
    );
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Up(MouseButton::Left),
        oldest,
    );
    let left_terminal = app.consoles.sessions[0].console.screen();
    assert!(left_terminal.scrollback_len() > 0);
    assert_eq!(left_terminal.scrollback(), left_terminal.scrollback_len());
    assert_eq!(app.consoles.sessions[1].console.screen().scrollback(), 0);
    assert_eq!(app.consoles.active, 1);

    let scrolled = render(&mut terminal, &mut app);
    let left_bar = scrolled.console_grids[0].scroll;
    assert_eq!(left_bar.thumb.y, left_bar.track.y);
    click(
        &mut app,
        &scrolled,
        Rect::new(left_bar.track.x, left_bar.track.bottom() - 1, 1, 1),
    );
    assert_eq!(app.consoles.sessions[0].console.screen().scrollback(), 0);
    let live = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &live,
        MouseEventKind::ScrollUp,
        live.console_grids[1].scroll.track.as_position(),
    );
    assert_eq!(app.consoles.sessions[0].console.screen().scrollback(), 0);
    assert_eq!(app.consoles.sessions[1].console.screen().scrollback(), 3);
    Ok(())
}

#[test]
fn current_branch_menu_fits_at_the_corner_and_confirms_deletion() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path().join("project");
    fs::create_dir(&root)?;
    let git = |args: &[&str]| -> std::io::Result<()> {
        let output = Command::new("git").current_dir(&root).args(args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    git(&["init", "--initial-branch=main"])?;
    git(&[
        "-c",
        "user.name=Flower Test",
        "-c",
        "user.email=flower-test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "Initial commit",
    ])?;
    git(&["switch", "-c", "review"])?;

    let settings = Settings::at(folder.path().join("config"), folder.path().join("state"));
    let mut app = App::start(root.clone(), settings, Some(&root));
    app.settings.preferences.explorer_side = ExplorerSide::Right;
    app.git_action(GitAction::Toggle);
    let wait_for_git = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.git.needs_poll() {
            assert!(Instant::now() < deadline, "Git status did not finish");
            if !app.poll_source_control() {
                thread::sleep(Duration::from_millis(10));
            }
        }
    };
    wait_for_git(&mut app);

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test backend initializes");
    for confirm in [false, true] {
        let screen = render(&mut terminal, &mut app);
        let (_, branch) = screen
            .git_buttons
            .iter()
            .find(|(action, _)| *action == GitAction::SwitchBranch)
            .expect("current branch is visible");
        let point = Position::new(branch.right() - 1, branch.y);
        app.handle(
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Right),
                column: point.x,
                row: point.y,
                modifiers: KeyModifiers::NONE,
            }),
            &screen,
        );
        let menu = render(&mut terminal, &mut app);
        assert_eq!(menu.git_choices.len(), 2);
        assert!(screen_contains(&terminal, "Rename Branch"));
        assert!(screen_contains(&terminal, "Delete Branch"));
        for (_, area) in &menu.git_choices {
            assert!(area.x < point.x && area.y < point.y);
            assert!(area.right() <= 100 && area.bottom() <= 30);
        }
        click(&mut app, &menu, menu.git_choices[1].1);
        let dialog = render(&mut terminal, &mut app);
        assert!(screen_contains(&terminal, "Delete the local branch"));
        assert!(screen_contains(&terminal, "no remote upstream"));
        git(&["show-ref", "--verify", "refs/heads/review"])?;
        if confirm {
            click(&mut app, &dialog, dialog.accept);
        } else {
            app.handle(
                Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
                &dialog,
            );
            assert!(matches!(app.overlay, crate::app::Overlay::None));
            git(&["show-ref", "--verify", "refs/heads/review"])?;
        }
    }

    wait_for_git(&mut app);
    assert_eq!(
        app.git
            .repo
            .as_ref()
            .and_then(|repo| repo.branch.as_deref()),
        Some("main")
    );
    let deleted = Command::new("git")
        .current_dir(&root)
        .args(["show-ref", "--verify", "--quiet", "refs/heads/review"])
        .status()?;
    assert_eq!(deleted.code(), Some(1));
    Ok(())
}

#[test]
fn colors_the_publish_button_for_a_branch_without_an_upstream() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let init = Command::new("git")
        .current_dir(root)
        .args(["init", "--initial-branch=feature/long-prefix/local-review"])
        .output()?;
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let settings = Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings, Some(root));
    app.settings.preferences.theme = Theme::Dark;
    app.settings.preferences.border_color = BorderColor::Pink;
    app.git_action(GitAction::Toggle);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(Instant::now() < deadline, "Git status did not finish");
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let (_, publish) = screen
        .git_buttons
        .iter()
        .find(|(action, _)| *action == GitAction::Publish)
        .expect("the unpublished branch shows a Publish button");
    assert_eq!(
        terminal.backend().buffer()[(publish.x, publish.y)].bg,
        Color::Rgb(244, 155, 204)
    );

    app.explorer_width = Some(19);
    let narrow = render(&mut terminal, &mut app);
    let button = |action| {
        narrow
            .git_buttons
            .iter()
            .find(|(candidate, _)| *candidate == action)
            .expect("Git button is visible")
            .1
    };
    let publish = button(GitAction::Publish);
    let branch = button(GitAction::SwitchBranch);
    assert!(!branch.intersects(publish));
    assert!(screen_contains(&terminal, "…-review ▾"));
    assert_eq!(
        terminal.backend().buffer()[(publish.x + 1, publish.y)].symbol(),
        "↑"
    );
    mouse(
        &mut app,
        &narrow,
        MouseEventKind::Moved,
        publish.as_position(),
    );
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Publish Branch"));
    Ok(())
}

#[test]
fn shows_branch_history_and_only_keeps_staging_buttons_on_files() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = &folder.path().join("repo");
    fs::create_dir(root)?;
    let git = |args: &[&str]| -> std::io::Result<String> {
        let output = Command::new("git").current_dir(root).args(args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    git(&["init", "--initial-branch=main"])?;
    git(&["config", "user.name", "Test User"])?;
    git(&["config", "user.email", "flower-test@example.invalid"])?;
    git(&["config", "commit.gpgsign", "false"])?;
    let subject = "Fix 表示 and keep the complete subject available in commit details";
    fs::write(root.join("base.txt"), "remove this\n")?;
    git(&["add", "base.txt"])?;
    git(&["commit", "--allow-empty", "-m", "Initial commit"])?;
    let remote = folder.path().join("origin.git");
    let remote = remote.to_string_lossy().into_owned();
    git(&["init", "--bare", &remote])?;
    git(&["remote", "add", "origin", &remote])?;
    git(&["push", "--set-upstream", "origin", "main"])?;
    git(&["branch", "feature/a-very-long-branch-name"])?;
    git(&["switch", "-c", "review"])?;
    fs::write(root.join("base.txt"), "add this\nadd another\n")?;
    git(&[
        "commit",
        "-a",
        "--date=2024-02-29T12:34:56-05:00",
        "-m",
        "Review",
        "-m",
        "This paragraph includes a deliberately long sentence that is wrapped in the tooltip and includes the full message marker.",
    ])?;
    let review_hash = git(&["rev-parse", "--short=12", "HEAD"])?;
    git(&["switch", "main"])?;
    git(&["merge", "--no-ff", "-m", subject, "review"])?;
    let hash = git(&["rev-parse", "--short", "HEAD"])?;
    let long_body = (1..=50)
        .map(|line| format!("Message detail {line:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    git(&["commit", "--allow-empty", "-m", "Polish", "-m", &long_body])?;
    fs::write(root.join("draft.txt"), "uncommitted")?;
    let settings = Settings::at(folder.path().join("config"), folder.path().join("state"));
    let mut app = App::start(root.to_path_buf(), settings, None);
    app.settings.preferences.theme = Theme::Dark;
    app.settings.preferences.border_color = BorderColor::Pink;
    app.git_action(GitAction::Toggle);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(Instant::now() < deadline, "Git status did not finish");
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }
    let repo = app.git.repo.as_ref().expect("Git repository is loaded");
    assert!(repo.upstream);
    assert!(repo.history.has_pending_push());
    let mut terminal = Terminal::new(TestBackend::new(100, 36)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let button = |action| {
        screen
            .git_buttons
            .iter()
            .find(|(candidate, _)| *candidate == action)
            .expect("Git button is visible")
            .1
    };
    let close = button(GitAction::Toggle);
    let expand = button(GitAction::Expand);
    let refresh = button(GitAction::Refresh);
    let push = button(GitAction::Push);
    let sync = button(GitAction::Sync);
    assert_eq!(close.right(), screen.git_panel.right() - 1);
    assert_eq!(refresh.right(), expand.x);
    assert_eq!(expand.right(), close.x);
    assert_eq!(expand.y, close.y);
    assert_eq!(close.y, refresh.y);
    assert_eq!(
        terminal.backend().buffer()[(push.x, push.y)].bg,
        Color::Rgb(244, 155, 204),
        "Push uses the selected Pink border color while commits are pending"
    );
    let row_text = |area: Rect| {
        let buffer = terminal.backend().buffer();
        (area.left()..area.right())
            .map(|x| buffer[(x, area.y)].symbol())
            .collect::<String>()
    };
    assert!(row_text(push).contains("Push"));
    assert!(row_text(sync).contains("Sync"));
    assert!(sync.x < push.x);
    let list = screen.git_list;
    let list_heading = |offset| row_text(Rect::new(list.x, list.y + offset, list.width, 1));
    assert_eq!(list_heading(0).trim(), "Changes");
    assert!(list_heading(1).contains("draft.txt"));
    assert!(list_heading(1).trim_start().starts_with("U draft.txt"));
    assert!(list_heading(1).trim_end().ends_with('+'));
    assert_eq!(button(GitAction::Stage(0)).y, list.y + 1);
    assert!(
        !screen
            .git_buttons
            .iter()
            .any(|(action, _)| matches!(action, GitAction::StageAll | GitAction::UnstageAll))
    );
    assert_eq!(list_heading(2).trim(), "");
    assert_eq!(list_heading(3).trim(), "History");
    let latest = button(GitAction::ShowCommit(0));
    let commit = button(GitAction::ShowCommit(1));
    assert!(row_text(latest).starts_with(" ●   Polish Test User"));
    let buffer = terminal.backend().buffer();
    let pending_subject = (latest.left()..latest.right())
        .find(|x| buffer[(*x, latest.y)].symbol() == "P")
        .expect("pending commit subject is visible");
    assert_eq!(
        buffer[(pending_subject, latest.y)].fg,
        Color::Rgb(244, 155, 204)
    );
    let pending_node = (latest.left()..latest.right())
        .find(|x| buffer[(*x, latest.y)].symbol() == "●")
        .expect("pending commit graph node is visible");
    assert_eq!(
        buffer[(pending_node, latest.y)].fg,
        Color::Rgb(244, 155, 204)
    );
    assert_eq!(commit.y, latest.y + 1);
    let text = row_text(commit);
    assert!(text.starts_with(" ◉─╮ Fix 表"));
    assert!(text.trim_end().ends_with("..."));
    assert!(!text.contains("Test User"));
    assert!(!text.contains(&hash));
    assert!(commit.right() < screen.explorer.right());
    let buffer = terminal.backend().buffer();
    let review = button(GitAction::ShowCommit(2));
    let initial = button(GitAction::ShowCommit(3));
    assert_eq!(review.y, commit.y + 1);
    assert_eq!(initial.y, review.y + 1);
    assert!(row_text(review).starts_with(" ├─● Review Test User"));
    assert!(row_text(initial).starts_with(" ●   Initial commit"));
    let initial_subject = (initial.left()..initial.right())
        .find(|x| buffer[(*x, initial.y)].symbol() == "I")
        .expect("published commit subject is visible");
    assert_ne!(
        buffer[(initial_subject, initial.y)].fg,
        Color::Rgb(244, 155, 204),
        "commits already present upstream keep the normal history color"
    );
    let main_lane = &buffer[(review.x + 1, review.y)];
    let review_lane = &buffer[(review.x + 3, review.y)];
    assert_eq!(main_lane.symbol(), "├");
    assert_eq!(review_lane.symbol(), "●");
    assert_ne!(
        main_lane.fg, review_lane.fg,
        "the main and review lanes need distinct colors"
    );
    assert_eq!(
        buffer[(commit.x + 3, commit.y)].fg,
        buffer[(review.x + 2, review.y)].fg
    );
    let author = &buffer[(review.x + 12, review.y)];
    assert_eq!(author.symbol(), "T");
    assert_ne!(author.fg, buffer[(review.x + 5, review.y)].fg);
    assert_eq!(author.bg, Color::Rgb(18, 18, 18));
    assert!(screen.git_scroll.track.is_empty());

    assert!(!screen_contains(&terminal, "Commit Details"));
    let move_to = |app: &mut App, screen: &crate::ui::Screen, point: Position| {
        app.handle(
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Moved,
                column: point.x,
                row: point.y,
                modifiers: KeyModifiers::NONE,
            }),
            screen,
        )
    };
    assert!(move_to(&mut app, &screen, review.as_position()));
    let hover_started = Instant::now();
    app.update_commit_hover(&screen, hover_started);
    let reveal_at = hover_started + Duration::from_secs(1);
    assert_eq!(app.git.hover.deadline(), Some(reveal_at));
    assert!(!app.git.hover.poll(reveal_at - Duration::from_millis(1)));
    assert!(!app.git.hover.needs_poll());
    let pending = render(&mut terminal, &mut app);
    assert!(!screen_contains(&terminal, "Commit Details"));
    let move_inside_row = Position::new(review.x + 4, review.y);
    assert!(move_to(&mut app, &pending, move_inside_row));
    app.update_commit_hover(&pending, reveal_at - Duration::from_millis(1));
    assert_eq!(app.git.hover.deadline(), Some(reveal_at));
    finish_commit_hover(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    let lines: Vec<String> = buffer
        .content
        .chunks(usize::from(buffer.area.width))
        .map(|cells| cells.iter().map(|cell| cell.symbol()).collect())
        .collect();
    assert!(
        lines
            .iter()
            .any(|line| line.contains(&format!("Commit Details · {review_hash}")))
    );
    assert!(lines.windows(2).any(|rows| {
        rows[0].contains("Test User · 2024-02-29 12:34:56 -0500") && rows[1].contains("Review")
    }));
    assert!(screen_contains(&terminal, "full message marker."));
    assert!(screen_contains(&terminal, "1 file changed, 2 (+), 1 (-)"));
    app.settings.preferences.theme = Theme::Light;
    let hovered = render(&mut terminal, &mut app);
    let cells = terminal.backend().buffer();
    for (digit, color) in [
        ("2", Color::Rgb(25, 98, 57)),
        ("1", Color::Rgb(161, 37, 57)),
    ] {
        assert!(
            cells.content.iter().any(|cell| {
                cell.symbol() == digit && cell.fg == color && cell.bg == Color::Rgb(255, 255, 255)
            }),
            "Git tooltip should recolor its statistics in the light theme"
        );
    }
    let moved_again = Position::new(move_inside_row.x + 1, move_inside_row.y);
    assert!(move_to(&mut app, &hovered, moved_again));
    let hovered = render(&mut terminal, &mut app);
    assert!(
        (0..36).any(|y| terminal.backend().buffer()[(moved_again.x + 1, y)].symbol() == "╭"),
        "the tooltip follows horizontal movement within a commit"
    );
    assert!(move_to(&mut app, &hovered, latest.as_position()));
    let mut hovered = finish_commit_hover(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "0 files changed, 0 (+), 0 (-)"));
    assert!(!screen_contains(&terminal, "full message marker."));
    assert!(screen_contains(&terminal, "Message detail 01"));
    assert!(!screen_contains(&terminal, "Message detail 50"));
    assert!(hovered.git_tooltip_last > 0);
    let original_top = app.git.top;
    for _ in 0..hovered.git_tooltip_last.div_ceil(3) {
        mouse(
            &mut app,
            &hovered,
            MouseEventKind::ScrollDown,
            latest.as_position(),
        );
        hovered = render(&mut terminal, &mut app);
    }
    assert!(screen_contains(&terminal, "Message detail 50"));
    assert!(screen_contains(&terminal, "0 files changed, 0 (+), 0 (-)"));
    assert_eq!(app.git.top, original_top);
    assert!(move_to(&mut app, &hovered, list.as_position()));
    let unhovered = render(&mut terminal, &mut app);
    app.update_commit_hover(&unhovered, Instant::now());
    assert!(!screen_contains(&terminal, "Commit Details"));
    let main_color = terminal.backend().buffer()[(review.x + 1, review.y)].fg;

    let collapsed_rows = app.git.list_len();
    click(&mut app, &unhovered, latest);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(
            Instant::now() < deadline,
            "expanding the commit did not finish"
        );
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(app.git.list_len(), collapsed_rows + 1);
    render(&mut terminal, &mut app);
    let continuation = &terminal.backend().buffer()[(latest.x + 1, latest.y + 1)];
    assert_eq!(continuation.symbol(), "│");
    assert_eq!(continuation.fg, main_color);
    app.git.height = Some(10);
    let compact = render(&mut terminal, &mut app);
    let bar = compact.git_scroll;
    assert!(!bar.track.is_empty());
    assert_eq!(bar.track.x, compact.git_list.right());
    assert_eq!(bar.track.height, compact.git_list.height);
    assert!(
        compact
            .git_buttons
            .iter()
            .all(|(_, rect)| !rect.intersects(bar.track))
    );
    let last = app.git.last_row(compact.git_list.height);
    let bottom = Position::new(bar.track.x, bar.track.bottom() - 1);
    mouse(
        &mut app,
        &compact,
        MouseEventKind::Down(MouseButton::Left),
        bar.thumb.as_position(),
    );
    mouse(
        &mut app,
        &compact,
        MouseEventKind::Drag(MouseButton::Left),
        bottom,
    );
    mouse(
        &mut app,
        &compact,
        MouseEventKind::Up(MouseButton::Left),
        bottom,
    );
    assert_eq!(app.git.top, last);
    let scrolled = render(&mut terminal, &mut app);
    assert!(scrolled.git_scroll.thumb.contains(bottom));
    assert!(
        scrolled
            .git_buttons
            .iter()
            .any(|(action, _)| *action == GitAction::ShowCommit(3))
    );
    mouse(&mut app, &scrolled, MouseEventKind::ScrollUp, bottom);
    assert_eq!(app.git.top, last.saturating_sub(3));

    app.git.height = None;
    app.settings.preferences.explorer_side = ExplorerSide::Right;
    let right = render(&mut terminal, &mut app);
    let review_row = |screen: &crate::ui::Screen| {
        screen
            .git_buttons
            .iter()
            .find_map(|(action, area)| (*action == GitAction::ShowCommit(2)).then_some(*area))
            .expect("review commit is visible")
    };
    let commit = review_row(&right);
    let point = Position::new(commit.x + 4, commit.y);
    assert!(move_to(&mut app, &right, point));
    finish_commit_hover(&mut terminal, &mut app);
    assert!(
        (0..36).any(|y| terminal.backend().buffer()[(point.x - 1, y)].symbol() == "╮"),
        "a right sidebar opens the tooltip immediately to the left of the pointer"
    );

    app.settings.preferences.explorer_side = ExplorerSide::Left;
    app.explorer_width = Some(70);
    let wide_sidebar = render(&mut terminal, &mut app);
    let commit = review_row(&wide_sidebar);
    let point = Position::new(commit.right() - 3, commit.y);
    assert!(move_to(&mut app, &wide_sidebar, point));
    render(&mut terminal, &mut app);
    assert!(
        (0..36).any(|y| terminal.backend().buffer()[(point.x - 1, y)].symbol() == "╮"),
        "a left sidebar flips the tooltip when the pointer is too close to the right edge"
    );

    app.git_action(GitAction::Push);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(Instant::now() < deadline, "pushing commits did not finish");
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }
    let repo = app
        .git
        .repo
        .as_ref()
        .expect("Git repository remains loaded");
    assert!(!repo.history.has_pending_push());
    let pushed = render(&mut terminal, &mut app);
    assert!(
        pushed
            .git_buttons
            .iter()
            .all(|(action, _)| *action != GitAction::Push),
        "Push is hidden after the upstream contains all local commits"
    );
    assert!(
        pushed
            .git_buttons
            .iter()
            .any(|(action, _)| *action == GitAction::Sync)
    );
    Ok(())
}

fn finish_commit_hover(terminal: &mut Terminal<TestBackend>, app: &mut App) -> crate::ui::Screen {
    let screen = render(terminal, app);
    app.update_commit_hover(&screen, Instant::now());
    if let Some(deadline) = app.git.hover.deadline() {
        assert!(!screen_contains(terminal, "Commit Details"));
        assert!(app.git.hover.poll(deadline));
        app.update_commit_hover(&screen, deadline);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.hover.needs_poll() {
        assert!(Instant::now() < deadline, "commit tooltip did not finish");
        if !app.git.hover.poll(Instant::now()) {
            thread::sleep(Duration::from_millis(10));
        }
    }
    render(terminal, app)
}

#[test]
fn gives_successive_side_branches_distinct_colors() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = &folder.path().join("repo");
    fs::create_dir(root)?;
    let git = |args: &[&str]| -> std::io::Result<String> {
        let output = Command::new("git").current_dir(root).args(args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    git(&["init", "--initial-branch=main"])?;
    git(&["config", "user.name", "Flower Test"])?;
    git(&["config", "user.email", "flower-test@example.invalid"])?;
    git(&["config", "commit.gpgsign", "false"])?;
    git(&["commit", "--allow-empty", "-m", "Initial"])?;
    git(&["switch", "-c", "alpha"])?;
    git(&["commit", "--allow-empty", "-m", "Alpha branch"])?;
    git(&["switch", "main"])?;
    git(&["merge", "--no-ff", "-m", "Merge alpha", "alpha"])?;
    git(&["switch", "-c", "beta"])?;
    git(&["commit", "--allow-empty", "-m", "Beta branch"])?;
    git(&["switch", "main"])?;
    git(&["merge", "--no-ff", "-m", "Merge beta", "beta"])?;

    let settings = Settings::at(folder.path().join("config"), folder.path().join("state"));
    let mut app = App::start(root.to_path_buf(), settings, None);
    app.git.expanded = true;
    app.git_action(GitAction::Toggle);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.git.needs_poll() {
        assert!(Instant::now() < deadline, "Git status did not finish");
        if !app.poll_source_control() {
            thread::sleep(Duration::from_millis(10));
        }
    }

    let mut terminal = Terminal::new(TestBackend::new(100, 40)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let row_text = |area: Rect| {
        let buffer = terminal.backend().buffer();
        (area.left()..area.right())
            .map(|x| buffer[(x, area.y)].symbol())
            .collect::<String>()
    };
    let branch_color = |subject: &str| {
        let area = screen
            .git_buttons
            .iter()
            .find_map(|(action, area)| {
                (matches!(action, GitAction::ShowCommit(_)) && row_text(*area).contains(subject))
                    .then_some(*area)
            })
            .expect("branch commit is visible");
        (area.left()..area.right())
            .find_map(|x| {
                let cell = &terminal.backend().buffer()[(x, area.y)];
                (cell.symbol() == "●").then_some(cell.fg)
            })
            .expect("branch commit has a graph node")
    };

    assert_ne!(
        branch_color("Alpha branch"),
        branch_color("Beta branch"),
        "separate branches must keep different colors even when they reuse a lane"
    );
    Ok(())
}
