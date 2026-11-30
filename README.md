# barelab

A terminal user interface (TUI) in Rust for managing local full VMs via QMP sockets and JSON definitions, built specifically as a testbed for bare-metal OS installers (such as Agama, YaST, Anaconda, etc.).

## Why

`virt-manager` is heavy, GUI-bound, and slow when iterating on system installers, bootloaders, and low-level Linux components locally. Writing one-off shell scripts around `qemu-system-*` quickly turns into unmaintainable flag soup, while `libvirt` adds C dependencies and XML boilerplate that gets in the way during fast local testing.

Why not `cockpit-machines`? It is web/browser-oriented and geared toward remote or administrative management rather than staying inside a local terminal workflow when iterating on installers and serial/boot behavior.

`barelab` focuses on a narrow, fast local loop for simulated bare-metal machines:

- **Declarative JSON configs** instead of verbose XML or sprawling shell wrappers.
- **Direct QMP (QEMU Machine Protocol) control** over Unix domain sockets.
- **Full VM focus** (UEFI/BIOS, ISO media, heterogeneous disks, serial console) tailored to bare-metal installer testing.
- **Multipath Storage Emulation:** Configure matching drive serial numbers across different bus controllers (SCSI, SATA, NVMe) to test DM-Multipath detection and failover.
- **Multi-NIC Bonding & Link Toggling:** Simulate complex network topologies with multiple NICs, isolated VLANs, and live per-link UP/DOWN toggling (`n` key) to test bonding, aggregation, and failover in installers.
- **Fast reset loops** for testing installers and system changes without manual cleanup using ephemeral overlays.
- **Port Forwarding** similar to container port forwarding for easy SSH or web installer attachment.

## Configuration (JSON)

Machines are discovered automatically from `~/.config/barelab/machines/*.json`.
Runtime sockets (QMP, Serial) are safely placed in `~/.local/share/barelab/run/` (or `$XDG_DATA_HOME/barelab/run/`).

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
      "path": "/var/lib/images/agama-disk.qcow2",
      "media": "disk",
      "bus": "scsi",
      "serial": "DISK-SERIAL-100",
      "overlay": true
    },
    {
      "path": "/var/lib/images/agama-disk.qcow2",
      "media": "disk",
      "bus": "sata",
      "serial": "DISK-SERIAL-100",
      "overlay": true
    },
    {
      "path": "/var/lib/images/agama-installer.iso",
      "media": "cdrom",
      "bus": "scsi"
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
    { "host": 2222, "guest": 22, "proto": "tcp" }
  ],
  "spice": {
    "enabled": true,
    "port": 5900
  }
}
```

## Features

- **Fleet Dashboard:** View all configured machines with real-time status (Running, Stopped, Paused) and per-NIC link indicators.
- **Dedicated Storage Manager (`F2` / `Enter`):** Manage an arbitrary list of storage devices across heterogeneous bus types (`VirtIO`, `SCSI`, `SATA`, `NVMe`, `USB`, `IDE`). Add custom serial numbers to test **multipath storage** where multiple controllers point to the same disk identity. Edit any drive in place (`e` / `Enter`).
- **Dedicated Network Manager (`F3` / `Enter`):** Configure multi-NIC environments with diverse hardware models (`virtio-net-pci`, `e1000e`, `rtl8139`, `vmxnet3`), distinct subnets per interface (`10.0.2.0/24`, `10.0.3.0/24`, etc.), and isolated private VLANs for multi-homing tests. Edit any NIC in place (`e` / `Enter`).
- **Per-NIC Link Toggling (`n` key):** In multi-NIC VMs, pressing `n` opens an interface selection popup to selectively bring links UP or DOWN on the fly, with automatic warnings if dropping the primary port-forwarded NIC to test network bonding, aggregation, and failover in OS installers.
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
- **Fast Reset Ephemeral Overlays:** Set `"overlay": true` on any drive to discard writes upon VM exit using QEMU ephemeral snapshots.
- **Dual-Mode Serial Console:**
  - **View Mode:** Scroll and view streaming serial logs alongside VM details with automatic ANSI escape sequence sanitization (protects TUI from bootloader screen-clear codes like `\x1b[2J`).
  - **Interactive Mode:** Send keystrokes directly to the guest over the serial socket (`Ctrl-]` or `F12` to exit).
- **SPICE Graphical Viewer:** Launch `remote-viewer` or `spicy` on demand (`g` key) for installer GUI testing with automatic viewer binary detection and shortcut inhibitor popup suppression (`SPICE_NOGRAB=1`).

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

| Key | Action |
| --- | --- |
| `c` | Open Create VM Wizard |
| `e` | Edit selected stopped VM |
| `↑` / `↓` | Select VM in fleet list |
| `s` | Start selected VM |
| `d` | ACPI graceful shutdown (`system_powerdown`) |
| `k` | Force kill VM process |
| `p` | Pause / Resume VM |
| `n` | Toggle network link state (UP / DOWN) |
| `g` | Launch SPICE viewer (`remote-viewer` or `spicy`) |
| `o` | Inspect full QEMU launch command line |
| `v` | View serial console logs |
| `i` | Enter interactive serial console |
| `Ctrl-]` / `F12` | Exit interactive serial console |
| `r` | Reload machine configurations |
| `q` / `Ctrl-C` | Quit / kill application |

## Building & Running

```bash
cargo build --release
cargo run
```
