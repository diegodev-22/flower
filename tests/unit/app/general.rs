//! Checks General settings through their input, rendering, and storage paths.
//!
//! The tests use temporary preferences to distinguish a dialog draft from
//! an applied layout and a successfully persisted value.

use std::{
    fs, io,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Terminal,
    backend::{Backend, TestBackend},
    layout::Position,
    style::{Color, Modifier},
};

use crate::{
    app::{Focus, GeneralField, GitAction, MenuItem},
    settings::{BorderColor, EditingOption, ExplorerSide, Preferences, Theme},
};

use super::{App, Language, Overlay, Screen, Settings, click, key, mouse, render, screen_contains};

#[test]
fn settings_notice_expires_without_removing_the_file_status() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let path = cwd.join("main.rs");
    fs::write(&path, "fn main() {}\n")?;
    let settings = Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings, Some(&path));
    let mut terminal = Terminal::new(TestBackend::new(120, 20)).expect("test backend initializes");
    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);

    let start = Instant::now();
    click(&mut app, &screen, screen.accept);
    let deadline = app
        .status_deadline()
        .expect("settings notice has an expiration");
    assert!(deadline >= start + Duration::from_secs(5));
    assert!(deadline <= Instant::now() + Duration::from_secs(5));
    assert!(!app.expire_status(deadline - Duration::from_millis(1)));
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "| Settings saved. |"));

    assert!(app.expire_status(deadline));
    assert!(app.status_deadline().is_none());
    assert!(!app.expire_status(deadline));
    render(&mut terminal, &mut app);
    assert!(!screen_contains(&terminal, "| Settings saved. |"));
    assert!(screen_contains(&terminal, "Rust  |  Ln 1, Col 1"));
    assert!(screen_contains(&terminal, "main.rs"));
    Ok(())
}

#[test]
fn notice_delimiters_are_rendered_without_an_open_file() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let settings = Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings, None);
    let mut terminal = Terminal::new(TestBackend::new(120, 20)).expect("test backend initializes");

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.accept);
    render(&mut terminal, &mut app);

    assert!(screen_contains(&terminal, "| Settings saved. |"));
    Ok(())
}

#[test]
fn chooses_border_colors_and_draws_an_explicit_dark_background() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let project = cwd.join("project");
    fs::create_dir(&project)?;
    fs::write(project.join("file.txt"), "plain text")?;
    let settings = || Settings::at(cwd.join("config"), cwd.join("state"));
    let mut app = App::start(cwd.to_path_buf(), settings(), Some(&project));
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_rows);
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    for (x, y) in [
        (0, 0),
        (screen.explorer_rows.x, screen.explorer_rows.y),
        (screen.editor_text.x, screen.editor_text.y),
        (screen.editor_text.x, screen.editor_text.bottom() - 1),
        (0, buffer.area.bottom() - 1),
    ] {
        assert_eq!(buffer[(x, y)].bg, Color::Rgb(18, 18, 18), "cell at {x},{y}");
    }

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    for label in [
        "Settings › General",
        "Border color",
        "Theme",
        "Dark",
        "Apply",
        "Cancel [Esc]",
    ] {
        assert!(screen_contains(&terminal, label));
    }
    for hint in [
        "Uses the terminal background",
        "Choose a setting",
        "Apply [Enter]",
    ] {
        assert!(!screen_contains(&terminal, hint));
    }
    let Overlay::General(draft) = &app.overlay else {
        unreachable!("General dialog just opened");
    };
    assert_eq!(screen.general_fields.len(), draft.fields().len());
    let focused = screen.general_fields[0].area.as_position();
    assert_eq!(
        terminal.backend().buffer()[focused].bg,
        Color::Rgb(118, 118, 118)
    );
    assert_eq!(terminal.backend().buffer()[focused].fg, Color::White);
    for (previous, next) in screen
        .general_fields
        .iter()
        .zip(screen.general_fields.iter().skip(1))
    {
        assert_eq!(previous.area.bottom(), next.area.y);
        assert_eq!(previous.previous.x, next.previous.x);
        assert_eq!(previous.next.x, next.next.x);
    }
    key(&mut app, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Cyan"));
    assert_popup_border(&terminal, Color::Rgb(105, 215, 222));
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.settings.preferences.border_color, BorderColor::Gray);

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    let color = screen
        .general_fields
        .iter()
        .find(|target| target.field == GeneralField::BorderColor)
        .expect("border selector is visible");
    click(&mut app, &screen, color.next);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Pink"));
    assert_popup_border(&terminal, Color::Rgb(244, 155, 204));
    click(&mut app, &screen, screen.accept);
    assert_eq!(settings().preferences.border_color, BorderColor::Pink);
    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    let editor = &buffer[(screen.editor.x, screen.editor.y)];
    let explorer = &buffer[(screen.explorer.x, screen.explorer.y)];
    assert_eq!(editor.fg, Color::Rgb(244, 155, 204));
    assert_eq!(explorer.fg, editor.fg);
    assert!(explorer.modifier.contains(Modifier::DIM));
    assert!(!editor.modifier.contains(Modifier::DIM));

    app.settings.preferences.language = Language::Spanish;
    app.settings.preferences.border_color = BorderColor::Yellow;
    open_general(&mut app);
    render(&mut terminal, &mut app);
    for label in [
        "Tema",
        "Oscuro",
        "Español",
        "Amarillo",
        "Vista del explorador",
        "Izquierda",
    ] {
        assert!(screen_contains(&terminal, label));
    }
    Ok(())
}

