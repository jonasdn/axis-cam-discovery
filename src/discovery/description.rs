use super::error::DiscoveryError;

/// The fields we care about from an Axis device's UPnP root description XML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDescription {
    pub friendly_name: Option<String>,
    pub model_number: String,
    /// Axis devices put the MAC address in the UPnP `serialNumber` field.
    pub mac_address: String,
    pub presentation_url: String,
}

fn find_text<'a>(doc: &'a roxmltree::Document, tag: &str) -> Option<&'a str> {
    doc.descendants()
        .find(|n| n.has_tag_name(tag))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Resolves a possibly-relative URL against the origin (scheme://host:port)
/// of `location_url`. Axis devices are known to sometimes return a relative
/// `presentationURL`.
fn resolve_url(location_url: &str, maybe_relative: &str) -> String {
    if maybe_relative.starts_with("http://") || maybe_relative.starts_with("https://") {
        return maybe_relative.to_string();
    }
    let origin_end = location_url
        .find("://")
        .and_then(|scheme_end| location_url[scheme_end + 3..].find('/').map(|i| scheme_end + 3 + i))
        .unwrap_or(location_url.len());
    let origin = &location_url[..origin_end];
    if maybe_relative.starts_with('/') {
        format!("{origin}{maybe_relative}")
    } else {
        format!("{origin}/{maybe_relative}")
    }
}

/// Parses a UPnP root description XML document (pure, no I/O) into the
/// fields we display. `location_url` is used only to resolve a relative
/// `presentationURL`, if present.
pub fn parse_root_description(
    xml: &str,
    location_url: &str,
) -> Result<DeviceDescription, DiscoveryError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| DiscoveryError::Xml(e.to_string()))?;

    let model_number = find_text(&doc, "modelNumber")
        .ok_or(DiscoveryError::MissingField("modelNumber"))?
        .to_string();
    let mac_address = find_text(&doc, "serialNumber")
        .ok_or(DiscoveryError::MissingField("serialNumber"))?
        .to_string();
    let presentation_url = find_text(&doc, "presentationURL")
        .ok_or(DiscoveryError::MissingField("presentationURL"))?;
    let presentation_url = resolve_url(location_url, presentation_url);
    let friendly_name = find_text(&doc, "friendlyName").map(str::to_string);

    Ok(DeviceDescription {
        friendly_name,
        model_number,
        mac_address,
        presentation_url,
    })
}

/// Fetches and parses a device's UPnP root description XML over HTTP.
///
/// Also used speculatively for devices only found via an ARP sweep, which
/// may not serve this endpoint at all (UPnP disabled) — those should fail
/// fast rather than hang, hence the explicit connect timeout: a silently
/// firewalled port never gets a SYN-ACK or RST, and `.timeout()` alone
/// doesn't reliably bound that phase.
pub fn fetch_description(location_url: &str) -> Result<DeviceDescription, DiscoveryError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_millis(800))
        .timeout(std::time::Duration::from_secs(2))
        .build();
    let body = agent
        .get(location_url)
        .call()
        .map_err(Box::new)?
        .into_string()?;
    parse_root_description(&body, location_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <device>
    <deviceType>urn:axis-com:device:BasicDevice:1</deviceType>
    <friendlyName>AXIS P3225-LV</friendlyName>
    <manufacturer>AXIS</manufacturer>
    <modelName>AXIS P3225-LV Mk II</modelName>
    <modelNumber>P3225-LV</modelNumber>
    <serialNumber>ACCC8E123456</serialNumber>
    <presentationURL>http://192.0.2.10:80/</presentationURL>
  </device>
</root>"#;

    #[test]
    fn parses_expected_fields() {
        let desc = parse_root_description(FIXTURE, "http://192.0.2.10:80/rootDescription.xml")
            .expect("should parse");
        assert_eq!(desc.model_number, "P3225-LV");
        assert_eq!(desc.mac_address, "ACCC8E123456");
        assert_eq!(desc.presentation_url, "http://192.0.2.10:80/");
        assert_eq!(desc.friendly_name.as_deref(), Some("AXIS P3225-LV"));
    }

    #[test]
    fn resolves_relative_presentation_url() {
        let xml = FIXTURE.replace(
            "<presentationURL>http://192.0.2.10:80/</presentationURL>",
            "<presentationURL>/index.html</presentationURL>",
        );
        let desc = parse_root_description(&xml, "http://192.0.2.10:80/rootDescription.xml")
            .expect("should parse");
        assert_eq!(desc.presentation_url, "http://192.0.2.10:80/index.html");
    }

    #[test]
    fn missing_model_number_is_an_error() {
        let xml = FIXTURE.replace(
            "<modelNumber>P3225-LV</modelNumber>",
            "",
        );
        let err = parse_root_description(&xml, "http://192.0.2.10:80/rootDescription.xml")
            .unwrap_err();
        assert!(matches!(err, DiscoveryError::MissingField("modelNumber")));
    }

    #[test]
    fn malformed_xml_is_an_error() {
        let err = parse_root_description("not xml at all <<<", "http://192.0.2.10:80/x").unwrap_err();
        assert!(matches!(err, DiscoveryError::Xml(_)));
    }
}
