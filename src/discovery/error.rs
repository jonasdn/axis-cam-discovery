#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("network error: {0}")]
    Io(#[from] std::io::Error),
    #[error("http request failed: {0}")]
    Http(#[from] Box<ureq::Error>),
    #[error("malformed device description: {0}")]
    Xml(String),
    #[error("missing required field '{0}' in device description")]
    MissingField(&'static str),
}
