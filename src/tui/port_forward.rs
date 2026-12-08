use crate::config::{MachineConfig, PortForward, Protocol};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PfFocus {
    RulesList,
    InputProto,
    InputHost,
    InputGuest,
    BtnAdd,
    BtnDone,
}

impl PfFocus {
    pub fn all() -> &'static [PfFocus] {
        &[
            PfFocus::RulesList,
            PfFocus::InputProto,
            PfFocus::InputHost,
            PfFocus::InputGuest,
            PfFocus::BtnAdd,
            PfFocus::BtnDone,
        ]
    }

    pub fn next(&self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|f| f == self).unwrap_or(0);
        all[(idx + 1) % all.len()]
    }

    pub fn prev(&self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|f| f == self).unwrap_or(0);
        if idx == 0 {
            all[all.len() - 1]
        } else {
            all[idx - 1]
        }
    }
}

pub struct PortForwardModal {
    pub rules: Vec<PortForward>,
    pub other_machines: Vec<MachineConfig>,
    pub selected_rule_index: usize,
    pub editing_rule_index: Option<usize>,
    pub focused: PfFocus,
    pub input_proto: Protocol,
    pub input_host: String,
    pub input_guest: String,
    pub error_message: Option<String>,
    pub preset_ssh: u16,
    pub preset_http: u16,
    pub preset_https: u16,
}

impl PortForwardModal {
    pub fn new(initial_rules: Vec<PortForward>, other_machines: Vec<MachineConfig>) -> Self {
        let mut modal = Self {
            rules: initial_rules,
            other_machines,
            selected_rule_index: 0,
            editing_rule_index: None,
            focused: PfFocus::RulesList,
            input_proto: Protocol::Tcp,
            input_host: "8080".to_string(),
            input_guest: "80".to_string(),
            error_message: None,
            preset_ssh: 2222,
            preset_http: 8080,
            preset_https: 8443,
        };
        modal.refresh_presets();
        modal.sync_form_to_selection();
        modal
    }

    pub fn refresh_presets(&mut self) {
        self.preset_ssh = self.find_next_available_host_port(2222, Protocol::Tcp);
        self.preset_http = self.find_next_available_host_port(8080, Protocol::Tcp);
        self.preset_https = self.find_next_available_host_port(8443, Protocol::Tcp);
    }

    pub fn total_rows(&self) -> usize {
        self.rules.len() + 1
    }

    pub fn sync_form_to_selection(&mut self) {
        if self.selected_rule_index < self.rules.len() {
            let r = &self.rules[self.selected_rule_index];
            self.editing_rule_index = Some(self.selected_rule_index);
            self.input_proto = r.proto;
            self.input_host = r.host.to_string();
            self.input_guest = r.guest.to_string();
        } else {
            self.editing_rule_index = None;
            self.input_proto = Protocol::Tcp;
            self.input_host.clear();
            self.input_guest.clear();
        }
        self.error_message = None;
    }

    pub fn jump_to_add_new(&mut self) {
        self.selected_rule_index = self.rules.len();
        self.sync_form_to_selection();
        self.focused = PfFocus::InputHost;
    }

    pub fn load_selected_for_editing(&mut self) {
        self.sync_form_to_selection();
        self.focused = PfFocus::InputHost;
    }

    pub fn find_next_available_host_port(&self, start: u16, proto: Protocol) -> u16 {
        let mut candidate = start;
        loop {
            let in_this_vm = self.rules.iter().enumerate().any(|(i, r)| {
                Some(i) != self.editing_rule_index && r.host == candidate && r.proto == proto
            });

            let in_other_vm = self.other_machines.iter().any(|m| {
                m.has_user_nat_network()
                    && m.port_forwards
                        .iter()
                        .any(|pf| pf.host == candidate && pf.proto == proto)
            });

            let host_bound = if proto == Protocol::Tcp {
                crate::system::tcp_port_in_use(candidate)
            } else {
                false
            };

            if !in_this_vm && !in_other_vm && !host_bound {
                return candidate;
            }

            candidate = candidate.saturating_add(1);
            if candidate >= start.saturating_add(100) {
                return start;
            }
        }
    }

    pub fn host_port_conflict_warning(&self, port: u16, proto: Protocol) -> Option<String> {
        for (i, r) in self.rules.iter().enumerate() {
            if Some(i) != self.editing_rule_index && r.host == port && r.proto == proto {
                return Some(format!("Host port {} is already mapped in this VM", port));
            }
        }

        for m in &self.other_machines {
            if !m.has_user_nat_network() {
                continue;
            }
            for pf in &m.port_forwards {
                if pf.host == port && pf.proto == proto {
                    return Some(format!(
                        "Host port {} is already used by VM '{}'",
                        port, m.name
                    ));
                }
            }
        }

        if proto == Protocol::Tcp && crate::system::tcp_port_in_use(port) {
            return Some(format!("Host port {} is already in use on host", port));
        }

        None
    }

    pub fn current_host_warning(&self) -> Option<String> {
        if let Ok(h) = self.input_host.trim().parse::<u16>() {
            if h > 0 {
                return self.host_port_conflict_warning(h, self.input_proto);
            }
        }
        None
    }

    pub fn add_preset(&mut self, proto: Protocol, base_host: u16, guest: u16) {
        let host = self.find_next_available_host_port(base_host, proto);
        self.rules.push(PortForward { host, guest, proto });
        self.selected_rule_index = self.rules.len();
        self.refresh_presets();
        self.sync_form_to_selection();
        self.error_message = None;
    }

