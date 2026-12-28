//! Optional developer integrations for Windows Island.
//!
//! ```no_run
//! use island_dev::{Job, Server};
//! use std::process::Command;
//!
//! # fn main() -> std::io::Result<()> {
//! let status = Job::test("api.tests", "API tests")
//!     .run(Command::new("cargo").arg("test"))?;
//! if status.success() {
//!     let mut api = Server::new("api.local", "API", 8080)?;
//!     println!("Listening: {}", api.poll());
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Keep polling the same server object for ongoing status. A one-off poll
//! expires when the overlay stops receiving heartbeats. All calls block, so
//! use a worker thread when integrating with a GUI.

use island_sdk::{Activity, Kind, State};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    process::{Command, ExitStatus},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const HEARTBEAT: Duration = Duration::from_secs(10);
const CHECK_INTERVAL: Duration = Duration::from_secs(1);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);

fn publish(activity: &Activity) {
    // The user's process and exit status are independent of the overlay.
    let _ = activity.publish();
}

fn elapsed(d: Duration) -> String {
    match d.as_secs() {
        0 => format!("{} ms", d.as_millis()),
        1..=59 => format!("{:.1} s", d.as_secs_f32()),
        s => format!("{}m {:02}s", s / 60, s % 60),
    }
}

/// A command whose status is displayed under a caller-chosen stable ID.
/// Reuse the ID to update an existing row, or pick distinct IDs for parallel jobs.
#[derive(Clone, Debug)]
pub struct Job(Activity);

impl Job {
    pub fn build(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self(Activity::new(id, title, Kind::Build))
    }

    pub fn test(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self(Activity::new(id, title, Kind::Test))
    }

    /// Check the activity metadata in advance if reporting is essential.
    pub fn validate(&self) -> Result<(), island_sdk::Error> {
        self.0.validate()
    }

    /// Launch the command and return its original exit status, even if Windows
    /// Island is unavailable. By default the child inherits the terminal, just
    /// like Command::status. Use inherited stdio or files, not unconsumed pipes.
    /// No arguments, logs, or environment variables are used for reporting.
    pub fn run(&self, command: &mut Command) -> io::Result<ExitStatus> {
        self.run_with(command, publish)
    }

    /// As in [Self::run], but use a custom reporter instead of the desktop.
    /// Reporters are called serially on the calling thread.
    pub fn run_with(
        &self,
        command: &mut Command,
        mut report: impl FnMut(&Activity),
    ) -> io::Result<ExitStatus> {
        let start = Instant::now();
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                report(
                    &self
                        .0
                        .clone()
                        .state(State::Failed)
                        .detail(format!("Could not start · {:?}", err.kind())),
                );
                return Err(err);
            }
        };
        // Wait on the OS process handle. The reporting thread only wakes for
        // completion or a heartbeat, even for a long-running test suite.
        let (result, duration) = thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            scope.spawn(move || {
                let result = child.wait();
                let _ = tx.send((result, start.elapsed()));
            });
            report(&self.0.clone().detail("Running"));
            loop {
                match rx.recv_timeout(HEARTBEAT) {
                    Ok(done) => break done,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        report(
                            &self
                                .0
                                .clone()
                                .detail(format!("Running · {}", elapsed(start.elapsed()))),
                        );
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        break (
                            Err(io::Error::other("Process waiter stopped")),
                            start.elapsed(),
                        );
                    }
                }
            }
        });
        let time = elapsed(duration);
        let (state, detail) = match &result {
            Ok(s) if s.success() => (State::Succeeded, format!("Completed in {time}")),
            // STATUS_CONTROL_C_EXIT, when the wrapper itself survives Ctrl+C.
            Ok(s) if s.code() == Some(0xC000013A_u32 as i32) => {
                (State::Cancelled, format!("Interrupted · {time}"))
            }
            Ok(s) => match s.code() {
                Some(code) => (State::Failed, format!("Exit {code} · {time}")),
                None => (State::Cancelled, format!("Interrupted · {time}")),
            },
            Err(_) => (State::Failed, format!("Could not wait · {time}")),
        };
        report(&self.0.clone().state(state).detail(detail));
        result
    }
}

/// Check whether one explicit TCP port on 127.0.0.1 accepts connections.
/// This sends no application data and does not establish HTTP health.
#[derive(Debug)]
pub struct Server {
    activity: Activity,
    addr: SocketAddr,
    previous: Option<(bool, Instant)>,
}

