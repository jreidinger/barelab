//! Serial console: read-only log viewer and interactive console.

use crate::tui::app::{ActiveView, App};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};

pub(crate) fn render_serial_view(frame: &mut Frame, app: &App, area: Rect, interactive: bool) {
    let vm_name = app
        .vms
        .get(app.selected_index)
        .map(|v| v.config.name.as_str())
        .unwrap_or("None");

    let (title, border_color) = if interactive {
        (
            format!(
                " Serial Console: [{}] (INTERACTIVE MODE - Press 'Ctrl-]' or 'F12' to Return) ",
                vm_name
            ),
            Color::Red,
        )
    } else {
        (
            format!(
                " Serial Console: [{}] (VIEW MODE - 'i': Interactive, 'Esc': Return) ",
                vm_name
            ),
            Color::Green,
        )
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .style(Style::default().fg(border_color));

    let lines = if let Some(vm) = app.vms.get(app.selected_index) {
        vm.serial.get_lines().into_iter().map(Line::from).collect()
    } else {
        vec![]
    };

    let p = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    frame.render_widget(p, area);
}

pub(crate) async fn handle_serial_view_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('v') => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Char('i') => {
            app.active_view = ActiveView::InteractiveConsole;
        }
        KeyCode::Char('c') => {
            if let Some(vm) = app.vms.get_mut(app.selected_index) {
                vm.serial.clear();
            }
        }
        _ => {}
    }
}

pub(crate) async fn handle_interactive_keys(app: &mut App, key: KeyEvent) {
    // Intercept escape combinations:
    // - '\x1d' (ASCII 29 - the raw byte sent by terminal on Ctrl-])
    // - KeyCode::Char(']') with CONTROL
    // - KeyCode::Char('5') with CONTROL (standard ASCII 29 alias on non-US keyboards)
    // - KeyCode::F(12) (failsafe single-key escape that works on every keyboard layout)
    let is_escape = key.code == KeyCode::Char('\x1d')
        || (key.code == KeyCode::Char(']') && key.modifiers.contains(KeyModifiers::CONTROL))
        || (key.code == KeyCode::Char('5') && key.modifiers.contains(KeyModifiers::CONTROL))
        || key.code == KeyCode::F(12);

    if is_escape {
        app.active_view = ActiveView::FleetDashboard;
        return;
    }

    if let Some(vm) = app.vms.get_mut(app.selected_index) {
        let bytes: Vec<u8> = match key.code {
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    let b = (c as u8).to_ascii_lowercase();
                    if b.is_ascii_lowercase() {
                        vec![b - b'a' + 1]
                    } else {
                        vec![c as u8]
                    }
                } else {
                    let mut b = [0u8; 4];
                    c.encode_utf8(&mut b).as_bytes().to_vec()
                }
            }
            KeyCode::Enter => vec![b'\r'],
            KeyCode::Backspace => vec![0x7f],
            KeyCode::Tab => vec![b'\t'],
            KeyCode::Esc => vec![0x1b],
            KeyCode::Up => b"\x1b[A".to_vec(),
            KeyCode::Down => b"\x1b[B".to_vec(),
            KeyCode::Right => b"\x1b[C".to_vec(),
            KeyCode::Left => b"\x1b[D".to_vec(),
            _ => vec![],
        };

        if !bytes.is_empty() {
            let _ = vm.serial.write_bytes(&bytes).await;
        }
    }
}
