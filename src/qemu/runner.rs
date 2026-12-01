use crate::config::MachineConfig;
use crate::errors::QemuError;
use crate::paths::AppPaths;
use crate::qemu::builder::build_qemu_command;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::sleep;

pub struct QemuRunner {
    /// VM name; all runtime paths below derive from it.
    pub name: String,
    pub qmp_socket: PathBuf,
    pub serial_socket: PathBuf,
    pub vars_path: PathBuf,
    pub pid_file: PathBuf,
    pub tpm_socket: PathBuf,
    pub tpm_dir: PathBuf,
    pub child: Option<Child>,
    pub swtpm_child: Option<Child>,
    pub last_error: Arc<Mutex<Option<String>>>,
    pub last_command: Arc<Mutex<Option<String>>>,
}

impl QemuRunner {
    pub fn new(name: &str, paths: &AppPaths) -> Self {
        Self {
            name: name.to_string(),
            qmp_socket: paths.qmp_socket_path(name),
            serial_socket: paths.serial_socket_path(name),
            vars_path: paths.vars_path(name),
            pid_file: paths.pid_file_path(name),
            tpm_socket: paths.tpm_socket_path(name),
            tpm_dir: paths.tpm_dir(name),
            child: None,
            swtpm_child: None,
            last_error: Arc::new(Mutex::new(None)),
            last_command: Arc::new(Mutex::new(None)),
        }
    }

    pub fn command_preview(&self, config: &MachineConfig) -> String {
        let lock = self.last_command.lock().unwrap();
        if let Some(cmd) = &*lock {
            cmd.clone()
        } else {
            let cmd_spec = build_qemu_command(
                config,
                &self.qmp_socket,
                &self.serial_socket,
                &self.vars_path,
                &self.pid_file,
                &self.tpm_socket,
            );
            format!("{} {}", cmd_spec.program, cmd_spec.args.join(" "))
        }
    }

    pub fn read_pid(&self) -> Option<u32> {
        if self.pid_file.exists() {
            if let Ok(content) = fs::read_to_string(&self.pid_file) {
                if let Ok(pid) = content.trim().parse::<u32>() {
                    if Path::new(&format!("/proc/{}", pid)).exists() {
                        return Some(pid);
                    }
                }
            }
        }
        None
    }

