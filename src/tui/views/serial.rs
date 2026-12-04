//! Serial console: terminal view (with scrollback) and interactive mode.

use crate::serial::console::{MIN_COLS, MIN_ROWS};
use crate::tui::app::{ActiveView, App};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use std::num::NonZeroU16;

pub(crate) fn render_serial_view(frame: &mut Frame, app: &App, area: Rect, interactive: bool) {
    let Some(vm) = app.vms.get(app.selected_index) else {
        return;
    };
    let inner_w = area.width.saturating_sub(2).max(1);
    let inner_h = area.height.saturating_sub(2).max(1);

    let mut term = vm.serial.terminal();
    // Match the emulated screen to the view, but never below what serial guests
    // assume (80x24); larger guests output is cropped rather than re-wrapped.
    let rows = inner_h.max(MIN_ROWS);
    let cols = inner_w.max(MIN_COLS);
    if term.screen().size() != (nz(rows), nz(cols)) {
        term.set_size(nz(rows), nz(cols));
    }

    // Interactive mode always shows the live screen.
    let requested = if interactive { 0 } else { app.serial_scroll };
    term.screen_mut().set_scrollback(requested as usize);
    let screen = term.screen();
    let scroll = screen.scrollback(); // clamped to available history
    app.serial_scroll_max
        .set(screen.scrollback_len().min(u16::MAX as usize) as u16);
    app.serial_page.set(inner_h);

    // If the screen is taller than the view, keep the cursor row visible.
    let (cur_row, cur_col) = screen.cursor_position();
    let top = (cur_row + 1)
        .saturating_sub(inner_h)
        .min(rows - inner_h.min(rows));
    let top = if scroll > 0 { 0 } else { top };
    let lines: Vec<Line> = (top..(top + inner_h).min(rows))
        .map(|r| render_row(screen, r, inner_w.min(cols)))
        .collect();

    let size_tag = format!("{}x{}", cols, rows);
    let (title, border_color) = if interactive {
        (
            format!(
                " Serial: [{}] {} (INTERACTIVE - 'Ctrl-]' or 'F12' to return) ",
                vm.config.name, size_tag
            ),
            Color::Red,
        )
    } else {
        let scrolled = if scroll > 0 {
            format!(" [history -{} - End: follow]", scroll)
        } else {
            String::new()
        };
        (
            format!(
                " Serial: [{}] {} (VIEW - 'i': interactive, ↑↓/PgUp/PgDn: history, 'c': clear, 'Esc': back){} ",
                vm.config.name, size_tag, scrolled
            ),
            Color::Green,
        )
    };
    let show_cursor = interactive && !screen.hide_cursor() && cur_row >= top;
    drop(term);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(border_color));
    frame.render_widget(Paragraph::new(lines).block(block), area);

    if show_cursor && cur_row - top < inner_h && cur_col < inner_w {
        frame.set_cursor_position(Position::new(
            area.x + 1 + cur_col,
            area.y + 1 + cur_row - top,
        ));
    }
}

fn nz(v: u16) -> NonZeroU16 {
    NonZeroU16::new(v).unwrap_or(NonZeroU16::MIN)
}

/// Convert one emulator row into styled spans, merging runs of equal style.
fn render_row(screen: &vt100::Screen, row: u16, width: u16) -> Line<'static> {
    let mut spans: Vec<Span> = Vec::new();
    let mut text = String::new();
    let mut style = Style::default();
    for col in 0..width {
        let Some(cell) = screen.cell(row, col) else {
            break;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let cell_style = cell_style(cell);
        if cell_style != style && !text.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut text), style));
        }
        style = cell_style;
        if cell.has_contents() {
            text.push_str(cell.contents());
        } else {
            text.push(' ');
        }
    }
    if !text.is_empty() {
        if matches!(style.bg, None | Some(Color::Reset))
            && !style.add_modifier.contains(Modifier::REVERSED)
        {
            let trimmed_len = text.trim_end_matches(' ').len();
            text.truncate(trimmed_len);
        }
        if !text.is_empty() {
            spans.push(Span::styled(text, style));
        }
    }
    Line::from(spans)
}

fn cell_style(cell: &vt100::Cell) -> Style {
    let color = |c: vt100::Color| match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    };
    let mut style = Style::default()
        .fg(color(cell.fgcolor()))
        .bg(color(cell.bgcolor()));
    for (on, m) in [
        (cell.bold(), Modifier::BOLD),
        (cell.dim(), Modifier::DIM),
        (cell.italic(), Modifier::ITALIC),
        (cell.underline(), Modifier::UNDERLINED),
        (cell.inverse(), Modifier::REVERSED),
    ] {
        if on {
            style = style.add_modifier(m);
        }
    }
    style
}

