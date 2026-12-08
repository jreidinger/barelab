//! Network (NICs) manager modal.

use crate::tui::app::App;
use crate::tui::network_manager::NetworkFocus;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table},
    Frame,
};

pub(crate) fn render_network_manager(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(nm) = &app.network_modal {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(6),    // NICs Table
                Constraint::Length(3), // Add NIC Inputs
                Constraint::Length(2), // Done / Save button & Errors
            ])
            .split(area);

        // 1. NICs Table
        let is_nics_focused = nm.focused == NetworkFocus::NicsList;
        let nics_block = Block::default()
            .borders(Borders::ALL)
            .title(format!(
                " Configured Network Interfaces ({}) — [Enter/e] Edit  [a] Add New  [d] Delete  [↑/↓] Select ",
                nm.networks.len()
            ))
            .style(if is_nics_focused {
                Style::default().fg(app.theme.border_focused)
            } else {
                Style::default().fg(app.theme.border_normal)
            });

        let mut all_rows: Vec<Row> = nm
            .networks
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let is_sel = i == nm.selected_nic_index && is_nics_focused;
                let prefix = if is_sel { "▶ " } else { "  " };

                let type_str = match n.network_type {
                    crate::config::NetworkType::User => {
                        format!("User NAT (Subnet 10.0.{}.0/24)", 2 + i)
                    }
                    crate::config::NetworkType::Isolated => {
                        format!("Isolated VLAN (mcast 230.0.0.1:{})", 1234 + i)
                    }
                    crate::config::NetworkType::Tap => {
                        let ifname = n.tap_ifname.as_deref().unwrap_or("tap0");
                        if !crate::system::interface_exists(ifname) {
                            format!("Host TAP ({} - ⚠ Missing on host)", ifname)
                        } else if let Some(info) = app.host_info.borrow().ipv4(ifname).cloned() {
                            format!(
                                "Host TAP ({} - Host/GW: {}/{} │ Guest GW: {})",
                                ifname, info.ip, info.prefix_len, info.ip
                            )
                        } else {
                            format!("Host TAP ({} - No IP assigned on host)", ifname)
                        }
                    }
                };

                let mac_str = n.mac.as_deref().unwrap_or("auto");

                let cells = vec![
                    Span::raw(format!("{}nic{}", prefix, i)),
                    Span::styled(n.model.clone(), Style::default().fg(app.theme.accent_cyan)),
                    Span::styled(type_str, Style::default().fg(app.theme.accent_yellow)),
                    Span::styled(mac_str, Style::default().fg(app.theme.fg_primary)),
                ];

                let mut row = Row::new(cells).height(1);
                if is_sel {
                    row = row.style(Style::default().bg(app.theme.selection_bg));
                }
                row
            })
            .collect();

        // Final row: [ + Add New Network Interface... ]
        let is_add_sel = nm.selected_nic_index == nm.networks.len() && is_nics_focused;
        let add_prefix = if is_add_sel { "▶ " } else { "  " };
        let add_cells = vec![
            Span::styled(
                format!("{}+", add_prefix),
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[ + Add New Network Interface... ]",
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "(Select or press 'a' to add new)",
                Style::default().fg(app.theme.fg_muted),
            ),
            Span::raw(""),
        ];
        let mut add_row = Row::new(add_cells).height(1);
        if is_add_sel {
            add_row = add_row.style(Style::default().bg(app.theme.add_row_bg));
        }
        all_rows.push(add_row);

        let header = Row::new(vec![
            "Device ID",
            "Model",
            "Network Type / Subnet / Gateway",
            "MAC Address",
        ])
        .style(
            Style::default()
                .fg(app.theme.table_header_fg)
                .add_modifier(Modifier::BOLD),
        )
        .height(1);

        let widths = [
            Constraint::Percentage(10),
            Constraint::Percentage(20),
            Constraint::Percentage(50),
            Constraint::Percentage(20),
        ];

        let table = Table::new(all_rows, widths)
            .header(header)
            .block(nics_block);
        frame.render_widget(table, chunks[0]);

        // 2. Add NIC Inputs Bar
        let mod_style = if nm.focused == NetworkFocus::InputModel {
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.fg_primary)
        };
        let type_style = if nm.focused == NetworkFocus::InputType {
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.fg_primary)
        };
        let tap_style = if nm.focused == NetworkFocus::InputTapIfname {
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.fg_primary)
        };
        let mac_style = if nm.focused == NetworkFocus::InputMac {
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.fg_primary)
        };
        let add_btn_style = if nm.focused == NetworkFocus::BtnAdd {
            Style::default()
                .fg(Color::Black)
                .bg(app.theme.accent_green)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.accent_green)
        };

        let add_btn_text = if let Some(idx) = nm.editing_nic_index {
            format!(" [ Save Changes to nic{} ] ", idx)
        } else {
            " [ + Add as New NIC ] ".to_string()
        };

        let (form_title, form_color) = if let Some(idx) = nm.editing_nic_index {
            (
                format!(
                    " [EDITING nic{}] (Press 'a' or select '+' to Add New) ",
                    idx
                ),
                app.theme.accent_yellow,
            )
        } else {
            (
                " [ADDING NEW INTERFACE] (Tab to navigate, Enter to submit) ".to_string(),
                app.theme.accent_green,
            )
        };

        let mut add_spans = vec![
            Span::raw("Model: "),
            Span::styled(format!("[ {} ]", nm.input_model), mod_style),
            Span::raw(" (Space)   "),
            Span::raw("Type: "),
            Span::styled(
                format!(
                    "[ {} ]",
                    match nm.input_type {
                        crate::config::NetworkType::User => "User NAT",
                        crate::config::NetworkType::Isolated => "Isolated VLAN",
                        crate::config::NetworkType::Tap => "Host TAP",
                    }
                ),
                type_style,
            ),
            Span::raw(" (Space)   "),
        ];

        if nm.input_type == crate::config::NetworkType::Tap {
            add_spans.push(Span::raw("TAP Dev: "));
            add_spans.push(Span::styled(
                format!("[ {} ]", nm.input_tap_ifname),
                tap_style,
            ));
            add_spans.push(Span::raw(" (Space to cycle)   "));

            let tap_info = app.host_info.borrow().ipv4(&nm.input_tap_ifname).cloned();
            if let Some(info) = tap_info {
                add_spans.push(Span::styled(
                    format!(
                        "(Host/GW: {}/{} │ Guest GW: {})   ",
                        info.ip, info.prefix_len, info.ip
                    ),
                    Style::default()
                        .fg(app.theme.accent_green)
                        .add_modifier(Modifier::BOLD),
                ));
            } else {
                add_spans.push(Span::styled(
                    "(No host IP assigned)   ",
                    Style::default().fg(app.theme.fg_muted),
                ));
            }
        }

        add_spans.push(Span::raw("MAC: "));
        add_spans.push(Span::styled(format!("[ {:<17} ]", nm.input_mac), mac_style));
        add_spans.push(Span::raw("   "));
        add_spans.push(Span::styled(add_btn_text, add_btn_style));

        let add_line = Line::from(add_spans);

        let add_p = Paragraph::new(add_line).block(
            Block::default()
                .borders(Borders::ALL)
                .title(form_title)
                .style(Style::default().fg(form_color)),
        );
        frame.render_widget(add_p, chunks[1]);

        // 3. Done Button & Error
        let done_style = if nm.focused == NetworkFocus::BtnDone {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Cyan)
        };

        let mut done_spans = vec![
            Span::raw("    "),
            Span::styled(" [ Done / Save & Return (Esc) ] ", done_style),
        ];

        if let Some(err) = &nm.error_message {
            done_spans.push(Span::raw("   "));
            done_spans.push(Span::styled(
                format!("⚠ {}", err),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ));
        }

        let done_p = Paragraph::new(Line::from(done_spans));
        frame.render_widget(done_p, chunks[2]);
    }
}

