use crate::tui::app::{ActiveView, App};
use crate::tui::views::{
    create_vm, dashboard, file_browser, network, popups, port_forward, serial, storage,
};
use crossterm::event::KeyEvent;

pub async fn handle_key_event(app: &mut App, key: KeyEvent) {
    match app.active_view {
        ActiveView::FleetDashboard => dashboard::handle_dashboard_keys(app, key).await,
        ActiveView::SerialViewer => serial::handle_serial_view_keys(app, key).await,
        ActiveView::InteractiveConsole => serial::handle_interactive_keys(app, key).await,
        ActiveView::CreateVm => create_vm::handle_create_vm_keys(app, key).await,
        ActiveView::FileBrowser => file_browser::handle_file_browser_keys(app, key).await,
        ActiveView::PortForwarding => port_forward::handle_port_forward_keys(app, key).await,
        ActiveView::StorageManager => storage::handle_storage_manager_keys(app, key).await,
        ActiveView::NetworkManager => network::handle_network_manager_keys(app, key).await,
        ActiveView::NicTogglePopup => popups::handle_nic_toggle_popup_keys(app, key).await,
        ActiveView::CommandInspect => popups::handle_command_inspect_keys(app, key).await,
        ActiveView::HelpPopup => popups::handle_help_popup_keys(app, key).await,
    }
}
