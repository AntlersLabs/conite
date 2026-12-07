//! One line of service output, as the app's Logs page consumes it.

use chrono::{DateTime, Local};

use crate::service::ServiceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
    System,
}

impl Stream {
    pub fn label(self) -> &'static str {
        match self {
            Stream::Stdout => "out",
            Stream::Stderr => "err",
            Stream::System => "sys",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub at: DateTime<Local>,
    pub service: ServiceKind,
    pub stream: Stream,
    pub text: String,
}

impl LogLine {
    pub fn time(&self) -> String {
        self.at.format("%H:%M:%S").to_string()
    }
}
