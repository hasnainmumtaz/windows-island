//! A bounded, in-memory activity board. No windows, background threads or I/O.
//! Pass a monotonic time to make priority and expiry deterministic in tests.
pub use island_sdk::{Activity, Kind, State};
use std::{
    cmp::Reverse,
    time::{Duration, Instant},
};

/// Tool IDs share a local namespace. Tool publishers cannot replace host-owned activities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Local(&'static str),
    /// Distinct instances of a host-owned source, such as desktop windows.
    Instance(&'static str, u64),
    Tool(String),
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub key: Key,
    pub event: Activity,
    pub since: Instant,
    changed: Instant,
    heartbeat: Instant,
    order: u64,
}

pub fn terminal(s: State) -> bool {
    matches!(s, State::Succeeded | State::Failed | State::Cancelled)
}

// Retention is independent of the short-lived priority of a fresh notification.
fn retention(state: State) -> u8 {
    match state {
        State::Succeeded | State::Cancelled | State::Removed => 0,
        State::Ready => 1,
        State::Running | State::Waiting | State::Failed => 2,
    }
}

impl Entry {
    pub fn age(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.since)
    }
    /// Time since the latest snapshot, including identical heartbeats.
    pub fn last_seen_ago(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.heartbeat)
    }
    pub fn changed_ago(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.changed)
    }
    pub fn finished(&self) -> bool {
        terminal(self.event.state)
    }
    pub fn dismissible(&self) -> bool {
        self.finished() || self.event.state == State::Waiting
    }
    pub fn needs_attention(&self) -> bool {
        matches!(self.event.state, State::Failed | State::Waiting)
    }

    // Completed jobs move into the inbox after a short appearance. Clear done
    // does not remove failures or requests for input.
    fn priority(&self, now: Instant) -> u8 {
        let fresh = self.changed_ago(now) < Duration::from_secs(8);
        match self.event.state {
            State::Failed if fresh => 100,
            State::Waiting if fresh => 95,
            State::Succeeded | State::Cancelled if fresh => 90,
            State::Ready if fresh => 75,
            State::Running if self.event.kind == Kind::Ai => 65,
            State::Running if matches!(self.event.kind, Kind::Build | Kind::Test) => 60,
            State::Running => 55,
            State::Failed => 45,
            State::Waiting => 40,
            State::Ready => 20,
            State::Succeeded | State::Cancelled => 10,
            State::Removed => 0,
        }
    }
    /// Older outcomes stay reachable without taking the main display forever.
    pub fn eligible(&self, now: Instant) -> bool {
        self.priority(now) >= 50
    }
}

#[derive(Default, Debug)]
pub struct Board {
    entries: Vec<Entry>,
    serial: u64,
}