#[test]
fn terminal_theme_renders_the_pink_border_preset_as_truecolor() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    app.settings.preferences.theme = Theme::Terminal;
    app.settings.preferences.border_color = BorderColor::Pink;
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");

    let screen = render(&mut terminal, &mut app);
    let buffer = terminal.backend().buffer();
    let pink = Color::Rgb(244, 155, 204);
    assert_eq!(buffer[(screen.editor.x, screen.editor.y)].fg, pink);
    assert_eq!(buffer[(screen.explorer.x, screen.explorer.y)].fg, pink);

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    let button = &terminal.backend().buffer()[(screen.accept.x, screen.accept.y)];
    assert_eq!(button.bg, pink);
    assert_eq!(button.fg, Color::Black);
    Ok(())
}

#[test]
fn hides_and_restores_the_explorer_and_git_sidebar_together() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let project = root.join("project");
    fs::create_dir(&project)?;
    fs::write(project.join("main.txt"), "editable")?;
    let settings = || Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings(), Some(&project));
    app.git_action(GitAction::Toggle);
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).expect("test backend initializes");
    let left = render(&mut terminal, &mut app);
    assert_eq!(left.explorer.right(), left.editor.x);
    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    let side = screen
        .general_fields
        .iter()
        .find(|target| target.field == GeneralField::ExplorerSide)
        .expect("Explorer side selector is visible");
    click(&mut app, &screen, side.next);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Right"));
    assert!(
        screen.explorer.x < screen.editor.x,
        "draft does not move the sidebar"
    );
    click(&mut app, &screen, screen.accept);
    assert_eq!(settings().preferences.explorer_side, ExplorerSide::Right);

    let right = render(&mut terminal, &mut app);
    assert_eq!(right.editor.right(), right.explorer.x);
    assert_eq!(right.explorer.x, right.git_panel.x);
    assert_eq!(right.explorer.width, left.explorer.width);
    assert_eq!(right.git_panel.height, left.git_panel.height);
    let divider = right.pane_divider.as_position();
    let wider = Position::new(divider.x - 8, divider.y);
    mouse(
        &mut app,
        &right,
        MouseEventKind::Down(MouseButton::Left),
        divider,
    );
    mouse(
        &mut app,
        &right,
        MouseEventKind::Drag(MouseButton::Left),
        wider,
    );
    let resized = render(&mut terminal, &mut app);
    mouse(
        &mut app,
        &resized,
        MouseEventKind::Up(MouseButton::Left),
        wider,
    );
    assert_eq!(resized.explorer.width, right.explorer.width + 8);
    assert_eq!(resized.git_panel.width, resized.explorer.width);
    open_general(&mut app);
    let draft = render(&mut terminal, &mut app);
    click(
        &mut app,
        &draft,
        general_next(&draft, GeneralField::HideExplorer),
    );
    let draft = render(&mut terminal, &mut app);
    assert_eq!(draft.explorer, resized.explorer);
    click(&mut app, &draft, draft.accept);
    assert!(settings().preferences.hide_explorer);
    assert!(app.focus == Focus::Editor);
    app.update_panel_visibility(Instant::now() + Duration::from_millis(65));
    let sliding = render(&mut terminal, &mut app);
    assert!(sliding.explorer.width > 0 && sliding.explorer.width < resized.explorer.width);
    assert_eq!(sliding.explorer.width, sliding.git_panel.width);
    app.update_panel_visibility(Instant::now() + Duration::from_millis(160));
    let hidden = render(&mut terminal, &mut app);
    assert!(hidden.explorer.is_empty() && hidden.explorer_rows.is_empty());
    assert!(hidden.git_panel.is_empty() && hidden.git_buttons.is_empty());
    assert!(hidden.pane_divider.is_empty());
    assert_eq!(hidden.editor.width, 100);
    key(&mut app, &hidden, KeyCode::F(6), KeyModifiers::NONE);
    assert!(app.focus == Focus::Editor);

    app.git_action(GitAction::Toggle);
    assert!(app.git.visible, "the saved Git panel state is kept");
    assert!(render(&mut terminal, &mut app).git_panel.is_empty());
    key(&mut app, &hidden, KeyCode::Char('p'), KeyModifiers::CONTROL);
    let search = render(&mut terminal, &mut app);
    assert!(search.explorer.is_empty() && search.git_panel.is_empty());
    assert!(!search.search_input.is_empty());
    key(&mut app, &search, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(render(&mut terminal, &mut app).editor.width, 100);

    open_general(&mut app);
    let draft = render(&mut terminal, &mut app);
    click(
        &mut app,
        &draft,
        general_next(&draft, GeneralField::HideExplorer),
    );
    click(&mut app, &draft, draft.accept);
    app.update_panel_visibility(Instant::now() + Duration::from_millis(160));
    let restored = render(&mut terminal, &mut app);
    assert_eq!(restored.explorer, resized.explorer);
    assert_eq!(restored.git_panel, resized.git_panel);

    let mut reopened = App::start(root.to_path_buf(), settings(), Some(&project));
    let reopened = render(&mut terminal, &mut reopened);
    assert_eq!(reopened.explorer.x, resized.explorer.x);
    assert_eq!(reopened.explorer.width, resized.explorer.width);
    Ok(())
}

