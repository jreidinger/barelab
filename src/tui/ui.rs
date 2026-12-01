use crate::tui::app::{ActiveView, App};
use crate::tui::create_vm::FormField;
use crate::tui::network_manager::NetworkFocus;
use crate::tui::port_forward::PfFocus;
use crate::tui::storage_manager::StorageFocus;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Row, Table, Wrap},
    Frame,
};

pub fn render(frame: &mut Frame, app: &mut App) {
    if frame.area().width < 60 || frame.area().height < 14 {
        let warn_p = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "  barelab: Terminal window is too small",
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            )),
            Line::from(format!(
                "  Current size: {}x{}  │  Minimum required: 60x14",
                frame.area().width,
                frame.area().height
            )),
            Line::from("  Please enlarge or maximize your terminal window."),
        ])
        .block(Block::default().borders(Borders::ALL).title(" Window Too Small "));
        frame.render_widget(warn_p, frame.area());
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Header
            Constraint::Min(10),   // Main Content
            Constraint::Length(1), // Status notification
            Constraint::Length(1), // Help / Keybindings footer
        ])
        .split(frame.area());

    render_header(frame, app, chunks[0]);

    match app.active_view {
        ActiveView::FleetDashboard => render_dashboard(frame, app, chunks[1]),
        ActiveView::SerialViewer => render_serial_view(frame, app, chunks[1], false),
        ActiveView::InteractiveConsole => render_serial_view(frame, app, chunks[1], true),
        ActiveView::CreateVm => render_create_vm(frame, app, chunks[1]),
        ActiveView::FileBrowser => render_file_browser(frame, app, chunks[1]),
        ActiveView::PortForwarding => render_port_forwarding(frame, app, chunks[1]),
        ActiveView::StorageManager => render_storage_manager(frame, app, chunks[1]),
        ActiveView::NetworkManager => render_network_manager(frame, app, chunks[1]),
        ActiveView::NicTogglePopup => {
            render_dashboard(frame, app, chunks[1]);
            render_nic_toggle_popup(frame, app, frame.area());
        }
        ActiveView::CommandInspect => {
            render_dashboard(frame, app, chunks[1]);
            render_command_inspect_popup(frame, app, frame.area());
        }
    }

    render_status_bar(frame, app, chunks[2]);
    render_footer(frame, app, chunks[3]);
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let vm_count = app.vms.len();
    let theme_mode_str = match app.theme.mode {
        crate::tui::theme::ThemeMode::Dark => "Dark",
        crate::tui::theme::ThemeMode::Light => "Light",
    };
    let header_line = Line::from(vec![
        Span::styled(
            " barelab ",
            Style::default()
                .fg(app.theme.accent_cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("│ Bare-Metal OS Installer Testbed │ "),
        Span::styled(
            format!("{} Machines", vm_count),
            Style::default().fg(app.theme.fg_primary),
        ),
        Span::raw(" │ Config: "),
        Span::styled(
            app.paths.config_dir.display().to_string(),
            Style::default().fg(app.theme.fg_secondary),
        ),
        Span::raw(" │ "),
        Span::styled(
            format!("[t] Theme: {}", theme_mode_str),
            Style::default()
                .fg(app.theme.accent_yellow)
                .add_modifier(Modifier::BOLD),
        ),
    ]);

    let header_block = Block::default()
        .borders(Borders::ALL)
        .title(" barelab ")
        .title_alignment(Alignment::Left)
        .style(
            Style::default()
                .fg(app.theme.border_normal)
                .add_modifier(Modifier::BOLD),
        );

    let paragraph = Paragraph::new(header_line)
        .block(header_block)
        .alignment(Alignment::Left);

    frame.render_widget(paragraph, area);
}

fn render_dashboard(frame: &mut Frame, app: &mut App, area: Rect) {
    let horizontal_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    render_vm_table(frame, app, horizontal_chunks[0]);
    render_vm_details_and_serial_preview(frame, app, horizontal_chunks[1]);
}

fn render_vm_table(frame: &mut Frame, app: &App, area: Rect) {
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

        let status_color = match vm.status.as_str() {
            "RUNNING" => app.theme.accent_green,
            "PAUSED" => app.theme.accent_yellow,
            "STOPPED" => app.theme.fg_muted,
            _ => app.theme.accent_red,
        };

        let link_summary = if vm.nic_links.is_empty() {
            "-".to_string()
        } else if vm.nic_links.len() == 1 {
            let up = *vm.nic_links.values().next().unwrap_or(&true);
            if up {
                "UP".to_string()
            } else {
                "DOWN".to_string()
            }
        } else {
            let up_count = vm.nic_links.values().filter(|&&up| up).count();
            format!("{}/{} UP", up_count, vm.nic_links.len())
        };

        let link_color = if vm.nic_links.values().any(|&up| up) {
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
                vm.status.clone(),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(vm.config.arch.clone(), Style::default().fg(app.theme.fg_primary)),
            Span::styled(vm.config.vcpu.to_string(), Style::default().fg(app.theme.fg_primary)),
            Span::styled(vm.config.memory_mib.to_string(), Style::default().fg(app.theme.fg_primary)),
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

fn render_vm_details_and_serial_preview(frame: &mut Frame, app: &App, area: Rect) {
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

    let details_text = if let Some(vm) = app.vms.get(app.selected_index) {
        let mut lines = Vec::new();

        let status_color = if vm.status == "RUNNING" {
            app.theme.accent_green
        } else if vm.status == "PAUSED" {
            app.theme.accent_yellow
        } else if vm.status.starts_with("FAILED") {
            app.theme.accent_red
        } else {
            app.theme.fg_muted
        };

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
                &vm.status,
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
            let is_up = *vm.nic_links.get(&nic_id).unwrap_or(&true);
            let state_str = if is_up { "UP" } else { "DOWN" };
            let state_color = if is_up {
                app.theme.accent_green
            } else {
                app.theme.accent_red
            };

            let type_str = match net.network_type {
                crate::config::NetworkType::User => format!("User NAT (10.0.{}.0/24)", 2 + idx),
                crate::config::NetworkType::Isolated => format!("Isolated (VLAN {})", 1234 + idx),
                crate::config::NetworkType::Tap => {
                    format!("Host TAP ({})", net.tap_ifname.as_deref().unwrap_or("tap0"))
                }
            };

            let net_line = Line::from(vec![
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
            ]);
            lines.push(net_line);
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
    };

    let details_p = Paragraph::new(details_text)
        .block(details_block)
        .wrap(Wrap { trim: true });
    frame.render_widget(details_p, chunks[0]);

    // Testbed Guidance & Quick Tips Card (Replaces serial preview on main dashboard)
    let guidance_lines = if let Some(vm) = app.vms.get(app.selected_index) {
        let mut glines = Vec::new();

        // 1. Network Throttling / TAP setup
        let tap_nic = vm
            .config
            .networks
            .iter()
            .find(|n| n.network_type == crate::config::NetworkType::Tap);
        if let Some(tn) = tap_nic {
            let ifname = tn.tap_ifname.as_deref().unwrap_or("tap0");
            let ip_info = app.host_info.borrow().ipv4(ifname).cloned();
            let (host_ip_str, guest_ip_str) = if let Some(info) = &ip_info {
                (
                    format!("{}/{}", info.ip, info.prefix_len),
                    "192.168.100.2/24".to_string(),
                )
            } else {
                (
                    "unassigned (setup: sudo ip addr add 192.168.100.1/24 dev tap0)".to_string(),
                    "192.168.100.2/24".to_string(),
                )
            };

            glines.push(Line::from(vec![
                Span::styled(
                    format!("◆ Network Throttling & Host TAP ({}):", ifname),
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "  Host / GW IP:     ",
                    Style::default()
                        .fg(app.theme.fg_secondary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    host_ip_str,
                    Style::default()
                        .fg(app.theme.fg_primary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "   Suggested Guest IP: ",
                    Style::default()
                        .fg(app.theme.fg_secondary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    guest_ip_str,
                    Style::default()
                        .fg(app.theme.accent_yellow)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "  Throttle link:    ",
                    Style::default()
                        .fg(app.theme.fg_secondary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        "sudo tc qdisc add dev {} root tbf rate 1mbit burst 32kbit latency 400ms",
                        ifname
                    ),
                    Style::default().fg(app.theme.accent_yellow),
                ),
            ]));
        } else {
            glines.push(Line::from(vec![
                Span::styled(
                    "◆ Network Throttling:",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    " Configure a TAP interface (F3 Network Manager) to throttle via host 'tc'.",
                    Style::default().fg(app.theme.fg_secondary),
                ),
            ]));
        }

        // 2. Enterprise Proxy Testing
        let (proxy_ip_str, proxy_hint_str) = if let Some(tn) = tap_nic {
            let ifname = tn.tap_ifname.as_deref().unwrap_or("tap0");
            let host_ip = app.host_info.borrow().ipv4(ifname).cloned()
                .map(|info| info.ip)
                .unwrap_or_else(|| "192.168.100.1".to_string());
            (
                format!("proxy=http://{}:8888", host_ip),
                format!(
                    " (points to host {} via {}; bypasses NAT/masquerade).",
                    host_ip, ifname
                ),
            )
        } else {
            (
                "proxy=http://10.0.2.2:8888".to_string(),
                " (points to host port 8888 via Slirp gateway).".to_string(),
            )
        };

        glines.push(Line::from(""));
        glines.push(Line::from(vec![
            Span::styled(
                "◆ Enterprise Proxy Testing:",
                Style::default()
                    .fg(app.theme.accent_green)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        glines.push(Line::from(vec![
            Span::styled(
                "  1. Host proxy:   ",
                Style::default()
                    .fg(app.theme.fg_secondary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "podman run -d --net=host vimagick/tinyproxy",
                Style::default()
                    .fg(app.theme.fg_primary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                " (or: zypper in tinyproxy)",
                Style::default().fg(app.theme.fg_muted),
            ),
        ]));
        glines.push(Line::from(vec![
            Span::styled(
                "  2. In installer: ",
                Style::default()
                    .fg(app.theme.fg_secondary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                proxy_ip_str,
                Style::default()
                    .fg(app.theme.accent_yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(proxy_hint_str, Style::default().fg(app.theme.fg_muted)),
        ]));

        // 3. Inbound Guest Access & Port Forwards
        glines.push(Line::from(""));
        if let Some(tn) = tap_nic {
            let ifname = tn.tap_ifname.as_deref().unwrap_or("tap0");
            glines.push(Line::from(vec![
                Span::styled(
                    "◆ Inbound Guest Access (Host TAP Mode):",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "  Direct access to Guest IP: ",
                    Style::default().fg(app.theme.fg_secondary),
                ),
                Span::styled(
                    "ssh root@192.168.100.2",
                    Style::default()
                        .fg(app.theme.fg_primary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "  │  Web: ",
                    Style::default().fg(app.theme.fg_secondary),
                ),
                Span::styled(
                    "https://192.168.100.2/",
                    Style::default()
                        .fg(app.theme.accent_yellow)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    format!(
                        "  (Direct Layer-2 on {}; QEMU localhost port forwarding is not used).",
                        ifname
                    ),
                    Style::default().fg(app.theme.fg_muted),
                ),
            ]));
        } else if !vm.config.port_forwards.is_empty() {
            glines.push(Line::from(vec![
                Span::styled(
                    "◆ Inbound Guest Access (User NAT Port Forwards):",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            for pf in &vm.config.port_forwards {
                let cmd_str = match pf.guest {
                    22 => format!("ssh -p {} root@localhost", pf.host),
                    80 => format!("http://localhost:{}/", pf.host),
                    443 => format!("https://localhost:{}/ (use 'https://')", pf.host),
                    _ => format!("localhost:{} -> guest:{}", pf.host, pf.guest),
                };
                glines.push(Line::from(vec![
                    Span::styled(
                        format!(
                            "  {}/{} -> {}: ",
                            pf.proto.as_upper_str(),
                            pf.host,
                            pf.guest
                        ),
                        Style::default().fg(app.theme.fg_secondary),
                    ),
                    Span::styled(
                        cmd_str,
                        Style::default()
                            .fg(app.theme.fg_primary)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
            }
            glines.push(Line::from(vec![
                Span::styled(
                    "  (Requires corresponding service e.g. sshd or web server active inside guest).",
                    Style::default().fg(app.theme.fg_muted),
                ),
            ]));
        }

        // 4. USB Boot / Target Disk Ambiguity
        let has_usb = vm
            .config
            .drives
            .iter()
            .any(|d| d.bus == crate::config::DriveBus::Usb);
        glines.push(Line::from(""));
        glines.push(Line::from(vec![
            Span::styled(
                "◆ Bare-Metal USB Media:",
                Style::default()
                    .fg(app.theme.accent_magenta)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        if has_usb {
            glines.push(Line::from(Span::styled(
                "  Installer media on USB bus (/dev/sda). Internal disks on SATA/NVMe/SCSI.",
                Style::default().fg(app.theme.fg_secondary),
            )));
        } else {
            glines.push(Line::from(Span::styled(
                "  Tip: Attach installer ISO with Bus=Usb in F2 to test physical USB drive ordering.",
                Style::default().fg(app.theme.fg_secondary),
            )));
        }

        // 5. Server Hardware Inspection & Testing (From Host)
        glines.push(Line::from(""));
        glines.push(Line::from(vec![
            Span::styled(
                "◆ Server Hardware Inspection (From Host):",
                Style::default()
                    .fg(app.theme.border_normal)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        if vm.config.tpm_enabled {
            let tpm_sock = app.paths.tpm_socket_path(&vm.config.name);
            glines.push(Line::from(vec![
                Span::styled(
                    "  TPM 2.0:   ",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("TCTI=\"swtpm:path={}\" tpm2_pcrread", tpm_sock.display()),
                    Style::default()
                        .fg(app.theme.fg_primary)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "             (verify PCR measurements from host without touching guest)",
                    Style::default().fg(app.theme.fg_muted),
                ),
            ]));
        }
        if vm.config.watchdog {
            glines.push(Line::from(vec![
                Span::styled(
                    "  Watchdog:  ",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "In guest: echo 1 > /dev/watchdog",
                    Style::default()
                        .fg(app.theme.fg_primary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" (arms timer; triggers hardware reset in 60s)", Style::default().fg(app.theme.fg_secondary)),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "             (Hardware reset cuts CPU instantly; QEMU reset event is logged on host in journalctl)",
                    Style::default().fg(app.theme.fg_muted),
                ),
            ]));
        }
        if vm.config.ipmi_bmc {
            glines.push(Line::from(vec![
                Span::styled(
                    "  IPMI BMC:  ",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "In guest: ipmitool -I open mc info",
                    Style::default()
                        .fg(app.theme.fg_primary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" (uses /dev/ipmi0 KCS chip)", Style::default().fg(app.theme.fg_secondary)),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "             (Note: QEMU emulates in-band KCS; for host RMCP+ LAN UDP, run: 'vbmc add <vm> --port 6230')",
                    Style::default().fg(app.theme.fg_muted),
                ),
            ]));
        }
        if vm.config.firmware == crate::config::Firmware::UefiSecureBoot {
            glines.push(Line::from(vec![
                Span::styled(
                    "  Firmware:  ",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "UEFI Secure Boot active with SMM and pre-enrolled Microsoft/openSUSE keys.",
                    Style::default().fg(app.theme.fg_secondary),
                ),
            ]));
        }

        glines
    } else {
        vec![Line::from(
            "Select a machine to view testbed guidance and bare-metal tips.",
        )]
    };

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

fn render_serial_view(frame: &mut Frame, app: &App, area: Rect, interactive: bool) {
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

fn render_status_bar(frame: &mut Frame, app: &App, area: Rect) {
    let msg: String = match app.active_view {
        ActiveView::FleetDashboard => {
            app.status_message.clone().unwrap_or_else(|| {
                "Select a VM with [↑/↓], press [s] to start or [e] to edit.".to_string()
            })
        }
        ActiveView::CreateVm => match &app.create_form.mode {
            crate::tui::create_vm::WizardMode::Create => {
                "Creating new virtual machine. Configure options and select [CREATE VM].".to_string()
            }
            crate::tui::create_vm::WizardMode::Edit { original_name } => {
                format!(
                    "Editing VM '{}'. Adjust settings and select [SAVE CHANGES].",
                    original_name
                )
            }
        },
        ActiveView::FileBrowser => {
            if let Some(fb) = &app.file_browser {
                format!(
                    "File Browser: Exploring '{}'. Type to filter, [Enter] to choose.",
                    fb.current_dir.display()
                )
            } else {
                "File Browser: Select a file or folder.".to_string()
            }
        }
        ActiveView::PortForwarding => {
            "Port Forwarding: [Tab] Navigate controls | [1/2/3] Quick Presets | [d] Delete | [Enter] Add/Done.".to_string()
        }
        ActiveView::StorageManager => {
            "Storage Manager: [Tab] Navigate | [a] Add New | [Enter/e] Edit | [d] Delete | [Esc] Save & Return.".to_string()
        }
        ActiveView::NetworkManager => {
            "Network Manager: [Tab] Navigate | [a] Add New | [Enter/e] Edit | [d] Delete | [Esc] Save & Return.".to_string()
        }
        ActiveView::NicTogglePopup => {
            "NIC Link Toggle: Select network interface to toggle UP/DOWN. [Enter] Toggle | [Esc] Cancel.".to_string()
        }
        ActiveView::CommandInspect => {
            "QEMU Command Line: Full arguments inspection. Press [Esc] or [o] to return.".to_string()
        }
        ActiveView::SerialViewer => {
            "Serial Logs: Viewing streaming console output. Press [i] for interactive mode, [Esc] to return.".to_string()
        }
        ActiveView::InteractiveConsole => {
            "Interactive Console: Keystrokes forwarded to guest. Press [Ctrl-]] or [F12] to exit.".to_string()
        }
    };

    let status_p = Paragraph::new(Span::styled(
        format!(" Status: {}", msg),
        Style::default().fg(app.theme.status_bar_fg),
    ));
    frame.render_widget(status_p, area);
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let help_text: String = match app.active_view {
        ActiveView::FleetDashboard => {
            "[c] Create  [e] Edit  [t] Theme  [s] Start  [d] Shutdown  [k] Kill  [p] Pause  [n] Net Link  [g] SPICE  [o] QEMU Cmd  [v] Serial  [i] Interactive  [r] Reload  [q] Quit".to_string()
        }
        ActiveView::CommandInspect => {
            "[Esc / o / Enter] Close Command Inspection Window".to_string()
        }
        ActiveView::SerialViewer => {
            "[i] Enter Interactive Mode  [c] Clear Buffer  [Esc/v] Back to Dashboard".to_string()
        }
        ActiveView::InteractiveConsole => {
            "[Ctrl-]] or [F12] Exit Interactive Mode and Return to Dashboard".to_string()
        }
        ActiveView::CreateVm => {
            let submit_hint = match &app.create_form.mode {
                crate::tui::create_vm::WizardMode::Create => "[Enter] Create VM",
                crate::tui::create_vm::WizardMode::Edit { .. } => "[Enter] Save Changes",
            };
            format!("[Tab/↓] Next  [Shift-Tab/↑] Prev  [Space/←/→] Toggle/Cycle  {}  [Esc] Cancel", submit_hint)
        }
        ActiveView::FileBrowser => {
            "[↑/↓] Navigate  [Enter] Open/Select  [Ctrl-N / F3] New Disk Here  [Type to Filter]  [Esc] Clear/Exit".to_string()
        }
        ActiveView::PortForwarding => {
            "[Tab] Next  [Shift-Tab] Prev  [a] Add New  [e] Edit  [1/2/3] Quick Presets  [d] Delete  [Esc] Save & Return".to_string()
        }
        ActiveView::StorageManager => {
            "[Tab] Next  [Shift-Tab] Prev  [a] Add New  [e] Edit  [F2] Browse  [d] Delete  [Enter] Action  [Esc] Save & Return".to_string()
        }
        ActiveView::NetworkManager => {
            "[Tab] Next  [Shift-Tab] Prev  [a] Add New  [e] Edit  [Space/Enter] Cycle Model/Type  [d] Delete  [Esc] Save & Return".to_string()
        }
        ActiveView::NicTogglePopup => {
            "[↑/↓] Select NIC  [Enter/Space] Toggle Link  [Esc] Cancel".to_string()
        }
    };

    let p = Paragraph::new(Span::styled(
        help_text,
        Style::default().fg(app.theme.help_footer_fg),
    ))
    .alignment(Alignment::Center);

    frame.render_widget(p, area);
}

fn render_create_vm(frame: &mut Frame, app: &App, area: Rect) {
    let form = &app.create_form;
    let title = match &form.mode {
        crate::tui::create_vm::WizardMode::Create => " Create Virtual Machine Wizard ".to_string(),
        crate::tui::create_vm::WizardMode::Edit { original_name } => {
            format!(" Edit Virtual Machine: [{}] ", original_name)
        }
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .style(Style::default().fg(app.theme.border_normal));

    let other_machines: Vec<crate::config::MachineConfig> =
        app.vms.iter().map(|v| v.config.clone()).collect();
    let disk_conflict = form
        .disk_shrink_warning()
        .or_else(|| form.disk_write_conflict_warning(&other_machines));
    let port_conflict = form.port_conflict_warning(&other_machines);

    let mut lines = Vec::new();
    let desc = match &form.mode {
        crate::tui::create_vm::WizardMode::Create => {
            "Configure a new QEMU virtual machine. Tab/Down: navigate | Space/Left/Right: toggle | Enter: submit."
        }
        crate::tui::create_vm::WizardMode::Edit { .. } => {
            "Edit machine configuration. Changes are saved to JSON. Tab/Down: navigate | Enter: submit."
        }
    };
    lines.push(Line::from(Span::styled(
        desc,
        Style::default().fg(app.theme.fg_muted),
    )));
    lines.push(Line::from(""));

    let make_field =
        |label: &str, val: &str, field: FormField, help: &str, warning: Option<&str>| -> Line {
            let is_focused = form.focused_field == field;
            let prefix = if is_focused { "▶ " } else { "  " };
            let style = if is_focused {
                Style::default()
                    .fg(app.theme.accent_yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.fg_primary)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(app.theme.border_normal)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.fg_secondary)
            };
            let help_span = if let Some(warn) = warning {
                Span::styled(
                    format!("  {}", warn),
                    Style::default()
                        .fg(app.theme.accent_red)
                        .add_modifier(Modifier::BOLD),
                )
            } else if !help.is_empty() {
                Span::styled(
                    format!("  ({})", help),
                    Style::default().fg(app.theme.fg_muted),
                )
            } else {
                Span::raw("")
            };

            Line::from(vec![
                Span::styled(prefix, style),
                Span::styled(format!("{:<26}", label), label_style),
                Span::styled(format!("[ {} ]", val), style),
                help_span,
            ])
        };

    lines.push(make_field(
        "1. VM Name:",
        &form.name,
        FormField::Name,
        "letters, digits, - _ . (max 40)",
        None,
    ));
    let fw_warn = form.uefi_missing_warning();
    let fw_str = match form.firmware {
        crate::config::Firmware::Bios => "BIOS (Legacy)",
        crate::config::Firmware::Uefi => "UEFI (Standard OVMF)",
        crate::config::Firmware::UefiSecureBoot => "UEFI Secure Boot (smm+ms-keys)",
    };
    lines.push(make_field(
        "2. Firmware:",
        fw_str,
        FormField::Firmware,
        "Space to cycle: BIOS -> UEFI -> SecureBoot",
        fw_warn.as_deref(),
    ));

    let cpu_warn = form.cpu_warning();
    let cpu_label = format!("3. vCPU Cores (host: {}):", form.host_cpus);
    lines.push(make_field(
        &cpu_label,
        &form.vcpu,
        FormField::Vcpu,
        "e.g. 2, 4",
        cpu_warn.as_deref(),
    ));

    let mem_warn = form.memory_warning();
    let mem_host_str = form
        .host_memory_mib
        .map(|m| format!("host: {} MiB", m))
        .unwrap_or_else(|| "e.g. 2048, 4096".to_string());
    let mem_label = "4. Memory (MiB):";
    lines.push(make_field(
        mem_label,
        &form.memory_mib,
        FormField::MemoryMib,
        &mem_host_str,
        mem_warn.as_deref(),
    ));

    let storage_summary = format!("{} device(s) configured", form.drives.len());
    lines.push(make_field(
        "5. Storage Devices:",
        &storage_summary,
        FormField::StorageDevices,
        "Enter or F2 to manage disks, ISOs, serials",
        disk_conflict.as_deref(),
    ));

    let net_summary = format!("{} interface(s) configured", form.networks.len());
    lines.push(make_field(
        "6. Network Interfaces:",
        &net_summary,
        FormField::NetworkInterfaces,
        "Enter or F3 to manage NICs & subnets",
        None,
    ));

    if !form.has_user_nat_network() {
        let is_all_tap = !form.networks.is_empty()
            && form
                .networks
                .iter()
                .all(|n| n.network_type == crate::config::NetworkType::Tap);
        let msg = if is_all_tap {
            "[ Disabled (Direct access via Guest IP on TAP) ]"
        } else if !form.networks.is_empty()
            && form
                .networks
                .iter()
                .all(|n| n.network_type == crate::config::NetworkType::Isolated)
        {
            "[ Disabled (Isolated VLAN has no host access) ]"
        } else {
            "[ Disabled (Requires User NAT network) ]"
        };
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                "7. Port Forwarding:       ",
                Style::default().fg(app.theme.fg_muted),
            ),
            Span::styled(msg, Style::default().fg(app.theme.fg_muted)),
            Span::styled(
                "  (F3 to add User NAT NIC)",
                Style::default().fg(app.theme.fg_muted),
            ),
        ]));
    } else {
        let pf_summary = format!("{} rule(s) configured", form.port_forwards.len());
        lines.push(make_field(
            "7. Port Forwarding:",
            &pf_summary,
            FormField::PortForwards,
            "Enter or F4 to configure rules",
            port_conflict.as_deref(),
        ));
    }

    let spice_conflict = form.spice_conflict_warning(&other_machines);
    let spice_val = if form.spice_enabled {
        format!("YES (port {})", form.spice_port)
    } else {
        "NO".to_string()
    };
    lines.push(make_field(
        "8. SPICE Graphical:",
        &spice_val,
        FormField::SpiceEnabled,
        "Space: toggle | +/-: adjust port",
        spice_conflict.as_deref(),
    ));

    lines.push(make_field(
        "9. TPM 2.0 (FDE2):",
        if form.tpm_enabled { "YES (CRB)" } else { "NO" },
        FormField::TpmEnabled,
        "Space to toggle virtual TPM 2.0 chip",
        None,
    ));

    lines.push(make_field(
        "10. IPMI BMC:",
        if form.ipmi_bmc { "YES (KCS)" } else { "NO" },
        FormField::IpmiBmc,
        "Space to toggle simulated BMC for ipmitool",
        None,
    ));

    lines.push(make_field(
        "11. Watchdog Timer:",
        if form.watchdog { "YES (i6300esb)" } else { "NO" },
        FormField::Watchdog,
        "Space to toggle auto-recovery watchdog",
        None,
    ));

    lines.push(Line::from(""));

    // Action buttons
    let submit_prefix = if form.focused_field == FormField::Submit {
        "▶ "
    } else {
        "  "
    };
    let submit_style = if form.focused_field == FormField::Submit {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Green)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Green)
    };

    let cancel_prefix = if form.focused_field == FormField::Cancel {
        "▶ "
    } else {
        "  "
    };
    let cancel_style = if form.focused_field == FormField::Cancel {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Red)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Red)
    };

    let submit_btn_label = match &form.mode {
        crate::tui::create_vm::WizardMode::Create => " [ CREATE VM ] ",
        crate::tui::create_vm::WizardMode::Edit { .. } => " [ SAVE CHANGES ] ",
    };

    lines.push(Line::from(vec![
        Span::raw("    "),
        Span::styled(submit_prefix, Style::default().fg(Color::Yellow)),
        Span::styled(submit_btn_label, submit_style),
        Span::raw("        "),
        Span::styled(cancel_prefix, Style::default().fg(Color::Yellow)),
        Span::styled(" [ CANCEL ] ", cancel_style),
    ]));

    if let Some(err) = &form.error_message {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                " Error: ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                err,
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    let focused_line_index: u16 = match form.focused_field {
        FormField::Name => 2,
        FormField::Firmware => 3,
        FormField::Vcpu => 4,
        FormField::MemoryMib => 5,
        FormField::StorageDevices => 6,
        FormField::NetworkInterfaces => 7,
        FormField::PortForwards => 8,
        FormField::SpiceEnabled => 9,
        FormField::TpmEnabled => 10,
        FormField::IpmiBmc => 11,
        FormField::Watchdog => 12,
        FormField::Submit | FormField::Cancel => 14,
    };
    let inner_h = area.height.saturating_sub(2);
    let scroll_y = if inner_h > 0 && focused_line_index >= inner_h {
        focused_line_index - inner_h + 1
    } else {
        0
    };

    let p = Paragraph::new(lines)
        .block(block)
        .scroll((scroll_y, 0))
        .wrap(Wrap { trim: false });
    frame.render_widget(p, area);
}

fn render_file_browser(frame: &mut Frame, app: &mut App, area: Rect) {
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

fn render_port_forwarding(frame: &mut Frame, app: &App, area: Rect) {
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
        let presets_p = Paragraph::new(presets_text).block(
            Block::default()
                .borders(Borders::ALL)
                .title(presets_title),
        );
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
                    Span::styled(r.proto.as_upper_str(), Style::default().fg(app.theme.accent_cyan)),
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
                Style::default().fg(app.theme.accent_green).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[ + Add New Rule... ]",
                Style::default().fg(app.theme.accent_green).add_modifier(Modifier::BOLD),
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

        let table = Table::new(all_rows, widths).header(header).block(rules_block);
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

fn render_storage_manager(frame: &mut Frame, app: &App, area: Rect) {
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

                let sector_str = match d.sector_size {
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
                    Span::styled(format!("{:?}", d.media), Style::default().fg(app.theme.accent_cyan)),
                    Span::styled(format!("{:?}", d.bus), Style::default().fg(app.theme.accent_yellow)),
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
                    Span::styled(d.path.display().to_string(), Style::default().fg(app.theme.fg_primary)),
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
                Style::default().fg(app.theme.accent_green).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[ + Add New Storage Device... ]",
                Style::default().fg(app.theme.accent_green).add_modifier(Modifier::BOLD),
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
            "#",
            "Media",
            "Bus",
            "Size",
            "Sector",
            "Paths",
            "Path",
            "Flags",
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

        let table = Table::new(all_rows, widths).header(header).block(drives_block);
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

        let sector_label = match sm.input_sector_size {
            512 => "[ 512 B ]".to_string(),
            4096 => "[ 4 KB (4Kn) ]".to_string(),
            2048 => "[ 2 KB (Optical) ]".to_string(),
            1024 => "[ 1 KB ]".to_string(),
            8192 => "[ 8 KB ]".to_string(),
            16384 => "[ 16 KB ]".to_string(),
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
                " [ADDING NEW DEVICE] (Fill in fields and click '+ Add as New Drive') "
                    .to_string(),
                Color::Green,
            )
        };

        let line1 = Line::from(vec![
            Span::raw("Path: "),
            Span::styled(format!("[ {:<24} ]", sm.input_path), p_style),
            Span::raw(" (F2)   Size: "),
            Span::styled(format!("[ {:>3} ]", sm.input_size_gib), sz_style),
            Span::raw(" GiB (+/-)   Media: "),
            Span::styled(format!("[ {:?} ]", sm.input_media), m_style),
        ]);

        let line2 = Line::from(vec![
            Span::raw("Bus: "),
            Span::styled(format!("[ {:?} ]", sm.input_bus), b_style),
            Span::raw("   Sector: "),
            Span::styled(sector_label, sec_style),
            Span::raw("   Paths: "),
            Span::styled(paths_label, paths_style),
            Span::raw("   Overlay: "),
            Span::styled(if sm.input_overlay { "[YES]" } else { "[NO]" }, ov_style),
            Span::raw("   ReadOnly: "),
            Span::styled(if sm.input_readonly { "[YES]" } else { "[NO]" }, ro_style),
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

        if let Some(err) = &sm.error_message {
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

fn render_network_manager(frame: &mut Frame, app: &App, area: Rect) {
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
                        if let Some(info) = app.host_info.borrow().ipv4(ifname).cloned() {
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
                Style::default().fg(app.theme.accent_green).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[ + Add New Network Interface... ]",
                Style::default().fg(app.theme.accent_green).add_modifier(Modifier::BOLD),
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

        let table = Table::new(all_rows, widths).header(header).block(nics_block);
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

fn render_nic_toggle_popup(frame: &mut Frame, app: &App, area: Rect) {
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
            let is_up = *vm.nic_links.get(&nic_id).unwrap_or(&true);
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

fn render_command_inspect_popup(frame: &mut Frame, app: &App, area: Rect) {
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

        let qemu_cmd = vm.runner.command_preview();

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
        let hint_p = Paragraph::new(Span::styled(
            hint_text,
            Style::default().fg(Color::Yellow),
        ));

        let outer_p = Paragraph::new("").block(block);
        frame.render_widget(outer_p, popup_area);
        frame.render_widget(cmd_p, chunks[0]);
        frame.render_widget(hint_p, chunks[1]);
    }
}
