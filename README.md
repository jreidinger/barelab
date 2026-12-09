# barelab

A terminal user interface (TUI) in Rust for managing local full VMs via QMP sockets and JSON definitions, built specifically as a testbed for bare-metal OS installers (such as Agama, YaST, Anaconda, etc.).

> **Scope: x86_64 only (proof of concept).** barelab currently supports only x86_64 guests
> on x86_64 hosts. It always runs `qemu-system-x86_64` with the `q35` machine type,
> x86-specific devices (AHCI, ISA IPMI KCS, i6300esb watchdog, `tpm-crb`) and x86_64
> OVMF/SeaBIOS firmware. Other architectures (aarch64, ppc64le, s390x, ...) are out of
> scope for now. Configs with any other `arch` are rejected at load time.

## Why

`virt-manager` is heavy, GUI-bound, and slow when iterating on system installers, bootloaders, and low-level Linux components locally. Writing one-off shell scripts around `qemu-system-*` quickly turns into unmaintainable flag soup, while `libvirt` adds C dependencies and XML boilerplate that gets in the way during fast local testing.

Why not `cockpit-machines`? It is web/browser-oriented and geared toward remote or administrative management rather than staying inside a local terminal workflow when iterating on installers and serial/boot behavior.

`barelab` focuses on a narrow, fast local loop for simulated bare-metal machines:

- **Declarative JSON configs** instead of verbose XML or sprawling shell wrappers.
- **Direct QMP (QEMU Machine Protocol) control** over Unix domain sockets.
- **Full VM focus** (UEFI/BIOS, ISO media, heterogeneous disks, serial console) tailored to bare-metal installer testing.
- **Multipath Storage Emulation:** Configure matching drive serial numbers across supported bus controllers (SCSI, NVMe, VirtIO) to test DM-Multipath detection and failover.
- **Multi-NIC Bonding & Link Toggling:** Simulate complex network topologies with multiple NICs, isolated VLANs, and live per-link UP/DOWN toggling (`n` key) to test bonding, aggregation, and failover in installers.
- **Fast reset loops** for testing installers and system changes without manual cleanup using ephemeral overlays.
- **Port Forwarding** similar to container port forwarding for easy SSH or web installer attachment.

## Screenshots

### Fleet Dashboard & Testbed Guidance
Overview of managed virtual machines with live status, resource allocations, network link state, and the bare-metal guidance card featuring host `tc` TAP throttling commands, proxy parameters, and hardware inspection commands:

![Fleet Dashboard](docs/assets/main.png)

### VM Creation & Configuration Wizard
Create and edit virtual machines with interactive form controls, hardware toggles (TPM 2.0, IPMI BMC, Watchdog), firmware selection (BIOS, UEFI, UEFI Secure Boot), and live resource validation:

![VM Configuration](docs/assets/config.png)

### Dedicated Storage Manager
Manage heterogeneous storage controllers (VirtIO, SCSI, SATA, NVMe, USB, IDE), configure custom sector sizes, and configure multipath access to storage:

![Storage Manager](docs/assets/storage.png)

### Multi-NIC Network Manager
Configure multiple network adapters, assign hardware models, set up isolated VLANs, and attach to host TAP interfaces:

![Network Manager](docs/assets/network.png)

### Serial Console & VT100 Terminal Emulation
Integrated VT100/xterm terminal emulator with 5,000 lines of scrollback for monitoring headless OS installer and bootloader output, with full cursor positioning and ANSI escape sequence support:

![Terminal](docs/assets/terminal.gif)

### Light Theme
Built-in light theme and dark theme (toggle anytime with `t` or `T`):

![Light Theme](docs/assets/light-theme.png)

## Configuration (JSON)

Machines are discovered automatically from `~/.config/barelab/machines/*.json`.
Runtime sockets and pid files (QMP, Serial, TPM) are placed in `~/.local/share/barelab/run/`.
Persistent per-VM state (UEFI NVRAM `<name>.vars.fd`, TPM state `<name>-tpm/`) lives in `~/.local/share/barelab/state/`; files from older versions are moved there automatically on startup.
UEFI firmware is discovered from the standard QEMU firmware descriptors (`/usr/share/qemu/firmware/*.json`, overridable in `/etc/qemu/firmware` and `~/.config/qemu/firmware`).

The `arch` field is optional and defaults to `"x86_64"`, the only accepted value at the moment (see *Scope* above). It exists so configs stay forward compatible if more architectures are added later.

Example machine definition (`~/.config/barelab/machines/agama-test.json`):

