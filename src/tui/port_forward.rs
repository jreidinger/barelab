use crate::config::PortForward;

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
    pub selected_rule_index: usize,
    pub focused: PfFocus,
    pub input_proto: String,
    pub input_host: String,
    pub input_guest: String,
    pub error_message: Option<String>,
}

impl PortForwardModal {
    pub fn new(initial_rules: Vec<PortForward>) -> Self {
        Self {
            rules: initial_rules,
            selected_rule_index: 0,
            focused: PfFocus::RulesList,
            input_proto: "tcp".to_string(),
            input_host: "8080".to_string(),
            input_guest: "80".to_string(),
            error_message: None,
        }
    }

    pub fn add_preset(&mut self, proto: &str, host: u16, guest: u16) {
        if !self
            .rules
            .iter()
            .any(|r| r.host == host && r.proto == proto)
        {
            self.rules.push(PortForward {
                host,
                guest,
                proto: proto.to_string(),
            });
            self.selected_rule_index = self.rules.len() - 1;
            self.error_message = None;
        } else {
            self.error_message = Some(format!("Host port {} is already forwarded.", host));
        }
    }

    pub fn delete_selected(&mut self) {
        if !self.rules.is_empty() && self.selected_rule_index < self.rules.len() {
            self.rules.remove(self.selected_rule_index);
            if self.selected_rule_index >= self.rules.len() && !self.rules.is_empty() {
                self.selected_rule_index = self.rules.len() - 1;
            }
        }
    }

    pub fn select_next_rule(&mut self) {
        if !self.rules.is_empty() {
            self.selected_rule_index = (self.selected_rule_index + 1) % self.rules.len();
        }
    }

    pub fn select_prev_rule(&mut self) {
        if !self.rules.is_empty() {
            if self.selected_rule_index == 0 {
                self.selected_rule_index = self.rules.len() - 1;
            } else {
                self.selected_rule_index -= 1;
            }
        }
    }

    pub fn toggle_proto(&mut self) {
        self.input_proto = match self.input_proto.as_str() {
            "tcp" => "udp".to_string(),
            _ => "tcp".to_string(),
        };
    }

    pub fn add_custom_rule(&mut self) -> bool {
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

        let proto = self.input_proto.to_lowercase();
        if self
            .rules
            .iter()
            .any(|r| r.host == host && r.proto == proto)
        {
            self.error_message = Some(format!("Host port {} is already mapped", host));
            return false;
        }

        self.rules.push(PortForward { host, guest, proto });
        self.selected_rule_index = self.rules.len() - 1;
        self.error_message = None;
        self.input_host.clear();
        self.input_guest.clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_port_forward_presets_and_delete() {
        let mut modal = PortForwardModal::new(vec![]);
        assert!(modal.rules.is_empty());

        modal.add_preset("tcp", 2222, 22);
        assert_eq!(modal.rules.len(), 1);
        assert_eq!(modal.rules[0].host, 2222);

        // Duplicate host port fails
        modal.add_preset("tcp", 2222, 22);
        assert_eq!(modal.rules.len(), 1);
        assert!(modal.error_message.is_some());

        // Delete rule
        modal.delete_selected();
        assert!(modal.rules.is_empty());
    }

    #[test]
    fn test_port_forward_custom_rule() {
        let mut modal = PortForwardModal::new(vec![]);
        modal.input_proto = "udp".to_string();
        modal.input_host = "5353".to_string();
        modal.input_guest = "53".to_string();
        assert!(modal.add_custom_rule());
        assert_eq!(modal.rules.len(), 1);
        assert_eq!(modal.rules[0].proto, "udp");
        assert_eq!(modal.rules[0].host, 5353);
        assert_eq!(modal.rules[0].guest, 53);

        // Forward another host port to the same guest port
        modal.input_host = "5354".to_string();
        modal.input_guest = "53".to_string();
        assert!(modal.add_custom_rule());
        assert_eq!(modal.rules.len(), 2);
        assert_eq!(modal.rules[1].host, 5354);
        assert_eq!(modal.rules[1].guest, 53);
    }
}
