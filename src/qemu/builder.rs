use crate::config::{DriveBus, DriveMedia, Firmware, MachineConfig};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct QemuCommand {
    pub program: String,
    pub args: Vec<String>,
}

pub struct OvmfPair {
    pub code: &'static str,
    pub vars: &'static str,
}

pub fn find_uefi_firmware(secure_boot: bool) -> Option<(&'static str, &'static str)> {
    let secboot_pairs = [
        // openSUSE / SLES SMM with Microsoft keys (recommended for modern Secure Boot)
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-smm-ms-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-smm-ms-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-smm-ms-4m-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-smm-ms-4m-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-ms-4m-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-ms-4m-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-ms-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-ms-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-smm-opensuse-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-smm-opensuse-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-opensuse-4m-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-opensuse-4m-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-opensuse-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-opensuse-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-secboot-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-secboot-vars.bin",
        },
        // Debian / Ubuntu
        OvmfPair {
            code: "/usr/share/OVMF/OVMF_CODE.secboot.fd",
            vars: "/usr/share/OVMF/OVMF_VARS.secboot.fd",
        },
        OvmfPair {
            code: "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd",
            vars: "/usr/share/OVMF/OVMF_VARS_4M.secboot.fd",
        },
        // Fedora / RHEL
        OvmfPair {
            code: "/usr/share/edk2/ovmf/OVMF_CODE.secboot.fd",
            vars: "/usr/share/edk2/ovmf/OVMF_VARS.secboot.fd",
        },
    ];

    let standard_pairs = [
        // openSUSE 4M / SMM / Standard
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-4m-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-4m-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-smm-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-smm-vars.bin",
        },
        OvmfPair {
            code: "/usr/share/qemu/ovmf-x86_64-code.bin",
            vars: "/usr/share/qemu/ovmf-x86_64-vars.bin",
        },
        // Debian / Ubuntu
        OvmfPair {
            code: "/usr/share/OVMF/OVMF_CODE.fd",
            vars: "/usr/share/OVMF/OVMF_VARS.fd",
        },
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

    if secure_boot {
        secboot_pairs
            .iter()
            .find(|p| Path::new(p.code).exists() && Path::new(p.vars).exists())
            .or_else(|| {
                standard_pairs
                    .iter()
                    .find(|p| Path::new(p.code).exists() && Path::new(p.vars).exists())
            })
            .map(|p| (p.code, p.vars))
    } else {
        standard_pairs
            .iter()
            .find(|p| Path::new(p.code).exists() && Path::new(p.vars).exists())
            .or_else(|| {
                secboot_pairs
                    .iter()
                    .find(|p| Path::new(p.code).exists() && Path::new(p.vars).exists())
            })
            .map(|p| (p.code, p.vars))
    }
}

pub fn find_single_uefi_rom() -> Option<&'static str> {
    let single_roms = [
        "/usr/share/qemu/ovmf-x86_64-4m.bin",
        "/usr/share/qemu/ovmf-x86_64-ms.bin",
        "/usr/share/qemu/ovmf-x86_64.bin",
        "/usr/share/ovmf/OVMF.fd",
        "/usr/share/ovmf/x64/OVMF.fd",
    ];
    single_roms.into_iter().find(|p| Path::new(p).exists())
}

/// Escape a value for QEMU's comma-separated option syntax (`,` -> `,,`), so
/// paths/serials/names containing commas can't break out into extra options.
/// see https://www.qemu.org/docs/master/system/qemu-manpage.html#options
pub fn escape_qemu_value(value: impl AsRef<str>) -> String {
    value.as_ref().replace(',', ",,")
}

fn escape_qemu_path(p: &Path) -> String {
    escape_qemu_value(p.to_string_lossy())
}