```json
{
  "name": "agama-test",
  "arch": "x86_64",
  "firmware": "uefi",
  "vcpu": 4,
  "memory_mib": 4096,
  "boot_order": "dcn",
  "drives": [
    {
      "path": "/var/lib/images/agama-san.qcow2",
      "media": "disk",
      "bus": "scsi",
      "paths": 2,
      "sector_size": 4096,
      "overlay": false
    },
    {
      "path": "/var/lib/images/agama-installer.iso",
      "media": "cdrom",
      "bus": "scsi"
    }
  ],
  "networks": [
    {
      "network_type": "tap",
      "tap_ifname": "tap0",
      "model": "virtio-net-pci"
    }
  ],
  "tpm_enabled": true,
  "ipmi_bmc": true,
  "watchdog": true,
  "port_forwards": [
    { "host": 2222, "guest": 22, "proto": "tcp" }
  ],
  "spice": {
    "enabled": true,
    "port": 5900
  }
}
```

## Features

- **Fleet Dashboard & Bare-Metal Guidance Card:** View all configured machines with real-time status, scrollable Selected VM details (`{` / `}`) and live testbed guidance (`[` / `]`): host TAP existence checks and setup commands, host `tc` TAP throttling commands, enterprise proxy boot parameters, USB flash media notes, and server hardware status.
- **Dedicated Storage Manager (`F2` / `Enter`):** Manage an arbitrary list of storage devices across heterogeneous bus types (`VirtIO`, `SCSI`, `SATA`, `NVMe`, `USB`, `IDE`).
  - **Configurable Sector Sizes:** 512 B (classic), 2048 B (CD/DVD), 4096 B ("4K native": the guest sees 4 KiB logical and physical sectors), or 1K/8K/16K sectors on virtio, SCSI, NVMe and USB. SATA/IDE are limited to 512-byte sectors (a QEMU restriction). CD/DVD media always use 2048-byte sectors, so the setting doesn't apply to them.
  - **Configurable N-Path Multipath SAN:** Set `Paths: [ 1..8 ]` on any disk to automatically provision dual/quad controller paths (e.g. dual/quad SCSI HBAs or emulated `nvme-subsys` controllers) with shared WWN/serial for DM-Multipath and native NVMe multipath testing without manual drive duplication. All paths share one QEMU `-blockdev` node (using `share-rw=on` for SCSI/VirtIO or shared `nvme-ns` namespace for NVMe). Multipath disks can't use ephemeral overlays.
  - **Unsupported combinations:** These are rejected when a config loads and shown as disabled (`N/A`) in the storage manager:
    - overlay on a multipath disk
    - multipath (paths > 1) on SATA, IDE, or USB (only SCSI, NVMe, and VirtIO support multipath)
    - a non-512 sector size on SATA/IDE
    - a read-only hard disk on SATA/IDE (read-only CD-ROMs are fine)
    - a sector size other than 2048 on a CD-ROM
    - a CD-ROM on virtio or NVMe. These buses have no CD device and would only expose the ISO as a plain disk. A new CD-ROM defaults to USB, like a BMC's virtual media, and SATA, SCSI and IDE also work.
  - **In-Place Drive Editing:** Edit any drive in place (`e` / `Enter`).
