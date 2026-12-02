//! Create / edit VM wizard.

use crate::tui::app::{ActiveView, App};
use crate::tui::create_vm::FormField;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};

pub(crate) fn render_create_vm(frame: &mut Frame, app: &App, area: Rect) {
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
            "Configure a new QEMU virtual machine. Tab/arrows: move | +/-: change value | Space: toggle/cycle | Enter: submit."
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
        if form.watchdog {
            "YES (i6300esb)"
        } else {
            "NO"
        },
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

pub(crate) async fn handle_create_vm_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Tab | KeyCode::Down => {
            let has_nat = app.create_form.has_user_nat_network();
            app.create_form.focused_field = app.create_form.focused_field.next(has_nat);
        }
        KeyCode::BackTab | KeyCode::Up => {
            let has_nat = app.create_form.has_user_nat_network();
            app.create_form.focused_field = app.create_form.focused_field.prev(has_nat);
        }
        KeyCode::Right => {
            let has_nat = app.create_form.has_user_nat_network();
            app.create_form.focused_field = app.create_form.focused_field.next(has_nat);
        }
        KeyCode::Left => {
            let has_nat = app.create_form.has_user_nat_network();
            app.create_form.focused_field = app.create_form.focused_field.prev(has_nat);
        }
        KeyCode::F(2) => {
            app.open_storage_manager();
        }
        KeyCode::F(3) => {
            app.open_network_manager();
        }
        KeyCode::F(4) => {
            if app.create_form.has_user_nat_network() {
                app.open_port_forwarding();
            } else {
                app.status_message = Some(
                    "Port Forwarding is disabled: this VM has no User NAT network. Attach a User NAT NIC in Network Manager (F3) to enable.".to_string(),
                );
            }
        }
        KeyCode::Enter => match app.create_form.focused_field {
            FormField::StorageDevices => {
                app.open_storage_manager();
            }
            FormField::NetworkInterfaces => {
                app.open_network_manager();
            }
            FormField::PortForwards => {
                if app.create_form.has_user_nat_network() {
                    app.open_port_forwarding();
                } else {
                    app.status_message = Some(
                        "Port Forwarding is disabled: this VM has no User NAT network. Attach a User NAT NIC in Network Manager (F3) to enable.".to_string(),
                    );
                }
            }
            FormField::Submit => {
                app.submit_create_vm().await;
            }
            FormField::Cancel => {
                app.active_view = ActiveView::FleetDashboard;
            }
            FormField::Firmware
            | FormField::SpiceEnabled
            | FormField::TpmEnabled
            | FormField::IpmiBmc
            | FormField::Watchdog => {
                app.create_form.toggle_or_cycle();
            }
            _ => {
                let has_nat = app.create_form.has_user_nat_network();
                app.create_form.focused_field = app.create_form.focused_field.next(has_nat);
            }
        },
        KeyCode::Backspace => {
            let disks_dir = app.paths.disks_dir.clone();
            app.create_form.handle_backspace(&disks_dir);
        }
        KeyCode::Char(' ') => match app.create_form.focused_field {
            FormField::StorageDevices => {
                app.open_storage_manager();
            }
            FormField::NetworkInterfaces => {
                app.open_network_manager();
            }
            FormField::PortForwards => {
                if app.create_form.has_user_nat_network() {
                    app.open_port_forwarding();
                } else {
                    app.status_message = Some(
                        "Port Forwarding is disabled: this VM has no User NAT network. Attach a User NAT NIC in Network Manager (F3) to enable.".to_string(),
                    );
                }
            }
            FormField::Submit => {
                app.submit_create_vm().await;
            }
            FormField::Cancel => {
                app.active_view = ActiveView::FleetDashboard;
            }
            FormField::Firmware
            | FormField::SpiceEnabled
            | FormField::TpmEnabled
            | FormField::IpmiBmc
            | FormField::Watchdog => {
                app.create_form.toggle_or_cycle();
            }
            _ => {
                let disks_dir = app.paths.disks_dir.clone();
                app.create_form.handle_char(' ', &disks_dir);
            }
        },
        KeyCode::Char(c) => {
            let disks_dir = app.paths.disks_dir.clone();
            app.create_form.handle_char(c, &disks_dir);
        }
        _ => {}
    }
}
