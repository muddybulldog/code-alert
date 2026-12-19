//! The person's preferences, kept as one readable JSON file in
//! `~/.code-alert/settings.json`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The moments a sound can play at.
pub const SOUND_MOMENTS: &[(&str, &str, &str)] = &[
    ("needs_you", "Needs you", "An approval or a question is waiting"),
    ("finished", "Finished", "The agent completed its turn"),
    ("finished_long", "Long task finished", "The same, after a long stretch of work"),
    ("error", "Error", "The turn failed"),
    ("prompt_sent", "Prompt sent", "You submitted a prompt"),
    ("session_start", "Session start", "A new agent session appeared"),
    ("compacting", "Memory full", "The agent is compacting its context"),
    ("reminder", "Reminder", "Something has been waiting for you a while"),
    ("app_start", "App start", "Code Alert was started"),
    ("working", "Working", "Agents are at work"),
];

/// Code Alert's own sounds: the name shown in the settings, the file, its bytes, and what it means (shown in setup).
pub const OWN_SOUNDS: &[(&str, &str, &[u8], &str)] = &[
    ("Done", "done.wav", include_bytes!("../assets/sounds/done.wav"), "A light touch that settles down: the turn is finished."),
    ("Big finish", "big-finish.wav", include_bytes!("../assets/sounds/big-finish.wav"), "Three chords that come home: a long task is finished."),
    ("Knock knock", "knock-knock.wav", include_bytes!("../assets/sounds/knock-knock.wav"), "Two knocks that go up and stay up: something is waiting for you."),
    ("Alarm chord", "alarm-chord.wav", include_bytes!("../assets/sounds/alarm-chord.wav"), "A rough chord that does not resolve: something broke."),
    ("Wave", "wave.wav", include_bytes!("../assets/sounds/wave.wav"), "A swell into an open chord: the agent is tidying its memory."),
    ("Hello", "hello.wav", include_bytes!("../assets/sounds/hello.wav"), "Three light steps up: Code Alert has started."),
];

/// What these moments played before Code Alert had its own sounds, and what they play now.
const FORMER_SOUNDS: &[(&str, &str, &str)] =
    &[("needs_you", "Ping", "Knock knock"), ("finished", "Glass", "Done"), ("error", "Basso", "Alarm chord")];
/// The same for the moments that got their own sounds later.
const FORMER_SOUNDS_2: &[(&str, &str, &str)] = &[("compacting", "Submarine", "Wave"), ("reminder", "Purr", "Knock knock")];
/// Which of Code Alert's sound sets the file has been moved over to.
const SOUND_SET: u32 = 3;

