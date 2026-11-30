use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::UnixStream;

const MAX_HISTORY_LINES: usize = 1000;

#[derive(Clone)]
pub struct SerialConsole {
    lines: Arc<Mutex<VecDeque<String>>>,
    writer: Arc<tokio::sync::Mutex<Option<OwnedWriteHalf>>>,
}

impl SerialConsole {
    pub fn new() -> Self {
        Self {
            lines: Arc::new(Mutex::new(VecDeque::new())),
            writer: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    pub async fn connect<P: AsRef<Path>>(&self, socket_path: P) -> Result<()> {
        let stream = UnixStream::connect(socket_path.as_ref())
            .await
            .with_context(|| {
                format!(
                    "Failed to connect to serial socket at {:?}",
                    socket_path.as_ref()
                )
            })?;

        let (mut reader, writer) = stream.into_split();
        *self.writer.lock().await = Some(writer);

        let lines_clone = Arc::clone(&self.lines);
        tokio::spawn(async move {
            let mut buf = [0u8; 1024];
            let mut current_line = String::new();

            while let Ok(n) = reader.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                for &b in &buf[..n] {
                    if b == b'\n' {
                        let cleaned = strip_ansi_escapes(&current_line);
                        let mut lines = lines_clone.lock().unwrap();
                        if lines.len() >= MAX_HISTORY_LINES {
                            lines.pop_front();
                        }
                        lines.push_back(cleaned);
                        current_line.clear();
                    } else if b != b'\r' {
                        current_line.push(b as char);
                    }
                }
            }
            if !current_line.is_empty() {
                let cleaned = strip_ansi_escapes(&current_line);
                let mut lines = lines_clone.lock().unwrap();
                if lines.len() >= MAX_HISTORY_LINES {
                    lines.pop_front();
                }
                lines.push_back(cleaned);
            }
        });

        Ok(())
    }

    pub async fn write_bytes(&self, bytes: &[u8]) -> Result<()> {
        let mut writer_guard = self.writer.lock().await;
        if let Some(writer) = writer_guard.as_mut() {
            writer.write_all(bytes).await?;
            writer.flush().await?;
        }
        Ok(())
    }

    pub fn get_lines(&self) -> Vec<String> {
        let lines = self.lines.lock().unwrap();
        lines.iter().cloned().collect()
    }

    pub fn clear(&self) {
        let mut lines = self.lines.lock().unwrap();
        lines.clear();
    }
}

impl Default for SerialConsole {
    fn default() -> Self {
        Self::new()
    }
}

pub fn strip_ansi_escapes(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if let Some(&next) = chars.peek() {
                if next == '[' {
                    // CSI sequence: \x1b\[ [0-9;?]* [A-Za-z~]
                    chars.next();
                    while let Some(&ch) = chars.peek() {
                        chars.next();
                        if ch.is_ascii_alphabetic() || ch == '~' {
                            break;
                        }
                    }
                } else if next == ']' {
                    // OSC sequence: \x1b\] ... (\x07 | \x1b\\)
                    chars.next();
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' || (ch == '\x1b' && chars.peek() == Some(&'\\')) {
                            if ch == '\x1b' {
                                chars.next();
                            }
                            break;
                        }
                    }
                } else if next == '(' || next == ')' || next == '#' {
                    chars.next();
                    chars.next();
                } else {
                    chars.next();
                }
            }
        } else if c.is_control() && c != '\t' {
            continue;
        } else {
            result.push(c);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_ansi_escapes() {
        let raw = "\x1b[2J\x1b[0;0HBooting openSUSE...\x1b[0m";
        assert_eq!(strip_ansi_escapes(raw), "Booting openSUSE...");

        let color = "\x1b[1;32mWelcome to Linux\x1b[0m";
        assert_eq!(strip_ansi_escapes(color), "Welcome to Linux");

        let control_chars = "Hello\x00\x08World\t!";
        assert_eq!(strip_ansi_escapes(control_chars), "HelloWorld\t!");
    }
}
