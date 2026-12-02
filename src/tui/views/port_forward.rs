//! Port forwarding manager modal.

use crate::tui::app::App;
use crate::tui::port_forward::PfFocus;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table},
    Frame,
};

pub(crate) fn render_port_forwarding(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(modal) = &app.port_forward_modal {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Presets bar
                Constraint::Min(6),    // Existing rules table
                Constraint::Length(3), // Add custom rule input bar
                Constraint::Length(2), // Done / Save button & Errors
            ])
            .split(area);

        // 1. Presets Bar
        let next_ssh = modal.find_next_available_host_port(2222, crate::config::Protocol::Tcp);
        let next_http = modal.find_next_available_host_port(8080, crate::config::Protocol::Tcp);
        let next_https = modal.find_next_available_host_port(8443, crate::config::Protocol::Tcp);
        let presets_text = Line::from(vec![
            Span::styled(
                "Quick Presets: ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("[1] SSH ({} -> 22)   ", next_ssh),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!("[2] HTTP ({} -> 80)   ", next_http),
                Style::default().fg(Color::Green),
            ),
            Span::styled(
                format!("[3] HTTPS ({} -> 443)", next_https),
                Style::default().fg(Color::Magenta),
            ),
        ]);
        let has_user_nat = app.create_form.has_user_nat_network();
        let presets_title = if has_user_nat {
            " Quick Presets (Press 1, 2, or 3) ".to_string()
        } else {
            " Quick Presets [ℹ Rules apply when a 'User NAT' interface is present] ".to_string()
        };
        let presets_p = Paragraph::new(presets_text)
            .block(Block::default().borders(Borders::ALL).title(presets_title));
        frame.render_widget(presets_p, chunks[0]);

        // 2. Rules Table
        let is_rules_focused = modal.focused == PfFocus::RulesList;
        let rules_block = Block::default()
            .borders(Borders::ALL)
            .title(format!(
                " Configured Rules ({}) — [Enter/e] Edit  [a] Add New  [d] Delete  [↑/↓] Select ",
                modal.rules.len()
            ))
            .style(if is_rules_focused {
                Style::default().fg(app.theme.border_focused)
            } else {
                Style::default().fg(app.theme.border_normal)
            });

        let mut all_rows: Vec<Row> = modal
            .rules
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let is_sel = i == modal.selected_rule_index && is_rules_focused;
                let prefix = if is_sel { "▶ " } else { "  " };
                let cells = vec![
                    Span::raw(format!("{}{}", prefix, i + 1)),
                    Span::styled(
                        r.proto.as_upper_str(),
                        Style::default().fg(app.theme.accent_cyan),
                    ),
                    Span::styled(
                        r.host.to_string(),
                        Style::default()
                            .fg(app.theme.fg_primary)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        r.guest.to_string(),
                        Style::default()
                            .fg(app.theme.accent_green)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                let mut row = Row::new(cells).height(1);
                if is_sel {
                    row = row.style(Style::default().bg(app.theme.selection_bg));
                }
                row
            })
            .collect();

        // Final row: [ + Add New Rule... ]
        let is_add_sel = modal.selected_rule_index == modal.rules.len() && is_rules_focused;
        let add_prefix = if is_add_sel { "▶ " } else { "  " };
        let add_cells = vec![
            Span::styled(
                format!("{}+", add_prefix),
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[ + Add New Rule... ]",
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "(Type custom ports below or press 'a')",
                Style::default().fg(app.theme.fg_muted),
            ),
            Span::raw(""),
        ];
        let mut add_row = Row::new(add_cells).height(1);
        if is_add_sel {
            add_row = add_row.style(Style::default().bg(app.theme.add_row_bg));
        }
        all_rows.push(add_row);

        let header = Row::new(vec!["#", "Protocol", "Host Port", "Guest Port"])
            .style(
                Style::default()
                    .fg(app.theme.table_header_fg)
                    .add_modifier(Modifier::BOLD),
            )
            .height(1);

        let widths = [
            Constraint::Percentage(10),
            Constraint::Percentage(25),
            Constraint::Percentage(32),
            Constraint::Percentage(33),
        ];

        let table = Table::new(all_rows, widths)
            .header(header)
            .block(rules_block);
        frame.render_widget(table, chunks[1]);

        // 3. Custom Rule Adder Bar
        let proto_style = if modal.focused == PfFocus::InputProto {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let host_style = if modal.focused == PfFocus::InputHost {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let guest_style = if modal.focused == PfFocus::InputGuest {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let add_btn_style = if modal.focused == PfFocus::BtnAdd {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Green)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Green)
        };

        let add_btn_text = if let Some(idx) = modal.editing_rule_index {
            format!(" [ Save Changes to Rule #{} ] ", idx + 1)
        } else {
            " [ + Add as New Rule ] ".to_string()
        };

        let (form_title, form_color) = if let Some(idx) = modal.editing_rule_index {
            (
                format!(
                    " [EDITING RULE #{}] (Press 'a' or select '+' to Add New) ",
                    idx + 1
                ),
                Color::Yellow,
            )
        } else {
            (
                " [ADDING NEW RULE] (Tab to navigate, Enter to submit) ".to_string(),
                Color::Green,
            )
        };

        let host_warn = modal.current_host_warning();
        let mut add_spans = vec![
            Span::raw("Proto: "),
            Span::styled(
                format!("[ {} ]", modal.input_proto.as_upper_str()),
                proto_style,
            ),
            Span::raw(" (Space)   "),
            Span::raw("Host: "),
            Span::styled(format!("[ {:<5} ]", modal.input_host), host_style),
            Span::raw("   Guest: "),
            Span::styled(format!("[ {:<5} ]", modal.input_guest), guest_style),
            Span::raw("   "),
            Span::styled(add_btn_text, add_btn_style),
        ];
        if let Some(w) = &host_warn {
            add_spans.push(Span::styled(
                format!("  ⚠ {}", w),
                Style::default()
                    .fg(Color::LightRed)
                    .add_modifier(Modifier::BOLD),
            ));
        }
        let add_line = Line::from(add_spans);

        let add_p = Paragraph::new(add_line).block(
            Block::default()
                .borders(Borders::ALL)
                .title(form_title)
                .style(Style::default().fg(form_color)),
        );
        frame.render_widget(add_p, chunks[2]);

        // 4. Done Button & Error
        let done_style = if modal.focused == PfFocus::BtnDone {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Cyan)
        };

        let mut done_spans = vec![
            Span::raw("    "),
            Span::styled(" [ Done / Save Rules & Return (Esc) ] ", done_style),
        ];

        if let Some(err) = &modal.error_message {
            done_spans.push(Span::raw("   "));
            done_spans.push(Span::styled(
                format!("⚠ {}", err),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ));
        }

        let done_p = Paragraph::new(Line::from(done_spans));
        frame.render_widget(done_p, chunks[3]);
    }
}

