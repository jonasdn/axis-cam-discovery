use std::fs;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

/// Axis Communications AB's registered IEEE MAC OUI blocks (source:
/// IEEE public OUI registry). Devices with a MAC in one of these blocks
/// are Axis hardware regardless of whether any discovery protocol is
/// enabled on them.
const AXIS_OUI_PREFIXES: &[[u8; 3]] = &[
    [0x00, 0x40, 0x8c],
    [0xac, 0xcc, 0x8e],
    [0xb8, 0xa4, 0x4f],
    [0xe8, 0x27, 0x25],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacAddr(pub [u8; 6]);

impl MacAddr {
    fn parse(text: &str) -> Option<Self> {
        let mut bytes = [0u8; 6];
        let mut parts = text.split(':');
        for byte in bytes.iter_mut() {
            *byte = u8::from_str_radix(parts.next()?, 16).ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        Some(MacAddr(bytes))
    }

    fn is_axis(&self) -> bool {
        AXIS_OUI_PREFIXES
            .iter()
            .any(|prefix| self.0[..3] == *prefix)
    }
}

impl std::fmt::Display for MacAddr {
    /// Colon-less uppercase hex, matching the format Axis devices use for
    /// their own serial number field (e.g. in SSDP/mDNS-advertised names),
    /// so MACs compare equal across all discovery sources.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02X}")?;
        }
        Ok(())
    }
}

/// A host found to have an Axis MAC address via the local ARP table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArpEntry {
    pub ip: Ipv4Addr,
    pub mac: MacAddr,
}

/// Every host address in an IPv4 subnet, excluding the network and
/// broadcast addresses for prefix lengths shorter than /31.
fn hosts_in_subnet(network: Ipv4Addr, prefix_len: u8) -> Vec<Ipv4Addr> {
    if !(1..=30).contains(&prefix_len) {
        return Vec::new();
    }
    let mask = u32::MAX << (32 - prefix_len);
    let base = u32::from(network) & mask;
    let host_count = 1u32 << (32 - prefix_len);
    (1..host_count - 1)
        .map(|offset| Ipv4Addr::from(base + offset))
        .collect()
}

/// Interface name prefixes for virtual networks (container bridges, VPNs,
/// VMs) that are never where an Axis camera lives, and which are commonly
/// huge (e.g. Docker's default /16 bridges) — sweeping them would make
/// discovery take forever for no benefit.
const VIRTUAL_IFACE_PREFIXES: &[&str] = &["docker", "br-", "veth", "virbr", "tun", "tap"];

/// Every locally-configured IPv4 subnet worth sweeping: real, non-loopback,
/// non-virtual interfaces, capped at /20 (4094 hosts) so a sweep always
/// finishes in a reasonable time even on an unusually large flat LAN.
pub fn local_ipv4_subnets() -> Vec<(Ipv4Addr, u8)> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };

    interfaces
        .into_iter()
        .filter(|iface| !iface.is_loopback())
        .filter(|iface| {
            !VIRTUAL_IFACE_PREFIXES
                .iter()
                .any(|prefix| iface.name.starts_with(prefix))
        })
        .filter_map(|iface| match iface.addr {
            if_addrs::IfAddr::V4(v4) => Some((v4.ip, v4.netmask)),
            _ => None,
        })
        .map(|(ip, netmask)| (ip, u32::from(netmask).count_ones() as u8))
        .filter(|(_, prefix_len)| (20..=30).contains(prefix_len))
        .collect()
}

/// Parses `/proc/net/arp`, keeping only complete entries with an Axis OUI.
fn read_axis_arp_entries() -> Vec<ArpEntry> {
    let Ok(contents) = fs::read_to_string("/proc/net/arp") else {
        return Vec::new();
    };

    contents
        .lines()
        .skip(1) // header row
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let ip: Ipv4Addr = fields.next()?.parse().ok()?;
            let _hw_type = fields.next()?;
            let flags = fields.next()?;
            let mac_field = fields.next()?;

            // ATF_COM (0x2) means the entry is resolved, not a placeholder.
            let flags = u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok()?;
            if flags & 0x2 == 0 {
                return None;
            }

            let mac = MacAddr::parse(mac_field)?;
            mac.is_axis().then_some(ArpEntry { ip, mac })
        })
        .collect()
}

/// Worker threads sharing the job of nudging ARP resolution for every
/// candidate host. A `send_to()` to a not-yet-cached neighbor can be slow
/// on some networks, so sends are spread across threads rather than done
/// one at a time.
const SWEEP_WORKERS: usize = 32;

/// Nudges the kernel into resolving ARP for every host in `hosts` by
/// sending a throwaway UDP datagram to each, in parallel across
/// `SWEEP_WORKERS` threads (no response is expected or read; the point is
/// purely to make the kernel emit an ARP request for each on-link
/// destination).
fn sweep_hosts(hosts: &[Ipv4Addr], socket: &UdpSocket) {
    let chunk_size = hosts.len().div_ceil(SWEEP_WORKERS).max(1);
    std::thread::scope(|scope| {
        for chunk in hosts.chunks(chunk_size) {
            scope.spawn(move || {
                for host in chunk {
                    let _ = socket.send_to(&[0u8], (*host, 9));
                }
            });
        }
    });
}

/// Sweeps every local IPv4 subnet for hosts with an Axis MAC address,
/// waiting `settle_time` for ARP replies to land before reading the table.
pub fn discover_axis_hosts(settle_time: Duration) -> Vec<ArpEntry> {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };

    let hosts: Vec<Ipv4Addr> = local_ipv4_subnets()
        .into_iter()
        .flat_map(|(network, prefix_len)| hosts_in_subnet(network, prefix_len))
        .collect();
    sweep_hosts(&hosts, &socket);

    std::thread::sleep(settle_time);
    read_axis_arp_entries()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_axis_oui_prefixes() {
        assert!(MacAddr::parse("AC:CC:8E:12:34:56").unwrap().is_axis());
        assert!(MacAddr::parse("b8:a4:4f:00:00:01").unwrap().is_axis());
        assert!(!MacAddr::parse("00:11:22:33:44:55").unwrap().is_axis());
    }

    #[test]
    fn rejects_malformed_mac() {
        assert!(MacAddr::parse("not-a-mac").is_none());
        assert!(MacAddr::parse("AC:CC:8E:12:34").is_none());
    }

    #[test]
    fn hosts_in_subnet_excludes_network_and_broadcast() {
        let hosts = hosts_in_subnet(Ipv4Addr::new(192, 168, 1, 0), 24);
        assert_eq!(hosts.len(), 254);
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 0)));
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 255)));
        assert!(hosts.contains(&Ipv4Addr::new(192, 168, 1, 1)));
        assert!(hosts.contains(&Ipv4Addr::new(192, 168, 1, 254)));
    }

    #[test]
    fn mac_display_is_colon_less_uppercase_hex() {
        let mac = MacAddr([0xac, 0xcc, 0x8e, 0x01, 0x02, 0x03]);
        assert_eq!(mac.to_string(), "ACCC8E010203");
    }
}
