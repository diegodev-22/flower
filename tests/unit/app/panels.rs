//! Checks that both lower panels use their own column and drag targets.

use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend};

use super::{App, Settings, click, mouse, render};
use crate::app::GitAction;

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

    let start = screen.console_grid_divider.as_position();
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

    let expand = |screen: &crate::ui::Screen| {
        screen
            .git_buttons
            .iter()
            .find(|(action, _)| *action == GitAction::Expand)
            .expect("Git panel has an expand button")
            .1
    };
    click(&mut app, &resized, expand(&resized));
    let expanded = render(&mut terminal, &mut app);
    assert!(expanded.explorer.is_empty());
    assert_eq!(expanded.git_panel.y, 1);
    assert_eq!(expanded.terminal_panel, resized.terminal_panel);
    click(&mut app, &expanded, expand(&expanded));
    let restored = render(&mut terminal, &mut app);
    assert_eq!(restored.git_panel, screen.git_panel);

    terminal.backend_mut().resize(5, 4);
    let narrow = render(&mut terminal, &mut app);
    assert!(narrow.git_panel.is_empty());
    assert!(narrow.terminal_panel.is_empty());
    Ok(())
}