- **Dedicated Network Manager (`F3` / `Enter`):** Configure multi-NIC environments with diverse hardware models (`virtio-net-pci`, `e1000e`, `rtl8139`, `vmxnet3`), distinct subnets per interface (`10.0.2.0/24`, `10.0.3.0/24`, etc.), isolated private VLANs, or host **TAP** interfaces for network rate-limiting.
- **TPM 2.0 & Full Disk Encryption (FDE2 / Measured Boot):** Built-in software TPM 2.0 (`swtpm` / `tpm-crb`) to test LUKS2 encryption, `systemd-cryptenroll`, and PCR measurements during bare-metal OS installation.
- **UEFI Secure Boot Validation:** Switch firmware to `UEFI Secure Boot` with SMM protection (`smm=on`) and pre-enrolled Microsoft keys to validate signed shims, GRUB, and kernel boot chains.
- **Enterprise Out-of-Band IPMI BMC:** Emulate a hardware Baseboard Management Controller (`ipmi-bmc-sim` + KCS interface) to test installer integration with `ipmitool` (chassis bootdev, SEL logs).
- **Hardware Watchdog Timer:** Emulate an Intel `i6300esb` hardware watchdog with auto-reset actions to test installer automated recovery pipelines.
- **Per-NIC Link Toggling (`n` key):** In multi-NIC VMs, pressing `n` opens an interface selection popup to selectively bring links UP or DOWN on the fly to test network bonding, aggregation, and failover in OS installers.
- **On-Demand QEMU Command Inspection (`o` key):** Press `o` to open a clean popup inspecting the exact full QEMU invocation command line.
- **Persistent Sessions & Re-attachment:** If you quit `barelab` while VMs are running, relaunching `barelab` automatically discovers active VMs via their PID files, re-attaches to their QMP and serial sockets, and resumes monitoring without restarting or interrupting the guest.
- **Create & Edit VM Wizards (`c` / `e`):** Define new VMs or edit existing stopped machines with full form validation, pre-populated settings, and dynamic disk actions (creation/resize). Editing is safely blocked while a VM is running.
- **Port & Disk Write Conflict Detection:** Live non-blocking warnings alert you if multiple machines attempt to forward the same host port (or if the port is in-use on the host) or if multiple machines configure write access to the same disk image without ephemeral overlays (while permitting multipath attachments within the same VM).
- **Dedicated Port Forwarding Manager (`F4` / `Enter`):** Flexible port mapper to configure arbitrary TCP/UDP host-to-guest mappings with one-key presets for SSH (`2222 -> 22`), HTTP (`8080 -> 80`), and HTTPS (`8443 -> 443`).
- **Disk Auto-Inspection, Resizing & Shrinking:** When selecting an existing disk image, provisioning is automatically skipped and disk size is detected; increasing the size resizes the disk via `qemu-img resize`, and decreasing size is supported via `--shrink` with data loss warnings.
- **Host Resource Awareness:** Detects host CPUs and total RAM, alerting the user immediately if configured resources exceed host capacity.
- **Interactive File Browser:** Integrated file picker (`F2` on path inputs) to explore directories with windowed scrolling, live typing search/filtering, and quick shortcut (`Ctrl-N` / `F3`) to select the current directory as the disk target.
- **Systemd Journal Debug Logging:** Integrated with `tracing` and `tracing-journald` so full QEMU execution commands and errors are cleanly logged to systemd journal under identifier `barelab`.
- **Safe Directory Isolation:** Default socket and state management in user-local directories (`~/.local/share/barelab/run/`) and disks in (`~/.local/share/barelab/disks/`) instead of world-writable `/tmp`.
- **Fast Reset Ephemeral Overlays:** Set `"overlay": true` on a single-path drive to discard writes upon VM exit using QEMU ephemeral snapshots. UEFI NVRAM is discarded too, but only when every writable disk is an overlay.
- **UEFI NVRAM Reset (`u` key):** Reset the persistent UEFI NVRAM file (`<name>.vars.fd`) for stopped machines on demand to clear `efibootmgr` boot order overrides written by installers and restore the default clean boot sequence.
- **Dual-Mode Serial Console:**
  - **Terminal emulation:** Guest output goes through a VT100/xterm emulator (`vt100` crate), so full-screen programs such as the GRUB menu and editor, installers, `less` or `vi` render with correct cursor positioning, colors and highlighting. There are 5000 rows of scrollback.
  - **View Mode:** Watch the live screen and scroll back through history.
  - **Interactive Mode:** Keystrokes go straight to the guest (`Ctrl-]` or `F12` to exit), including arrows, `Home`/`End`, `Del`, `PgUp`/`PgDn`, `F1`–`F11`, `Ctrl-<key>` and `Alt-<key>`. For example, `Ctrl-X` or `F10` boots an edited GRUB entry.
  - **Screen size:** The emulated screen matches the view but is never smaller than 80x24, which is what serial guests assume. The title shows the size; run `stty rows R cols C` in the guest to use a larger view fully.
- **Light & Dark Theme Engine (`t` key):** Complete high-contrast color palettes for both dark terminals and white/light background terminals. Auto-detects terminal background via `COLORFGBG` on startup, and toggles on the fly with the `t` key.
- **SPICE Graphical Viewer:** Launch `remote-viewer` or `spicy` on demand (`g` key) for installer GUI testing with automatic viewer binary detection and shortcut inhibitor popup suppression (`SPICE_NOGRAB=1`).

## Testing Server Hardware from the Host

`barelab` allows you to inspect and interact with the simulated hardware directly from your host terminal:

- **TPM 2.0 PCR Verification (Host):**
  Inspect the VM's PCR banks and measured boot status without logging into the guest:
  ```bash
  TCTI="swtpm:path=$HOME/.local/share/barelab/run/<vm-name>.tpm.sock" tpm2_pcrread
  ```
- **Watchdog Timer Testing:**
  The emulated Intel `i6300esb` PCI watchdog exposes `/dev/watchdog` in the guest. To test hardware reset:
  ```bash
  # Inside guest/installer: arm the timer and stop petting it:
  echo 1 > /dev/watchdog
  # Within 60s, QEMU pulses the CPU reset line. The reset event is logged on the host:
  journalctl -t barelab -f
  ```
- **IPMI BMC Out-of-Band Management:**
  QEMU emulates the in-band KCS chip (`/dev/ipmi0`) on the motherboard. Inside the guest, query it via:
  ```bash
  ipmitool -I open mc info
  ```
  *(To control the VM from the host over RMCP+ LAN with `ipmitool -I lanplus -p 6230`, run VirtualBMC on the host: `pip install virtualbmc && vbmc add <vm> --port 6230 && vbmc start <vm>`).*

