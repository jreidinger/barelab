use crate::config::MachineConfig;
use crate::paths::AppPaths;
use crate::qemu::QemuRunner;
use crate::qmp::controller::{CmdOutcome, QmpState, RunState, VmCmd, VmController};
use crate::serial::SerialConsole;
use crate::tui::create_vm::CreateVmForm;
use crate::tui::file_browser::{BrowserTarget, FileBrowser};
use crate::tui::network_manager::NetworkManagerModal;
use crate::tui::port_forward::PortForwardModal;
use crate::tui::storage_manager::StorageManagerModal;
use anyhow::Result;
use std::collections::HashSet;
use std::fs;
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

/// What the dashboard shows for a VM. Derived each tick from the process state
/// and the QMP controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmStatus {
    Stopped,
    /// QEMU exited or failed to start; carries the last stderr line / error.
    Failed(String),
    /// Process is up but QMP isn't connected yet.
    Starting,
    /// Process is up but QMP has been unreachable for a while.
    NoQmp,
    Qemu(RunState),
}

impl std::fmt::Display for VmStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmStatus::Stopped => f.write_str("STOPPED"),
            VmStatus::Failed(err) => write!(f, "FAILED ({})", err),
            VmStatus::Starting => f.write_str("STARTING"),
            VmStatus::NoQmp => f.write_str("RUNNING (No QMP)"),
            VmStatus::Qemu(run) => f.write_str(&run.label()),
        }
    }
}

pub struct VmState {
    pub config: MachineConfig,
    pub runner: QemuRunner,
    pub controller: Option<VmController>,
    pub serial: SerialConsole,
    pub status: VmStatus,
    /// NIC ids (`nicN`) whose link was set down via QMP; absent means up.
    pub nic_down: HashSet<String>,
}

impl VmState {
    pub fn new(config: MachineConfig, paths: &AppPaths) -> Self {
        Self {
            runner: QemuRunner::new(&config.name, paths),
            config,
            controller: None,
            serial: SerialConsole::new(),
            status: VmStatus::Stopped,
            nic_down: HashSet::new(),
        }
    }

    /// Synchronous and non-blocking: reads cached state only. All QMP I/O happens in
    /// the per-VM `VmController` task. Returns true if status changed.
    pub fn refresh_status(&mut self, outcomes: &mpsc::UnboundedSender<CmdOutcome>) -> bool {
        let prev_status = self.status.clone();
        if !self.runner.is_running() {
            self.controller = None; // drop aborts the task
            let last_err = self.runner.last_error.lock().unwrap().clone();
            self.status = match last_err {
                Some(err) => VmStatus::Failed(err),
                None => VmStatus::Stopped,
            };
            let had_nic_down = !self.nic_down.is_empty();
            self.nic_down.clear();
            return self.status != prev_status || had_nic_down;
        }

        let controller = self.controller.get_or_insert_with(|| {
            VmController::spawn(
                self.config.name.clone(),
                self.runner.qmp_socket.clone(),
                outcomes.clone(),
            )
        });
        self.status = match controller.state() {
            QmpState::Connecting => VmStatus::Starting,
            QmpState::Connected(run) | QmpState::Disconnected(run) => VmStatus::Qemu(run),
            QmpState::Lost => VmStatus::NoQmp,
        };

        // (Re)attach the serial console whenever it isn't running; no-op if active.
        if !self.serial.is_active() && self.runner.serial_socket.exists() {
            self.serial.spawn_connect(self.runner.serial_socket.clone());
        }

        self.status != prev_status
    }
}

