use crate::errors::PathsError;
use directories::BaseDirs;
use std::fs;
use std::path::PathBuf;

pub struct AppPaths {
    pub config_dir: PathBuf,
    pub runtime_dir: PathBuf,
    /// Persistent per-VM state that must survive reboots (UEFI NVRAM, TPM).
    pub state_dir: PathBuf,
    pub disks_dir: PathBuf,
}

impl AppPaths {
    pub fn new() -> Result<Self, PathsError> {
        let base_dirs = BaseDirs::new().ok_or(PathsError::BaseDirsUnavailable)?;
        let home_dir = base_dirs.home_dir();

        // Config directory: ~/.config/barelab/machines
        let config_dir = base_dirs.config_dir().join("barelab").join("machines");

        // Runtime/state directory: ~/.local/share/barelab/run
        let runtime_dir = home_dir
            .join(".local")
            .join("share")
            .join("barelab")
            .join("run");

        // Persistent VM state: ~/.local/share/barelab/state
        let state_dir = home_dir
            .join(".local")
            .join("share")
            .join("barelab")
            .join("state");

        // Disks directory: ~/.local/share/barelab/disks
        let disks_dir = home_dir
            .join(".local")
            .join("share")
            .join("barelab")
            .join("disks");

        Ok(Self {
            config_dir,
            runtime_dir,
            state_dir,
            disks_dir,
        })
    }

    pub fn ensure_dirs(&self) -> Result<(), PathsError> {
        fs::create_dir_all(&self.config_dir).map_err(|source| PathsError::DirectoryCreation {
            path: self.config_dir.clone(),
            source,
        })?;
        fs::create_dir_all(&self.runtime_dir).map_err(|source| PathsError::DirectoryCreation {
            path: self.runtime_dir.clone(),
            source,
        })?;
        fs::create_dir_all(&self.state_dir).map_err(|source| PathsError::DirectoryCreation {
            path: self.state_dir.clone(),
            source,
        })?;
        fs::create_dir_all(&self.disks_dir).map_err(|source| PathsError::DirectoryCreation {
            path: self.disks_dir.clone(),
            source,
        })?;
        Ok(())
    }

    pub fn qmp_socket_path(&self, vm_name: &str) -> PathBuf {
        self.runtime_dir.join(format!("{}.qmp.sock", vm_name))
    }

    pub fn serial_socket_path(&self, vm_name: &str) -> PathBuf {
        self.runtime_dir.join(format!("{}.serial.sock", vm_name))
    }

    pub fn vars_path(&self, vm_name: &str) -> PathBuf {
        self.state_dir.join(format!("{}.vars.fd", vm_name))
    }

    pub fn pid_file_path(&self, vm_name: &str) -> PathBuf {
        self.runtime_dir.join(format!("{}.pid", vm_name))
    }

    pub fn tpm_socket_path(&self, vm_name: &str) -> PathBuf {
        self.runtime_dir.join(format!("{}.tpm.sock", vm_name))
    }

    pub fn tpm_dir(&self, vm_name: &str) -> PathBuf {
        self.state_dir.join(format!("{}-tpm", vm_name))
    }

    /// Move NVRAM/TPM state from the old location (runtime dir) to `state_dir`.
    /// Idempotent and best effort; run once at startup.
    pub fn migrate_legacy_state(&self) {
        let Ok(entries) = fs::read_dir(&self.runtime_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".vars.fd") || name.ends_with("-tpm") {
                let to = self.state_dir.join(&name);
                if !to.exists() {
                    if let Err(e) = fs::rename(entry.path(), &to) {
                        tracing::warn!(file = %name, error = %e, "Failed to migrate VM state");
                    }
                }
            }
        }
    }
}
