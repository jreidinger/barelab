use crate::qmp::controller::RunState;
use crate::tui::app::{ActiveView, App, VmStatus};
use crate::tui::views::{
    create_vm, dashboard, file_browser, network, popups, port_forward, serial, storage,
};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render(frame: &mut Frame, app: &mut App) {
    if frame.area().width < 60 || frame.area().height < 14 {
        let warn_p = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "  barelab: Terminal window is too small",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(format!(
                "  Current size: {}x{}  │  Minimum required: 60x14",
                frame.area().width,
                frame.area().height
            )),
            Line::from("  Please enlarge or maximize your terminal window."),
        ])
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Window Too Small "),
        );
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
        ActiveView::FleetDashboard => dashboard::render_dashboard(frame, app, chunks[1]),
        ActiveView::SerialViewer => serial::render_serial_view(frame, app, chunks[1], false),
        ActiveView::InteractiveConsole => serial::render_serial_view(frame, app, chunks[1], true),
        ActiveView::CreateVm => create_vm::render_create_vm(frame, app, chunks[1]),
        ActiveView::FileBrowser => file_browser::render_file_browser(frame, app, chunks[1]),
        ActiveView::PortForwarding => port_forward::render_port_forwarding(frame, app, chunks[1]),
        ActiveView::StorageManager => storage::render_storage_manager(frame, app, chunks[1]),
        ActiveView::NetworkManager => network::render_network_manager(frame, app, chunks[1]),
        ActiveView::NicTogglePopup => {
            dashboard::render_dashboard(frame, app, chunks[1]);
            popups::render_nic_toggle_popup(frame, app, frame.area());
        }
        ActiveView::CommandInspect => {
            dashboard::render_dashboard(frame, app, chunks[1]);
            popups::render_command_inspect_popup(frame, app, frame.area());
        }
        ActiveView::HelpPopup => {
            dashboard::render_dashboard(frame, app, chunks[1]);
            popups::render_help_popup(frame, app, frame.area());
        }
    }

    render_status_bar(frame, app, chunks[2]);
    render_footer(frame, app, chunks[3]);
}

pub(crate) fn status_color(app: &App, status: &VmStatus) -> Color {
    match status {
        VmStatus::Qemu(RunState::Running) => app.theme.accent_green,
        VmStatus::Qemu(RunState::Paused) | VmStatus::Starting | VmStatus::NoQmp => {
            app.theme.accent_yellow
        }
        VmStatus::Failed(_) => app.theme.accent_red,
        VmStatus::Stopped | VmStatus::Qemu(RunState::Other(_)) => app.theme.fg_muted,
    }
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
        ActiveView::HelpPopup => {
            "Keyboard shortcuts & keybinding reference. Press [Esc] or [?] to close.".to_string()
        }
    };

    let status_p = Paragraph::new(Span::styled(
        format!(" Status: {}", msg),
        Style::default().fg(app.theme.status_bar_fg),
    ));
    frame.render_widget(status_p, area);
}

