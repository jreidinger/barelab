use crate::tui::app::{ActiveView, App};
use crate::tui::create_vm::FormField;
use crate::tui::file_browser::BrowserTarget;
use crate::tui::network_manager::NetworkFocus;
use crate::tui::port_forward::PfFocus;
use crate::tui::storage_manager::StorageFocus;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub async fn handle_key_event(app: &mut App, key: KeyEvent) {
    match app.active_view {
        ActiveView::FleetDashboard => handle_dashboard_keys(app, key).await,
        ActiveView::SerialViewer => handle_serial_view_keys(app, key).await,
        ActiveView::InteractiveConsole => handle_interactive_keys(app, key).await,
        ActiveView::CreateVm => handle_create_vm_keys(app, key).await,
        ActiveView::FileBrowser => handle_file_browser_keys(app, key).await,
        ActiveView::PortForwarding => handle_port_forward_keys(app, key).await,
        ActiveView::StorageManager => handle_storage_manager_keys(app, key).await,
        ActiveView::NetworkManager => handle_network_manager_keys(app, key).await,
        ActiveView::NicTogglePopup => handle_nic_toggle_popup_keys(app, key).await,
        ActiveView::CommandInspect => handle_command_inspect_keys(app, key).await,
    }
}

async fn handle_dashboard_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('q') => {
            app.should_quit = true;
        }
        KeyCode::Char('c') => {
            app.open_create_vm();
        }
        KeyCode::Char('e') => {
            app.open_edit_vm();
        }
        KeyCode::Char('t') | KeyCode::Char('T') => {
            app.toggle_theme();
        }
        KeyCode::Up => {
            app.select_prev();
            app.guidance_scroll = 0;
        }
        KeyCode::Down => {
            app.select_next();
            app.guidance_scroll = 0;
        }
        KeyCode::PageDown | KeyCode::Char(']') => {
            app.guidance_scroll = app.guidance_scroll.saturating_add(3);
        }
        KeyCode::PageUp | KeyCode::Char('[') => {
            app.guidance_scroll = app.guidance_scroll.saturating_sub(3);
        }
        KeyCode::Char('s') => {
            app.start_selected().await;
        }
        KeyCode::Char('d') => {
            app.stop_selected().await;
        }
        KeyCode::Char('k') => {
            app.force_kill_selected().await;
        }
        KeyCode::Char('p') => {
            app.pause_resume_selected().await;
        }
        KeyCode::Char('n') => {
            app.toggle_network_link_selected().await;
        }
        KeyCode::Char('g') => {
            app.launch_spice_selected();
        }
        KeyCode::Char('v') => {
            if !app.vms.is_empty() {
                app.active_view = ActiveView::SerialViewer;
            }
        }
        KeyCode::Char('i') => {
            if !app.vms.is_empty() {
                app.active_view = ActiveView::InteractiveConsole;
            }
        }
        KeyCode::Char('o') | KeyCode::Char('O') => {
            if !app.vms.is_empty() {
                app.active_view = ActiveView::CommandInspect;
            }
        }
        KeyCode::Char('r') => {
            let _ = app.reload_configs();
        }
        _ => {}
    }
}

async fn handle_serial_view_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('v') => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Char('i') => {
            app.active_view = ActiveView::InteractiveConsole;
        }
        KeyCode::Char('c') => {
            if let Some(vm) = app.vms.get_mut(app.selected_index) {
                vm.serial.clear();
            }
        }
        _ => {}
    }
}

