use anyhow::Result;
use crossterm::{
    event::{Event, EventStream, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::time::Duration;

mod config;
pub mod errors;
mod host_info;
pub mod logging;
mod paths;
mod qemu;
mod qmp;
mod serial;
pub mod system;
mod tui;

use paths::AppPaths;
use tui::{handle_key_event, render, App};

#[tokio::main]
async fn main() -> Result<()> {
    logging::init_logging();
    let paths = AppPaths::new()?;
    paths.ensure_dirs()?;

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let host_info = host_info::spawn().await;
    let mut app = App::new(paths, host_info)?;
    app.tick();
    let mut event_stream = EventStream::new();

    let res = run_app(&mut terminal, &mut app, &mut event_stream).await;

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        eprintln!("Application error: {:?}", err);
    }

    Ok(())
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    event_stream: &mut EventStream,
) -> Result<()> {
    let mut ticker = tokio::time::interval(Duration::from_millis(250));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    while !app.should_quit {
        terminal.draw(|f| render(f, app))?;

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("Received Ctrl-C signal, quitting");
                app.should_quit = true;
                break;
            }
            maybe_event = event_stream.next() => {
                if let Some(Ok(Event::Key(key))) = maybe_event {
                    if (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
                        || key.code == KeyCode::Char('\x03')
                    {
                        tracing::info!("Received Ctrl-C key event, quitting");
                        app.should_quit = true;
                        break;
                    }
                    handle_key_event(app, key).await;
                }
            }
            _ = ticker.tick() => {
                app.tick();
            }
        }
    }
    Ok(())
}
