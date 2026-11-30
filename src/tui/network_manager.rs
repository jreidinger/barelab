use crate::config::{NetworkConfig, NetworkType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkFocus {
    NicsList,
    InputModel,
    InputType,
    InputMac,
    BtnAdd,
    BtnDone,
}

impl NetworkFocus {
    pub fn all() -> &'static [NetworkFocus] {
        &[
            NetworkFocus::NicsList,
            NetworkFocus::InputModel,
            NetworkFocus::InputType,
            NetworkFocus::InputMac,
            NetworkFocus::BtnAdd,
            NetworkFocus::BtnDone,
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

pub struct NetworkManagerModal {
    pub networks: Vec<NetworkConfig>,
    pub selected_nic_index: usize,
    pub editing_nic_index: Option<usize>,
    pub focused: NetworkFocus,

    pub input_model: String,
    pub input_type: NetworkType,
    pub input_mac: String,

    pub error_message: Option<String>,
}

impl NetworkManagerModal {
    pub fn new(initial_networks: Vec<NetworkConfig>) -> Self {
        Self {
            networks: initial_networks,
            selected_nic_index: 0,
            editing_nic_index: None,
            focused: NetworkFocus::NicsList,

            input_model: "virtio-net-pci".to_string(),
            input_type: NetworkType::User,
            input_mac: String::new(),

            error_message: None,
        }
    }

    pub fn load_selected_for_editing(&mut self) {
        if let Some(nic) = self.networks.get(self.selected_nic_index) {
            self.editing_nic_index = Some(self.selected_nic_index);
            self.input_model = nic.model.clone();
            self.input_type = nic.network_type.clone();
            self.input_mac = nic.mac.clone().unwrap_or_default();
            self.focused = NetworkFocus::InputModel;
            self.error_message = None;
        }
    }

    pub fn select_next_nic(&mut self) {
        if !self.networks.is_empty() {
            self.selected_nic_index = (self.selected_nic_index + 1) % self.networks.len();
        }
    }

    pub fn select_prev_nic(&mut self) {
        if !self.networks.is_empty() {
            if self.selected_nic_index == 0 {
                self.selected_nic_index = self.networks.len() - 1;
            } else {
                self.selected_nic_index -= 1;
            }
        }
    }

    pub fn delete_selected(&mut self) {
        if !self.networks.is_empty() && self.selected_nic_index < self.networks.len() {
            if self.editing_nic_index == Some(self.selected_nic_index) {
                self.editing_nic_index = None;
            }
            self.networks.remove(self.selected_nic_index);
            if self.selected_nic_index >= self.networks.len() && !self.networks.is_empty() {
                self.selected_nic_index = self.networks.len() - 1;
            }
        }
    }

    pub fn cycle_model(&mut self) {
        let models = ["virtio-net-pci", "e1000e", "e1000", "rtl8139", "vmxnet3"];
        let cur_idx = models
            .iter()
            .position(|&m| m == self.input_model)
            .unwrap_or(0);
        self.input_model = models[(cur_idx + 1) % models.len()].to_string();
    }

    pub fn toggle_type(&mut self) {
        self.input_type = match self.input_type {
            NetworkType::User => NetworkType::Isolated,
            NetworkType::Isolated => NetworkType::User,
        };
    }

    pub fn add_or_update_nic(&mut self) -> bool {
        let mac_opt = if self.input_mac.trim().is_empty() {
            None
        } else {
            Some(self.input_mac.trim().to_string())
        };

        let nic = NetworkConfig {
            enabled: true,
            network_type: self.input_type.clone(),
            mac: mac_opt,
            model: self.input_model.clone(),
        };

        if let Some(idx) = self.editing_nic_index {
            if idx < self.networks.len() {
                self.networks[idx] = nic;
                self.selected_nic_index = idx;
            } else {
                self.networks.push(nic);
                self.selected_nic_index = self.networks.len() - 1;
            }
        } else {
            self.networks.push(nic);
            self.selected_nic_index = self.networks.len() - 1;
        }

        self.editing_nic_index = None;
        self.error_message = None;

        self.input_mac.clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_network_manager_edit_nic() {
        let mut modal = NetworkManagerModal::new(vec![
            NetworkConfig {
                enabled: true,
                network_type: NetworkType::User,
                mac: None,
                model: "virtio-net-pci".to_string(),
            },
            NetworkConfig {
                enabled: true,
                network_type: NetworkType::User,
                mac: None,
                model: "e1000e".to_string(),
            },
        ]);

        assert_eq!(modal.networks.len(), 2);

        // Edit second NIC
        modal.selected_nic_index = 1;
        modal.load_selected_for_editing();
        assert_eq!(modal.editing_nic_index, Some(1));
        assert_eq!(modal.input_model, "e1000e");

        modal.input_model = "rtl8139".to_string();
        modal.input_type = NetworkType::Isolated;
        assert!(modal.add_or_update_nic());

        assert_eq!(modal.networks.len(), 2);
        assert_eq!(modal.networks[1].model, "rtl8139");
        assert_eq!(modal.networks[1].network_type, NetworkType::Isolated);
        assert_eq!(modal.editing_nic_index, None);
    }
}
