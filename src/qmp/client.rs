use crate::errors::QmpError;
use crate::qmp::protocol::{QmpCommand, QmpEvent, QmpMessage, VmStatus};
use futures::{SinkExt, StreamExt};
use std::collections::VecDeque;
use std::future::Future;
use std::path::Path;
use std::time::Duration;
use tokio::net::UnixStream;
use tokio::time::timeout;
use tokio_util::codec::{Framed, LinesCodec};

/// Upper bound for the greeting/capabilities handshake and for any single command.
pub const IO_TIMEOUT: Duration = Duration::from_secs(2);

pub struct QmpClient {
    framed: Framed<UnixStream, LinesCodec>,
    /// Events received while waiting for a command reply; drained via `take_events`.
    pending_events: VecDeque<QmpEvent>,
}

async fn with_timeout<T>(
    what: &str,
    fut: impl Future<Output = Result<T, QmpError>>,
) -> Result<T, QmpError> {
    timeout(IO_TIMEOUT, fut)
        .await
        .map_err(|_| QmpError::Timeout {
            what: what.to_string(),
        })?
}

fn parse(line: &str) -> Result<QmpMessage, QmpError> {
    serde_json::from_str(line).map_err(|source| QmpError::ParseError {
        message: line.to_string(),
        source,
    })
}

impl QmpClient {
    /// Single connection attempt plus handshake. Retrying is the caller's policy.
    pub async fn connect<P: AsRef<Path>>(socket_path: P) -> Result<Self, QmpError> {
        let path = socket_path.as_ref();
        let stream = with_timeout("connect", async {
            UnixStream::connect(path)
                .await
                .map_err(|source| QmpError::ConnectionFailed {
                    path: path.to_path_buf(),
                    source,
                })
        })
        .await?;

        let mut client = Self {
            framed: Framed::new(stream, LinesCodec::new()),
            pending_events: VecDeque::new(),
        };
        with_timeout("handshake", client.handshake()).await?;
        Ok(client)
    }

    async fn read_message(&mut self, what: &'static str) -> Result<QmpMessage, QmpError> {
        let line = self
            .framed
            .next()
            .await
            .ok_or(QmpError::StreamClosed(what))?
            .map_err(|_| QmpError::StreamClosed(what))?;
        parse(&line)
    }

    async fn handshake(&mut self) -> Result<(), QmpError> {
        match self.read_message("closed before greeting").await? {
            QmpMessage::Greeting { .. } => {}
            other => {
                return Err(QmpError::HandshakeFailed(format!(
                    "Expected greeting but received: {:?}",
                    other
                )))
            }
        }

        let cap_cmd = serde_json::to_string(&QmpCommand::capabilities())
            .map_err(|e| QmpError::HandshakeFailed(e.to_string()))?;
        self.framed
            .send(cap_cmd)
            .await
            .map_err(|_| QmpError::StreamClosed("failed to send handshake"))?;

        loop {
            match self.read_message("closed waiting for handshake").await? {
                QmpMessage::Response { .. } => return Ok(()),
                QmpMessage::Error { error } => {
                    return Err(QmpError::HandshakeFailed(format!("{:?}", error)))
                }
                QmpMessage::Event { .. } | QmpMessage::Greeting { .. } => continue,
            }
        }
    }

    /// Execute a command and wait for its reply (bounded by `IO_TIMEOUT`).
    /// Events that arrive in the meantime are queued for `take_events`.
    /// After `QmpError::Timeout` the connection is unusable (a late reply would be
    /// mistaken for the next command's) and must be dropped.
    pub async fn execute(&mut self, cmd: &QmpCommand) -> Result<serde_json::Value, QmpError> {
        let cmd_str = serde_json::to_string(cmd).map_err(|e| QmpError::CommandFailed {
            command: cmd.execute.clone(),
            details: e.to_string(),
        })?;
        with_timeout(&cmd.execute, async {
            self.framed
                .send(cmd_str)
                .await
                .map_err(|_| QmpError::StreamClosed("write error during command"))?;
            loop {
                match self
                    .read_message("closed waiting for command response")
                    .await?
                {
                    QmpMessage::Response { return_value } => return Ok(return_value),
                    QmpMessage::Error { error } => {
                        return Err(QmpError::CommandFailed {
                            command: cmd.execute.clone(),
                            details: format!("{:?}", error),
                        })
                    }
                    QmpMessage::Event { event, data } => self
                        .pending_events
                        .push_back(QmpEvent { name: event, data }),
                    QmpMessage::Greeting { .. } => {}
                }
            }
        })
        .await
    }

    /// Events queued while a command was in flight.
    pub fn take_events(&mut self) -> Vec<QmpEvent> {
        self.pending_events.drain(..).collect()
    }

    /// Wait for the next asynchronous event. Cancel-safe, so it can sit in a `select!`.
    /// Errors when the peer closes the connection.
    pub async fn next_event(&mut self) -> Result<QmpEvent, QmpError> {
        if let Some(ev) = self.pending_events.pop_front() {
            return Ok(ev);
        }
        loop {
            if let QmpMessage::Event { event, data } =
                self.read_message("connection closed").await?
            {
                return Ok(QmpEvent { name: event, data });
            }
        }
    }

    pub async fn query_status(&mut self) -> Result<VmStatus, QmpError> {
        let res = self.execute(&QmpCommand::query_status()).await?;
        serde_json::from_value(res).map_err(|source| QmpError::ParseError {
            message: "query-status response".to_string(),
            source,
        })
    }
}
