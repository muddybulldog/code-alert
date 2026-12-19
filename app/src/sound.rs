//! Chooses the sound for a moment: one of Code Alert's own or one of the Mac's, as the person set.
//! The app plays it.

use crate::settings::{Settings, OWN_SOUNDS};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct Sounds {
    last: Option<(String, Instant)>,
    /// The repeating sound's name and file. Asked for with every snapshot, and finding one of the
    /// app's own means reading the whole file to compare it.
    looped: Option<(String, PathBuf)>,
    /// When false nothing is ever played (used for the preview picture).
    pub live: bool,
}

pub(crate) fn minute_of_day() -> u32 {
    // Local time without pulling in a date library.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour * 60 + tm.tm_min) as u32
    }
}

const CUSTOM_EXTENSIONS: &[&str] = &[".wav", ".aif", ".aiff", ".caf", ".m4a", ".mp3"];

fn name_safe(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && !name.contains("..") && !name.chars().any(char::is_control)
}

fn custom_name_ok(name: &str) -> bool {
    if !name_safe(name) || name.starts_with('.') {
        return false;
    }
    let lower = name.to_lowercase();
    CUSTOM_EXTENSIONS.iter().any(|e| lower.ends_with(e))
}

pub fn custom_sounds(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| custom_name_ok(n))
        .collect();
    names.sort();
    names
}

/// Where the player can find a sound. Code Alert's own are part of the program, so they are put in
/// the person's temporary folder first.
pub fn sound_file(name: &str, dir: &Path) -> Option<PathBuf> {
    if name == "Off" || !name_safe(name) {
        return None;
    }
    if let Some((_, file, sound, _)) = OWN_SOUNDS.iter().find(|(n, ..)| *n == name) {
        let dir = std::env::temp_dir().join("code-alert-sounds");
        let p = dir.join(file);
        if std::fs::read(&p).map(|there| there != *sound).unwrap_or(true) {
            std::fs::create_dir_all(&dir).ok()?;
            std::fs::write(&p, sound).ok()?;
        }
        return Some(p);
    }
    let p = Path::new("/System/Library/Sounds").join(format!("{name}.aiff"));
    if p.is_file() {
        return Some(p);
    }
    // Looked up by listing: the Mac's file system matches names without regard to case, so a
    // stored name that the listing does not hold would still open a file.
    custom_sounds(dir).iter().any(|n| n == name).then(|| dir.join(name))
}

impl Sounds {
    pub fn new(live: bool) -> Self {
        Self { last: None, looped: None, live }
    }

    fn silent(&self, settings: &Settings) -> bool {
        !self.live || !settings.sounds_on || settings.is_quiet(minute_of_day())
    }

    fn file(&self, moment: &str, settings: &Settings, dir: &Path) -> Option<(PathBuf, f32)> {
        if self.silent(settings) {
            return None;
        }
        let file = sound_file(settings.sounds.get(moment)?, dir)?;
        Some((file, settings.volume.clamp(0.0, 1.0)))
    }

    /// Unlike `pick`, does not hold back a repeat, so a repeating sound can ask again and again.
    pub fn looped(&mut self, moment: &str, settings: &Settings, dir: &Path) -> Option<(PathBuf, f32)> {
        if self.silent(settings) {
            return None;
        }
        let name = settings.sounds.get(moment)?;
        let file = match &self.looped {
            Some((n, f)) if n == name && f.is_file() => f.clone(),
            _ => {
                let f = sound_file(name, dir)?;
                self.looped = Some((name.clone(), f.clone()));
                f
            }
        };
        Some((file, settings.volume.clamp(0.0, 1.0)))
    }

