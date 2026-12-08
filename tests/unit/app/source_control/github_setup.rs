//! Checks the localized recovery path after a GitHub CLI launch fails.
//!
//! The setup overlay and copy actions are checked without installing GitHub
//! CLI or signing in to an account.

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};

use super::*;
use crate::{i18n::Language, ui};

#[test]
fn guides_users_through_installation_and_sign_in_when_github_cli_is_missing() -> std::io::Result<()>
{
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
    let (screen, text) = render(&mut terminal, &mut app);
    let login = "gh auth login --hostname github.com --web";
    assert!(text.contains("Configurar GitHub CLI"));
    assert!(text.contains("No se encuentra GitHub CLI"));
    assert!(text.contains(GITHUB_CLI_INSTALL));
    assert!(text.contains(login));
    assert!(text.contains("Tras instalarlo"));
    assert!(text.contains("Termina en el navegador y vuelve a abrir Flower."));
    let install_label = if cfg!(windows) {
        "Copiar instalación"
    } else {
        "Copiar enlace de instalación"
    };
    assert!(text.contains(&format!("{install_label} [1]")));
    assert!(text.contains("Copiar inicio de sesión [2]"));
    assert!(text.contains("Cerrar [Esc]"));

    click(&mut app, &screen, GithubSetupAction::CopyInstall);
    assert_eq!(
        app.clipboard.read().expect("instructions copied"),
        GITHUB_CLI_INSTALL
    );
    let (screen, text) = render(&mut terminal, &mut app);
    assert!(text.contains("de instalación copiado"));
    assert!(text.contains(login));
    click(&mut app, &screen, GithubSetupAction::CopySignIn);
    assert_eq!(app.clipboard.read().expect("sign-in command copied"), login);
    let (screen, text) = render(&mut terminal, &mut app);
    assert!(text.contains("Comando de inicio de sesión copiado"));
    assert!(text.contains(GITHUB_CLI_INSTALL));

    key(&mut app, &screen, KeyCode::Enter);
    assert_eq!(
        app.clipboard.read().expect("Enter copied install step"),
        GITHUB_CLI_INSTALL
    );
    key(&mut app, &screen, KeyCode::Char('2'));
    assert_eq!(app.clipboard.read().expect("2 copied sign-in step"), login);
    key(&mut app, &screen, KeyCode::Esc);
    assert!(matches!(app.overlay, Overlay::None));
    app.git_action(GitAction::Output);
    terminal.backend_mut().resize(60, 18);
    let (screen, text) = render(&mut terminal, &mut app);
    assert!(text.contains(login));
    assert!(text.contains("Termina en el navegador y vuelve a abrir Flower."));
    assert!(!text.contains("Comando de inicio de sesión copiado"));
    click(&mut app, &screen, GithubSetupAction::Close);
    assert!(matches!(app.overlay, Overlay::None));
    Ok(())
}

fn render(terminal: &mut Terminal<TestBackend>, app: &mut App) -> (ui::Screen, String) {
    let mut screen = ui::Screen::default();
    terminal
        .draw(|frame| screen = ui::draw(frame, app, true, false))
        .expect("test backend renders");
    let text = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    (screen, text)
}

fn click(app: &mut App, screen: &ui::Screen, action: GithubSetupAction) {
    let (_, hit) = screen
        .github_setup_buttons
        .iter()
        .find(|(button, _)| *button == action)
        .expect("setup button is visible");
    app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: hit.x,
            row: hit.y,
            modifiers: KeyModifiers::NONE,
        }),
        screen,
    );
}

fn key(app: &mut App, screen: &ui::Screen, code: KeyCode) {
    app.handle(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), screen);
}