#[test]
fn animates_the_menu_bar_on_pointer_activity_and_expires_while_the_pointer_stays() -> io::Result<()>
{
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let settings = || Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings(), Some(root));
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");
    open_general(&mut app);
    let draft = render(&mut terminal, &mut app);
    click(
        &mut app,
        &draft,
        general_next(&draft, GeneralField::AutoHideMenu),
    );
    click(&mut app, &draft, draft.accept);
    assert!(settings().preferences.auto_hide_menu);
    let shown = render(&mut terminal, &mut app);
    let point = shown.menu_reveal_area.as_position();
    mouse(&mut app, &shown, MouseEventKind::Moved, point);
    let deadline = app.panel_visibility_deadline(Instant::now()).unwrap();
    assert!(!app.update_panel_visibility(deadline - Duration::from_millis(1)));
    app.update_panel_visibility(deadline);
    app.update_panel_visibility(deadline + Duration::from_millis(80));
    let sliding = render(&mut terminal, &mut app);
    assert!(sliding.topbar.height > 0 && sliding.topbar.height < shown.topbar.height);
    app.update_panel_visibility(deadline + Duration::from_millis(160));
    let hidden = render(&mut terminal, &mut app);
    assert!(hidden.topbar.is_empty() && hidden.menu_buttons.is_empty());
    assert!(hidden.editor.height > shown.editor.height);
    assert_eq!(app.pointer, Some(point));

    mouse(
        &mut app,
        &hidden,
        MouseEventKind::Moved,
        Position::new(point.x + 1, point.y),
    );
    app.update_panel_visibility(Instant::now() + Duration::from_millis(160));
    let reopened = render(&mut terminal, &mut app);
    assert_eq!(shown.topbar, reopened.topbar);
    key(&mut app, &reopened, KeyCode::F(10), KeyModifiers::NONE);
    assert!(!render(&mut terminal, &mut app).menu_rows.is_empty());
    let deadline = app.panel_visibility_deadline(Instant::now()).unwrap();
    app.update_panel_visibility(deadline);
    assert!(render(&mut terminal, &mut app).menu_rows.is_empty());
    Ok(())
}

