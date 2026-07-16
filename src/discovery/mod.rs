mod arp;
mod description;
mod error;
mod mdns;
mod ssdp;

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A fully-resolved Axis device found on the network, ready for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub name: String,
    pub model: String,
    pub ip: IpAddr,
    pub mac: String,
    pub presentation_url: String,
}

/// Which discovery channel found a device, for the summary log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Source {
    Ssdp,
    Mdns,
    Arp,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Source::Ssdp => "ssdp",
            Source::Mdns => "mdns",
            Source::Arp => "arp",
        }
    }
}

/// Uppercase hex digits only, so MACs compare equal across discovery
/// sources regardless of their original formatting (colon-separated,
/// colon-less, mixed case).
fn normalize_mac(mac: &str) -> String {
    mac.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .flat_map(char::to_uppercase)
        .collect()
}

type Seen = Arc<Mutex<HashSet<String>>>;
type Counts = Arc<Mutex<HashMap<Source, (usize, usize)>>>;

/// Whether `mac` has already been reported by some source, without
/// recording anything. Used by the ARP phase to skip HTTP enrichment for
/// hosts a richer source already found.
fn already_seen(seen: &Seen, mac: &str) -> bool {
    seen.lock().unwrap().contains(&normalize_mac(mac))
}

/// Records a sighting of `mac` from `source`: bumps its raw count always,
/// and its "new" count the first time any source reports that MAC.
fn record(seen: &Seen, counts: &Counts, source: Source, mac: &str) {
    let is_new = seen.lock().unwrap().insert(normalize_mac(mac));
    let mut counts = counts.lock().unwrap();
    let entry = counts.entry(source).or_insert((0, 0));
    entry.0 += 1;
    if is_new {
        entry.1 += 1;
    }
}

/// Broadcasts/multicasts an SSDP search for Axis devices and, for each
/// reply, fetches and parses its UPnP description, sending the result
/// immediately. Devices whose description can't be fetched/parsed are
/// logged and skipped rather than failing the whole scan.
fn discover_via_ssdp(
    timeout: Duration,
    sender: &async_channel::Sender<DiscoveredDevice>,
    seen: &Seen,
    counts: &Counts,
) {
    let result = ssdp::discover_raw(timeout, |reply| match description::fetch_description(&reply.location) {
        Ok(desc) => {
            record(seen, counts, Source::Ssdp, &desc.mac_address);
            let device = DiscoveredDevice {
                name: desc.friendly_name.unwrap_or_else(|| desc.model_number.clone()),
                model: desc.model_number,
                ip: reply.source_addr.ip(),
                mac: desc.mac_address,
                presentation_url: desc.presentation_url,
            };
            let _ = sender.send_blocking(device);
        }
        Err(e) => {
            eprintln!(
                "axis-cam-finder: skipping SSDP device at {}: {e}",
                reply.source_addr
            );
        }
    });

    if let Err(e) = result {
        eprintln!("axis-cam-finder: SSDP discovery failed: {e}");
    }
}

/// Browses Axis's mDNS/Bonjour service types, sending each resolved device
/// immediately. Per Axis's own AXIS OS Hardening Guide, this stays enabled
/// by default on firmware where SSDP is not, making it the most reliable
/// channel in practice.
fn discover_via_mdns(
    timeout: Duration,
    sender: &async_channel::Sender<DiscoveredDevice>,
    seen: &Seen,
    counts: &Counts,
) {
    mdns::discover(timeout, |d| {
        record(seen, counts, Source::Mdns, &d.mac);
        let presentation_url = if d.port == 80 {
            format!("http://{}/", d.ip)
        } else {
            format!("http://{}:{}/", d.ip, d.port)
        };
        let device = DiscoveredDevice {
            name: d.name,
            model: d.model,
            ip: IpAddr::V4(d.ip),
            mac: d.mac,
            presentation_url,
        };
        let _ = sender.send_blocking(device);
    });
}

/// Best-effort enrichment for a bare ARP/OUI hit: try the same UPnP
/// description endpoint SSDP devices serve, and fall back to a bare entry
/// (IP + MAC only, default web root as the URL) if it's not there.
fn describe_arp_entry(entry: arp::ArpEntry) -> DiscoveredDevice {
    let location = format!("http://{}/rootDescription.xml", entry.ip);
    match description::fetch_description(&location) {
        Ok(desc) => DiscoveredDevice {
            name: desc.friendly_name.unwrap_or_else(|| desc.model_number.clone()),
            model: desc.model_number,
            ip: IpAddr::V4(entry.ip),
            mac: entry.mac.to_string(),
            presentation_url: desc.presentation_url,
        },
        Err(_) => DiscoveredDevice {
            name: format!("Axis device ({})", entry.mac),
            model: String::new(),
            ip: IpAddr::V4(entry.ip),
            mac: entry.mac.to_string(),
            presentation_url: format!("http://{}/", entry.ip),
        },
    }
}

