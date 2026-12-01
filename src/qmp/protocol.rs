use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize)]
pub struct QmpCommand {
    pub execute: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
}

impl QmpCommand {
    pub fn new(execute: &str) -> Self {
        Self {
            execute: execute.to_string(),
            arguments: None,
        }
    }

    pub fn with_arguments(execute: &str, arguments: Value) -> Self {
        Self {
            execute: execute.to_string(),
            arguments: Some(arguments),
        }
    }

    pub fn capabilities() -> Self {
        Self::new("qmp_capabilities")
    }

    pub fn query_status() -> Self {
        Self::new("query-status")
    }

    pub fn stop() -> Self {
        Self::new("stop")
    }

    pub fn cont() -> Self {
        Self::new("cont")
    }

    pub fn system_powerdown() -> Self {
        Self::new("system_powerdown")
    }

    pub fn set_link(device_name: &str, up: bool) -> Self {
        Self::with_arguments(
            "set_link",
            serde_json::json!({
                "name": device_name,
                "up": up
            }),
        )
    }
}

/// An asynchronous QMP event (e.g. STOP, RESUME, SHUTDOWN).
#[derive(Debug, Clone)]
pub struct QmpEvent {
    pub name: String,
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct VmStatus {
    pub running: bool,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
#[allow(dead_code)]
pub enum QmpMessage {
    Greeting {
        #[serde(rename = "QMP")]
        qmp: Value,
    },
    Response {
        #[serde(rename = "return")]
        return_value: Value,
    },
    Error {
        error: Value,
    },
    Event {
        event: String,
        data: Option<Value>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_qmp_command_serialization() {
        let cmd = QmpCommand::capabilities();
        let json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(json, r#"{"execute":"qmp_capabilities"}"#);

        let set_link = QmpCommand::set_link("nic0", false);
        let link_json = serde_json::to_string(&set_link).unwrap();
        assert!(link_json.contains(r#""name":"nic0""#));
        assert!(link_json.contains(r#""up":false"#));
    }

    #[test]
    fn test_qmp_message_parsing() {
        let greeting = r#"{"QMP": {"version": {"qemu": {"micro": 0, "minor": 2, "major": 9}}, "package": ""}}"#;
        let msg: QmpMessage = serde_json::from_str(greeting).unwrap();
        match msg {
            QmpMessage::Greeting { .. } => (),
            _ => panic!("Expected Greeting"),
        }

        let resp = r#"{"return": {"status": "running", "singlestep": false, "running": true}}"#;
        let msg: QmpMessage = serde_json::from_str(resp).unwrap();
        match msg {
            QmpMessage::Response { return_value } => {
                let status: VmStatus = serde_json::from_value(return_value).unwrap();
                assert!(status.running);
                assert_eq!(status.status, "running");
            }
            _ => panic!("Expected Response"),
        }

        let evt = r#"{"event": "SHUTDOWN", "data": {"guest": false, "reason": "host-qmp-quit"}}"#;
        let msg: QmpMessage = serde_json::from_str(evt).unwrap();
        match msg {
            QmpMessage::Event { event, .. } => {
                assert_eq!(event, "SHUTDOWN");
            }
            _ => panic!("Expected Event"),
        }
    }
}
