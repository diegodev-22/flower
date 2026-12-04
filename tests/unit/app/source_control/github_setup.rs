//! Checks the localized recovery path after a GitHub CLI launch fails.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};

use super::*;
use crate::{i18n::Language, ui};

#[test]
fn offers_copyable_installation_instructions_when_github_cli_is_missing() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let mut app = App::new(folder.path().to_path_buf());
    app.settings.preferences.language = Language::Spanish;
    let (send, completion) = mpsc::channel();
    send.send(Completion {
        operation: Some(Err(CommandError::GithubCliMissing)),
        snapshot: None,
    })
    .expect("Git job completion receiver exists");
    app.git.job = Some(Job {
        context: folder.path().to_path_buf(),
        operation: Some(GitAction::GithubAccount),
        include_details: true,
        completion,
    });
    assert!(app.poll_source_control());
    assert!(matches!(
        &app.overlay,
        Overlay::Git(dialog) if matches!(dialog.as_ref(), GitDialog::GithubSetup { .. })
    ));

    let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("test backend initializes");
    let mut screen = ui::Screen::default();
    terminal
        .draw(|frame| screen = ui::draw(frame, &mut app, true))
        .expect("test backend renders");
    let text = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(text.contains("Configurar GitHub CLI"));
    assert!(text.contains("No se encuentra GitHub CLI"));
    assert!(text.contains(GITHUB_CLI_INSTALL));
    assert!(text.contains("Cerrar [Esc]"));
    assert!(!screen.accept.is_empty());

    app.handle(
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        &screen,
    );
    assert!(matches!(app.overlay, Overlay::None));
    assert_eq!(
        app.clipboard.read().expect("instructions copied"),
        GITHUB_CLI_INSTALL
    );
    app.git_action(GitAction::Output);
    assert!(matches!(
        &app.overlay,
        Overlay::Git(dialog) if matches!(dialog.as_ref(), GitDialog::GithubSetup { .. })
    ));
    Ok(())
}
