//! Read the ChatGPT desktop composer's button state. No text document,
//! message, clipboard, window title, browser or network access is used.
use crate::presence;
use std::{
    collections::HashMap,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, Result, VARIANT},
    Win32::{Foundation::HWND, System::Com::*, UI::Accessibility::*},
};

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
enum Reading {
    Unknown,
    Busy,
    Idle,
    // An idle composer found after the cached UIA parent disappeared.
    FreshIdle,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Reply {
    Generating,
    Finished,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct Status {
    /// Session-local window number. No titles, prompts or conversation IDs.
    pub id: u64,
    pub reply: Reply,
    window: isize,
}
impl Status {
    #[cfg(test)]
    pub fn sample(id: u64, reply: Reply) -> Self {
        Self {
            id,
            reply,
            window: 0,
        }
    }

    pub fn icon(self, scale: f32) -> Option<tiny_skia::Pixmap> {
        crate::appicon::load(HWND(self.window as *mut _), (20. * scale).round() as i32)
    }

    pub fn show(self) -> bool {
        presence::focus(HWND(self.window as *mut _))
    }
}

const STOP: &[&str] = &[
    "Stop",
    "Stop generating",
    "Stop responding",
    "Stop streaming",
    "Stop response",
];
const ADD: &str = "Add files and more";
const DICTATE: &str = "Dictate";
const READY: &[&str] = &[
    "Send",
    "Send prompt",
    "Send message",
    "Voice",
    "Start voice mode",
    "Use voice mode",
];

fn classify<'a>(names: impl IntoIterator<Item = &'a str>) -> Reading {
    let (mut stop, mut add, mut dictate, mut ready) = (false, false, false, false);
    for n in names {
        stop |= STOP.contains(&n);
        add |= n == ADD;
        dictate |= n == DICTATE;
        ready |= READY.contains(&n);
    }
    if !add && !dictate {
        Reading::Unknown
    } else if stop {
        Reading::Busy
    } else if (add && dictate) || ready {
        Reading::Idle
    } else {
        Reading::Unknown
    }
}

/// Lives entirely on the COM worker. Cache just the composer element for each
/// window so a long conversation never needs a full scan on each poll.
struct Detector {
    uia: IUIAutomation,
    anchors: IUIAutomationCondition,
    controls: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
    groups: HashMap<isize, IUIAutomationElement>,
}

impl Detector {
    fn new() -> Result<Self> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(v2) = uia.cast::<IUIAutomation2>() {
                let _ = v2.SetConnectionTimeout(1200);
                let _ = v2.SetTransactionTimeout(1200);
            }
            let button = uia.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ButtonControlTypeId.0),
            )?;
            let names = |values: &[&str]| -> Result<IUIAutomationCondition> {
                let list = values
                    .iter()
                    .map(|&name| {
                        uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name))
                            .map(Some)
                    })
                    .collect::<Result<Vec<_>>>()?;
                uia.CreateAndCondition(&button, &uia.CreateOrConditionFromNativeArray(&list)?)
            };
            let anchors = names(&[DICTATE, ADD])?;
            let controls = names(&[&[DICTATE, ADD][..], STOP, READY].concat())?;
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_NamePropertyId)?;
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            Ok(Self {
                uia,
                anchors,
                controls,
                cache,
                groups: HashMap::new(),
            })
        }
    }

    fn locate(&self, hwnd: HWND) -> Result<IUIAutomationElement> {
        unsafe {
            let window = self.uia.ElementFromHandle(hwnd)?;
            let anchor = window.FindFirst(TreeScope_Descendants, &self.anchors)?;
            self.uia.RawViewWalker()?.GetParentElement(&anchor)
        }
    }

    fn sample(&self, parent: &IUIAutomationElement) -> Result<Reading> {
        unsafe {
            // Scope is only the matching composer's direct children. A Stop
            // elsewhere, e.g. in a transcript, must not count as generation.
            let buttons =
                parent.FindAllBuildCache(TreeScope_Children, &self.controls, &self.cache)?;
            let labels = (0..buttons.Length()?)
                .map(|i| buttons.GetElement(i)?.CachedName().map(|s| s.to_string()))
                .collect::<Result<Vec<_>>>()?;
            Ok(classify(labels.iter().map(String::as_str)))
        }
    }

    fn read(&mut self, hwnd: HWND) -> Reading {
        let key = hwnd.0 as isize;
        if let Some(group) = self.groups.get(&key) {
            if let Ok(reading @ (Reading::Busy | Reading::Idle)) = self.sample(group) {
                return reading;
            }
            self.groups.remove(&key);
        }
        let Ok(group) = self.locate(hwnd) else {
            return Reading::Unknown;
        };
        let result = self.sample(&group).unwrap_or(Reading::Unknown);
        if result != Reading::Unknown {
            self.groups.insert(key, group);
        }
        // A different chat may now occupy this window. Idle is a completion
        // signal only when sampled on the same cached composer as Stop.
        if result == Reading::Idle {
            Reading::FreshIdle
        } else {
            result
        }
    }
}

