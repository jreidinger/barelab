use crate::config::{DriveBus, DriveConfig, DriveMedia};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const GIB: u64 = 1024 * 1024 * 1024;

/// Exact virtual size in bytes. qcow2: from the header; otherwise file length (raw).
pub fn get_disk_virtual_size_bytes(p: &Path) -> Option<u64> {
    if !p.is_file() {
        return None;
    }
    let mut file = fs::File::open(p).ok()?;
    let mut header = [0u8; 32];
    if file.read_exact(&mut header).is_ok() && &header[0..4] == b"QFI\xfb" {
        // qcow2 header stores exact virtual size in bytes at offset 24..32 (big-endian u64)
        return Some(u64::from_be_bytes(header[24..32].try_into().unwrap()));
    }
    Some(file.metadata().ok()?.len())
}

pub fn get_disk_virtual_size_gib(p: &Path) -> Option<u64> {
    get_disk_virtual_size_bytes(p).map(|b| (b / GIB).max(1))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageFocus {
    DrivesList,
    InputPath,
    InputSize,
    InputMedia,
    InputBus,
    InputSectorSize,
    InputPaths,
    InputOverlay,
    InputReadOnly,
    BtnAdd,
    BtnDone,
}

impl StorageFocus {
    pub fn all() -> &'static [StorageFocus] {
        &[
            StorageFocus::DrivesList,
            StorageFocus::InputPath,
            StorageFocus::InputSize,
            StorageFocus::InputMedia,
            StorageFocus::InputBus,
            StorageFocus::InputSectorSize,
            StorageFocus::InputPaths,
            StorageFocus::InputOverlay,
            StorageFocus::InputReadOnly,
            StorageFocus::BtnAdd,
            StorageFocus::BtnDone,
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

/// Next (or previous) element after `cur` in `items`, wrapping around.
fn cycle<T: Clone + PartialEq>(items: &[T], cur: &T, forward: bool) -> T {
    let idx = items.iter().position(|x| x == cur).unwrap_or(0);
    let n = items.len();
    items[if forward {
        (idx + 1) % n
    } else {
        (idx + n - 1) % n
    }]
    .clone()
}

pub struct StorageManagerModal {
    pub drives: Vec<DriveConfig>,
    pub selected_drive_index: usize,
    pub editing_drive_index: Option<usize>,
    pub focused: StorageFocus,

    // Input fields for adding / editing a drive
    pub input_path: String,
    pub input_size_gib: String,
    pub existing_disk_size_gib: Option<u64>,
    pub input_media: DriveMedia,
    pub input_bus: DriveBus,
    pub input_sector_size: u32,
    pub input_paths: u32,
    pub input_overlay: bool,
    pub input_readonly: bool,

    pub error_message: Option<String>,
}

impl StorageManagerModal {
    pub fn new(initial_drives: Vec<DriveConfig>, default_disk_path: &Path) -> Self {
        let mut modal = Self {
            drives: initial_drives,
            selected_drive_index: 0,
            editing_drive_index: None,
            focused: StorageFocus::DrivesList,

            input_path: default_disk_path.to_string_lossy().to_string(),
            input_size_gib: "20".to_string(),
            existing_disk_size_gib: None,
            input_media: DriveMedia::Disk,
            input_bus: DriveBus::Virtio,
            input_sector_size: 512,
            input_paths: 1,
            input_overlay: true,
            input_readonly: false,

            error_message: None,
        };
        modal.sync_form_to_selection();
        modal
    }

    pub fn total_rows(&self) -> usize {
        self.drives.len() + 1
    }

    pub fn sync_form_to_selection(&mut self) {
        if self.selected_drive_index < self.drives.len() {
            let drive = self.drives[self.selected_drive_index].clone();
            self.editing_drive_index = Some(self.selected_drive_index);
            self.input_path = drive.path.to_string_lossy().to_string();
            self.input_media = drive.media.clone();
            self.input_bus = drive.bus.clone();
            self.input_sector_size = drive.sector_size;
            self.input_paths = drive.effective_paths();
            self.input_overlay = drive.overlay;
            self.input_readonly = drive.readonly;
            self.sync_disk_state();
            if let Some(s) = drive.size_gib {
                self.input_size_gib = s.to_string();
            }
        } else {
            // Last row: [ + Add New Storage Device... ]
            self.editing_drive_index = None;
            self.input_path.clear();
            self.input_size_gib = "20".to_string();
            self.existing_disk_size_gib = None;
            self.input_media = DriveMedia::Disk;
            self.input_bus = DriveBus::Virtio;
            self.input_sector_size = 512;
            self.input_paths = 1;
            self.input_overlay = true;
            self.input_readonly = false;
        }
        self.error_message = None;
    }

    pub fn sync_disk_state(&mut self) {
        let p = Path::new(self.input_path.trim());
        if let Some(size_gib) = get_disk_virtual_size_gib(p) {
            self.existing_disk_size_gib = Some(size_gib);
            self.input_size_gib = size_gib.to_string();
        } else {
            self.existing_disk_size_gib = None;
        }
    }

    pub fn load_selected_for_editing(&mut self) {
        self.sync_form_to_selection();
        self.focused = StorageFocus::InputPath;
    }

    pub fn jump_to_add_new(&mut self) {
        self.selected_drive_index = self.drives.len();
        self.sync_form_to_selection();
        self.focused = StorageFocus::InputPath;
    }

    pub fn select_next_drive(&mut self) {
        let total = self.total_rows();
        if total > 0 {
            self.selected_drive_index = (self.selected_drive_index + 1) % total;
            self.sync_form_to_selection();
        }
    }

    pub fn select_prev_drive(&mut self) {
        let total = self.total_rows();
        if total > 0 {
            if self.selected_drive_index == 0 {
                self.selected_drive_index = total - 1;
            } else {
                self.selected_drive_index -= 1;
            }
            self.sync_form_to_selection();
        }
    }

    pub fn delete_selected(&mut self) {
        if self.selected_drive_index < self.drives.len() {
            self.drives.remove(self.selected_drive_index);
            if self.selected_drive_index >= self.drives.len() && !self.drives.is_empty() {
                self.selected_drive_index = self.drives.len() - 1;
            }
            self.sync_form_to_selection();
        }
    }

    /// Change the focused field's value: numbers step by one, choices cycle
    /// (backwards when `forward` is false), booleans flip.
    pub fn change_value(&mut self, forward: bool) {
        match self.focused {
            StorageFocus::InputSize => self.step_size(forward),
            StorageFocus::InputPaths if !self.paths_available() => {
                self.error_message = Some(format!(
                    "Multipath (paths > 1) is not supported on {:?}",
                    self.input_bus
                ));
            }
            StorageFocus::InputPaths => self.step_paths(forward),
            StorageFocus::InputMedia => {
                self.input_media = cycle(
                    &[DriveMedia::Disk, DriveMedia::Cdrom],
                    &self.input_media,
                    forward,
                );
                if self.input_media == DriveMedia::Cdrom {
                    self.input_readonly = true;
                    self.input_overlay = false;
                    if !self.input_bus.supports_cdrom() {
                        self.input_bus = DriveBus::default_cdrom();
                    }
                }
            }
            StorageFocus::InputBus => {
                let buses = [
                    DriveBus::Virtio,
                    DriveBus::Scsi,
                    DriveBus::Sata,
                    DriveBus::Nvme,
                    DriveBus::Usb,
                    DriveBus::Ide,
                ];
                // CD-ROMs skip buses without a CD device (virtio, NVMe).
                let usable: Vec<DriveBus> = buses
                    .into_iter()
                    .filter(|b| self.input_media != DriveMedia::Cdrom || b.supports_cdrom())
                    .collect();
                self.input_bus = cycle(&usable, &self.input_bus, forward);
                if !self.paths_available() {
                    self.input_paths = 1;
                }
            }
            StorageFocus::InputSectorSize if self.input_media == DriveMedia::Cdrom => {
                self.error_message = Some("CD/DVD drives always use 2048-byte sectors".to_string());
            }
            StorageFocus::InputSectorSize if !self.sector_size_available() => {
                self.error_message = Some(format!(
                    "{:?} supports only 512-byte sectors",
                    self.input_bus
                ));
            }
            StorageFocus::InputSectorSize => {
                self.input_sector_size = cycle(
                    &[512, 1024, 2048, 4096, 8192, 16384],
                    &self.input_sector_size,
                    forward,
                );
            }
            StorageFocus::InputOverlay if !self.overlay_available() => {
                self.error_message =
                    Some("Overlay is not available for multipath disks".to_string());
            }
            StorageFocus::InputOverlay => self.input_overlay = !self.input_overlay,
            StorageFocus::InputReadOnly if !self.readonly_available() => {
                self.error_message = Some(format!(
                    "Read-only hard disks are not supported on {:?}",
                    self.input_bus
                ));
            }
            StorageFocus::InputReadOnly => self.input_readonly = !self.input_readonly,
            _ => {}
        }
    }

    /// Enter/Space: cycle forward, except Paths which jumps through the common
    /// layouts 1 -> 2 -> 4 -> 8 -> 1.
    pub fn toggle_or_cycle(&mut self) {
        if self.focused == StorageFocus::InputPaths {
            if !self.paths_available() {
                self.error_message = Some(format!(
                    "Multipath (paths > 1) is not supported on {:?}",
                    self.input_bus
                ));
                return;
            }
            self.input_paths = match self.input_paths {
                1 => 2,
                2 | 3 => 4,
                4..=7 => 8,
                _ => 1,
            };
        } else {
            self.change_value(true);
        }
    }

    /// Paths > 1 (multipath) is only supported on SCSI, NVMe, and VirtIO.
    pub fn paths_available(&self) -> bool {
        self.input_bus.supports_multipath()
    }

    /// Sector size is only a choice for hard disks on buses that support it.
    pub fn sector_size_available(&self) -> bool {
        self.input_media == DriveMedia::Disk && self.input_bus.supports_custom_sector_size()
    }

    pub fn readonly_available(&self) -> bool {
        self.input_media == DriveMedia::Cdrom || self.input_bus.supports_readonly_disk()
    }

    pub fn overlay_available(&self) -> bool {
        self.input_paths <= 1
    }

    pub fn step_size(&mut self, forward: bool) {
        let cur = self.input_size_gib.parse::<u64>().unwrap_or(20);
        if forward {
            self.input_size_gib = (cur + 1).to_string();
        } else if cur > 1 {
            self.input_size_gib = (cur - 1).to_string();
        }
    }

    pub fn step_paths(&mut self, forward: bool) {
        if forward {
            if self.input_paths < 8 {
                self.input_paths += 1;
            }
        } else if self.input_paths > 1 {
            self.input_paths -= 1;
        }
    }

    pub fn add_or_update_drive(&mut self) -> bool {
        let trimmed_path = self.input_path.trim();
        if trimmed_path.is_empty() {
            self.error_message = Some("Drive path cannot be empty".to_string());
            return false;
        }

        let target_idx = self.editing_drive_index.or_else(|| {
            self.drives
                .iter()
                .position(|d| d.path == Path::new(trimmed_path))
        });

        let existing_serial = target_idx
            .and_then(|idx| self.drives.get(idx))
            .and_then(|d| d.serial.clone())
            .or_else(|| {
                self.drives
                    .iter()
                    .find(|d| d.path == Path::new(trimmed_path))
                    .and_then(|d| d.serial.clone())
            });

        let size_val = self.input_size_gib.trim().parse::<u64>().ok();

        let drive = DriveConfig {
            path: PathBuf::from(trimmed_path),
            size_gib: size_val,
            media: self.input_media.clone(),
            bus: self.input_bus.clone(),
            serial: existing_serial,
            paths: if self.paths_available() {
                self.input_paths
            } else {
                1
            },
            multipath: self.paths_available() && self.input_paths > 1,
            sector_size: if self.sector_size_available() {
                self.input_sector_size
            } else {
                512
            },
            overlay: self.input_overlay && self.overlay_available(),
            readonly: self.input_readonly && self.readonly_available(),
        };

        if let Some(idx) = target_idx {
            if idx < self.drives.len() {
                self.drives[idx] = drive;
                self.selected_drive_index = idx;
            } else {
                self.drives.push(drive);
                self.selected_drive_index = self.drives.len();
            }
        } else {
            self.drives.push(drive);
            self.selected_drive_index = self.drives.len();
        }

        self.sync_form_to_selection();
        self.focused = StorageFocus::DrivesList;
        self.error_message = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_manager_edit_drive() {
        let default_p = PathBuf::from("/tmp/disk.qcow2");
        let mut modal = StorageManagerModal::new(
            vec![
                DriveConfig {
                    path: PathBuf::from("/tmp/disk1.qcow2"),
                    size_gib: Some(20),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Virtio,
                    serial: Some("SER1".to_string()),
                    paths: 1,
                    multipath: false,
                    sector_size: 512,
                    overlay: true,
                    readonly: false,
                },
                DriveConfig {
                    path: PathBuf::from("/tmp/disk2.qcow2"),
                    size_gib: Some(20),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Scsi,
                    serial: None,
                    paths: 1,
                    multipath: false,
                    sector_size: 512,
                    overlay: false,
                    readonly: false,
                },
            ],
            &default_p,
        );

        assert_eq!(modal.drives.len(), 2);

        // Select second drive and load for editing
        modal.selected_drive_index = 1;
        modal.load_selected_for_editing();
        assert_eq!(modal.editing_drive_index, Some(1));
        assert_eq!(modal.input_path, "/tmp/disk2.qcow2");
        assert_eq!(modal.input_bus, DriveBus::Scsi);

        // Edit bus to Sata, set paths to 4, and set sector size to 4Kn
        modal.input_bus = DriveBus::Sata;
        modal.input_paths = 4;
        modal.input_sector_size = 4096;
        assert!(modal.add_or_update_drive());
        // SATA can't do 4Kn or multipath, so the stored drive falls back to 512 and 1 path (the UI shows why)

        // Verify updated in place
        assert_eq!(modal.drives.len(), 2);
        assert_eq!(modal.drives[1].bus, DriveBus::Sata);
        assert_eq!(modal.drives[1].paths, 1);
        assert!(!modal.drives[1].multipath);
        assert_eq!(modal.drives[1].sector_size, 512);
        assert_eq!(modal.total_rows(), 3);

        // Jump to add new
        modal.jump_to_add_new();
        assert_eq!(modal.selected_drive_index, modal.drives.len());
        assert_eq!(modal.editing_drive_index, None);
        assert!(modal.input_path.is_empty());

        // Select first drive, edit bus to SCSI, and update
        modal.selected_drive_index = 0;
        modal.load_selected_for_editing();
        modal.input_bus = DriveBus::Scsi;
        assert!(modal.add_or_update_drive());
        assert_eq!(modal.drives[0].serial.as_deref(), Some("SER1"));
        assert_eq!(modal.drives[0].bus, DriveBus::Scsi);

        // From add-new row, re-entering existing drive path updates in place and preserves serial
        modal.jump_to_add_new();
        modal.input_path = "/tmp/disk1.qcow2".to_string();
        modal.input_bus = DriveBus::Virtio;
        assert!(modal.add_or_update_drive());
        assert_eq!(modal.drives[0].serial.as_deref(), Some("SER1"));
        assert_eq!(modal.drives[0].bus, DriveBus::Virtio);
        assert_eq!(modal.drives.len(), 2);
    }

    #[test]
    fn test_change_value_cycles_both_ways() {
        let mut m = StorageManagerModal::new(vec![], Path::new("/tmp/x.qcow2"));
        m.focused = StorageFocus::InputSectorSize;
        m.change_value(false); // 512 wraps back to 16384
        assert_eq!(m.input_sector_size, 16384);
        m.change_value(true);
        assert_eq!(m.input_sector_size, 512);

        m.focused = StorageFocus::InputPaths;
        m.change_value(true);
        assert_eq!(m.input_paths, 2);
        m.toggle_or_cycle(); // Enter: 2 -> 4
        assert_eq!(m.input_paths, 4);

        // on SATA, paths cannot be changed
        m.input_bus = DriveBus::Sata;
        m.input_paths = 1;
        m.change_value(true);
        assert_eq!(m.input_paths, 1);
        assert!(m.error_message.is_some());
        m.error_message = None;
        m.toggle_or_cycle();
        assert_eq!(m.input_paths, 1);
        assert!(m.error_message.is_some());

        // reset back to VirtIO for remaining tests
        m.input_bus = DriveBus::Virtio;
        m.input_paths = 4;

        // multipath disables overlay; the toggle reports why instead of flipping
        m.focused = StorageFocus::InputOverlay;
        let before = m.input_overlay;
        m.change_value(true);
        assert_eq!(m.input_overlay, before);
        assert!(m.error_message.is_some());

        // switching to CD-ROM moves off virtio onto the default CD bus, and
        // cycling the bus never lands on virtio/NVMe
        m.input_bus = DriveBus::Virtio;
        m.focused = StorageFocus::InputMedia;
        m.change_value(true);
        assert_eq!(m.input_media, DriveMedia::Cdrom);
        assert_eq!(m.input_bus, DriveBus::Usb);
        m.focused = StorageFocus::InputBus;
        for _ in 0..8 {
            m.change_value(true);
            assert!(m.input_bus.supports_cdrom(), "{:?}", m.input_bus);
        }
    }
}
