use crate::config::{DriveBus, DriveConfig, DriveMedia};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageFocus {
    DrivesList,
    InputPath,
    InputSize,
    InputMedia,
    InputBus,
    InputSerial,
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
            StorageFocus::InputSerial,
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
    pub input_serial: String,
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
            input_serial: String::new(),
            input_overlay: true,
            input_readonly: false,

            error_message: None,
        };
        modal.sync_disk_state();
        modal
    }

    pub fn load_selected_for_editing(&mut self) {
        if let Some(drive) = self.drives.get(self.selected_drive_index) {
            self.editing_drive_index = Some(self.selected_drive_index);
            self.input_path = drive.path.to_string_lossy().to_string();
            self.input_media = drive.media.clone();
            self.input_bus = drive.bus.clone();
            self.input_serial = drive.serial.clone().unwrap_or_default();
            self.input_overlay = drive.overlay;
            self.input_readonly = drive.readonly;
            self.sync_disk_state();
            self.focused = StorageFocus::InputPath;
            self.error_message = None;
        }
    }

    pub fn sync_disk_state(&mut self) {
        let p = Path::new(self.input_path.trim());
        if p.exists() && p.is_file() {
            let meta_len = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let size_gib = meta_len.div_ceil(1024 * 1024 * 1024).max(1);
            self.existing_disk_size_gib = Some(size_gib);
            self.input_size_gib = size_gib.to_string();
        } else {
            self.existing_disk_size_gib = None;
        }
    }

    pub fn select_next_drive(&mut self) {
        if !self.drives.is_empty() {
            self.selected_drive_index = (self.selected_drive_index + 1) % self.drives.len();
        }
    }

    pub fn select_prev_drive(&mut self) {
        if !self.drives.is_empty() {
            if self.selected_drive_index == 0 {
                self.selected_drive_index = self.drives.len() - 1;
            } else {
                self.selected_drive_index -= 1;
            }
        }
    }

    pub fn delete_selected(&mut self) {
        if !self.drives.is_empty() && self.selected_drive_index < self.drives.len() {
            if self.editing_drive_index == Some(self.selected_drive_index) {
                self.editing_drive_index = None;
            }
            self.drives.remove(self.selected_drive_index);
            if self.selected_drive_index >= self.drives.len() && !self.drives.is_empty() {
                self.selected_drive_index = self.drives.len() - 1;
            }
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

    pub fn add_or_update_drive(&mut self) -> bool {
        let trimmed_path = self.input_path.trim();
        if trimmed_path.is_empty() {
            self.error_message = Some("Drive path cannot be empty".to_string());
            return false;
        }

        let serial_opt = if self.input_serial.trim().is_empty() {
            None
        } else {
            Some(self.input_serial.trim().to_string())
        };

        let drive = DriveConfig {
            path: PathBuf::from(trimmed_path),
            media: self.input_media.clone(),
            bus: self.input_bus.clone(),
            serial: serial_opt,
            overlay: self.input_overlay,
            readonly: self.input_readonly,
        };

        if let Some(idx) = self.editing_drive_index {
            if idx < self.drives.len() {
                self.drives[idx] = drive;
                self.selected_drive_index = idx;
            } else {
                self.drives.push(drive);
                self.selected_drive_index = self.drives.len() - 1;
            }
        } else {
            self.drives.push(drive);
            self.selected_drive_index = self.drives.len() - 1;
        }

        self.editing_drive_index = None;
        self.error_message = None;

        // Reset inputs for next drive
        self.input_path.clear();
        self.input_serial.clear();
        self.input_size_gib = "20".to_string();
        self.existing_disk_size_gib = None;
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
                    media: DriveMedia::Disk,
                    bus: DriveBus::Virtio,
                    serial: Some("SER1".to_string()),
                    overlay: true,
                    readonly: false,
                },
                DriveConfig {
                    path: PathBuf::from("/tmp/disk2.qcow2"),
                    media: DriveMedia::Disk,
                    bus: DriveBus::Scsi,
                    serial: None,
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

        // Edit bus to Sata and add serial
        modal.input_bus = DriveBus::Sata;
        modal.input_serial = "SER-MULTIPATH".to_string();
        assert!(modal.add_or_update_drive());

        // Verify updated in place
        assert_eq!(modal.drives.len(), 2);
        assert_eq!(modal.drives[1].bus, DriveBus::Sata);
        assert_eq!(modal.drives[1].serial.as_deref(), Some("SER-MULTIPATH"));
        assert_eq!(modal.editing_drive_index, None);
    }
}