impl Server {
    pub fn new(id: impl Into<String>, title: impl Into<String>, port: u16) -> io::Result<Self> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let activity = Activity::new(id, title, Kind::Server)
            .port(port)
            .detail(addr.to_string());
        activity
            .validate()
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err.to_string()))?;
        Ok(Self {
            activity,
            addr,
            previous: None,
        })
    }

    /// Probe once. The result is TCP availability, independent of delivery.
    /// Reports the first observation, transitions, and a heartbeat every 10 s.
    pub fn poll(&mut self) -> bool {
        self.poll_with(publish)
    }

    /// As in [Self::poll], with a custom reporter instead of the desktop.
    pub fn poll_with(&mut self, mut report: impl FnMut(&Activity)) -> bool {
        let ready = TcpStream::connect_timeout(&self.addr, CONNECT_TIMEOUT).is_ok();
        let now = Instant::now();
        if self
            .previous
            .is_none_or(|(was, time)| was != ready || now.duration_since(time) >= HEARTBEAT)
        {
            let state = if ready { State::Ready } else { State::Waiting };
            report(&self.activity.clone().state(state));
            self.previous = Some((ready, now));
        }
        ready
    }

    /// Probe once a second until the process exits. Use [Self::poll] in a
    /// caller-owned loop for cancellation and call [Self::remove] on shutdown.
    pub fn watch(&mut self) -> ! {
        self.watch_with(publish)
    }

    /// As in [Self::watch], with a custom reporter instead of the desktop.
    pub fn watch_with(&mut self, mut report: impl FnMut(&Activity)) -> ! {
        loop {
            self.poll_with(&mut report);
            thread::sleep(CHECK_INTERVAL);
        }
    }

    /// Remove the row immediately, leaving the actual server untouched.
    pub fn remove(&mut self) -> Result<(), island_sdk::Error> {
        self.previous = None;
        island_sdk::remove(self.activity.id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn spawn_failure_is_visible_and_returns_original_error() {
        let job = Job::build("build", "App build");
        let mut seen = Vec::new();
        let mut command =
            Command::new(std::env::temp_dir().join("island-nonexistent-folder/test-missing.exe"));
        assert!(job
            .run_with(&mut command, |a| seen.push(a.clone()))
            .is_err());
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].kind, Kind::Build);
        assert_eq!(seen[0].state, State::Failed);
        assert!(seen[0].detail.contains("Could not start"));
    }

    #[test]
    fn real_process_reports_success_and_failure_without_arguments() {
        for (code, state) in [(0, State::Succeeded), (17, State::Failed)] {
            let mut command = if cfg!(windows) {
                let mut command = Command::new("cmd.exe");
                command.args([
                    "/d",
                    "/c",
                    "if",
                    "private-arg-marker==private-arg-marker",
                    "exit",
                    &code.to_string(),
                ]);
                command
            } else {
                let mut command = Command::new("sh");
                command.args(["-c", &format!("exit {code}"), "private-arg-marker"]);
                command
            };
            command.env("ISLAND_PRIVATE_EXAMPLE", "never-forward-this");
            let mut seen = Vec::new();
            let status = Job::test("tests", "API tests")
                .run_with(&mut command, |a| seen.push(a.clone()))
                .unwrap();
            assert_eq!(status.code(), Some(code));
            assert_eq!(seen[0].state, State::Running);
            let last = seen.last().unwrap();
            assert_eq!(last.state, state);
            assert_eq!(last.kind, Kind::Test);
            assert!(last.detail.contains('s'));
            assert!(!format!("{seen:?}").contains("never-forward-this"));
            assert!(!format!("{seen:?}").contains("private-arg-marker"));
        }
    }

    #[test]
    fn server_transitions_and_heartbeats_are_bounded() {
        assert!(Server::new("api", "API", 0).is_err());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut server = Server::new("api", "API", port).unwrap();
        let mut events = Vec::new();
        let mut observe = |a: &Activity| events.push((a.state, a.port));
        assert!(server.poll_with(&mut observe));
        assert!(server.poll_with(&mut observe));
        server.previous = Some((true, Instant::now() - HEARTBEAT));
        assert!(server.poll_with(&mut observe));
        drop(listener);
        assert!(!server.poll_with(&mut observe));
        assert_eq!(
            events,
            vec![
                (State::Ready, Some(port)),
                (State::Ready, Some(port)),
                (State::Waiting, Some(port))
            ]
        );
    }
}
