//! Portable tray settings. Only the switches belong in this file.
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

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
        }
    }
}

impl Preferences {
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
            let value = match value.as_str() {
                "true" | "1" | "on" | "yes" => true,
                "false" | "0" | "off" | "no" => false,
                _ => continue,
            };
            match key.trim().to_ascii_lowercase().as_str() {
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
        let mut switches = [
            ("pinned", self.pinned, false),
            ("hide_fullscreen", self.hide_fullscreen, false),
            ("show_volume", self.show_volume, false),
            ("track_chat", self.track_chat, false),
            ("dock_skydive", self.dock_skydive, false),
            ("track_dev", self.track_dev, false),
            ("auto_update", self.auto_update, false),
            ("all_displays", self.all_displays, false),
        ];
        let mut out = String::new();
        let mut lines = old.trim_start_matches('\u{feff}').lines().peekable();
        while lines
            .peek()
            .is_some_and(|l| !l.trim_start().starts_with('['))
        {
            let line = lines.next().unwrap();
            if let Some((key, raw)) = line.split_once('=') {
                if let Some((_, value, seen)) = switches
                    .iter_mut()
                    .find(|(k, _, _)| key.trim().eq_ignore_ascii_case(k))
                {
                    *seen = true;
                    out.push_str(&format!("{key}={value}"));
                    if let Some(i) = raw.find([';', '#']) {
                        out.push(' ');
                        out.push_str(&raw[i..]);
                    }
                    out.push('\n');
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
        }
        for (key, value, seen) in switches {
            if !seen {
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
            };
            let text = prefs.render("");
            assert_eq!(text.lines().count(), 8);
            assert_eq!(Preferences::parse(&text), prefs);
            assert_eq!(prefs.render(&text), text);
        }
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