/// Sweeps local subnets for hosts with an Axis MAC (see `arp` module). The
/// sweep itself is fast, but we wait until `settle_deadline` (the same
/// deadline SSDP/mDNS run to) before enriching any host, and skip hosts a
/// richer source already found by then, to avoid wasting an HTTP round-trip
/// re-describing a device mDNS/SSDP already resolved.
fn discover_via_arp(
    sender: &async_channel::Sender<DiscoveredDevice>,
    seen: &Seen,
    counts: &Counts,
    settle_deadline: Instant,
) {
    let entries = arp::discover_axis_hosts(Duration::from_secs(2));

    if let Some(remaining) = settle_deadline.checked_duration_since(Instant::now()) {
        std::thread::sleep(remaining);
    }

    let to_enrich = entries
        .into_iter()
        .filter(|entry| !already_seen(seen, &entry.mac.to_string()));

    std::thread::scope(|scope| {
        for entry in to_enrich {
            let sender = sender.clone();
            scope.spawn(move || {
                let device = describe_arp_entry(entry);
                record(seen, counts, Source::Arp, &device.mac);
                let _ = sender.send_blocking(device);
            });
        }
    });
}

/// Runs SSDP, mDNS, and an ARP/MAC-OUI sweep concurrently, sending each
/// discovered device to `sender` as soon as it's found (deduplicated by
/// MAC across all three sources) rather than waiting for the whole scan to
/// finish. Drops `sender` on return, closing the channel.
pub fn run_discovery(timeout: Duration, sender: async_channel::Sender<DiscoveredDevice>) {
    let start = Instant::now();
    let deadline = start + timeout;
    eprintln!("axis-cam-finder: scan started (timeout={timeout:?})");

    let seen: Seen = Arc::new(Mutex::new(HashSet::new()));
    let counts: Counts = Arc::new(Mutex::new(HashMap::new()));

    std::thread::scope(|scope| {
        let (s, c, tx) = (seen.clone(), counts.clone(), sender.clone());
        scope.spawn(move || discover_via_ssdp(timeout, &tx, &s, &c));

        let (s, c, tx) = (seen.clone(), counts.clone(), sender.clone());
        scope.spawn(move || discover_via_mdns(timeout, &tx, &s, &c));

        let (s, c, tx) = (seen.clone(), counts.clone(), sender.clone());
        scope.spawn(move || discover_via_arp(&tx, &s, &c, deadline));
    });

    let counts = counts.lock().unwrap();
    let total = seen.lock().unwrap().len();
    let summary = [Source::Ssdp, Source::Mdns, Source::Arp]
        .iter()
        .map(|source| {
            let (raw, new) = counts.get(source).copied().unwrap_or((0, 0));
            format!("{}={raw} ({new} new)", source.label())
        })
        .collect::<Vec<_>>()
        .join(", ");
    eprintln!(
        "axis-cam-finder: scan finished in {:?}, {total} unique device(s) total [{summary}]",
        start.elapsed()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_mac_case_and_separators() {
        assert_eq!(normalize_mac("ac:cc:8e:79:e2:e9"), "ACCC8E79E2E9");
        assert_eq!(normalize_mac("ACCC8E79E2E9"), "ACCC8E79E2E9");
    }

    #[test]
    fn record_tracks_raw_and_new_counts_per_source() {
        let seen: Seen = Arc::new(Mutex::new(HashSet::new()));
        let counts: Counts = Arc::new(Mutex::new(HashMap::new()));

        record(&seen, &counts, Source::Mdns, "AA:BB:CC:00:00:01");
        record(&seen, &counts, Source::Arp, "aabbcc000001"); // same device, seen by both
        record(&seen, &counts, Source::Arp, "AABBCC000002");

        let counts = counts.lock().unwrap();
        assert_eq!(counts[&Source::Mdns], (1, 1));
        assert_eq!(counts[&Source::Arp], (2, 1));
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn already_seen_reflects_recorded_macs() {
        let seen: Seen = Arc::new(Mutex::new(HashSet::new()));
        let counts: Counts = Arc::new(Mutex::new(HashMap::new()));

        assert!(!already_seen(&seen, "AABBCC000001"));
        record(&seen, &counts, Source::Ssdp, "aa:bb:cc:00:00:01");
        assert!(already_seen(&seen, "AABBCC000001"));
    }
}
