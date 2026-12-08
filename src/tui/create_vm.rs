use crate::config::{
    DriveBus, DriveConfig, DriveMedia, Firmware, MachineConfig, NetworkConfig, PortForward,
    SpiceConfig,
};
use crate::errors::VmCreationError;
use crate::paths::AppPaths;
use crate::system::{host_cpu_cores, host_total_memory_mib};
use std::fs;
use std::path::Path;
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormField {
    Name,
    Firmware,
    Vcpu,
    MemoryMib,
    StorageDevices,
    NetworkInterfaces,
    PortForwards,
    SpiceEnabled,
    TpmEnabled,
    IpmiBmc,
    Watchdog,
    Submit,
    Cancel,
}

impl FormField {
    pub fn all() -> &'static [FormField] {
        &[
            FormField::Name,
            FormField::Firmware,
            FormField::Vcpu,
            FormField::MemoryMib,
            FormField::StorageDevices,
            FormField::NetworkInterfaces,
            FormField::PortForwards,
            FormField::SpiceEnabled,
            FormField::TpmEnabled,
            FormField::IpmiBmc,
            FormField::Watchdog,
            FormField::Submit,
            FormField::Cancel,
        ]
    }

    pub fn next(&self, has_user_nat: bool) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|f| f == self).unwrap_or(0);
        let mut next_idx = (idx + 1) % all.len();
        if !has_user_nat && all[next_idx] == FormField::PortForwards {
            next_idx = (next_idx + 1) % all.len();
        }
        all[next_idx]
    }

    pub fn prev(&self, has_user_nat: bool) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|f| f == self).unwrap_or(0);
        let mut prev_idx = if idx == 0 { all.len() - 1 } else { idx - 1 };
        if !has_user_nat && all[prev_idx] == FormField::PortForwards {
            prev_idx = if prev_idx == 0 {
                all.len() - 1
            } else {
                prev_idx - 1
            };
        }
        all[prev_idx]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WizardMode {
    Create,
    Edit { original_name: String },
}

pub struct CreateVmForm {
    pub name: String,
    pub firmware: Firmware,
    pub original_firmware: Option<Firmware>,
    pub vcpu: String,
    pub memory_mib: String,
    pub drives: Vec<DriveConfig>,
    pub networks: Vec<NetworkConfig>,
    pub port_forwards: Vec<PortForward>,
    pub spice_enabled: bool,
    pub spice_port: u16,
    pub tpm_enabled: bool,
    pub ipmi_bmc: bool,
    pub watchdog: bool,
    pub focused_field: FormField,
    pub host_cpus: usize,
    pub host_memory_mib: Option<u64>,
    pub mode: WizardMode,
    pub error_message: Option<String>,
    pub cached_disk_shrink_warning: Option<String>,
}

const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum DiskAction {
    Create {
        size_gib: u64,
    },
    Grow {
        size_gib: u64,
    },
    Keep,
    Shrink {
        current_gib: u64,
        requested_gib: u64,
    },
}

/// Decide what to do with a disk. `requested_gib == None` means "no opinion":
/// create new disks at 20 GiB, never touch existing ones. An explicit smaller
/// request shrinks the disk (destructive; the UI warns about it beforehand).
/// Sizes are compared on the exact virtual size (not allocated file size).
pub fn plan_disk_action(requested_gib: Option<u64>, current_bytes: Option<u64>) -> DiskAction {
    match (requested_gib, current_bytes) {
        (r, None) => DiskAction::Create {
            size_gib: r.unwrap_or(20),
        },
        (None, Some(_)) => DiskAction::Keep,
        (Some(r), Some(cur)) => {
            let cur_gib = cur / GIB; // floor: matches what the UI displays
            if r.saturating_mul(GIB) > cur {
                DiskAction::Grow { size_gib: r }
            } else if r < cur_gib {
                DiskAction::Shrink {
                    current_gib: cur_gib,
                    requested_gib: r,
                }
            } else {
                DiskAction::Keep
            }
        }
    }
}

pub fn next_available_ssh_port(existing_machines: &[MachineConfig]) -> u16 {
    let mut candidate = 2222u16;
    loop {
        let is_taken_by_vm = existing_machines.iter().any(|m| {
            m.port_forwards
                .iter()
                .any(|pf| pf.host == candidate && pf.proto == crate::config::Protocol::Tcp)
        });
        let is_bound_on_host = crate::system::tcp_port_in_use(candidate);

        if !is_taken_by_vm && !is_bound_on_host {
            return candidate;
        }
        candidate += 1;
        if candidate > 2300 {
            return 2222;
        }
    }
}

