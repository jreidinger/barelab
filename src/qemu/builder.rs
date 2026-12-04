use crate::config::{DriveBus, DriveMedia, Firmware, MachineConfig};
use crate::qemu::firmware::UefiFirmware;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct QemuCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// Image format for `-blockdev`, which (unlike `-drive`) doesn't probe it.
/// qcow2 is recognised by its header magic; files not created yet are judged by
/// extension, everything else is raw.
fn image_format(path: &Path) -> &'static str {
    use std::io::Read;
    let mut magic = [0u8; 4];
    let is_qcow2 = match std::fs::File::open(path) {
        Ok(mut f) => f.read_exact(&mut magic).is_ok() && &magic == b"QFI\xfb",
        Err(_) => path.extension().is_some_and(|e| e == "qcow2"),
    };
    if is_qcow2 {
        "qcow2"
    } else {
        "raw"
    }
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
    uefi: Option<&UefiFirmware>,
) -> QemuCommand {
    let program = format!("qemu-system-{}", config.arch);
    let mut args = Vec::new();

    let uefi = uefi.filter(|_| config.firmware != Firmware::Bios);
    let smm = uefi.is_some_and(|fw| fw.requires_smm);

    append_platform_args(&mut args, config, pid_file_path, smm);
    append_firmware_args(&mut args, config, uefi, vars_path);
    append_management_args(&mut args, qmp_socket_path, serial_socket_path);
    append_display_args(&mut args, config);
    append_boot_args(&mut args, config);
    append_network_args(&mut args, config);
    append_drive_args(&mut args, config);
    append_peripherals_args(&mut args, config, tpm_socket_path);

    QemuCommand { program, args }
}

fn append_platform_args(
    args: &mut Vec<String>,
    config: &MachineConfig,
    pid_file_path: &Path,
    smm: bool,
) {
    args.push("-name".to_string());
    args.push(config.name.clone());
    args.push("-pidfile".to_string());
    args.push(pid_file_path.display().to_string());

    // Every VM uses q35: it's what the UEFI firmware descriptors target, it has
    // built-in AHCI/LPC for SATA/IDE/ISA devices, and SeaBIOS boots it fine.
    // Secure Boot firmware built with SMM also needs a secure pflash.
    args.push("-machine".to_string());
    args.push(if smm { "q35,smm=on" } else { "q35" }.to_string());
    if smm {
        args.push("-global".to_string());
        args.push("driver=cfi.pflash01,property=secure,value=on".to_string());
    }

    args.push("-m".to_string());
    args.push(format!("{}M", config.memory_mib));

    args.push("-smp".to_string());
    args.push(config.vcpu.to_string());

    // Acceleration: try KVM first, fall back to TCG. `max` exposes every CPU
    // feature the active accelerator supports (host passthrough under KVM) instead
    // of the ancient default `qemu64` model.
    args.push("-accel".to_string());
    args.push("kvm".to_string());
    args.push("-accel".to_string());
    args.push("tcg".to_string());
    args.push("-cpu".to_string());
    args.push("max".to_string());
}

fn append_firmware_args(
    args: &mut Vec<String>,
    config: &MachineConfig,
    uefi: Option<&UefiFirmware>,
    vars_path: &Path,
) {
    // UEFI firmware: read-only code + per-VM NVRAM (provisioned by the runner).
    if let Some(fw) = uefi {
        args.push("-drive".to_string());
        args.push(format!(
            "if=pflash,format=raw,unit=0,readonly=on,file.locking=off,file={}",
            escape_qemu_path(&fw.code)
        ));

        // NVRAM is ephemeral only if nothing else persists either: every writable
        // disk is an overlay. A persistent install disk must keep its boot entries.
        let mut writable = config
            .drives
            .iter()
            .filter(|d| d.media == DriveMedia::Disk && !d.readonly)
            .peekable();
        let has_overlay = writable.peek().is_some() && writable.all(|d| d.overlay);
        let mut vars_spec = format!(
            "if=pflash,format=raw,unit=1,file={}",
            escape_qemu_path(vars_path)
        );
        if has_overlay {
            vars_spec.push_str(",snapshot=on");
        }
        args.push("-drive".to_string());
        args.push(vars_spec);
    }
}

fn append_management_args(
    args: &mut Vec<String>,
    qmp_socket_path: &Path,
    serial_socket_path: &Path,
) {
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
}

fn append_display_args(args: &mut Vec<String>, config: &MachineConfig) {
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
}

fn append_boot_args(args: &mut Vec<String>, config: &MachineConfig) {
    if let Some(boot_order) = &config.boot_order {
        args.push("-boot".to_string());
        args.push(format!("order={}", escape_qemu_value(boot_order)));
    }
}

