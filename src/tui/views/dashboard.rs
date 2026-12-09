//! Fleet dashboard: VM table, details pane with serial preview.

mod guidance;

use crate::tui::app::{ActiveView, App};
use crate::tui::ui::status_color;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table, Wrap},
    Frame,
};

pub(crate) fn render_dashboard(frame: &mut Frame, app: &App, area: Rect) {
    let horizontal_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    render_vm_table(frame, app, horizontal_chunks[0]);
    render_vm_details_and_serial_preview(frame, app, horizontal_chunks[1]);
}

pub(crate) fn render_vm_table(frame: &mut Frame, app: &App, area: Rect) {
    let header_cells = [
        "  Name",
        "Status",
        "Arch",
        "vCPU",
        "RAM (MiB)",
        "Net Link",
        "SPICE",
    ]
    .iter()
    .map(|h| Span::styled(*h, Style::default().add_modifier(Modifier::BOLD)));

    let header = Row::new(header_cells)
        .style(Style::default().fg(app.theme.table_header_fg))
        .height(1)
        .bottom_margin(1);

    let rows = app.vms.iter().enumerate().map(|(i, vm)| {
        let is_selected = i == app.selected_index;
        let prefix = if is_selected { "> " } else { "  " };

        let status_color = status_color(app, &vm.status);

        const COMMON_NICS: [&str; 8] = [
            "nic0", "nic1", "nic2", "nic3", "nic4", "nic5", "nic6", "nic7",
        ];
        let nic_total = vm.config.networks.len();
        let up_count = if vm.nic_down.is_empty() {
            nic_total
        } else {
            (0..nic_total)
                .filter(|&idx| {
                    if let Some(&nic) = COMMON_NICS.get(idx) {
                        !vm.nic_down.contains(nic)
                    } else {
                        !vm.nic_down.contains(&format!("nic{}", idx))
                    }
                })
                .count()
        };
        let link_summary = match nic_total {
            0 => "-".to_string(),
            1 if up_count == 1 => "UP".to_string(),
            1 => "DOWN".to_string(),
            _ => format!("{}/{} UP", up_count, nic_total),
        };

        let link_color = if up_count > 0 {
            app.theme.accent_green
        } else {
            app.theme.accent_red
        };

        let spice_str = vm
            .config
            .spice
            .as_ref()
            .filter(|s| s.enabled)
            .map(|s| s.port.to_string())
            .unwrap_or_else(|| "-".to_string());

        let name_fg = if is_selected {
            app.theme.selection_fg
        } else {
            app.theme.fg_primary
        };

        let cells = vec![
            Span::styled(
                format!("{}{}", prefix, vm.config.name),
                Style::default().fg(name_fg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                vm.status.to_string(),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                vm.config.arch.clone(),
                Style::default().fg(app.theme.fg_primary),
            ),
            Span::styled(
                vm.config.vcpu.to_string(),
                Style::default().fg(app.theme.fg_primary),
            ),
            Span::styled(
                vm.config.memory_mib.to_string(),
                Style::default().fg(app.theme.fg_primary),
            ),
            Span::styled(link_summary, Style::default().fg(link_color)),
            Span::styled(spice_str, Style::default().fg(app.theme.fg_primary)),
        ];

        let mut row = Row::new(cells).height(1);
        if is_selected {
            row = row.style(Style::default().bg(app.theme.selection_bg));
        }
        row
    });

    let widths = [
        Constraint::Percentage(25),
        Constraint::Percentage(18),
        Constraint::Percentage(12),
        Constraint::Percentage(10),
        Constraint::Percentage(15),
        Constraint::Percentage(10),
        Constraint::Percentage(10),
    ];

    let table = Table::new(rows, widths).header(header).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Virtual Machines (Fleet) ")
            .style(Style::default().fg(app.theme.border_normal)),
    );

    frame.render_widget(table, area);
}