pub fn next_available_spice_port(existing_machines: &[MachineConfig]) -> u16 {
    let mut candidate = 5900u16;
    loop {
        let is_taken_by_vm = existing_machines.iter().any(|m| {
            m.spice
                .as_ref()
                .map(|s| s.enabled && s.port == candidate)
                .unwrap_or(false)
        });
        let is_bound_on_host = crate::system::tcp_port_in_use(candidate);

        if !is_taken_by_vm && !is_bound_on_host {
            return candidate;
        }
        candidate += 1;
        if candidate > 6000 {
            return 5900;
        }
    }
}

impl CreateVmForm {
    pub fn new(default_disks_dir: &Path, existing_machines: &[MachineConfig]) -> Self {
        let default_disk = default_disks_dir.join("new-vm.qcow2");
        let host_cpus = host_cpu_cores();
        let host_memory_mib = host_total_memory_mib();
        let spice_port = next_available_spice_port(existing_machines);
        let ssh_port = next_available_ssh_port(existing_machines);

        let mut form = Self {
            name: "new-vm".to_string(),
            firmware: Firmware::Uefi,
            original_firmware: None,
            vcpu: "2".to_string(),
            memory_mib: "2048".to_string(),
            drives: vec![DriveConfig {
                path: default_disk,
                size_gib: Some(20),
                media: DriveMedia::Disk,
                bus: DriveBus::Virtio,
                serial: None,
                paths: 1,
                multipath: false,
                sector_size: 512,
                overlay: true,
                readonly: false,
            }],
            networks: vec![NetworkConfig::default()],
            port_forwards: vec![PortForward {
                host: ssh_port,
                guest: 22,
                proto: crate::config::Protocol::Tcp,
            }],
            spice_enabled: true,
            spice_port,
            tpm_enabled: true,
            ipmi_bmc: false,
            watchdog: false,
            focused_field: FormField::Name,
            host_cpus,
            host_memory_mib,
            mode: WizardMode::Create,
            error_message: None,
            cached_disk_shrink_warning: None,
        };
        form.refresh_disk_shrink_warning();
        form
    }

    pub fn from_config(config: &MachineConfig) -> Self {
        let host_cpus = host_cpu_cores();
        let host_memory_mib = host_total_memory_mib();

        let spice_enabled = config.spice.as_ref().map(|s| s.enabled).unwrap_or(false);
        let spice_port = config.spice.as_ref().map(|s| s.port).unwrap_or(5900);

        let mut form = Self {
            name: config.name.clone(),
            firmware: config.firmware.clone(),
            original_firmware: Some(config.firmware.clone()),
            vcpu: config.vcpu.to_string(),
            memory_mib: config.memory_mib.to_string(),
            drives: config.drives.clone(),
            networks: config.networks.clone(),
            port_forwards: config.port_forwards.clone(),
            spice_enabled,
            spice_port,
            tpm_enabled: config.tpm_enabled,
            ipmi_bmc: config.ipmi_bmc,
            watchdog: config.watchdog,
            focused_field: FormField::Name,
            host_cpus,
            host_memory_mib,
            mode: WizardMode::Edit {
                original_name: config.name.clone(),
            },
            error_message: None,
            cached_disk_shrink_warning: None,
        };
        form.refresh_disk_shrink_warning();
        form
    }

