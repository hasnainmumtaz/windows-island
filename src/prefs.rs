//! Portable tray settings and standalone island positions.
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

// Fixed-point fractions keep positions comparable and preserve subpixel
// precision at 8K even when the work area changes between sessions.
const DISPLAYS: usize = 16;
const UNITS: f32 = 60_000.;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Preferences {
    pub pinned: bool,
    pub hide_fullscreen: bool,
    pub show_volume: bool,
    pub track_chat: bool,
    pub dock_skydive: bool,
    pub track_dev: bool,
    pub auto_update: bool,
    pub all_displays: bool,
    positions: [Option<(u16, u16)>; DISPLAYS],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            pinned: false,
            hide_fullscreen: true,
            show_volume: true,
            track_chat: true,
            dock_skydive: true,
            track_dev: true,
            auto_update: true,
            all_displays: true,
            positions: [None; DISPLAYS],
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

    pub fn reset_positions(&mut self) {
        self.positions.fill(None);
    }

    fn path() -> io::Result<PathBuf> {
        Ok(env::current_exe()?.with_file_name("island-settings.ini"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(fs::read_to_string)
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()?;
        let old = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let text = self.render(&old);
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
        result
    }

    fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            if line.trim_start().starts_with('[') {
                break;
            }
            let Some((key, raw)) = line.split_once('=') else {
                continue;
            };
            let value = raw
                .split([';', '#'])
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let key = key.trim().to_ascii_lowercase();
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
            let value = match value.as_str() {
                "true" | "1" | "on" | "yes" => true,
                "false" | "0" | "off" | "no" => false,
                _ => continue,
            };
            match key.as_str() {
                "pinned" => prefs.pinned = value,
                "hide_fullscreen" => prefs.hide_fullscreen = value,
                "show_volume" => prefs.show_volume = value,
                "track_chat" => prefs.track_chat = value,
                "dock_skydive" => prefs.dock_skydive = value,
                "track_dev" => prefs.track_dev = value,
                "auto_update" => prefs.auto_update = value,
                "all_displays" => prefs.all_displays = value,
                _ => {}
            }
        }
        prefs
    }

    // Keep comments and unknown settings, including sections from newer versions.
    fn render(&self, old: &str) -> String {
        let switches = [
            ("pinned", self.pinned),
            ("hide_fullscreen", self.hide_fullscreen),
            ("show_volume", self.show_volume),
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
        settings.extend((0..DISPLAYS).map(|i| {
            let value = self.position(i).map(|(x, y)| format!("{x},{y}"));
            (format!("position_{i}"), value, false)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_settings_adopt_all_displays_once() {
        let mut prefs = Preferences::parse("track_chat=false\npinned=true");
        assert!(prefs.all_displays);
        prefs.all_displays = false;
        assert_eq!(Preferences::parse(&prefs.render("")), prefs);
    }

    #[test]
    fn skydive_docks_by_default_and_remembers_opt_out() {
        let old = "track_chat=false\nall_displays=false\n";
        let mut prefs = Preferences::parse(old);
        assert!(prefs.dock_skydive);
        prefs.dock_skydive = false;
        let saved = prefs.render(old);
        assert!(saved.contains("dock_skydive=false\n"));
        assert_eq!(Preferences::parse(&saved), prefs);
        assert_eq!(prefs.render(&saved), saved);
    }

    #[test]
    fn all_switch_combinations_round_trip() {
        for bits in 0..256 {
            let prefs = Preferences {
                pinned: bits & 1 != 0,
                hide_fullscreen: bits & 2 != 0,
                show_volume: bits & 4 != 0,
                track_chat: bits & 8 != 0,
                track_dev: bits & 16 != 0,
                auto_update: bits & 32 != 0,
                all_displays: bits & 64 != 0,
                dock_skydive: bits & 128 != 0,
                ..Preferences::default()
            };
            let text = prefs.render("");
            assert_eq!(text.lines().count(), 8);
            assert_eq!(Preferences::parse(&text), prefs);
            assert_eq!(prefs.render(&text), text);
        }
    }

    #[test]
    fn positions_survive_restart_and_reset_without_touching_other_settings() {
        let old =
            "pinned=true\nposition_0=0.25,0.5 ; main\nposition_98=other\n[v2]\nposition_1=0,1\n";
        let mut prefs = Preferences::parse(old);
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
        assert_eq!(Preferences::parse(&text), prefs);
        assert_eq!(prefs.render(&text), text);

        prefs.reset_positions();
        let reset = prefs.render(&text);
        assert!(!reset.contains("position_0="));
        assert!(reset.contains("; main\nposition_98=other"));
        assert!(reset.ends_with("[v2]\nposition_1=0,1\n"));
        assert_eq!(
            Preferences::parse(&reset),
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
        );
        prefs.set_position(0, f32::INFINITY, 0.);
        prefs.set_position(usize::MAX, 1., 1.);
        assert_eq!(prefs.position(usize::MAX), None);
        assert_eq!(prefs, Preferences::default());
    }

    #[test]
    fn malformed_or_partial_settings_keep_safe_defaults() {
        let text = "\u{feff}PINNED = YES\r\ntrack_dev=off # local\r\nshow_volume=bad\ntrack_dev=?\nunknown\n";
        assert_eq!(
            Preferences::parse(text),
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
        assert_eq!(Preferences::parse(&text), prefs);
    }
}
