use crate::config::Firmware;
use crate::config::MachineConfig;
use crate::errors::QemuError;
use crate::paths::AppPaths;
use crate::qemu::builder::build_qemu_command;
use crate::qemu::firmware::{find_uefi_firmware, UefiFirmware};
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
    /// Failure reason shown as `FAILED (...)`. While QEMU runs, the stderr reader keeps
    /// the latest stderr line here; it only counts as an error if QEMU then exits
    /// unsuccessfully (a clean exit clears it).
    pub last_error: Arc<Mutex<Option<String>>>,
    pub last_command: Arc<Mutex<Option<String>>>,
}

fn firmware_for(config: &MachineConfig) -> Option<&'static UefiFirmware> {
    match config.firmware {
        Firmware::Bios => None,
        Firmware::Uefi => find_uefi_firmware(false),
        Firmware::UefiSecureBoot => find_uefi_firmware(true),
    }
}

/// True if a NUL-separated `/proc/<pid>/cmdline` contains `-pidfile <pid_file>`.
fn cmdline_matches(cmdline: &[u8], pid_file: &Path) -> bool {
    let want = pid_file.as_os_str().as_encoded_bytes();
    let mut args = cmdline.split(|&b| b == 0);
    while let Some(arg) = args.next() {
        if arg == b"-pidfile" {
            return args.next() == Some(want);
        }
    }
    false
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
                firmware_for(config),
            );
            format!("{} {}", cmd_spec.program, cmd_spec.args.join(" "))
        }
    }

    /// PID of our QEMU from the pidfile, but only if that process is alive *and*
    /// its command line names this VM's pidfile (guards against PID reuse).
    pub fn read_pid(&self) -> Option<u32> {
        let pid: u32 = fs::read_to_string(&self.pid_file)
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let cmdline = fs::read(format!("/proc/{}/cmdline", pid)).ok()?;
        cmdline_matches(&cmdline, &self.pid_file).then_some(pid)
    }

    pub fn is_running(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) => {
                    let mut last_error = self.last_error.lock().unwrap();
                    tracing::info!(
                        vm = %self.name,
                        ?status,
                        last_stderr = ?*last_error,
                        "QEMU process exited"
                    );
                    if status.success() {
                        // Clean shutdown: earlier stderr lines were just warnings.
                        *last_error = None;
                    } else if last_error.is_none() {
                        *last_error = Some(format!("QEMU exited with {}", status));
                    }
                    drop(last_error);
                    self.child = None;
                    self.cleanup_swtpm_if_dead_qemu();
                    // Preview should reflect the config again, not the last launch.
                    *self.last_command.lock().unwrap() = None;
                    let _ = fs::remove_file(&self.pid_file);
                    false
                }
                Err(e) => {
                    tracing::warn!(vm = %self.name, error = %e, "Failed to wait on QEMU child");
                    self.child = None;
                    self.cleanup_swtpm_if_dead_qemu();
                    false
                }
            }
        } else {
            match fs::read_to_string(&self.pid_file) {
                Ok(content) => {
                    let pid_matches = content.trim().parse::<u32>().ok().and_then(|pid| {
                        let cmdline = fs::read(format!("/proc/{}/cmdline", pid)).ok()?;
                        cmdline_matches(&cmdline, &self.pid_file).then_some(pid)
                    });
                    if pid_matches.is_some() {
                        true
                    } else {
                        // Stale pid file or dead process: clean up once
                        self.cleanup_runtime_artifacts();
                        self.cleanup_swtpm_if_dead_qemu();
                        false
                    }
                }
                Err(_) => {
                    self.cleanup_swtpm_if_dead_qemu();
                    false
                }
            }
        }
    }

    fn cleanup_swtpm_if_dead_qemu(&mut self) {
        if let Some(mut swtpm) = self.swtpm_child.take() {
            if swtpm.try_wait().ok().flatten().is_none() {
                let _ = swtpm.start_kill();
            }
        }
        let _ = fs::remove_file(&self.tpm_socket);
    }

    /// Removes pid file, QMP socket, and serial socket.
    pub fn cleanup_runtime_artifacts(&self) {
        let _ = fs::remove_file(&self.pid_file);
        let _ = fs::remove_file(&self.qmp_socket);
        let _ = fs::remove_file(&self.serial_socket);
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
        self.cleanup_runtime_artifacts();

        let uefi = match self.prepare_uefi(config) {
            Ok(fw) => fw,
            Err(msg) => {
                tracing::error!(vm = %self.name, "{}", msg);
                *self.last_error.lock().unwrap() = Some(msg.clone());
                return Err(QemuError::SpawnFailed {
                    program: "qemu-system-x86_64".to_string(),
                    source: std::io::Error::new(std::io::ErrorKind::NotFound, msg),
                });
            }
        };

        if config.tpm_enabled {
            if let Err(e) = self.start_swtpm().await {
                *self.last_error.lock().unwrap() = Some(e.to_string());
                return Err(e);
            }
        }

        let cmd_spec = build_qemu_command(
            config,
            &self.qmp_socket,
            &self.serial_socket,
            &self.vars_path,
            &self.pid_file,
            &self.tpm_socket,
            uefi,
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

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(source) => {
                self.kill_swtpm().await;
                return Err(QemuError::SpawnFailed {
                    program: cmd_spec.program.clone(),
                    source,
                });
            }
        };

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
                self.kill_swtpm().await;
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

    /// Resolve UEFI firmware and make sure this VM has its NVRAM file
    /// (copied from the firmware's template on first boot).
    fn prepare_uefi(
        &self,
        config: &MachineConfig,
    ) -> Result<Option<&'static UefiFirmware>, String> {
        if config.firmware == Firmware::Bios {
            return Ok(None);
        }
        let fw = firmware_for(config).ok_or_else(|| {
            format!(
                "UEFI firmware (OVMF) was not found on host.\nPlease install 'qemu-ovmf-x86_64' (openSUSE: sudo zypper in qemu-ovmf-x86_64) or 'ovmf' (Ubuntu/Debian: sudo apt install ovmf), or switch VM '{}' to BIOS in Edit mode ('e').",
                self.name
            )
        })?;
        let tag_path = self.vars_path.with_extension("source");
        let template_len = fs::metadata(&fw.vars_template).map(|m| m.len()).ok();
        let current_len = fs::metadata(&self.vars_path).map(|m| m.len()).ok();
        let tag_matches = fs::read_to_string(&tag_path)
            .map(|s| s.trim() == fw.vars_template.to_string_lossy())
            .unwrap_or(false);
        let size_matches = template_len.is_some() && template_len == current_len;
        let needs_recreate = !self.vars_path.exists() || !size_matches || !tag_matches;

        if needs_recreate {
            if let Some(parent) = self.vars_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Cannot create {}: {}", parent.display(), e))?;
            }
            fs::copy(&fw.vars_template, &self.vars_path).map_err(|e| {
                format!(
                    "Cannot create UEFI NVRAM {} from {}: {}",
                    self.vars_path.display(),
                    fw.vars_template.display(),
                    e
                )
            })?;
            let _ = fs::write(&tag_path, fw.vars_template.to_string_lossy().as_bytes());
        }
        Ok(Some(fw))
    }

    /// Start swtpm and wait until its control socket exists. With `terminate`
    /// swtpm exits by itself once QEMU drops the control connection, so it never
    /// outlives the VM even if this app is not running.
    async fn start_swtpm(&mut self) -> Result<(), QemuError> {
        self.kill_swtpm().await; // leftover from a previous start
        let _ = fs::create_dir_all(&self.tpm_dir);
        let _ = fs::remove_file(&self.tpm_socket);
        let spawn_err = |source| QemuError::SpawnFailed {
            program: "swtpm".to_string(),
            source,
        };
        let mut child = Command::new("swtpm")
            .args([
                "socket",
                "--tpmstate",
                &format!("dir={}", self.tpm_dir.display()),
                "--ctrl",
                &format!("type=unixio,path={},terminate", self.tpm_socket.display()),
                "--tpm2",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(false)
            .spawn()
            .map_err(spawn_err)?;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while !self.tpm_socket.exists() {
            let exited = matches!(child.try_wait(), Ok(Some(_)));
            if exited || tokio::time::Instant::now() >= deadline {
                let _ = child.kill().await;
                return Err(spawn_err(std::io::Error::other(if exited {
                    "swtpm exited before creating its socket"
                } else {
                    "timed out waiting for swtpm socket"
                })));
            }
            sleep(Duration::from_millis(20)).await;
        }
        self.swtpm_child = Some(child);
        Ok(())
    }

    async fn kill_swtpm(&mut self) {
        if let Some(mut swtpm) = self.swtpm_child.take() {
            let _ = swtpm.kill().await;
        }
        let _ = fs::remove_file(&self.tpm_socket);
    }

    pub async fn force_kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            tracing::info!(vm = %self.name, "Force-killing owned child QEMU process");
            let _ = child.kill().await;
            let _ = child.wait().await;
        } else if let Some(pid) = self.read_pid() {
            // read_pid verified via cmdline that this pid really is our QEMU.
            tracing::info!(vm = %self.name, pid, "Killing externally running QEMU process");
            // SAFETY: plain syscall, no memory involved.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
            let proc_dir = PathBuf::from(format!("/proc/{}", pid));
            for _ in 0..50 {
                if !proc_dir.exists() {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        }
        self.kill_swtpm().await;
        *self.last_command.lock().unwrap() = None;
        *self.last_error.lock().unwrap() = None;
        self.cleanup_runtime_artifacts();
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
    fn test_cmdline_matches() {
        let ours = Path::new("/run/my vm.pid");
        let cmd = b"qemu-system-x86_64\0-name\0vm\0-pidfile\0/run/my vm.pid\0-m\x002048M\0";
        assert!(cmdline_matches(cmd, ours));
        assert!(!cmdline_matches(cmd, Path::new("/run/other.pid")));
        assert!(!cmdline_matches(b"bash\0-l\0", ours));
        assert!(!cmdline_matches(b"qemu\0-pidfile\0", ours));
        assert!(!cmdline_matches(b"", ours));
    }

    #[test]
    fn test_command_preview_follows_passed_config() {
        let paths = AppPaths {
            config_dir: "/tmp/cfg".into(),
            runtime_dir: "/tmp/run".into(),
            state_dir: "/tmp/state".into(),
            disks_dir: "/tmp/disks".into(),
        };
        let runner = QemuRunner::new("vm", &paths);
        let mut cfg: MachineConfig = serde_json::from_str(r#"{"name":"vm"}"#).unwrap();
        assert!(runner.command_preview(&cfg).contains("-m 2048M"));
        cfg.memory_mib = 4096;
        assert!(runner.command_preview(&cfg).contains("-m 4096M"));
    }
}
