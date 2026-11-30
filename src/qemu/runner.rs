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
    pub config: MachineConfig,
    pub qmp_socket: PathBuf,
    pub serial_socket: PathBuf,
    pub vars_path: PathBuf,
    pub pid_file: PathBuf,
    pub child: Option<Child>,
    pub last_error: Arc<Mutex<Option<String>>>,
    pub last_command: Arc<Mutex<Option<String>>>,
}

impl QemuRunner {
    pub fn new(config: MachineConfig, paths: &AppPaths) -> Self {
        let qmp_socket = paths.qmp_socket_path(&config.name);
        let serial_socket = paths.serial_socket_path(&config.name);
        let vars_path = paths.vars_path(&config.name);
        let pid_file = paths.pid_file_path(&config.name);
        Self {
            config,
            qmp_socket,
            serial_socket,
            vars_path,
            pid_file,
            child: None,
            last_error: Arc::new(Mutex::new(None)),
            last_command: Arc::new(Mutex::new(None)),
        }
    }

    pub fn command_preview(&self) -> String {
        let lock = self.last_command.lock().unwrap();
        if let Some(cmd) = &*lock {
            cmd.clone()
        } else {
            let cmd_spec = build_qemu_command(
                &self.config,
                &self.qmp_socket,
                &self.serial_socket,
                &self.vars_path,
                &self.pid_file,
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
                        vm = %self.config.name,
                        ?status,
                        last_error = ?err,
                        "QEMU process exited"
                    );
                    self.child = None;
                    let _ = fs::remove_file(&self.pid_file);
                    false
                }
                Err(e) => {
                    tracing::warn!(vm = %self.config.name, error = %e, "Failed to wait on QEMU child");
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

    pub async fn start(&mut self) -> Result<(), QemuError> {
        if self.is_running() {
            tracing::info!(
                vm = %self.config.name,
                "VM is already running. Attaching to existing instance."
            );
            return Ok(());
        }

        *self.last_error.lock().unwrap() = None;

        // Clean up any stale sockets and pid file
        let _ = fs::remove_file(&self.qmp_socket);
        let _ = fs::remove_file(&self.serial_socket);
        let _ = fs::remove_file(&self.pid_file);

        let cmd_spec = build_qemu_command(
            &self.config,
            &self.qmp_socket,
            &self.serial_socket,
            &self.vars_path,
            &self.pid_file,
        );
        let full_cmd = format!("{} {}", cmd_spec.program, cmd_spec.args.join(" "));
        *self.last_command.lock().unwrap() = Some(full_cmd.clone());

        tracing::info!(
            vm = %self.config.name,
            "Launching QEMU for VM '{}': {}",
            self.config.name,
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
                    vm = %self.config.name,
                    "QEMU failed for VM '{}' (exit status: {}):\nError: {}\nCommand: {}",
                    self.config.name,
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
                let vm_name = self.config.name.clone();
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
                tracing::error!(vm = %self.config.name, error = %e, "Failed checking initial child status");
                self.child = Some(child);
                Ok(())
            }
        }
    }

    pub async fn force_kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            tracing::info!(vm = %self.config.name, "Force-killing owned child QEMU process");
            let _ = child.kill().await;
            let _ = child.wait().await;
        } else if let Some(pid) = self.read_pid() {
            tracing::info!(vm = %self.config.name, pid, "Killing externally running QEMU process");
            let _ = std::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .status();
        }
        let _ = fs::remove_file(&self.pid_file);
        let _ = fs::remove_file(&self.qmp_socket);
        let _ = fs::remove_file(&self.serial_socket);
    }

    pub fn launch_spice_client(&self) -> Result<(), QemuError> {
        let spice = match &self.config.spice {
            Some(s) if s.enabled => s,
            _ => return Err(QemuError::SpiceNotEnabled),
        };

        let url = format!("spice://127.0.0.1:{}", spice.port);
        tracing::info!(vm = %self.config.name, %url, "Attempting to launch SPICE client");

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
                        vm = %self.config.name,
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