pub(crate) async fn handle_serial_view_keys(app: &mut App, key: KeyEvent) {
    let max = app.serial_scroll_max.get();
    let page = app.serial_page.get();
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => {
            app.serial_scroll = app.serial_scroll.saturating_add(1).min(max)
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.serial_scroll = app.serial_scroll.saturating_sub(1)
        }
        KeyCode::PageUp => app.serial_scroll = app.serial_scroll.saturating_add(page).min(max),
        KeyCode::PageDown => app.serial_scroll = app.serial_scroll.saturating_sub(page),
        KeyCode::Home | KeyCode::Char('g') => app.serial_scroll = max,
        KeyCode::End | KeyCode::Char('G') => app.serial_scroll = 0,
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('v') => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Char('i') => {
            app.active_view = ActiveView::InteractiveConsole;
        }
        KeyCode::Char('c') => {
            if let Some(vm) = app.vms.get_mut(app.selected_index) {
                vm.serial.clear();
                app.serial_scroll = 0;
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
        let bytes = encode_key(&key, vm.serial.application_cursor());
        if !bytes.is_empty() {
            let _ = vm.serial.write_bytes(&bytes).await;
        }
    }
}

/// Translate a key press into the bytes a VT100/xterm-style terminal would send.
fn encode_key(key: &KeyEvent, application_cursor: bool) -> Vec<u8> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let cursor = |c: u8| {
        if application_cursor {
            vec![0x1b, b'O', c]
        } else {
            vec![0x1b, b'[', c]
        }
    };
    let mut bytes = match key.code {
        KeyCode::Char(c) if ctrl => match c {
            ' ' | '@' | '2' => vec![0],
            'a'..='z' => vec![c as u8 - b'a' + 1],
            'A'..='Z' => vec![c as u8 - b'A' + 1],
            '[' | '3' => vec![0x1b],
            '\\' | '4' => vec![0x1c],
            '^' | '6' => vec![0x1e],
            '_' | '7' => vec![0x1f],
            '?' | '8' => vec![0x7f],
            _ => c.to_string().into_bytes(),
        },
        KeyCode::Char(c) => c.to_string().into_bytes(),
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => cursor(b'A'),
        KeyCode::Down => cursor(b'B'),
        KeyCode::Right => cursor(b'C'),
        KeyCode::Left => cursor(b'D'),
        KeyCode::Home => cursor(b'H'),
        KeyCode::End => cursor(b'F'),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::F(n @ 1..=4) => vec![0x1b, b'O', b'P' + (n - 1)],
        KeyCode::F(n @ 5..=11) => {
            let code = [15, 17, 18, 19, 20, 21, 23][(n - 5) as usize];
            format!("\x1b[{}~", code).into_bytes()
        }
        _ => vec![],
    };
    // Meta/Alt: ESC prefix, as xterm does by default.
    if alt && !bytes.is_empty() {
        bytes.insert(0, 0x1b);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    #[test]
    fn test_encode_key() {
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        assert_eq!(
            encode_key(&key(KeyCode::Char('x'), ctrl), false),
            vec![0x18]
        ); // GRUB: boot
        assert_eq!(
            encode_key(&key(KeyCode::Char('c'), ctrl), false),
            vec![0x03]
        );
        assert_eq!(
            encode_key(&key(KeyCode::Char('é'), none), false),
            "é".as_bytes()
        );
        assert_eq!(encode_key(&key(KeyCode::Up, none), false), b"\x1b[A");
        assert_eq!(encode_key(&key(KeyCode::Up, none), true), b"\x1bOA");
        assert_eq!(encode_key(&key(KeyCode::F(10), none), false), b"\x1b[21~"); // GRUB: boot
        assert_eq!(encode_key(&key(KeyCode::F(1), none), false), b"\x1bOP");
        assert_eq!(encode_key(&key(KeyCode::Delete, none), false), b"\x1b[3~");
        assert_eq!(
            encode_key(&key(KeyCode::Char('b'), KeyModifiers::ALT), false),
            b"\x1bb"
        );
    }

    #[test]
    fn test_render_row_styles() {
        let mut p = vt100::Parser::new(nz(2), nz(10), 0);
        p.process(b"ab\x1b[7mSEL\x1b[0mz");
        let line = render_row(p.screen(), 0, 10);
        let texts: Vec<&str> = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(texts, vec!["ab", "SEL", "z"]);
        assert!(line.spans[1]
            .style
            .add_modifier
            .contains(Modifier::REVERSED));
    }
}