// Require two successive idle samples. A lost accessibility tree, a closed
// window, or starting the island next to an idle chat is never a completion.
#[derive(Default)]
struct Cycle {
    last_busy: Option<Instant>,
    idle_seen: bool,
    finished: bool,
}
impl Cycle {
    fn step(&mut self, now: Instant, reading: Reading) -> Option<Reply> {
        if self
            .last_busy
            .is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(3))
        {
            self.last_busy = None;
            self.idle_seen = false;
        }
        match reading {
            Reading::Busy => {
                self.last_busy = Some(now);
                self.idle_seen = false;
                self.finished = false;
            }
            Reading::Idle if self.last_busy.is_some() => {
                if self.idle_seen {
                    self.last_busy = None;
                    self.finished = true;
                }
                self.idle_seen = true;
            }
            Reading::FreshIdle => {
                self.last_busy = None;
                self.idle_seen = false;
            }
            Reading::Unknown => self.idle_seen = false,
            Reading::Idle => {}
        }
        self.reply(now)
    }

    fn reply(&self, now: Instant) -> Option<Reply> {
        if self
            .last_busy
            .is_some_and(|t| now.saturating_duration_since(t) <= Duration::from_secs(3))
        {
            Some(Reply::Generating)
        } else if self.finished {
            // The board decides when to stop highlighting or dismiss a result.
            Some(Reply::Finished)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Tracker {
    serial: u64,
    windows: HashMap<isize, (u64, Cycle)>,
}

impl Tracker {
    fn retain(&mut self, alive: &[HWND]) {
        self.windows
            .retain(|key, _| alive.iter().any(|w| w.0 as isize == *key));
    }

    fn record(&mut self, window: isize, reading: Reading, now: Instant) {
        if reading == Reading::Busy && !self.windows.contains_key(&window) {
            self.serial += 1;
            self.windows.insert(window, (self.serial, Cycle::default()));
        }
        if let Some((_, cycle)) = self.windows.get_mut(&window) {
            cycle.step(now, reading);
        }
    }

    fn snapshot(&self, now: Instant) -> Vec<Status> {
        let mut values: Vec<_> = self
            .windows
            .iter()
            .filter_map(|(&window, (id, cycle))| {
                Some(Status {
                    id: *id,
                    window,
                    reply: cycle.reply(now)?,
                })
            })
            .collect();
        // EnumWindows follows z-order. Activating a window must not renumber it.
        values.sort_unstable_by_key(|s| s.id);
        values
    }
}

type Shared = Arc<Mutex<Tracker>>;
pub struct Watcher {
    shared: Shared,
    // Dropping the watcher disconnects this channel and wakes the worker.
    _lifetime: mpsc::Sender<()>,
}
impl Watcher {
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(Tracker::default()));
        let out = shared.clone();
        let (tx, rx) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("chatgpt-controls".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() {
                    watch(out, rx);
                    unsafe { CoUninitialize() };
                }
            });
        Self {
            shared,
            _lifetime: tx,
        }
    }

    pub fn current(&self) -> Vec<Status> {
        self.shared
            .lock()
            .map(|rows| rows.snapshot(Instant::now()))
            .unwrap_or_default()
    }
}

