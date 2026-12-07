//! Verifies mouse events are encoded for the terminal protocols used by child apps.

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use vt100::{MouseProtocolEncoding, MouseProtocolMode};

use super::{mouse_bytes, reports_mouse_event};

#[test]
fn encodes_sgr_wheel_coordinates_and_modifiers() {
    let event = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 8,
        row: 4,
        modifiers: KeyModifiers::SHIFT | KeyModifiers::CONTROL,
    };

    assert_eq!(
        mouse_bytes(
            event,
            3,
            2,
            MouseProtocolMode::PressRelease,
            MouseProtocolEncoding::Sgr,
        ),
        Some(b"\x1b[<84;3;2M".to_vec())
    );
}

#[test]
fn encodes_legacy_release_and_rejects_coordinates_outside_its_range() {
    let event = MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    };

    assert_eq!(
        mouse_bytes(
            event,
            4,
            2,
            MouseProtocolMode::PressRelease,
            MouseProtocolEncoding::Default,
        ),
        Some(vec![0x1b, b'[', b'M', b'#', b'$', b'"'])
    );
    assert_eq!(
        mouse_bytes(
            event,
            224,
            2,
            MouseProtocolMode::PressRelease,
            MouseProtocolEncoding::Default,
        ),
        None
    );
}

#[test]
fn encodes_utf8_coordinates_and_only_reports_requested_motion() {
    let wheel = MouseEvent {
        kind: MouseEventKind::ScrollRight,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        mouse_bytes(
            wheel,
            224,
            3,
            MouseProtocolMode::Press,
            MouseProtocolEncoding::Utf8,
        ),
        Some(vec![0x1b, b'[', b'M', b'c', 0xc4, 0x80, b'#'])
    );

    let movement = MouseEvent {
        kind: MouseEventKind::Moved,
        ..wheel
    };
    assert_eq!(
        mouse_bytes(
            movement,
            2,
            3,
            MouseProtocolMode::ButtonMotion,
            MouseProtocolEncoding::Sgr,
        ),
        None
    );
    assert_eq!(
        mouse_bytes(
            movement,
            2,
            3,
            MouseProtocolMode::AnyMotion,
            MouseProtocolEncoding::Sgr,
        ),
        Some(b"\x1b[<35;2;3M".to_vec())
    );
}

#[test]
fn releases_are_omitted_in_press_only_mode() {
    let event = MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Right),
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        mouse_bytes(
            event,
            1,
            1,
            MouseProtocolMode::Press,
            MouseProtocolEncoding::Sgr,
        ),
        None
    );
}

#[test]
fn terminal_parser_keeps_mouse_modes_enabled_on_the_alternate_screen() {
    let mut parser = vt100::Parser::default();
    parser.process(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h");

    assert!(parser.screen().alternate_screen());
    assert_eq!(
        parser.screen().mouse_protocol_mode(),
        MouseProtocolMode::PressRelease
    );
    assert_eq!(
        parser.screen().mouse_protocol_encoding(),
        MouseProtocolEncoding::Sgr
    );
}

#[test]
fn forwards_only_mouse_events_requested_by_the_child() {
    assert!(reports_mouse_event(
        MouseProtocolMode::PressRelease,
        MouseEventKind::ScrollUp
    ));
    assert!(!reports_mouse_event(
        MouseProtocolMode::PressRelease,
        MouseEventKind::Moved
    ));
    assert!(reports_mouse_event(
        MouseProtocolMode::AnyMotion,
        MouseEventKind::Moved
    ));
    assert!(!reports_mouse_event(
        MouseProtocolMode::None,
        MouseEventKind::Down(MouseButton::Left)
    ));
}
