//! Portable tray settings and standalone island positions.
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

// Fixed-point fractions keep positions comparable and preserve subpixel
// precision at 8K even when the work area changes between sessions.
const DISPLAYS: usize = 16;
const UNITS: f32 = 60_000.;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Winter {
    Auto,
    On,
    Off,
}

impl Winter {
    pub fn active(self, month: u16) -> bool {
        self == Self::On || (self == Self::Auto && matches!(month, 12 | 1 | 2))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Preferences {
    pub pinned: bool,
    pub hide_fullscreen: bool,
    pub show_volume: bool,
    pub show_microphone: bool,
    pub show_brightness: bool,
    pub focus_ring: bool,
    pub track_chat: bool,
    pub dock_skydive: bool,
    pub track_dev: bool,
    pub auto_update: bool,
    pub all_displays: bool,
    pub winter: Winter,
    positions: [Option<(u16, u16)>; DISPLAYS],
    displays: [Option<u128>; DISPLAYS],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            pinned: false,
            hide_fullscreen: true,
            show_volume: true,
            show_microphone: true,
            show_brightness: true,
            focus_ring: true,
            track_chat: true,
            dock_skydive: true,
            track_dev: true,
            auto_update: true,
            all_displays: true,
            winter: Winter::Auto,
            positions: [None; DISPLAYS],
            displays: [None; DISPLAYS],
        }
    }
}

impl Preferences {
    pub fn position(&self, display: usize) -> Option<(f32, f32)> {
        let (x, y) = (*self.positions.get(display)?)?;
        Some((x as f32 / UNITS, y as f32 / UNITS))
    }

    pub fn set_position(&mut self, display: usize, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if let Some(slot) = self.positions.get_mut(display) {
            let unit = |v: f32| (v.clamp(0., 1.) * UNITS).round() as u16;
            *slot = Some((unit(x), unit(y)));
        }
    }

    pub fn set_display_position(&mut self, index: usize, id: Option<u128>, x: f32, y: f32) {
        self.set_position(index, x, y);
        if self.position(index).is_some() {
            self.displays[index] = id;
        }
    }

    // The drawing surfaces still follow Windows' primary-first order. Match
    // saved coordinates by monitor, keeping disconnected ones after the live
    // slots. A legacy position has no identity until first seen at its index.
    pub fn align_displays(&mut self, current: impl Iterator<Item = Option<u128>>) -> bool {
        let old = *self;
        let mut pending = old.positions;
        self.reset_positions();
        let mut next = 0;
        for (index, id) in current.take(DISPLAYS).enumerate() {
            next += 1;
            let source = id
                .and_then(|id| old.displays.iter().position(|saved| *saved == Some(id)))
                .or_else(|| old.displays[index].is_none().then_some(index));
            if let Some(position) = source.and_then(|slot| pending[slot].take()) {
                self.positions[index] = Some(position);
                self.displays[index] = id;
            }
        }
        // An offline legacy slot cannot be identified yet. Preserve its
        // original index even when intermediate displays have no saved position.
        for (slot, position) in pending.iter_mut().enumerate().skip(next) {
            if old.displays[slot].is_none() {
                self.positions[slot] = position.take();
            }
        }
        for (slot, position) in pending.into_iter().enumerate() {
            if let Some(position) = position {
                while next < DISPLAYS && self.positions[next].is_some() {
                    next += 1;
                }
                if next == DISPLAYS {
                    break;
                }
                self.positions[next] = Some(position);
                self.displays[next] = old.displays[slot];
            }
        }
        *self != old
    }

    pub fn reset_positions(&mut self) {
        self.positions.fill(None);
        self.displays.fill(None);
    }

