use anyhow::Result;
use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers};
use futures_util::StreamExt;
use ratatui::Terminal;
use std::time::Duration;
use tokio::signal::unix::{signal, SignalKind};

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
    paths.migrate_legacy_state();

    let host_info = host_info::spawn().await;
    let mut app = App::new(paths, host_info)?;
    app.tick();

    // try_init enables raw mode + alternate screen and installs a panic hook
    // that restores the terminal.
    let mut terminal = ratatui::try_init()?;
    let mut event_stream = EventStream::new();
    let res = run_app(&mut terminal, &mut app, &mut event_stream).await;
    ratatui::restore();
    res
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    event_stream: &mut EventStream,
) -> Result<()> {
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut ticker = tokio::time::interval(Duration::from_millis(250));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut redraw = true;
    while !app.should_quit {
        if redraw {
            terminal.draw(|f| render(f, app))?;
            redraw = false;
        }

        tokio::select! {
            _ = sigterm.recv() => {
                tracing::info!("Received SIGTERM, quitting");
                app.should_quit = true;
                break;
            }
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("Received Ctrl-C signal, quitting");
                app.should_quit = true;
                break;
            }
            maybe_event = event_stream.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) => {
                        if key.kind == KeyEventKind::Release {
                            continue;
                        }
                        let is_ctrl_c = (key.code == KeyCode::Char('c')
                            && key.modifiers.contains(KeyModifiers::CONTROL))
                            || key.code == KeyCode::Char('\x03');
                        // In the interactive console Ctrl-C belongs to the guest.
                        if is_ctrl_c && app.active_view != tui::app::ActiveView::InteractiveConsole {
                            tracing::info!("Received Ctrl-C key event, quitting");
                            app.should_quit = true;
                            break;
                        }
                        handle_key_event(app, key).await;
                        redraw = true;
                    }
                    Some(Ok(Event::Resize(_, _))) => {
                        redraw = true;
                    }
                    None => {
                        tracing::info!("Terminal event stream closed, quitting");
                        app.should_quit = true;
                        break;
                    }
                    Some(Err(err)) => {
                        tracing::error!(error = %err, "Terminal event stream error, quitting");
                        app.should_quit = true;
                        break;
                    }
                    _ => {}
                }
            }
            _ = ticker.tick() => {
                if app.tick() {
                    redraw = true;
                }
            }
            _ = async {
                if let Some(vm) = app.vms.get(app.selected_index) {
                    vm.serial.activity.notified().await;
                } else {
                    futures_util::future::pending::<()>().await;
                }
            },
                if matches!(
                    app.active_view,
                    tui::app::ActiveView::SerialViewer | tui::app::ActiveView::InteractiveConsole
                ) => {
                    // Guest output: redraw right away if a console is on screen, so
                    // typed keys echo without waiting for the next tick. The short
                    // pause batches bursts (boot logs) to roughly 60 fps.
                    tokio::time::sleep(Duration::from_millis(16)).await;
                    redraw = true;
            }
        }
    }
    Ok(())
}
