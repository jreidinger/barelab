//! Testbed guidance and troubleshooting tips displayed on the fleet dashboard.

use crate::tui::app::App;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

pub(crate) fn build_testbed_guidance(app: &App) -> Vec<Line<'static>> {
    if let Some(vm) = app.vms.get(app.selected_index) {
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
    }
}
