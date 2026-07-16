use std::collections::HashSet;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// SSDP search target Axis devices respond to.
pub const AXIS_SEARCH_TARGET: &str = "urn:axis-com:service:";
/// HOST header value per the SSDP spec (the SSDP multicast group/port).
const SSDP_MCAST_HOST: &str = "239.255.255.250:1900";
/// LAN broadcast destination, for devices that only honor plain broadcast.
const BROADCAST_DEST: &str = "255.255.255.255:1900";
/// The real SSDP multicast group, for devices that filter on it strictly
/// (some firmware ignores M-SEARCH requests not sent to this address, even
/// though the HOST header inside the request already names it).
const MULTICAST_DEST: &str = "239.255.255.250:1900";

/// A single validated SSDP reply from an Axis device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsdpResponse {
    pub source_addr: SocketAddr,
    pub location: String,
}

/// Builds the M-SEARCH request body, CRLF-terminated per the SSDP spec.
pub fn build_msearch_request(mx_secs: u8) -> Vec<u8> {
    format!(
        "M-SEARCH * HTTP/1.1\r\n\
         HOST: {SSDP_MCAST_HOST}\r\n\
         MAN: \"ssdp:discover\"\r\n\
         MX: {mx_secs}\r\n\
         ST: {AXIS_SEARCH_TARGET}*\r\n\
         \r\n"
    )
    .into_bytes()
}

/// Parses a raw SSDP HTTP-like response, keeping only Axis device replies.
///
/// Returns `None` for anything that isn't a well-formed SSDP reply, that's
/// missing a `LOCATION` header, or whose `ST`/`USN` doesn't reference the
/// Axis search target (used to filter out unrelated SSDP traffic on the LAN,
/// e.g. routers/media servers replying to the same broadcast).
pub fn parse_ssdp_response(buf: &[u8], source_addr: SocketAddr) -> Option<SsdpResponse> {
    let text = std::str::from_utf8(buf).ok()?;
    let mut lines = text.split("\r\n").flat_map(|l| l.split('\n'));
    let status_line = lines.next()?;
    if !status_line.starts_with("HTTP/1.1 200") && !status_line.starts_with("HTTP/1.0 200") {
        return None;
    }

    let mut location: Option<String> = None;
    let mut is_axis = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.eq_ignore_ascii_case("LOCATION") {
            location = Some(value.to_string());
        } else if (name.eq_ignore_ascii_case("ST") || name.eq_ignore_ascii_case("USN"))
            && value.contains(AXIS_SEARCH_TARGET)
        {
            is_axis = true;
        }
    }

    if !is_axis {
        return None;
    }

    location.map(|location| SsdpResponse {
        source_addr,
        location,
    })
}

/// Broadcasts an Axis M-SEARCH request and invokes `on_response` immediately
/// for each valid, not-yet-seen reply, until `listen_timeout` elapses.
/// Streaming via a callback (rather than collecting into a `Vec` to return
/// at the end) lets callers surface each device as soon as it answers
/// instead of waiting for the whole window to close.
pub fn discover_raw(
    listen_timeout: Duration,
    mut on_response: impl FnMut(SsdpResponse),
) -> std::io::Result<()> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_broadcast(true)?;
    // Short per-recv timeout so we can poll the overall deadline in a loop
    // rather than blocking indefinitely on a single recv_from call.
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;

    // Devices spread their replies randomly across the MX window to avoid
    // flooding the requester, and UDP packets are lossy on busy networks, so
    // resend the request a few times to catch stragglers and replies to a
    // dropped initial request instead of relying on one shot. We also send
    // to both the plain broadcast address and the real SSDP multicast group,
    // since some device firmware only answers requests sent to one or the
    // other.
    let request = build_msearch_request(3);
    for _ in 0..3 {
        socket.send_to(&request, BROADCAST_DEST)?;
        socket.send_to(&request, MULTICAST_DEST)?;
        std::thread::sleep(Duration::from_millis(300));
    }

    let deadline = Instant::now() + listen_timeout;
    let mut seen = HashSet::new();
    let mut buf = [0u8; 4096];

    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((len, source_addr)) => {
                if let Some(resp) = parse_ssdp_response(&buf[..len], source_addr) {
                    // Dedup by IP only: a device replies once per M-SEARCH we
                    // send (see the resend loop above), often from a
                    // different ephemeral source port each time, so keying
                    // on the full SocketAddr would let duplicates through.
                    if seen.insert(resp.source_addr.ip()) {
                        on_response(resp);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr() -> SocketAddr {
        "192.0.2.10:1900".parse().unwrap()
    }

    #[test]
    fn build_msearch_request_contains_axis_search_target() {
        let req = String::from_utf8(build_msearch_request(2)).unwrap();
        assert!(req.starts_with("M-SEARCH * HTTP/1.1\r\n"));
        assert!(req.contains("ST: urn:axis-com:service:*\r\n"));
        assert!(req.contains("MX: 2\r\n"));
        assert!(req.ends_with("\r\n\r\n"));
    }

    #[test]
    fn parses_valid_axis_reply() {
        let raw = b"HTTP/1.1 200 OK\r\n\
            CACHE-CONTROL: max-age=1800\r\n\
            ST: urn:axis-com:service:BasicService:1\r\n\
            USN: uuid:12345::urn:axis-com:service:BasicService:1\r\n\
            LOCATION: http://192.0.2.10:80/rootDescription.xml\r\n\
            \r\n";
        let resp = parse_ssdp_response(raw, addr()).expect("should parse");
        assert_eq!(resp.location, "http://192.0.2.10:80/rootDescription.xml");
        assert_eq!(resp.source_addr, addr());
    }

    #[test]
    fn rejects_non_axis_reply() {
        let raw = b"HTTP/1.1 200 OK\r\n\
            CACHE-CONTROL: max-age=1800\r\n\
            ST: upnp:rootdevice\r\n\
            USN: uuid:abcdef::upnp:rootdevice\r\n\
            LOCATION: http://192.0.2.20:1900/description.xml\r\n\
            \r\n";
        assert!(parse_ssdp_response(raw, addr()).is_none());
    }

    #[test]
    fn rejects_reply_missing_location() {
        let raw = b"HTTP/1.1 200 OK\r\n\
            ST: urn:axis-com:service:BasicService:1\r\n\
            \r\n";
        assert!(parse_ssdp_response(raw, addr()).is_none());
    }

    #[test]
    fn rejects_non_200_status() {
        let raw = b"HTTP/1.1 404 Not Found\r\n\
            ST: urn:axis-com:service:BasicService:1\r\n\
            LOCATION: http://192.0.2.10:80/rootDescription.xml\r\n\
            \r\n";
        assert!(parse_ssdp_response(raw, addr()).is_none());
    }
}