#[cfg(windows)]
#[test]
fn opts_in_to_discord_presence_only_after_applying_general_settings() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let settings = || Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings(), None);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");
    assert!(!app.settings.preferences.discord_presence);
    for apply in [false, true] {
        open_general(&mut app);
        let screen = render(&mut terminal, &mut app);
        assert!(screen_contains(&terminal, "Discord Rich Presence"));
        click(
            &mut app,
            &screen,
            general_next(&screen, GeneralField::DiscordPresence),
        );
        assert!(!app.settings.preferences.discord_presence);
        let button = if apply { screen.accept } else { screen.cancel };
        click(&mut app, &screen, button);
        assert_eq!(app.settings.preferences.discord_presence, apply);
        assert_eq!(settings().preferences.discord_presence, apply);
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn shares_only_the_active_file_name_when_both_discord_settings_are_enabled() -> io::Result<()> {
    use std::ffi::OsStr;

    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let first = root.join("first.rs");
    let second = root.join("second.rs");
    fs::write(&first, "fn first() {}\n")?;
    fs::write(&second, "fn second() {}\n")?;
    let settings = || Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings(), Some(&first));
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");

    assert!(app.discord_file_name().is_none());
    for field in [GeneralField::DiscordPresence, GeneralField::DiscordFileName] {
        open_general(&mut app);
        let screen = render(&mut terminal, &mut app);
        click(&mut app, &screen, general_next(&screen, field));
        assert!(app.discord_file_name().is_none());
        click(&mut app, &screen, screen.accept);
    }
    assert!(settings().preferences.discord_file_name);
    assert_eq!(app.discord_file_name(), Some(OsStr::new("first.rs")));

    app.open_file(second)?;
    assert_eq!(app.discord_file_name(), Some(OsStr::new("second.rs")));
    app.close_tab(1);
    app.close_tab(0);
    assert!(app.discord_file_name().is_none());
    Ok(())
}

