use std::collections::HashMap;
use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant};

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

/// Names of TAP interfaces visible on the host (cheap sysfs scan, no process spawn).
/// Falls back to `tap0` so the UI always has a sensible default to offer.
pub fn list_host_tap_devices() -> Vec<String> {
    let mut taps = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.path().join("tun_flags").exists() || name.starts_with("tap") {
                taps.push(name);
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

/// True if a network interface with `ifname` exists on the host according to sysfs.
pub fn interface_exists(ifname: &str) -> bool {
    !ifname.is_empty()
        && !ifname.contains('/')
        && !ifname.contains('\\')
        && std::path::Path::new("/sys/class/net").join(ifname).exists()
}

const PORT_PROBE_TTL: Duration = Duration::from_secs(2);

/// True if something already listens on 127.0.0.1:`port` (TCP). Results are cached
/// for a couple of seconds because the forms call this on every frame.
pub fn tcp_port_in_use(port: u16) -> bool {
    // Unit tests must not depend on what happens to listen on the developer's
    // machine (e.g. a running VM forwarding 2222); they test the conflict logic.
    if cfg!(test) {
        return false;
    }
    static CACHE: Mutex<Option<HashMap<u16, (Instant, bool)>>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap();
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some(&(at, in_use)) = cache.get(&port) {
        if at.elapsed() < PORT_PROBE_TTL {
            return in_use;
        }
    }
    let in_use = std::net::TcpListener::bind(("127.0.0.1", port)).is_err();
    cache.insert(port, (Instant::now(), in_use));
    in_use
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceIpInfo {
    pub ip: String,
    pub prefix_len: u8,
}

/// Parse `ip -4 -o addr show` output into the first IPv4 address of each interface.
/// Lines look like: `2: eth0    inet 192.168.1.5/24 brd 192.168.1.255 scope global eth0\ ...`
pub fn parse_ipv4_oneline_output(text: &str) -> HashMap<String, InterfaceIpInfo> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(_idx), Some(ifname), Some("inet"), Some(cidr)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some((ip, prefix)) = cidr.split_once('/') else {
            continue;
        };
        let Ok(prefix_len) = prefix.parse::<u8>() else {
            continue;
        };
        let ifname = ifname.split('@').next().unwrap_or(ifname).to_string();
        map.entry(ifname).or_insert(InterfaceIpInfo {
            ip: ip.to_string(),
            prefix_len,
        });
    }
    map
}

/// Blocking: spawns `ip`. Must only be called from a background/blocking context,
/// never from the render path.
pub fn query_host_ipv4() -> HashMap<String, InterfaceIpInfo> {
    for ip_cmd in ["ip", "/sbin/ip", "/usr/sbin/ip"] {
        if let Ok(output) = std::process::Command::new(ip_cmd)
            .args(["-4", "-o", "addr", "show"])
            .output()
        {
            if output.status.success() {
                return parse_ipv4_oneline_output(&String::from_utf8_lossy(&output.stdout));
            }
        }
    }
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_cpu_cores_nonzero() {
        assert!(host_cpu_cores() >= 1);
    }

    #[test]
    fn test_parse_ip_oneline_output() {
        let sample = "1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever preferred_lft forever\n\
69: tap0    inet 192.168.100.1/24 scope global tap0\\       valid_lft forever preferred_lft forever\n\
69: tap0    inet 10.9.9.9/16 scope global secondary tap0\\       valid_lft forever\n\
7: veth1@if6    inet 172.17.0.1/16 brd 172.17.255.255 scope global veth1\n\
garbage line\n";
        let m = parse_ipv4_oneline_output(sample);
        assert_eq!(m.len(), 3);
        assert_eq!(
            m["tap0"],
            InterfaceIpInfo {
                ip: "192.168.100.1".into(),
                prefix_len: 24
            }
        );
        assert_eq!(m["veth1"].ip, "172.17.0.1");
    }

    #[test]
    fn test_list_host_tap_devices_not_empty() {
        let taps = list_host_tap_devices();
        assert!(!taps.is_empty());
    }

    #[test]
    fn test_interface_exists() {
        assert!(interface_exists("lo"));
        assert!(!interface_exists("nonexistent_tap_xyz"));
        assert!(!interface_exists(""));
        assert!(!interface_exists("../../etc/passwd"));
        assert!(!interface_exists("..\\..\\etc\\passwd"));
    }
}
