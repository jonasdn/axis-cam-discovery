use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};

/// Axis advertises cameras and NVRs under these two Bonjour/mDNS service
/// types. Per Axis's own AXIS OS Hardening Guide, mDNS stays enabled by
/// default even on firmware versions (AXIS OS 12.0+) that disable SSDP/UPnP,
/// which makes this the most reliable discovery channel in practice.
const AXIS_SERVICE_TYPES: &[&str] = &["_axis-video._tcp.local.", "_axis-nvr._tcp.local."];

/// A device found via mDNS. Axis publishes its mDNS instance name in the
/// form "<model> - <MAC>" (e.g. "AXIS P1428-E - ACCC8E79E2E9"), which is
/// parsed out here rather than relying on unspecified TXT record keys.
#[derive(Debug, Clone)]
pub struct MdnsDevice {
    pub name: String,
    pub model: String,
    pub mac: String,
    pub ip: Ipv4Addr,
    pub port: u16,
}

/// Splits a resolved instance's full name (e.g.
/// "AXIS P1428-E - ACCC8E79E2E9._axis-video._tcp.local.") into the
/// "<model> - <MAC>" instance label, then further into model/MAC.
fn parse_instance(fullname: &str, service_type: &str) -> Option<(String, String, String)> {
    let label = fullname.strip_suffix(&format!(".{service_type}"))?;
    let (model, mac) = label.rsplit_once(" - ")?;
    Some((label.to_string(), model.to_string(), mac.to_string()))
}

/// Browses both Axis mDNS service types for `listen_timeout`, invoking
/// `on_device` immediately for each resolved device with an IPv4 address
/// (streaming rather than collecting into a `Vec`, so callers can surface
/// devices as soon as they resolve instead of waiting for the full window).
pub fn discover(listen_timeout: Duration, mut on_device: impl FnMut(MdnsDevice)) {
    let Ok(daemon) = ServiceDaemon::new() else {
        return;
    };

    let receivers: Vec<_> = AXIS_SERVICE_TYPES
        .iter()
        .filter_map(|service_type| {
            daemon
                .browse(service_type)
                .ok()
                .map(|receiver| (*service_type, receiver))
        })
        .collect();

    let deadline = Instant::now() + listen_timeout;

    while Instant::now() < deadline {
        for (service_type, receiver) in &receivers {
            while let Ok(event) = receiver.try_recv() {
                if let ServiceEvent::ServiceResolved(info) = event {
                    let Some(ip) = info.get_addresses_v4().into_iter().next() else {
                        continue;
                    };
                    let Some((name, model, mac)) =
                        parse_instance(info.get_fullname(), service_type)
                    else {
                        continue;
                    };
                    on_device(MdnsDevice {
                        name,
                        model,
                        mac,
                        ip,
                        port: info.get_port(),
                    });
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    for (service_type, _) in &receivers {
        let _ = daemon.stop_browse(service_type);
    }
    let _ = daemon.shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_and_mac_from_instance_name() {
        let (name, model, mac) = parse_instance(
            "AXIS P1428-E - ACCC8E79E2E9._axis-video._tcp.local.",
            "_axis-video._tcp.local.",
        )
        .expect("should parse");
        assert_eq!(name, "AXIS P1428-E - ACCC8E79E2E9");
        assert_eq!(model, "AXIS P1428-E");
        assert_eq!(mac, "ACCC8E79E2E9");
    }

    #[test]
    fn rejects_instance_without_dash_separator() {
        assert!(parse_instance("SomeDevice._axis-video._tcp.local.", "_axis-video._tcp.local.").is_none());
    }

    #[test]
    fn rejects_wrong_service_type_suffix() {
        assert!(parse_instance(
            "AXIS P1428-E - ACCC8E79E2E9._axis-nvr._tcp.local.",
            "_axis-video._tcp.local."
        )
        .is_none());
    }
}
