//! Popups over the dashboard: NIC link toggle and QEMU command inspector.

use crate::tui::app::{ActiveView, App};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

pub(crate) fn render_nic_toggle_popup(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(vm) = app.vms.get(app.selected_index) {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" Toggle Network Link: [{}] ", vm.config.name))
            .style(Style::default().fg(Color::Yellow));

        // Centered dialog box
        let popup_width = 60.min(area.width);
        let popup_height = (vm.config.networks.len() as u16 + 6).min(area.height);
        let popup_x = (area.width.saturating_sub(popup_width)) / 2;
        let popup_y = (area.height.saturating_sub(popup_height)) / 2;
        let popup_area = Rect::new(popup_x, popup_y, popup_width, popup_height);

        frame.render_widget(Clear, popup_area);

        let mut lines = Vec::new();
        lines.push(Line::from(Span::styled(
            "Select NIC to toggle link state (UP/DOWN):",
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(""));

        for (i, net) in vm.config.networks.iter().enumerate() {
            let is_sel = i == app.nic_popup_selected;
            let prefix = if is_sel { "▶ " } else { "  " };

            let nic_id = format!("nic{}", i);
            let is_up = !vm.nic_down.contains(&nic_id);
            let state_str = if is_up { "UP" } else { "DOWN" };
            let state_color = if is_up { Color::Green } else { Color::Red };

            let port_forward_note = if i == 0 && !vm.config.port_forwards.is_empty() {
                " [holds port forwards]"
            } else {
                ""
            };

            let row_line = Line::from(vec![
                Span::styled(
                    prefix,
                    if is_sel {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::DarkGray)
                    },
                ),
                Span::styled(
                    format!("{:<6} ({})", nic_id, net.model),
                    if is_sel {
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Gray)
                    },
                ),
                Span::raw(" : [ "),
                Span::styled(
                    state_str,
                    Style::default()
                        .fg(state_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" ]"),
                Span::styled(port_forward_note, Style::default().fg(Color::Yellow)),
            ]);
            lines.push(row_line);
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "[Enter/Space] Toggle Link   [Esc] Cancel",
            Style::default().fg(Color::DarkGray),
        )));

        let p = Paragraph::new(lines).block(block);
        frame.render_widget(p, popup_area);
    }
}

pub(crate) fn render_command_inspect_popup(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(vm) = app.vms.get(app.selected_index) {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" Full QEMU Command: [{}] ", vm.config.name))
            .style(Style::default().fg(Color::Cyan));

        let popup_width = 110.min(area.width.saturating_sub(4)).max(20);
        let popup_height = 20.min(area.height.saturating_sub(4)).max(6);
        let popup_x = (area.width.saturating_sub(popup_width)) / 2;
        let popup_y = (area.height.saturating_sub(popup_height)) / 2;
        let popup_area = Rect::new(popup_x, popup_y, popup_width, popup_height);

        frame.render_widget(Clear, popup_area);

        let qemu_cmd = app.cmd_inspect_text.as_deref().unwrap_or("");

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(3),    // Command text
                Constraint::Length(1), // Footer hint
            ])
            .margin(1)
            .split(popup_area);

        let cmd_p = Paragraph::new(qemu_cmd)
            .style(Style::default().fg(Color::White))
            .scroll((app.cmd_inspect_scroll, 0))
            .wrap(Wrap { trim: false });

        let hint_text = if app.cmd_inspect_scroll > 0 {
            format!(
                "[↑/↓/PgUp/PgDn] Scroll (+{})   [Esc/o] Close",
                app.cmd_inspect_scroll
            )
        } else {
            "[↑/↓/PgUp/PgDn] Scroll   [Esc/o] Close".to_string()
        };
        let hint_p = Paragraph::new(Span::styled(hint_text, Style::default().fg(Color::Yellow)));

        let outer_p = Paragraph::new("").block(block);
        frame.render_widget(outer_p, popup_area);
        frame.render_widget(cmd_p, chunks[0]);
        frame.render_widget(hint_p, chunks[1]);
    }
}

pub(crate) async fn handle_nic_toggle_popup_keys(app: &mut App, key: KeyEvent) {
    let nic_count = if let Some(vm) = app.vms.get(app.selected_index) {
        vm.config.networks.len()
    } else {
        0
    };

    if nic_count == 0 {
        app.active_view = ActiveView::FleetDashboard;
        return;
    }

    match key.code {
        KeyCode::Esc => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.nic_popup_selected = (app.nic_popup_selected + 1) % nic_count;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if app.nic_popup_selected == 0 {
                app.nic_popup_selected = nic_count - 1;
            } else {
                app.nic_popup_selected -= 1;
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            let selected_nic = app.nic_popup_selected;
            app.active_view = ActiveView::FleetDashboard;
            app.toggle_specific_nic(selected_nic);
        }
        _ => {}
    }
}

pub(crate) async fn handle_command_inspect_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc
        | KeyCode::Char('o')
        | KeyCode::Char('O')
        | KeyCode::Char('q')
        | KeyCode::Char('Q')
        | KeyCode::Enter => {
            app.cmd_inspect_scroll = 0;
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Down | KeyCode::PageDown | KeyCode::Char('j') => {
            app.cmd_inspect_scroll = app.cmd_inspect_scroll.saturating_add(2);
        }
        KeyCode::Up | KeyCode::PageUp | KeyCode::Char('k') => {
            app.cmd_inspect_scroll = app.cmd_inspect_scroll.saturating_sub(2);
        }
        _ => {}
    }
}
