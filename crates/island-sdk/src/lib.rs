//! Report activity to the Windows Island running on the current desktop.
//!
//! Reuse a stable ID for each piece of work. Every publication replaces
//! the previous snapshot with that ID, so include all fields you want shown.
//! Choose a different ID for each concurrent job. Keep credentials and
//! private output out of the labels, which are visible on screen.
//!
//! ```no_run
//! use island_sdk::{Activity, Kind, State};
//!
//! let build = Activity::new("store.web", "Storefront", Kind::Build);
//! build.clone().detail("Bundling").progress(60).publish()?;
//! build.state(State::Succeeded).detail("Ready for review").publish()?;
//! # Ok::<(), island_sdk::Error>(())
//! ```
//!
//! Publishing is synchronous. For latency-sensitive callers, send updates
//! from a worker thread. The SDK never launches the app or a background service.
//! A successful call means the host accepted the update for processing.

use std::fmt;

pub mod wire;

/// The category selects how the island presents this activity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Build = 1,
    Test = 2,
    Ai = 3,
    Server = 4,
    Task = 5,
}

/// Current state of one activity. Use [`remove`] to withdraw it explicitly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum State {
    Running = 1,
    Waiting = 2,
    Ready = 3,
    Succeeded = 4,
    Failed = 5,
    Cancelled = 6,
    Removed = 7,
}

/// A complete snapshot. Only a numeric local port can accompany a server.
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use = "publish the activity to send it to Windows Island"]
pub struct Activity {
    /// 1–64 ASCII letters, digits, periods, underscores or hyphens.
    pub id: String,
    /// A nonblank, single-line label of at most 96 characters.
    pub title: String,
    pub kind: Kind,
    pub state: State,
    /// Up to 180 characters of single-line supporting text.
    pub detail: String,
    /// Completion percentage from 0 through 100, or None if unknown.
    pub progress: Option<u8>,
    /// Loopback port from 1 through 65535 for [`Kind::Server`] only.
    pub port: Option<u16>,
}

impl Activity {
    /// Create a running activity without sending anything yet.
    pub fn new(id: impl Into<String>, title: impl Into<String>, kind: Kind) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            kind,
            state: State::Running,
            detail: String::new(),
            progress: None,
            port: None,
        }
    }

    pub fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
    pub fn progress(mut self, percent: u8) -> Self {
        self.progress = Some(percent);
        self
    }
    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    /// Check input before starting work. The receiver repeats these checks.
    pub fn validate(&self) -> Result<(), Error> {
        if !(1..=64).contains(&self.id.len())
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(Error::InvalidInput(
                "expected a 1–64 character ID using letters A-Z, a-z, digits, '.', '_' or '-'",
            ));
        }
        let valid_line = |value: &str, limit: usize| {
            value.len() <= limit * 4
                && value.chars().count() <= limit
                && !value
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        };
        if !valid_line(&self.title, 96) || self.title.trim().is_empty() {
            return Err(Error::InvalidInput(
                "expected a nonblank single-line title of up to 96 characters",
            ));
        }
        if !valid_line(&self.detail, 180) {
            return Err(Error::InvalidInput(
                "expected a single-line detail of up to 180 characters",
            ));
        }
        if self.progress.is_some_and(|percent| percent > 100) {
            return Err(Error::InvalidInput("progress must be between 0 and 100"));
        }
        if self
            .port
            .is_some_and(|p| p == 0 || self.kind != Kind::Server)
        {
            return Err(Error::InvalidInput(
                "only servers may set a port, from 1 to 65535",
            ));
        }
        Ok(())
    }

    /// Deliver one validated snapshot. The Win32 send uses a 500 ms timeout.
    pub fn publish(&self) -> Result<(), Error> {
        send(&wire::encode(self)?)
    }
}

/// Remove an activity by its original ID.
pub fn remove(id: impl Into<String>) -> Result<(), Error> {
    Activity::new(id, "Remove", Kind::Task)
        .state(State::Removed)
        .publish()
}

/// A validation, transport or acknowledgement failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    InvalidInput(&'static str),
    InvalidPacket,
    NotRunning,
    DeliveryFailed,
    Rejected,
    UnsupportedPlatform,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidInput(reason) => reason,
            Self::InvalidPacket => "invalid or unsupported island activity packet",
            Self::NotRunning => "Windows Island is not running on this desktop",
            Self::DeliveryFailed => {
                "Windows Island did not respond in time or could not be reached"
            }
            Self::Rejected => "Windows Island rejected the activity update",
            Self::UnsupportedPlatform => "publishing activities requires Windows",
        })
    }
}
impl std::error::Error for Error {}

#[cfg(not(windows))]
fn send(_: &[u8]) -> Result<(), Error> {
    Err(Error::UnsupportedPlatform)
}

#[cfg(windows)]
fn send(bytes: &[u8]) -> Result<(), Error> {
    use windows::{
        core::w,
        Win32::{
            Foundation::{LPARAM, WPARAM},
            System::DataExchange::COPYDATASTRUCT,
            UI::WindowsAndMessaging::{
                FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT,
                WM_COPYDATA,
            },
        },
    };
    let packet = COPYDATASTRUCT {
        dwData: wire::TAG,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr().cast_mut().cast(),
    };
    let mut ack = 0;
    // SAFETY: Both packet and bytes live through this synchronous WM_COPYDATA
    // call. Windows marshals the payload into the destination process.
    unsafe {
        let hwnd =
            FindWindowW(w!("WindowsIsland.Rust.Overlay.1"), None).map_err(|_| Error::NotRunning)?;
        let sent = SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&packet as *const COPYDATASTRUCT) as isize),
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            500,
            Some(&mut ack),
        );
        if sent.0 == 0 {
            return Err(Error::DeliveryFailed);
        }
    }
    if ack == 1 {
        Ok(())
    } else {
        Err(Error::Rejected)
    }
}