## Host TAP & Enterprise Proxy Testing

Using an HTTP proxy allows testing OS installer network installations without setting up IP routing (`net.ipv4.ip_forward=1`) or `MASQUERADE` on your host:

1. **Launch a Proxy on the Host:**
   ```bash
   podman run -d --net=host --name test-proxy vimagick/tinyproxy
   ```
2. **Point Installer Boot Cmdline:**
   - **User NAT (Slirp):** `proxy=http://10.0.2.2:8888`
   - **Host TAP (`tap0`):** `proxy=http://<host-tap-ip>:8888` (e.g. `proxy=http://192.168.100.1:8888`)
3. **Why it Bypasses Masquerade:**
   The guest communicates only with your host's local IP across `tap0`. The host proxy downloads all packages using your host's normal internet connection and streams them back to the guest. No NAT or packet forwarding is required.

## Debugging

`barelab` logs directly to systemd's journal via `tracing-journald` with the syslog identifier `barelab`.

To view or follow the logs:

```bash
# Follow live logs for barelab:
journalctl -t barelab -f

# If needed, ensure your user is in the systemd-journal group to view journal logs without sudo:
sudo usermod -aG systemd-journal $USER
```

## SPICE Client Support

When pressing `g`, `barelab` automatically connects to the VM's graphical console using:
- **`spicy`** (`spice-gtk` package on openSUSE, Fedora, etc.) via `-h 127.0.0.1 -p <port>`
- **`remote-viewer`** (`virt-viewer` package) via `spice://127.0.0.1:<port>`

To install on openSUSE:
```bash
sudo zypper in spice-gtk
# or
sudo zypper in virt-viewer
```

## Keybindings

### Dashboard

| Key | Action |
| --- | --- |
| `c` | Open Create VM Wizard |
| `e` | Edit selected stopped VM |
| `t` | Toggle Light / Dark color theme |
| `↑` / `↓` | Select VM in fleet list |
| `{` / `}` or `<` / `>` | Scroll Selected VM Configuration card |
| `PgUp` / `PgDn` or `[` / `]` | Scroll Bare-Metal Testbed Guidance card |
| `s` | Start selected VM |
| `d` | ACPI graceful shutdown (`system_powerdown`) |
| `k` | Force kill VM process |
| `p` | Pause / Resume VM |
| `n` | Toggle network link state (UP / DOWN) |
| `g` | Launch SPICE viewer (`remote-viewer` or `spicy`) |
| `u` | Reset UEFI NVRAM for selected stopped VM |
| `o` | Inspect full QEMU launch command line (`PgUp`/`PgDn` to scroll) |
| `v` | View serial console (`↑`/`↓`, `PgUp`/`PgDn`, `Home` scroll back through history, `End` returns to the live screen, `c` clears) |
| `i` | Enter interactive serial console |
| `Ctrl-]` / `F12` | Exit interactive serial console |
| `r` | Reload machine configurations |
| `?` | Toggle keyboard shortcuts help popup |
| `q` / `Ctrl-C` | Quit application (in the interactive console `Ctrl-C` goes to the guest) |

### Storage, Network & Port Forwarding Managers

| Key | Action |
| --- | --- |
| `Tab` / `Shift-Tab`, arrows | Move focus between fields (`↑`/`↓` select rows in a table) |
| `Enter` / `e` | Edit selected item in place |
| `a` | Jump to add a new device, network interface, or port rule |
| `d` / `Delete` | Delete selected storage device, network card, or port rule |
| `1` / `2` / `3` | One-key presets in Port Forwarding (`SSH`, `HTTP`, `HTTPS`) with auto-conflict resolution |
| `+` / `-` | Change the focused value: step numbers (vCPU, RAM by powers of two, disk size, path count, SPICE port), cycle choices forwards or backwards (firmware, media, bus, sector size), flip toggles |
| `Enter` / `Space` | Cycle a choice forward or flip a toggle (Overlay, ReadOnly, SPICE, TPM, IPMI, Watchdog). On Paths it jumps through 1 → 2 → 4 → 8 |
| `F2` | Open interactive file picker on path inputs |
| `Esc` | Save changes and return to VM wizard (select `[Done]` or press `Esc`) |

## Building & Running

Requirements (x86_64 Linux host):

- `qemu-system-x86_64`, with KVM (`/dev/kvm`) recommended; TCG emulation is used as a fallback.
- `qemu-img` for disk creation and resizing.
- x86_64 OVMF for UEFI VMs (`qemu-ovmf-x86_64` on openSUSE, `ovmf` on Debian/Ubuntu, `edk2-ovmf` on Fedora/Arch).
- Optional: `swtpm` for TPM 2.0, and `remote-viewer` or `spicy` for SPICE.

```bash
cargo build --release
cargo run
```
