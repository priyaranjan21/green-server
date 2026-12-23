//! Values that the desktop shows. The module keeps its first name because the
//! desktop imports from it.
use crate::Error;
pub use crate::shell::{Shell, ShellOutput};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
pub struct Stats {
    /// 0 to 100 across all of the server's vCPUs.
    pub cpu_percent: Option<f32>,
    pub memory_used_mib: Option<u64>,
    pub disk_used_mib: Option<u64>,
    pub net_rx_bytes: Option<u64>,
    pub net_tx_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogLine {
    pub seq: u64,
    pub time: String,
    pub source: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Component {
    pub name: String,
    pub installed: bool,
    pub version: Option<String>,
    pub installing: bool,
    pub error: Option<Error>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    #[default]
    Tcp,
    /// Many game servers use this one.
    Udp,
}

impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub guest_port: u16,
    pub host_port: u16,
    #[serde(default)]
    pub protocol: Protocol,
}

/// A port that is, or is about to be, on the public internet.
#[derive(Clone, Debug, Serialize)]
pub struct Live {
    pub guest_port: u16,
    pub provider: &'static str,
    pub state: LiveState,
    /// Present while the state is live. It is a new address each time.
    pub url: Option<String>,
    /// A page that the person has to open first, for example to sign in. The link
    /// continues by itself afterwards.
    pub visit: Option<String>,
    /// Only these people can open the link. Empty means everyone can.
    pub allowed_mail: Vec<String>,
    pub error: Option<Error>,
}

/// A finished and checked copy of a server.
#[derive(Clone, Debug, Serialize)]
pub struct Backup {
    pub id: String,
    /// The id of the server that was copied. Its name is in `settings`.
    pub server: String,
    /// Local time, as in `LogLine`.
    pub created: String,
    pub bytes: u64,
    pub settings: crate::servers::NewServer,
    /// The backup's own folder, inside the one that was chosen.
    pub folder: std::path::PathBuf,
}

/// How far a backup is. Each step counts from 0 to 100.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct BackupProgress {
    /// "copying", then "checking".
    pub step: &'static str,
    pub percent: f32,
}

/// The power supply, and what this program does about it.
#[derive(Clone, Debug, Serialize)]
pub struct Power {
    /// Absent when Windows does not know.
    pub on_mains: Option<bool>,
    /// Absent on a computer without a battery.
    pub battery_percent: Option<u8>,
    /// The person's choice. It works on mains power, while a server is on.
    pub keep_awake: bool,
    /// Whether Windows is asked to stay awake right now.
    pub awake_now: bool,
    /// Servers shut down when the battery falls to this level.
    pub stop_at_percent: Option<u8>,
}

/// One time of the week when a server is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    /// The day it starts, from 0 for Monday to 6 for Sunday.
    pub day: u8,
    /// Local time in minutes after midnight.
    pub start: u16,
    /// Before `start` means the next day.
    pub stop: u16,
}

/// A size that fits this computer now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModeSize {
    /// "hosting" or "balanced".
    pub mode: &'static str,
    pub vcpus: u8,
    pub memory_mib: u32,
}

/// An account that is connected for all servers, not for one.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Account {
    pub connected: bool,
    /// The sign-in page, while the engine waits for the person.
    pub visit: Option<String>,
    pub error: Option<Error>,
}

/// A company that can carry public links.
#[derive(Clone, Debug, Serialize)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// Pages to show before the person accepts them.
    pub terms: &'static str,
    pub privacy: &'static str,
    /// True when a link can be limited to invited people.
    pub invitations: bool,
    pub needs_account: bool,
    /// True when the person chooses the address, with `go_live_at`.
    pub own_address: bool,
    /// The page where a person can remove a server from their account.
    pub devices: Option<&'static str>,
    /// What it costs the person, in a few words.
    pub cost: &'static str,
    /// A risk to show before the first link.
    pub warning: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveState {
    Starting,
    Live,
    Failed,
}