pub(crate) async fn handle_network_manager_keys(app: &mut App, key: KeyEvent) {
    if let Some(modal) = &mut app.network_modal {
        let is_tap = modal.input_type == crate::config::NetworkType::Tap;
        match key.code {
            KeyCode::Esc => {
                app.close_network_manager(true);
            }
            KeyCode::Tab => {
                modal.focused = modal.focused.next(is_tap);
            }
            KeyCode::BackTab => {
                modal.focused = modal.focused.prev(is_tap);
            }
            KeyCode::Down => {
                if modal.focused == NetworkFocus::NicsList {
                    modal.select_next_nic();
                } else {
                    modal.focused = modal.focused.next(is_tap);
                }
            }
            KeyCode::Up => {
                if modal.focused == NetworkFocus::NicsList {
                    modal.select_prev_nic();
                } else {
                    modal.focused = modal.focused.prev(is_tap);
                }
            }
            KeyCode::Delete => {
                if modal.focused == NetworkFocus::NicsList {
                    modal.delete_selected();
                }
            }
            KeyCode::Enter => match modal.focused {
                NetworkFocus::NicsList => {
                    modal.load_selected_for_editing();
                }
                NetworkFocus::InputModel => {
                    modal.cycle_model();
                }
                NetworkFocus::InputType => {
                    modal.toggle_type();
                }
                NetworkFocus::InputTapIfname => {
                    modal.cycle_tap_device();
                }
                NetworkFocus::BtnAdd => {
                    modal.add_or_update_nic();
                }
                NetworkFocus::BtnDone => {
                    app.close_network_manager(true);
                }
                _ => {
                    modal.focused = modal.focused.next(is_tap);
                }
            },
            KeyCode::Char(' ') => match modal.focused {
                NetworkFocus::InputModel => {
                    modal.cycle_model();
                }
                NetworkFocus::InputType => {
                    modal.toggle_type();
                }
                NetworkFocus::InputTapIfname => {
                    modal.cycle_tap_device();
                }
                NetworkFocus::BtnAdd => {
                    modal.add_or_update_nic();
                }
                NetworkFocus::BtnDone => {
                    app.close_network_manager(true);
                }
                _ => {}
            },
            KeyCode::Backspace => match modal.focused {
                NetworkFocus::InputTapIfname => {
                    modal.input_tap_ifname.pop();
                }
                NetworkFocus::InputMac => {
                    modal.input_mac.pop();
                }
                NetworkFocus::NicsList => {
                    modal.delete_selected();
                }
                _ => {}
            },
            KeyCode::Char(c) => match modal.focused {
                NetworkFocus::InputTapIfname
                    if modal.input_tap_ifname.len() < 15
                        && (c.is_alphanumeric() || c == '-' || c == '_') =>
                {
                    modal.input_tap_ifname.push(c);
                }
                NetworkFocus::InputMac if modal.input_mac.len() < 17 => {
                    modal.input_mac.push(c);
                }
                NetworkFocus::NicsList => {
                    if c == 'a' || c == 'A' || c == '+' {
                        modal.jump_to_add_new();
                    } else if c == 'e' || c == 'E' {
                        modal.load_selected_for_editing();
                    } else if c == 'd' || c == 'D' {
                        modal.delete_selected();
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}
