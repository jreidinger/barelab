use crate::errors::ConfigError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Firmware {
    Bios,
    Uefi,
    #[serde(rename = "uefi-secboot")]
    UefiSecureBoot,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DriveMedia {
    Disk,
    Cdrom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DriveBus {
    Virtio,
    Scsi,
    Ide,
    Sata,
    Usb,
    Nvme,
}

impl DriveBus {
    /// QEMU's IDE/AHCI devices require 512-byte logical sectors.
    pub fn supports_custom_sector_size(&self) -> bool {
        !matches!(self, DriveBus::Sata | DriveBus::Ide)
    }

    /// Buses with a real CD/DVD device (`scsi-cd`, `ide-cd`, USB mass storage).
    /// virtio-blk and NVMe would only expose the ISO as a plain disk.
    pub fn supports_cdrom(&self) -> bool {
        !matches!(self, DriveBus::Virtio | DriveBus::Nvme)
    }

    /// Default bus for a new CD-ROM: USB, like a BMC's "virtual media" or a USB
    /// stick, which is how installers usually arrive on bare metal.
    pub fn default_cdrom() -> Self {
        DriveBus::Usb
    }

    /// QEMU's `ide-hd` can't attach read-only images (`ide-cd` can).
    pub fn supports_readonly_disk(&self) -> bool {
        !matches!(self, DriveBus::Sata | DriveBus::Ide)
    }

    /// Only SCSI, NVMe, and VirtIO support multipath (multiple controller paths to one image).
    pub fn supports_multipath(&self) -> bool {
        matches!(self, DriveBus::Scsi | DriveBus::Nvme | DriveBus::Virtio)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DriveConfig {
    pub path: PathBuf,
    pub size_gib: Option<u64>,
    #[serde(default = "default_drive_media")]
    pub media: DriveMedia,
    #[serde(default = "default_drive_bus")]
    pub bus: DriveBus,
    pub serial: Option<String>,
    #[serde(default = "default_paths")]
    pub paths: u32,
    #[serde(default)]
    pub multipath: bool,
    #[serde(default = "default_sector_size")]
    pub sector_size: u32,
    #[serde(default)]
    pub overlay: bool,
    #[serde(default)]
    pub readonly: bool,
}

/// Sector size every CD/DVD drive reports (fixed by the MMC standard).
pub const CDROM_SECTOR_SIZE: u32 = 2048;

fn default_paths() -> u32 {
    1
}

impl DriveConfig {
    pub fn effective_paths(&self) -> u32 {
        if self.paths > 1 {
            self.paths
        } else if self.multipath {
            2
        } else {
            1
        }
    }
}

fn default_sector_size() -> u32 {
    512
}

fn default_drive_media() -> DriveMedia {
    DriveMedia::Disk
}

fn default_drive_bus() -> DriveBus {
    DriveBus::Virtio
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    #[default]
    Tcp,
    Udp,
}

impl Protocol {
    pub fn toggle(self) -> Self {
        match self {
            Protocol::Tcp => Protocol::Udp,
            Protocol::Udp => Protocol::Tcp,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Tcp => "tcp",
            Protocol::Udp => "udp",
        }
    }

    pub fn as_upper_str(self) -> &'static str {
        match self {
            Protocol::Tcp => "TCP",
            Protocol::Udp => "UDP",
        }
    }
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PortForward {
    pub host: u16,
    pub guest: u16,
    #[serde(default)]
    pub proto: Protocol,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NetworkType {
    User,
    Isolated,
    Tap,
}

fn default_network_type() -> NetworkType {
    NetworkType::User
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetworkConfig {
    #[serde(default = "default_network_type")]
    pub network_type: NetworkType,
    pub tap_ifname: Option<String>,
    pub mac: Option<String>,
    #[serde(default = "default_net_model")]
    pub model: String,
}

fn default_true() -> bool {
    true
}

fn default_net_model() -> String {
    "virtio-net-pci".to_string()
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            network_type: NetworkType::User,
            tap_ifname: None,
            mac: None,
            model: default_net_model(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpiceConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_spice_port")]
    pub port: u16,
}

fn default_spice_port() -> u16 {
    5900
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MachineConfig {
    pub name: String,
    /// Guest architecture. Only `"x86_64"` is supported (POC scope, enforced by
    /// `validate()`); the builder emits x86-only machine, devices and firmware.
    #[serde(default = "default_arch")]
    pub arch: String,
    #[serde(default = "default_firmware")]
    pub firmware: Firmware,
    #[serde(default = "default_vcpu")]
    pub vcpu: u32,
    #[serde(default = "default_memory_mib")]
    pub memory_mib: u64,
    pub boot_order: Option<String>,
    #[serde(default)]
    pub drives: Vec<DriveConfig>,
    #[serde(default = "default_networks")]
    pub networks: Vec<NetworkConfig>,
    #[serde(default)]
    pub port_forwards: Vec<PortForward>,
    pub spice: Option<SpiceConfig>,
    #[serde(default)]
    pub tpm_enabled: bool,
    #[serde(default)]
    pub ipmi_bmc: bool,
    #[serde(default)]
    pub watchdog: bool,
}

fn default_networks() -> Vec<NetworkConfig> {
    vec![NetworkConfig::default()]
}

fn default_arch() -> String {
    "x86_64".to_string()
}

fn default_firmware() -> Firmware {
    Firmware::Bios
}

fn default_vcpu() -> u32 {
    2
}

fn default_memory_mib() -> u64 {
    2048
}

pub const MAX_VM_NAME_LEN: usize = 40;

/// VM names become file names (config, sockets, pid, tpm dir) and QEMU `-name`
/// values, so only a conservative, path-safe ASCII subset is allowed. The length
/// cap keeps `<runtime_dir>/<name>.serial.sock` under the 108-byte sun_path limit.
pub fn validate_vm_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("VM Name cannot be empty.".to_string());
    }
    if name.len() > MAX_VM_NAME_LEN {
        return Err(format!(
            "VM Name must be at most {} characters.",
            MAX_VM_NAME_LEN
        ));
    }
    if name.starts_with('.') || name.starts_with('-') {
        return Err("VM Name must not start with '.' or '-'.".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("VM Name may only contain letters, digits, '-', '_' and '.'.".to_string());
    }
    Ok(())
}

impl MachineConfig {
    /// Structural checks shared by hand-edited JSON (on load) and the creation form.
    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_vm_name(&self.name).map_err(ConfigError::Validation)?;
        // The builder emits x86-specific devices, firmware and machine type.
        if self.arch != "x86_64" {
            return Err(ConfigError::Validation(format!(
                "Unsupported arch '{}': only x86_64 is supported",
                self.arch
            )));
        }
        if self.vcpu == 0 || self.memory_mib < 128 {
            return Err(ConfigError::Validation(
                "vcpu must be > 0 and memory_mib at least 128".to_string(),
            ));
        }
        let invalid = |msg: String| Err(ConfigError::Validation(msg));

        let mut host_ports = std::collections::HashSet::new();
        for pf in &self.port_forwards {
            if pf.host == 0 || pf.guest == 0 {
                return invalid(format!(
                    "Port forward {}->{}: ports must be 1-65535",
                    pf.host, pf.guest
                ));
            }
            if !host_ports.insert((pf.host, pf.proto)) {
                return invalid(format!(
                    "Host port {}/{} is forwarded more than once",
                    pf.host, pf.proto
                ));
            }
        }

        for (i, d) in self.drives.iter().enumerate() {
            if d.path.as_os_str().is_empty() {
                return invalid(format!("Drive #{} has an empty path", i + 1));
            }
            if d.media == DriveMedia::Cdrom && !d.bus.supports_cdrom() {
                return invalid(format!(
                    "Drive #{}: {:?} has no CD-ROM device; use USB, SATA, SCSI or IDE",
                    i + 1,
                    d.bus
                ));
            }
            if d.media == DriveMedia::Cdrom
                && d.sector_size != 512
                && d.sector_size != CDROM_SECTOR_SIZE
            {
                return invalid(format!(
                    "Drive #{}: CD-ROM sector size is fixed at {} bytes; remove sector_size",
                    i + 1,
                    CDROM_SECTOR_SIZE
                ));
            }
            if d.media == DriveMedia::Disk
                && d.sector_size != 512
                && !d.bus.supports_custom_sector_size()
            {
                return invalid(format!(
                    "Drive #{}: {:?} only supports 512-byte sectors; use virtio, SCSI, NVMe or USB for 4Kn",
                    i + 1,
                    d.bus
                ));
            }
            if d.readonly && d.media == DriveMedia::Disk && !d.bus.supports_readonly_disk() {
                return invalid(format!(
                    "Drive #{}: read-only hard disks are not supported on {:?}",
                    i + 1,
                    d.bus
                ));
            }
            if d.overlay && d.media == DriveMedia::Disk && d.effective_paths() > 1 {
                return invalid(format!(
                    "Drive #{}: overlay is not supported for multipath disks",
                    i + 1
                ));
            }
            if d.effective_paths() > 1 && !d.bus.supports_multipath() {
                return invalid(format!(
                    "Drive #{}: multipath (paths > 1) is not supported on {:?}; use virtio, SCSI, or NVMe",
                    i + 1,
                    d.bus
                ));
            }
            if !(d.sector_size.is_power_of_two() && (512..=65536).contains(&d.sector_size)) {
                return invalid(format!(
                    "Drive #{}: sector_size {} must be a power of two between 512 and 65536",
                    i + 1,
                    d.sector_size
                ));
            }
        }

        // QEMU boot letters: a-b floppy, c disk, d cdrom, n-p network.
        if let Some(order) = &self.boot_order {
            if order.is_empty() || !order.chars().all(|c| ('a'..='p').contains(&c)) {
                return invalid(format!(
                    "boot_order '{}' may only contain letters a-p (c=disk, d=cdrom, n=network)",
                    order
                ));
            }
        }
        Ok(())
    }

    pub fn has_user_nat_network(&self) -> bool {
        self.networks
            .iter()
            .any(|n| n.network_type == NetworkType::User)
    }

    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self, ConfigError> {
        let path_ref = path.as_ref();
        let content = fs::read_to_string(path_ref).map_err(|source| ConfigError::Io {
            path: path_ref.to_path_buf(),
            action: "read",
            source,
        })?;
        let config: MachineConfig =
            serde_json::from_str(&content).map_err(|source| ConfigError::JsonParse {
                path: path_ref.to_path_buf(),
                source,
            })?;
        config.validate().map_err(|e| match e {
            ConfigError::Validation(msg) => {
                ConfigError::Validation(format!("{}: {}", path_ref.display(), msg))
            }
            other => other,
        })?;
        Ok(config)
    }

    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> Result<(), ConfigError> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
                path: parent.to_path_buf(),
                action: "create parent directory",
                source,
            })?;
        }
        let content = serde_json::to_string_pretty(self)?;
        // Atomic replace: write a sibling temp file, then rename over the target,
        // so a crash or full disk never leaves a truncated config behind.
        let mut tmp_name = path_ref.as_os_str().to_owned();
        tmp_name.push(".tmp");
        let tmp_path = PathBuf::from(tmp_name);
        let io_err = |path: &Path, action: &'static str| {
            let path = path.to_path_buf();
            move |source| ConfigError::Io {
                path,
                action,
                source,
            }
        };
        fs::write(&tmp_path, content).map_err(io_err(&tmp_path, "write"))?;
        if let Err(e) = fs::rename(&tmp_path, path_ref) {
            let _ = fs::remove_file(&tmp_path);
            return Err(io_err(path_ref, "rename into place")(e));
        }
        Ok(())
    }

    /// Load every `*.json` config. Files that fail to parse or validate are skipped
    /// and reported in the second vector (the TUI owns the terminal, so we must not
    /// print).
    pub fn load_all_from_dir<P: AsRef<Path>>(
        dir: P,
    ) -> Result<(Vec<Self>, Vec<String>), ConfigError> {
        let mut warnings = Vec::new();
        let mut configs = Vec::new();
        let dir_ref = dir.as_ref();
        if !dir_ref.exists() {
            return Ok((configs, warnings));
        }

        let entries = fs::read_dir(dir_ref).map_err(|source| ConfigError::Io {
            path: dir_ref.to_path_buf(),
            action: "list directory",
            source,
        })?;

        for entry in entries {
            let entry = entry.map_err(|source| ConfigError::Io {
                path: dir_ref.to_path_buf(),
                action: "read directory entry",
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                match Self::load_from_file(&path) {
                    Ok(cfg) => configs.push(cfg),
                    Err(e) => {
                        tracing::warn!(path = %path.display(), error = %e, "Failed to load machine config");
                        warnings.push(e.to_string());
                    }
                }
            }
        }
        configs.sort_by(|a, b| a.name.cmp(&b.name));
        Ok((configs, warnings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_vm_name() {
        for ok in ["a", "test-vm", "vm_1.2", "A9"] {
            assert!(validate_vm_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "../x",
            "a/b",
            ".hidden",
            "-x",
            "a b",
            "a,b",
            "é",
            &"x".repeat(41),
        ] {
            assert!(validate_vm_name(bad).is_err(), "{bad}");
        }
    }

    fn invalid(json: &str) -> bool {
        serde_json::from_str::<MachineConfig>(json)
            .unwrap()
            .validate()
            .is_err()
    }

    #[test]
    fn test_validate_structure() {
        assert!(!invalid(
            r#"{"name":"a","boot_order":"dcn","drives":[{"path":"/x","sector_size":4096}],
                "port_forwards":[{"host":2222,"guest":22},{"host":2222,"guest":22,"proto":"udp"}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","port_forwards":[{"host":0,"guest":22}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","port_forwards":[{"host":1,"guest":0}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","port_forwards":[{"host":2222,"guest":22},{"host":2222,"guest":80}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","networks":[],"port_forwards":[{"host":2222,"guest":22}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","networks":[{"network_type":"isolated"}],"port_forwards":[{"host":2222,"guest":22}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","networks":[{"network_type":"user"}],"port_forwards":[{"host":2222,"guest":22}]}"#
        ));

        // Invalid port numbers still fail even without user NAT network
        assert!(invalid(
            r#"{"name":"a","networks":[],"port_forwards":[{"host":0,"guest":22}]}"#
        ));

        // Dormant port forward rules stay in the config
        let no_net: MachineConfig = serde_json::from_str(
            r#"{"name":"a","networks":[],"port_forwards":[{"host":2222,"guest":22}]}"#,
        )
        .unwrap();
        assert!(no_net.validate().is_ok());
        assert_eq!(no_net.port_forwards.len(), 1);
        assert!(invalid(r#"{"name":"a","drives":[{"path":""}]}"#));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","sector_size":1000}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","sector_size":256}]}"#
        ));
        assert!(invalid(r#"{"name":"a","boot_order":"cz"}"#));
        assert!(invalid(r#"{"name":"a","boot_order":""}"#));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","paths":2,"overlay":true}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"sata","sector_size":4096}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"ide","readonly":true}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x.iso","media":"cdrom","bus":"usb","sector_size":4096}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x.iso","media":"cdrom","bus":"virtio"}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x.iso","media":"cdrom","bus":"nvme"}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","drives":[{"path":"/x.iso","media":"cdrom","bus":"sata","sector_size":2048}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"ide","media":"cdrom","readonly":true}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","drives":[{"path":"/x","paths":2},{"path":"/y","overlay":true}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"sata","paths":2}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"ide","paths":2}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"usb","paths":2}]}"#
        ));
        assert!(invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"sata","multipath":true}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"scsi","paths":2}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"nvme","paths":2}]}"#
        ));
        assert!(!invalid(
            r#"{"name":"a","drives":[{"path":"/x","bus":"virtio","paths":2}]}"#
        ));
    }

    #[test]
    fn test_bad_proto_rejected_at_parse() {
        let r = serde_json::from_str::<MachineConfig>(
            r#"{"name":"a","port_forwards":[{"host":1,"guest":2,"proto":"tcp,x=1"}]}"#,
        );
        assert!(r.is_err());
    }

    #[test]
    fn test_parse_minimal_config() {
        let json = r#"{ "name": "test-vm" }"#;
        let config: MachineConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.name, "test-vm");
        assert_eq!(config.arch, "x86_64");
        assert_eq!(config.firmware, Firmware::Bios);
        assert_eq!(config.vcpu, 2);
        assert_eq!(config.memory_mib, 2048);
        assert!(config.drives.is_empty());
        assert!(config.boot_order.is_none());
    }

    #[test]
    fn test_parse_full_config() {
        let json = r#"{
            "name": "full-test",
            "arch": "x86_64",
            "firmware": "uefi",
            "vcpu": 4,
            "memory_mib": 4096,
            "boot_order": "dcn",
            "drives": [
                {
                    "path": "/images/disk1.qcow2",
                    "media": "disk",
                    "bus": "virtio",
                    "overlay": true
                },
                {
                    "path": "/images/installer.iso",
                    "media": "cdrom",
                    "bus": "scsi"
                },
                {
                    "path": "/images/usb-drive.img",
                    "bus": "usb"
                }
            ],
            "networks": [
                {
                    "enabled": true,
                    "network_type": "user",
                    "mac": "52:54:00:12:34:56",
                    "model": "virtio-net-pci"
                },
                {
                    "enabled": true,
                    "network_type": "isolated",
                    "model": "e1000e"
                }
            ],
            "port_forwards": [
                { "host": 2222, "guest": 22 }
            ],
            "spice": {
                "enabled": true,
                "port": 5901
            }
        }"#;

        let config: MachineConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.name, "full-test");
        assert_eq!(config.firmware, Firmware::Uefi);
        assert_eq!(config.vcpu, 4);
        assert_eq!(config.memory_mib, 4096);
        assert_eq!(config.boot_order, Some("dcn".to_string()));
        assert_eq!(config.drives.len(), 3);
        assert_eq!(config.drives[0].media, DriveMedia::Disk);
        assert_eq!(config.drives[0].bus, DriveBus::Virtio);
        assert!(config.drives[0].overlay);
        assert_eq!(config.drives[1].media, DriveMedia::Cdrom);
        assert_eq!(config.drives[1].bus, DriveBus::Scsi);
        assert_eq!(config.drives[2].bus, DriveBus::Usb);
        assert_eq!(config.networks.len(), 2);
        assert_eq!(config.networks[0].network_type, NetworkType::User);
        assert_eq!(config.networks[1].network_type, NetworkType::Isolated);
        assert_eq!(config.networks[1].model, "e1000e");
        assert_eq!(config.port_forwards.len(), 1);
        assert_eq!(config.port_forwards[0].host, 2222);
        assert_eq!(config.port_forwards[0].proto, Protocol::Tcp);
        assert!(config.spice.as_ref().unwrap().enabled);
        assert_eq!(config.spice.as_ref().unwrap().port, 5901);
    }

    #[test]
    fn test_multipath_and_sata() {
        let json = r#"{
            "name": "multipath-test",
            "drives": [
                {
                    "path": "/images/shared.qcow2",
                    "bus": "scsi",
                    "serial": "DISK-SERIAL-1234"
                },
                {
                    "path": "/images/shared.qcow2",
                    "bus": "sata",
                    "serial": "DISK-SERIAL-1234"
                }
            ]
        }"#;

        let config: MachineConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.drives.len(), 2);
        assert_eq!(config.drives[0].bus, DriveBus::Scsi);
        assert_eq!(config.drives[0].serial.as_deref(), Some("DISK-SERIAL-1234"));
        assert_eq!(config.drives[1].bus, DriveBus::Sata);
        assert_eq!(config.drives[1].serial.as_deref(), Some("DISK-SERIAL-1234"));
    }

    #[test]
    fn test_direct_multipath_and_4kn_serde() {
        let json = r#"{
            "name": "enterprise-san-test",
            "drives": [
                {
                    "path": "/images/san.qcow2",
                    "bus": "scsi",
                    "multipath": true,
                    "sector_size": 4096
                }
            ]
        }"#;

        let config: MachineConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.drives.len(), 1);
        assert!(config.drives[0].multipath);
        assert_eq!(config.drives[0].sector_size, 4096);
    }

    #[test]
    fn test_baremetal_hardware_serde() {
        let json = r#"{
            "name": "server-proliant-dl380",
            "firmware": "uefi-secboot",
            "tpm_enabled": true,
            "ipmi_bmc": true,
            "watchdog": true,
            "networks": [
                {
                    "enabled": true,
                    "network_type": "tap",
                    "tap_ifname": "tap0",
                    "model": "virtio-net-pci"
                }
            ]
        }"#;

        let config: MachineConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.firmware, Firmware::UefiSecureBoot);
        assert!(config.tpm_enabled);
        assert!(config.ipmi_bmc);
        assert!(config.watchdog);
        assert_eq!(config.networks[0].network_type, NetworkType::Tap);
        assert_eq!(config.networks[0].tap_ifname.as_deref(), Some("tap0"));
    }
}
