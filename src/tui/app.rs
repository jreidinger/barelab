use crate::config::MachineConfig;
use crate::paths::AppPaths;
use crate::qemu::QemuRunner;
use crate::qmp::controller::{CmdOutcome, QmpState, VmCmd, VmController};
use crate::serial::SerialConsole;
use crate::tui::create_vm::CreateVmForm;
use crate::tui::file_browser::{BrowserTarget, FileBrowser};
use crate::tui::network_manager::NetworkManagerModal;
use crate::tui::port_forward::PortForwardModal;
use crate::tui::storage_manager::StorageManagerModal;
use anyhow::Result;
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActiveView {
    FleetDashboard,
    SerialViewer,
    InteractiveConsole,
    CreateVm,
    FileBrowser,
    PortForwarding,
    StorageManager,
    NetworkManager,
    NicTogglePopup,
    CommandInspect,
}

pub struct VmState {
    pub config: MachineConfig,
    pub runner: QemuRunner,
    pub controller: Option<VmController>,
    pub serial: SerialConsole,
    pub status: String,
    pub nic_links: HashMap<String, bool>,
}

impl VmState {
    pub fn new(config: MachineConfig, paths: &AppPaths) -> Self {
        let runner = QemuRunner::new(config.clone(), paths);
        let mut nic_links = HashMap::new();
        for (i, _) in config.networks.iter().enumerate() {
            nic_links.insert(format!("nic{}", i), true);
        }

        Self {
            config,
            runner,
            controller: None,
            serial: SerialConsole::new(),
            status: "STOPPED".to_string(),
            nic_links,
        }
    }

    /// Synchronous and non-blocking: reads cached state only. All QMP I/O happens in
    /// the per-VM `VmController` task.
    pub fn refresh_status(&mut self, outcomes: &mpsc::UnboundedSender<CmdOutcome>) {
        if !self.runner.is_running() {
            self.controller = None; // drop aborts the task
            let last_err = self.runner.last_error.lock().unwrap().clone();
            self.status = match last_err {
                Some(err) => format!("FAILED ({})", err),
                None => "STOPPED".to_string(),
            };
            return;
        }

        let controller = self.controller.get_or_insert_with(|| {
            VmController::spawn(
                self.config.name.clone(),
                self.runner.qmp_socket.clone(),
                outcomes.clone(),
            )
        });
        self.status = match controller.state() {
            QmpState::Connecting => "STARTING".to_string(),
            QmpState::Connected(run) => run.label(),
            QmpState::Lost => "RUNNING (No QMP)".to_string(),
        };

        // (Re)attach the serial console whenever it isn't running; no-op if active.
        if !self.serial.is_active() && self.runner.serial_socket.exists() {
            self.serial.spawn_connect(self.runner.serial_socket.clone());
        }
    }
}

pub struct App {
    pub host_info: crate::host_info::HostInfoRx,
    pub paths: AppPaths,
    pub vms: Vec<VmState>,
    pub selected_index: usize,
    pub active_view: ActiveView,
    pub create_form: CreateVmForm,
    pub file_browser: Option<FileBrowser>,
    pub port_forward_modal: Option<PortForwardModal>,
    pub storage_modal: Option<StorageManagerModal>,
    pub network_modal: Option<NetworkManagerModal>,
    pub nic_popup_selected: usize,
    pub status_message: Option<String>,
    pub guidance_scroll: u16,
    pub cmd_inspect_scroll: u16,
    pub theme: crate::tui::theme::Theme,
    pub should_quit: bool,
    outcome_tx: mpsc::UnboundedSender<CmdOutcome>,
    outcome_rx: mpsc::UnboundedReceiver<CmdOutcome>,
}

impl App {
    pub fn new(paths: AppPaths, host_info: crate::host_info::HostInfoRx) -> Result<Self> {
        let configs = MachineConfig::load_all_from_dir(&paths.config_dir)?;
        let mut vms = Vec::new();
        for config in configs {
            vms.push(VmState::new(config, &paths));
        }

        let status_message = if vms.is_empty() {
            Some(format!(
                "No machines found in {}. Press 'c' to create a new VM.",
                paths.config_dir.display()
            ))
        } else {
            Some("barelab ready. Select a VM or press 'c' to create a new VM.".to_string())
        };

        let create_form = CreateVmForm::new(
            &paths.disks_dir,
            &vms.iter().map(|v| v.config.clone()).collect::<Vec<_>>(),
        );

        let (outcome_tx, outcome_rx) = mpsc::unbounded_channel();
        Ok(Self {
            host_info,
            paths,
            vms,
            selected_index: 0,
            active_view: ActiveView::FleetDashboard,
            create_form,
            file_browser: None,
            port_forward_modal: None,
            storage_modal: None,
            network_modal: None,
            nic_popup_selected: 0,
            status_message,
            guidance_scroll: 0,
            cmd_inspect_scroll: 0,
            theme: crate::tui::theme::Theme::auto_detect(),
            should_quit: false,
            outcome_tx,
            outcome_rx,
        })
    }