impl Board {
    /// Host-owned entries are outside the external quota.
    pub const LIMIT: usize = 32;
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self, key: &Key) -> Option<&Entry> {
        self.entries.iter().find(|e| &e.key == key)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn any_attention(&self) -> bool {
        self.entries.iter().any(Entry::needs_attention)
    }
    pub fn remove(&mut self, key: &Key) -> bool {
        let n = self.len();
        self.entries.retain(|e| &e.key != key);
        self.len() != n
    }
    pub fn clear_completed(&mut self) {
        self.entries
            .retain(|e| !matches!(e.event.state, State::Succeeded | State::Cancelled))
    }
    pub fn clear_tools(&mut self) {
        self.entries.retain(|e| !matches!(e.key, Key::Tool(_)))
    }
    /// Existing IDs always update in place. At capacity, evict successes and
    /// cancellations first, then ready entries, then running, waiting and failed
    /// entries. Ties go to the oldest state or kind change. Ignore a new ID
    /// if all retained tools outrank it. Local entries never compete for slots.
    pub fn publish(&mut self, event: Activity, now: Instant) -> bool {
        self.apply(Key::Tool(event.id.clone()), event, now)
    }
    pub fn local(&mut self, name: &'static str, event: Activity, now: Instant) -> bool {
        self.apply(Key::Local(name), event, now)
    }

    pub fn instance(
        &mut self,
        source: &'static str,
        id: u64,
        event: Activity,
        now: Instant,
    ) -> bool {
        self.apply(Key::Instance(source, id), event, now)
    }

    fn apply(&mut self, key: Key, event: Activity, now: Instant) -> bool {
        if event.state == State::Removed {
            return self.remove(&key);
        }
        if let Some(i) = self.entries.iter().position(|e| e.key == key) {
            let prev = &mut self.entries[i];
            prev.heartbeat = now;
            if prev.event == event {
                return false;
            }
            // A progress update or a changed subtitle must not steal focus.
            if prev.event.state != event.state || prev.event.kind != event.kind {
                if terminal(prev.event.state) || prev.event.kind != event.kind {
                    prev.since = now;
                }
                self.serial += 1;
                prev.changed = now;
                prev.order = self.serial;
            }
            prev.event = event;
            return true;
        }
        if matches!(key, Key::Tool(_))
            && self
                .entries
                .iter()
                .filter(|e| matches!(e.key, Key::Tool(_)))
                .count()
                >= Self::LIMIT
        {
            if let Some((i, oldest)) = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| matches!(e.key, Key::Tool(_)))
                .min_by_key(|(_, e)| (retention(e.event.state), e.order))
            {
                if retention(event.state) < retention(oldest.event.state) {
                    return false;
                }
                self.entries.remove(i);
            }
        }
        self.serial += 1;
        self.entries.push(Entry {
            key,
            event,
            since: now,
            changed: now,
            heartbeat: now,
            order: self.serial,
        });
        true
    }

    /// A server must refresh its presence. Never leave a dead watcher marked ready.
    /// General tools may be silent for much longer, e.g. during a local build.
    pub fn expire(&mut self, now: Instant) -> bool {
        let n = self.len();
        self.entries.retain(|e| {
            if !matches!(e.key, Key::Tool(_)) || e.finished() {
                return true;
            }
            let ttl = if e.event.kind == Kind::Server {
                35
            } else {
                3600
            };
            now.saturating_duration_since(e.heartbeat) < Duration::from_secs(ttl)
        });
        self.len() != n
    }

    pub fn ordered(&self, now: Instant) -> Vec<&Entry> {
        let mut rows: Vec<_> = self.entries.iter().collect();
        rows.sort_unstable_by_key(|e| Reverse((e.priority(now), e.order)));
        rows
    }
    pub fn lead(&self, now: Instant) -> Option<&Entry> {
        self.lead_where(now, |_| true)
    }
    /// Pick the highest-priority eligible match without building a sorted list.
    pub fn lead_where(&self, now: Instant, include: impl Fn(&Entry) -> bool) -> Option<&Entry> {
        self.entries
            .iter()
            .filter(|e| include(e) && e.eligible(now))
            .max_by_key(|e| (e.priority(now), e.order))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn job(id: &str, s: State) -> Activity {
        Activity::new(id, "Site", Kind::Build).state(s)
    }
    #[test]
    fn filtered_lead_observes_priority_order_and_expiry() {
        let now = Instant::now();
        let mut board = Board::new();
        board.publish(job("first", State::Succeeded), now);
        board.publish(job("second", State::Succeeded), now);
        board.local("alert", job("alert", State::Failed), now);
        let tools = |e: &Entry| matches!(e.key, Key::Tool(_));
        assert_eq!(board.lead(now).unwrap().event.id, "alert");
        assert_eq!(board.lead_where(now, tools).unwrap().event.id, "second");
        assert!(board
            .lead_where(now + Duration::from_secs(9), tools)
            .is_none());
    }
    #[test]
    fn new_failures_surface_but_no_completion_is_lost() {
        let t = Instant::now();
        let mut b = Board::new();
        b.local("chat", Activity::new("chat", "ChatGPT", Kind::Ai), t);
        b.publish(job("build", State::Failed), t);
        assert_eq!(b.lead(t).unwrap().event.state, State::Failed);
        assert_eq!(
            b.lead(t + Duration::from_secs(9)).unwrap().key,
            Key::Local("chat")
        );
        b.clear_completed();
        assert!(b.any_attention());
        assert_eq!(b.len(), 2);
        b.publish(job("build", State::Succeeded), t + Duration::from_secs(10));
        assert!(!b.any_attention());
        b.clear_completed();
        assert_eq!(b.len(), 1);
    }
    #[test]
    fn local_instances_are_distinct_from_publishers() {
        let mut b = Board::new();
        let t = Instant::now();
        b.instance("chat", 1, job("chat.1", State::Running), t);
        b.instance("chat", 2, job("chat.2", State::Succeeded), t);
        b.publish(job("chat.1", State::Failed), t);
        assert_eq!(b.len(), 3);
        b.clear_tools();
        assert_eq!(b.len(), 2);
        b.clear_completed();
        assert_eq!(b.lead(t).unwrap().key, Key::Instance("chat", 1));
    }

    #[test]
    fn keys_are_namespaced_and_removals_idempotent() {
        let mut b = Board::new();
        let t = Instant::now();
        b.local("chat", job("chat", State::Running), t);
        b.publish(job("chat", State::Running), t);
        assert_eq!(b.len(), 2);
        assert!(b.publish(job("chat", State::Removed), t));
        assert!(!b.publish(job("chat", State::Removed), t));
        assert!(b.get(&Key::Local("chat")).is_some());
    }
    #[test]
    fn heartbeats_and_progress_keep_order_and_start_time() {
        let mut b = Board::new();
        let t = Instant::now();
        b.publish(job("a", State::Running), t);
        b.publish(job("b", State::Running), t);
        assert!(!b.publish(job("a", State::Running), t + Duration::from_secs(2)));
        b.publish(
            job("a", State::Running).progress(20),
            t + Duration::from_secs(3),
        );
        assert_eq!(b.ordered(t)[0].event.id, "b");
        assert_eq!(b.ordered(t)[1].since, t);
    }
    #[test]
    fn abandoned_servers_expire_and_finished_rows_survive() {
        let mut b = Board::new();
        let t = Instant::now();
        let s = Activity::new("dev", "Web", Kind::Server)
            .state(State::Ready)
            .port(5173);
        b.publish(s.clone(), t);
        b.publish(job("a", State::Succeeded), t);
        b.publish(s, t + Duration::from_secs(10));
        assert!(!b.expire(t + Duration::from_secs(40)));
        assert!(b.expire(t + Duration::from_secs(46)));
        assert_eq!(b.len(), 1);
        assert!(b.lead(t + Duration::from_secs(50)).is_none());
    }
    #[test]
    fn capacity_considers_the_incoming_event_and_allows_existing_updates() {
        let mut b = Board::new();
        let t = Instant::now();
        b.publish(job("failure", State::Failed), t);
        b.publish(job("waiting", State::Waiting), t);
        for i in 2..Board::LIMIT {
            b.publish(job(&format!("j{i}"), State::Running), t);
        }
        assert!(b.get(&Key::Tool("waiting".into())).unwrap().dismissible());
        assert!(!b.get(&Key::Tool("j2".into())).unwrap().dismissible());
        for state in [State::Succeeded, State::Cancelled, State::Ready] {
            assert!(!b.publish(job("new", state), t));
        }
        assert!(b.publish(job("j2", State::Succeeded), t));
        assert!(b.publish(job("new", State::Ready), t));
        assert!(b.get(&Key::Tool("j2".into())).is_none());
        assert!(b.publish(job("build", State::Running), t));
        assert!(b.get(&Key::Tool("new".into())).is_none());
        assert!(b.get(&Key::Tool("failure".into())).is_some());
        assert_eq!(b.len(), Board::LIMIT);
    }
    #[test]
    fn bounded_under_burst() {
        let mut b = Board::new();
        let t = Instant::now();
        b.local("builtin", job("safe", State::Running), t);
        for j in 0..100 {
            b.publish(job(&format!("j{j}"), State::Succeeded), t);
        }
        assert_eq!(b.len(), Board::LIMIT + 1);
        assert_eq!(b.lead(t).unwrap().event.id, "j99");
        assert!(b.get(&Key::Local("builtin")).is_some());
    }
}