fn watch(out: Shared, rx: mpsc::Receiver<()>) {
    let Ok(mut detector) = Detector::new() else {
        return;
    };
    while matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        let windows = presence::chat_windows();
        let alive = |key: &isize| windows.iter().any(|w| w.0 as isize == *key);
        detector.groups.retain(|k, _| alive(k));
        if let Ok(mut rows) = out.lock() {
            rows.retain(&windows);
        }
        for &hwnd in &windows {
            // UIA can block. Never hold the snapshot lock during a COM call,
            // and let each window's busy signal expire independently.
            // An opt-out during one call must stop the rest of the scan.
            if !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                return;
            }
            let reading = detector.read(hwnd);
            if let Ok(mut rows) = out.lock() {
                rows.record(hwnd.0 as isize, reading, Instant::now());
            }
        }
        let delay = if windows.is_empty() {
            1600
        } else if detector.groups.is_empty() {
            1000
        } else {
            420
        };
        if !matches!(
            rx.recv_timeout(Duration::from_millis(delay)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_needs_composer_controls() {
        assert_eq!(classify(["Stop"]), Reading::Unknown);
        assert_eq!(classify(["Stop recording", DICTATE, ADD]), Reading::Idle);
        assert_eq!(classify(["Stop", DICTATE, ADD]), Reading::Busy);
        assert_eq!(classify(["Stop generating", ADD]), Reading::Busy);
        assert_eq!(classify([DICTATE, "Send"]), Reading::Idle);
        assert_eq!(classify([ADD]), Reading::Unknown);
    }

    #[test]
    fn debounce_and_retain_completion() {
        let mut c = Cycle::default();
        let t = Instant::now();
        let mut step = |ms, r| c.step(t + Duration::from_millis(ms), r);
        use Reading::*;
        assert_eq!(step(0, Idle), None);
        assert_eq!(step(400, Busy), Some(Reply::Generating));
        assert_eq!(step(800, Idle), Some(Reply::Generating));
        assert_eq!(step(1200, Busy), Some(Reply::Generating));
        assert_eq!(step(1600, Idle), Some(Reply::Generating));
        assert_eq!(step(2000, Idle), Some(Reply::Finished));
        assert_eq!(step(10001, Idle), Some(Reply::Finished));
        assert_eq!(step(10500, Busy), Some(Reply::Generating));
    }

    #[test]
    fn concurrent_windows_finish_and_restart_independently() {
        use Reading::*;
        let now = Instant::now();
        let mut tracker = Tracker::default();
        tracker.record(77, FreshIdle, now); // Idle windows consume no IDs.
        tracker.record(42, Busy, now);
        tracker.record(10, Busy, now);
        let rows = tracker.snapshot(now);
        assert_eq!(
            rows.iter().map(|s| (s.id, s.window)).collect::<Vec<_>>(),
            [(1, 42), (2, 10)]
        );
        tracker.record(10, Idle, now);
        tracker.record(42, Busy, now);
        tracker.record(10, Idle, now);
        let rows = tracker.snapshot(now);
        assert_eq!(rows[0].reply, Reply::Generating);
        assert_eq!(rows[1].reply, Reply::Finished);
        let later = now + Duration::from_secs(30);
        assert_eq!(tracker.snapshot(later), vec![rows[1]]);
        tracker.record(10, Busy, later);
        let rows = tracker.snapshot(later);
        assert_eq!((rows[0].id, rows[0].reply), (2, Reply::Generating));
        tracker.retain(&[HWND(42usize as _)]);
        assert!(tracker.snapshot(later).is_empty());
        tracker.record(10, Busy, later);
        assert_eq!(tracker.snapshot(later)[0].id, 3);
    }

    #[test]
    fn replacing_the_composer_cannot_finish_the_previous_chat() {
        let mut c = Cycle::default();
        let t = Instant::now();
        c.step(t, Reading::Busy);
        c.step(t, Reading::Idle);
        assert_eq!(c.step(t, Reading::FreshIdle), None);
        assert_eq!(c.step(t, Reading::Idle), None);
    }

    #[test]
    fn missing_window_never_finishes() {
        let mut c = Cycle::default();
        let t = Instant::now();
        c.step(t, Reading::Busy);
        c.step(t + Duration::from_secs(1), Reading::Unknown);
        assert_eq!(c.step(t + Duration::from_secs(4), Reading::Unknown), None);
        assert_eq!(c.step(t + Duration::from_secs(5), Reading::Idle), None);
        assert_eq!(c.step(t + Duration::from_secs(6), Reading::Idle), None);
    }

    #[test]
    #[ignore = "reads ChatGPT desktop composer button state on this desktop"]
    fn desktop_signal() {
        let watcher = Watcher::start();
        for _ in 0..28 {
            thread::sleep(Duration::from_millis(250));
            if let Some(status) = watcher
                .current()
                .into_iter()
                .find(|s| s.reply == Reply::Generating)
            {
                for side in [20, 28, 40] {
                    let image = status
                        .icon(side as f32 / 20.)
                        .expect("ChatGPT desktop icon");
                    assert_eq!((image.width(), image.height()), (side, side));
                    assert!(image.pixels().iter().any(|p| p.alpha() > 200));
                    assert!(image.pixels().iter().any(|p| p.alpha() == 0));
                }
                return;
            }
        }
        panic!("No generating state observed. Run with a reply in progress.");
    }
}

#[cfg(test)]
#[path = "uiatest.rs"]
mod native_test;
