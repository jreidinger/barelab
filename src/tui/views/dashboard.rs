//! Fleet dashboard: VM table, details pane with serial preview.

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

    let details_text = if let Some(vm) = app.vms.get(app.selected_index) {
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

            glines.push(Line::from(vec![Span::styled(
                format!("◆ Network Throttling & Host TAP ({}):", ifname),
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            )]));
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
            let host_ip = app
                .host_info
                .borrow()
                .ipv4(ifname)
                .cloned()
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
        glines.push(Line::from(vec![Span::styled(
            "◆ Enterprise Proxy Testing:",
            Style::default()
                .fg(app.theme.accent_green)
                .add_modifier(Modifier::BOLD),
        )]));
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
            glines.push(Line::from(vec![Span::styled(
                "◆ Inbound Guest Access (Host TAP Mode):",
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            )]));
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
                Span::styled("  │  Web: ", Style::default().fg(app.theme.fg_secondary)),
                Span::styled(
                    "https://192.168.100.2/",
                    Style::default()
                        .fg(app.theme.accent_yellow)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![Span::styled(
                format!(
                    "  (Direct Layer-2 on {}; QEMU localhost port forwarding is not used).",
                    ifname
                ),
                Style::default().fg(app.theme.fg_muted),
            )]));
        } else if !vm.config.port_forwards.is_empty() {
            glines.push(Line::from(vec![Span::styled(
                "◆ Inbound Guest Access (User NAT Port Forwards):",
                Style::default()
                    .fg(app.theme.accent_cyan)
                    .add_modifier(Modifier::BOLD),
            )]));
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
            glines.push(Line::from(vec![Span::styled(
                "  (Requires corresponding service e.g. sshd or web server active inside guest).",
                Style::default().fg(app.theme.fg_muted),
            )]));
        }

        // 4. USB Boot / Target Disk Ambiguity
        let has_usb = vm
            .config
            .drives
            .iter()
            .any(|d| d.bus == crate::config::DriveBus::Usb);
        glines.push(Line::from(""));
        glines.push(Line::from(vec![Span::styled(
            "◆ Bare-Metal USB Media:",
            Style::default()
                .fg(app.theme.accent_magenta)
                .add_modifier(Modifier::BOLD),
        )]));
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
        glines.push(Line::from(vec![Span::styled(
            "◆ Server Hardware Inspection (From Host):",
            Style::default()
                .fg(app.theme.border_normal)
                .add_modifier(Modifier::BOLD),
        )]));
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
            glines.push(Line::from(vec![Span::styled(
                "             (verify PCR measurements from host without touching guest)",
                Style::default().fg(app.theme.fg_muted),
            )]));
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
                Span::styled(
                    " (arms timer; triggers hardware reset in 60s)",
                    Style::default().fg(app.theme.fg_secondary),
                ),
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
                Span::styled(
                    " (uses /dev/ipmi0 KCS chip)",
                    Style::default().fg(app.theme.fg_secondary),
                ),
            ]));
            glines.push(Line::from(vec![
                Span::styled(
                    "             (Note: QEMU emulates in-band KCS; for host RMCP+ LAN UDP, run: 'vbmc add <vm> --port 6230')",
                    Style::default().fg(app.theme.fg_muted),
                ),
            ]));
        }
        // 6. UEFI / NVRAM State & Fast Installer Reset Loop
        if vm.config.firmware != crate::config::Firmware::Bios {
            let vars_path = app.paths.vars_path(&vm.config.name);
            glines.push(Line::from(""));
            glines.push(Line::from(vec![Span::styled(
                "◆ UEFI / NVRAM State & Fast Reset Loop:",
                Style::default()
                    .fg(app.theme.accent_yellow)
                    .add_modifier(Modifier::BOLD),
            )]));
            glines.push(Line::from(vec![
                Span::styled(
                    "  Reset NVRAM:   ",
                    Style::default()
                        .fg(app.theme.accent_cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("rm {}", vars_path.display()),
                    Style::default()
                        .fg(app.theme.fg_primary)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            glines.push(Line::from(vec![Span::styled(
                "                 (Installer efibootmgr overrides -boot order once written; delete .vars.fd to restore clean boot order)",
                Style::default().fg(app.theme.fg_muted),
            )]));
            if vm.config.tpm_enabled {
                let tpm_dir = app.paths.tpm_dir(&vm.config.name);
                glines.push(Line::from(vec![
                    Span::styled(
                        "  Reset TPM:     ",
                        Style::default()
                            .fg(app.theme.accent_cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("rm -rf {}", tpm_dir.display()),
                        Style::default()
                            .fg(app.theme.fg_primary)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                glines.push(Line::from(vec![Span::styled(
                    "                 (Clears persistent TPM NVRAM keys and PCR measurements)",
                    Style::default().fg(app.theme.fg_muted),
                )]));
            }
            if vm.config.firmware == crate::config::Firmware::UefiSecureBoot {
                glines.push(Line::from(vec![
                    Span::styled(
                        "  Secure Boot:   ",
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
        _ => {}
    }
}