    pub fn delete_selected(&mut self) {
        if !self.rules.is_empty() && self.selected_rule_index < self.rules.len() {
            self.rules.remove(self.selected_rule_index);
            if self.selected_rule_index >= self.rules.len() && !self.rules.is_empty() {
                self.selected_rule_index = self.rules.len() - 1;
            }
            self.refresh_presets();
            self.sync_form_to_selection();
        }
    }

    pub fn select_next_rule(&mut self) {
        let total = self.total_rows();
        if total > 0 {
            self.selected_rule_index = (self.selected_rule_index + 1) % total;
            self.sync_form_to_selection();
        }
    }

    pub fn select_prev_rule(&mut self) {
        let total = self.total_rows();
        if total > 0 {
            if self.selected_rule_index == 0 {
                self.selected_rule_index = total - 1;
            } else {
                self.selected_rule_index -= 1;
            }
            self.sync_form_to_selection();
        }
    }

    pub fn toggle_proto(&mut self) {
        self.input_proto = self.input_proto.toggle();
    }

    pub fn add_or_update_rule(&mut self) -> bool {
        let host: u16 = match self.input_host.trim().parse() {
            Ok(h) if h > 0 => h,
            _ => {
                self.error_message = Some("Host port must be between 1 and 65535".to_string());
                return false;
            }
        };

        let guest: u16 = match self.input_guest.trim().parse() {
            Ok(g) if g > 0 => g,
            _ => {
                self.error_message = Some("Guest port must be between 1 and 65535".to_string());
                return false;
            }
        };

        let proto = self.input_proto;
        if let Some(warn) = self.host_port_conflict_warning(host, proto) {
            self.error_message = Some(warn);
            return false;
        }

        let rule = PortForward { host, guest, proto };
        if let Some(idx) = self.editing_rule_index {
            if idx < self.rules.len() {
                self.rules[idx] = rule;
                self.selected_rule_index = idx;
            } else {
                self.rules.push(rule);
                self.selected_rule_index = self.rules.len();
            }
        } else {
            self.rules.push(rule);
            self.selected_rule_index = self.rules.len();
        }

        self.refresh_presets();
        self.sync_form_to_selection();
        self.focused = PfFocus::RulesList;
        self.error_message = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_port_forward_presets_and_delete() {
        let mut modal = PortForwardModal::new(vec![], vec![]);
        assert!(modal.rules.is_empty());

        // Preset SSH (2222)
        modal.add_preset(crate::config::Protocol::Tcp, 2222, 22);
        assert_eq!(modal.rules.len(), 1);
        assert_eq!(modal.rules[0].host, 2222);

        // Next SSH preset call auto-picks next free port (2223)
        modal.add_preset(crate::config::Protocol::Tcp, 2222, 22);
        assert_eq!(modal.rules.len(), 2);
        assert_eq!(modal.rules[1].host, 2223);

        // HTTP preset auto-allocation (8080, then 8081)
        modal.add_preset(crate::config::Protocol::Tcp, 8080, 80);
        assert_eq!(modal.rules.len(), 3);
        assert_eq!(modal.rules[2].host, 8080);

        modal.add_preset(crate::config::Protocol::Tcp, 8080, 80);
        assert_eq!(modal.rules.len(), 4);
        assert_eq!(modal.rules[3].host, 8081);

        // Delete rule
        modal.selected_rule_index = 0;
        modal.delete_selected();
        assert_eq!(modal.rules.len(), 3);
    }

    #[test]
    fn test_port_forward_custom_rule() {
        let mut modal = PortForwardModal::new(vec![], vec![]);
        modal.input_proto = Protocol::Udp;
        modal.input_host = "5353".to_string();
        modal.input_guest = "53".to_string();
        assert!(modal.add_or_update_rule());
        assert_eq!(modal.rules.len(), 1);
        assert_eq!(modal.rules[0].proto, Protocol::Udp);
        assert_eq!(modal.rules[0].host, 5353);
        assert_eq!(modal.rules[0].guest, 53);

        // Forward another host port to the same guest port
        modal.input_host = "5354".to_string();
        modal.input_guest = "53".to_string();
        assert!(modal.add_or_update_rule());
        assert_eq!(modal.rules.len(), 2);
        assert_eq!(modal.rules[1].host, 5354);
        assert_eq!(modal.rules[1].guest, 53);

        // Attempting to add duplicate host port fails with conflict warning
        modal.input_host = "5354".to_string();
        modal.input_guest = "80".to_string();
        assert!(!modal.add_or_update_rule());
        assert!(modal.error_message.is_some());
    }

    #[test]
    fn test_port_forward_edit_rule_in_place() {
        let mut modal = PortForwardModal::new(
            vec![PortForward {
                host: 2222,
                guest: 22,
                proto: Protocol::Tcp,
            }],
            vec![],
        );
        assert_eq!(modal.rules.len(), 1);
        assert_eq!(modal.total_rows(), 2);

        // Edit rule 0 from 2222 to 2223
        modal.selected_rule_index = 0;
        modal.load_selected_for_editing();
        assert_eq!(modal.editing_rule_index, Some(0));
        assert_eq!(modal.input_host, "2222");

        modal.input_host = "2223".to_string();
        assert!(modal.add_or_update_rule());

        assert_eq!(modal.rules.len(), 1);
        assert_eq!(modal.rules[0].host, 2223);
        assert_eq!(modal.rules[0].guest, 22);

        // Jump to add new
        modal.jump_to_add_new();
        assert_eq!(modal.selected_rule_index, 1);
        assert_eq!(modal.editing_rule_index, None);
    }
}
