use crate::config::{DriveBus, DriveConfig, DriveMedia};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub fn get_disk_virtual_size_gib(p: &Path) -> Option<u64> {
    if !p.exists() || !p.is_file() {
        return None;
    }
    let mut file = fs::File::open(p).ok()?;
    let mut header = [0u8; 32];
    if file.read_exact(&mut header).is_ok() && &header[0..4] == b"QFI\xfb" {
        // qcow2 header stores exact virtual size in bytes at offset 24..32 (big-endian u64)
        let size_bytes = u64::from_be_bytes(header[24..32].try_into().unwrap());
        let size_gib = size_bytes / (1024 * 1024 * 1024);
        return Some(size_gib.max(1));
    }
    // Fallback for raw disk images: file length divided by 1 GiB
    let meta_len = file.metadata().ok()?.len();
    let size_gib = meta_len / (1024 * 1024 * 1024);
    Some(size_gib.max(1))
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

    pub fn toggle_or_cycle(&mut self) {
        match self.focused {
            StorageFocus::InputMedia => {
                self.input_media = match self.input_media {
                    DriveMedia::Disk => DriveMedia::Cdrom,
                    DriveMedia::Cdrom => DriveMedia::Disk,
                };
                if self.input_media == DriveMedia::Cdrom {
                    self.input_readonly = true;
                    self.input_overlay = false;
                }
            }
            StorageFocus::InputBus => {
                self.input_bus = match self.input_bus {
                    DriveBus::Virtio => DriveBus::Scsi,
                    DriveBus::Scsi => DriveBus::Sata,
                    DriveBus::Sata => DriveBus::Nvme,
                    DriveBus::Nvme => DriveBus::Usb,
                    DriveBus::Usb => DriveBus::Ide,
                    DriveBus::Ide => DriveBus::Virtio,
                };
            }
            StorageFocus::InputSectorSize => {
                let sizes = [512, 1024, 2048, 4096, 8192, 16384];
                let idx = sizes
                    .iter()
                    .position(|&s| s == self.input_sector_size)
                    .unwrap_or(0);
                self.input_sector_size = sizes[(idx + 1) % sizes.len()];
            }
            StorageFocus::InputPaths => {
                self.input_paths = match self.input_paths {
                    1 => 2,
                    2 => 4,
                    3 => 4,
                    4 => 8,
                    _ => 1,
                };
            }
            StorageFocus::InputOverlay => {
                self.input_overlay = !self.input_overlay;
            }
            StorageFocus::InputReadOnly => {
                self.input_readonly = !self.input_readonly;
            }
            _ => {}
        }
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

        let existing_serial = if let Some(idx) = self.editing_drive_index {
            self.drives.get(idx).and_then(|d| d.serial.clone())
        } else {
            None
        };

        let size_val = self.input_size_gib.trim().parse::<u64>().ok();

        let drive = DriveConfig {
            path: PathBuf::from(trimmed_path),
            size_gib: size_val,
            media: self.input_media.clone(),
            bus: self.input_bus.clone(),
            serial: existing_serial,
            paths: self.input_paths,
            multipath: self.input_paths > 1,
            sector_size: self.input_sector_size,
            overlay: self.input_overlay,
            readonly: self.input_readonly,
        };

        if let Some(idx) = self.editing_drive_index {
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

        // Verify updated in place
        assert_eq!(modal.drives.len(), 2);
        assert_eq!(modal.drives[1].bus, DriveBus::Sata);
        assert_eq!(modal.drives[1].paths, 4);
        assert!(modal.drives[1].multipath);
        assert_eq!(modal.drives[1].sector_size, 4096);
        assert_eq!(modal.total_rows(), 3);

        // Jump to add new
        modal.jump_to_add_new();
        assert_eq!(modal.selected_drive_index, modal.drives.len());
        assert_eq!(modal.editing_drive_index, None);
        assert!(modal.input_path.is_empty());
        }
}