pub fn build_qemu_command(
    config: &MachineConfig,
    qmp_socket_path: &Path,
    serial_socket_path: &Path,
    vars_path: &Path,
    pid_file_path: &Path,
    tpm_socket_path: &Path,
) -> QemuCommand {
    let program = format!("qemu-system-{}", config.arch);
    let mut args: Vec<String> = vec![
        "-name".to_string(),
        config.name.clone(),
        "-pidfile".to_string(),
        pid_file_path.display().to_string(),
    ];

    if config.firmware == Firmware::UefiSecureBoot {
        args.push("-machine".to_string());
        args.push("q35,smm=on".to_string());
        args.push("-global".to_string());
        args.push("driver=cfi.pflash01,property=secure,value=on".to_string());
    } else if config.firmware == Firmware::Uefi {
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
    if config.firmware == Firmware::Uefi || config.firmware == Firmware::UefiSecureBoot {
        let is_secboot = config.firmware == Firmware::UefiSecureBoot;
        if let Some((code_file, vars_template)) = find_uefi_firmware(is_secboot) {
            if !vars_path.exists() {
                if let Some(parent) = vars_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::copy(vars_template, vars_path);
            }

            args.push("-drive".to_string());
            args.push(format!(
                "if=pflash,format=raw,unit=0,readonly=on,file.locking=off,file={}",
                code_file
            ));

            let has_overlay = config.drives.iter().any(|d| d.overlay);
            let mut vars_spec = format!("if=pflash,format=raw,unit=1,file={}", escape_qemu_path(vars_path));
            if has_overlay {
                vars_spec.push_str(",snapshot=on");
            }
            args.push("-drive".to_string());
            args.push(vars_spec);
        } else if let Some(single) = find_single_uefi_rom() {
            args.push("-bios".to_string());
            args.push(single.to_string());
        }
    }

    // QMP socket
    args.push("-chardev".to_string());
    args.push(format!(
        "socket,id=qmp0,path={},server=on,wait=off",
        escape_qemu_path(qmp_socket_path)
    ));
    args.push("-mon".to_string());
    args.push("chardev=qmp0,mode=control".to_string());

    // Serial socket
    args.push("-chardev".to_string());
    args.push(format!(
        "socket,id=serial0,path={},server=on,wait=off",
        escape_qemu_path(serial_socket_path)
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
        args.push(format!("order={}", escape_qemu_value(boot_order)));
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
                crate::config::NetworkType::Tap => {
                    let ifname = net.tap_ifname.as_deref().unwrap_or("tap0");
                    args.push("-netdev".to_string());
                    args.push(format!(
                        "tap,id={},ifname={},script=no,downscript=no",
                        netdev_id, escape_qemu_value(ifname)
                    ));
                }
            }

            let mut dev_spec = format!("{},netdev={},id={}", escape_qemu_value(&net.model), netdev_id, nic_id);
            if let Some(mac) = &net.mac {
                dev_spec.push_str(&format!(",mac={}", escape_qemu_value(mac)));
            }
            args.push("-device".to_string());
            args.push(dev_spec);
        }
    } else {
        args.push("-net".to_string());
        args.push("none".to_string());
    }

    // Storage / Drives
    let mut has_scsi_controllers = 0;
    let mut has_usb_controller = false;
    let mut has_ahci_controller = false;
    let mut sata_port_counter = 0;

    for (i, drive) in config.drives.iter().enumerate() {
        let media_str = match drive.media {
            DriveMedia::Disk => "disk",
            DriveMedia::Cdrom => "cdrom",
        };

        let path_count = if drive.media == DriveMedia::Disk {
            drive.effective_paths()
        } else {
            1
        };

        let serial_val = if let Some(s) = &drive.serial {
            s.clone()
        } else if path_count > 1 {
            format!("MPATH-{}", i)
        } else if drive.bus == DriveBus::Nvme {
            format!("nvme{}", i)
        } else {
            String::new()
        };
        let serial_val = escape_qemu_value(serial_val);

        for p in 0..path_count {
            let drive_id = if path_count > 1 {
                format!("drive{}_p{}", i, p)
            } else {
                format!("drive{}", i)
            };

            let mut spec = format!(
                "file={},if=none,media={},id={}",
                escape_qemu_path(&drive.path),
                media_str,
                drive_id
            );

            if path_count > 1 {
                spec.push_str(",share-rw=on");
            }
            if drive.overlay {
                spec.push_str(",snapshot=on");
            }
            if drive.readonly {
                spec.push_str(",readonly=on");
            }

            args.push("-drive".to_string());
            args.push(spec);

            let block_size_opt = if drive.sector_size != 512 {
                format!(
                    ",logical_block_size={},physical_block_size={}",
                    drive.sector_size, drive.sector_size
                )
            } else {
                String::new()
            };

            match drive.bus {
                DriveBus::Virtio => {
                    let mut dev_spec = format!("virtio-blk-pci,drive={}{}", drive_id, block_size_opt);
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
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
                    let dev_type = match drive.media {
                        DriveMedia::Disk => "ide-hd",
                        DriveMedia::Cdrom => "ide-cd",
                    };
                    let port = sata_port_counter % 6;
                    sata_port_counter += 1;
                    let mut dev_spec = format!(
                        "{},bus=ahci0.{},drive={}{}",
                        dev_type, port, drive_id, block_size_opt
                    );
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
                    }
                    args.push("-device".to_string());
                    args.push(dev_spec);
                }
                DriveBus::Ide => {
                    let dev_type = match drive.media {
                        DriveMedia::Disk => "ide-hd",
                        DriveMedia::Cdrom => "ide-cd",
                    };
                    let mut dev_spec = format!("{},drive={}{}", dev_type, drive_id, block_size_opt);
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
                    }
                    args.push("-device".to_string());
                    args.push(dev_spec);
                }
                DriveBus::Scsi => {
                    let required_controllers = if path_count > 1 { path_count as usize } else { 1 };
                    while has_scsi_controllers < required_controllers {
                        args.push("-device".to_string());
                        args.push(format!("virtio-scsi-pci,id=scsi{}", has_scsi_controllers));
                        has_scsi_controllers += 1;
                    }

                    let dev_type = match drive.media {
                        DriveMedia::Disk => "scsi-hd",
                        DriveMedia::Cdrom => "scsi-cd",
                    };
                    let scsi_bus = if path_count > 1 {
                        format!("scsi{}.0", p)
                    } else {
                        "scsi0.0".to_string()
                    };

                    let mut dev_spec = format!(
                        "{},bus={},drive={}{}",
                        dev_type, scsi_bus, drive_id, block_size_opt
                    );
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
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
                    let mut dev_spec = format!("usb-storage,drive={}{}", drive_id, block_size_opt);
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
                    }
                    args.push("-device".to_string());
                    args.push(dev_spec);
                }
                DriveBus::Nvme => {
                    let mut dev_spec = format!("nvme,drive={}{}", drive_id, block_size_opt);
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
                    }
                    args.push("-device".to_string());
                    args.push(dev_spec);
                }
            }
        }
    }

    // Hardware TPM 2.0 (FDE / Measured Boot)
    if config.tpm_enabled {
        args.push("-chardev".to_string());
        args.push(format!("socket,id=chrtpm,path={}", escape_qemu_path(tpm_socket_path)));
        args.push("-tpmdev".to_string());
        args.push("emulator,id=tpm0,chardev=chrtpm".to_string());
        args.push("-device".to_string());
        args.push("tpm-crb,tpmdev=tpm0".to_string());
    }

    // Modern Server IPMI Baseboard Management Controller (BMC)
    if config.ipmi_bmc {
        args.push("-device".to_string());
        args.push("ipmi-bmc-sim,id=bmc0".to_string());
        args.push("-device".to_string());
        args.push("isa-ipmi-kcs,bmc=bmc0,irq=5".to_string());
    }

    // Hardware Watchdog Timer
    if config.watchdog {
        args.push("-device".to_string());
        args.push("i6300esb,id=watchdog0".to_string());
        args.push("-watchdog-action".to_string());
        args.push("reset".to_string());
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
                    size_gib: Some(20),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Virtio,
                    serial: Some("TEST-VIRTIO-DISK".to_string()),
                    paths: 1,
                    multipath: false,
                    sector_size: 512,
                    overlay: true,
                    readonly: false,
                },
                DriveConfig {
                    path: PathBuf::from("/tmp/iso.iso"),
                    size_gib: None,
                    media: DriveMedia::Cdrom,
                    bus: DriveBus::Scsi,
                    serial: Some("ISO-SERIAL-1".to_string()),
                    paths: 1,
                    multipath: false,
                    sector_size: 512,
                    overlay: false,
                    readonly: true,
                },
            ],
            networks: vec![
                crate::config::NetworkConfig {
                    enabled: true,
                    network_type: crate::config::NetworkType::User,
                    tap_ifname: None,
                    mac: Some("52:54:00:12:34:56".to_string()),
                    model: "virtio-net-pci".to_string(),
                },
                crate::config::NetworkConfig {
                    enabled: true,
                    network_type: crate::config::NetworkType::Isolated,
                    tap_ifname: None,
                    mac: None,
                    model: "e1000e".to_string(),
                },
            ],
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

        let qmp = PathBuf::from("/run/test.qmp");
        let serial = PathBuf::from("/run/test.serial");
        let vars = PathBuf::from("/run/test.vars.fd");
        let pid = PathBuf::from("/run/test.pid");
        let tpm = PathBuf::from("/run/test.tpm.sock");
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm);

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
                    size_gib: Some(20),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Scsi,
                    serial: Some("MP-SERIAL-99".to_string()),
                    paths: 1,
                    multipath: false,
                    sector_size: 512,
                    overlay: false,
                    readonly: false,
                },
                DriveConfig {
                    path: PathBuf::from("/tmp/shared.qcow2"),
                    size_gib: Some(20),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Sata,
                    serial: Some("MP-SERIAL-99".to_string()),
                    paths: 1,
                    multipath: false,
                    sector_size: 512,
                    overlay: false,
                    readonly: false,
                },
            ],
            networks: vec![],
            port_forwards: vec![],
            spice: None,
            tpm_enabled: false,
            ipmi_bmc: false,
            watchdog: false,
        };

        let qmp = PathBuf::from("/run/mp.qmp");
        let serial = PathBuf::from("/run/mp.serial");
        let vars = PathBuf::from("/run/mp.vars.fd");
        let pid = PathBuf::from("/run/mp.pid");
        let tpm = PathBuf::from("/run/mp.tpm.sock");
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm);

        assert!(cmd.args.contains(&"-machine".to_string()));
        assert!(cmd.args.contains(&"q35".to_string()));
        assert!(cmd.args.contains(&"ahci,id=ahci0".to_string()));
        assert!(cmd.args.iter().any(|a| a.contains("serial=MP-SERIAL-99")));
        assert!(cmd.args.iter().any(|a| a.contains("bus=ahci0.0")));
    }

    #[test]
    fn test_build_qemu_args_direct_multipath_and_4kn() {
        let config = MachineConfig {
            name: "direct-mp-test".to_string(),
            arch: "x86_64".to_string(),
            firmware: Firmware::Uefi,
            vcpu: 2,
            memory_mib: 1024,
            boot_order: None,
            drives: vec![DriveConfig {
                path: PathBuf::from("/tmp/enterprise-san.qcow2"),
                size_gib: Some(100),
                media: DriveMedia::Disk,
                bus: DriveBus::Scsi,
                serial: Some("SAN-ARRAY-77".to_string()),
                paths: 4,
                multipath: true,
                sector_size: 4096,
                overlay: false,
                readonly: false,
            }],
            networks: vec![],
            port_forwards: vec![],
            spice: None,
            tpm_enabled: false,
            ipmi_bmc: false,
            watchdog: false,
        };

        let qmp = PathBuf::from("/run/dmp.qmp");
        let serial = PathBuf::from("/run/dmp.serial");
        let vars = PathBuf::from("/run/dmp.vars.fd");
        let pid = PathBuf::from("/run/dmp.pid");
        let tpm = PathBuf::from("/run/dmp.tpm.sock");
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm);

        // Verify quad controller paths with share-rw=on
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi0".to_string()));
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi1".to_string()));
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi2".to_string()));
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi3".to_string()));
        assert!(cmd.args.iter().any(|a| a.contains("drive0_p0") && a.contains("share-rw=on")));
        assert!(cmd.args.iter().any(|a| a.contains("drive0_p3") && a.contains("share-rw=on")));

        // Verify 4Kn block size on device
        assert!(cmd.args.iter().any(|a| a.contains("bus=scsi0.0") && a.contains("logical_block_size=4096")));
        assert!(cmd.args.iter().any(|a| a.contains("bus=scsi3.0") && a.contains("physical_block_size=4096")));
    }

    #[test]
    fn test_build_qemu_args_secureboot_tpm_ipmi_watchdog_tap() {
        let config = MachineConfig {
            name: "server-dl380".to_string(),
            arch: "x86_64".to_string(),
            firmware: Firmware::UefiSecureBoot,
            vcpu: 4,
            memory_mib: 4096,
            boot_order: None,
            drives: vec![],
            networks: vec![crate::config::NetworkConfig {
                enabled: true,
                network_type: crate::config::NetworkType::Tap,
                tap_ifname: Some("tap12".to_string()),
                mac: None,
                model: "virtio-net-pci".to_string(),
            }],
            port_forwards: vec![],
            spice: None,
            tpm_enabled: true,
            ipmi_bmc: true,
            watchdog: true,
        };

        let qmp = PathBuf::from("/run/dl.qmp");
        let serial = PathBuf::from("/run/dl.serial");
        let vars = PathBuf::from("/run/dl.vars.fd");
        let pid = PathBuf::from("/run/dl.pid");
        let tpm = PathBuf::from("/run/dl.tpm.sock");
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm);

        // Verify Secure Boot SMM & flash property
        assert!(cmd.args.contains(&"q35,smm=on".to_string()));
        assert!(cmd.args.contains(&"driver=cfi.pflash01,property=secure,value=on".to_string()));

        // Verify TAP interface
        assert!(cmd.args.iter().any(|a| a.contains("tap,id=net0,ifname=tap12")));

        // Verify TPM 2.0
        assert!(cmd.args.contains(&"tpm-crb,tpmdev=tpm0".to_string()));

        // Verify IPMI BMC
        assert!(cmd.args.contains(&"ipmi-bmc-sim,id=bmc0".to_string()));
        assert!(cmd.args.contains(&"isa-ipmi-kcs,bmc=bmc0,irq=5".to_string()));

        // Verify Watchdog
        assert!(cmd.args.contains(&"i6300esb,id=watchdog0".to_string()));
        assert!(cmd.args.contains(&"reset".to_string()));
    }

    #[test]
    fn test_comma_escaping() {
        assert_eq!(escape_qemu_value("a,b"), "a,,b");
        let mut config: MachineConfig = serde_json::from_str(
            r#"{"name":"t","drives":[{"path":"/x.qcow2","bus":"virtio"}]}"#,
        )
        .unwrap();
        config.drives[0].path = PathBuf::from("/tmp/a,file=/etc/passwd.qcow2");
        config.drives[0].serial = Some("S,readonly=on".to_string());
        let cmd = build_qemu_command(
            &config,
            Path::new("/tmp/q,.sock"),
            Path::new("/tmp/s.sock"),
            Path::new("/tmp/v.fd"),
            Path::new("/tmp/p.pid"),
            Path::new("/tmp/t.sock"),
        );
        let joined = cmd.args.join("\n");
        assert!(joined.contains("file=/tmp/a,,file=/etc/passwd.qcow2,if=none"));
        assert!(joined.contains("serial=S,,readonly=on"));
        assert!(joined.contains("path=/tmp/q,,.sock"));
    }
}
