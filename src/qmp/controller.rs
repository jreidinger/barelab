//! One background task per running VM that owns its QMP connection.
//!
//! The UI thread never awaits QMP: it sends `VmCmd`s through a channel, reads the
//! current `QmpState` from a `watch` channel, and receives command results as
//! `CmdOutcome`s. Connection retries, timeouts and event handling live here.

use crate::qmp::client::QmpClient;
use crate::qmp::protocol::{QmpCommand, QmpEvent};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{sleep, Instant};

const CONNECT_BACKOFF_START: Duration = Duration::from_millis(100);
const CONNECT_BACKOFF_MAX: Duration = Duration::from_secs(1);
/// After this long without a connection the state becomes `Lost` (retries continue).
const CONNECT_GRACE: Duration = Duration::from_secs(10);
const LOST_RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    Running,
    Paused,
    Other(String),
}

impl RunState {
    pub fn from_status(status: &str) -> Self {
        match status {
            "running" => RunState::Running,
            "paused" => RunState::Paused,
            other => RunState::Other(other.to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            RunState::Running => "RUNNING".to_string(),
            RunState::Paused => "PAUSED".to_string(),
            RunState::Other(s) => s.to_uppercase(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QmpState {
    /// Not connected yet (QEMU still starting) or reconnecting.
    Connecting,
    Connected(RunState),
    /// Connection dropped (typically QEMU exiting after a shutdown); carries the last
    /// known run state so the UI doesn't flicker back to "starting" while retrying.
    Disconnected(RunState),
    /// Could not reach QMP for a while; still retrying in the background.
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmCmd {
    Powerdown,
    Stop,
    Cont,
    SetLink { name: String, up: bool },
}

#[derive(Debug)]
pub struct CmdOutcome {
    pub vm: String,
    pub cmd: VmCmd,
    pub result: Result<(), String>,
}

pub struct VmController {
    cmd_tx: mpsc::Sender<VmCmd>,
    state_rx: watch::Receiver<QmpState>,
    task: JoinHandle<()>,
}

impl Drop for VmController {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl VmController {
    pub fn spawn(vm: String, socket: PathBuf, outcomes: mpsc::UnboundedSender<CmdOutcome>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(16);
        let (state_tx, state_rx) = watch::channel(QmpState::Connecting);
        let task = tokio::spawn(run(vm, socket, cmd_rx, state_tx, outcomes));
        Self {
            cmd_tx,
            state_rx,
            task,
        }
    }

    pub fn state(&self) -> QmpState {
        self.state_rx.borrow().clone()
    }

    pub fn is_connected(&self) -> bool {
        matches!(*self.state_rx.borrow(), QmpState::Connected(_))
    }

    #[cfg(test)]
    pub fn mock_connected() -> Self {
        let (cmd_tx, _cmd_rx) = mpsc::channel(16);
        let (_state_tx, state_rx) = watch::channel(QmpState::Connected(RunState::Running));
        let task = tokio::spawn(async {});
        Self {
            cmd_tx,
            state_rx,
            task,
        }
    }

    /// Queue a command; the result arrives later as a `CmdOutcome`.
    /// Returns false if the queue is full or the task is gone.
    pub fn send(&self, cmd: VmCmd) -> bool {
        self.cmd_tx.try_send(cmd).is_ok()
    }
}

/// Apply an asynchronous event to the tracked run state.
pub fn apply_event(state: &RunState, ev: &QmpEvent) -> RunState {
    match ev.name.as_str() {
        "STOP" => RunState::Paused,
        "RESUME" => RunState::Running,
        "SHUTDOWN" => RunState::Other("shutting down".to_string()),
        "WATCHDOG" => {
            tracing::warn!("Hardware watchdog expired: {:?}", ev.data);
            state.clone()
        }
        _ => state.clone(),
    }
}

fn to_qmp(cmd: &VmCmd) -> QmpCommand {
    match cmd {
        VmCmd::Powerdown => QmpCommand::system_powerdown(),
        VmCmd::Stop => QmpCommand::stop(),
        VmCmd::Cont => QmpCommand::cont(),
        VmCmd::SetLink { name, up } => QmpCommand::set_link(name, *up),
    }
}

/// Wait `dur`, answering any commands that arrive meanwhile with a "not connected" error.
async fn idle(
    dur: Duration,
    vm: &str,
    cmd_rx: &mut mpsc::Receiver<VmCmd>,
    outcomes: &mpsc::UnboundedSender<CmdOutcome>,
) -> bool {
    let deadline = sleep(dur);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return true,
            cmd = cmd_rx.recv() => match cmd {
                None => return false,
                Some(cmd) => {
                    let _ = outcomes.send(CmdOutcome {
                        vm: vm.to_string(),
                        cmd,
                        result: Err("QMP is not connected".to_string()),
                    });
                }
            }
        }
    }
}

async fn run(
    vm: String,
    socket: PathBuf,
    mut cmd_rx: mpsc::Receiver<VmCmd>,
    state_tx: watch::Sender<QmpState>,
    outcomes: mpsc::UnboundedSender<CmdOutcome>,
) {
    let mut backoff = CONNECT_BACKOFF_START;
    let mut since = Instant::now();
    // Last run state seen on a previous connection, if any.
    let mut last_known: Option<RunState> = None;
    loop {
        let mut client = match QmpClient::connect(&socket).await {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!(vm = %vm, error = %e, "QMP connect failed");
                let lost = since.elapsed() >= CONNECT_GRACE;
                state_tx.send_replace(match (&last_known, lost) {
                    (_, true) => QmpState::Lost,
                    (Some(run), false) => QmpState::Disconnected(run.clone()),
                    (None, false) => QmpState::Connecting,
                });
                let wait = if lost { LOST_RETRY } else { backoff };
                backoff = (backoff * 2).min(CONNECT_BACKOFF_MAX);
                if !idle(wait, &vm, &mut cmd_rx, &outcomes).await {
                    return;
                }
                continue;
            }
        };

        let mut run_state = match client.query_status().await {
            Ok(st) => RunState::from_status(&st.status),
            Err(e) => {
                tracing::warn!(vm = %vm, error = %e, "QMP query-status failed; reconnecting");
                if !idle(backoff, &vm, &mut cmd_rx, &outcomes).await {
                    return;
                }
                continue;
            }
        };
        state_tx.send_replace(QmpState::Connected(run_state.clone()));
        backoff = CONNECT_BACKOFF_START;

        // Connected: serve commands and track events until the connection breaks.
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { return };
                    let res = client.execute(&to_qmp(&cmd)).await;
                    for ev in client.take_events() {
                        run_state = apply_event(&run_state, &ev);
                    }
                    let broken = matches!(
                        res,
                        Err(crate::errors::QmpError::Timeout { .. })
                            | Err(crate::errors::QmpError::StreamClosed(_))
                    );
                    let _ = outcomes.send(CmdOutcome {
                        vm: vm.clone(),
                        cmd,
                        result: res.map(|_| ()).map_err(|e| e.to_string()),
                    });
                    if broken {
                        break;
                    }
                    state_tx.send_replace(QmpState::Connected(run_state.clone()));
                }
                ev = client.next_event() => match ev {
                    Ok(ev) => {
                        run_state = apply_event(&run_state, &ev);
                        state_tx.send_replace(QmpState::Connected(run_state.clone()));
                    }
                    Err(e) => {
                        tracing::debug!(vm = %vm, error = %e, "QMP connection closed");
                        break;
                    }
                },
            }
        }

        // Connection dropped (QEMU exited or hung). Retry from scratch.
        state_tx.send_replace(QmpState::Disconnected(run_state.clone()));
        last_known = Some(run_state);
        since = Instant::now();
        if !idle(backoff, &vm, &mut cmd_rx, &outcomes).await {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixListener;

    fn ev(name: &str) -> QmpEvent {
        QmpEvent {
            name: name.to_string(),
            data: None,
        }
    }

    #[test]
    fn test_apply_event() {
        let r = RunState::Running;
        assert_eq!(apply_event(&r, &ev("STOP")), RunState::Paused);
        assert_eq!(
            apply_event(&RunState::Paused, &ev("RESUME")),
            RunState::Running
        );
        assert_eq!(apply_event(&r, &ev("RESET")), RunState::Running);
        assert_eq!(apply_event(&r, &ev("SHUTDOWN")).label(), "SHUTTING DOWN");
        assert_eq!(RunState::from_status("prelaunch").label(), "PRELAUNCH");
    }

    #[derive(Clone, Copy)]
    enum Mode {
        /// Reply to everything; also emit a STOP event before replying to `stop`.
        Normal,
        /// Complete handshake and query-status, then never reply again.
        HangAfterStatus,
    }

    /// Minimal fake QEMU: greeting, capabilities, then line-based command handling.
    fn spawn_server(path: PathBuf, mode: Mode) -> JoinHandle<()> {
        let listener = UnixListener::bind(&path).unwrap();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (r, mut w) = stream.into_split();
                let mut lines = BufReader::new(r).lines();
                w.write_all(b"{\"QMP\":{\"version\":{}}}\n").await.unwrap();
                let mut seen_status = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    if line.contains("qmp_capabilities") {
                        w.write_all(b"{\"return\":{}}\n").await.unwrap();
                    } else if line.contains("query-status") {
                        seen_status = true;
                        w.write_all(b"{\"return\":{\"status\":\"running\",\"running\":true}}\n")
                            .await
                            .unwrap();
                    } else if matches!(mode, Mode::HangAfterStatus) && seen_status {
                        // swallow
                    } else if line.contains("\"stop\"") {
                        w.write_all(b"{\"event\":\"STOP\"}\n{\"return\":{}}\n")
                            .await
                            .unwrap();
                    } else {
                        w.write_all(b"{\"return\":{}}\n").await.unwrap();
                    }
                }
            }
        })
    }

    async fn wait_for(rx: &watch::Receiver<QmpState>, want: QmpState) {
        let mut rx = rx.clone();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if *rx.borrow_and_update() == want {
                    return;
                }
                rx.changed().await.unwrap();
            }
        })
        .await
        .unwrap_or_else(|_| panic!("state never became {:?} (now {:?})", want, rx.borrow()));
    }

    fn tmp_sock(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("barelab-test-{}-{}.sock", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[tokio::test]
    async fn test_controller_connects_and_tracks_events() {
        let sock = tmp_sock("events");
        let _srv = spawn_server(sock.clone(), Mode::Normal);
        let (otx, mut orx) = mpsc::unbounded_channel();
        let c = VmController::spawn("vm".into(), sock.clone(), otx);

        wait_for(&c.state_rx, QmpState::Connected(RunState::Running)).await;
        assert!(c.send(VmCmd::Stop));
        let out = orx.recv().await.unwrap();
        assert_eq!(out.cmd, VmCmd::Stop);
        assert!(out.result.is_ok());
        wait_for(&c.state_rx, QmpState::Connected(RunState::Paused)).await;
        let _ = std::fs::remove_file(sock);
    }

    #[tokio::test]
    async fn test_controller_picks_up_late_server() {
        let sock = tmp_sock("late");
        let (otx, _orx) = mpsc::unbounded_channel();
        let c = VmController::spawn("vm".into(), sock.clone(), otx);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(c.state(), QmpState::Connecting);
        let _srv = spawn_server(sock.clone(), Mode::Normal);
        wait_for(&c.state_rx, QmpState::Connected(RunState::Running)).await;
        let _ = std::fs::remove_file(sock);
    }

    #[tokio::test]
    async fn test_hung_command_times_out_and_reconnects() {
        let sock = tmp_sock("hang");
        let _srv = spawn_server(sock.clone(), Mode::HangAfterStatus);
        let (otx, mut orx) = mpsc::unbounded_channel();
        let c = VmController::spawn("vm".into(), sock.clone(), otx);
        wait_for(&c.state_rx, QmpState::Connected(RunState::Running)).await;

        let start = Instant::now();
        assert!(c.send(VmCmd::Powerdown));
        let out = orx.recv().await.unwrap();
        assert!(out.result.unwrap_err().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(4));
        // the poisoned connection is dropped and a fresh one established
        wait_for(&c.state_rx, QmpState::Connected(RunState::Running)).await;
        let _ = std::fs::remove_file(sock);
    }

    #[tokio::test]
    async fn test_server_close_keeps_last_state() {
        let sock = tmp_sock("close");
        let listener = UnixListener::bind(&sock).unwrap();
        let (otx, _orx) = mpsc::unbounded_channel();
        let c = VmController::spawn("vm".into(), sock.clone(), otx);
        // accept one connection, do the handshake, then drop it
        let (stream, _) = listener.accept().await.unwrap();
        let (r, mut w) = stream.into_split();
        let mut lines = BufReader::new(r).lines();
        w.write_all(b"{\"QMP\":{}}\n").await.unwrap();
        lines.next_line().await.unwrap();
        w.write_all(b"{\"return\":{}}\n").await.unwrap();
        lines.next_line().await.unwrap();
        w.write_all(b"{\"return\":{\"status\":\"running\",\"running\":true}}\n")
            .await
            .unwrap();
        wait_for(&c.state_rx, QmpState::Connected(RunState::Running)).await;
        drop(w);
        drop(lines);
        wait_for(&c.state_rx, QmpState::Disconnected(RunState::Running)).await;
        let _ = std::fs::remove_file(sock);
    }
}
