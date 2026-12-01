use std::fs;

pub fn host_cpu_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

pub fn host_total_memory_mib() -> Option<u64> {
    if let Ok(content) = fs::read_to_string("/proc/meminfo") {
        for line in content.lines() {
            if line.starts_with("MemTotal:") {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 {
                    if let Ok(kb) = parts[1].parse::<u64>() {
                        return Some(kb / 1024);
                    }
                }
            }
        }
    }
    None
}

pub fn list_host_tap_devices() -> Vec<String> {
    let mut taps = Vec::new();

    // 1. Check /sys/class/net
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let tun_flags = entry.path().join("tun_flags");
            if tun_flags.exists() || name.starts_with("tap") {
                taps.push(name);
            }
        }
    }

    // 2. Fallback: try `ip tuntap list`
    if taps.is_empty() {
        for ip_cmd in &["ip", "/sbin/ip", "/usr/sbin/ip"] {
            if let Ok(output) = std::process::Command::new(ip_cmd)
                .args(["tuntap", "list"])
                .output()
            {
                if output.status.success() {
                    let text = String::from_utf8_lossy(&output.stdout);
                    for line in text.lines() {
                        if let Some(ifname) = line.split(':').next() {
                            let ifname = ifname.trim().to_string();
                            if !ifname.is_empty() && !taps.contains(&ifname) {
                                taps.push(ifname);
                            }
                        }
                    }
                }
            }
        }
    }

    taps.sort();
    taps.dedup();
    if taps.is_empty() {
        taps.push("tap0".to_string());
    }
    taps
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceIpInfo {
    pub ip: String,
    pub prefix_len: u8,
}

pub fn parse_ipv4_from_addr_output(text: &str) -> Option<InterfaceIpInfo> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("inet ") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let cidr = parts[1];
                let mut split = cidr.split('/');
                if let (Some(ip_str), Some(prefix_str)) = (split.next(), split.next()) {
                    if let Ok(prefix) = prefix_str.parse::<u8>() {
                        return Some(InterfaceIpInfo {
                            ip: ip_str.to_string(),
                            prefix_len: prefix,
                        });
                    }
                }
            }
        }
    }
    None
}

pub fn get_interface_ipv4(ifname: &str) -> Option<InterfaceIpInfo> {
    for ip_cmd in &["ip", "/sbin/ip", "/usr/sbin/ip"] {
        if let Ok(output) = std::process::Command::new(ip_cmd)
            .args(["-4", "addr", "show", "dev", ifname])
            .output()
        {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                if let Some(info) = parse_ipv4_from_addr_output(&text) {
                    return Some(info);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_cpu_cores_nonzero() {
        assert!(host_cpu_cores() >= 1);
    }

    #[test]
    fn test_parse_ip_addr_output() {
        let sample = "69: tap0: <NO-CARRIER,BROADCAST,MULTICAST,UP> mtu 1500 qdisc pfifo_fast state DOWN group default qlen 1000\n    link/ether de:29:c2:61:ef:21 brd ff:ff:ff:ff:ff:ff\n    inet 192.168.100.1/24 scope global tap0\n       valid_lft forever preferred_lft forever\n";
        let info = parse_ipv4_from_addr_output(sample);
        assert_eq!(
            info,
            Some(InterfaceIpInfo {
                ip: "192.168.100.1".to_string(),
                prefix_len: 24,
            })
        );
    }

    #[test]
    fn test_list_host_tap_devices_not_empty() {
        let taps = list_host_tap_devices();
        assert!(!taps.is_empty());
    }
}