fn load_warning(warnings: &[String]) -> Option<String> {
    match warnings {
        [] => None,
        [one] => Some(format!("⚠ Skipped config: {}", one)),
        many => Some(format!(
            "⚠ Skipped {} configs (see journal). First: {}",
            many.len(),
            many[0]
        )),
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
    /// Serial view: rows scrolled up from the bottom (0 = follow new output).
    pub serial_scroll: u16,
    /// Set by the serial renderer so key handling can clamp/page correctly.
    pub serial_scroll_max: std::cell::Cell<u16>,
    pub serial_page: std::cell::Cell<u16>,
    pub cmd_inspect_scroll: u16,
    pub cmd_inspect_text: Option<String>,
    pub theme: crate::tui::theme::Theme,
    pub should_quit: bool,
    outcome_tx: mpsc::UnboundedSender<CmdOutcome>,
    outcome_rx: mpsc::UnboundedReceiver<CmdOutcome>,
}

impl App {
    pub fn new(paths: AppPaths, host_info: crate::host_info::HostInfoRx) -> Result<Self> {
        let (configs, warnings) = MachineConfig::load_all_from_dir(&paths.config_dir)?;
        let mut vms = Vec::new();
        for config in configs {
            vms.push(VmState::new(config, &paths));
        }

        let status_message = if let Some(msg) = load_warning(&warnings) {
            Some(msg)
        } else if vms.is_empty() {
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
            serial_scroll: 0,
            serial_scroll_max: std::cell::Cell::new(0),
            serial_page: std::cell::Cell::new(1),
            cmd_inspect_scroll: 0,
            cmd_inspect_text: None,
            theme: crate::tui::theme::Theme::auto_detect(),
            should_quit: false,
            outcome_tx,
            outcome_rx,
        })
    }

    pub fn open_command_inspect(&mut self) {
        if let Some(vm) = self.vms.get(self.selected_index) {
            self.cmd_inspect_text = Some(vm.runner.command_preview(&vm.config));
            self.cmd_inspect_scroll = 0;
            self.active_view = ActiveView::CommandInspect;
        }
    }

    pub fn toggle_theme(&mut self) {
        self.theme.toggle();
        self.status_message = Some(format!("Theme switched to {:?} mode.", self.theme.mode));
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
                self.create_form.refresh_disk_shrink_warning();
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
        if let crate::tui::create_vm::WizardMode::Edit { original_name } = &self.create_form.mode {
            let running = self
                .vms
                .iter_mut()
                .find(|v| &v.config.name == original_name)
                .is_some_and(|v| v.runner.is_running());
            if running {
                self.create_form.error_message = Some(format!(
                    "VM '{}' was started meanwhile. Stop it before saving changes.",
                    original_name
                ));
                return;
            }
        }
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
                        if let Some(vm) = self
                            .vms
                            .iter_mut()
                            .find(|v| &v.config.name == original_name)
                        {
                            if vm.config.name != config.name {
                                // Runtime paths derive from the name. The VM is stopped
                                // (checked before saving), so no process handles are lost.
                                vm.runner = QemuRunner::new(&config.name, &self.paths);
                            }
                            vm.config = config;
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

    /// Re-read configs from disk, updating VMs in place so running processes,
    /// QMP connections and serial history survive.
    pub fn reload_configs(&mut self) -> Result<()> {
        let (mut configs, warnings) = MachineConfig::load_all_from_dir(&self.paths.config_dir)?;
        let selected = self
            .vms
            .get(self.selected_index)
            .map(|v| v.config.name.clone());

        // Keep VMs that still have a config, or whose process is still running
        // (dropping those would orphan QEMU).
        self.vms.retain_mut(
            |vm| match configs.iter().position(|c| c.name == vm.config.name) {
                Some(i) => {
                    vm.config = configs.swap_remove(i);
                    true
                }
                None => vm.runner.is_running(),
            },
        );
        let paths = &self.paths;
        self.vms
            .extend(configs.into_iter().map(|c| VmState::new(c, paths)));
        self.vms.sort_by(|a, b| a.config.name.cmp(&b.config.name));

        self.selected_index = selected
            .and_then(|n| self.vms.iter().position(|v| v.config.name == n))
            .unwrap_or(0)
            .min(self.vms.len().saturating_sub(1));
        self.status_message =
            Some(load_warning(&warnings).unwrap_or_else(|| "Configs reloaded.".to_string()));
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

            vm.nic_down.clear();
            tracing::info!(vm = %name, "User requested VM start");
            match vm.runner.start(&vm.config).await {
                Ok(_) => {
                    self.status_message = Some(format!("Starting VM '{}'...", name));
                    // QMP and serial attach happens in the next tick.
                }
                Err(e) => {
                    tracing::error!(vm = %name, error = %e, "Failed to start VM");
                    vm.nic_down.clear();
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
            vm.status = VmStatus::Stopped;
            vm.nic_down.clear();
            self.status_message = Some(format!("Killed VM '{}'.", name));
        }
    }

    pub fn pause_resume_selected(&mut self) {
        let Some(vm) = self.vms.get(self.selected_index) else {
            return;
        };
        if vm.status == VmStatus::Qemu(RunState::Paused) {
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
            if vm.config.networks.is_empty() {
                self.status_message = Some(format!("VM '{}' has no network interfaces.", name));
                return;
            }

            let enabled_indices: Vec<usize> = vm
                .config
                .networks
                .iter()
                .enumerate()
                .filter_map(|(i, n)| if n.enabled { Some(i) } else { None })
                .collect();

            if enabled_indices.is_empty() {
                self.status_message =
                    Some(format!("VM '{}' has no enabled network interfaces.", name));
                return;
            }

            if !vm.controller.as_ref().is_some_and(|c| c.is_connected()) {
                self.status_message =
                    Some(format!("VM '{}' is not running or QMP unavailable.", name));
                return;
            }

            if enabled_indices.len() == 1 {
                self.toggle_specific_nic(enabled_indices[0]);
            } else {
                // Open popup to choose which NIC to toggle
                self.nic_popup_selected = enabled_indices[0];
                self.active_view = ActiveView::NicTogglePopup;
            }
        }
    }

    pub fn toggle_specific_nic(&mut self, nic_idx: usize) {
        let Some(vm) = self.vms.get(self.selected_index) else {
            return;
        };
        let name = vm.config.name.clone();
        if vm.config.networks.is_empty() {
            self.status_message = Some(format!("VM '{}' has no network interfaces.", name));
            return;
        }
        let Some(net) = vm.config.networks.get(nic_idx) else {
            return;
        };
        if !net.enabled {
            self.status_message = Some(format!(
                "NIC 'nic{}' on VM '{}' is disabled.",
                nic_idx, name
            ));
            return;
        }
        let nic_id = format!("nic{}", nic_idx);
        let up = vm.nic_down.contains(&nic_id);
        self.send_selected(VmCmd::SetLink { name: nic_id, up }, "toggle NIC link");
    }

    pub fn reset_nvram_selected(&mut self) {
        let Some(vm) = self.selected_vm() else {
            return;
        };
        let name = vm.config.name.clone();
        if vm.runner.is_running() {
            self.status_message = Some(format!(
                "Cannot reset NVRAM for '{}': VM must be stopped first.",
                name
            ));
            return;
        }
        let vars_path = self.paths.vars_path(&name);
        if !vars_path.exists() {
            self.status_message = Some(format!("VM '{}' has no NVRAM file.", name));
            return;
        }
        let _ = fs::remove_file(vars_path.with_extension("source"));
        match fs::remove_file(&vars_path) {
            Ok(_) => {
                self.status_message = Some(format!(
                    "Reset UEFI NVRAM for '{}'. Clean boot order will be restored on next start.",
                    name
                ));
            }
            Err(e) => {
                self.status_message =
                    Some(format!("Failed to reset NVRAM for '{}': {}", name, e));
            }
        }
    }

    pub fn launch_spice_selected(&mut self) {
        if let Some(vm) = self.selected_vm() {
            let name = vm.config.name.clone();
            tracing::info!(vm = %name, "User requested SPICE launch");
            match vm.runner.launch_spice_client(&vm.config) {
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
    /// Returns true if any VM status changed or an outcome was processed.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        if self.host_info.has_changed().unwrap_or(false) {
            let _ = self.host_info.borrow_and_update();
            changed = true;
        }
        for vm in &mut self.vms {
            if vm.refresh_status(&self.outcome_tx) {
                changed = true;
            }
        }
        while let Ok(outcome) = self.outcome_rx.try_recv() {
            self.handle_outcome(outcome);
            changed = true;
        }
        changed
    }

    fn handle_outcome(&mut self, outcome: CmdOutcome) {
        let CmdOutcome {
            vm: name,
            cmd,
            result,
        } = outcome;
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
                    if *up {
                        vm.nic_down.remove(nic);
                    } else {
                        vm.nic_down.insert(nic.clone());
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_info::HostInfo;
    use std::sync::Arc;
    use tokio::sync::watch;

    #[test]
    fn test_tick_detects_host_info_change() {
        let root = std::env::temp_dir().join(format!("barelab-app-test-{}", std::process::id()));
        let paths = AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let _ = std::fs::create_dir_all(&paths.config_dir);
        let (tx, rx) = watch::channel(Arc::new(HostInfo::default()));
        let mut app = App::new(paths, rx).unwrap();

        // Initially no change
        assert!(!app.tick());

        // Update host_info via watch channel
        tx.send_replace(Arc::new(HostInfo::default()));
        // Tick should detect the change and return true
        assert!(app.tick());
        // Subsequent tick should return false as change was consumed
        assert!(!app.tick());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_refresh_status_clears_nic_down_on_stop_or_failed() {
        let root =
            std::env::temp_dir().join(format!("barelab-test-refresh-{}", std::process::id()));
        let paths = AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let cfg: MachineConfig = serde_json::from_str(r#"{"name":"vm-stop"}"#).unwrap();
        let mut vm = VmState::new(cfg, &paths);
        let (tx, _rx) = mpsc::unbounded_channel();

        // 1. Stopped state clears nic_down
        vm.nic_down.insert("nic0".to_string());
        vm.nic_down.insert("nic1".to_string());
        assert!(!vm.nic_down.is_empty());
        assert!(vm.refresh_status(&tx));
        assert_eq!(vm.status, VmStatus::Stopped);
        assert!(vm.nic_down.is_empty());

        // 2. Failed state clears nic_down
        *vm.runner.last_error.lock().unwrap() = Some("qemu error".to_string());
        vm.nic_down.insert("nic0".to_string());
        assert!(!vm.nic_down.is_empty());
        assert!(vm.refresh_status(&tx));
        assert!(matches!(vm.status, VmStatus::Failed(_)));
        assert!(vm.nic_down.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_force_kill_clears_nic_down() {
        let root = std::env::temp_dir().join(format!("barelab-test-kill-{}", std::process::id()));
        let paths = AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let (_tx, rx) = watch::channel(Arc::new(HostInfo::default()));
        let mut app = App::new(paths, rx).unwrap();
        let cfg: MachineConfig = serde_json::from_str(r#"{"name":"kill-vm"}"#).unwrap();
        let vm = VmState::new(cfg, &app.paths);
        app.vms.push(vm);
        app.selected_index = 0;

        app.vms[0].nic_down.insert("nic0".to_string());
        app.force_kill_selected().await;
        assert_eq!(app.vms[0].status, VmStatus::Stopped);
        assert!(app.vms[0].nic_down.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_toggle_specific_nic_checks_network_existence() {
        let root = std::env::temp_dir().join(format!("barelab-test-nonic-{}", std::process::id()));
        let paths = AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let (_tx, rx) = watch::channel(Arc::new(HostInfo::default()));
        let mut app = App::new(paths, rx).unwrap();

        // VM with no networks
        let cfg_no_net: MachineConfig =
            serde_json::from_str(r#"{"name":"no-net-vm","networks":[]}"#).unwrap();
        let vm_no_net = VmState::new(cfg_no_net, &app.paths);
        app.vms.push(vm_no_net);

        // VM with one enabled network
        let cfg_with_net: MachineConfig = serde_json::from_str(
            r#"{"name":"with-net-vm","networks":[{"model":"virtio-net-pci"}]}"#,
        )
        .unwrap();
        let vm_with_net = VmState::new(cfg_with_net, &app.paths);
        app.vms.push(vm_with_net);

        // VM with one disabled network
        let cfg_disabled: MachineConfig = serde_json::from_str(
            r#"{"name":"dis-vm","networks":[{"model":"virtio-net-pci","enabled":false}]}"#,
        )
        .unwrap();
        let vm_disabled = VmState::new(cfg_disabled, &app.paths);
        app.vms.push(vm_disabled);

        // VM with mixed: nic0 disabled, nic1 enabled
        let cfg_mixed: MachineConfig =
            serde_json::from_str(r#"{"name":"mixed-vm","networks":[{"model":"virtio-net-pci","enabled":false},{"model":"virtio-net-pci","enabled":true}]}"#)
                .unwrap();
        let vm_mixed = VmState::new(cfg_mixed, &app.paths);
        app.vms.push(vm_mixed);

        // Case 1: VM has no network interfaces
        app.selected_index = 0;
        app.toggle_specific_nic(0);
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'no-net-vm' has no network interfaces.")
        );

        app.toggle_network_link_selected();
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'no-net-vm' has no network interfaces.")
        );
        assert_eq!(app.active_view, ActiveView::FleetDashboard);

        // Case 2: VM has an enabled network, action proceeds to QMP check
        app.selected_index = 1;
        app.status_message = None;
        app.toggle_specific_nic(0);
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'with-net-vm' has no active QMP connection; cannot toggle NIC link.")
        );

        // Case 3: VM has only disabled network interfaces
        app.selected_index = 2;
        app.status_message = None;
        app.toggle_specific_nic(0);
        assert_eq!(
            app.status_message.as_deref(),
            Some("NIC 'nic0' on VM 'dis-vm' is disabled.")
        );

        app.toggle_network_link_selected();
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'dis-vm' has no enabled network interfaces.")
        );

        // Case 4: VM has mixed networks; toggle_specific_nic rejects disabled nic0
        app.selected_index = 3;
        app.status_message = None;
        app.toggle_specific_nic(0);
        assert_eq!(
            app.status_message.as_deref(),
            Some("NIC 'nic0' on VM 'mixed-vm' is disabled.")
        );

        // toggle_specific_nic on enabled nic1 proceeds to send_selected
        app.status_message = None;
        app.toggle_specific_nic(1);
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'mixed-vm' has no active QMP connection; cannot toggle NIC link.")
        );

        // toggle_network_link_selected targets enabled NIC and checks QMP connection
        app.status_message = None;
        app.toggle_network_link_selected();
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'mixed-vm' is not running or QMP unavailable.")
        );

        // Index out of bounds should also be a no-op
        app.status_message = None;
        app.toggle_specific_nic(5);
        assert_eq!(app.status_message, None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_reset_nvram_selected() {
        let root =
            std::env::temp_dir().join(format!("barelab-test-nvram-{}", std::process::id()));
        let paths = AppPaths {
            config_dir: root.join("machines"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        let _ = std::fs::create_dir_all(&paths.config_dir);
        let _ = std::fs::create_dir_all(&paths.state_dir);
        let (_tx, rx) = watch::channel(Arc::new(HostInfo::default()));
        let mut app = App::new(paths, rx).unwrap();

        let cfg: MachineConfig =
            serde_json::from_str(r#"{"name":"uefi-vm","firmware":"uefi"}"#).unwrap();
        let vm = VmState::new(cfg, &app.paths);
        app.vms.push(vm);
        app.selected_index = 0;

        // When NVRAM file does not exist
        app.reset_nvram_selected();
        assert_eq!(
            app.status_message.as_deref(),
            Some("VM 'uefi-vm' has no NVRAM file.")
        );

        // When NVRAM file exists and VM is stopped
        let vars = app.paths.vars_path("uefi-vm");
        let source_tag = vars.with_extension("source");
        std::fs::write(&vars, b"old-nvram").unwrap();
        std::fs::write(&source_tag, b"/old/template").unwrap();
        assert!(vars.exists());

        app.reset_nvram_selected();
        assert!(!vars.exists());
        assert!(!source_tag.exists());
        assert!(app
            .status_message
            .as_deref()
            .unwrap()
            .contains("Reset UEFI NVRAM for 'uefi-vm'"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