    pub fn toggle_theme(&mut self) {
        self.theme.toggle();
        self.status_message = Some(format!(
            "Theme switched to {:?} mode.",
            self.theme.mode
        ));
    }

    pub fn open_create_vm(&mut self) {
        let existing: Vec<MachineConfig> = self.vms.iter().map(|v| v.config.clone()).collect();
        self.create_form = CreateVmForm::new(&self.paths.disks_dir, &existing);
        self.active_view = ActiveView::CreateVm;
    }

    pub fn open_edit_vm(&mut self) {
        let idx = self.selected_index;
        if let Some(vm) = self.vms.get_mut(idx) {
            if vm.runner.is_running() {
                self.status_message = Some(format!(
                    "Cannot edit VM '{}' while it is running. Stop it first.",
                    vm.config.name
                ));
                return;
            }
            let config = vm.config.clone();
            self.create_form = CreateVmForm::from_config(&config);
            self.active_view = ActiveView::CreateVm;
        }
    }

    pub fn open_storage_manager(&mut self) {
        let default_disk = self
            .paths
            .disks_dir
            .join(format!("{}.qcow2", self.create_form.name));
        self.storage_modal = Some(StorageManagerModal::new(
            self.create_form.drives.clone(),
            &default_disk,
        ));
        self.active_view = ActiveView::StorageManager;
    }

    pub fn close_storage_manager(&mut self, save: bool) {
        if let Some(modal) = self.storage_modal.take() {
            if save {
                self.create_form.drives = modal.drives;
            }
        }
        self.active_view = ActiveView::CreateVm;
    }

    pub fn open_network_manager(&mut self) {
        self.network_modal = Some(NetworkManagerModal::new(
            self.create_form.networks.clone(),
            self.host_info.borrow().taps.clone(),
        ));
        self.active_view = ActiveView::NetworkManager;
    }

    pub fn close_network_manager(&mut self, save: bool) {
        if let Some(modal) = self.network_modal.take() {
            if save {
                self.create_form.networks = modal.networks;
            }
        }
        self.active_view = ActiveView::CreateVm;
    }

    pub fn open_port_forwarding(&mut self) {
        let existing_rules = self.create_form.port_forwards.clone();
        let other_machines: Vec<MachineConfig> = self
            .vms
            .iter()
            .map(|v| v.config.clone())
            .filter(|m| {
                if let crate::tui::create_vm::WizardMode::Edit { original_name } =
                    &self.create_form.mode
                {
                    &m.name != original_name
                } else {
                    true
                }
            })
            .collect();
        self.port_forward_modal = Some(PortForwardModal::new(existing_rules, other_machines));
        self.active_view = ActiveView::PortForwarding;
    }

    pub fn close_port_forwarding(&mut self, save: bool) {
        if let Some(modal) = self.port_forward_modal.take() {
            if save {
                self.create_form.port_forwards = modal.rules;
            }
        }
        self.active_view = ActiveView::CreateVm;
    }

    pub fn open_file_browser(&mut self, target: BrowserTarget) {
        let start_dir = match target {
            BrowserTarget::DiskPath => {
                let p = self
                    .storage_modal
                    .as_ref()
                    .map(|m| PathBuf::from(m.input_path.trim()))
                    .unwrap_or_else(|| self.paths.disks_dir.clone());

                if p.is_dir() && p.exists() {
                    p
                } else if let Some(parent) = p.parent() {
                    if parent.exists() && parent.is_dir() {
                        parent.to_path_buf()
                    } else {
                        self.paths.disks_dir.clone()
                    }
                } else {
                    self.paths.disks_dir.clone()
                }
            }
        };

        let default_name = self.create_form.name.clone();
        self.file_browser = Some(FileBrowser::new(start_dir, &default_name, target));
        self.active_view = ActiveView::FileBrowser;
    }

