//! One module per screen, each holding that screen's rendering and key handling.
//! `ui::render` and `event::handle_key_event` dispatch on `ActiveView`.

pub mod create_vm;
pub mod dashboard;
pub mod file_browser;
pub mod network;
pub mod popups;
pub mod port_forward;
pub mod serial;
pub mod storage;
