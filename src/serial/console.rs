//! Guest serial console backed by a terminal emulator.
//!
//! Guest output is fed into a `vt100` parser that keeps a screen grid plus
//! scrollback. This is what makes full-screen programs (GRUB menu and editor,
//! installers, `less`, `vi`) render correctly: they position the cursor with
//! escape sequences instead of printing plain lines.

use anyhow::{Context, Result};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::UnixStream;
use tokio::sync::Notify;

const SCROLLBACK_ROWS: usize = 5000;

/// Guests on a serial line can't learn the terminal size and assume 80x24, so the
/// emulated screen is never smaller than that.
pub const MIN_COLS: u16 = 80;
pub const MIN_ROWS: u16 = 24;

/// Signalled whenever any console receives output, so the UI can redraw
/// immediately instead of waiting for its next tick.
pub static SERIAL_ACTIVITY: Notify = Notify::const_new();

#[derive(Clone)]
pub struct SerialConsole {
    term: Arc<Mutex<Option<vt100::Parser>>>,
    writer: Arc<tokio::sync::Mutex<Option<OwnedWriteHalf>>>,
    /// True while a connect/read task is alive, so reconnects never create a second reader.
    active: Arc<AtomicBool>,
}

pub struct TerminalGuard<'a> {
    guard: MutexGuard<'a, Option<vt100::Parser>>,
}

impl<'a> std::ops::Deref for TerminalGuard<'a> {
    type Target = vt100::Parser;

    fn deref(&self) -> &Self::Target {
        self.guard.as_ref().expect("parser initialized")
    }
}

impl<'a> std::ops::DerefMut for TerminalGuard<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_mut().expect("parser initialized")
    }
}

fn new_parser(rows: u16, cols: u16) -> vt100::Parser {
    vt100::Parser::new(nz(rows), nz(cols), SCROLLBACK_ROWS)
}

fn nz(v: u16) -> NonZeroU16 {
    NonZeroU16::new(v).unwrap_or(NonZeroU16::MIN)
}

impl SerialConsole {
    pub fn new() -> Self {
        Self {
            term: Arc::new(Mutex::new(None)),
            writer: Arc::new(tokio::sync::Mutex::new(None)),
            active: Arc::new(AtomicBool::new(false)),
        }
    }

    /// True while a connection attempt or an established session is running.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    /// Connect in the background and feed output into the emulator until the
    /// peer closes. No-op if a session is already active.
    pub fn spawn_connect(&self, socket_path: PathBuf) {
        if self.active.swap(true, Ordering::AcqRel) {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(e) = this.session(&socket_path).await {
                tracing::debug!(error = %e, "serial session ended");
            }
            *this.writer.lock().await = None;
            this.active.store(false, Ordering::Release);
        });
    }

    async fn session(&self, socket_path: &Path) -> Result<()> {
        let stream = UnixStream::connect(socket_path)
            .await
            .with_context(|| format!("Failed to connect to serial socket at {:?}", socket_path))?;
        let (mut reader, writer) = stream.into_split();
        *self.writer.lock().await = Some(writer);

        let mut buf = [0u8; 4096];
        loop {
            let n = reader.read(&mut buf).await?;
            if n == 0 {
                return Ok(());
            }
            self.feed(&buf[..n]);
        }
    }

    /// Feed raw guest output into the emulator.
    pub fn feed(&self, bytes: &[u8]) {
        let mut term = self.term.lock().unwrap();
        let parser = term.get_or_insert_with(|| new_parser(MIN_ROWS, MIN_COLS));
        parser.process(bytes);
        SERIAL_ACTIVITY.notify_one();
    }

    pub async fn write_bytes(&self, bytes: &[u8]) -> Result<()> {
        let mut writer_guard = self.writer.lock().await;
        if let Some(writer) = writer_guard.as_mut() {
            writer.write_all(bytes).await?;
            writer.flush().await?;
        }
        Ok(())
    }

    /// Lock the emulator for rendering (resize, scrollback, cell access).
    /// Instantiates the parser on demand if not yet initialized.
    pub fn terminal(&self) -> TerminalGuard<'_> {
        let mut guard = self.term.lock().unwrap();
        if guard.is_none() {
            *guard = Some(new_parser(MIN_ROWS, MIN_COLS));
        }
        TerminalGuard { guard }
    }

    /// Whether the guest switched arrow keys to "application" mode (`ESC O A`).
    pub fn application_cursor(&self) -> bool {
        self.term
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.screen().application_cursor())
            .unwrap_or(false)
    }

    /// Drop screen contents and scrollback, keeping the current size.
    pub fn clear(&self) {
        let mut term = self.term.lock().unwrap();
        if let Some(p) = term.as_mut() {
            let (rows, cols) = p.screen().size();
            *p = new_parser(rows.get(), cols.get());
        }
    }
}

impl Default for SerialConsole {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(c: &SerialConsole, r: u16) -> String {
        let term = c.terminal();
        let (_, cols) = term.screen().size();
        let row = term
            .screen()
            .rows(0, cols.get())
            .nth(r as usize)
            .unwrap_or_default();
        row
    }

    #[test]
    fn test_cursor_positioning_and_utf8() {
        let c = SerialConsole::new();
        // Clear screen, draw at row 3 col 5, then overwrite the start of the line
        // with a carriage return; split a multibyte char across two writes.
        let data = "\x1b[2J\x1b[3;5Hmenu ─│é\r>>".as_bytes();
        c.feed(&data[..15]);
        c.feed(&data[15..]);
        assert_eq!(row(&c, 2), ">>  menu ─│é");
        assert_eq!(row(&c, 0), "");
    }

    #[test]
    fn test_clear_keeps_size() {
        let c = SerialConsole::new();
        c.terminal().set_size(nz(30), nz(100));
        c.feed(b"hello");
        c.clear();
        assert_eq!(row(&c, 0), "");
        assert_eq!(c.terminal().screen().size(), (nz(30), nz(100)));
    }
}