    pub fn close_file_browser(&mut self) {
        self.file_browser = None;
        if self.storage_modal.is_some() {
            self.active_view = ActiveView::StorageManager;
        } else {
            self.active_view = ActiveView::CreateVm;
        }
    }

    pub async fn submit_create_vm(&mut self) {
        match self.create_form.execute_creation(&self.paths).await {
            Ok(config) => {
                let name = config.name.clone();
                match &self.create_form.mode {
                    crate::tui::create_vm::WizardMode::Create => {
                        let vm = VmState::new(config, &self.paths);
                        self.vms.push(vm);
                        self.selected_index = self.vms.len() - 1;
                        self.status_message = Some(format!("Created VM '{}' successfully.", name));
                    }
                    crate::tui::create_vm::WizardMode::Edit { original_name } => {
                        let orig = original_name.clone();
                        if let Some(vm) = self.vms.iter_mut().find(|v| v.config.name == orig) {
                            vm.config = config.clone();
                            vm.runner = QemuRunner::new(config, &self.paths);
                        }
                        self.status_message = Some(format!("Updated VM '{}' successfully.", name));
                    }
                }
                self.active_view = ActiveView::FleetDashboard;
            }
            Err(e) => {
                self.create_form.error_message = Some(e.to_string());
            }
        }
    }

    pub fn reload_configs(&mut self) -> Result<()> {
        let configs = MachineConfig::load_all_from_dir(&self.paths.config_dir)?;
        let mut new_vms = Vec::new();
        for config in configs {
            if let Some(existing) = self.vms.iter_mut().find(|v| v.config.name == config.name) {
                existing.config = config;
                new_vms.push(std::mem::replace(
                    existing,
                    VmState::new(existing.config.clone(), &self.paths),
                ));
            } else {
                new_vms.push(VmState::new(config, &self.paths));
            }
        }
        self.vms = new_vms;
        if self.selected_index >= self.vms.len() && !self.vms.is_empty() {
            self.selected_index = self.vms.len() - 1;
        }
        self.status_message = Some("Configs reloaded.".to_string());
        Ok(())
    }

    pub fn selected_vm(&mut self) -> Option<&mut VmState> {
        if self.vms.is_empty() {
            None
        } else {
            Some(&mut self.vms[self.selected_index])
        }
    }

    pub async fn start_selected(&mut self) {
        let idx = self.selected_index;
        if let Some(vm) = self.vms.get_mut(idx) {
            let name = vm.config.name.clone();
            if vm.runner.is_running() {
                self.status_message = Some(format!("VM '{}' is already running.", name));
                return;
            }

            tracing::info!(vm = %name, "User requested VM start");
            match vm.runner.start().await {
                Ok(_) => {
                    self.status_message = Some(format!("Starting VM '{}'...", name));
                    // QMP and serial attach happens in the next tick.
                }
                Err(e) => {
                    tracing::error!(vm = %name, error = %e, "Failed to start VM");
                    self.status_message = Some(format!("Failed to start VM '{}': {}", name, e));
                }
            }
        }
    }

    pub fn stop_selected(&mut self) {
        self.send_selected(VmCmd::Powerdown, "ACPI shutdown");
    }

    pub async fn force_kill_selected(&mut self) {
        let idx = self.selected_index;
        if let Some(vm) = self.vms.get_mut(idx) {
            let name = vm.config.name.clone();
            tracing::warn!(vm = %name, "User requested force kill");
            vm.controller = None;
            vm.runner.force_kill().await;
            vm.status = "STOPPED".to_string();
            self.status_message = Some(format!("Killed VM '{}'.", name));
        }
    }

    pub fn pause_resume_selected(&mut self) {
        let Some(vm) = self.vms.get(self.selected_index) else {
            return;
        };
        if vm.status == "PAUSED" {
            self.send_selected(VmCmd::Cont, "resume");
        } else {
            self.send_selected(VmCmd::Stop, "pause");
        }
    }

    /// Queue a command for the selected VM; the outcome is reported by `tick()`.
    fn send_selected(&mut self, cmd: VmCmd, what: &str) {
        let Some(vm) = self.vms.get(self.selected_index) else {
            return;
        };
        let name = vm.config.name.clone();
        tracing::info!(vm = %name, ?cmd, "User requested {}", what);
        let queued = vm.controller.as_ref().is_some_and(|c| c.send(cmd));
        if !queued {
            self.status_message = Some(format!(
                "VM '{}' has no active QMP connection; cannot {}.",
                name, what
            ));
        }
    }

