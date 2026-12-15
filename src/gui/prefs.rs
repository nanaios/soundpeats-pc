//! The app's own settings (not the earbuds'), kept in
//! `%APPDATA%\soundpeats-pc\settings.ini` as `key=value` lines.
//!
//! Debug builds keep theirs in `settings-dev.ini`, and `SOUNDPEATS_SETTINGS` points to
//! another file, so trying things out leaves the installed app's settings alone.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    /// Closing the window keeps the app running in the tray.
    pub resident: bool,
    /// The user was told once that the app went on running in the tray.
    pub told_resident: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { resident: true, told_resident: false }
    }
}

impl Prefs {
    /// Where the settings are kept; `None` without `%APPDATA%`.
    pub fn path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("SOUNDPEATS_SETTINGS") {
            return Some(path.into());
        }
        let name = if cfg!(debug_assertions) { "settings-dev.ini" } else { "settings.ini" };
        let appdata = std::env::var_os("APPDATA")?;
        Some(Path::new(&appdata).join("soundpeats-pc").join(name))
    }

    /// The saved settings; the defaults for anything missing or unreadable.
    pub fn load(path: &Path) -> Prefs {
        std::fs::read_to_string(path).map(|text| Prefs::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_text())
    }

    fn parse(text: &str) -> Prefs {
        let mut prefs = Prefs::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let flag = match value.trim() {
                "true" => true,
                "false" => false,
                _ => continue,
            };
            match key.trim() {
                "resident" => prefs.resident = flag,
                "told_resident" => prefs.told_resident = flag,
                // From a newer version, or mistyped by hand.
                _ => {}
            }
        }
        prefs
    }

    fn to_text(&self) -> String {
        format!("resident={}\ntold_resident={}\n", self.resident, self.told_resident)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let prefs = Prefs { resident: false, told_resident: true };
        assert_eq!(Prefs::parse(&prefs.to_text()), prefs);
    }

    #[test]
    fn unknown_and_broken_lines_are_skipped() {
        let prefs = Prefs::parse("# comment\nresident = false\nfuture=1\ntold_resident=maybe\n\n");
        assert_eq!(prefs, Prefs { resident: false, ..Prefs::default() });
        assert_eq!(Prefs::parse(""), Prefs::default());
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("soundpeats-prefs-{}", std::process::id()));
        let path = dir.join("nested").join("settings.ini");
        assert_eq!(Prefs::load(&path), Prefs::default());
        let prefs = Prefs { resident: false, told_resident: true };
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), prefs);
        let _ = std::fs::remove_dir_all(dir);
    }
}
