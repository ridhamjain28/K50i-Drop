use crate::models::NetworkInterfaceInfo;
use std::net::{IpAddr, Ipv4Addr};

pub fn is_localhost_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

pub fn is_tailscale_ip(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

pub fn get_network_interfaces(port: u16, pair_token: &str) -> Vec<NetworkInterfaceInfo> {
    let Ok(addrs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };

    let mut list = Vec::new();
    for iface in addrs {
        let IpAddr::V4(v4) = iface.ip() else {
            continue;
        };
        if v4.is_loopback() {
            continue;
        }
        let octets = v4.octets();
        if octets[0] == 169 && octets[1] == 254 {
            continue;
        }

        let lower = iface.name.to_ascii_lowercase();
        let (kind, priority) = if is_tailscale_ip(v4) || lower.contains("tailscale") {
            ("Tailscale (Works anywhere)".to_string(), 1)
        } else if lower.contains("wi-fi") || lower.contains("wifi") || lower.contains("wlan") {
            ("Wi-Fi".to_string(), 0)
        } else if lower.contains("local area connection") || lower.contains("hotspot") {
            ("Hotspot / Direct".to_string(), 1)
        } else if lower.contains("vethernet")
            || lower.contains("wsl")
            || lower.contains("virtual")
            || lower.contains("vmware")
            || lower.contains("vbox")
            || lower.contains("hyper-v")
        {
            ("Virtual Adapter".to_string(), 4)
        } else {
            ("LAN / Wi-Fi".to_string(), 2)
        };

        let ip_str = v4.to_string();
        let url = format!("http://{}:{}", ip_str, port);
        let pair_url = format!("{}/pair?t={}", url, pair_token);

        list.push(NetworkInterfaceInfo {
            name: iface.name,
            ip: ip_str,
            kind,
            priority,
            url,
            pair_url,
        });
    }

    list.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.ip.cmp(&b.ip))
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv6Addr;

    #[test]
    fn detects_localhost_v4_v6_and_mapped() {
        assert!(is_localhost_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(is_localhost_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        let mapped: Ipv6Addr = "::ffff:127.0.0.1".parse().unwrap();
        assert!(is_localhost_ip(IpAddr::V6(mapped)));
        let remote: IpAddr = "192.168.1.44".parse().unwrap();
        assert!(!is_localhost_ip(remote));
    }

    #[test]
    fn detects_tailscale_cgnat_range() {
        assert!(is_tailscale_ip(Ipv4Addr::new(100, 100, 1, 2)));
        assert!(is_tailscale_ip(Ipv4Addr::new(100, 64, 0, 1)));
        assert!(is_tailscale_ip(Ipv4Addr::new(100, 127, 255, 254)));
        assert!(!is_tailscale_ip(Ipv4Addr::new(100, 63, 0, 1)));
        assert!(!is_tailscale_ip(Ipv4Addr::new(192, 168, 1, 1)));
    }
}
