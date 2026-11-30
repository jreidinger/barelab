use crate::config::{DriveBus, DriveMedia, Firmware, MachineConfig};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct QemuCommand {
    pub program: String,
    pub args: Vec<String>,
}

pub fn build_qemu_command(
    config: &MachineConfig,
    qmp_socket_path: &Path,
    serial_socket_path: &Path,
    vars_path: &Path,
    pid_file_path: &Path,
) -> QemuCommand {
    let program = format!("qemu-system-{}", config.arch);
    let mut args: Vec<String> = vec![
        "-name".to_string(),
        config.name.clone(),
        "-pidfile".to_string(),
        pid_file_path.display().to_string(),
    ];

    if config.firmware == Firmware::Uefi {
        args.push("-machine".to_string());
        args.push("q35".to_string());
    }

    args.push("-m".to_string());
    args.push(format!("{}M", config.memory_mib));

    args.push("-smp".to_string());
    args.push(config.vcpu.to_string());

    // Acceleration: try KVM first, fallback gracefully to TCG
    args.push("-accel".to_string());
    args.push("kvm".to_string());
    args.push("-accel".to_string());
    args.push("tcg".to_string());

    // Firmware
    if config.firmware == Firmware::Uefi {
        struct OvmfPair {
            code: &'static str,
            vars: &'static str,
        }

        let ovmf_pairs = [
            // openSUSE
            OvmfPair {
                code: "/usr/share/qemu/ovmf-x86_64-code.bin",
                vars: "/usr/share/qemu/ovmf-x86_64-vars.bin",
            },
            // Debian / Ubuntu (standard 2M)
            OvmfPair {
                code: "/usr/share/OVMF/OVMF_CODE.fd",
                vars: "/usr/share/OVMF/OVMF_VARS.fd",
            },
            // Ubuntu (4M)
            OvmfPair {
                code: "/usr/share/OVMF/OVMF_CODE_4M.fd",
                vars: "/usr/share/OVMF/OVMF_VARS_4M.fd",
            },
            // Fedora / RHEL
            OvmfPair {
                code: "/usr/share/edk2/ovmf/OVMF_CODE.fd",
                vars: "/usr/share/edk2/ovmf/OVMF_VARS.fd",
            },
            // Arch Linux
            OvmfPair {
                code: "/usr/share/edk2-ovmf/x64/OVMF_CODE.fd",
                vars: "/usr/share/edk2-ovmf/x64/OVMF_VARS.fd",
            },
        ];

        let single_roms = [
            "/usr/share/qemu/ovmf-x86_64.bin",
            "/usr/share/ovmf/OVMF.fd",
            "/usr/share/ovmf/x64/OVMF.fd",
        ];

        if let Some(pair) = ovmf_pairs
            .iter()
            .find(|p| Path::new(p.code).exists() && Path::new(p.vars).exists())
        {
            if !vars_path.exists() {
                if let Some(parent) = vars_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::copy(pair.vars, vars_path);
            }

            args.push("-drive".to_string());
            args.push(format!(
                "if=pflash,format=raw,unit=0,readonly=on,file={}",
                pair.code
            ));

            let has_overlay = config.drives.iter().any(|d| d.overlay);
            let mut vars_spec = format!("if=pflash,format=raw,unit=1,file={}", vars_path.display());
            if has_overlay {
                vars_spec.push_str(",snapshot=on");
            }
            args.push("-drive".to_string());
            args.push(vars_spec);
        } else if let Some(single) = single_roms.iter().find(|p| Path::new(p).exists()) {
            args.push("-bios".to_string());
            args.push(single.to_string());
        } else {
            args.push("-drive".to_string());
            args.push(
                "if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/qemu/ovmf-x86_64-code.bin"
                    .to_string(),
            );
        }
    }

    // QMP socket
    args.push("-chardev".to_string());
    args.push(format!(
        "socket,id=qmp0,path={},server=on,wait=off",
        qmp_socket_path.display()
    ));
    args.push("-mon".to_string());
    args.push("chardev=qmp0,mode=control".to_string());

    // Serial socket
    args.push("-chardev".to_string());
    args.push(format!(
        "socket,id=serial0,path={},server=on,wait=off",
        serial_socket_path.display()
    ));
    args.push("-serial".to_string());
    args.push("chardev:serial0".to_string());

    // Display & Graphics / SPICE
    if let Some(spice) = &config.spice {
        if spice.enabled {
            args.push("-spice".to_string());
            args.push(format!(
                "port={},addr=127.0.0.1,disable-ticketing=on",
                spice.port
            ));
            args.push("-vga".to_string());
            args.push("virtio".to_string());

            // USB tablet for seamless cursor synchronization in SPICE
            args.push("-usb".to_string());
            args.push("-device".to_string());
            args.push("usb-tablet".to_string());

            // SPICE vdagent channel for resolution auto-resize & clipboard
            args.push("-device".to_string());
            args.push("virtio-serial-pci".to_string());
            args.push("-chardev".to_string());
            args.push("spicevmc,id=vdagent,name=vdagent".to_string());
            args.push("-device".to_string());
            args.push("virtserialport,chardev=vdagent,name=com.redhat.spice.0".to_string());
        } else {
            args.push("-display".to_string());
            args.push("none".to_string());
            args.push("-vga".to_string());
            args.push("none".to_string());
        }
    } else {
        args.push("-display".to_string());
        args.push("none".to_string());
        args.push("-vga".to_string());
        args.push("none".to_string());
    }

    // Boot Order
    if let Some(boot_order) = &config.boot_order {
        args.push("-boot".to_string());
        args.push(format!("order={}", boot_order));
    }

    // Networking
    let enabled_networks: Vec<(usize, &crate::config::NetworkConfig)> = config
        .networks
        .iter()
        .enumerate()
        .filter(|(_, n)| n.enabled)
        .collect();

    if !enabled_networks.is_empty() {
        let mut first_user_idx = None;

        for (i, net) in &enabled_networks {
            let netdev_id = format!("net{}", i);
            let nic_id = format!("nic{}", i);

            match net.network_type {
                crate::config::NetworkType::User => {
                    let mut netdev_spec = format!("user,id={}", netdev_id);
                    // Differentiate subnets: net0 = 10.0.2.0/24, net1 = 10.0.3.0/24, etc.
                    let subnet_idx = 2 + i;
                    netdev_spec.push_str(&format!(",net=10.0.{}.0/24", subnet_idx));

                    // Attach port forwards to the first user network
                    if first_user_idx.is_none() {
                        first_user_idx = Some(*i);
                        for pf in &config.port_forwards {
                            netdev_spec.push_str(&format!(
                                ",hostfwd={}::{}-:{}",
                                pf.proto, pf.host, pf.guest
                            ));
                        }
                    }
                    args.push("-netdev".to_string());
                    args.push(netdev_spec);
                }
                crate::config::NetworkType::Isolated => {
                    // Isolated network via socket multicast or local hubport
                    args.push("-netdev".to_string());
                    args.push(format!(
                        "socket,id={},mcast=230.0.0.1:{}",
                        netdev_id,
                        1234 + i
                    ));
                }
            }

            let mut dev_spec = format!("{},netdev={},id={}", net.model, netdev_id, nic_id);
            if let Some(mac) = &net.mac {
                dev_spec.push_str(&format!(",mac={}", mac));
            }
            args.push("-device".to_string());
            args.push(dev_spec);
        }
    } else {
        args.push("-net".to_string());
        args.push("none".to_string());
    }

    // Storage / Drives
    let mut has_scsi_controller = false;
    let mut has_usb_controller = false;
    let mut has_ahci_controller = false;

    for (i, drive) in config.drives.iter().enumerate() {
        let drive_id = format!("drive{}", i);
        let media_str = match drive.media {
            DriveMedia::Disk => "disk",
            DriveMedia::Cdrom => "cdrom",
        };

        match drive.bus {
            DriveBus::Virtio => {
                let mut spec = format!(
                    "file={},if=none,media={},id={}",
                    drive.path.display(),
                    media_str,
                    drive_id
                );
                if drive.overlay {
                    spec.push_str(",snapshot=on");
                }
                if drive.readonly {
                    spec.push_str(",readonly=on");
                }
                args.push("-drive".to_string());
                args.push(spec);

                let mut dev_spec = format!("virtio-blk-pci,drive={}", drive_id);
                if let Some(ser) = &drive.serial {
                    dev_spec.push_str(&format!(",serial={}", ser));
                }
                args.push("-device".to_string());
                args.push(dev_spec);
            }
            DriveBus::Sata => {
                if !has_ahci_controller {
                    args.push("-device".to_string());
                    args.push("ahci,id=ahci0".to_string());
                    has_ahci_controller = true;
                }
                let mut spec = format!(
                    "file={},if=none,media={},id={}",
                    drive.path.display(),
                    media_str,
                    drive_id
                );
                if drive.overlay {
                    spec.push_str(",snapshot=on");
                }
                if drive.readonly {
                    spec.push_str(",readonly=on");
                }
                args.push("-drive".to_string());
                args.push(spec);

                let dev_type = match drive.media {
                    DriveMedia::Disk => "ide-hd",
                    DriveMedia::Cdrom => "ide-cd",
                };
                let mut dev_spec = format!("{},bus=ahci0.{},drive={}", dev_type, i % 6, drive_id);
                if let Some(ser) = &drive.serial {
                    dev_spec.push_str(&format!(",serial={}", ser));
                }
                args.push("-device".to_string());
                args.push(dev_spec);
            }
            DriveBus::Ide => {
                let mut spec = format!(
                    "file={},if=none,media={},id={}",
                    drive.path.display(),
                    media_str,
                    drive_id
                );
                if drive.overlay {
                    spec.push_str(",snapshot=on");
                }
                if drive.readonly {
                    spec.push_str(",readonly=on");
                }
                args.push("-drive".to_string());
                args.push(spec);

                let dev_type = match drive.media {
                    DriveMedia::Disk => "ide-hd",
                    DriveMedia::Cdrom => "ide-cd",
                };
                let mut dev_spec = format!("{},drive={}", dev_type, drive_id);
                if let Some(ser) = &drive.serial {
                    dev_spec.push_str(&format!(",serial={}", ser));
                }
                args.push("-device".to_string());
                args.push(dev_spec);
            }
            DriveBus::Scsi => {
                if !has_scsi_controller {
                    args.push("-device".to_string());
                    args.push("virtio-scsi-pci,id=scsi0".to_string());
                    has_scsi_controller = true;
                }
                let mut spec = format!(
                    "file={},if=none,media={},id={}",
                    drive.path.display(),
                    media_str,
                    drive_id
                );
                if drive.overlay {
                    spec.push_str(",snapshot=on");
                }
                if drive.readonly {
                    spec.push_str(",readonly=on");
                }
                args.push("-drive".to_string());
                args.push(spec);

                let dev_type = match drive.media {
                    DriveMedia::Disk => "scsi-hd",
                    DriveMedia::Cdrom => "scsi-cd",
                };
                let mut dev_spec = format!("{},drive={}", dev_type, drive_id);
                if let Some(ser) = &drive.serial {
                    dev_spec.push_str(&format!(",serial={}", ser));
                }
                args.push("-device".to_string());
                args.push(dev_spec);
            }
            DriveBus::Usb => {
                if !has_usb_controller {
                    args.push("-device".to_string());
                    args.push("qemu-xhci,id=xhci0".to_string());
                    has_usb_controller = true;
                }
                let mut spec = format!(
                    "file={},if=none,media={},id={}",
                    drive.path.display(),
                    media_str,
                    drive_id
                );
                if drive.overlay {
                    spec.push_str(",snapshot=on");
                }
                if drive.readonly {
                    spec.push_str(",readonly=on");
                }
                args.push("-drive".to_string());
                args.push(spec);

                let mut dev_spec = format!("usb-storage,drive={}", drive_id);
                if let Some(ser) = &drive.serial {
                    dev_spec.push_str(&format!(",serial={}", ser));
                }
                args.push("-device".to_string());
                args.push(dev_spec);
            }
            DriveBus::Nvme => {
                let mut spec = format!(
                    "file={},if=none,media={},id={}",
                    drive.path.display(),
                    media_str,
                    drive_id
                );
                if drive.overlay {
                    spec.push_str(",snapshot=on");
                }
                if drive.readonly {
                    spec.push_str(",readonly=on");
                }
                args.push("-drive".to_string());
                args.push(spec);

                let serial_str = drive.serial.clone().unwrap_or_else(|| format!("nvme{}", i));
                args.push("-device".to_string());
                args.push(format!("nvme,serial={},drive={}", serial_str, drive_id));
            }
        }
    }

    QemuCommand { program, args }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DriveConfig, PortForward, SpiceConfig};
    use std::path::PathBuf;

    #[test]
    fn test_build_qemu_args_standard() {
        let config = MachineConfig {
            name: "test-installer".to_string(),
            arch: "x86_64".to_string(),
            firmware: Firmware::Bios,
            vcpu: 2,
            memory_mib: 2048,
            boot_order: Some("dcn".to_string()),
            drives: vec![
                DriveConfig {
                    path: PathBuf::from("/tmp/disk.qcow2"),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Virtio,
                    serial: Some("TEST-VIRTIO-DISK".to_string()),
                    overlay: true,
                    readonly: false,
                },
                DriveConfig {
                    path: PathBuf::from("/tmp/iso.iso"),
                    media: DriveMedia::Cdrom,
                    bus: DriveBus::Scsi,
                    overlay: false,
                    readonly: true,
                    serial: Some("ISO-SERIAL-1".to_string()),
                },
            ],
            networks: vec![
                crate::config::NetworkConfig {
                    enabled: true,
                    network_type: crate::config::NetworkType::User,
                    mac: Some("52:54:00:12:34:56".to_string()),
                    model: "virtio-net-pci".to_string(),
                },
                crate::config::NetworkConfig {
                    enabled: true,
                    network_type: crate::config::NetworkType::Isolated,
                    mac: None,
                    model: "e1000e".to_string(),
                },
            ],
            port_forwards: vec![PortForward {
                host: 2222,
                guest: 22,
                proto: "tcp".to_string(),
            }],
            spice: Some(SpiceConfig {
                enabled: true,
                port: 5900,
            }),
        };

        let qmp = PathBuf::from("/run/test.qmp");
        let serial = PathBuf::from("/run/test.serial");
        let vars = PathBuf::from("/run/test.vars.fd");
        let pid = PathBuf::from("/run/test.pid");
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid);

        assert_eq!(cmd.program, "qemu-system-x86_64");
        assert!(cmd.args.contains(&"-pidfile".to_string()));
        assert!(cmd.args.contains(&"-name".to_string()));
        assert!(cmd.args.contains(&"-accel".to_string()));
        assert!(cmd.args.contains(&"test-installer".to_string()));
        assert!(cmd.args.contains(&"-m".to_string()));
        assert!(cmd.args.contains(&"2048M".to_string()));
        assert!(cmd.args.contains(&"-boot".to_string()));
        assert!(cmd.args.contains(&"order=dcn".to_string()));
        assert!(cmd.args.iter().any(|a| a.contains("hostfwd=tcp::2222-:22")));
        assert!(cmd.args.iter().any(|a| a.contains("10.0.2.0/24")));
        assert!(cmd.args.iter().any(|a| a.contains("mcast=230.0.0.1:1235")));
        assert!(cmd.args.iter().any(|a| a.contains("e1000e")));
        assert!(cmd.args.iter().any(|a| a.contains("snapshot=on")));
        assert!(cmd.args.contains(&"-spice".to_string()));
        assert!(cmd.args.contains(&"virtio".to_string()));
        assert!(cmd.args.contains(&"usb-tablet".to_string()));
        assert!(cmd.args.iter().any(|a| a.contains("port=5900")));
        assert!(cmd.args.iter().any(|a| a.contains("virtio-blk-pci")));
        assert!(cmd
            .args
            .iter()
            .any(|a| a.contains("serial=TEST-VIRTIO-DISK")));
    }

    #[test]
    fn test_build_qemu_args_multipath_and_sata() {
        let config = MachineConfig {
            name: "mp-test".to_string(),
            arch: "x86_64".to_string(),
            firmware: Firmware::Uefi,
            vcpu: 2,
            memory_mib: 1024,
            boot_order: None,
            drives: vec![
                DriveConfig {
                    path: PathBuf::from("/tmp/shared.qcow2"),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Scsi,
                    serial: Some("MP-SERIAL-99".to_string()),
                    overlay: false,
                    readonly: false,
                },
                DriveConfig {
                    path: PathBuf::from("/tmp/shared.qcow2"),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Sata,
                    serial: Some("MP-SERIAL-99".to_string()),
                    overlay: false,
                    readonly: false,
                },
            ],
            networks: vec![],
            port_forwards: vec![],
            spice: None,
        };

        let qmp = PathBuf::from("/run/mp.qmp");
        let serial = PathBuf::from("/run/mp.serial");
        let vars = PathBuf::from("/run/mp.vars.fd");
        let pid = PathBuf::from("/run/mp.pid");
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid);

        assert!(cmd.args.contains(&"-machine".to_string()));
        assert!(cmd.args.contains(&"q35".to_string()));
        assert!(cmd.args.contains(&"ahci,id=ahci0".to_string()));
        assert!(cmd.args.iter().any(|a| a.contains("serial=MP-SERIAL-99")));
        assert!(cmd.args.iter().any(|a| a.contains("bus=ahci0.1")));
    }
}