    pub fn disk_write_conflict_warning<'a>(
        &self,
        other_machines: impl IntoIterator<Item = &'a MachineConfig> + Clone,
    ) -> Option<String> {
        for drive in &self.drives {
            if drive.readonly || drive.overlay {
                continue; // Read-only or ephemeral overlay is safe
            }

            for other in other_machines.clone() {
                if let WizardMode::Edit { original_name } = &self.mode {
                    if &other.name == original_name {
                        continue; // Multiple paths inside the same VM (multipath) are permitted!
                    }
                }
                for other_drive in &other.drives {
                    if other_drive.path == drive.path
                        && !other_drive.readonly
                        && !other_drive.overlay
                    {
                        return Some(format!(
                            "Disk '{}' is also written by VM '{}'",
                            drive.path.display(),
                            other.name
                        ));
                    }
                }
            }
        }
        None
    }

    pub fn has_user_nat_network(&self) -> bool {
        self.networks
            .iter()
            .any(|n| n.network_type == crate::config::NetworkType::User)
    }

    pub fn port_conflict_warning<'a>(
        &self,
        other_machines: impl IntoIterator<Item = &'a MachineConfig> + Clone,
    ) -> Option<String> {
        if !self.has_user_nat_network() {
            return None;
        }

        for pf in &self.port_forwards {
            for other in other_machines.clone() {
                if let WizardMode::Edit { original_name } = &self.mode {
                    if &other.name == original_name {
                        continue;
                    }
                }
                if !other.has_user_nat_network() {
                    continue;
                }
                if other
                    .port_forwards
                    .iter()
                    .any(|o| o.host == pf.host && o.proto == pf.proto)
                {
                    return Some(format!(
                        "Host port {} is already forwarded by VM '{}'",
                        pf.host, other.name
                    ));
                }
            }

            if pf.proto == crate::config::Protocol::Tcp && crate::system::tcp_port_in_use(pf.host) {
                return Some(format!("Host port {} is already in use on host", pf.host));
            }
        }
        None
    }

    /// Re-evaluates disk sizing from disk headers on changes; call after modifying drives.
    pub fn refresh_disk_shrink_warning(&mut self) {
        let mut seen_paths = std::collections::HashSet::new();
        let shrinks: Vec<String> = self
            .drives
            .iter()
            .filter(|d| d.media == DriveMedia::Disk && seen_paths.insert(&d.path))
            .filter_map(|d| {
                let cur = crate::tui::storage_manager::get_disk_virtual_size_bytes(&d.path);
                match plan_disk_action(d.size_gib, cur) {
                    DiskAction::Shrink {
                        current_gib,
                        requested_gib,
                    } => Some(format!(
                        "{} {}G -> {}G",
                        d.path.file_name().unwrap_or_default().to_string_lossy(),
                        current_gib,
                        requested_gib
                    )),
                    _ => None,
                }
            })
            .collect();
        self.cached_disk_shrink_warning = if shrinks.is_empty() {
            None
        } else {
            Some(format!(
                "⚠ Saving will SHRINK disk(s), destroying data: {}",
                shrinks.join(", ")
            ))
        };
    }

    /// Cached warning about drives whose requested size is smaller than the existing image.
    /// Safe for the render path: does not perform any disk I/O.
    pub fn disk_shrink_warning(&self) -> Option<String> {
        self.cached_disk_shrink_warning.clone()
    }

    pub fn spice_conflict_warning<'a>(
        &self,
        other_machines: impl IntoIterator<Item = &'a MachineConfig>,
    ) -> Option<String> {
        if !self.spice_enabled {
            return None;
        }
        for other in other_machines {
            if let WizardMode::Edit { original_name } = &self.mode {
                if &other.name == original_name {
                    continue;
                }
            }
            if let Some(other_spice) = &other.spice {
                if other_spice.enabled && other_spice.port == self.spice_port {
                    return Some(format!(
                        "SPICE port {} is already used by VM '{}'",
                        self.spice_port, other.name
                    ));
                }
            }
        }

        if crate::system::tcp_port_in_use(self.spice_port) {
            return Some(format!(
                "SPICE port {} is already in use on host",
                self.spice_port
            ));
        }
        None
    }

    pub fn uefi_missing_warning(&self) -> Option<String> {
        if self.firmware != Firmware::Bios
            && crate::qemu::firmware::find_uefi_firmware(self.firmware == Firmware::UefiSecureBoot)
                .is_none()
        {
            Some("⚠ OVMF missing on host (install 'qemu-ovmf-x86_64' or use BIOS)".to_string())
        } else {
            None
        }
    }

    pub fn cpu_warning(&self) -> Option<String> {
        if let Ok(v) = self.vcpu.parse::<usize>() {
            if v > self.host_cpus {
                return Some(format!("⚠ Exceeds host cores ({})", self.host_cpus));
            }
        }
        None
    }

    pub fn memory_warning(&self) -> Option<String> {
        if let Some(host_mem) = self.host_memory_mib {
            if let Ok(m) = self.memory_mib.parse::<u64>() {
                if m > host_mem {
                    return Some(format!("⚠ Exceeds host RAM ({} MiB)", host_mem));
                }
            }
        }
        None
    }

    /// Keep the first disk named after the VM while the user types the name, but only
    /// if it is still the auto-generated, not-yet-created default. A disk path the user
    /// chose, or an existing image (e.g. when editing a VM), is never changed.
    fn sync_default_disk_path(&mut self, old_name: &str, default_disks_dir: &Path) {
        let old_default = default_disks_dir.join(format!("{}.qcow2", old_name));
        if let Some(first_disk) = self.drives.first_mut() {
            if first_disk.path == old_default && !old_default.exists() {
                first_disk.path = default_disks_dir.join(format!("{}.qcow2", self.name));
            }
        }
    }

    pub fn handle_char(&mut self, c: char, default_disks_dir: &Path) {
        match self.focused_field {
            FormField::Name => {
                if (c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    && self.name.len() < crate::config::MAX_VM_NAME_LEN
                {
                    let old_name = self.name.clone();
                    self.name.push(c);
                    self.sync_default_disk_path(&old_name, default_disks_dir);
                }
            }
            FormField::Vcpu => {
                if c == '+' || c == '=' {
                    self.step_focused_value(true);
                } else if c == '-' || c == '_' {
                    self.step_focused_value(false);
                } else if c.is_ascii_digit() && self.vcpu.len() < 3 {
                    self.vcpu.push(c);
                }
            }
            FormField::MemoryMib => {
                if c == '+' || c == '=' {
                    self.step_focused_value(true);
                } else if c == '-' || c == '_' {
                    self.step_focused_value(false);
                } else if c.is_ascii_digit() && self.memory_mib.len() < 6 {
                    self.memory_mib.push(c);
                }
            }
            FormField::SpiceEnabled => {
                if c == '+' || c == '=' {
                    self.spice_port = self.spice_port.saturating_add(1);
                } else if c == '-' || c == '_' {
                    self.spice_port = self.spice_port.saturating_sub(1).max(1024);
                }
            }
            // Remaining fields (firmware, toggles): +/- changes the value too.
            _ if matches!(c, '+' | '=' | '-' | '_') => {
                self.step_focused_value(matches!(c, '+' | '='));
            }
            _ => {}
        }
    }

    pub fn handle_backspace(&mut self, default_disks_dir: &Path) {
        match self.focused_field {
            FormField::Name => {
                let old_name = self.name.clone();
                self.name.pop();
                self.sync_default_disk_path(&old_name, default_disks_dir);
            }
            FormField::Vcpu => {
                self.vcpu.pop();
            }
            FormField::MemoryMib => {
                self.memory_mib.pop();
            }
            _ => {}
        }
    }

    pub fn toggle_or_cycle(&mut self) {
        match self.focused_field {
            FormField::Firmware => {
                self.firmware = match self.firmware {
                    Firmware::Bios => Firmware::Uefi,
                    Firmware::Uefi => Firmware::UefiSecureBoot,
                    Firmware::UefiSecureBoot => Firmware::Bios,
                };
            }
            FormField::SpiceEnabled => {
                self.spice_enabled = !self.spice_enabled;
            }
            FormField::TpmEnabled => {
                self.tpm_enabled = !self.tpm_enabled;
            }
            FormField::IpmiBmc => {
                self.ipmi_bmc = !self.ipmi_bmc;
            }
            FormField::Watchdog => {
                self.watchdog = !self.watchdog;
            }
            _ => {}
        }
    }

    pub fn step_focused_value(&mut self, forward: bool) {
        match self.focused_field {
            FormField::Firmware if !forward => {
                self.firmware = match self.firmware {
                    Firmware::Bios => Firmware::UefiSecureBoot,
                    Firmware::Uefi => Firmware::Bios,
                    Firmware::UefiSecureBoot => Firmware::Uefi,
                };
            }
            FormField::Vcpu => {
                let cur = self.vcpu.parse::<u32>().unwrap_or(2);
                if forward {
                    self.vcpu = (cur + 1).to_string();
                } else if cur > 1 {
                    self.vcpu = (cur - 1).to_string();
                }
            }
            FormField::MemoryMib => {
                let cur = self.memory_mib.parse::<u64>().unwrap_or(2048);
                let powers: [u64; 10] = [
                    512, 1024, 2048, 4096, 8192, 16384, 32768, 65536, 131072, 262144,
                ];
                if forward {
                    let next = powers.iter().copied().find(|&p| p > cur).unwrap_or(cur * 2);
                    self.memory_mib = next.to_string();
                } else {
                    let prev = powers.iter().copied().rfind(|&p| p < cur).unwrap_or(512);
                    self.memory_mib = prev.to_string();
                }
            }
            FormField::SpiceEnabled => {
                if forward {
                    self.spice_port = self.spice_port.saturating_add(1);
                } else {
                    self.spice_port = self.spice_port.saturating_sub(1).max(1024);
                }
            }
            _ => {
                self.toggle_or_cycle();
            }
        }
    }

    pub async fn execute_creation(
        &self,
        paths: &AppPaths,
    ) -> Result<MachineConfig, VmCreationError> {
        let name = self.name.trim();
        crate::config::validate_vm_name(name).map_err(VmCreationError::Validation)?;

        let vcpu: u32 = self.vcpu.parse().map_err(|_| {
            VmCreationError::Validation("vCPU must be a positive integer".to_string())
        })?;
        if vcpu == 0 {
            return Err(VmCreationError::Validation(
                "vCPU must be greater than 0".to_string(),
            ));
        }

        let memory_mib: u64 = self.memory_mib.parse().map_err(|_| {
            VmCreationError::Validation("Memory (MiB) must be a positive integer".to_string())
        })?;
        if memory_mib < 128 {
            return Err(VmCreationError::Validation(
                "Memory must be at least 128 MiB".to_string(),
            ));
        }

        let target_config_path = paths.config_dir.join(format!("{}.json", name));
        match &self.mode {
            WizardMode::Create => {
                if target_config_path.exists() {
                    return Err(VmCreationError::Validation(format!(
                        "A machine config with name '{}' already exists at '{}'",
                        name,
                        target_config_path.display()
                    )));
                }
            }
            WizardMode::Edit { original_name } => {
                if original_name != name && target_config_path.exists() {
                    return Err(VmCreationError::Validation(format!(
                        "A machine config with name '{}' already exists at '{}'",
                        name,
                        target_config_path.display()
                    )));
                }
            }
        }

        let spice = if self.spice_enabled {
            Some(SpiceConfig {
                enabled: true,
                port: self.spice_port,
            })
        } else {
            None
        };

        let config = MachineConfig {
            name: name.to_string(),
            arch: "x86_64".to_string(),
            firmware: self.firmware.clone(),
            vcpu,
            memory_mib,
            boot_order: Some("dcn".to_string()),
            drives: self.drives.clone(),
            networks: self.networks.clone(),
            port_forwards: self.port_forwards.clone(),
            spice,
            tpm_enabled: self.tpm_enabled,
            ipmi_bmc: self.ipmi_bmc,
            watchdog: self.watchdog,
        };
        // Same checks as for hand-edited JSON, before any disk or file is touched.
        config
            .validate()
            .map_err(|e| VmCreationError::Validation(e.to_string()))?;

        // Pre-flight: decide every disk action before touching anything.
        let mut seen_paths = std::collections::HashSet::new();
        let plans: Vec<_> = self
            .drives
            .iter()
            .filter(|d| d.media == DriveMedia::Disk && seen_paths.insert(&d.path))
            .map(|d| {
                let plan = plan_disk_action(
                    d.size_gib,
                    crate::tui::storage_manager::get_disk_virtual_size_bytes(&d.path),
                );
                (d, plan)
            })
            .collect();

        for (drive, plan) in plans {
            let path_str = drive.path.to_string_lossy().into_owned();
            let (args, what): (Vec<String>, &str) = match plan {
                DiskAction::Create { size_gib } => {
                    if let Some(parent) = drive.path.parent() {
                        fs::create_dir_all(parent).map_err(|source| {
                            VmCreationError::DiskDirCreation {
                                path: parent.to_path_buf(),
                                source,
                            }
                        })?;
                    }
                    tracing::info!(disk = %path_str, size_gib, "Auto-creating qcow2 disk image");
                    (
                        vec![
                            "create".into(),
                            "-f".into(),
                            "qcow2".into(),
                            path_str.clone(),
                            format!("{}G", size_gib),
                        ],
                        "create",
                    )
                }
                DiskAction::Grow { size_gib } => {
                    tracing::info!(disk = %path_str, size_gib, "Growing existing disk image");
                    (
                        vec!["resize".into(), path_str.clone(), format!("{}G", size_gib)],
                        "resize",
                    )
                }
                DiskAction::Shrink {
                    current_gib,
                    requested_gib,
                } => {
                    tracing::warn!(
                        disk = %path_str, current_gib, requested_gib,
                        "Shrinking existing disk image (--shrink); guest data may be lost"
                    );
                    (
                        vec![
                            "resize".into(),
                            "--shrink".into(),
                            path_str.clone(),
                            format!("{}G", requested_gib),
                        ],
                        "shrink",
                    )
                }
                DiskAction::Keep => continue,
            };
            let output = Command::new("qemu-img")
                .args(&args)
                .output()
                .await
                .map_err(|source| VmCreationError::DiskCommandSpawn {
                    path: drive.path.clone(),
                    source,
                })?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr);
                return Err(VmCreationError::DiskCreateFailed {
                    path: drive.path.clone(),
                    details: format!("qemu-img {} failed: {}", what, err.trim()),
                });
            }
        }

        // Write the new config first; only then drop the old file on rename, so a
        // failure anywhere above leaves the original config intact.
        config.save_to_file(&target_config_path)?;
        if let WizardMode::Edit { original_name } = &self.mode {
            if original_name != name {
                // Carry per-VM runtime state (UEFI NVRAM, TPM) over to the new name.
                // Best effort: on failure the files stay under the old name.
                for (from, to) in [
                    (paths.vars_path(original_name), paths.vars_path(name)),
                    (
                        paths.vars_path(original_name).with_extension("source"),
                        paths.vars_path(name).with_extension("source"),
                    ),
                    (paths.tpm_dir(original_name), paths.tpm_dir(name)),
                ] {
                    if from.exists() && !to.exists() {
                        if let Err(e) = fs::rename(&from, &to) {
                            tracing::warn!(from = %from.display(), to = %to.display(), error = %e, "Failed to migrate VM state on rename");
                        }
                    }
                }
                let old_path = paths.config_dir.join(format!("{}.json", original_name));
                if let Err(e) = fs::remove_file(&old_path) {
                    tracing::warn!(path = %old_path.display(), error = %e, "Failed to remove old config after rename");
                }
            }

            if self
                .original_firmware
                .as_ref()
                .is_some_and(|orig| orig != &config.firmware)
            {
                let vars_p = paths.vars_path(name);
                let _ = fs::remove_file(&vars_p);
                let _ = fs::remove_file(vars_p.with_extension("source"));
                tracing::info!(name = %config.name, "Reset NVRAM due to firmware change");
            }
        }
        tracing::info!(name = %config.name, path = %target_config_path.display(), "Saved machine configuration");
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_form_field_navigation() {
        let field = FormField::Name;
        assert_eq!(field.next(true), FormField::Firmware);
        assert_eq!(field.prev(true), FormField::Cancel);

        // Skips PortForwards when has_user_nat is false
        let net_field = FormField::NetworkInterfaces;
        assert_eq!(net_field.next(true), FormField::PortForwards);
        assert_eq!(net_field.next(false), FormField::SpiceEnabled);

        let spice_field = FormField::SpiceEnabled;
        assert_eq!(spice_field.prev(true), FormField::PortForwards);
        assert_eq!(spice_field.prev(false), FormField::NetworkInterfaces);
    }

    #[test]
    fn test_form_toggle_firmware_and_spice() {
        let default_dir = PathBuf::from("/tmp");
        let mut form = CreateVmForm::new(&default_dir, &[]);
        assert_eq!(form.firmware, Firmware::Uefi);

        form.focused_field = FormField::Firmware;
        form.toggle_or_cycle();
        assert_eq!(form.firmware, Firmware::UefiSecureBoot);

        form.toggle_or_cycle();
        assert_eq!(form.firmware, Firmware::Bios);

        form.toggle_or_cycle();
        assert_eq!(form.firmware, Firmware::Uefi);

        form.focused_field = FormField::SpiceEnabled;
        assert!(form.spice_enabled);
        form.toggle_or_cycle();
        assert!(!form.spice_enabled);

        form.focused_field = FormField::TpmEnabled;
        assert!(form.tpm_enabled);
        form.toggle_or_cycle();
        assert!(!form.tpm_enabled);

        form.focused_field = FormField::IpmiBmc;
        assert!(!form.ipmi_bmc);
        form.toggle_or_cycle();
        assert!(form.ipmi_bmc);

        form.focused_field = FormField::Watchdog;
        assert!(!form.watchdog);
        form.toggle_or_cycle();
        assert!(form.watchdog);
    }

    #[tokio::test]
    async fn test_form_validation_empty_name() {
        let paths = AppPaths {
            config_dir: PathBuf::from("/tmp/barelab-test-conf"),
            runtime_dir: PathBuf::from("/tmp/barelab-test-run"),
            state_dir: PathBuf::from("/tmp/barelab-test-state"),
            disks_dir: PathBuf::from("/tmp/barelab-test-disks"),
        };
        let mut form = CreateVmForm::new(&paths.disks_dir, &[]);
        form.name.clear();
        let err = form.execute_creation(&paths).await.unwrap_err();
        assert!(matches!(err, VmCreationError::Validation(_)));
        assert!(err.to_string().contains("VM Name cannot be empty"));
    }

    #[test]
    fn test_conflict_warnings() {
        let default_dir = PathBuf::from("/tmp");
        let mut form = CreateVmForm::new(&default_dir, &[]);
        form.drives = vec![DriveConfig {
            path: PathBuf::from("/images/shared.qcow2"),
            size_gib: Some(20),
            media: DriveMedia::Disk,
            bus: DriveBus::Virtio,
            serial: None,
            paths: 1,
            multipath: false,
            sector_size: 512,
            overlay: false,
            readonly: false,
        }];

        let other_vm = MachineConfig {
            name: "other-vm".to_string(),
            arch: "x86_64".to_string(),
            firmware: Firmware::Uefi,
            vcpu: 2,
            memory_mib: 2048,
            boot_order: None,
            drives: vec![DriveConfig {
                path: PathBuf::from("/images/shared.qcow2"),
                size_gib: Some(20),
                media: DriveMedia::Disk,
                bus: DriveBus::Virtio,
                serial: None,
                paths: 1,
                multipath: false,
                sector_size: 512,
                overlay: false,
                readonly: false,
            }],
            networks: vec![NetworkConfig::default()],
            port_forwards: vec![PortForward {
                host: 2222,
                guest: 22,
                proto: crate::config::Protocol::Tcp,
            }],
            spice: Some(SpiceConfig {
                enabled: true,
                port: 5900,
            }),
            tpm_enabled: false,
            ipmi_bmc: false,
            watchdog: false,
        };

        // Shared disk write conflict detected
        let warn = form.disk_write_conflict_warning(std::slice::from_ref(&other_vm));
        assert!(warn.is_some());
        assert!(warn.unwrap().contains("other-vm"));

        // If overlay is enabled, conflict warning is suppressed
        form.drives[0].overlay = true;
        assert!(form
            .disk_write_conflict_warning(std::slice::from_ref(&other_vm))
            .is_none());

        // Port conflict detected (host 2222)
        let port_warn = form.port_conflict_warning(std::slice::from_ref(&other_vm));
        assert!(port_warn.is_some());

        // If other machine lacks User NAT, its dormant port forward rules are skipped
        let mut dormant_other = other_vm.clone();
        dormant_other.networks.clear();
        assert!(form
            .port_conflict_warning(std::slice::from_ref(&dormant_other))
            .is_none());

        // Without User NAT network, port conflict warning is suppressed
        form.networks.clear();
        assert!(form
            .port_conflict_warning(std::slice::from_ref(&other_vm))
            .is_none());
        form.networks = vec![NetworkConfig::default()];

        // SPICE port allocation & conflict
        form.spice_port = 5900;
        let spice_warn = form.spice_conflict_warning(std::slice::from_ref(&other_vm));
        assert!(spice_warn.is_some());

        // Next port allocation skips 5900
        let next_port = next_available_spice_port(&[other_vm]);
        assert!(next_port > 5900);
    }

    #[test]
    fn test_step_focused_value() {
        let default_dir = PathBuf::from("/tmp");
        let mut form = CreateVmForm::new(&default_dir, &[]);
        form.focused_field = FormField::Vcpu;
        form.step_focused_value(true);
        assert_eq!(form.vcpu, "3");

        form.focused_field = FormField::MemoryMib;
        form.step_focused_value(true);
        assert_eq!(form.memory_mib, "4096");
        form.step_focused_value(false);
        assert_eq!(form.memory_mib, "2048");
    }

    #[test]
    fn test_plan_disk_action() {
        assert_eq!(
            plan_disk_action(None, None),
            DiskAction::Create { size_gib: 20 }
        );
        assert_eq!(
            plan_disk_action(Some(5), None),
            DiskAction::Create { size_gib: 5 }
        );
        // existing disk, no size requested: leave alone (previously shrunk to 20G!)
        assert_eq!(plan_disk_action(None, Some(100 * GIB)), DiskAction::Keep);
        assert_eq!(plan_disk_action(Some(20), Some(20 * GIB)), DiskAction::Keep);
        // UI shows floor(20.5)=20; saving unchanged must not error or resize
        assert_eq!(
            plan_disk_action(Some(20), Some(20 * GIB + GIB / 2)),
            DiskAction::Keep
        );
        assert_eq!(
            plan_disk_action(Some(30), Some(20 * GIB)),
            DiskAction::Grow { size_gib: 30 }
        );
        assert_eq!(
            plan_disk_action(Some(20), Some(100 * GIB)),
            DiskAction::Shrink {
                current_gib: 100,
                requested_gib: 20
            }
        );
    }

    #[tokio::test]
    async fn test_edit_rename_moves_config_and_state() {
        let root = std::env::temp_dir().join(format!("barelab-rename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths {
            config_dir: root.join("cfg"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        paths.ensure_dirs().unwrap();

        // Existing raw disk with no requested size: plan is Keep, so no qemu-img needed.
        let disk = paths.disks_dir.join("old.img");
        fs::write(&disk, b"x").unwrap();
        let old: MachineConfig = serde_json::from_str(&format!(
            r#"{{"name":"old","drives":[{{"path":"{}"}}]}}"#,
            disk.display()
        ))
        .unwrap();
        old.save_to_file(paths.config_dir.join("old.json")).unwrap();
        fs::write(paths.vars_path("old"), b"nvram").unwrap();
        fs::create_dir_all(paths.tpm_dir("old")).unwrap();

        let mut form = CreateVmForm::from_config(&old);
        form.name = "new".to_string();
        let cfg = form.execute_creation(&paths).await.unwrap();

        assert_eq!(cfg.name, "new");
        assert!(paths.config_dir.join("new.json").exists());
        assert!(!paths.config_dir.join("old.json").exists());
        assert_eq!(fs::read(paths.vars_path("new")).unwrap(), b"nvram");
        assert!(paths.tpm_dir("new").is_dir());
        assert!(!paths.vars_path("old").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_name_typing_keeps_custom_or_existing_disk_path() {
        let dir = Path::new("/nonexistent-barelab-disks");
        let mut form = CreateVmForm::new(dir, &[]);
        form.focused_field = FormField::Name;
        form.name = "vm".to_string();
        form.drives[0].path = dir.join("vm.qcow2");
        form.handle_char('2', dir);
        assert_eq!(form.drives[0].path, dir.join("vm2.qcow2")); // default follows
        form.drives[0].path = PathBuf::from("/data/custom.qcow2");
        form.handle_char('3', dir);
        form.handle_backspace(dir);
        assert_eq!(form.drives[0].path, PathBuf::from("/data/custom.qcow2"));
    }

    #[tokio::test]
    async fn test_duplicate_disk_paths_deduplicated() {
        let root = std::env::temp_dir().join(format!("barelab-dedup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths {
            config_dir: root.join("cfg"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        paths.ensure_dirs().unwrap();

        let shared_disk = paths.disks_dir.join("shared.img");
        fs::write(&shared_disk, b"data").unwrap();
        let cfg_json = format!(
            r#"{{"name":"dedup-vm","drives":[{{"path":"{}"}},{{"path":"{}"}}]}}"#,
            shared_disk.display(),
            shared_disk.display()
        );
        let cfg: MachineConfig = serde_json::from_str(&cfg_json).unwrap();
        let mut form = CreateVmForm::from_config(&cfg);
        form.refresh_disk_shrink_warning();
        assert_eq!(form.disk_shrink_warning(), None);

        let res = form.execute_creation(&paths).await;
        assert!(res.is_ok());

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_switching_firmware_resets_nvram() {
        let root = std::env::temp_dir().join(format!("barelab-fw-reset-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths {
            config_dir: root.join("cfg"),
            runtime_dir: root.join("run"),
            state_dir: root.join("state"),
            disks_dir: root.join("disks"),
        };
        paths.ensure_dirs().unwrap();

        let cfg: MachineConfig =
            serde_json::from_str(r#"{"name":"test-fw","firmware":"uefi"}"#).unwrap();
        cfg.save_to_file(paths.config_dir.join("test-fw.json"))
            .unwrap();
        let vars = paths.vars_path("test-fw");
        let source_tag = vars.with_extension("source");
        fs::write(&vars, b"uefi-vars").unwrap();
        fs::write(&source_tag, b"plain-template").unwrap();

        // Switch to uefi-secboot
        let mut form = CreateVmForm::from_config(&cfg);
        form.firmware = Firmware::UefiSecureBoot;
        let updated = form.execute_creation(&paths).await.unwrap();
        assert_eq!(updated.firmware, Firmware::UefiSecureBoot);
        // NVRAM and source tag should have been removed for fresh recreation
        assert!(!vars.exists());
        assert!(!source_tag.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