fn visual_line_count(lines: &[Line<'_>], width: u16) -> usize {
    if width == 0 {
        return lines.len();
    }
    let w = width as usize;
    let mut count = 0;
    for line in lines {
        let mut cur_line_w = 0;
        let mut line_rows = 1;
        for span in &line.spans {
            for word in span.content.split_inclusive(' ') {
                let word_w = word.chars().count();
                let trimmed_w = word.trim_end_matches(' ').chars().count();
                if cur_line_w + trimmed_w <= w {
                    cur_line_w = (cur_line_w + word_w).min(w);
                } else {
                    if cur_line_w > 0 {
                        line_rows += 1;
                    }
                    if trimmed_w <= w {
                        cur_line_w = word_w.min(w);
                    } else {
                        let rows = trimmed_w.div_ceil(w);
                        line_rows += rows.saturating_sub(1);
                        let rem = trimmed_w % w;
                        cur_line_w = if rem == 0 {
                            w
                        } else {
                            (rem + (word_w - trimmed_w)).min(w)
                        };
                    }
                }
            }
        }
        count += line_rows;
    }
    count
}

pub(crate) fn render_vm_details_and_serial_preview(frame: &mut Frame, app: &App, area: Rect) {
    let details_text = build_vm_details(app);
    let inner_width = area.width.saturating_sub(2);
    let total_lines = visual_line_count(&details_text, inner_width);

    // Allocate flexible height: give details what it needs up to half of available height
    let details_needed = (total_lines as u16 + 2).max(4);
    let max_details = (area.height / 2).max(8).min(area.height.saturating_sub(6));
    let details_h = details_needed.min(max_details).max(4);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(details_h), Constraint::Min(4)])
        .split(area);

    let visible_lines = details_h.saturating_sub(2) as usize;
    let has_more = total_lines > visible_lines;
    let max_scroll = total_lines.saturating_sub(visible_lines) as u16;
    app.details_scroll_max.set(max_scroll);
    let scroll = app.details_scroll.min(max_scroll);

    // Selected VM Details Card
    let details_title = if has_more {
        let scroll_hint = if chunks[0].width >= 42 {
            " (Scroll: { / }) "
        } else {
            " ({/}) "
        };
        if scroll == 0 {
            let more = total_lines.saturating_sub(visible_lines);
            format!(" Selected VM [↓+{}] {}", more, scroll_hint.trim_start())
        } else if scroll >= max_scroll {
            format!(" Selected VM [↑+{}] {}", scroll, scroll_hint.trim_start())
        } else {
            format!(
                " Selected VM [↕+{}/{}] {}",
                scroll,
                max_scroll,
                scroll_hint.trim_start()
            )
        }
    } else {
        " Selected VM ".to_string()
    };

    let details_block = Block::default()
        .borders(Borders::ALL)
        .title(details_title)
        .style(Style::default().fg(if has_more {
            app.theme.border_focused
        } else {
            app.theme.border_normal
        }));

    let details_p = Paragraph::new(details_text)
        .block(details_block)
        .scroll((scroll, 0))
        .wrap(Wrap { trim: true });
    frame.render_widget(details_p, chunks[0]);

    // Testbed Guidance & Quick Tips Card
    let guidance_lines = guidance::build_testbed_guidance(app);
    let guidance_inner_w = chunks[1].width.saturating_sub(2);
    let guidance_inner_h = chunks[1].height.saturating_sub(2) as usize;
    let total_guidance_lines = visual_line_count(&guidance_lines, guidance_inner_w);
    let max_guidance_scroll = total_guidance_lines.saturating_sub(guidance_inner_h) as u16;
    app.guidance_scroll_max.set(max_guidance_scroll);
    let guidance_scroll = app.guidance_scroll.min(max_guidance_scroll);

    let guidance_title = if max_guidance_scroll > 0 {
        let scroll_hint = if chunks[1].width >= 46 {
            " (Scroll: [ / ] or PgUp/PgDn) "
        } else {
            " ([/]) "
        };
        if guidance_scroll == 0 {
            format!(
                " Guidance [↓+{}] {}",
                max_guidance_scroll,
                scroll_hint.trim_start()
            )
        } else if guidance_scroll >= max_guidance_scroll {
            format!(
                " Guidance [↑+{}] {}",
                guidance_scroll,
                scroll_hint.trim_start()
            )
        } else {
            format!(
                " Guidance [↕+{}/{}] {}",
                guidance_scroll,
                max_guidance_scroll,
                scroll_hint.trim_start()
            )
        }
    } else {
        " Guidance & Server Tips ".to_string()
    };
    let guidance_block = Block::default()
        .borders(Borders::ALL)
        .title(guidance_title)
        .style(Style::default().fg(app.theme.border_focused));

    let guidance_p = Paragraph::new(guidance_lines)
        .block(guidance_block)
        .scroll((guidance_scroll, 0))
        .wrap(Wrap { trim: false });
    frame.render_widget(guidance_p, chunks[1]);
}