    pub fn toggle_network_link_selected(&mut self) {
        let idx = self.selected_index;
        if let Some(vm) = self.vms.get(idx) {
            let name = vm.config.name.clone();
            if !vm.controller.as_ref().is_some_and(|c| c.is_connected()) {
                self.status_message =
                    Some(format!("VM '{}' is not running or QMP unavailable.", name));
                return;
            }

            if vm.config.networks.len() <= 1 {
                self.toggle_specific_nic(0);
            } else {
                // Open popup to choose which NIC to toggle
                self.nic_popup_selected = 0;
                self.active_view = ActiveView::NicTogglePopup;
            }
        }
    }

    pub fn toggle_specific_nic(&mut self, nic_idx: usize) {
        let Some(vm) = self.vms.get(self.selected_index) else {
            return;
        };
        let nic_id = format!("nic{}", nic_idx);
        let up = !*vm.nic_links.get(&nic_id).unwrap_or(&true);
        self.send_selected(VmCmd::SetLink { name: nic_id, up }, "toggle NIC link");
    }

    pub fn launch_spice_selected(&mut self) {
        if let Some(vm) = self.selected_vm() {
            let name = vm.config.name.clone();
            tracing::info!(vm = %name, "User requested SPICE launch");
            match vm.runner.launch_spice_client() {
                Ok(_) => {
                    self.status_message = Some(format!("Launched SPICE viewer for '{}'.", name));
                }
                Err(e) => {
                    tracing::warn!(vm = %name, error = %e, "Failed to launch SPICE viewer");
                    self.status_message = Some(format!("SPICE: {}", e));
                }
            }
        }
    }

    /// Cheap, non-blocking housekeeping: refresh cached status and report finished commands.
    pub fn tick(&mut self) {
        for vm in &mut self.vms {
            vm.refresh_status(&self.outcome_tx);
        }
        while let Ok(outcome) = self.outcome_rx.try_recv() {
            self.handle_outcome(outcome);
        }
    }

    fn handle_outcome(&mut self, outcome: CmdOutcome) {
        let CmdOutcome { vm: name, cmd, result } = outcome;
        if let Err(e) = &result {
            tracing::error!(vm = %name, ?cmd, error = %e, "QMP command failed");
        }
        let msg = match (&cmd, &result) {
            (VmCmd::Powerdown, Ok(_)) => format!("Sent ACPI shutdown signal to '{}'.", name),
            (VmCmd::Stop, Ok(_)) => format!("Paused VM '{}'.", name),
            (VmCmd::Cont, Ok(_)) => format!("Resumed VM '{}'.", name),
            (VmCmd::SetLink { name: nic, up }, Ok(_)) => {
                let mut warning = "";
                if let Some(vm) = self.vms.iter_mut().find(|v| v.config.name == name) {
                    vm.nic_links.insert(nic.clone(), *up);
                    // Warn if taking down the primary NIC while port forwards are configured
                    if !*up && nic == "nic0" && !vm.config.port_forwards.is_empty() {
                        warning = " [⚠ Taking down primary NIC disconnects active port forwards!]";
                    }
                }
                format!(
                    "Link for '{} ({})' set to {}.{}",
                    name,
                    nic,
                    if *up { "UP" } else { "DOWN" },
                    warning
                )
            }
            (VmCmd::Powerdown, Err(e)) => format!("Failed to ACPI shutdown '{}': {}", name, e),
            (VmCmd::Stop, Err(e)) => format!("Failed to pause '{}': {}", name, e),
            (VmCmd::Cont, Err(e)) => format!("Failed to resume '{}': {}", name, e),
            (VmCmd::SetLink { name: nic, .. }, Err(e)) => {
                format!("Failed to toggle {} on '{}': {}", nic, name, e)
            }
        };
        self.status_message = Some(msg);
    }

    pub fn select_next(&mut self) {
        if !self.vms.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.vms.len();
        }
    }

    pub fn select_prev(&mut self) {
        if !self.vms.is_empty() {
            if self.selected_index == 0 {
                self.selected_index = self.vms.len() - 1;
            } else {
                self.selected_index -= 1;
            }
        }
    }
}