    fn parse(text: &str) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid island settings");
        if text.contains('\0') {
            return Err(invalid());
        }
        let mut prefs = Self::default();
        let mut has_settings = false;
        for line in text.trim_start_matches('\u{feff}').lines() {
            if line.trim_start().starts_with('[') {
                break;
            }
            let line = line.trim();
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            let (key, raw) = line.split_once('=').ok_or_else(invalid)?;
            if key.trim().is_empty() {
                return Err(invalid());
            }
            has_settings = true;
            let value = raw
                .split([';', '#'])
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let key = key.trim().to_ascii_lowercase();
            if let Some(index) = key
                .strip_prefix("display_")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|i| *i < DISPLAYS && key == format!("display_{i}"))
            {
                if value.len() != 32 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid());
                }
                prefs.displays[index] =
                    Some(u128::from_str_radix(&value, 16).map_err(|_| invalid())?);
                continue;
            }
            if let Some(index) = key
                .strip_prefix("position_")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|i| *i < DISPLAYS && key == format!("position_{i}"))
            {
                if let Some((x, y)) = value.split_once(',') {
                    if let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>()) {
                        if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) {
                            prefs.set_position(index, x, y);
                        }
                    }
                }
                continue;
            }
            let switch = match key.as_str() {
                "winter" => {
                    prefs.winter = match value.as_str() {
                        "auto" => Winter::Auto,
                        "on" => Winter::On,
                        "off" => Winter::Off,
                        _ => return Err(invalid()),
                    };
                    continue;
                }
                "pinned" => &mut prefs.pinned,
                "hide_fullscreen" => &mut prefs.hide_fullscreen,
                "show_volume" => &mut prefs.show_volume,
                "show_microphone" => &mut prefs.show_microphone,
                "show_brightness" => &mut prefs.show_brightness,
                "focus_ring" => &mut prefs.focus_ring,
                "track_chat" => &mut prefs.track_chat,
                "dock_skydive" => &mut prefs.dock_skydive,
                "track_dev" => &mut prefs.track_dev,
                "auto_update" => &mut prefs.auto_update,
                "all_displays" => &mut prefs.all_displays,
                _ => continue,
            };
            *switch = match value.as_str() {
                "true" | "1" | "on" | "yes" => true,
                "false" | "0" | "off" | "no" => false,
                _ => return Err(invalid()),
            };
        }
        has_settings.then_some(prefs).ok_or_else(invalid)
    }

    // Keep comments and unknown settings, including sections from newer versions.
    fn render(&self, old: &str) -> String {
        let switches = [
            ("pinned", self.pinned),
            ("hide_fullscreen", self.hide_fullscreen),
            ("show_volume", self.show_volume),
            ("show_microphone", self.show_microphone),
            ("show_brightness", self.show_brightness),
            ("focus_ring", self.focus_ring),
            ("track_chat", self.track_chat),
            ("dock_skydive", self.dock_skydive),
            ("track_dev", self.track_dev),
            ("auto_update", self.auto_update),
            ("all_displays", self.all_displays),
        ];
        let mut settings: Vec<_> = switches
            .into_iter()
            .map(|(key, value)| (key.to_owned(), Some(value.to_string()), false))
            .collect();
        let winter = match self.winter {
            Winter::Auto => "auto",
            Winter::On => "on",
            Winter::Off => "off",
        };
        settings.push(("winter".into(), Some(winter.into()), false));
        settings.extend((0..DISPLAYS).map(|i| {
            let value = self.position(i).map(|(x, y)| format!("{x},{y}"));
            (format!("position_{i}"), value, false)
        }));
        settings.extend((0..DISPLAYS).map(|i| {
            let value = self.displays[i].map(|id| format!("{id:032x}"));
            (format!("display_{i}"), value, false)
        }));
        let mut out = String::new();
        let mut lines = old.trim_start_matches('\u{feff}').lines().peekable();
        while lines
            .peek()
            .is_some_and(|l| !l.trim_start().starts_with('['))
        {
            let line = lines.next().unwrap();
            if let Some((key, raw)) = line.split_once('=') {
                if let Some((_, value, seen)) = settings
                    .iter_mut()
                    .find(|(k, _, _)| key.trim().eq_ignore_ascii_case(k))
                {
                    *seen = true;
                    let comment = raw.find([';', '#']).map(|i| &raw[i..]);
                    if let Some(value) = value {
                        out.push_str(&format!("{key}={value}"));
                        if comment.is_some() {
                            out.push(' ');
                        }
                    } else if comment.is_none() {
                        continue;
                    }
                    out.push_str(comment.unwrap_or_default());
                    out.push('\n');
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
        }
        for (key, value, seen) in settings {
            if let (Some(value), false) = (value, seen) {
                out.push_str(&format!("{key}={value}\n"));
            }
        }
        for line in lines {
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

/// Only a successful read (or a genuine first launch) permits saving. In
/// particular, a lock clearing mid-session must not replace saved opt-outs
/// with fallback values when the user next moves the island.
pub struct SettingsFile {
    path: Option<PathBuf>,
    original: Option<String>,
    unsaved: bool,
}

impl SettingsFile {
    pub fn load() -> (Preferences, Self) {
        Self::open(env::current_exe().map(|exe| exe.with_file_name("island-settings.ini")))
    }

    fn read(path: &Path) -> io::Result<Option<String>> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn open(path: io::Result<PathBuf>) -> (Preferences, Self) {
        path.and_then(|path| {
            let original = Self::read(&path)?;
            let prefs = original
                .as_deref()
                .map(Preferences::parse)
                .transpose()?
                .unwrap_or_default();
            Ok((
                prefs,
                Self {
                    path: Some(path),
                    original,
                    unsaved: false,
                },
            ))
        })
        .unwrap_or_else(|_| {
            let prefs = Preferences {
                track_chat: false,
                dock_skydive: false,
                track_dev: false,
                auto_update: false,
                all_displays: false,
                ..Preferences::default()
            };
            (
                prefs,
                Self {
                    path: None,
                    original: None,
                    unsaved: false,
                },
            )
        })
    }

    pub fn warning(&self) -> Option<&'static str> {
        if self.path.is_none() {
            Some("Could not read island-settings.ini. Integrations and automatic updates started off. Changes apply only to this session. Check the file and restart.")
        } else if self.unsaved {
            Some("Could not save island-settings.ini. Changes apply only to this session. Check for file changes, locks or folder permissions and retry.")
        } else {
            None
        }
    }

    pub fn save(&mut self, prefs: &Preferences) {
        if let Some(path) = &self.path {
            self.unsaved = Self::write(path, &mut self.original, prefs).is_err();
        }
    }

    fn write(path: &Path, original: &mut Option<String>, prefs: &Preferences) -> io::Result<()> {
        if Self::read(path)? != *original {
            return Err(io::Error::other("Settings changed on disk"));
        }
        let old = original.as_deref().unwrap_or_default();
        let text = prefs.render(old);
        if old == text {
            return Ok(());
        }
        // A failed write cannot truncate the user's previous settings.
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        let result = result.and_then(|_| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        *original = Some(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winter_uses_the_local_season_until_overridden() {
        let mut prefs = Preferences::parse("track_chat=off").unwrap();
        assert_eq!(prefs.winter, Winter::Auto);
        for month in 1..=12 {
            assert_eq!(prefs.winter.active(month), !(3..=11).contains(&month));
            assert!(Winter::On.active(month));
            assert!(!Winter::Off.active(month));
        }
        for winter in [Winter::On, Winter::Off, Winter::Auto] {
            prefs.winter = winter;
            let saved = prefs.render("winter=auto # season\n");
            assert!(saved.contains("# season"));
            assert_eq!(Preferences::parse(&saved).unwrap(), prefs);
        }
        assert!(Preferences::parse("winter=maybe").is_err());
    }

    #[test]
    fn existing_settings_adopt_all_displays_once() {
        let mut prefs = Preferences::parse("track_chat=false\npinned=true").unwrap();
        assert!(prefs.all_displays);
        prefs.all_displays = false;
        assert_eq!(Preferences::parse(&prefs.render("")).unwrap(), prefs);
    }

    #[test]
    fn skydive_docks_by_default_and_remembers_opt_out() {
        let old = "track_chat=false\nall_displays=false\n";
        let mut prefs = Preferences::parse(old).unwrap();
        assert!(prefs.dock_skydive);
        prefs.dock_skydive = false;
        let saved = prefs.render(old);
        assert!(saved.contains("dock_skydive=false\n"));
        assert_eq!(Preferences::parse(&saved).unwrap(), prefs);
        assert_eq!(prefs.render(&saved), saved);
    }

    #[test]
    fn legacy_settings_enable_new_indicators_independently_of_volume() {
        let old = "show_volume=off\n";
        let mut prefs = Preferences::parse(old).unwrap();
        assert!(!prefs.show_volume);
        assert!(prefs.show_microphone && prefs.show_brightness);
        prefs.show_microphone = false;
        let saved = prefs.render(old);
        assert!(saved.contains("show_microphone=false\n"));
        assert!(saved.contains("show_brightness=true\n"));
        assert_eq!(Preferences::parse(&saved).unwrap(), prefs);
    }

    #[test]
    fn focus_ring_defaults_on_and_remembers_opt_out() {
        let old = "show_volume=off\n";
        let mut prefs = Preferences::parse(old).unwrap();
        assert!(prefs.focus_ring);
        prefs.focus_ring = false;
        let saved = prefs.render(old);
        assert!(saved.contains("focus_ring=false\n"));
        assert_eq!(Preferences::parse(&saved).unwrap(), prefs);
    }

    #[test]
    fn all_switch_combinations_round_trip() {
        for bits in 0..2048 {
            let prefs = Preferences {
                pinned: bits & 1 != 0,
                hide_fullscreen: bits & 2 != 0,
                show_volume: bits & 4 != 0,
                track_chat: bits & 8 != 0,
                track_dev: bits & 16 != 0,
                auto_update: bits & 32 != 0,
                all_displays: bits & 64 != 0,
                dock_skydive: bits & 128 != 0,
                show_microphone: bits & 256 != 0,
                show_brightness: bits & 512 != 0,
                focus_ring: bits & 1024 != 0,
                ..Preferences::default()
            };
            let text = prefs.render("");
            assert_eq!(text.lines().count(), 12);
            assert_eq!(Preferences::parse(&text).unwrap(), prefs);
            assert_eq!(prefs.render(&text), text);
        }
    }

    #[test]
    fn corrupt_identity_is_not_reassigned_like_a_legacy_position() {
        for id in ["", "123", "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"] {
            assert!(Preferences::parse(&format!("position_0=0.3,0.1\ndisplay_0={id}")).is_err());
        }
    }

    #[test]
    fn display_identity_migrates_legacy_slots_and_tracks_primary_swap() {
        let mut prefs = Preferences::parse("position_0=0.25,0.5\nposition_1=0.75,0.25\n").unwrap();
        let a = Some(1);
        let b = Some(2);
        assert!(prefs.align_displays([a, b].into_iter()));
        let mut prefs = Preferences::parse(&prefs.render("")).unwrap();
        assert!(!prefs.align_displays([a, b].into_iter()));
        assert!(prefs.align_displays([b, a].into_iter()));
        assert_eq!(prefs.position(0), Some((0.75, 0.25)));
        assert_eq!(prefs.position(1), Some((0.25, 0.5)));
        prefs.reset_positions();
        assert_eq!(prefs, Preferences::default());
    }

    #[test]
    fn sparse_legacy_position_waits_for_its_original_display_index() {
        let mut prefs = Preferences::default();
        prefs.set_position(2, 0.25, 0.5);
        assert!(!prefs.align_displays([Some(1)].into_iter()));
        prefs.align_displays([Some(1), Some(2), Some(3)].into_iter());
        prefs.align_displays([Some(3), Some(2), Some(1)].into_iter());
        assert_eq!(prefs.position(0), Some((0.25, 0.5)));
        assert_eq!(prefs.position(1), None);
    }

    #[test]
    fn removed_middle_display_keeps_its_position_until_reconnected() {
        let mut prefs = Preferences::default();
        let [a, b, c, d] = [Some(100), Some(200), Some(300), Some(400)];
        prefs.set_display_position(0, a, 0.1, 0.1);
        prefs.set_display_position(1, b, 0.2, 0.2);
        prefs.set_display_position(2, c, 0.3, 0.3);
        prefs.align_displays([a, c].into_iter());
        assert_eq!(prefs.position(1), Some((0.3, 0.3)));
        prefs.align_displays([d, a, c].into_iter());
        assert_eq!(prefs.position(0), None);
        prefs.set_display_position(0, d, 0.4, 0.4);
        let mut prefs = Preferences::parse(&prefs.render("")).unwrap();
        prefs.align_displays([c, d, b, a].into_iter());
        assert_eq!(prefs.position(0), Some((0.3, 0.3)));
        assert_eq!(prefs.position(1), Some((0.4, 0.4)));
        assert_eq!(prefs.position(2), Some((0.2, 0.2)));
        assert_eq!(prefs.position(3), Some((0.1, 0.1)));
    }

    #[test]
    fn unidentified_display_cannot_take_a_known_monitors_position() {
        let mut prefs = Preferences::default();
        prefs.set_display_position(0, Some(10), 0.5, 0.5);
        prefs.align_displays([None].into_iter());
        assert_eq!(prefs.position(0), None);
        prefs.set_display_position(0, None, 0.1, 0.1);
        assert!(!prefs.align_displays([None].into_iter()));
        prefs.align_displays([Some(10)].into_iter());
        assert_eq!(prefs.position(0), Some((0.5, 0.5)));
    }

    #[test]
    fn positions_survive_restart_and_reset_without_touching_other_settings() {
        let old =
            "pinned=true\nposition_0=0.25,0.5 ; main\nposition_98=other\n[v2]\nposition_1=0,1\n";
        let mut prefs = Preferences::parse(old).unwrap();
        assert_eq!(prefs.position(0), Some((0.25, 0.5)));
        assert_eq!(prefs.position(1), None);
        prefs.set_position(0, 0.75, 0.25);
        prefs.set_position(1, -1., 2.);
        prefs.set_position(15, 0.123456, 0.654321);
        let text = prefs.render(old);
        assert!(text.contains("position_0=0.75,0.25 ; main"));
        assert!(text.ends_with("[v2]\nposition_1=0,1\n"));
        assert_eq!(prefs.position(1), Some((0., 1.)));
        assert!(prefs.position(15).is_some());
        assert_eq!(Preferences::parse(&text).unwrap(), prefs);
        assert_eq!(prefs.render(&text), text);

        prefs.reset_positions();
        let reset = prefs.render(&text);
        assert!(!reset.contains("position_0="));
        assert!(reset.contains("; main\nposition_98=other"));
        assert!(reset.ends_with("[v2]\nposition_1=0,1\n"));
        assert_eq!(
            Preferences::parse(&reset).unwrap(),
            Preferences {
                pinned: true,
                ..Preferences::default()
            }
        );
        assert_eq!(prefs.render(&reset), reset);
    }

    #[test]
    fn malformed_positions_and_unknown_displays_are_ignored() {
        let mut prefs = Preferences::parse(
            "position_0=NaN,0\nposition_1=,0\nposition_2=0.5,2\nposition_3=0,1,2\n",
        )
        .unwrap();
        prefs.set_position(0, f32::INFINITY, 0.);
        prefs.set_position(usize::MAX, 1., 1.);
        assert_eq!(prefs.position(usize::MAX), None);
        assert_eq!(prefs, Preferences::default());
    }

    #[test]
    fn valid_sparse_settings_keep_legacy_defaults() {
        let text = "\u{feff}PINNED = YES\r\ntrack_dev=off # local\r\nfuture_key=unknown\n";
        assert_eq!(
            Preferences::parse(text).unwrap(),
            Preferences {
                pinned: true,
                track_dev: false,
                ..Preferences::default()
            }
        );
    }

    #[test]
    fn preserve_unknown_keys_sections_and_comments() {
        let old = "# user\nextra=3\ntrack_chat=true ; hello\n[v2]\ntrack_dev=no\n";
        let prefs = Preferences {
            track_chat: false,
            ..Preferences::default()
        };
        let text = prefs.render(old);
        assert!(text.starts_with("# user\nextra=3\ntrack_chat=false ; hello\n"));
        assert!(text.ends_with("[v2]\ntrack_dev=no\n"));
        assert_eq!(Preferences::parse(&text).unwrap(), prefs);
    }

    fn assert_restricted(prefs: &Preferences, file: &SettingsFile) {
        assert!(!prefs.track_chat && !prefs.dock_skydive && !prefs.track_dev);
        assert!(!prefs.auto_update && !prefs.all_displays);
        assert!(file.warning().is_some());
    }

    #[test]
    fn only_a_missing_ini_gets_first_launch_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.ini");
        let (mut prefs, mut file) = SettingsFile::open(Ok(path.clone()));
        assert_eq!(prefs, Preferences::default());
        assert!(file.warning().is_none());
        prefs.track_chat = false;
        file.save(&prefs);
        assert!(file.warning().is_none());
        assert_eq!(SettingsFile::open(Ok(path)).0, prefs);
        let (prefs, file) = SettingsFile::open(Err(io::ErrorKind::NotFound.into()));
        assert_restricted(&prefs, &file);
    }

    #[test]
    fn invalid_or_incomplete_ini_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.ini");
        for bytes in [
            &b"\xff\xfe\x00"[..],
            b"",
            b"  ; missing data\n",
            b"track_chat=false\0",
            b"auto_update=fal",
            b"track_dev=off\ntrack_chat",
            b"dock_skydive=",
            b"show_microphone=",
            b"show_brightness=invalid",
            b"focus_ring=invalid",
            b"track_chat=false\ntrack_chat=?",
        ] {
            fs::write(&path, bytes).unwrap();
            let (mut prefs, mut file) = SettingsFile::open(Ok(path.clone()));
            assert_restricted(&prefs, &file);
            prefs.pinned = true;
            file.save(&prefs);
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn lock_at_startup_blocks_saves_even_after_unlock() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.ini");
        let original = "track_chat=false\npinned=true\n";
        fs::write(&path, original).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let (mut prefs, mut file) = SettingsFile::open(Ok(path.clone()));
        assert_restricted(&prefs, &file);
        drop(lock);
        prefs.set_position(0, 0.25, 0.5);
        file.save(&prefs);
        assert_restricted(&prefs, &file);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let (reloaded, file) = SettingsFile::open(Ok(path));
        assert!(file.warning().is_none() && reloaded.pinned && !reloaded.track_chat);
    }

    #[test]
    fn blocked_rollback_save_preserves_file_and_reports_session_only_until_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.ini");
        let original = "auto_update=true\ntrack_chat=false\n";
        fs::write(&path, original).unwrap();
        let (mut prefs, mut file) = SettingsFile::open(Ok(path.clone()));
        // Allow reads but hold the previous file open across the atomic rename.
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        prefs.auto_update = false;
        file.save(&prefs);
        assert!(file.warning().is_some() && !prefs.auto_update);
        drop(lock);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        file.save(&prefs);
        assert!(file.warning().is_none());
        assert_eq!(SettingsFile::open(Ok(path)).0, prefs);
    }

    #[test]
    fn external_opt_out_survives_a_later_tray_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.ini");
        let (mut prefs, mut file) = SettingsFile::open(Ok(path.clone()));
        let external = "track_dev=false\n";
        fs::write(&path, external).unwrap();
        prefs.pinned = true;
        file.save(&prefs);
        assert!(file.warning().is_some());
        assert_eq!(fs::read_to_string(path).unwrap(), external);
    }
}