fn append_network_args(args: &mut Vec<String>, config: &MachineConfig) {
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
                        // localaddr keeps the multicast LAN on loopback, so lab
                        // traffic never leaks onto the host's physical network.
                        "socket,id={},mcast=230.0.0.1:{},localaddr=127.0.0.1",
                        netdev_id,
                        1234 + i
                    ));
                }
                crate::config::NetworkType::Tap => {
                    let ifname = net.tap_ifname.as_deref().unwrap_or("tap0");
                    args.push("-netdev".to_string());
                    args.push(format!(
                        "tap,id={},ifname={},script=no,downscript=no",
                        netdev_id,
                        escape_qemu_value(ifname)
                    ));
                }
            }

            let mut dev_spec = format!(
                "{},netdev={},id={}",
                escape_qemu_value(&net.model),
                netdev_id,
                nic_id
            );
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
}

fn append_drive_args(args: &mut Vec<String>, config: &MachineConfig) {
    let mut has_scsi_controllers = 0;
    let mut has_usb_controller = false;
    let mut sata_ports_used = 0usize;
    let mut ide_ports_used = 0usize;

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

        // One block backend per image. Multipath exposes that single node through
        // several devices (`share-rw=on` on each); QEMU only allows this with an
        // explicit `-blockdev` node, since two `-drive`s on one image would fight
        // over the image lock.
        let drive_id = format!("drive{}", i);
        if path_count > 1 {
            args.push("-blockdev".to_string());
            args.push(format!(
                "driver={},node-name={},read-only={},file.driver=file,file.filename={}",
                image_format(&drive.path),
                drive_id,
                if drive.readonly { "on" } else { "off" },
                escape_qemu_path(&drive.path),
            ));
        } else {
            let mut spec = format!(
                "file={},if=none,media={},id={}",
                escape_qemu_path(&drive.path),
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
        }

        // CD/DVD devices always present 2048-byte sectors on their own
        // (and ide-cd rejects the property), so only disks get it.
        let block_size_opt = if drive.media == DriveMedia::Disk && drive.sector_size != 512 {
            format!(
                ",logical_block_size={},physical_block_size={}",
                drive.sector_size, drive.sector_size
            )
        } else {
            String::new()
        };

        // NVMe multipath requires a shared subsystem (`nvme-subsys`) and a shared
        // namespace (`nvme-ns,shared=on`). Multiple controllers attach to that
        // subsystem and QEMU assigns them distinct `cntlid` values (0, 1, ...),
        // allowing the guest kernel's native NVMe multipath to group them into a
        // single `/dev/nvme0n1` head.
        if drive.bus == DriveBus::Nvme && path_count > 1 {
            let subsys_id = format!("nvme-subsys{}", i);
            args.push("-device".to_string());
            args.push(format!(
                "nvme-subsys,id={},nqn=nqn.2019-08.org.qemu:{}",
                subsys_id, subsys_id
            ));
            for p in 0..path_count {
                args.push("-device".to_string());
                args.push(format!(
                    "nvme,id=nvme{}_p{},serial={},subsys={}",
                    i, p, serial_val, subsys_id
                ));
            }
            let first_ctrl = format!("nvme{}_p0", i);
            args.push("-device".to_string());
            args.push(format!(
                "nvme-ns,drive={},bus={},nsid=1,shared=on{}",
                drive_id, first_ctrl, block_size_opt
            ));
            continue;
        }

        for p in 0..path_count {
            let drive_id = if path_count > 1 {
                format!("{},share-rw=on", drive_id)
            } else {
                drive_id.clone()
            };

            match drive.bus {
                DriveBus::Virtio => {
                    let mut dev_spec =
                        format!("virtio-blk-pci,drive={}{}", drive_id, block_size_opt);
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
                    }
                    args.push("-device".to_string());
                    args.push(dev_spec);
                }
                DriveBus::Sata | DriveBus::Ide => {
                    // Every AHCI port holds one device. IDE uses the six ports of q35's
                    // built-in ICH9 controller (`ide.N`); SATA, and IDE beyond six, gets
                    // extra `ahci` controllers with six ports each.
                    let bus = if drive.bus == DriveBus::Ide && ide_ports_used < 6 {
                        ide_ports_used += 1;
                        format!("ide.{}", ide_ports_used - 1)
                    } else {
                        let ctrl = sata_ports_used / 6;
                        if sata_ports_used.is_multiple_of(6) {
                            args.push("-device".to_string());
                            args.push(format!("ahci,id=ahci{}", ctrl));
                        }
                        sata_ports_used += 1;
                        format!("ahci{}.{}", ctrl, (sata_ports_used - 1) % 6)
                    };
                    let dev_type = match drive.media {
                        DriveMedia::Disk => "ide-hd",
                        DriveMedia::Cdrom => "ide-cd",
                    };
                    let mut dev_spec = format!(
                        "{},bus={},drive={}{}",
                        dev_type, bus, drive_id, block_size_opt
                    );
                    if !serial_val.is_empty() {
                        dev_spec.push_str(&format!(",serial={}", serial_val));
                    }
                    args.push("-device".to_string());
                    args.push(dev_spec);
                }
                DriveBus::Scsi => {
                    let required_controllers = if path_count > 1 {
                        path_count as usize
                    } else {
                        1
                    };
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
}

fn append_peripherals_args(args: &mut Vec<String>, config: &MachineConfig, tpm_socket_path: &Path) {
    // Hardware TPM 2.0 (FDE / Measured Boot)
    if config.tpm_enabled {
        args.push("-chardev".to_string());
        args.push(format!(
            "socket,id=chrtpm,path={}",
            escape_qemu_path(tpm_socket_path)
        ));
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
        args.push("-action".to_string());
        args.push("watchdog=reset".to_string());
    }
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
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm, None);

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
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm, None);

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
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm, None);

        // Verify quad controller paths with share-rw=on
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi0".to_string()));
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi1".to_string()));
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi2".to_string()));
        assert!(cmd.args.contains(&"virtio-scsi-pci,id=scsi3".to_string()));
        // One shared -blockdev node (format from the .qcow2 extension, file absent)...
        let blockdevs: Vec<&String> = cmd
            .args
            .iter()
            .filter(|a| a.contains("node-name="))
            .collect();
        assert_eq!(
            blockdevs,
            vec!["driver=qcow2,node-name=drive0,read-only=off,file.driver=file,file.filename=/tmp/enterprise-san.qcow2"]
        );
        assert!(!cmd.args.contains(&"-drive".to_string()));
        // ...exposed through four devices, one per controller, all share-rw
        for p in 0..4 {
            let bus = format!("bus=scsi{}.0,drive=drive0,share-rw=on", p);
            assert!(
                cmd.args
                    .iter()
                    .any(|a| a.starts_with("scsi-hd,") && a.contains(&bus)),
                "{bus}"
            );
        }

        // Verify 4Kn block size on device
        assert!(cmd
            .args
            .iter()
            .any(|a| a.contains("bus=scsi0.0") && a.contains("logical_block_size=4096")));
        assert!(cmd
            .args
            .iter()
            .any(|a| a.contains("bus=scsi3.0") && a.contains("physical_block_size=4096")));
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
        let fw = UefiFirmware {
            code: PathBuf::from("/fw/code.bin"),
            vars_template: PathBuf::from("/fw/vars.bin"),
            requires_smm: true,
        };
        let cmd = build_qemu_command(&config, &qmp, &serial, &vars, &pid, &tpm, Some(&fw));

        // Verify Secure Boot SMM & flash property, firmware from the descriptor
        assert!(cmd.args.contains(&"q35,smm=on".to_string()));
        assert!(cmd
            .args
            .iter()
            .any(|a| a.contains("unit=0,readonly=on") && a.ends_with("file=/fw/code.bin")));
        assert!(cmd
            .args
            .iter()
            .any(|a| a.contains("unit=1") && a.ends_with("file=/run/dl.vars.fd")));
        assert!(cmd
            .args
            .contains(&"driver=cfi.pflash01,property=secure,value=on".to_string()));

        // Verify TAP interface
        assert!(cmd
            .args
            .iter()
            .any(|a| a.contains("tap,id=net0,ifname=tap12")));

        // Verify TPM 2.0
        assert!(cmd.args.contains(&"tpm-crb,tpmdev=tpm0".to_string()));

        // Verify IPMI BMC
        assert!(cmd.args.contains(&"ipmi-bmc-sim,id=bmc0".to_string()));
        assert!(cmd
            .args
            .contains(&"isa-ipmi-kcs,bmc=bmc0,irq=5".to_string()));

        // Verify Watchdog
        assert!(cmd.args.contains(&"i6300esb,id=watchdog0".to_string()));
        assert!(cmd.args.contains(&"watchdog=reset".to_string()));
    }

    #[test]
    fn test_comma_escaping() {
        assert_eq!(escape_qemu_value("a,b"), "a,,b");
        let mut config: MachineConfig =
            serde_json::from_str(r#"{"name":"t","drives":[{"path":"/x.qcow2","bus":"virtio"}]}"#)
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
            None,
        );
        let joined = cmd.args.join("\n");
        assert!(joined.contains("file=/tmp/a,,file=/etc/passwd.qcow2,if=none"));
        assert!(joined.contains("serial=S,,readonly=on"));
        assert!(joined.contains("path=/tmp/q,,.sock"));
    }

    fn cfg(json: &str) -> MachineConfig {
        serde_json::from_str(json).unwrap()
    }

    fn build(config: &MachineConfig, uefi: Option<&UefiFirmware>) -> Vec<String> {
        let p = Path::new("/run/x");
        build_qemu_command(config, p, p, Path::new("/run/v.fd"), p, p, uefi).args
    }

    #[test]
    fn test_ahci_ports_never_collide() {
        let drives: Vec<String> = (0..8)
            .map(|i| format!(r#"{{"path":"/s{i}","bus":"sata"}}"#))
            .chain((0..7).map(|i| format!(r#"{{"path":"/i{i}","bus":"ide"}}"#)))
            .collect();
        let args = build(
            &cfg(&format!(
                r#"{{"name":"t","drives":[{}]}}"#,
                drives.join(",")
            )),
            None,
        );
        let buses: Vec<&str> = args
            .iter()
            .filter_map(|a| a.split(",bus=").nth(1))
            .map(|rest| rest.split(',').next().unwrap())
            .collect();
        assert_eq!(buses.len(), 15);
        let unique: std::collections::HashSet<_> = buses.iter().collect();
        assert_eq!(unique.len(), 15, "duplicate AHCI port in {:?}", buses);
        assert!(buses.contains(&"ahci1.1")); // 8th SATA disk on a second controller
        assert!(buses.contains(&"ide.5"));
        assert!(buses.contains(&"ahci1.2")); // 7th IDE disk spills to AHCI
        assert_eq!(args.iter().filter(|a| a.starts_with("ahci,id=")).count(), 2);
    }

    #[test]
    fn test_nvram_snapshot_only_when_everything_is_ephemeral() {
        let fw = UefiFirmware {
            code: "/c".into(),
            vars_template: "/v".into(),
            requires_smm: false,
        };
        let vars = |json: &str| {
            build(&cfg(json), Some(&fw))
                .into_iter()
                .find(|a| a.contains("unit=1"))
                .unwrap()
        };
        let mixed = vars(
            r#"{"name":"t","firmware":"uefi","drives":[
            {"path":"/os.qcow2"},{"path":"/scratch.qcow2","overlay":true}]}"#,
        );
        assert!(!mixed.contains("snapshot=on"), "{mixed}");
        let all = vars(
            r#"{"name":"t","firmware":"uefi","drives":[
            {"path":"/os.qcow2","overlay":true},{"path":"/iso","media":"cdrom"}]}"#,
        );
        assert!(all.contains("snapshot=on"), "{all}");
    }

    #[test]
    fn test_cdrom_never_gets_block_size() {
        let args = build(
            &cfg(r#"{"name":"t","drives":[
                {"path":"/a.iso","media":"cdrom","bus":"sata","sector_size":2048},
                {"path":"/d.qcow2","bus":"scsi","sector_size":4096}]}"#),
            None,
        );
        let cd = args.iter().find(|a| a.starts_with("ide-cd,")).unwrap();
        assert!(!cd.contains("block_size"), "{cd}");
        let hd = args.iter().find(|a| a.starts_with("scsi-hd,")).unwrap();
        assert!(hd.contains("logical_block_size=4096"), "{hd}");
    }

    #[test]
    fn test_nvme_multipath_shared_subsys() {
        let args = build(
            &cfg(r#"{"name":"t","drives":[{
                "path":"/nvme.qcow2",
                "bus":"nvme",
                "paths":3,
                "sector_size":4096,
                "serial":"NVME-MP"
            }]}"#),
            None,
        );

        assert!(args.contains(
            &"nvme-subsys,id=nvme-subsys0,nqn=nqn.2019-08.org.qemu:nvme-subsys0".to_string()
        ));
        assert!(args.contains(&"nvme,id=nvme0_p0,serial=NVME-MP,subsys=nvme-subsys0".to_string()));
        assert!(args.contains(&"nvme,id=nvme0_p1,serial=NVME-MP,subsys=nvme-subsys0".to_string()));
        assert!(args.contains(&"nvme,id=nvme0_p2,serial=NVME-MP,subsys=nvme-subsys0".to_string()));
        assert!(args.contains(&"nvme-ns,drive=drive0,bus=nvme0_p0,nsid=1,shared=on,logical_block_size=4096,physical_block_size=4096".to_string()));
    }

    #[test]
    fn test_nvme_single_path_controller() {
        let args = build(
            &cfg(r#"{"name":"t","drives":[{
                "path":"/nvme.qcow2",
                "bus":"nvme",
                "paths":1,
                "sector_size":512
            }]}"#),
            None,
        );

        assert!(!args.iter().any(|a| a.contains("nvme-subsys")));
        assert!(!args.iter().any(|a| a.contains("nvme-ns")));
        assert!(args.contains(&"nvme,drive=drive0,serial=nvme0".to_string()));
    }
}