fn dashboard_footer_text(app: &App) -> String {
    if let Some(vm) = app.vms.get(app.selected_index) {
        let is_running = matches!(
            vm.status,
            VmStatus::Starting | VmStatus::NoQmp | VmStatus::Qemu(_)
        );
        if is_running {
            let pause_label = if vm.status == VmStatus::Qemu(RunState::Paused) {
                "Resume"
            } else {
                "Pause"
            };
            let net_hint = if !vm.config.networks.is_empty() {
                "  [n] Net Link"
            } else {
                ""
            };
            let extra_hint = if vm.config.spice.as_ref().is_some_and(|s| s.enabled) {
                "  [g] SPICE"
            } else {
                "  [v] Serial"
            };
            format!(
                "[d] Stop  [k] Kill  [p] {}{}{}  [?] Help  [q] Quit",
                pause_label, net_hint, extra_hint
            )
        } else {
            let u_hint = if app.paths.vars_path(&vm.config.name).exists() {
                "  [u] Reset NVRAM"
            } else {
                ""
            };
            format!(
                "[s] Start  [e] Edit  [c] Create  [v] Serial{}  [?] Help  [q] Quit",
                u_hint
            )
        }
    } else {
        "[c] Create  [?] Help  [q] Quit".to_string()
    }
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let help_text: String = match app.active_view {
        ActiveView::FleetDashboard => dashboard_footer_text(app),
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
        ActiveView::HelpPopup => {
            "[Esc / ? / Enter] Close Help Window".to_string()
        }
    };

    let p = Paragraph::new(Span::styled(
        help_text,
        Style::default().fg(app.theme.help_footer_fg),
    ))
    .alignment(Alignment::Center);

    frame.render_widget(p, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{MachineConfig, NetworkConfig, SpiceConfig};
    use crate::paths::AppPaths;
    use crate::tui::app::VmState;
    use std::sync::Arc;
    use tokio::sync::watch;

    #[test]
    fn test_dashboard_footer_text_states() {
        let root = std::env::temp_dir().join(format!("barelab-ui-test-{}", std::process::id()));
        let paths = AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let _ = std::fs::create_dir_all(&paths.config_dir);
        let (_tx, rx) = watch::channel(Arc::new(crate::host_info::HostInfo::default()));
        let mut app = App::new(paths, rx).unwrap();

        // 1. Empty fleet
        let empty_footer = dashboard_footer_text(&app);
        assert_eq!(empty_footer, "[c] Create  [?] Help  [q] Quit");
        assert!(empty_footer.len() <= 80);

        // Add a machine
        let mut cfg = MachineConfig {
            name: "test-vm".to_string(),
            arch: "x86_64".to_string(),
            firmware: crate::config::Firmware::Bios,
            vcpu: 2,
            memory_mib: 2048,
            boot_order: None,
            drives: vec![],
            networks: vec![NetworkConfig::default()],
            port_forwards: vec![],
            spice: Some(SpiceConfig {
                enabled: true,
                port: 5900,
            }),
            tpm_enabled: false,
            ipmi_bmc: false,
            watchdog: false,
        };
        app.vms.push(VmState::new(cfg.clone(), &app.paths));

        // 2. Stopped VM
        let stopped_footer = dashboard_footer_text(&app);
        assert!(stopped_footer.contains("[s] Start"));
        assert!(stopped_footer.contains("[e] Edit"));
        assert!(stopped_footer.contains("[c] Create"));
        assert!(stopped_footer.contains("[v] Serial"));
        assert!(stopped_footer.contains("[?] Help"));
        assert!(!stopped_footer.contains("[d] Stop"));
        assert!(!stopped_footer.contains("[k] Kill"));
        assert!(stopped_footer.len() <= 80);

        // 3. Running VM
        app.vms[0].status = VmStatus::Qemu(RunState::Running);
        let running_footer = dashboard_footer_text(&app);
        assert!(running_footer.contains("[d] Stop"));
        assert!(running_footer.contains("[k] Kill"));
        assert!(running_footer.contains("[p] Pause"));
        assert!(running_footer.contains("[n] Net Link"));
        assert!(running_footer.contains("[g] SPICE"));
        assert!(running_footer.contains("[?] Help"));
        assert!(!running_footer.contains("[s] Start"));
        assert!(!running_footer.contains("[e] Edit"));
        assert!(running_footer.len() <= 80);

        // 4. Paused VM
        app.vms[0].status = VmStatus::Qemu(RunState::Paused);
        let paused_footer = dashboard_footer_text(&app);
        assert!(paused_footer.contains("[p] Resume"));
        assert!(paused_footer.contains("[?] Help"));
        assert!(paused_footer.len() <= 80);

        // 5. Running VM without networks or spice
        cfg.networks.clear();
        cfg.spice = None;
        app.vms[0].config = cfg;
        let minimal_running = dashboard_footer_text(&app);
        assert!(!minimal_running.contains("[n] Net Link"));
        assert!(!minimal_running.contains("[g] SPICE"));
        assert!(minimal_running.contains("[v] Serial"));
        assert!(minimal_running.contains("[d] Stop"));
        assert!(minimal_running.contains("[?] Help"));
        assert!(minimal_running.len() <= 80);

        let _ = std::fs::remove_dir_all(&root);
    }
}
