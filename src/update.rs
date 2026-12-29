//! Check only portable installs. Network and archive parsing run off the UI thread.
mod archive;
mod github;
mod install;
mod signature;
use crate::model::Phase;
use install::Installed;
use island_core::{Board, Key, Kind, State};
use std::{
    env, fmt,
    path::PathBuf,
    str::FromStr,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(15 * 60);
const QUIET: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u16, u16, u16);
impl FromStr for Version {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let mut parts = s.split('.');
        let mut take = || parts.next().ok_or(())?.parse::<u16>().map_err(|_| ());
        let v = Self(take()?, take()?, take()?);
        if v.to_string() == s {
            Ok(v)
        } else {
            Err(())
        }
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

// While work is active keep only release metadata. A worker can stage a candidate
// but only the UI thread can authorize the final swap.
enum Candidate {
    Offered(github::Asset),
    Verified {
        asset: github::Asset,
        checked: Instant,
        staged: install::Staged,
        binaries: archive::Binaries,
    },
}
type Check = Result<Option<Candidate>, &'static str>;
fn latest() -> Result<Option<github::Asset>, &'static str> {
    let current = env!("CARGO_PKG_VERSION")
        .parse()
        .map_err(|_| "Invalid local version")?;
    github::latest(current)
}

fn prepare(
    root: PathBuf,
    asset: github::Asset,
    mut refresh: impl FnMut() -> Result<Option<github::Asset>, &'static str>,
) -> Check {
    let current = refresh()?;
    if current.as_ref() != Some(&asset) {
        return Ok(current.map(Candidate::Offered));
    }
    let pkg = github::download(&asset)?;
    let binaries = archive::verify(&pkg)?;
    let staged = install::stage(&root, pkg.version, &binaries)?;
    // Recheck the private repo, asset id, stable version, digest and length
    // after all slow downloads and writes. A replacement starts over.
    let current = refresh()?;
    if current.as_ref() != Some(&asset) {
        return Ok(current.map(Candidate::Offered));
    }
    Ok(Some(Candidate::Verified {
        asset,
        checked: Instant::now(),
        staged,
        binaries,
    }))
}

pub(crate) struct Updates {
    root: Option<PathBuf>,
    next: Instant,
    checking: Option<Receiver<Check>>,
    ready: Option<github::Asset>,
    quiet_since: Option<Instant>,
    manual: bool,
    status: String,
    pub(crate) notice: Option<String>,
}

fn busy(board: &Board, phase: Phase, now: Instant) -> bool {
    if matches!(phase, Phase::Running | Phase::Paused) {
        return true;
    }
    board.ordered(now).iter().any(|e| {
        if e.key == crate::hub::MUSIC {
            return false;
        }
        if e.finished() {
            return e.changed_ago(now) < QUIET;
        }
        match e.key {
            Key::Local(_) | Key::Instance(_, _) => true,
            Key::Tool(_) => {
                e.event.kind != Kind::Server
                    && matches!(e.event.state, State::Running | State::Waiting)
            }
        }
    })
}

