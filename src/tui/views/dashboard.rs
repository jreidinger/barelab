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

pub(crate) fn render_dashboard(frame: &mut Frame, app: &mut App, area: Rect) {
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

pub(crate) fn render_vm_details_and_serial_preview(frame: &mut Frame, app: &App, area: Rect) {
    let details_h = 10u16.min(area.height.saturating_sub(6)).max(4);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(details_h), Constraint::Min(4)])
        .split(area);

    // Selected VM Details Card
    let details_block = Block::default()
        .borders(Borders::ALL)
        .title(" Selected VM Configuration ")
        .style(Style::default().fg(app.theme.border_normal));

    let details_text = build_vm_details(app);
    let details_p = Paragraph::new(details_text)
        .block(details_block)
        .wrap(Wrap { trim: true });
    frame.render_widget(details_p, chunks[0]);

    // Testbed Guidance & Quick Tips Card
    let guidance_lines = guidance::build_testbed_guidance(app);

    let guidance_title = if app.guidance_scroll > 0 {
        format!(
            " Bare-Metal Testbed Guidance [Scroll: +{}] (Scroll: [ / ] or PgUp/PgDn) ",
            app.guidance_scroll
        )
    } else {
        " Bare-Metal Testbed Guidance & Server Tips (Scroll: [ / ] or PgUp/PgDn) ".to_string()
    };
    let guidance_block = Block::default()
        .borders(Borders::ALL)
        .title(guidance_title)
        .style(Style::default().fg(app.theme.border_focused));

    let guidance_p = Paragraph::new(guidance_lines)
        .block(guidance_block)
        .scroll((app.guidance_scroll, 0))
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

        let boot = vm
            .config
            .boot_order
            .clone()
            .unwrap_or_else(|| "default".to_string());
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
        }
        KeyCode::Down => {
            app.select_next();
            app.guidance_scroll = 0;
        }
        KeyCode::PageDown | KeyCode::Char(']') => {
            app.guidance_scroll = app.guidance_scroll.saturating_add(3);
        }
        KeyCode::PageUp | KeyCode::Char('[') => {
            app.guidance_scroll = app.guidance_scroll.saturating_sub(3);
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