    pub fn is_running(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) => {
                    let err = self.last_error.lock().unwrap().clone();
                    tracing::info!(
                        vm = %self.name,
                        ?status,
                        last_error = ?err,
                        "QEMU process exited"
                    );
                    self.child = None;
                    // Preview should reflect the config again, not the last launch.
                    *self.last_command.lock().unwrap() = None;
                    let _ = fs::remove_file(&self.pid_file);
                    false
                }
                Err(e) => {
                    tracing::warn!(vm = %self.name, error = %e, "Failed to wait on QEMU child");
                    self.child = None;
                    false
                }
            }
        } else if self.read_pid().is_some() {
            true
        } else {
            // Clean up stale sockets/pid files if process is dead
            if self.pid_file.exists() {
                let _ = fs::remove_file(&self.pid_file);
                let _ = fs::remove_file(&self.qmp_socket);
                let _ = fs::remove_file(&self.serial_socket);
            }
            false
        }
    }

    pub async fn start(&mut self, config: &MachineConfig) -> Result<(), QemuError> {
        if self.is_running() {
            tracing::info!(
                vm = %self.name,
                "VM is already running. Attaching to existing instance."
            );
            return Ok(());
        }

        *self.last_error.lock().unwrap() = None;

        // Clean up any stale sockets and pid file
        let _ = fs::remove_file(&self.qmp_socket);
        let _ = fs::remove_file(&self.serial_socket);
        let _ = fs::remove_file(&self.pid_file);

        if config.tpm_enabled {
            let _ = fs::create_dir_all(&self.tpm_dir);
            let _ = fs::remove_file(&self.tpm_socket);
            let mut swtpm_cmd = Command::new("swtpm");
            swtpm_cmd.args([
                "socket",
                "--tpmstate",
                &format!("dir={}", self.tpm_dir.display()),
                "--ctrl",
                &format!("type=unixio,path={}", self.tpm_socket.display()),
                "--tpm2",
            ]);
            swtpm_cmd.stdin(Stdio::null());
            swtpm_cmd.stdout(Stdio::null());
            swtpm_cmd.stderr(Stdio::null());
            if let Ok(child) = swtpm_cmd.spawn() {
                self.swtpm_child = Some(child);
                sleep(Duration::from_millis(80)).await;
            }
        }

        if config.firmware != crate::config::Firmware::Bios
            && crate::qemu::builder::find_uefi_firmware(
                config.firmware == crate::config::Firmware::UefiSecureBoot,
            )
            .is_none()
            && crate::qemu::builder::find_single_uefi_rom().is_none()
        {
            let err_msg = format!(
                "UEFI firmware (OVMF) was not found on host.\nPlease install 'qemu-ovmf-x86_64' (openSUSE: sudo zypper in qemu-ovmf-x86_64) or 'ovmf' (Ubuntu/Debian: sudo apt install ovmf), or switch VM '{}' to BIOS in Edit mode ('e').",
                self.name
            );
            tracing::error!(vm = %self.name, "{}", err_msg);
            *self.last_error.lock().unwrap() = Some(err_msg.clone());
            return Err(QemuError::SpawnFailed {
                program: "qemu-system-x86_64".to_string(),
                source: std::io::Error::new(std::io::ErrorKind::NotFound, err_msg),
            });
        }

        let cmd_spec = build_qemu_command(
            config,
            &self.qmp_socket,
            &self.serial_socket,
            &self.vars_path,
            &self.pid_file,
            &self.tpm_socket,
        );
        let full_cmd = format!("{} {}", cmd_spec.program, cmd_spec.args.join(" "));
        *self.last_command.lock().unwrap() = Some(full_cmd.clone());

        tracing::info!(
            vm = %self.name,
            "Launching QEMU for VM '{}': {}",
            self.name,
            full_cmd
        );

        let mut cmd = Command::new(&cmd_spec.program);
        cmd.args(&cmd_spec.args);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|source| QemuError::SpawnFailed {
            program: cmd_spec.program.clone(),
            source,
        })?;

        let mut stderr = child.stderr.take();

        // Brief delay to detect immediate crashes
        sleep(Duration::from_millis(150)).await;

        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err_msg = String::new();
                if let Some(err_pipe) = &mut stderr {
                    let _ = err_pipe.read_to_string(&mut err_msg).await;
                }
                let trimmed_err = err_msg.trim().to_string();
                tracing::error!(
                    vm = %self.name,
                    "QEMU failed for VM '{}' (exit status: {}):\nError: {}\nCommand: {}",
                    self.name,
                    status,
                    trimmed_err,
                    full_cmd
                );
                *self.last_error.lock().unwrap() = Some(trimmed_err.clone());
                let _ = fs::remove_file(&self.pid_file);
                Err(QemuError::StartupFailed {
                    status,
                    stderr: trimmed_err,
                })
            }
            Ok(None) => {
                // Background reader for any subsequent stderr outputs
                let last_err_clone = Arc::clone(&self.last_error);
                let vm_name = self.name.clone();
                if let Some(err_pipe) = stderr {
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(err_pipe).lines();
                        while let Ok(Some(line)) = lines.next_line().await {
                            tracing::warn!(vm = %vm_name, "qemu: {}", line);
                            *last_err_clone.lock().unwrap() = Some(line);
                        }
                    });
                }
                self.child = Some(child);
                Ok(())
            }
            Err(e) => {
                tracing::error!(vm = %self.name, error = %e, "Failed checking initial child status");
                self.child = Some(child);
                Ok(())
            }
        }
    }

    pub async fn force_kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            tracing::info!(vm = %self.name, "Force-killing owned child QEMU process");
            let _ = child.kill().await;
            let _ = child.wait().await;
        } else if let Some(pid) = self.read_pid() {
            tracing::info!(vm = %self.name, pid, "Killing externally running QEMU process");
            let _ = std::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .status();
        }
        if let Some(mut swtpm) = self.swtpm_child.take() {
            let _ = swtpm.kill().await;
        }
        *self.last_command.lock().unwrap() = None;
        let _ = fs::remove_file(&self.tpm_socket);
        let _ = fs::remove_file(&self.pid_file);
        let _ = fs::remove_file(&self.qmp_socket);
        let _ = fs::remove_file(&self.serial_socket);
    }

    pub fn launch_spice_client(&self, config: &MachineConfig) -> Result<(), QemuError> {
        let spice = match &config.spice {
            Some(s) if s.enabled => s,
            _ => return Err(QemuError::SpiceNotEnabled),
        };

        let url = format!("spice://127.0.0.1:{}", spice.port);
        tracing::info!(vm = %self.name, %url, "Attempting to launch SPICE client");

        let candidates = [
            ("remote-viewer", vec![url.clone()]),
            (
                "spicy",
                vec![
                    "-h".to_string(),
                    "127.0.0.1".to_string(),
                    "-p".to_string(),
                    spice.port.to_string(),
                ],
            ),
        ];

        for (cmd, args) in &candidates {
            match std::process::Command::new(cmd)
                .args(args)
                .env("SPICE_NOGRAB", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_) => {
                    tracing::info!(
                        vm = %self.name,
                        viewer = cmd,
                        "Launched SPICE viewer"
                    );
                    return Ok(());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    tracing::debug!(viewer = cmd, "Viewer binary not found in PATH");
                }
                Err(e) => {
                    return Err(QemuError::SpiceLaunchFailed { url, source: e });
                }
            }
        }

        Err(QemuError::NoSpiceClientFound { url })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_preview_follows_passed_config() {
        let paths = AppPaths {
            config_dir: "/tmp/cfg".into(),
            runtime_dir: "/tmp/run".into(),
            disks_dir: "/tmp/disks".into(),
        };
        let runner = QemuRunner::new("vm", &paths);
        let mut cfg: MachineConfig = serde_json::from_str(r#"{"name":"vm"}"#).unwrap();
        assert!(runner.command_preview(&cfg).contains("-m 2048M"));
        cfg.memory_mib = 4096;
        assert!(runner.command_preview(&cfg).contains("-m 4096M"));
    }
}