impl Updates {
    pub(crate) fn new(rolled_back: bool) -> Self {
        let root = env::current_exe()
            .ok()
            .filter(|p| {
                p.file_name()
                    .is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(install::APP))
            })
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .filter(|p| p.file_name().is_none_or(|name| name != install::BACKUP));
        let status = if root.is_none() {
            "Development build"
        } else if rolled_back {
            "Previous version restored"
        } else {
            "Windows Island"
        };
        Self { root, next:Instant::now()+Duration::from_secs(5), checking:None,ready:None,quiet_since:None,manual:false,status:status.into(),notice:rolled_back.then(||"Update failed. The previous version was restored and automatic updates are off.".into()) }
    }
    pub(crate) fn status(&self) -> &str {
        &self.status
    }
    pub(crate) fn supported(&self) -> bool {
        self.root.is_some()
    }
    pub(crate) fn can_check(&self) -> bool {
        self.supported() && self.checking.is_none() && self.ready.is_none()
    }
    pub(crate) fn toggle(&mut self, enabled: bool) {
        if enabled {
            self.start(true);
        } else {
            // A dropped receiver discards the temporary stage without installing.
            self.checking = None;
            self.ready = None;
            self.quiet_since = None;
            self.notice = None;
            self.manual = false;
            self.status = "Automatic updates off".into();
        }
    }
    fn report(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        if self.manual {
            self.notice = Some(self.status.clone());
        }
        self.manual = false;
    }
    pub(crate) fn start(&mut self, manual: bool) {
        if !self.can_check() {
            return;
        }
        self.manual = manual;
        self.next = Instant::now() + INTERVAL;
        self.status = "Checking for updates…".into();
        self.spawn(|| Ok(latest()?.map(Candidate::Offered)));
    }
    fn spawn(&mut self, task: impl FnOnce() -> Check + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        if thread::Builder::new()
            .name("island-updates".into())
            .spawn(move || {
                let _ = tx.send(task());
            })
            .is_ok()
        {
            self.checking = Some(rx);
        } else {
            self.report("Cannot start update check");
        }
    }
    pub(crate) fn tick(
        &mut self,
        auto: bool,
        open: bool,
        phase: Phase,
        board: &Board,
    ) -> Option<Installed> {
        let now = Instant::now();

        let blocked = open || busy(board, phase, now);
        if blocked {
            self.quiet_since = None;
        }
        if now >= self.next && self.checking.is_none() {
            if self.ready.take().is_some() {
                self.quiet_since = None;
                self.report("Pending update expired. Check again.");
            }
            if auto {
                self.start(false);
            }
        }
        if let Some(rx) = &self.checking {
            let result = match rx.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err("Update check stopped"),
                Ok(result) => result,
            };
            self.checking = None;
            self.next = now + INTERVAL;
            let quiet = self.quiet_since.take().is_some();
            match result {
                Err(error) => self.report(error),
                Ok(None) => self.report("Up to date"),
                Ok(Some(Candidate::Verified {
                    checked,
                    staged,
                    binaries,
                    ..
                })) if quiet && now.saturating_duration_since(checked) < Duration::from_secs(5) => {
                    match staged.install(&binaries) {
                        Ok(changed) => return Some(changed),
                        Err(err) => {
                            self.status = err.into();
                            self.notice = Some(err.into());
                        }
                    }
                }
                Ok(Some(Candidate::Offered(asset) | Candidate::Verified { asset, .. })) => {
                    self.report(format!("v{} available. Restarts when idle", asset.version));
                    self.ready = Some(asset);
                }
            }
        }
        self.ready.as_ref()?;
        if blocked || now.saturating_duration_since(*self.quiet_since.get_or_insert(now)) < QUIET {
            return None;
        }
        let root = self.root.clone()?;
        let asset = self.ready.take()?;
        self.status = format!("Verifying v{}…", asset.version);
        self.spawn(move || prepare(root, asset, latest));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::Activity;
    #[test]
    fn versions_are_numeric_and_canonical() {
        assert!("0.10.0".parse::<Version>().unwrap() > Version(0, 9, 9));
        for s in [
            "v1.0.0",
            "1.2.3-rc.1",
            "01.2.3",
            "1.0.0.0",
            "1.0",
            "1.+1.2",
            "65536.1.2",
        ] {
            assert!(s.parse::<Version>().is_err());
        }
    }
    #[test]
    fn only_restart_when_work_settles() {
        let mut board = Board::new();
        let now = Instant::now();
        for phase in [Phase::Running, Phase::Paused] {
            assert!(busy(&board, phase, now));
        }
        board.publish(
            Activity::new("web", "Preview", Kind::Server).state(State::Ready),
            now,
        );
        assert!(!busy(&board, Phase::Ready, now));
        for kind in [Kind::Ai, Kind::Build, Kind::Test, Kind::Task] {
            let event = Activity::new("job", "Job", kind);
            board.publish(event.clone(), now);
            assert!(busy(&board, Phase::Ready, now));
            board.publish(event.state(State::Failed), now);
            assert!(busy(&board, Phase::Ready, now));
            assert!(!busy(&board, Phase::Ready, now + QUIET));
        }
    }
    #[test]
    fn keep_stopwatch_readings_until_the_user_resets() {
        let mut hub = crate::hub::Hub::default();
        let mut watch = crate::stopwatch::Stopwatch::default();
        let now = Instant::now();
        watch.toggle(now);
        hub.set_stopwatch(&watch, now);
        assert!(busy(&hub.board, Phase::Ready, now));

        let stop = now + Duration::from_secs(5);
        watch.stop(stop);
        hub.set_stopwatch(&watch, stop);
        assert!(busy(&hub.board, Phase::Ready, stop + QUIET));

        watch.reset();
        hub.set_stopwatch(&watch, stop + QUIET);
        assert!(!busy(&hub.board, Phase::Ready, stop + QUIET));
    }
    #[test]
    fn disabling_updates_discards_in_flight_work() {
        let mut u = Updates::new(false);
        let (tx, rx) = mpsc::channel();
        u.checking = Some(rx);
        u.toggle(false);
        assert!(tx.send(Ok(None)).is_err());
        assert!(u.ready.is_none());
    }
}
