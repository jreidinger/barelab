//! File browser for picking disk image paths.

use crate::tui::app::App;
use crate::tui::file_browser::BrowserTarget;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table},
    Frame,
};

pub(crate) fn render_file_browser(frame: &mut Frame, app: &mut App, area: Rect) {
    if let Some(fb) = &mut app.file_browser {
        let browser_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Path & Filter Bar
                Constraint::Min(5),    // Entries List
            ])
            .split(area);

        // Filter / Path bar
        let filter_display = if fb.filter.is_empty() {
            Span::styled(" (type to filter...)", Style::default().fg(Color::DarkGray))
        } else {
            Span::styled(
                format!(" \"{}\"", fb.filter),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
        };

        let filter_text = vec![Line::from(vec![
            Span::styled(
                "Directory: ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(fb.current_dir.display().to_string()),
            Span::raw("  │  "),
            Span::styled(
                "Filter: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            filter_display,
        ])];

        let path_block = Block::default()
            .borders(Borders::ALL)
            .title(" File Browser ")
            .style(Style::default().fg(Color::Cyan));

        let path_p = Paragraph::new(filter_text).block(path_block);
        frame.render_widget(path_p, browser_chunks[0]);

        // Entries Table
        let filtered_indices = fb.filtered_indices();
        let total = filtered_indices.len();
        let visible_height = browser_chunks[1].height.saturating_sub(2).max(1) as usize;
        fb.adjust_scroll(visible_height);

        let start = fb.scroll_offset;
        let end = (start + visible_height).min(total);

        let list_title = format!(
            " Entries (showing {}-{} of {}) ",
            if total == 0 { 0 } else { start + 1 },
            end,
            total
        );
        let list_block = Block::default()
            .borders(Borders::ALL)
            .title(list_title)
            .style(Style::default().fg(Color::Cyan));

        if total == 0 {
            let empty_p = Paragraph::new(Line::from(Span::styled(
                "  No files or directories match the filter.",
                Style::default().fg(Color::DarkGray),
            )))
            .block(list_block);
            frame.render_widget(empty_p, browser_chunks[1]);
            return;
        }

        let rows = filtered_indices[start..end]
            .iter()
            .enumerate()
            .map(|(rel_idx, &entry_idx)| {
                let abs_idx = start + rel_idx;
                let is_selected = abs_idx == fb.selected_index;
                let prefix = if is_selected { "▶ " } else { "  " };

                let entry = &fb.entries[entry_idx];
                let (icon, color, type_str) = if entry.is_parent {
                    ("📁 ", Color::Yellow, "Parent Directory")
                } else if entry.is_dir {
                    ("📁 ", Color::Cyan, "Directory")
                } else {
                    ("📄 ", Color::White, "File")
                };

                let cells = vec![
                    Span::styled(
                        format!("{}{}{}", prefix, icon, entry.name),
                        if is_selected {
                            Style::default().fg(color).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(color)
                        },
                    ),
                    Span::styled(type_str, Style::default().fg(Color::DarkGray)),
                ];

                let mut row = Row::new(cells).height(1);
                if is_selected {
                    row = row.style(Style::default().bg(Color::Rgb(30, 40, 60)));
                }
                row
            });

        let widths = [Constraint::Percentage(80), Constraint::Percentage(20)];
        let table = Table::new(rows, widths).block(list_block);
        frame.render_widget(table, browser_chunks[1]);
    }
}

pub(crate) async fn handle_file_browser_keys(app: &mut App, key: KeyEvent) {
    if let Some(fb) = &mut app.file_browser {
        match key.code {
            KeyCode::Esc => {
                if !fb.filter.is_empty() {
                    fb.clear_filter();
                } else {
                    app.close_file_browser();
                }
            }
            KeyCode::Up => {
                fb.select_prev();
            }
            KeyCode::Down => {
                fb.select_next();
            }
            KeyCode::F(3) => {
                if fb.target == BrowserTarget::DiskPath {
                    let path = fb.create_disk_in_current_dir();
                    if let Some(sm) = &mut app.storage_modal {
                        sm.input_path = path.to_string_lossy().to_string();
                        sm.sync_disk_state();
                    }
                    app.close_file_browser();
                }
            }
            KeyCode::Backspace => {
                fb.pop_filter_char();
            }
            KeyCode::Enter => {
                let target = fb.target;
                if let Some(selected_path) = fb.enter_selected() {
                    let path_str = selected_path.to_string_lossy().to_string();
                    match target {
                        BrowserTarget::DiskPath => {
                            if let Some(sm) = &mut app.storage_modal {
                                sm.input_path = path_str;
                                sm.sync_disk_state();
                            }
                        }
                    }
                    app.close_file_browser();
                }
            }
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && (c == 'n' || c == 'N') {
                    if fb.target == BrowserTarget::DiskPath {
                        let path = fb.create_disk_in_current_dir();
                        if let Some(sm) = &mut app.storage_modal {
                            sm.input_path = path.to_string_lossy().to_string();
                            sm.sync_disk_state();
                        }
                        app.close_file_browser();
                    }
                } else if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' || c == ' ' {
                    fb.add_filter_char(c);
                }
            }
            _ => {}
        }
    }
}
