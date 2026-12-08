//! Checks theme contrast for text and semantic colors on their actual surfaces.

use super::*;

#[test]
fn fixed_palettes_keep_text_legible_across_editor_and_workbench_surfaces() {
    for theme in [Theme::Dark, Theme::Light] {
        let palette = theme.palette();
        for surface in [palette.background, palette.pane, palette.bar] {
            for foreground in [
                palette.text,
                palette.muted,
                palette.warning,
                palette.added,
                palette.removed,
                palette.modified,
                palette.git_author,
            ] {
                assert_contrast(theme, foreground, surface, 4.5);
            }
        }
        for accent in [palette.accent, palette.muted] {
            assert_contrast(theme, palette.ink, accent, 4.5);
        }
        for border in palette.borders {
            assert_contrast(theme, border, palette.pane, 4.5);
        }
        for surface in [
            palette.background,
            palette.diff_added.bg.expect("addition background"),
            palette.diff_removed.bg.expect("removal background"),
        ] {
            for foreground in palette.syntax {
                assert_contrast(theme, foreground, surface, 4.5);
            }
        }
        assert_contrast(theme, palette.selection_text, palette.selection, 4.5);
        assert_contrast(theme, palette.selection, palette.background, 3.0);
        assert_eq!(palette.selection, Color::Rgb(118, 118, 118));
        assert_ne!(
            palette.selected_surface(palette.canvas(), true),
            palette.canvas()
        );
        assert_eq!(
            palette.selected_text(),
            Style::new()
                .fg(palette.selection_text)
                .bg(palette.selection)
        );
        for index in 0..16 {
            let foreground = palette
                .console(vt100::Color::Idx(index), vt100::Color::Default)
                .fg
                .expect("terminal foreground");
            assert_contrast(theme, foreground, palette.background, 4.5);
        }
        let console = palette.console(vt100::Color::Default, vt100::Color::Default);
        assert_eq!(console, palette.canvas());
        for diff in [palette.diff_added, palette.diff_removed] {
            assert_contrast(
                theme,
                diff.fg.expect("diff foreground"),
                diff.bg.expect("diff background"),
                4.5,
            );
        }
        assert_contrast(theme, palette.scroll_thumb, palette.background, 3.0);
    }
}

#[test]
fn terminal_palette_inherits_default_colors_and_uses_terminal_ansi_colors() {
    let palette = Theme::Terminal.palette();

    assert_eq!(palette.background, Color::Reset);
    assert_eq!(palette.pane, Color::Reset);
    assert_eq!(palette.bar, Color::Reset);
    assert_eq!(palette.text, Color::Reset);
    assert_eq!(
        palette.canvas(),
        Style::new().fg(Color::Reset).bg(Color::Reset)
    );
    assert_eq!(
        palette.console(vt100::Color::Default, vt100::Color::Default),
        palette.canvas()
    );
    for index in 0..16 {
        assert_eq!(
            palette
                .console(vt100::Color::Idx(index), vt100::Color::Default)
                .fg,
            Some(Color::Indexed(index))
        );
    }
    assert_eq!(
        palette.selected_text(),
        Style::new()
            .fg(Color::Reset)
            .bg(Color::Reset)
            .add_modifier(Modifier::REVERSED)
    );
    assert!(
        palette
            .selected_surface(palette.canvas(), true)
            .add_modifier
            .contains(Modifier::REVERSED)
    );
    assert_eq!(
        palette.selected_surface(palette.canvas(), false),
        palette.canvas()
    );
    let pink = palette.border(BorderColor::Pink);
    assert_eq!(
        palette.border_button(pink),
        Style::new().fg(Color::Black).bg(pink)
    );
    let blue = palette.border(BorderColor::Blue);
    assert_eq!(
        palette.border_button(blue),
        Style::new().fg(Color::White).bg(blue)
    );
}

#[test]
fn fixed_theme_action_buttons_keep_their_paired_foreground() {
    for theme in [Theme::Dark, Theme::Light] {
        let palette = theme.palette();
        let pink = palette.border(BorderColor::Pink);
        assert_eq!(
            palette.border_button(pink),
            Style::new().fg(palette.ink).bg(pink)
        );
    }
}

fn assert_contrast(theme: Theme, foreground: Color, background: Color, minimum: f64) {
    let (first, second) = (luminance(foreground), luminance(background));
    let ratio = (first.max(second) + 0.05) / (first.min(second) + 0.05);
    assert!(
        ratio >= minimum,
        "{theme:?}: {foreground:?} on {background:?} has contrast {ratio:.2}:1, expected {minimum}:1",
    );
}

fn luminance(color: Color) -> f64 {
    let (r, g, b) = match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::White => (255, 255, 255),
        Color::Black => (0, 0, 0),
        _ => panic!("theme palette should not depend on terminal defaults"),
    };
    let linear = |component| {
        let value = f64::from(component) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(r) * 0.2126 + linear(g) * 0.7152 + linear(b) * 0.0722
}