async fn handle_interactive_keys(app: &mut App, key: KeyEvent) {
    // Intercept escape combinations:
    // - '\x1d' (ASCII 29 - the raw byte sent by terminal on Ctrl-])
    // - KeyCode::Char(']') with CONTROL
    // - KeyCode::Char('5') with CONTROL (standard ASCII 29 alias on non-US keyboards)
    // - KeyCode::F(12) (failsafe single-key escape that works on every keyboard layout)
    let is_escape = key.code == KeyCode::Char('\x1d')
        || (key.code == KeyCode::Char(']') && key.modifiers.contains(KeyModifiers::CONTROL))
        || (key.code == KeyCode::Char('5') && key.modifiers.contains(KeyModifiers::CONTROL))
        || key.code == KeyCode::F(12);

    if is_escape {
        app.active_view = ActiveView::FleetDashboard;
        return;
    }

    if let Some(vm) = app.vms.get_mut(app.selected_index) {
        let bytes: Vec<u8> = match key.code {
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    let b = (c as u8).to_ascii_lowercase();
                    if b.is_ascii_lowercase() {
                        vec![b - b'a' + 1]
                    } else {
                        vec![c as u8]
                    }
                } else {
                    let mut b = [0u8; 4];
                    c.encode_utf8(&mut b).as_bytes().to_vec()
                }
            }
            KeyCode::Enter => vec![b'\r'],
            KeyCode::Backspace => vec![0x7f],
            KeyCode::Tab => vec![b'\t'],
            KeyCode::Esc => vec![0x1b],
            KeyCode::Up => b"\x1b[A".to_vec(),
            KeyCode::Down => b"\x1b[B".to_vec(),
            KeyCode::Right => b"\x1b[C".to_vec(),
            KeyCode::Left => b"\x1b[D".to_vec(),
            _ => vec![],
        };

        if !bytes.is_empty() {
            let _ = vm.serial.write_bytes(&bytes).await;
        }
    }
}

async fn handle_create_vm_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Tab | KeyCode::Down => {
            let has_nat = app.create_form.has_user_nat_network();
            app.create_form.focused_field = app.create_form.focused_field.next(has_nat);
        }
        KeyCode::BackTab | KeyCode::Up => {
            let has_nat = app.create_form.has_user_nat_network();
            app.create_form.focused_field = app.create_form.focused_field.prev(has_nat);
        }
        KeyCode::Right => {
            app.create_form.step_focused_value(true);
        }
        KeyCode::Left => {
            app.create_form.step_focused_value(false);
        }
        KeyCode::F(2) => {
            app.open_storage_manager();
        }
        KeyCode::F(3) => {
            app.open_network_manager();
        }
        KeyCode::F(4) => {
            if app.create_form.has_user_nat_network() {
                app.open_port_forwarding();
            } else {
                app.status_message = Some(
                    "Port Forwarding is disabled: this VM has no User NAT network. Attach a User NAT NIC in Network Manager (F3) to enable.".to_string(),
                );
            }
        }
        KeyCode::Enter => match app.create_form.focused_field {
            FormField::StorageDevices => {
                app.open_storage_manager();
            }
            FormField::NetworkInterfaces => {
                app.open_network_manager();
            }
            FormField::PortForwards => {
                if app.create_form.has_user_nat_network() {
                    app.open_port_forwarding();
                } else {
                    app.status_message = Some(
                        "Port Forwarding is disabled: this VM has no User NAT network. Attach a User NAT NIC in Network Manager (F3) to enable.".to_string(),
                    );
                }
            }
            FormField::Submit => {
                app.submit_create_vm().await;
            }
            FormField::Cancel => {
                app.active_view = ActiveView::FleetDashboard;
            }
            FormField::Firmware
            | FormField::SpiceEnabled
            | FormField::TpmEnabled
            | FormField::IpmiBmc
            | FormField::Watchdog => {
                app.create_form.toggle_or_cycle();
            }
            _ => {
                let has_nat = app.create_form.has_user_nat_network();
                app.create_form.focused_field = app.create_form.focused_field.next(has_nat);
            }
        },
        KeyCode::Backspace => {
            let disks_dir = app.paths.disks_dir.clone();
            app.create_form.handle_backspace(&disks_dir);
        }
        KeyCode::Char(' ') => match app.create_form.focused_field {
            FormField::StorageDevices => {
                app.open_storage_manager();
            }
            FormField::NetworkInterfaces => {
                app.open_network_manager();
            }
            FormField::PortForwards => {
                if app.create_form.has_user_nat_network() {
                    app.open_port_forwarding();
                } else {
                    app.status_message = Some(
                        "Port Forwarding is disabled: this VM has no User NAT network. Attach a User NAT NIC in Network Manager (F3) to enable.".to_string(),
                    );
                }
            }
            FormField::Submit => {
                app.submit_create_vm().await;
            }
            FormField::Cancel => {
                app.active_view = ActiveView::FleetDashboard;
            }
            FormField::Firmware
            | FormField::SpiceEnabled
            | FormField::TpmEnabled
            | FormField::IpmiBmc
            | FormField::Watchdog => {
                app.create_form.toggle_or_cycle();
            }
            _ => {
                let disks_dir = app.paths.disks_dir.clone();
                app.create_form.handle_char(' ', &disks_dir);
            }
        },
        KeyCode::Char(c) => {
            let disks_dir = app.paths.disks_dir.clone();
            app.create_form.handle_char(c, &disks_dir);
        }
        _ => {}
    }
}

