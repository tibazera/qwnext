//! QuakeWorld demo recording, filtering and headless playback.
pub mod item_clock;
pub mod moments;
pub mod mvd;
pub mod player;
pub mod qwd;
pub mod recording;
pub mod stuff_filter;

#[derive(Debug, Clone)]
pub struct DemoError(pub String);
impl DemoError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}
impl std::fmt::Display for DemoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for DemoError {}
impl From<std::io::Error> for DemoError {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}
impl From<crate::proto::svc::ProtocolError> for DemoError {
    fn from(error: crate::proto::svc::ProtocolError) -> Self {
        Self(error.to_string())
    }
}
