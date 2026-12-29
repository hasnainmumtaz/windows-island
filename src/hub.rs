//! Connect the built-in sources to the same model as published Rust events.
use crate::{
    chat::{Reply, Status},
    media::Track,
    model::{ChatBadge, Clocks, Focus, Glance, Mode, Phase},
    stopwatch::Stopwatch,
};
use island_core::{Activity, Board, Entry, Key, Kind, State};
use std::time::Instant;

pub const MUSIC: Key = Key::Local("media");
pub const TIMER: Key = Key::Local("focus");
pub const STOPWATCH: Key = Key::Local("stopwatch");
pub const ROWS: usize = 4;

pub fn chat_key(id: u64) -> Key {
    Key::Instance("chat", id)
}
pub fn is_chat(key: &Key) -> bool {
    matches!(key, Key::Instance("chat", _))
}

#[derive(Default)]
pub struct Hub {
    pub board: Board,
    pub offset: usize,
    pub selected: Option<Key>,
    // Includes acknowledged completions until the watcher reports the next cycle.
    chats: Vec<Status>,
}

impl Hub {
    pub fn sync_chats(&mut self, next: Vec<Status>, now: Instant) -> bool {
        if next == self.chats {
            return false;
        }
        for old in &self.chats {
            if !next.iter().any(|s| s.id == old.id) {
                self.board.remove(&chat_key(old.id));
            }
        }
        for status in &next {
            // Don't bring back a dismissed reply just because another window changed.
            if self.chats.contains(status) {
                continue;
            }
            let id = status.id;
            let state = if status.reply == Reply::Generating {
                State::Running
            } else {
                State::Succeeded
            };
            self.board.instance(
                "chat",
                id,
                Activity::new(format!("chat.{id}"), format!("Chat {id}"), Kind::Ai).state(state),
                now,
            );
        }
        self.chats = next;
        true
    }
    pub fn chat_icon(&self, scale: f32) -> Option<tiny_skia::Pixmap> {
        self.chats.iter().find_map(|s| s.icon(scale))
    }
    pub fn visible_chats(&self) -> impl Iterator<Item = Status> + '_ {
        self.chats
            .iter()
            .copied()
            .filter(|s| self.board.get(&chat_key(s.id)).is_some())
    }
    pub fn badge(&self, logo: bool) -> Option<ChatBadge> {
        let mut b = ChatBadge {
            logo,
            ..Default::default()
        };
        for status in self.visible_chats() {
            match status.reply {
                Reply::Generating => b.active += 1,
                Reply::Finished => b.done += 1,
            }
        }
        (b.total() > 0).then_some(b)
    }

    pub fn set_timer(&mut self, timer: &Focus, now: Instant) {
        if timer.phase == Phase::Ready {
            self.board.remove(&TIMER);
            return;
        }
        let state = if timer.phase == Phase::Done {
            State::Succeeded
        } else {
            State::Running
        };
        self.board.local(
            "focus",
            Activity::new("focus", "Focus timer", Kind::Task).state(state),
            now,
        );
    }
    pub fn set_stopwatch(&mut self, watch: &Stopwatch, now: Instant) {
        // Stopping freezes the reading. Only Reset removes it from the board,
        // so Clear done and the expiry of completed activities leave it alone.
        if watch.is_visible() {
            self.board.local(
                "stopwatch",
                Activity::new("stopwatch", "Stopwatch", Kind::Task),
                now,
            );
        } else {
            self.board.remove(&STOPWATCH);
        }
    }
    pub fn set_music(&mut self, track: Option<&Track>, now: Instant) {
        if let Some(t) = track {
            self.board.local(
                "media",
                Activity::new("media", &t.title, Kind::Task).detail(&t.artist),
                now,
            );
        } else {
            self.board.remove(&MUSIC);
        }
    }
    pub fn normalize(&mut self, now: Instant) -> bool {
        let expired = self.board.expire(now);
        let last = self.board.len().saturating_sub(1) / ROWS * ROWS;
        self.offset = self.offset.min(last);
        if let Some(key) = &self.selected {
            if self.board.get(key).is_none() {
                self.selected = None;
            }
        }
        expired
    }
    pub fn detail(&self) -> Option<&Entry> {
        self.selected.as_ref().and_then(|k| self.board.get(k))
    }

    // Clocks have their own space on the island, separate from the
    // neighboring activity and its +N badge.
    pub fn activity_count(&self) -> usize {
        self.board.len()
            - usize::from(self.board.get(&TIMER).is_some())
            - usize::from(self.board.get(&STOPWATCH).is_some())
    }

    pub fn activity_lead(&self, now: Instant) -> Option<&Entry> {
        self.board
            .lead_where(now, |e| !matches!(e.key, TIMER | STOPWATCH))
    }

    pub fn activity_mode(&self, now: Instant, logo: bool) -> Mode {
        let face = match self.activity_lead(now).map(|e| &e.key) {
            None => Glance::Idle,
            Some(key) if is_chat(key) => self.badge(logo).map(Glance::Chat).unwrap_or(Glance::Idle),
            Some(&MUSIC) => Glance::Music,
            Some(_) => Glance::Work,
        };
        let represented = match face {
            Glance::Chat(b) => b.total(),
            Glance::Idle => 0,
            _ => 1,
        };
        if self.activity_count() > represented {
            Mode::Group(face)
        } else {
            face.face()
        }
    }

    pub fn mode(&self, now: Instant, logo: bool) -> Mode {
        let focus = self.board.get(&TIMER).is_some_and(|e| e.eligible(now));
        let watch = self.board.get(&STOPWATCH).is_some();
        let row = match (focus, watch) {
            (true, true) => Clocks::Both,
            (true, false) => Clocks::Focus,
            (false, true) => Clocks::Stopwatch,
            (false, false) => return self.activity_mode(now, logo),
        };
        Mode::Clocks {
            row,
            activity: self.activity_count() > 0,
            notice: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn active(id: u64) -> Status {
        Status::sample(id, Reply::Generating)
    }
    fn done(id: u64) -> Status {
        Status::sample(id, Reply::Finished)
    }

    fn clocks(row: Clocks, activity: bool) -> Mode {
        Mode::Clocks {
            row,
            activity,
            notice: false,
        }
    }

    #[test]
    fn stopped_reading_survives_clearing_and_expiry_until_reset() {
        let now = Instant::now();
        let mut hub = Hub::default();
        let mut watch = Stopwatch::default();
        for (seconds, phase) in [(0, Phase::Running), (15, Phase::Paused)] {
            let at = now + Duration::from_secs(seconds);
            watch.toggle(at);
            hub.set_stopwatch(&watch, at);
            assert_eq!(watch.phase(), phase);
            assert_eq!(hub.mode(at, false), clocks(Clocks::Stopwatch, false));
        }
        let stop = now + Duration::from_secs(30);
        watch.stop(stop);
        hub.set_stopwatch(&watch, stop);
        assert!(!hub.board.get(&STOPWATCH).unwrap().dismissible());
        hub.board.clear_completed();
        let later = now + Duration::from_secs(86400);
        hub.normalize(later);
        assert_eq!(hub.mode(later, false), clocks(Clocks::Stopwatch, false));
        assert_eq!(watch.time(later), "00:15");
        watch.toggle(later);
        hub.set_stopwatch(&watch, later);
        assert_eq!(watch.time(later + Duration::from_secs(1)), "00:16");
        assert_eq!(hub.mode(later, false), clocks(Clocks::Stopwatch, false));
        watch.reset();
        hub.set_stopwatch(&watch, later);
        assert_eq!(hub.mode(later, false), Mode::Idle);
    }

    #[test]
    fn both_clocks_leave_the_activity_slot_free_for_media() {
        let now = Instant::now();
        let mut hub = Hub::default();
        let mut watch = Stopwatch::default();
        let mut timer = Focus::default();
        watch.toggle(now);
        hub.set_stopwatch(&watch, now);
        assert_eq!(hub.activity_mode(now, false), Mode::Idle);
        timer.toggle(now);
        hub.set_timer(&timer, now);
        assert_eq!(hub.activity_count(), 0);
        assert_eq!(hub.mode(now, false), clocks(Clocks::Both, false));
        assert_eq!(hub.activity_mode(now, false), Mode::Idle);
        hub.set_music(Some(&Track::sample()), now);
        assert_eq!(hub.mode(now, false), clocks(Clocks::Both, true));
        assert_eq!(hub.activity_mode(now, false), Mode::Music);
        watch.toggle(now);
        hub.set_stopwatch(&watch, now);
        assert_eq!(hub.activity_count(), 1);
        assert_eq!(hub.activity_mode(now, false), Mode::Music);
        assert!(!hub.board.get(&STOPWATCH).unwrap().dismissible());
        assert_eq!(hub.mode(now, false), clocks(Clocks::Both, true));
        watch.stop(now);
        hub.set_stopwatch(&watch, now);
        assert!(hub.board.get(&STOPWATCH).is_some());
        assert_eq!(hub.mode(now, false), clocks(Clocks::Both, true));
        assert_eq!(hub.activity_mode(now, false), Mode::Music);
        watch.reset();
        hub.set_stopwatch(&watch, now);
        assert!(hub.board.get(&STOPWATCH).is_none());
        assert_eq!(hub.mode(now, false), clocks(Clocks::Focus, true));
        assert_eq!(hub.activity_mode(now, false), Mode::Music);
    }

    #[test]
    fn activity_slot_keeps_chats_and_work_visible_alongside_both_clocks() {
        let now = Instant::now();
        let mut hub = Hub::default();
        let mut watch = Stopwatch::default();
        watch.toggle(now);
        hub.set_stopwatch(&watch, now);
        let mut timer = Focus::default();
        timer.set_duration(1);
        timer.toggle(now);
        hub.set_timer(&timer, now);
        hub.sync_chats(vec![active(1), active(2)], now);
        let chat = hub.badge(true).unwrap();
        assert_eq!(hub.activity_mode(now, true), Mode::Chat(chat));
        let build = Activity::new("compile", "Build", Kind::Build);
        hub.board.publish(build.clone(), now);
        let later = now + Duration::from_secs(1);
        assert!(timer.tick(later));
        hub.set_timer(&timer, later);
        assert_eq!(hub.board.lead(later).unwrap().key, TIMER);
        assert_eq!(hub.activity_count(), 3);
        assert_eq!(
            hub.activity_mode(later, true),
            Mode::Group(Glance::Chat(chat))
        );
        hub.board.publish(build.state(State::Failed), later);
        assert_eq!(hub.mode(later, true), clocks(Clocks::Both, true));
        assert_eq!(hub.activity_lead(later).unwrap().event.state, State::Failed);
        assert_eq!(hub.activity_mode(later, true), Mode::Group(Glance::Work));
        let expired = later + Duration::from_secs(10);
        assert_eq!(hub.mode(expired, true), clocks(Clocks::Stopwatch, true));
        assert_eq!(
            hub.activity_mode(expired, true),
            Mode::Group(Glance::Chat(chat))
        );
        watch.stop(expired);
        hub.set_stopwatch(&watch, expired);
        assert_eq!(hub.mode(expired, true), clocks(Clocks::Stopwatch, true));
        watch.reset();
        hub.set_stopwatch(&watch, expired);
        assert_eq!(hub.mode(expired, true), Mode::Group(Glance::Chat(chat)));
    }

    #[test]
    fn no_double_counting_parallel_replies() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.sync_chats(vec![active(1), active(2)], t);
        let b = ChatBadge {
            active: 2,
            done: 0,
            logo: true,
        };
        assert_eq!(h.mode(t, true), Mode::Chat(b));
        h.sync_chats(vec![done(1), active(2)], t);
        let b = ChatBadge {
            active: 1,
            done: 1,
            logo: true,
        };
        assert_eq!(h.mode(t, true), Mode::Chat(b));
        h.board
            .publish(Activity::new("compile", "Build", Kind::Build), t);
        assert_eq!(h.mode(t, true), Mode::Group(Glance::Chat(b)));
        h.board.remove(&chat_key(1));
        h.sync_chats(vec![done(1), active(2), active(7)], t);
        assert_eq!(
            h.visible_chats().map(|s| s.id).collect::<Vec<_>>(),
            vec![2, 7]
        );
        h.sync_chats(vec![active(1), active(7)], t);
        assert!(h.board.get(&chat_key(2)).is_none());
        assert!(h.board.get(&chat_key(1)).is_some());
    }

    #[test]
    fn a_finished_reply_survives_behind_a_build_failure() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.sync_chats(vec![active(1)], t);
        h.sync_chats(vec![done(1)], t);
        h.board.publish(
            Activity::new("desktop", "Desktop build", Kind::Build).state(State::Failed),
            t,
        );
        assert_eq!(h.mode(t, true), Mode::Group(Glance::Work));
        assert_eq!(
            h.mode(t + Duration::from_secs(10), true),
            Mode::Group(Glance::Idle)
        );
        h.board.clear_completed();
        assert!(h.board.any_attention());
        assert_eq!(h.board.len(), 1);
    }

    #[test]
    fn clear_done_while_another_chat_is_running() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.sync_chats(vec![done(1), active(2)], t);
        h.board.clear_completed();
        h.sync_chats(vec![done(1), done(2)], t);
        assert_eq!(h.board.len(), 1);
        assert_eq!(h.visible_chats().next(), Some(done(2)));
        h.sync_chats(vec![], t);
        assert!(h.board.is_empty());
    }
}
