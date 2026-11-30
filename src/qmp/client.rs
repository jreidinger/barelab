use crate::errors::QmpError;
use crate::qmp::protocol::{QmpCommand, QmpMessage, VmStatus};
use futures::{SinkExt, StreamExt};
use std::path::Path;
use std::time::Duration;
use tokio::net::UnixStream;
use tokio::time::sleep;
use tokio_util::codec::{Framed, LinesCodec};

pub struct QmpClient {
    framed: Framed<UnixStream, LinesCodec>,
}

impl QmpClient {
    pub async fn connect<P: AsRef<Path>>(socket_path: P) -> Result<Self, QmpError> {
        let mut attempts = 0;
        let stream = loop {
            match UnixStream::connect(socket_path.as_ref()).await {
                Ok(s) => break s,
                Err(e) => {
                    attempts += 1;
                    if attempts > 50 {
                        return Err(QmpError::ConnectionFailed {
                            path: socket_path.as_ref().to_path_buf(),
                            source: e,
                        });
                    }
                    sleep(Duration::from_millis(100)).await;
                }
            }
        };

        let mut framed = Framed::new(stream, LinesCodec::new());

        // Read QMP greeting
        let greeting_line = framed
            .next()
            .await
            .ok_or(QmpError::StreamClosed("closed before greeting"))?
            .map_err(|_| QmpError::StreamClosed("read error on greeting"))?;

        let greeting: QmpMessage =
            serde_json::from_str(&greeting_line).map_err(|source| QmpError::ParseError {
                message: greeting_line.clone(),
                source,
            })?;

        match greeting {
            QmpMessage::Greeting { .. } => (),
            _ => {
                return Err(QmpError::HandshakeFailed(format!(
                    "Expected greeting but received: {}",
                    greeting_line
                )))
            }
        }

        // Send qmp_capabilities handshake
        let cap_cmd = serde_json::to_string(&QmpCommand::capabilities())
            .map_err(|e| QmpError::HandshakeFailed(e.to_string()))?;
        framed
            .send(cap_cmd)
            .await
            .map_err(|_| QmpError::StreamClosed("failed to send handshake"))?;

        // Await capabilities response (ignoring any interim events)
        loop {
            let resp_line = framed
                .next()
                .await
                .ok_or(QmpError::StreamClosed("closed waiting for handshake"))?
                .map_err(|_| QmpError::StreamClosed("read error on handshake"))?;

            let msg: QmpMessage =
                serde_json::from_str(&resp_line).map_err(|source| QmpError::ParseError {
                    message: resp_line.clone(),
                    source,
                })?;

            match msg {
                QmpMessage::Response { .. } => break,
                QmpMessage::Event { .. } => continue,
                QmpMessage::Error { error } => {
                    return Err(QmpError::HandshakeFailed(format!("{:?}", error)));
                }
                QmpMessage::Greeting { .. } => continue,
            }
        }

        Ok(Self { framed })
    }

    pub async fn execute(&mut self, cmd: &QmpCommand) -> Result<serde_json::Value, QmpError> {
        let cmd_str = serde_json::to_string(cmd).map_err(|e| QmpError::CommandFailed {
            command: cmd.execute.clone(),
            details: e.to_string(),
        })?;

        self.framed
            .send(cmd_str)
            .await
            .map_err(|_| QmpError::StreamClosed("write error during command"))?;

        // Read until we get a Response or Error
        loop {
            let line = self
                .framed
                .next()
                .await
                .ok_or(QmpError::StreamClosed(
                    "closed waiting for command response",
                ))?
                .map_err(|_| QmpError::StreamClosed("read error during response"))?;

            let msg: QmpMessage =
                serde_json::from_str(&line).map_err(|source| QmpError::ParseError {
                    message: line.clone(),
                    source,
                })?;

            match msg {
                QmpMessage::Response { return_value } => return Ok(return_value),
                QmpMessage::Error { error } => {
                    return Err(QmpError::CommandFailed {
                        command: cmd.execute.clone(),
                        details: format!("{:?}", error),
                    });
                }
                QmpMessage::Event { event, data } => {
                    if event == "WATCHDOG" {
                        tracing::warn!("Hardware Watchdog timer expired! QEMU triggered reset action: {:?}", data);
                    }
                    continue;
                }
                QmpMessage::Greeting { .. } => continue,
            }
        }
    }

    pub async fn query_status(&mut self) -> Result<VmStatus, QmpError> {
        let res = self.execute(&QmpCommand::query_status()).await?;
        let status: VmStatus =
            serde_json::from_value(res).map_err(|source| QmpError::ParseError {
                message: "query-status response".to_string(),
                source,
            })?;
        Ok(status)
    }

    pub async fn stop(&mut self) -> Result<(), QmpError> {
        self.execute(&QmpCommand::stop()).await?;
        Ok(())
    }

    pub async fn cont(&mut self) -> Result<(), QmpError> {
        self.execute(&QmpCommand::cont()).await?;
        Ok(())
    }

    pub async fn system_powerdown(&mut self) -> Result<(), QmpError> {
        self.execute(&QmpCommand::system_powerdown()).await?;
        Ok(())
    }

    pub async fn quit(&mut self) -> Result<(), QmpError> {
        self.execute(&QmpCommand::quit()).await?;
        Ok(())
    }

    pub async fn set_link(&mut self, device_name: &str, up: bool) -> Result<(), QmpError> {
        self.execute(&QmpCommand::set_link(device_name, up)).await?;
        Ok(())
    }
}