fn build_vm_details(app: &App) -> Vec<Line<'_>> {
    if let Some(vm) = app.vms.get(app.selected_index) {
        let mut lines = Vec::new();

        let status_color = status_color(app, &vm.status);

        lines.push(Line::from(vec![
            Span::styled(
                "Name: ",
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                &vm.config.name,
                Style::default()
                    .fg(app.theme.fg_primary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  │  ", Style::default().fg(app.theme.fg_muted)),
            Span::styled(
                "Status: ",
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                vm.status.to_string(),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  │  ", Style::default().fg(app.theme.fg_muted)),
            Span::styled(
                "Firmware: ",
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{:?}", vm.config.firmware),
                Style::default().fg(app.theme.fg_primary),
            ),
        ]));

        let boot = vm.config.boot_order.as_deref().unwrap_or("default");
        lines.push(Line::from(vec![
            Span::styled(
                "Boot Order: ",
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(boot, Style::default().fg(app.theme.fg_primary)),
        ]));

        // Port forwards (only active if User NAT network is present)
        if vm.config.has_user_nat_network() && !vm.config.port_forwards.is_empty() {
            let pf_str = vm
                .config
                .port_forwards
                .iter()
                .map(|pf| format!("{}:{}->{}", pf.proto, pf.host, pf.guest))
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(Line::from(vec![
                Span::styled(
                    "Port Forwards: ",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(pf_str, Style::default().fg(app.theme.fg_primary)),
            ]));
        }

        // Networks
        lines.push(Line::from(Span::styled(
            format!("Networks ({}):", vm.config.networks.len()),
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD),
        )));

        for (idx, net) in vm.config.networks.iter().enumerate() {
            let nic_id = format!("nic{}", idx);
            let is_up = !vm.nic_down.contains(&nic_id);
            let state_str = if is_up { "UP" } else { "DOWN" };
            let state_color = if is_up {
                app.theme.accent_green
            } else {
                app.theme.accent_red
            };

            let mut tap_missing = false;
            let type_str = match net.network_type {
                crate::config::NetworkType::User => format!("User NAT (10.0.{}.0/24)", 2 + idx),
                crate::config::NetworkType::Isolated => format!("Isolated (VLAN {})", 1234 + idx),
                crate::config::NetworkType::Tap => {
                    let ifname = net.tap_ifname.as_deref().unwrap_or("tap0");
                    if !crate::system::interface_exists(ifname) {
                        tap_missing = true;
                    }
                    format!("Host TAP ({})", ifname)
                }
            };

            let mut spans = vec![
                Span::styled(
                    format!("  [{}] {} ({}) - ", idx, nic_id, net.model),
                    Style::default().fg(app.theme.fg_primary),
                ),
                Span::styled(
                    state_str,
                    Style::default()
                        .fg(state_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" - {}", type_str),
                    Style::default().fg(app.theme.fg_secondary),
                ),
            ];
            if tap_missing {
                spans.push(Span::styled(
                    " [⚠ missing on host]",
                    Style::default()
                        .fg(app.theme.accent_red)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            lines.push(Line::from(spans));
        }

        // Drives
        lines.push(Line::from(Span::styled(
            format!("Drives ({}):", vm.config.drives.len()),
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD),
        )));

        for (idx, drive) in vm.config.drives.iter().enumerate() {
            let overlay_str = if drive.overlay { " [overlay]" } else { "" };
            let ro_str = if drive.readonly { " [ro]" } else { "" };
            let mpath_str = if drive.effective_paths() > 1 {
                format!(" [{} paths]", drive.effective_paths())
            } else {
                "".to_string()
            };
            let sector_str = if drive.sector_size != 512 {
                format!(" [{}B]", drive.sector_size)
            } else {
                "".to_string()
            };
            let size_str = if let Some(s) = drive.size_gib {
                format!(" ({}G)", s)
            } else {
                "".to_string()
            };
            let flags = format!("{}{}{}{}", mpath_str, sector_str, overlay_str, ro_str);

            let drive_line = Line::from(vec![
                Span::styled(
                    format!(
                        "  [{}] {:?} {:?}{} - ",
                        idx, drive.bus, drive.media, size_str
                    ),
                    Style::default().fg(app.theme.fg_primary),
                ),
                Span::styled(
                    drive.path.display().to_string(),
                    Style::default().fg(app.theme.fg_secondary),
                ),
                Span::styled(flags, Style::default().fg(app.theme.accent_yellow)),
            ]);
            lines.push(drive_line);
        }

        lines
    } else {
        vec![Line::from(
            "No VM selected or no machine configurations found in ~/.config/barelab/machines/",
        )]
    }
}

pub(crate) async fn handle_dashboard_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('q') => {
            app.should_quit = true;
        }
        KeyCode::Char('c') => {
            app.open_create_vm();
        }
        KeyCode::Char('e') => {
            app.open_edit_vm();
        }
        KeyCode::Char('t') | KeyCode::Char('T') => {
            app.toggle_theme();
        }
        KeyCode::Up => {
            app.select_prev();
            app.guidance_scroll = 0;
            app.details_scroll = 0;
        }
        KeyCode::Down => {
            app.select_next();
            app.guidance_scroll = 0;
            app.details_scroll = 0;
        }
        KeyCode::Char('{') | KeyCode::Char('<') => {
            app.details_scroll = app
                .details_scroll
                .min(app.details_scroll_max.get())
                .saturating_sub(2);
        }
        KeyCode::Char('}') | KeyCode::Char('>') => {
            app.details_scroll = app
                .details_scroll
                .saturating_add(2)
                .min(app.details_scroll_max.get());
        }
        KeyCode::PageDown | KeyCode::Char(']') => {
            app.guidance_scroll = app
                .guidance_scroll
                .saturating_add(3)
                .min(app.guidance_scroll_max.get());
        }
        KeyCode::PageUp | KeyCode::Char('[') => {
            app.guidance_scroll = app
                .guidance_scroll
                .min(app.guidance_scroll_max.get())
                .saturating_sub(3);
        }
        KeyCode::Char('s') => {
            app.start_selected().await;
        }
        KeyCode::Char('d') => {
            app.stop_selected();
        }
        KeyCode::Char('k') => {
            app.force_kill_selected().await;
        }
        KeyCode::Char('p') => {
            app.pause_resume_selected();
        }
        KeyCode::Char('n') => {
            app.toggle_network_link_selected();
        }
        KeyCode::Char('g') => {
            app.launch_spice_selected();
        }
        KeyCode::Char('v') => {
            if !app.vms.is_empty() {
                app.serial_scroll = 0;
                app.active_view = ActiveView::SerialViewer;
            }
        }
        KeyCode::Char('i') => {
            if !app.vms.is_empty() {
                app.active_view = ActiveView::InteractiveConsole;
            }
        }
        KeyCode::Char('o') | KeyCode::Char('O') => {
            if !app.vms.is_empty() {
                app.open_command_inspect();
            }
        }
        KeyCode::Char('r') => {
            let _ = app.reload_configs();
        }
        KeyCode::Char('u') | KeyCode::Char('U') => {
            app.reset_nvram_selected();
        }
        KeyCode::Char('?') => {
            app.active_view = ActiveView::HelpPopup;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_visual_line_count_wrapping() {
        let lines = vec![
            Line::from("Short line"),
            Line::from("A moderately long line that fits within forty columns."),
            Line::from(vec![
                Span::raw("  [0] Scsi Disk (20G) - "),
                Span::raw(
                    "/home/aiuser/.local/share/barelab/disks/my-vm-with-a-very-long-file-path-that-will-wrap.qcow2",
                ),
                Span::raw(" [overlay]"),
            ]),
        ];

        // At full width (200 columns), each line takes 1 visual line
        assert_eq!(visual_line_count(&lines, 200), 3);

        // At width 40, line 2 wraps to 2 lines, line 3 wraps to 3+ lines
        let wrapped_count = visual_line_count(&lines, 40);
        assert!(wrapped_count >= 5);

        // Exact multiple corner cases on a 30-column card:
        // 1. Standalone exact multiple of width (60 chars = exactly 2 full lines)
        let exact_standalone = vec![Line::from("x".repeat(60))];
        assert_eq!(visual_line_count(&exact_standalone, 30), 2);

        // 2. Exact multiple followed by trailing text wraps to next line (2 full lines + 1 partial line = 3)
        let exact_trailing = vec![Line::from(vec![
            Span::raw("x".repeat(60)),
            Span::raw(" [overlay]"),
        ])];
        assert_eq!(visual_line_count(&exact_trailing, 30), 3);

        // 3. Prefix text on line 1, then exact multiple wrapping across lines 2 & 3, then trailing text on line 4
        let prefix_exact = vec![Line::from(vec![
            Span::raw("pre "),
            Span::raw("x".repeat(60)),
            Span::raw(" [overlay]"),
        ])];
        assert_eq!(visual_line_count(&prefix_exact, 30), 4);

        // 4. Exact single-width word (30 chars = 1 full line) with and without trailing word
        let exact_single = vec![Line::from("x".repeat(30))];
        assert_eq!(visual_line_count(&exact_single, 30), 1);

        let exact_single_trailing = vec![Line::from(vec![
            Span::raw("x".repeat(30)),
            Span::raw(" next"),
        ])];
        assert_eq!(visual_line_count(&exact_single_trailing, 30), 2);

        // 5. Words fitting right up to the margin whose trailing space would overflow must not wrap prematurely
        // "12345 " (len 6) + "7890 " (trimmed len 4, total 10) fits on a 10-column line with trailing space trimmed
        let trailing_space_at_edge = vec![Line::from("12345 7890 ")];
        assert_eq!(visual_line_count(&trailing_space_at_edge, 10), 1);

        let trailing_space_then_next = vec![Line::from("12345 7890 next")];
        assert_eq!(visual_line_count(&trailing_space_then_next, 10), 2);

        // Empty line takes 1 visual row
        let empty = vec![Line::from("")];
        assert_eq!(visual_line_count(&empty, 30), 1);

        // Width 0 returns logical line count safely
        assert_eq!(visual_line_count(&lines, 0), 3);
    }

    #[tokio::test]
    async fn test_details_scroll_clamping() {
        let root =
            std::env::temp_dir().join(format!("barelab-details-test-{}", std::process::id()));
        let paths = crate::paths::AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let _ = std::fs::create_dir_all(&paths.config_dir);
        let (_tx, rx) =
            tokio::sync::watch::channel(std::sync::Arc::new(crate::host_info::HostInfo::default()));
        let mut app = App::new(paths, rx).unwrap();

        let cfg = crate::config::MachineConfig {
            name: "test-vm".to_string(),
            arch: "x86_64".to_string(),
            firmware: crate::config::Firmware::Bios,
            vcpu: 2,
            memory_mib: 2048,
            boot_order: None,
            drives: vec![],
            networks: vec![],
            port_forwards: vec![],
            spice: None,
            tpm_enabled: false,
            ipmi_bmc: false,
            watchdog: false,
        };
        app.vms.push(crate::tui::app::VmState::new(cfg, &app.paths));

        // Excess scroll value beyond max_scroll (which is small/0 here)
        app.details_scroll = 999;
        app.guidance_scroll = 999;

        let backend = ratatui::backend::TestBackend::new(80, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                render_vm_details_and_serial_preview(f, &app, Rect::new(0, 0, 40, 20));
            })
            .unwrap();

        // Rendering borrows &App without mutating scroll offsets, but populates max values
        assert_eq!(app.details_scroll, 999);
        assert_eq!(app.details_scroll_max.get(), 0);
        assert_eq!(app.guidance_scroll, 999);
        let max_guidance = app.guidance_scroll_max.get();

        // Clamping happens in key handler
        handle_dashboard_keys(&mut app, KeyEvent::from(KeyCode::Char('}'))).await;
        assert_eq!(app.details_scroll, 0);

        handle_dashboard_keys(&mut app, KeyEvent::from(KeyCode::Char(']'))).await;
        assert_eq!(app.guidance_scroll, max_guidance);

        handle_dashboard_keys(&mut app, KeyEvent::from(KeyCode::Char('['))).await;
        assert_eq!(app.guidance_scroll, max_guidance.saturating_sub(3));

        let _ = std::fs::remove_dir_all(&root);
    }
}