/// macOS's own alert sounds, found in /System/Library/Sounds.
pub const SYSTEM_SOUNDS: &[&str] = &[
    "Basso", "Blow", "Bottle", "Frog", "Funk", "Glass", "Hero", "Morse", "Ping", "Pop", "Purr", "Sosumi", "Submarine", "Tink",
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The guided setup was finished or skipped (Panel PN14.10), or an agent was connected outside it.
    pub onboarded: bool,
    /// The newer version whose notice the person put off with `Later` (ST8.6). Only the engine changes it.
    pub update_skipped: String,

    // ---- Panel ----
    pub expand_on_hover: bool,
    /// Seconds the pointer must rest on the pill before it opens.
    pub hover_delay: f32,
    pub collapse_on_leave: bool,
    /// Open by itself when an approval or question arrives.
    pub expand_for_attention: bool,
    /// Open by itself when an agent finishes.
    pub expand_when_done: bool,
    /// Seconds the panel stays open after it opened by itself for a finished turn.
    pub done_dwell: f32,
    /// Do not open by itself while the agent's own terminal is the front app.
    pub smart_suppression: bool,
    /// Hide the pill after 30 seconds with no agent working.
    pub hide_when_idle: bool,
    pub max_width: f32,
    pub max_height: f32,
    /// Extra width/height added to the measured notch, for Macs where it does not fit.
    pub notch_width_adjust: f32,
    pub notch_height_adjust: f32,
    pub text_size: f32,
    // Saved under new names: the old defaults ended up in everyone's file, so they are not a choice.
    #[serde(rename = "title_project")]
    pub show_project: bool,
    #[serde(rename = "model_tag")]
    pub show_model: bool,
    pub show_subagents: bool,
    /// Clicking a session brings its terminal forward.
    pub click_to_jump: bool,
    /// Minutes without any event before a quiet session is dropped (0 = never).
    pub idle_cleanup_minutes: u32,
    /// Minutes before a second sound for something still waiting (0 = off).
    pub reminder_minutes: u32,
    /// Minutes of work after which a finished turn counts as a long one, with its own sound.
    pub long_task_minutes: u32,
    /// Minutes a working agent may say nothing before it is marked as making no progress (0 = never).
    pub stall_minutes: u32,

    // ---- Sounds ----
    pub sounds_on: bool,
    pub volume: f32,
    pub sounds: BTreeMap<String, String>,
    pub working_loop: bool,
    /// Missing in older files, which then count as set 0.
    #[serde(default)]
    pub sound_set: u32,
    pub quiet_hours: bool,
    /// Minutes after midnight.
    pub quiet_from: u32,
    pub quiet_until: u32,

    // ---- Agents ----
    /// Agents whose hooks Code Alert keeps installed.
    pub managed_agents: BTreeSet<String>,
    /// Put entries back when another tool removes them.
    pub auto_repair: bool,
    /// Answer Cursor's shell and MCP approvals in the panel (off = only watch).
    pub cursor_answers: bool,
    /// Leave approvals to the agent's own prompt; the panel only points at them.
    pub native_approvals: bool,

    // ---- Shortcuts ----
    pub shortcuts_on: bool,

    // ---- Updates ----
    /// Ask GitHub now and then whether a newer version has been released.
    pub check_for_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let mut sounds = BTreeMap::new();
        for (key, sound) in [
            ("needs_you", "Knock knock"),
            ("finished", "Done"),
            ("finished_long", "Big finish"),
            ("error", "Alarm chord"),
            ("prompt_sent", "Off"),
            ("session_start", "Off"),
            ("compacting", "Wave"),
            ("reminder", "Knock knock"),
            ("app_start", "Hello"),
            ("working", "Off"),
        ] {
            sounds.insert(key.to_string(), sound.to_string());
        }
        Self {
            onboarded: false,
            update_skipped: String::new(),
            expand_on_hover: true,
            hover_delay: 0.15,
            collapse_on_leave: true,
            expand_for_attention: true,
            expand_when_done: true,
            done_dwell: 6.0,
            smart_suppression: true,
            hide_when_idle: false,
            max_width: 520.0,
            max_height: 460.0,
            notch_width_adjust: 0.0,
            notch_height_adjust: 0.0,
            text_size: 13.0,
            show_project: true,
            show_model: false,
            show_subagents: true,
            click_to_jump: true,
            idle_cleanup_minutes: 120,
            reminder_minutes: 0,
            long_task_minutes: 2,
            stall_minutes: 5,
            sounds_on: true,
            volume: 0.6,
            sounds,
            working_loop: true,
            sound_set: SOUND_SET,
            quiet_hours: false,
            quiet_from: 22 * 60,
            quiet_until: 8 * 60,
            managed_agents: BTreeSet::new(),
            auto_repair: true,
            cursor_answers: false,
            native_approvals: false,
            shortcuts_on: true,
            check_for_updates: true,
        }
    }
}

