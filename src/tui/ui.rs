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
    let header_text = format!(
        " barelab │ Bare-Metal OS Installer Testbed │ {} Machines │ Config: {} ",
        vm_count,
        app.paths.config_dir.display()
    );

    let header_block = Block::default()
        .borders(Borders::ALL)
        .title(" barelab ")
        .title_alignment(Alignment::Left)
        .style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        );

    let paragraph = Paragraph::new(header_text)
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
        .style(Style::default().fg(Color::Yellow))
        .height(1)
        .bottom_margin(1);

    let rows = app.vms.iter().enumerate().map(|(i, vm)| {
        let is_selected = i == app.selected_index;
        let prefix = if is_selected { "> " } else { "  " };

        let status_color = match vm.status.as_str() {
            "RUNNING" => Color::Green,
            "PAUSED" => Color::Yellow,
            "STOPPED" => Color::DarkGray,
            _ => Color::LightRed,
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
            Color::Green
        } else {
            Color::Red
        };

        let spice_str = vm
            .config
            .spice
            .as_ref()
            .filter(|s| s.enabled)
            .map(|s| s.port.to_string())
            .unwrap_or_else(|| "-".to_string());

        let cells = vec![
            Span::styled(
                format!("{}{}", prefix, vm.config.name),
                if is_selected {
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                },
            ),
            Span::styled(
                vm.status.clone(),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(vm.config.arch.clone()),
            Span::raw(vm.config.vcpu.to_string()),
            Span::raw(vm.config.memory_mib.to_string()),
            Span::styled(link_summary, Style::default().fg(link_color)),
            Span::raw(spice_str),
        ];

        let mut row = Row::new(cells).height(1);
        if is_selected {
            row = row.style(Style::default().bg(Color::Rgb(30, 40, 60)));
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
            .style(Style::default().fg(Color::Cyan)),
    );

    frame.render_widget(table, area);
}

fn render_vm_details_and_serial_preview(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    // Selected VM Details Card
    let details_block = Block::default()
        .borders(Borders::ALL)
        .title(" Selected VM Configuration ")
        .style(Style::default().fg(Color::Cyan));

    let details_text = if let Some(vm) = app.vms.get(app.selected_index) {
        let mut lines = Vec::new();

        let status_color = if vm.status == "RUNNING" {
            Color::Green
        } else if vm.status == "PAUSED" {
            Color::Yellow
        } else if vm.status.starts_with("FAILED") {
            Color::LightRed
        } else {
            Color::DarkGray
        };

        lines.push(Line::from(vec![
            Span::styled("Name: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(&vm.config.name),
            Span::raw("  │  "),
            Span::styled("Status: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(
                &vm.status,
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  │  "),
            Span::styled("Firmware: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(format!("{:?}", vm.config.firmware)),
        ]));

        let boot = vm
            .config
            .boot_order
            .clone()
            .unwrap_or_else(|| "default".to_string());
        lines.push(Line::from(vec![
            Span::styled(
                "Boot Order: ",
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(boot),
        ]));

        // Port forwards
        if !vm.config.port_forwards.is_empty() {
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
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::raw(pf_str),
            ]));
        }

        // Networks
        lines.push(Line::from(Span::styled(
            format!("Networks ({}):", vm.config.networks.len()),
            Style::default().add_modifier(Modifier::BOLD),
        )));

        for (idx, net) in vm.config.networks.iter().enumerate() {
            let nic_id = format!("nic{}", idx);
            let is_up = *vm.nic_links.get(&nic_id).unwrap_or(&true);
            let state_str = if is_up { "UP" } else { "DOWN" };
            let state_color = if is_up { Color::Green } else { Color::Red };

            let type_str = match net.network_type {
                crate::config::NetworkType::User => format!("User NAT (10.0.{}.0/24)", 2 + idx),
                crate::config::NetworkType::Isolated => format!("Isolated (VLAN {})", 1234 + idx),
            };

            let net_line = Line::from(vec![
                Span::styled(
                    format!("  [{}] {} ({}) - ", idx, nic_id, net.model),
                    Style::default().fg(Color::Gray),
                ),
                Span::styled(
                    state_str,
                    Style::default()
                        .fg(state_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" - {}", type_str),
                    Style::default().fg(Color::DarkGray),
                ),
            ]);
            lines.push(net_line);
        }

        // Drives
        lines.push(Line::from(Span::styled(
            format!("Drives ({}):", vm.config.drives.len()),
            Style::default().add_modifier(Modifier::BOLD),
        )));

        for (idx, drive) in vm.config.drives.iter().enumerate() {
            let overlay_str = if drive.overlay { " [overlay]" } else { "" };
            let ro_str = if drive.readonly { " [ro]" } else { "" };
            let serial_str = if let Some(s) = &drive.serial {
                format!(" [serial: {}]", s)
            } else {
                "".to_string()
            };
            let drive_line = format!(
                "  [{}] {:?} {:?} - {}{}{}{}",
                idx,
                drive.bus,
                drive.media,
                drive.path.display(),
                serial_str,
                overlay_str,
                ro_str
            );
            lines.push(Line::from(Span::styled(
                drive_line,
                Style::default().fg(Color::Gray),
            )));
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

    // Serial Preview Card
    let serial_block = Block::default()
        .borders(Borders::ALL)
        .title(" Serial Console (Recent Preview) ")
        .style(Style::default().fg(Color::Cyan));

    let serial_lines = if let Some(vm) = app.vms.get(app.selected_index) {
        let lines = vm.serial.get_lines();
        let last_lines: Vec<Line> = lines
            .into_iter()
            .rev()
            .take(15)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(Line::from)
            .collect();
        if last_lines.is_empty() {
            vec![Line::from(Span::styled(
                "Serial console idle or not connected.",
                Style::default().fg(Color::DarkGray),
            ))]
        } else {
            last_lines
        }
    } else {
        vec![]
    };

    let serial_p = Paragraph::new(serial_lines)
        .block(serial_block)
        .wrap(Wrap { trim: false });
    frame.render_widget(serial_p, chunks[1]);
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
            "Storage Manager: [Tab] Navigate controls | [F2/Enter on Path] Browse | [d] Delete | [Enter on Add] Add Drive | [Esc] Done.".to_string()
        }
        ActiveView::NetworkManager => {
            "Network Manager: [Tab] Navigate controls | [Enter on Model/Type] Cycle | [d] Delete | [Enter on Add] Add NIC | [Esc] Done.".to_string()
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
        Style::default().fg(Color::Yellow),
    ));
    frame.render_widget(status_p, area);
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let help_text: String = match app.active_view {
        ActiveView::FleetDashboard => {
            "[c] Create  [e] Edit  [s] Start  [d] Shutdown  [k] Kill  [p] Pause  [n] Net Link  [g] SPICE  [o] QEMU Cmd  [v] Serial  [i] Interactive  [r] Reload  [q] Quit".to_string()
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
            "[1] SSH Preset  [2] HTTP Preset  [3] HTTPS Preset  [Tab] Navigate  [d] Delete  [Enter] Add/Done  [Esc] Done".to_string()
        }
        ActiveView::StorageManager => {
            "[Tab] Next  [Shift-Tab] Prev  [F2] File Browser  [d] Delete  [Enter] Action  [Esc] Save & Return".to_string()
        }
        ActiveView::NetworkManager => {
            "[Tab] Next  [Shift-Tab] Prev  [Space/Enter] Cycle Model/Type  [d] Delete  [Esc] Save & Return".to_string()
        }
        ActiveView::NicTogglePopup => {
            "[↑/↓] Select NIC  [Enter/Space] Toggle Link  [Esc] Cancel".to_string()
        }
    };

    let p = Paragraph::new(Span::styled(
        help_text,
        Style::default().fg(Color::DarkGray),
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
        .style(Style::default().fg(Color::Cyan));

    let other_machines: Vec<crate::config::MachineConfig> =
        app.vms.iter().map(|v| v.config.clone()).collect();
    let disk_conflict = form.disk_write_conflict_warning(&other_machines);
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
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));

    let make_field =
        |label: &str, val: &str, field: FormField, help: &str, warning: Option<&str>| -> Line {
            let is_focused = form.focused_field == field;
            let prefix = if is_focused { "▶ " } else { "  " };
            let style = if is_focused {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            let help_span = if let Some(warn) = warning {
                Span::styled(
                    format!("  {}", warn),
                    Style::default()
                        .fg(Color::LightRed)
                        .add_modifier(Modifier::BOLD),
                )
            } else if !help.is_empty() {
                Span::styled(
                    format!("  ({})", help),
                    Style::default().fg(Color::DarkGray),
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
        "alphanumeric, hyphens",
        None,
    ));
    lines.push(make_field(
        "2. Firmware:",
        &format!("{:?}", form.firmware),
        FormField::Firmware,
        "Space to toggle BIOS / UEFI",
        None,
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

    let pf_summary = format!("{} rule(s) configured", form.port_forwards.len());
    lines.push(make_field(
        "7. Port Forwarding:",
        &pf_summary,
        FormField::PortForwards,
        "Enter or F4 to configure rules",
        port_conflict.as_deref(),
    ));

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

    let p = Paragraph::new(lines)
        .block(block)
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
        let presets_text = Line::from(vec![
            Span::styled(
                "Quick Presets: ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[1] SSH (2222 -> 22)   ",
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                "[2] HTTP (8080 -> 80)   ",
                Style::default().fg(Color::Green),
            ),
            Span::styled(
                "[3] HTTPS (8443 -> 443)",
                Style::default().fg(Color::Magenta),
            ),
        ]);
        let presets_p = Paragraph::new(presets_text).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Quick Presets (Press 1, 2, or 3) "),
        );
        frame.render_widget(presets_p, chunks[0]);

        // 2. Rules Table
        let is_rules_focused = modal.focused == PfFocus::RulesList;
        let rules_block = Block::default()
            .borders(Borders::ALL)
            .title(format!(
                " Configured Rules ({}) - [d] to delete selected ",
                modal.rules.len()
            ))
            .style(if is_rules_focused {
                Style::default().fg(Color::Yellow)
            } else {
                Style::default().fg(Color::DarkGray)
            });

        let rows = modal.rules.iter().enumerate().map(|(i, r)| {
            let is_sel = i == modal.selected_rule_index && is_rules_focused;
            let prefix = if is_sel { "▶ " } else { "  " };
            let cells = vec![
                Span::raw(format!("{}{}", prefix, i + 1)),
                Span::styled(r.proto.to_uppercase(), Style::default().fg(Color::Cyan)),
                Span::styled(
                    r.host.to_string(),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    r.guest.to_string(),
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            let mut row = Row::new(cells).height(1);
            if is_sel {
                row = row.style(Style::default().bg(Color::Rgb(30, 40, 60)));
            }
            row
        });

        let header = Row::new(vec!["#", "Protocol", "Host Port", "Guest Port"])
            .style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
            .height(1);

        let widths = [
            Constraint::Percentage(10),
            Constraint::Percentage(25),
            Constraint::Percentage(32),
            Constraint::Percentage(33),
        ];

        let table = Table::new(rows, widths).header(header).block(rules_block);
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

        let add_line = Line::from(vec![
            Span::raw("Proto: "),
            Span::styled(
                format!("[ {} ]", modal.input_proto.to_uppercase()),
                proto_style,
            ),
            Span::raw(" (Space to toggle)   "),
            Span::raw("Host: "),
            Span::styled(format!("[ {:<5} ]", modal.input_host), host_style),
            Span::raw("   Guest: "),
            Span::styled(format!("[ {:<5} ]", modal.input_guest), guest_style),
            Span::raw("   "),
            Span::styled(" [ + Add Rule ] ", add_btn_style),
        ]);

        let add_p = Paragraph::new(add_line).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Custom Rule (Tab to navigate) "),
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
            Span::styled(" [ Done / Save Rules ] ", done_style),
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
                " Configured Storage Devices ({}) - [Enter/e] Edit  [d] Delete  [↑/↓] Select ",
                sm.drives.len()
            ))
            .style(if is_drives_focused {
                Style::default().fg(Color::Yellow)
            } else {
                Style::default().fg(Color::Cyan)
            });

        let rows = sm.drives.iter().enumerate().map(|(i, d)| {
            let is_sel = i == sm.selected_drive_index && is_drives_focused;
            let prefix = if is_sel { "▶ " } else { "  " };

            let flags = format!(
                "{}{}",
                if d.overlay { "[overlay] " } else { "" },
                if d.readonly { "[ro]" } else { "[rw]" }
            );

            let serial_str = d.serial.as_deref().unwrap_or("-");

            let cells = vec![
                Span::raw(format!("{}{}", prefix, i + 1)),
                Span::styled(format!("{:?}", d.media), Style::default().fg(Color::Cyan)),
                Span::styled(format!("{:?}", d.bus), Style::default().fg(Color::Yellow)),
                Span::raw(d.path.display().to_string()),
                Span::styled(serial_str, Style::default().fg(Color::White)),
                Span::styled(flags, Style::default().fg(Color::DarkGray)),
            ];

            let mut row = Row::new(cells).height(1);
            if is_sel {
                row = row.style(Style::default().bg(Color::Rgb(30, 40, 60)));
            }
            row
        });

        let header = Row::new(vec![
            "#",
            "Media",
            "Bus",
            "Path",
            "Serial (Multipath)",
            "Flags",
        ])
        .style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
        .height(1);

        let widths = [
            Constraint::Percentage(6),
            Constraint::Percentage(10),
            Constraint::Percentage(10),
            Constraint::Percentage(42),
            Constraint::Percentage(18),
            Constraint::Percentage(14),
        ];

        let table = Table::new(rows, widths).header(header).block(drives_block);
        frame.render_widget(table, chunks[0]);

        // 2. Add Drive Inputs Bar
        let p_style = if sm.focused == StorageFocus::InputPath {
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
        let ser_style = if sm.focused == StorageFocus::InputSerial {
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

        let line1 = Line::from(vec![
            Span::raw("Path: "),
            Span::styled(format!("[ {:<35} ]", sm.input_path), p_style),
            Span::raw(" (F2 Browse)   "),
            Span::raw("Media: "),
            Span::styled(format!("[ {:?} ]", sm.input_media), m_style),
            Span::raw("   Bus: "),
            Span::styled(format!("[ {:?} ]", sm.input_bus), b_style),
        ]);

        let add_btn_text = if let Some(idx) = sm.editing_drive_index {
            format!(" [ Save Drive #{} ] ", idx + 1)
        } else {
            " [ + Add Drive ] ".to_string()
        };

        let form_title = if let Some(idx) = sm.editing_drive_index {
            format!(
                " Edit Storage Device #{} (Tab to navigate, Space to toggle) ",
                idx + 1
            )
        } else {
            " Add Storage Device (Tab to navigate, Space to toggle) ".to_string()
        };

        let line2 = Line::from(vec![
            Span::raw("Serial: "),
            Span::styled(format!("[ {:<16} ]", sm.input_serial), ser_style),
            Span::raw(" (Multipath)   "),
            Span::raw("Overlay: "),
            Span::styled(if sm.input_overlay { "[YES]" } else { "[NO]" }, ov_style),
            Span::raw("   ReadOnly: "),
            Span::styled(if sm.input_readonly { "[YES]" } else { "[NO]" }, ro_style),
            Span::raw("   "),
            Span::styled(add_btn_text, add_btn_style),
        ]);

        let add_p = Paragraph::new(vec![line1, line2])
            .block(Block::default().borders(Borders::ALL).title(form_title));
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
            Span::styled(" [ Done / Save Drives ] ", done_style),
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
                " Configured Network Interfaces ({}) - [Enter/e] Edit  [d] Delete  [↑/↓] Select ",
                nm.networks.len()
            ))
            .style(if is_nics_focused {
                Style::default().fg(Color::Yellow)
            } else {
                Style::default().fg(Color::Cyan)
            });

        let rows = nm.networks.iter().enumerate().map(|(i, n)| {
            let is_sel = i == nm.selected_nic_index && is_nics_focused;
            let prefix = if is_sel { "▶ " } else { "  " };

            let type_str = match n.network_type {
                crate::config::NetworkType::User => {
                    format!("User NAT (Subnet 10.0.{}.0/24)", 2 + i)
                }
                crate::config::NetworkType::Isolated => {
                    format!("Isolated VLAN (mcast 230.0.0.1:{})", 1234 + i)
                }
            };

            let mac_str = n.mac.as_deref().unwrap_or("auto");

            let cells = vec![
                Span::raw(format!("{}nic{}", prefix, i)),
                Span::styled(n.model.clone(), Style::default().fg(Color::Cyan)),
                Span::styled(type_str, Style::default().fg(Color::Yellow)),
                Span::styled(mac_str, Style::default().fg(Color::White)),
            ];

            let mut row = Row::new(cells).height(1);
            if is_sel {
                row = row.style(Style::default().bg(Color::Rgb(30, 40, 60)));
            }
            row
        });

        let header = Row::new(vec![
            "Device ID",
            "Model",
            "Network Type / Subnet",
            "MAC Address",
        ])
        .style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
        .height(1);

        let widths = [
            Constraint::Percentage(15),
            Constraint::Percentage(25),
            Constraint::Percentage(35),
            Constraint::Percentage(25),
        ];

        let table = Table::new(rows, widths).header(header).block(nics_block);
        frame.render_widget(table, chunks[0]);

        // 2. Add NIC Inputs Bar
        let mod_style = if nm.focused == NetworkFocus::InputModel {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let type_style = if nm.focused == NetworkFocus::InputType {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let mac_style = if nm.focused == NetworkFocus::InputMac {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let add_btn_style = if nm.focused == NetworkFocus::BtnAdd {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Green)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Green)
        };

        let add_btn_text = if let Some(idx) = nm.editing_nic_index {
            format!(" [ Save nic{} ] ", idx)
        } else {
            " [ + Add NIC ] ".to_string()
        };

        let form_title = if let Some(idx) = nm.editing_nic_index {
            format!(" Edit Network Interface nic{} (Tab to navigate) ", idx)
        } else {
            " Add Network Interface (Tab to navigate) ".to_string()
        };

        let add_line = Line::from(vec![
            Span::raw("Model: "),
            Span::styled(format!("[ {} ]", nm.input_model), mod_style),
            Span::raw(" (Enter/Space to cycle)   "),
            Span::raw("Type: "),
            Span::styled(
                format!(
                    "[ {} ]",
                    match nm.input_type {
                        crate::config::NetworkType::User => "User NAT",
                        crate::config::NetworkType::Isolated => "Isolated VLAN",
                    }
                ),
                type_style,
            ),
            Span::raw("   MAC: "),
            Span::styled(format!("[ {:<17} ]", nm.input_mac), mac_style),
            Span::raw("   "),
            Span::styled(add_btn_text, add_btn_style),
        ]);

        let add_p = Paragraph::new(add_line)
            .block(Block::default().borders(Borders::ALL).title(form_title));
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
            Span::styled(" [ Done / Save Interfaces ] ", done_style),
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

        let popup_width = 110.min(area.width.saturating_sub(4));
        let popup_height = 18.min(area.height.saturating_sub(4));
        let popup_x = (area.width.saturating_sub(popup_width)) / 2;
        let popup_y = (area.height.saturating_sub(popup_height)) / 2;
        let popup_area = Rect::new(popup_x, popup_y, popup_width, popup_height);

        frame.render_widget(Clear, popup_area);

        let qemu_cmd = vm.runner.command_preview();

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(4),    // Command text
                Constraint::Length(1), // Footer hint
            ])
            .margin(1)
            .split(popup_area);

        let cmd_p = Paragraph::new(qemu_cmd)
            .style(Style::default().fg(Color::White))
            .wrap(Wrap { trim: false });

        let hint_p = Paragraph::new(Span::styled(
            "Press [Esc] or [o] to close",
            Style::default().fg(Color::DarkGray),
        ));

        let outer_p = Paragraph::new("").block(block);
        frame.render_widget(outer_p, popup_area);
        frame.render_widget(cmd_p, chunks[0]);
        frame.render_widget(hint_p, chunks[1]);
    }
}