#[cfg(windows)]
#[test]
fn changes_the_transparency_slider_with_mouse_and_keyboard_only_on_apply() -> io::Result<()> {
    use crate::app::{TransparencyDraft, TransparencyUpdate};

    let folder = tempfile::tempdir()?;
    let mut app = App::start(
        folder.path().to_path_buf(),
        Settings::at(folder.path().join("config"), folder.path().join("data")),
        None,
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");

    for apply in [false, true] {
        open_general(&mut app);
        render(&mut terminal, &mut app);
        assert!(!screen_contains(&terminal, "Flower tab transparency"));
        let Overlay::General(draft) = &mut app.overlay else {
            unreachable!("General dialog just opened");
        };
        draft.transparency = Some(TransparencyDraft::Slider {
            initial: 35,
            current: 35,
        });
        let screen = render(&mut terminal, &mut app);
        assert!(screen_contains(&terminal, "Flower tab transparency"));
        assert!(screen_contains(&terminal, "35%"));
        let track = screen
            .general_fields
            .iter()
            .find(|target| target.field == GeneralField::TerminalTransparency)
            .expect("transparency row")
            .slider;
        let right_edge = ratatui::layout::Rect::new(track.right() - 1, track.y, 1, 1);
        click(&mut app, &screen, right_edge);
        key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
        key(&mut app, &screen, KeyCode::Left, KeyModifiers::NONE);
        render(&mut terminal, &mut app);
        assert!(screen_contains(&terminal, "99%"));
        let command = if apply { KeyCode::Enter } else { KeyCode::Esc };
        key(&mut app, &screen, command, KeyModifiers::NONE);
        assert_eq!(
            app.terminal_transparency_request.take(),
            apply.then_some(TransparencyUpdate::SetPercent(99))
        );
    }
    open_general(&mut app);
    let Overlay::General(draft) = &mut app.overlay else {
        unreachable!("General dialog just opened");
    };
    draft.transparency = Some(TransparencyDraft::Slider {
        initial: 35,
        current: 35,
    });
    let screen = render(&mut terminal, &mut app);
    key(&mut app, &screen, KeyCode::Up, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.terminal_transparency_request.take(), None);
    Ok(())
}

#[cfg(windows)]
#[test]
fn shell_tabs_offer_profile_setup_instead_of_a_transparency_slider() -> io::Result<()> {
    use crate::app::{TransparencyDraft, TransparencyUpdate};

    let folder = tempfile::tempdir()?;
    let mut app = App::start(
        folder.path().to_path_buf(),
        Settings::at(folder.path().join("config"), folder.path().join("data")),
        None,
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");
    for (state, expected) in [
        (
            TransparencyDraft::Prepare(false),
            Some(TransparencyUpdate::PrepareProfile),
        ),
        (TransparencyDraft::ProfileReady, None),
    ] {
        open_general(&mut app);
        let Overlay::General(draft) = &mut app.overlay else {
            unreachable!("General dialog just opened");
        };
        draft.transparency = Some(state);
        let screen = render(&mut terminal, &mut app);
        assert!(!screen_contains(&terminal, "Flower tab transparency"));
        if expected.is_some() {
            assert!(screen_contains(
                &terminal,
                "Prepare the Flower terminal profile"
            ));
            key(&mut app, &screen, KeyCode::Up, KeyModifiers::NONE);
            key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
        } else {
            assert!(screen_contains(
                &terminal,
                "Open the Flower profile to adjust transparency."
            ));
        }
        key(&mut app, &screen, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.terminal_transparency_request.take(), expected);
    }
    Ok(())
}

#[test]
fn previews_and_persists_the_theme_and_recolors_an_open_document() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let path = root.join("main.rs");
    fs::write(&path, "fn main() {\n    let color = \"test\";\n}\n")?;
    let settings = || Settings::at(root.join("config"), root.join("state"));
    let mut app = App::start(root.to_path_buf(), settings(), Some(&path));
    let mut terminal = Terminal::new(TestBackend::new(110, 26)).expect("test backend initializes");
    let screen = render(&mut terminal, &mut app);
    let keyword = screen.editor_text.as_position();
    assert_eq!(
        terminal.backend().buffer()[keyword].fg,
        Color::Rgb(209, 170, 250)
    );

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    let theme = screen
        .general_fields
        .iter()
        .find(|target| target.field == GeneralField::Theme)
        .unwrap();
    click(&mut app, &screen, theme.next);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Light"));
    assert_eq!(
        terminal.backend().buffer()[Position::ORIGIN].bg,
        Color::Rgb(245, 247, 250)
    );
    assert_eq!(settings().preferences.theme, Theme::Dark);
    click(&mut app, &screen, screen.cancel);
    render(&mut terminal, &mut app);
    assert_eq!(
        terminal.backend().buffer()[keyword].bg,
        Color::Rgb(18, 18, 18)
    );

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    for code in [
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Right,
        KeyCode::Enter,
    ] {
        key(&mut app, &screen, code, KeyModifiers::NONE);
    }
    render(&mut terminal, &mut app);
    let cells = terminal.backend().buffer();
    assert_eq!(cells[keyword].fg, Color::Rgb(101, 53, 134));
    assert_eq!(cells[keyword].bg, Color::Rgb(245, 247, 250));
    assert!(!cells[keyword].modifier.contains(Modifier::UNDERLINED));
    assert_eq!(terminal.backend_mut().get_cursor_position(), Ok(keyword));
    assert_eq!(settings().preferences.theme, Theme::Light);

    open_general(&mut app);
    let screen = render(&mut terminal, &mut app);
    let theme = screen
        .general_fields
        .iter()
        .find(|target| target.field == GeneralField::Theme)
        .expect("theme selector is visible");
    click(&mut app, &screen, theme.next);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Terminal"));
    assert_eq!(
        terminal.backend().buffer()[Position::ORIGIN].bg,
        Color::Reset
    );
    assert_eq!(terminal.backend().buffer()[keyword].bg, Color::Reset);
    assert_eq!(settings().preferences.theme, Theme::Light);
    click(&mut app, &screen, screen.accept);
    assert_eq!(settings().preferences.theme, Theme::Terminal);
    assert_eq!(fs::read_to_string(root.join("config/theme"))?, "terminal\n");
    Ok(())
}

#[test]
fn colors_both_menus_and_their_dialogs_and_scrolls_grouped_shortcuts() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    app.settings.preferences.border_color = BorderColor::Blue;
    let blue = Color::Rgb(121, 177, 250);
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("test backend initializes");
    let screen = Screen::default();

    key(&mut app, &screen, KeyCode::F(10), KeyModifiers::NONE);
    render(&mut terminal, &mut app);
    assert_popup_border(&terminal, blue);
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Char('o'), KeyModifiers::CONTROL);
    render(&mut terminal, &mut app);
    assert_popup_border(&terminal, blue);
    key(&mut app, &screen, KeyCode::Esc, KeyModifiers::NONE);

    key(&mut app, &screen, KeyCode::F(10), KeyModifiers::NONE);
    key(&mut app, &screen, KeyCode::Right, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert_popup_border(&terminal, blue);
    for description in ["Language and appearance", "Browse shortcuts by task"] {
        assert!(!screen_contains(&terminal, description));
    }
    assert_eq!(screen.menu_rows.len(), 3);
    assert_eq!(screen.menu_rows[1].1.height, 1);
    assert_eq!(screen.menu_rows[0].1.bottom(), screen.menu_rows[1].1.y);
    click(&mut app, &screen, screen.menu_rows[1].1);

    let screen = render(&mut terminal, &mut app);
    assert_popup_border(&terminal, blue);
    assert!(screen_contains(&terminal, "Settings › Keyboard Shortcuts"));
    assert!(screen_contains(&terminal, "Close [Esc]"));
    assert!(!screen_contains(&terminal, "Mouse wheel"));
    assert!(screen_contains(&terminal, "Interface"));
    app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: screen.shortcut_rows.x,
            row: screen.shortcut_rows.y,
            modifiers: KeyModifiers::NONE,
        }),
        &screen,
    );
    assert!(matches!(&app.overlay, Overlay::Shortcuts(editor) if editor.top > 0));
    key(&mut app, &screen, KeyCode::End, KeyModifiers::NONE);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Insert a line break"));
    click(&mut app, &screen, screen.cancel);
    assert!(matches!(app.overlay, Overlay::None));
    Ok(())
}