impl Settings {
    /// How long an agent must work for its finish to count as a long one.
    pub fn long_task(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.long_task_minutes.max(1) as u64 * 60)
    }

    pub fn load(path: &Path) -> Self {
        let mut s = std::fs::read_to_string(path).ok().map(|t| Self::from_text(&t)).unwrap_or_default();
        s.adopt_own_sounds();
        s
    }

    /// Reads settings one at a time, so that one the app cannot make sense of falls back to its own
    /// default and the rest are kept. Text that is not a JSON object at all gives the defaults.
    fn from_text(text: &str) -> Self {
        let Ok(serde_json::Value::Object(file)) = serde_json::from_str(text) else { return Self::default() };
        let alone = |k: &String, v: &serde_json::Value| serde_json::Value::Object([(k.clone(), v.clone())].into_iter().collect());
        let good: serde_json::Map<String, serde_json::Value> =
            file.into_iter().filter(|(k, v)| serde_json::from_value::<Self>(alone(k, v)).is_ok()).collect();
        serde_json::from_value(serde_json::Value::Object(good)).unwrap_or_default()
    }

    /// Moves a file from before Code Alert had its own sounds over to them. The old defaults are in
    /// everyone's file, so they are not a choice; any other sound is, and stays.
    fn adopt_own_sounds(&mut self) {
        fn replace(sounds: &mut BTreeMap<String, String>, pairs: &[(&str, &str, &str)]) {
            for (moment, old, new) in pairs {
                if let Some(sound) = sounds.get_mut(*moment).filter(|s| s.as_str() == *old) {
                    *sound = new.to_string();
                }
            }
        }
        if self.sound_set < 2 {
            // The first set came with a sound for long tasks; a file that has one moved over already.
            if !self.sounds.contains_key("finished_long") {
                let long = match self.sounds.get("finished") {
                    Some(chosen) if chosen != "Glass" => chosen.clone(),
                    _ => "Big finish".to_string(),
                };
                self.sounds.insert("finished_long".to_string(), long);
                replace(&mut self.sounds, FORMER_SOUNDS);
            }
            replace(&mut self.sounds, FORMER_SOUNDS_2);
        }
        if self.sound_set < 3 {
            // The third set added a sound for the app starting. A file from before has no such moment.
            self.sounds.entry("app_start".to_string()).or_insert_with(|| "Hello".to_string());
        }
        self.sound_set = SOUND_SET;
    }

    pub fn save(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    /// True when `minute_of_day` falls inside the quiet hours (which may cross midnight).
    pub fn is_quiet(&self, minute_of_day: u32) -> bool {
        if !self.quiet_hours || self.quiet_from == self.quiet_until {
            return false;
        }
        if self.quiet_from < self.quiet_until {
            minute_of_day >= self.quiet_from && minute_of_day < self.quiet_until
        } else {
            minute_of_day >= self.quiet_from || minute_of_day < self.quiet_until
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_setting_that_makes_no_sense_does_not_reset_the_others() {
        let s = Settings::from_text(r#"{"volume": "loud", "stall_minutes": 20, "sounds_on": false, "text_size": [], "no_such_setting": 1}"#);
        let d = Settings::default();
        assert_eq!((s.stall_minutes, s.sounds_on), (20, false));
        assert_eq!((s.volume, s.text_size), (d.volume, d.text_size));
        assert_eq!(Settings::from_text("not json"), d);
        assert_eq!(Settings::from_text("[1, 2]"), d);
        // A file the app wrote itself reads back as it was.
        let mine = Settings { stall_minutes: 3, long_task_minutes: 10, ..Default::default() };
        assert_eq!(Settings::from_text(&serde_json::to_string(&mine).unwrap()), mine);
    }

    #[test]
    fn quiet_hours_cross_midnight() {
        let mut s = Settings { quiet_hours: true, ..Default::default() };
        assert!(s.is_quiet(23 * 60));
        assert!(s.is_quiet(2 * 60));
        assert!(!s.is_quiet(12 * 60));
        s.quiet_from = 9 * 60;
        s.quiet_until = 17 * 60;
        assert!(s.is_quiet(12 * 60));
        assert!(!s.is_quiet(20 * 60));
        s.quiet_hours = false;
        assert!(!s.is_quiet(12 * 60));
    }

    #[test]
    fn old_default_sounds_are_replaced_once_and_choices_stay() {
        let mut s: Settings = serde_json::from_str(r#"{"sounds": {"needs_you": "Ping", "finished": "Glass", "error": "Off", "reminder": "Purr"}}"#).unwrap();
        s.adopt_own_sounds();
        let get = |s: &Settings, k: &str| s.sounds[k].clone();
        assert_eq!(get(&s, "needs_you"), "Knock knock");
        assert_eq!(get(&s, "finished"), "Done");
        assert_eq!(get(&s, "finished_long"), "Big finish");
        assert_eq!(get(&s, "error"), "Off");
        assert_eq!(get(&s, "reminder"), "Knock knock");

        // Somebody who picks Glass or Purr after this keeps it.
        s.sounds.insert("finished".into(), "Glass".into());
        s.sounds.insert("reminder".into(), "Purr".into());
        s.adopt_own_sounds();
        assert_eq!(get(&s, "finished"), "Glass");
        assert_eq!(get(&s, "reminder"), "Purr");

        // A file from the first set keeps what it chose there and gets the second.
        let mut s: Settings = serde_json::from_str(r#"{"sounds": {"finished": "Glass", "finished_long": "Pop", "compacting": "Submarine", "reminder": "Tink"}}"#).unwrap();
        s.adopt_own_sounds();
        assert_eq!(get(&s, "finished"), "Glass");
        assert_eq!(get(&s, "finished_long"), "Pop");
        assert_eq!(get(&s, "compacting"), "Wave");
        assert_eq!(get(&s, "reminder"), "Tink");

        // A file from before the app had a sound for starting gets it, once; a choice made since stays.
        let mut s: Settings = serde_json::from_str(r#"{"sound_set": 2, "sounds": {"finished": "Glass", "compacting": "Submarine"}}"#).unwrap();
        s.adopt_own_sounds();
        assert_eq!(get(&s, "app_start"), "Hello");
        assert_eq!(get(&s, "compacting"), "Submarine", "the second set is not gone through again");
        s.sounds.insert("app_start".into(), "Off".into());
        s.adopt_own_sounds();
        assert_eq!(get(&s, "app_start"), "Off");
        assert_eq!(Settings::default().sounds["app_start"], "Hello");

        // Who had silenced finished turns, or picked another sound, gets the same for the long ones.
        let mut s: Settings = serde_json::from_str(r#"{"sounds": {"finished": "Off"}}"#).unwrap();
        s.adopt_own_sounds();
        assert_eq!(get(&s, "finished_long"), "Off");
    }

    #[test]
    fn unknown_or_missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"volume": 0.2, "something_new": true}"#).unwrap();
        assert_eq!(s.volume, 0.2);
        assert_eq!(s.hover_delay, 0.15);
    }
}
