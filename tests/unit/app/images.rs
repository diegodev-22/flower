//! Covers the image viewer through file opening, rendering, and session restore.

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use ratatui::{Terminal, backend::TestBackend, layout::Position, style::Color};

use super::{App, Command, Settings, click, key, mouse, render, screen_contains};

#[test]
fn renders_a_transparent_png_from_the_explorer_and_keeps_it_read_only() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let project = temp.path().join("project");
    fs::create_dir(&project)?;
    let image = project.join("preview.PNG");
    RgbaImage::from_fn(12, 6, |x, _| {
        if x < 6 {
            Rgba([224, 36, 48, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    })
    .save_with_format(&image, ImageFormat::Png)
    .map_err(io::Error::other)?;
    let original = fs::read(&image)?;
    let settings = Settings::at(temp.path().join("config"), temp.path().join("state"));
    let mut app = App::start(project.clone(), settings, Some(&project));
    let mut terminal = Terminal::new(TestBackend::new(104, 26)).expect("test terminal");

    let screen = render(&mut terminal, &mut app);
    click(&mut app, &screen, screen.explorer_rows);
    finish_image_load(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert_eq!(app.current_path(), Some(image.canonicalize()?.as_path()));
    assert!(screen.editor_text.is_empty());
    assert!(screen_contains(&terminal, "PNG · 12 × 6 px"));

    let buffer = terminal.backend().buffer();
    let image_cells: Vec<_> = buffer
        .content
        .iter()
        .filter(|cell| cell.symbol() == "▀")
        .collect();
    assert!(
        image_cells
            .iter()
            .any(|cell| cell.fg == Color::Rgb(224, 36, 48))
    );
    assert!(
        image_cells
            .iter()
            .any(|cell| cell.fg == Color::Rgb(18, 18, 18))
    );

    app.settings.preferences.theme = crate::settings::Theme::Light;
    let screen = render(&mut terminal, &mut app);
    assert!(
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .any(|cell| { cell.symbol() == "▀" && cell.fg == Color::Rgb(245, 247, 250) })
    );
    let editor = screen.editor_views[0].area;
    mouse(
        &mut app,
        &screen,
        MouseEventKind::Down(MouseButton::Left),
        Position::new(editor.x + editor.width / 2, editor.y + editor.height / 2),
    );
    key(&mut app, &screen, KeyCode::Char('a'), KeyModifiers::NONE);
    app.handle(Event::Paste("not an edit".into()), &screen);
    key(&mut app, &screen, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(!app.active_tab().unwrap().is_dirty());
    assert_eq!(fs::read(image)?, original);
    key(&mut app, &screen, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert!(app.tabs.is_empty());
    Ok(())
}

#[test]
fn image_tabs_recover_from_invalid_content_and_restore_from_the_session() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("photo.jpg");
    fs::write(&path, "incomplete")?;
    let settings = || Settings::at(temp.path().join("config"), temp.path().join("state"));
    let mut app = App::start(temp.path().into(), settings(), None);
    let mut terminal = Terminal::new(TestBackend::new(104, 26)).expect("test terminal");
    app.command(Command::OpenFile);
    app.accept_path_picker_selection(Command::OpenFile, path.clone());
    finish_image_load(&mut app);
    render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "Cannot preview image"));

    RgbImage::from_pixel(18, 12, Rgb([30, 120, 225]))
        .save_with_format(&path, ImageFormat::Jpeg)
        .map_err(io::Error::other)?;
    app.refresh();
    finish_image_load(&mut app);
    let screen = render(&mut terminal, &mut app);
    assert!(screen_contains(&terminal, "JPEG · 18 × 12 px"));
    click(&mut app, &screen, screen.editor_split_button);
    let split = render(&mut terminal, &mut app);
    assert_eq!(split.editor_views.len(), 2);
    assert!(split.editor_views.iter().all(|view| view.text.is_empty()));
    app.checkpoint_workspace();
    drop(app);

    let mut restored = App::start(temp.path().into(), settings(), None);
    finish_image_load(&mut restored);
    let screen = render(&mut terminal, &mut restored);
    assert_eq!(
        restored.current_path(),
        Some(path.canonicalize()?.as_path())
    );
    assert_eq!(screen.editor_views.len(), 2);
    for view in screen.editor_views {
        let area = view.area;
        let center = Position::new(area.x + area.width / 2, area.y + area.height / 2);
        assert_eq!(terminal.backend().buffer()[center].symbol(), "▀");
    }
    Ok(())
}

fn finish_image_load(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(5);
    app.update_images();
    while app.images_busy() {
        assert!(Instant::now() < deadline, "image worker timed out");
        thread::sleep(Duration::from_millis(1));
        app.update_images();
    }
}
