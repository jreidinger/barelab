//! Storage (drives) manager modal.

use crate::config::DriveMedia;
use crate::tui::app::App;
use crate::tui::file_browser::BrowserTarget;
use crate::tui::storage_manager::StorageFocus;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table},
    Frame,
};

pub(crate) fn render_storage_manager(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(sm) = &app.storage_modal {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(6),    // Drives Table
                Constraint::Length(4), // Add Drive Inputs
                Constraint::Length(2), // Done / Save button & Errors
            ])
            .split(area);

        // 1. Drives Table
        let is_drives_focused = sm.focused == StorageFocus::DrivesList;
        let drives_block = Block::default()
            .borders(Borders::ALL)
            .title(format!(
                " Configured Storage Devices ({}) — [Enter] Edit/Add  [a] Add New  [d] Delete  [↑/↓] Select ",
                sm.drives.len()
            ))
            .style(if is_drives_focused {
                Style::default().fg(app.theme.border_focused)
            } else {
                Style::default().fg(app.theme.border_normal)
            });

        let mut all_rows: Vec<Row> = sm
            .drives
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let is_sel = i == sm.selected_drive_index && is_drives_focused;
                let prefix = if is_sel { "▶ " } else { "  " };

                let flags = format!(
                    "{}{}",
                    if d.overlay { "[overlay] " } else { "" },
                    if d.readonly { "[ro]" } else { "[rw]" }
                );

                let sector = if d.media == DriveMedia::Cdrom {
                    crate::config::CDROM_SECTOR_SIZE
                } else {
                    d.sector_size
                };
                let sector_str = match sector {
                    512 => "512 B".to_string(),
                    1024 => "1 KB".to_string(),
                    2048 => "2 KB".to_string(),
                    4096 => "4 KB".to_string(),
                    8192 => "8 KB".to_string(),
                    16384 => "16 KB".to_string(),
                    other => format!("{} B", other),
                };
                let paths_val = d.effective_paths();
                let paths_str = if paths_val > 1 {
                    format!("{} paths", paths_val)
                } else {
                    "1 (Single)".to_string()
                };

                let size_str = if d.media == crate::config::DriveMedia::Disk {
                    if let Some(s) = d.size_gib {
                        format!("{}G", s)
                    } else {
                        "20G".to_string()
                    }
                } else {
                    "-".to_string()
                };

                let cells = vec![
                    Span::raw(format!("{}{}", prefix, i + 1)),
                    Span::styled(
                        format!("{:?}", d.media),
                        Style::default().fg(app.theme.accent_cyan),
                    ),
                    Span::styled(
                        format!("{:?}", d.bus),
                        Style::default().fg(app.theme.accent_yellow),
                    ),
                    Span::styled(size_str, Style::default().fg(app.theme.fg_primary)),
                    Span::styled(
                        sector_str,
                        Style::default().fg(if d.sector_size == 4096 {
                            app.theme.accent_magenta
                        } else {
                            app.theme.fg_muted
                        }),
                    ),
                    Span::styled(
                        paths_str,
                        Style::default().fg(if paths_val > 1 {
                            app.theme.accent_green
                        } else {
                            app.theme.fg_muted
                        }),
                    ),
                    Span::styled(
                        d.path.display().to_string(),
                        Style::default().fg(app.theme.fg_primary),
                    ),
                    Span::styled(flags, Style::default().fg(app.theme.fg_muted)),
                ];

                let mut row = Row::new(cells).height(1);
                if is_sel {
                    row = row.style(Style::default().bg(app.theme.selection_bg));
                }
                row
            })
            .collect();

        // Final row in table: [ + Add New Storage Device... ]
        let is_add_sel = sm.selected_drive_index == sm.drives.len() && is_drives_focused;
        let add_prefix = if is_add_sel { "▶ " } else { "  " };
        let add_cells = vec![
            Span::styled(
                format!("{}+", add_prefix),
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[ + Add New Storage Device... ]",
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(""),
            Span::raw(""),
            Span::raw(""),
            Span::raw(""),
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
            "#", "Media", "Bus", "Size", "Sector", "Paths", "Path", "Flags",
        ])
        .style(
            Style::default()
                .fg(app.theme.table_header_fg)
                .add_modifier(Modifier::BOLD),
        )
        .height(1);

        let widths = [
            Constraint::Percentage(4),
            Constraint::Percentage(8),
            Constraint::Percentage(8),
            Constraint::Percentage(8),
            Constraint::Percentage(8),
            Constraint::Percentage(14),
            Constraint::Percentage(40),
            Constraint::Percentage(10),
        ];

        let table = Table::new(all_rows, widths)
            .header(header)
            .block(drives_block);
        frame.render_widget(table, chunks[0]);

        // 2. Add Drive Inputs Bar
        let p_style = if sm.focused == StorageFocus::InputPath {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let sz_style = if sm.focused == StorageFocus::InputSize {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let m_style = if sm.focused == StorageFocus::InputMedia {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let b_style = if sm.focused == StorageFocus::InputBus {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let sec_style = if sm.focused == StorageFocus::InputSectorSize {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let paths_style = if sm.focused == StorageFocus::InputPaths {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let ov_style = if sm.focused == StorageFocus::InputOverlay {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let ro_style = if sm.focused == StorageFocus::InputReadOnly {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let add_btn_style = if sm.focused == StorageFocus::BtnAdd {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Green)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Green)
        };

        // Logical = physical sector size presented to the guest.
        let sector_label = match sm.input_sector_size {
            512 => "[ 512 B (classic) ]".to_string(),
            4096 => "[ 4096 B (4K native) ]".to_string(),
            other => format!("[ {} B ]", other),
        };

        let paths_label = if sm.input_paths > 1 {
            format!("[ {} (Multipath) ]", sm.input_paths)
        } else {
            "[ 1 (Single) ]".to_string()
        };

        let add_btn_text = if let Some(idx) = sm.editing_drive_index {
            format!(" [ Save Changes to Drive #{} ] ", idx + 1)
        } else {
            " [ + Add as New Drive ] ".to_string()
        };

        let shrink_pending = match (sm.existing_disk_size_gib, sm.input_size_gib.parse::<u64>()) {
            (Some(cur), Ok(req)) if sm.input_media == crate::config::DriveMedia::Disk => req < cur,
            _ => false,
        };
        let (form_title, form_color) = if shrink_pending {
            (
                format!(
                    " ⚠ SHRINKING existing {} GiB disk to {} GiB will destroy data! ",
                    sm.existing_disk_size_gib.unwrap_or(0),
                    sm.input_size_gib
                ),
                Color::Red,
            )
        } else if let Some(idx) = sm.editing_drive_index {
            (
                format!(
                    " [EDITING DRIVE #{}] (Press 'a' or select '+' row to Add New) ",
                    idx + 1
                ),
                Color::Yellow,
            )
        } else {
            (
                " [ADDING NEW DEVICE] (Fill in fields and click '+ Add as New Drive') ".to_string(),
                Color::Green,
            )
        };

        let line1 = Line::from(vec![
            Span::raw("Path: "),
            Span::styled(format!("[ {:<24} ]", sm.input_path), p_style),
            Span::raw(" (F2)   Size: "),
            Span::styled(format!("[ {:>3} ]", sm.input_size_gib), sz_style),
            Span::raw(" GiB   Media: "),
            Span::styled(format!("[ {:?} ]", sm.input_media), m_style),
        ]);

        let line2 = Line::from(vec![
            Span::raw("Bus: "),
            Span::styled(format!("[ {:?} ]", sm.input_bus), b_style),
            Span::raw("   Sector: "),
            if sm.sector_size_available() {
                Span::styled(sector_label, sec_style)
            } else {
                Span::styled(
                    if sm.input_media == DriveMedia::Cdrom {
                        "[ 2048 B (fixed for CD/DVD) ]"
                    } else {
                        "[ 512 B only (SATA/IDE) ]"
                    },
                    sec_style.fg(Color::DarkGray),
                )
            },
            Span::raw("   Paths: "),
            if sm.paths_available() {
                Span::styled(paths_label, paths_style)
            } else {
                Span::styled(
                    "[ 1 (N/A on SATA/IDE/USB) ]",
                    paths_style.fg(Color::DarkGray),
                )
            },
            Span::raw("   Overlay: "),
            if sm.overlay_available() {
                Span::styled(if sm.input_overlay { "[YES]" } else { "[NO]" }, ov_style)
            } else {
                Span::styled("[N/A: multipath]", ov_style.fg(Color::DarkGray))
            },
            Span::raw("   ReadOnly: "),
            if sm.readonly_available() {
                Span::styled(if sm.input_readonly { "[YES]" } else { "[NO]" }, ro_style)
            } else {
                Span::styled("[N/A on SATA/IDE]", ro_style.fg(Color::DarkGray))
            },
            Span::raw("   "),
            Span::styled(add_btn_text, add_btn_style),
        ]);

        let add_p = Paragraph::new(vec![line1, line2]).block(
            Block::default()
                .borders(Borders::ALL)
                .title(form_title)
                .style(Style::default().fg(form_color)),
        );
        frame.render_widget(add_p, chunks[1]);

        // 3. Done Button & Error
        let done_style = if sm.focused == StorageFocus::BtnDone {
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

        done_spans.push(Span::raw("   "));
        if let Some(err) = &sm.error_message {
            done_spans.push(Span::styled(
                format!("⚠ {}", err),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ));
        } else {
            done_spans.push(Span::styled(
                "Tab/arrows: move   +/-: change value   Enter/Space: cycle/toggle   F2: browse path",
                Style::default().fg(app.theme.fg_muted),
            ));
        }

        let done_p = Paragraph::new(Line::from(done_spans));
        frame.render_widget(done_p, chunks[2]);
    }
}

pub(crate) async fn handle_storage_manager_keys(app: &mut App, key: KeyEvent) {
    if let Some(modal) = &mut app.storage_modal {
        // Messages (errors, "N/A" explanations) last until the next key press.
        modal.error_message = None;
        match key.code {
            KeyCode::Esc => {
                app.close_storage_manager(true);
            }
            KeyCode::Tab => {
                modal.focused = modal.focused.next();
            }
            KeyCode::BackTab => {
                modal.focused = modal.focused.prev();
            }
            KeyCode::Down => {
                if modal.focused == StorageFocus::DrivesList {
                    modal.select_next_drive();
                } else {
                    modal.focused = modal.focused.next();
                }
            }
            KeyCode::Up => {
                if modal.focused == StorageFocus::DrivesList {
                    modal.select_prev_drive();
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
            KeyCode::F(2) => {
                app.open_file_browser(BrowserTarget::DiskPath);
            }
            KeyCode::Delete => {
                if modal.focused == StorageFocus::DrivesList {
                    modal.delete_selected();
                }
            }
            KeyCode::Enter => match modal.focused {
                StorageFocus::DrivesList => {
                    modal.load_selected_for_editing();
                }
                StorageFocus::InputPath => {
                    app.open_file_browser(BrowserTarget::DiskPath);
                }
                StorageFocus::InputMedia
                | StorageFocus::InputBus
                | StorageFocus::InputSectorSize
                | StorageFocus::InputPaths
                | StorageFocus::InputOverlay
                | StorageFocus::InputReadOnly => {
                    modal.toggle_or_cycle();
                }
                StorageFocus::BtnAdd => {
                    modal.add_or_update_drive();
                }
                StorageFocus::BtnDone => {
                    app.close_storage_manager(true);
                }
                _ => {
                    modal.focused = modal.focused.next();
                }
            },
            KeyCode::Char(' ') => match modal.focused {
                StorageFocus::InputMedia
                | StorageFocus::InputBus
                | StorageFocus::InputSectorSize
                | StorageFocus::InputPaths
                | StorageFocus::InputOverlay
                | StorageFocus::InputReadOnly => {
                    modal.toggle_or_cycle();
                }
                StorageFocus::BtnAdd => {
                    modal.add_or_update_drive();
                }
                StorageFocus::BtnDone => {
                    app.close_storage_manager(true);
                }
                _ => {}
            },
            KeyCode::Backspace => match modal.focused {
                StorageFocus::InputPath => {
                    modal.input_path.pop();
                    modal.sync_disk_state();
                }
                StorageFocus::InputSize => {
                    modal.input_size_gib.pop();
                }
                StorageFocus::DrivesList => {
                    modal.delete_selected();
                }
                _ => {}
            },
            KeyCode::Char(c) => match modal.focused {
                StorageFocus::InputPath => {
                    modal.input_path.push(c);
                    modal.sync_disk_state();
                }
                StorageFocus::InputSize if c.is_ascii_digit() && modal.input_size_gib.len() < 4 => {
                    modal.input_size_gib.push(c);
                }
                StorageFocus::InputPaths if c.is_ascii_digit() => {
                    if !modal.paths_available() {
                        modal.error_message = Some(format!(
                            "Multipath (paths > 1) is not supported on {:?}",
                            modal.input_bus
                        ));
                    } else {
                        let d = c.to_digit(10).unwrap_or(1);
                        if (1..=8).contains(&d) {
                            modal.input_paths = d;
                        }
                    }
                }
                _ if c == '+' || c == '=' => modal.change_value(true),
                _ if c == '-' || c == '_' => modal.change_value(false),
                StorageFocus::DrivesList => {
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