pub(crate) async fn handle_port_forward_keys(app: &mut App, key: KeyEvent) {
    if let Some(modal) = &mut app.port_forward_modal {
        match key.code {
            KeyCode::Esc => {
                app.close_port_forwarding(true);
            }
            KeyCode::Delete => {
                if modal.focused == PfFocus::RulesList {
                    modal.delete_selected();
                }
            }
            KeyCode::Tab => {
                modal.focused = modal.focused.next();
            }
            KeyCode::BackTab => {
                modal.focused = modal.focused.prev();
            }
            KeyCode::Down => {
                if modal.focused == PfFocus::RulesList {
                    modal.select_next_rule();
                } else {
                    modal.focused = modal.focused.next();
                }
            }
            KeyCode::Up => {
                if modal.focused == PfFocus::RulesList {
                    modal.select_prev_rule();
                } else {
                    modal.focused = modal.focused.prev();
                }
            }
            KeyCode::Left => {
                modal.focused = modal.focused.prev();
            }
            KeyCode::Right => {
                modal.focused = modal.focused.next();
            }
            KeyCode::Enter => match modal.focused {
                PfFocus::BtnDone => {
                    app.close_port_forwarding(true);
                }
                PfFocus::BtnAdd => {
                    modal.add_or_update_rule();
                }
                PfFocus::InputProto => {
                    modal.toggle_proto();
                }
                PfFocus::InputHost => {
                    modal.focused = PfFocus::InputGuest;
                }
                PfFocus::InputGuest => {
                    modal.add_or_update_rule();
                }
                PfFocus::RulesList => {
                    modal.load_selected_for_editing();
                }
            },
            KeyCode::Char(' ') => match modal.focused {
                PfFocus::InputProto => {
                    modal.toggle_proto();
                }
                PfFocus::BtnAdd => {
                    modal.add_or_update_rule();
                }
                PfFocus::BtnDone => {
                    app.close_port_forwarding(true);
                }
                _ => {}
            },
            KeyCode::Backspace => match modal.focused {
                PfFocus::InputHost => {
                    modal.input_host.pop();
                    modal.error_message = None;
                }
                PfFocus::InputGuest => {
                    modal.input_guest.pop();
                    modal.error_message = None;
                }
                PfFocus::RulesList => {
                    modal.delete_selected();
                }
                _ => {}
            },
            KeyCode::Char(c) => match modal.focused {
                PfFocus::InputHost if c.is_ascii_digit() && modal.input_host.len() < 5 => {
                    modal.input_host.push(c);
                    modal.error_message = None;
                }
                PfFocus::InputGuest if c.is_ascii_digit() && modal.input_guest.len() < 5 => {
                    modal.input_guest.push(c);
                    modal.error_message = None;
                }
                PfFocus::RulesList => {
                    if c == 'a' || c == 'A' || c == '+' {
                        modal.jump_to_add_new();
                    } else if c == 'e' || c == 'E' {
                        modal.load_selected_for_editing();
                    } else if c == '1' {
                        modal.add_preset(crate::config::Protocol::Tcp, 2222, 22);
                    } else if c == '2' {
                        modal.add_preset(crate::config::Protocol::Tcp, 8080, 80);
                    } else if c == '3' {
                        modal.add_preset(crate::config::Protocol::Tcp, 8443, 443);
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