#[test]
fn retries_an_unsaved_preference_without_losing_the_other_choice() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let config = folder.path().join("config");
    let border_file = config.join("border-color");
    fs::create_dir_all(&border_file)?;
    let load = || Settings::at(config.clone(), folder.path().join("state"));
    let mut settings = load();
    let preferences = Preferences {
        language: Language::Spanish,
        border_color: BorderColor::Blue,
        ..Preferences::default()
    };

    assert!(settings.apply(preferences).is_err());
    assert_eq!(settings.preferences, preferences);
    assert_eq!(load().preferences.language, Language::Spanish);
    assert_eq!(load().preferences.border_color, BorderColor::Gray);

    fs::remove_dir(&border_file)?;
    settings.apply(preferences)?;
    assert_eq!(load().preferences, preferences);
    fs::write(border_file, "unknown")?;
    assert_eq!(load().preferences.language, Language::Spanish);
    assert_eq!(load().preferences.border_color, BorderColor::Gray);
    Ok(())
}

#[test]
fn shares_applied_preferences_across_instances_and_preserves_open_drafts() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let project = root.join("project");
    fs::create_dir(&project)?;
    let start = || {
        App::start(
            root.to_path_buf(),
            Settings::at(root.join("config"), root.join("state")),
            Some(&project),
        )
    };
    let mut first = start();
    let mut second = start();
    let mut third = start();
    let screen = Screen::default();
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("test backend initializes");

    open_general(&mut second);
    key(&mut second, &screen, KeyCode::Down, KeyModifiers::NONE);
    key(&mut second, &screen, KeyCode::Right, KeyModifiers::NONE);
    assert!(!first.sync_preferences(true));
    assert_eq!(first.settings.preferences.border_color, BorderColor::Gray);

    open_general(&mut first);
    for code in [
        KeyCode::Right,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Right,
        KeyCode::Up,
        KeyCode::Right,
        KeyCode::Enter,
    ] {
        key(&mut first, &screen, code, KeyModifiers::NONE);
    }
    assert!(second.sync_preferences(false));
    assert!(third.sync_preferences(false));
    let right = render(&mut terminal, &mut third);
    assert_eq!(right.editor.right(), right.explorer.x);
    assert_eq!(third.language(), Language::Spanish);
    assert_eq!(third.settings.preferences.theme, Theme::Light);
    assert!(matches!(
        &second.overlay,
        Overlay::General(draft)
            if draft.preferences.border_color == BorderColor::Pink
                && draft.preferences.explorer_side == ExplorerSide::Right
                && draft.preferences.language == Language::Spanish
                && draft.preferences.theme == Theme::Light
    ));
    assert_eq!(second.settings.preferences.border_color, BorderColor::Gray);

    third.choose_menu_item(MenuItem::Editing);
    for code in [KeyCode::Down, KeyCode::Char(' '), KeyCode::Enter] {
        key(&mut third, &screen, code, KeyModifiers::NONE);
    }
    // Apply the older dialog before its automatic refresh. It must not reset
    // the line-number preference just saved by the third instance.
    key(&mut second, &screen, KeyCode::Enter, KeyModifiers::NONE);
    assert!(first.sync_preferences(true));
    assert!(third.sync_preferences(true));
    for app in [&first, &second, &third, &start()] {
        let settings = app.settings.preferences;
        assert_eq!(settings.language, Language::Spanish);
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.explorer_side, ExplorerSide::Right);
        assert_eq!(settings.border_color, BorderColor::Pink);
        assert!(!settings.editing.enabled(EditingOption::LineNumbers));
    }
    Ok(())
}

fn open_general(app: &mut App) {
    for code in [KeyCode::F(10), KeyCode::Right, KeyCode::Enter] {
        key(app, &Screen::default(), code, KeyModifiers::NONE);
    }
}

fn general_next(screen: &Screen, field: GeneralField) -> ratatui::layout::Rect {
    screen
        .general_fields
        .iter()
        .find(|target| target.field == field)
        .expect("field is visible")
        .next
}

fn assert_popup_border(terminal: &Terminal<TestBackend>, color: Color) {
    let corner = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .find(|cell| cell.symbol() == "╭")
        .expect("the popup has a rounded border");
    assert_eq!(corner.fg, color);
}