async fn handle_file_browser_keys(app: &mut App, key: KeyEvent) {
    if let Some(fb) = &mut app.file_browser {
        match key.code {
            KeyCode::Esc => {
                if !fb.filter.is_empty() {
                    fb.clear_filter();
                } else {
                    app.close_file_browser();
                }
            }
            KeyCode::Up => {
                fb.select_prev();
            }
            KeyCode::Down => {
                fb.select_next();
            }
            KeyCode::F(3) => {
                if fb.target == BrowserTarget::DiskPath {
                    let path = fb.create_disk_in_current_dir();
                    if let Some(sm) = &mut app.storage_modal {
                        sm.input_path = path.to_string_lossy().to_string();
                        sm.sync_disk_state();
                    }
                    app.close_file_browser();
                }
            }
            KeyCode::Backspace => {
                fb.pop_filter_char();
            }
            KeyCode::Enter => {
                let target = fb.target;
                if let Some(selected_path) = fb.enter_selected() {
                    let path_str = selected_path.to_string_lossy().to_string();
                    match target {
                        BrowserTarget::DiskPath => {
                            if let Some(sm) = &mut app.storage_modal {
                                sm.input_path = path_str;
                                sm.sync_disk_state();
                            }
                        }
                    }
                    app.close_file_browser();
                }
            }
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && (c == 'n' || c == 'N') {
                    if fb.target == BrowserTarget::DiskPath {
                        let path = fb.create_disk_in_current_dir();
                        if let Some(sm) = &mut app.storage_modal {
                            sm.input_path = path.to_string_lossy().to_string();
                            sm.sync_disk_state();
                        }
                        app.close_file_browser();
                    }
                } else if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' || c == ' ' {
                    fb.add_filter_char(c);
                }
            }
            _ => {}
        }
    }
}

