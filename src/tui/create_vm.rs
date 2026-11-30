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

    pub fn next(&self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|f| f == self).unwrap_or(0);
        all[(idx + 1) % all.len()]
    }

    pub fn prev(&self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|f| f == self).unwrap_or(0);
        if idx == 0 {
            all[all.len() - 1]
        } else {
            all[idx - 1]
        }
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
}

pub fn next_available_ssh_port(existing_machines: &[MachineConfig]) -> u16 {
    let mut candidate = 2222u16;
    loop {
        let is_taken_by_vm = existing_machines.iter().any(|m| {
            m.port_forwards
                .iter()
                .any(|pf| pf.host == candidate && pf.proto == "tcp")
        });
        let is_bound_on_host = std::net::TcpListener::bind(("127.0.0.1", candidate)).is_err();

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
        let is_bound_on_host = std::net::TcpListener::bind(("127.0.0.1", candidate)).is_err();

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

        Self {
            name: "new-vm".to_string(),
            firmware: Firmware::Uefi,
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
                proto: "tcp".to_string(),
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
        }
    }

    pub fn from_config(config: &MachineConfig) -> Self {
        let host_cpus = host_cpu_cores();
        let host_memory_mib = host_total_memory_mib();

        let spice_enabled = config.spice.as_ref().map(|s| s.enabled).unwrap_or(false);
        let spice_port = config.spice.as_ref().map(|s| s.port).unwrap_or(5900);

        Self {
            name: config.name.clone(),
            firmware: config.firmware.clone(),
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
        }
    }

    pub fn disk_write_conflict_warning(&self, other_machines: &[MachineConfig]) -> Option<String> {
        for drive in &self.drives {
            if drive.readonly || drive.overlay {
                continue; // Read-only or ephemeral overlay is safe
            }

            for other in other_machines {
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

    pub fn port_conflict_warning(&self, other_machines: &[MachineConfig]) -> Option<String> {
        for pf in &self.port_forwards {
            for other in other_machines {
                if let WizardMode::Edit { original_name } = &self.mode {
                    if &other.name == original_name {
                        continue;
                    }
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

            if pf.proto == "tcp" && std::net::TcpListener::bind(("127.0.0.1", pf.host)).is_err() {
                return Some(format!("Host port {} is already in use on host", pf.host));
            }
        }
        None
    }

    pub fn spice_conflict_warning(&self, other_machines: &[MachineConfig]) -> Option<String> {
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

        if std::net::TcpListener::bind(("127.0.0.1", self.spice_port)).is_err() {
            return Some(format!(
                "SPICE port {} is already in use on host",
                self.spice_port
            ));
        }
        None
    }

    pub fn uefi_missing_warning(&self) -> Option<String> {
        if self.firmware != Firmware::Bios
            && crate::qemu::builder::find_uefi_firmware(
                self.firmware == Firmware::UefiSecureBoot,
            )
            .is_none()
            && crate::qemu::builder::find_single_uefi_rom().is_none()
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

    pub fn handle_char(&mut self, c: char, default_disks_dir: &Path) {
        match self.focused_field {
            FormField::Name => {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    self.name.push(c);
                    if let Some(first_disk) = self.drives.first_mut() {
                        first_disk.path = default_disks_dir.join(format!("{}.qcow2", self.name));
                    }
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
            _ => {}
        }
    }

    pub fn handle_backspace(&mut self, default_disks_dir: &Path) {
        match self.focused_field {
            FormField::Name => {
                self.name.pop();
                if let Some(first_disk) = self.drives.first_mut() {
                    first_disk.path = default_disks_dir.join(format!("{}.qcow2", self.name));
                }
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
        if name.is_empty() {
            return Err(VmCreationError::Validation(
                "VM Name cannot be empty.".to_string(),
            ));
        }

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
                if original_name != name {
                    if target_config_path.exists() {
                        return Err(VmCreationError::Validation(format!(
                            "A machine config with name '{}' already exists at '{}'",
                            name,
                            target_config_path.display()
                        )));
                    }
                    let old_path = paths.config_dir.join(format!("{}.json", original_name));
                    let _ = fs::remove_file(old_path);
                }
            }
        }

        // Provision/create/resize any disks in drives
        for drive in &self.drives {
            if drive.media == DriveMedia::Disk {
                let target_size = drive.size_gib.unwrap_or(20);
                if !drive.path.exists() {
                    if let Some(parent) = drive.path.parent() {
                        fs::create_dir_all(parent).map_err(|source| {
                            VmCreationError::DiskDirCreation {
                                path: parent.to_path_buf(),
                                source,
                            }
                        })?;
                    }
                    tracing::info!(
                        disk = %drive.path.display(),
                        size_gib = target_size,
                        "Auto-creating qcow2 disk image"
                    );
                    let output = Command::new("qemu-img")
                        .args([
                            "create",
                            "-f",
                            "qcow2",
                            drive.path.to_str().unwrap(),
                            &format!("{}G", target_size),
                        ])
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
                            details: err.trim().to_string(),
                        });
                    }
                } else if let Ok(meta) = fs::metadata(&drive.path) {
                    let cur_size = meta.len().div_ceil(1024 * 1024 * 1024).max(1);
                    if target_size > cur_size {
                        tracing::info!(
                            disk = %drive.path.display(),
                            cur_size,
                            target_size,
                            "Resizing (expanding) existing disk image"
                        );
                        let output = Command::new("qemu-img")
                            .args([
                                "resize",
                                drive.path.to_str().unwrap(),
                                &format!("{}G", target_size),
                            ])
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
                                details: format!("qemu-img resize failed: {}", err),
                            });
                        }
                    } else if target_size < cur_size {
                        tracing::warn!(
                            disk = %drive.path.display(),
                            cur_size,
                            target_size,
                            "Shrinking existing disk image (--shrink)"
                        );
                        let output = Command::new("qemu-img")
                            .args([
                                "resize",
                                "--shrink",
                                drive.path.to_str().unwrap(),
                                &format!("{}G", target_size),
                            ])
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
                                details: format!("qemu-img shrink failed: {}", err),
                            });
                        }
                    }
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

        config.save_to_file(&target_config_path)?;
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
        assert_eq!(field.next(), FormField::Firmware);
        assert_eq!(field.prev(), FormField::Cancel);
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
            networks: vec![],
            port_forwards: vec![PortForward {
                host: 2222,
                guest: 22,
                proto: "tcp".to_string(),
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
        let warn = form.disk_write_conflict_warning(&[other_vm.clone()]);
        assert!(warn.is_some());
        assert!(warn.unwrap().contains("other-vm"));

        // If overlay is enabled, conflict warning is suppressed
        form.drives[0].overlay = true;
        assert!(form
            .disk_write_conflict_warning(&[other_vm.clone()])
            .is_none());

        // Port conflict detected (host 2222)
        let port_warn = form.port_conflict_warning(&[other_vm.clone()]);
        assert!(port_warn.is_some());

        // SPICE port allocation & conflict
        form.spice_port = 5900;
        let spice_warn = form.spice_conflict_warning(&[other_vm.clone()]);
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
}