    /// The sound to play for `moment` and how loud, or nothing when sounds are off, it is quiet
    /// hours, or the same moment just played.
    pub fn pick(&mut self, moment: &str, settings: &Settings, dir: &Path) -> Option<(PathBuf, f32)> {
        if self.silent(settings) {
            return None;
        }
        // The same moment twice within a second is one sound.
        let now = Instant::now();
        if let Some((m, at)) = &self.last {
            if m == moment && now.duration_since(*at) < Duration::from_millis(900) {
                return None;
            }
        }
        self.last = Some((moment.to_string(), now));
        self.file(moment, settings, dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SOUND_MOMENTS, SYSTEM_SOUNDS};

    #[test]
    fn every_moment_has_a_default_sound_that_is_there() {
        let s = Settings::default();
        assert_eq!(s.sounds.len(), SOUND_MOMENTS.len());
        for (moment, ..) in SOUND_MOMENTS {
            let name = s.sounds[*moment].as_str();
            assert!(name == "Off" || OWN_SOUNDS.iter().any(|(n, ..)| *n == name) || SYSTEM_SOUNDS.contains(&name), "{moment}: {name}");
        }
        for (name, _, sound, _) in OWN_SOUNDS {
            assert!(!SYSTEM_SOUNDS.contains(name));
            assert_eq!(std::fs::read(sound_file(name, std::path::Path::new("/nonexistent")).unwrap()).unwrap(), *sound);
            assert_eq!(&sound[..4], b"RIFF");
        }
        assert!(sound_file("Off", std::path::Path::new("/nonexistent")).is_none());
        assert!(sound_file("../done", std::path::Path::new("/nonexistent")).is_none());
    }

    use std::path::PathBuf;

    fn fresh(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("code-alert-custom-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn custom_files_are_listed_by_whole_name() {
        let d = fresh("list");
        std::fs::write(d.join("a.wav"), b"x").unwrap();
        std::fs::write(d.join("B.MP3"), b"x").unwrap();
        assert_eq!(custom_sounds(&d), vec!["B.MP3".to_string(), "a.wav".to_string()]);
        assert_eq!(sound_file("a.wav", &d), Some(d.join("a.wav")));
        assert_eq!(sound_file("B.MP3", &d), Some(d.join("B.MP3")));
    }

    #[test]
    fn custom_unfit_entries_are_not_listed() {
        let d = fresh("unfit");
        std::fs::write(d.join("n.txt"), b"x").unwrap();
        std::fs::write(d.join(".h.wav"), b"x").unwrap();
        std::fs::create_dir_all(d.join("x.wav")).unwrap();
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/in.wav"), b"x").unwrap();
        assert!(custom_sounds(&d).is_empty());
        for n in ["n.txt", ".h.wav", "x.wav", "in.wav", "sub/in.wav"] {
            assert!(sound_file(n, &d).is_none(), "{n}");
        }
    }

    #[test]
    fn custom_missing_folder_gives_nothing() {
        let d = std::env::temp_dir().join(format!("code-alert-custom-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(custom_sounds(&d).is_empty());
        assert!(sound_file("a.wav", &d).is_none());
    }

    #[test]
    fn custom_bad_names_give_nothing() {
        let d = fresh("bad");
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::write(d.join("a/b.wav"), b"x").unwrap();
        std::fs::write(d.join("..wav"), b"x").unwrap();
        std::fs::write(d.join("x\\y.wav"), b"x").unwrap();
        std::fs::write(d.join("l\n.wav"), b"x").unwrap();
        for n in ["a/b.wav", "..wav", "x\\y.wav", "l\n.wav", "", "Off"] {
            assert!(sound_file(n, &d).is_none(), "{n:?}");
        }
        assert!(custom_sounds(&d).is_empty());
    }

    #[test]
    fn custom_folder_does_not_shadow_other_sounds() {
        let d = fresh("shadow");
        std::fs::write(d.join("Done"), b"x").unwrap();
        std::fs::write(d.join("Ping"), b"x").unwrap();
        let own = sound_file("Done", &d).unwrap();
        assert_eq!(std::fs::read(own).unwrap(), OWN_SOUNDS.iter().find(|(n, ..)| *n == "Done").unwrap().2);
        if let Some(p) = sound_file("Ping", &d) {
            assert_eq!(p, std::path::Path::new("/System/Library/Sounds/Ping.aiff"));
        }
    }

    #[test]
    fn custom_removed_file_gives_nothing() {
        let d = fresh("gone");
        std::fs::write(d.join("a.wav"), b"x").unwrap();
        assert_eq!(custom_sounds(&d).len(), 1);
        std::fs::remove_file(d.join("a.wav")).unwrap();
        assert!(sound_file("a.wav", &d).is_none());
    }

    #[test]
    fn custom_name_differing_only_in_case_gives_nothing() {
        let d = fresh("case");
        std::fs::write(d.join("a.wav"), b"x").unwrap();
        assert!(sound_file("a.wav", &d).is_some());
        assert!(sound_file("A.WAV", &d).is_none());
    }

    #[test]
    fn custom_symlinks_are_not_sounds() {
        let d = fresh("link");
        std::os::unix::fs::symlink("/etc/hosts", d.join("link.wav")).unwrap();
        assert!(custom_sounds(&d).is_empty());
        assert!(sound_file("link.wav", &d).is_none());
    }
}