async fn handle_port_forward_keys(app: &mut App, key: KeyEvent) {
    if let Some(modal) = &mut app.port_forward_modal {
        match key.code {
            KeyCode::Esc => {
                app.close_port_forwarding(true);
            }
            KeyCode::Delete => {
                if modal.focused == PfFocus::RulesList {
                    modal.delete_selected();
                }
            }
            KeyCode::Tab => {
                modal.focused = modal.focused.next();
            }
            KeyCode::BackTab => {
                modal.focused = modal.focused.prev();
            }
            KeyCode::Down => {
                if modal.focused == PfFocus::RulesList {
                    modal.select_next_rule();
                } else {
                    modal.focused = modal.focused.next();
                }
            }
            KeyCode::Up => {
                if modal.focused == PfFocus::RulesList {
                    modal.select_prev_rule();
                } else {
                    modal.focused = modal.focused.prev();
                }
            }
            KeyCode::Left => {
                modal.focused = modal.focused.prev();
            }
            KeyCode::Right => {
                modal.focused = modal.focused.next();
            }
            KeyCode::Enter => match modal.focused {
                PfFocus::BtnDone => {
                    app.close_port_forwarding(true);
                }
                PfFocus::BtnAdd => {
                    modal.add_or_update_rule();
                }
                PfFocus::InputProto => {
                    modal.toggle_proto();
                }
                PfFocus::InputHost => {
                    modal.focused = PfFocus::InputGuest;
                }
                PfFocus::InputGuest => {
                    modal.add_or_update_rule();
                }
                PfFocus::RulesList => {
                    modal.load_selected_for_editing();
                }
            },
            KeyCode::Char(' ') => match modal.focused {
                PfFocus::InputProto => {
                    modal.toggle_proto();
                }
                PfFocus::BtnAdd => {
                    modal.add_or_update_rule();
                }
                PfFocus::BtnDone => {
                    app.close_port_forwarding(true);
                }
                _ => {}
            },
            KeyCode::Backspace => match modal.focused {
                PfFocus::InputHost => {
                    modal.input_host.pop();
                    modal.error_message = None;
                }
                PfFocus::InputGuest => {
                    modal.input_guest.pop();
                    modal.error_message = None;
                }
                PfFocus::RulesList => {
                    modal.delete_selected();
                }
                _ => {}
            },
            KeyCode::Char(c) => match modal.focused {
                PfFocus::InputHost if c.is_ascii_digit() && modal.input_host.len() < 5 => {
                    modal.input_host.push(c);
                    modal.error_message = None;
                }
                PfFocus::InputGuest if c.is_ascii_digit() && modal.input_guest.len() < 5 => {
                    modal.input_guest.push(c);
                    modal.error_message = None;
                }
                PfFocus::RulesList => {
                    if c == 'a' || c == 'A' || c == '+' {
                        modal.jump_to_add_new();
                    } else if c == 'e' || c == 'E' {
                        modal.load_selected_for_editing();
                    } else if c == '1' {
                        modal.add_preset(crate::config::Protocol::Tcp, 2222, 22);
                    } else if c == '2' {
                        modal.add_preset(crate::config::Protocol::Tcp, 8080, 80);
                    } else if c == '3' {
                        modal.add_preset(crate::config::Protocol::Tcp, 8443, 443);
                    } else if c == 'd' || c == 'D' {
                        modal.delete_selected();
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

async fn handle_storage_manager_keys(app: &mut App, key: KeyEvent) {
    if let Some(modal) = &mut app.storage_modal {
        match key.code {
            KeyCode::Esc => {
                app.close_storage_manager(true);
            }
            KeyCode::Tab => {
                modal.focused = modal.focused.next();
            }
            KeyCode::BackTab => {
                modal.focused = modal.focused.prev();
            }
            KeyCode::Down => {
                if modal.focused == StorageFocus::DrivesList {
                    modal.select_next_drive();
                } else {
                    modal.focused = modal.focused.next();
                }
            }
            KeyCode::Up => {
                if modal.focused == StorageFocus::DrivesList {
                    modal.select_prev_drive();
                } else {
                    modal.focused = modal.focused.prev();
                }
            }
            KeyCode::Left => {
                if modal.focused == StorageFocus::InputSize {
                    modal.step_size(false);
                } else if modal.focused == StorageFocus::InputPaths {
                    modal.step_paths(false);
                } else {
                    modal.focused = modal.focused.prev();
                }
            }
            KeyCode::Right => {
                if modal.focused == StorageFocus::InputSize {
                    modal.step_size(true);
                } else if modal.focused == StorageFocus::InputPaths {
                    modal.step_paths(true);
                } else {
                    modal.focused = modal.focused.next();
                }
            }
            KeyCode::F(2) => {
                app.open_file_browser(BrowserTarget::DiskPath);
            }
            KeyCode::Delete => {
                if modal.focused == StorageFocus::DrivesList {
                    modal.delete_selected();
                }
            }
            KeyCode::Enter => match modal.focused {
                StorageFocus::DrivesList => {
                    modal.load_selected_for_editing();
                }
                StorageFocus::InputPath => {
                    app.open_file_browser(BrowserTarget::DiskPath);
                }
                StorageFocus::InputMedia
                | StorageFocus::InputBus
                | StorageFocus::InputSectorSize
                | StorageFocus::InputPaths
                | StorageFocus::InputOverlay
                | StorageFocus::InputReadOnly => {
                    modal.toggle_or_cycle();
                }
                StorageFocus::BtnAdd => {
                    modal.add_or_update_drive();
                }
                StorageFocus::BtnDone => {
                    app.close_storage_manager(true);
                }
                _ => {
                    modal.focused = modal.focused.next();
                }
            },
            KeyCode::Char(' ') => match modal.focused {
                StorageFocus::InputMedia
                | StorageFocus::InputBus
                | StorageFocus::InputSectorSize
                | StorageFocus::InputPaths
                | StorageFocus::InputOverlay
                | StorageFocus::InputReadOnly => {
                    modal.toggle_or_cycle();
                }
                StorageFocus::BtnAdd => {
                    modal.add_or_update_drive();
                }
                StorageFocus::BtnDone => {
                    app.close_storage_manager(true);
                }
                _ => {}
            },
            KeyCode::Backspace => match modal.focused {
                StorageFocus::InputPath => {
                    modal.input_path.pop();
                    modal.sync_disk_state();
                }
                StorageFocus::InputSize => {
                    modal.input_size_gib.pop();
                }
                StorageFocus::DrivesList => {
                    modal.delete_selected();
                }
                _ => {}
            },
            KeyCode::Char(c) => match modal.focused {
                StorageFocus::InputPath => {
                    modal.input_path.push(c);
                    modal.sync_disk_state();
                }
                StorageFocus::InputSize if c.is_ascii_digit() && modal.input_size_gib.len() < 4 => {
                    modal.input_size_gib.push(c);
                }
                StorageFocus::InputSize if c == '+' || c == '=' => {
                    modal.step_size(true);
                }
                StorageFocus::InputSize if c == '-' || c == '_' => {
                    modal.step_size(false);
                }
                StorageFocus::InputPaths if c.is_ascii_digit() => {
                    let d = c.to_digit(10).unwrap_or(1);
                    if (1..=8).contains(&d) {
                        modal.input_paths = d;
                    }
                }
                StorageFocus::InputPaths if c == '+' || c == '=' => {
                    modal.step_paths(true);
                }
                StorageFocus::InputPaths if c == '-' || c == '_' => {
                    modal.step_paths(false);
                }
                StorageFocus::DrivesList => {
                    if c == 'a' || c == 'A' || c == '+' {
                        modal.jump_to_add_new();
                    } else if c == 'e' || c == 'E' {
                        modal.load_selected_for_editing();
                    } else if c == 'd' || c == 'D' {
                        modal.delete_selected();
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

async fn handle_network_manager_keys(app: &mut App, key: KeyEvent) {
    if let Some(modal) = &mut app.network_modal {
        let is_tap = modal.input_type == crate::config::NetworkType::Tap;
        match key.code {
            KeyCode::Esc => {
                app.close_network_manager(true);
            }
            KeyCode::Tab => {
                modal.focused = modal.focused.next(is_tap);
            }
            KeyCode::BackTab => {
                modal.focused = modal.focused.prev(is_tap);
            }
            KeyCode::Down => {
                if modal.focused == NetworkFocus::NicsList {
                    modal.select_next_nic();
                } else {
                    modal.focused = modal.focused.next(is_tap);
                }
            }
            KeyCode::Up => {
                if modal.focused == NetworkFocus::NicsList {
                    modal.select_prev_nic();
                } else {
                    modal.focused = modal.focused.prev(is_tap);
                }
            }
            KeyCode::Delete => {
                if modal.focused == NetworkFocus::NicsList {
                    modal.delete_selected();
                }
            }
            KeyCode::Enter => match modal.focused {
                NetworkFocus::NicsList => {
                    modal.load_selected_for_editing();
                }
                NetworkFocus::InputModel => {
                    modal.cycle_model();
                }
                NetworkFocus::InputType => {
                    modal.toggle_type();
                }
                NetworkFocus::InputTapIfname => {
                    modal.cycle_tap_device();
                }
                NetworkFocus::BtnAdd => {
                    modal.add_or_update_nic();
                }
                NetworkFocus::BtnDone => {
                    app.close_network_manager(true);
                }
                _ => {
                    modal.focused = modal.focused.next(is_tap);
                }
            },
            KeyCode::Char(' ') => match modal.focused {
                NetworkFocus::InputModel => {
                    modal.cycle_model();
                }
                NetworkFocus::InputType => {
                    modal.toggle_type();
                }
                NetworkFocus::InputTapIfname => {
                    modal.cycle_tap_device();
                }
                NetworkFocus::BtnAdd => {
                    modal.add_or_update_nic();
                }
                NetworkFocus::BtnDone => {
                    app.close_network_manager(true);
                }
                _ => {}
            },
            KeyCode::Backspace => match modal.focused {
                NetworkFocus::InputTapIfname => {
                    modal.input_tap_ifname.pop();
                }
                NetworkFocus::InputMac => {
                    modal.input_mac.pop();
                }
                NetworkFocus::NicsList => {
                    modal.delete_selected();
                }
                _ => {}
            },
            KeyCode::Char(c) => match modal.focused {
                NetworkFocus::InputTapIfname
                    if modal.input_tap_ifname.len() < 15
                        && (c.is_alphanumeric() || c == '-' || c == '_') =>
                {
                    modal.input_tap_ifname.push(c);
                }
                NetworkFocus::InputMac if modal.input_mac.len() < 17 => {
                    modal.input_mac.push(c);
                }
                NetworkFocus::NicsList => {
                    if c == 'a' || c == 'A' || c == '+' {
                        modal.jump_to_add_new();
                    } else if c == 'e' || c == 'E' {
                        modal.load_selected_for_editing();
                    } else if c == 'd' || c == 'D' {
                        modal.delete_selected();
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

async fn handle_nic_toggle_popup_keys(app: &mut App, key: KeyEvent) {
    let nic_count = if let Some(vm) = app.vms.get(app.selected_index) {
        vm.config.networks.len()
    } else {
        0
    };

    if nic_count == 0 {
        app.active_view = ActiveView::FleetDashboard;
        return;
    }

    match key.code {
        KeyCode::Esc => {
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.nic_popup_selected = (app.nic_popup_selected + 1) % nic_count;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if app.nic_popup_selected == 0 {
                app.nic_popup_selected = nic_count - 1;
            } else {
                app.nic_popup_selected -= 1;
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            let selected_nic = app.nic_popup_selected;
            app.active_view = ActiveView::FleetDashboard;
            app.toggle_specific_nic(selected_nic).await;
        }
        _ => {}
    }
}

async fn handle_command_inspect_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc
        | KeyCode::Char('o')
        | KeyCode::Char('O')
        | KeyCode::Char('q')
        | KeyCode::Char('Q')
        | KeyCode::Enter => {
            app.cmd_inspect_scroll = 0;
            app.active_view = ActiveView::FleetDashboard;
        }
        KeyCode::Down | KeyCode::PageDown | KeyCode::Char('j') => {
            app.cmd_inspect_scroll = app.cmd_inspect_scroll.saturating_add(2);
        }
        KeyCode::Up | KeyCode::PageUp | KeyCode::Char('k') => {
            app.cmd_inspect_scroll = app.cmd_inspect_scroll.saturating_sub(2);
        }
        _ => {}
    }
}
