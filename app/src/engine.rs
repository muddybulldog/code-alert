//! The app without a window: it listens for agents, decides when the panel opens and closes, carries
//! out what the person clicks, and describes what should be on screen.
//!
//! A front end calls `update` whenever something happened (a message from an agent, the pointer
//! entering or leaving the panel, a click, a timer) and draws the `Snapshot` it gets back. The
//! snapshot says when to call again at the latest, so nothing here needs to be polled.

use crate::agents::{self, Answers, AGENTS, NOT_YET};
use crate::installer::{self, Status};
use crate::model::{
    count_subagents, demo_store, demo_store_asks, demo_store_busy, demo_store_calm, one_line, save_words, suggestion_words, tour_request, tour_session, Effect,
    OnScreen, Outcome, Pending, Phase, Press, RequestRef, Session, SessionRef, Store, SuggestionKind, STEADY, TOUR_KEY,
};
use crate::normalize::Ask;
use crate::palette::{CORAL, DIM, DONE, FAINT, NEED, TEXT, TINTS, WORK};
use crate::present::{self, agent_name, gather_answers, gets_full_card, plain_reply, request_phrase, subagent_split};
use crate::respond::Decision;
use crate::server::{Incoming, Server};
use crate::settings::{Settings, OWN_SOUNDS, SOUND_MOMENTS, SYSTEM_SOUNDS};
use crate::sound::{sound_file, Sounds};
use crate::wave;
use crate::{jump, paths, update};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Seconds with no agent working before "hide when idle" hides the pill.
const IDLE_HIDE: Duration = Duration::from_secs(30);
/// How long the pointer may be outside the open panel before it closes.
const LEAVE_GRACE: Duration = Duration::from_millis(350);
/// How long the panel stays open after it was opened by a click or shortcut.
const MANUAL_HOLD: Duration = Duration::from_secs(4);
/// How far the pill reaches each side of its middle when nothing is running: room for one mark.
const IDLE_SIDE: f32 = 52.0;
/// How long the panel stays open when the app starts: long enough to see that it did.
const GREET: Duration = Duration::from_secs(4);
/// Time between checks that the hooks are still in place.
const HOOK_CHECK: Duration = Duration::from_secs(20);
/// How often the app is asked to look for a newer version, and how soon again when it got no answer.
const UPDATE_EVERY: Duration = Duration::from_secs(24 * 3600);
const UPDATE_RETRY: Duration = Duration::from_secs(3600);
/// How long a look for a newer version counts as out while it has no answer (Settings ST8.2, ST8.7).
const LOOK_WAIT: Duration = Duration::from_secs(30);
/// How long an install may go without a report, and how long this copy may still run after the
/// word to relaunch, before the install has failed (Settings ST8.12, ST8.13).
const INSTALL_WAIT: Duration = Duration::from_secs(60);
/// How long no request must have waited on any card before the word to relaunch (Settings ST8.12).
const RELAUNCH_CALM: Duration = Duration::from_secs(5);
/// Repairs allowed per agent inside `REPAIR_WINDOW` before giving up.
const REPAIR_LIMIT: usize = 3;
const REPAIR_WINDOW: Duration = Duration::from_secs(600);
/// How long a card flashes after a press that did not take effect.
const FLASH: Duration = Duration::from_millis(450);
/// How often quiet sessions are swept and reminders checked.
const SWEEP: Duration = Duration::from_secs(1);
/// The longest the front end waits before asking again while the panel is open (its clocks tick).
const OPEN_TICK: Duration = Duration::from_secs(1);
/// The same while it is closed and sessions are listed.
const CLOSED_TICK: Duration = Duration::from_secs(5);

/// Width of the pill on each side of the notch. It never changes, so the pill never takes more of the menu bar.
pub const PILL_SIDE: f32 = 140.0;
/// The most marks the pill shows; with more sessions than that, some share one.
pub const PILL_MARKS: usize = 4;
/// Width of the pill's middle on screens without a notch.
pub const NO_NOTCH_GAP: f32 = 10.0;

/// The steps of the guided setup, in order (Panel PN14.2).
pub const SETUP_STEPS: [&str; 5] = ["welcome", "connect", "sounds", "behaviour", "tour"];

/// Where the tour is in `SETUP_STEPS`.
const TOUR_STEP: usize = SETUP_STEPS.len() - 1;

/// The parts of the setup tour, in order (PN14.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TourPart {
    Working,
    Asks,
    Done,
    End,
}

impl TourPart {
    fn name(self) -> &'static str {
        match self {
            TourPart::Working => "working",
            TourPart::Asks => "asks",
            TourPart::Done => "done",
            TourPart::End => "end",
        }
    }

    fn caption(self) -> &'static str {
        match self {
            TourPart::Working => "This is an agent at work. Its wave moves while it works.",
            TourPart::Asks => "Amber means it needs you. Answer here, without leaving your work.",
            TourPart::Done => "Finished work is marked until you have seen it.",
            TourPart::End => "A click on a session takes you to its terminal. Start an agent and it will appear here.",
        }
    }

    /// How long the part lasts at most, in time that counts; `end` lasts.
    fn lasts(self) -> Option<Duration> {
        match self {
            TourPart::Working | TourPart::Done => Some(Duration::from_secs(4)),
            TourPart::Asks => Some(Duration::from_secs(20)),
            TourPart::End => None,
        }
    }
}

/// The setup tour while its step is shown.
#[derive(Clone, Copy, Debug)]
struct Tour {
    part: TourPart,
    /// Time that counted in this part so far.
    spent: Duration,
    /// Since when time has been counting, while the panel is open and setup not aside.
    clock: Option<Instant>,
    /// The label of the request it put on its card, so an answer to it can be told apart.
    conn: u64,
}

type Rgb = [u8; 3];

/// The state of the latest look for a newer version, from the first "Check Now" on (Settings ST8.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LookState {
    /// Asked for at this time, with no answer yet.
    Checking(Instant),
    Failed,
    Newer,
    Current,
}

/// Where an install from the app stands (Settings ST8.10 to ST8.13).
#[derive(Clone, Debug, PartialEq)]
enum Install {
    Idle,
    /// From the click on Install: the version clicked, when the latest report of this install came
    /// (the click until one did), whether the archive the feed offered was let through, and how far
    /// the download is.
    Downloading { version: String, heard: Instant, allowed: bool, part: Option<u8> },
    /// Fetched, checked and unpacked; `relaunched` is when the word to relaunch was given.
    Ready { relaunched: Option<Instant> },
    /// For the rest of this run.
    Failed,
}

impl Install {
    fn name(&self) -> &'static str {
        match self {
            Install::Idle => "idle",
            Install::Downloading { .. } => "downloading",
            Install::Ready { .. } => "ready",
            Install::Failed => "failed",
        }
    }
}

impl LookState {
    fn name(self) -> &'static str {
        match self {
            LookState::Checking(_) => "checking",
            LookState::Failed => "failed",
            LookState::Newer => "newer",
            LookState::Current => "current",
        }
    }
}

// ---------------------------------------------------------------------------
// What the front end tells the engine
// ---------------------------------------------------------------------------

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// Width of the camera notch, 0 when there is none.
    pub notch_w: f32,
    /// Height of the strip the pill lives in (the notch or the menu bar).
    pub bar_h: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SesId {
    pub key: String,
    pub sample: bool,
}

impl SesId {
    fn of(s: &Session) -> Self {
        Self { key: s.key.clone(), sample: s.sample }
    }
    fn to_ref(&self) -> SessionRef {
        SessionRef { key: self.key.clone(), sample: self.sample }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReqId {
    pub key: String,
    pub sample: bool,
    pub conn: u64,
}

impl ReqId {
    fn of(r: &RequestRef) -> Self {
        Self { key: r.session.key.clone(), sample: r.session.sample, conn: r.conn }
    }
    fn to_ref(&self) -> RequestRef {
        RequestRef { session: SessionRef { key: self.key.clone(), sample: self.sample }, conn: self.conn }
    }
}

/// A card the front end found wholly on screen, with where its text box and buttons are.
#[derive(Deserialize, Clone, Debug)]
pub struct Seen {
    pub req: ReqId,
    pub x: f32,
    pub y: f32,
    /// Its whole action text can be seen: it fits, or its box is scrolled to the end.
    #[serde(default)]
    pub readable: bool,
}

/// Something the person did.
#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Act {
    Allow { req: ReqId },
    Deny { req: ReqId, #[serde(default)] note: String },
    /// "Allow and remember", with the tick of every suggestion in the order they were listed.
    AllowAlways { req: ReqId, ticks: Vec<bool> },
    /// Leave it to the agent's own prompt.
    PassThrough { req: ReqId },
    /// Answers to the agent's questions: what was picked and typed for each.
    Answer { req: ReqId, picked: Vec<Vec<usize>>, typed: Vec<String> },
    Jump { ses: SesId },
    MarkRead { ses: SesId },
    Remove { ses: SesId },
    OpenSettings,
    ToggleSounds,
    /// Setup: on to the next step, or finish on the last.
    SetupNext,
    /// Setup: back one step.
    SetupBack,
    /// Setup: end it from any step.
    SetupSkip,
    /// "Show Setup Again": start setup at its first step.
    SetupAgain,
    /// The pill was clicked, or "Open Panel" chosen.
    Toggle,
    /// Escape was pressed in the panel.
    Escape,
    Quit,
    /// A system-wide shortcut: "toggle", "allow", "deny" or "jump".
    Hotkey { id: String },
    SetSettings { settings: Box<Settings> },
    Connect { id: String },
    Disconnect { id: String },
    ConnectAll,
    RemoveEverything,
    TestSound { name: String },
    ShowSamples,
    ClearSamples,
    /// What GitHub named as the latest release, or nothing when it could not be asked.
    LatestRelease {
        #[serde(default)]
        tag: String,
    },
    /// "Later" on the update notice, for the version it showed (Settings ST8.6).
    UpdateLater {
        #[serde(default)]
        version: String,
    },
    /// "Check Now" in the About tab (Settings ST8.7).
    CheckUpdateNow,
    /// Swift's word on whether this copy can install a newer version itself (Settings ST8.9).
    Updater {
        #[serde(default)]
        able: bool,
    },
    /// "Install" on the update notice or in About, for the version it showed (Settings ST8.10).
    UpdateInstall {
        #[serde(default)]
        version: String,
    },
    /// "Cancel" while a version is being installed (Settings ST8.13).
    UpdateCancel,
    /// What the feed offers, for the install `id` (Settings ST8.11): the version it shows
    /// (`sparkle:shortVersionString`), the version Sparkle compares (`sparkle:version`) as `build`,
    /// and the archive's address.
    UpdateFound {
        #[serde(default)]
        id: u64,
        #[serde(default)]
        version: String,
        #[serde(default)]
        build: String,
        #[serde(default)]
        url: String,
    },
    /// How the install `id` is going: "downloading" (with `part`, 0 to 100, when the size is
    /// known), "ready" or "failed" (Settings ST8.12).
    UpdateProgress {
        #[serde(default)]
        id: u64,
        #[serde(default)]
        state: String,
        #[serde(default)]
        part: Option<f64>,
    },
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Input {
    pub screen: Option<Screen>,
    /// The pointer is on the panel's window (the pill when closed, the list when open).
    pub pointer_in: bool,
    /// A text box in the panel has the keyboard.
    pub typing: bool,
    /// Bundle id of the app in front.
    pub front_app: Option<String>,
    /// The person asked macOS to reduce motion.
    pub still: bool,
    /// The cards wholly on screen, top to bottom. Empty unless the panel is fully open.
    pub on_screen: Vec<Seen>,
    pub actions: Vec<Act>,
}

// ---------------------------------------------------------------------------
// What the engine tells the front end
// ---------------------------------------------------------------------------

/// How a creature looks. `since` counts from when the snapshot was made.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Wave {
    pub phase: u8,
    pub since: f32,
    pub long: bool,
    pub unread: bool,
    /// Subagents beside it: seconds since each split off, and since it came back (-1 while it runs).
    pub kids: Vec<[f32; 2]>,
    /// The colour it works in, so sessions can be told apart. Other states keep their own colours.
    pub tint: Rgb,
    /// At work, but nothing heard from it for longer than the person allows.
    pub stalled: bool,
}

/// One mark in the closed pill: a session, or several that share it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Mark {
    pub wave: Wave,
    /// How many sessions it stands for when that is more than one, else 0.
    pub more: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tag {
    pub text: String,
    pub color: Rgb,
    /// A plain grey tag, as opposed to one in the colour of what it names.
    pub plain: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub color: Rgb,
    /// How many rows it may take.
    pub rows: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SubRow {
    pub name: String,
    /// "Working · 48s"
    pub state: String,
    /// The agent it belongs to.
    pub who: String,
    pub over: bool,
    pub waiting: bool,
    /// What it is doing right now; nothing once it has finished.
    pub activity: Option<String>,
    pub wave: Wave,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Subs {
    pub count: usize,
    /// Drawn darker, inside the box of a session that needs the person.
    pub dark: bool,
    pub rows: Vec<SubRow>,
    pub more: Option<String>,
    /// How many are running and how many are done, in words.
    pub summary: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SuggestionView {
    pub words: String,
    pub saved: Option<String>,
    /// "narrow", "broad" or "not_sendable".
    pub kind: &'static str,
    pub ticked: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ChoiceView {
    pub label: String,
    pub description: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct QuestionView {
    pub text: String,
    pub header: String,
    pub multi: bool,
    pub choices: Vec<ChoiceView>,
}

/// What a card says when its request arrived with text cut out of it.
pub const CUT_NOTE: &str = "Part of this was too large to reach Code Alert, so it can't be approved or answered from here.";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PendingView {
    pub req: ReqId,
    /// "approval", "question" or "plan".
    pub ask: &'static str,
    /// The agent's name, for "Claude Code asks".
    pub agent: String,
    pub heading: String,
    pub detail: String,
    pub too_large: bool,
    pub not_shown: usize,
    /// Why this request can only be turned down or handed back, when part of it never reached the
    /// app. Empty for a request that arrived whole.
    pub cut_note: &'static str,
    pub read: bool,
    pub can_always: bool,
    pub suggestions: Vec<SuggestionView>,
    pub questions: Vec<QuestionView>,
    pub plan: String,
    /// Requests from this session waiting behind this one.
    pub queued: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Card {
    pub id: SesId,
    /// Shows its prompt and reply; otherwise it takes one line.
    pub full: bool,
    pub needs: bool,
    pub wave: Wave,
    pub project: Option<String>,
    pub worktree: Option<String>,
    pub name: String,
    pub tags: Vec<Tag>,
    /// How long ago it was heard from; nothing when the unread mark takes its place.
    pub age: Option<String>,
    pub prompt: Option<String>,
    pub line: Option<Line>,
    /// The agent's last words, for a tooltip.
    pub tip: Option<String>,
    pub subs: Option<Subs>,
    pub pending: Option<PendingView>,
    /// Waiting for the person where only the agent's own window can answer.
    pub attention: bool,
}

/// The session the pill names on its left.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PillName {
    /// The agent's id, such as "claude", so a front end can show its mark.
    pub agent: String,
    pub badge: String,
    pub badge_color: Rgb,
    /// The session's title when it is the only one, otherwise its project: there is less room.
    pub text: String,
    /// Why it is named among several ("asks", "failed"), or nothing.
    pub verb: String,
    pub verb_color: Rgb,
}

/// The closed pill. What it shows depends on how many sessions there are; its size does not.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Pill {
    /// Named on the left: the only session, or the one among several that wants a look.
    pub name: Option<PillName>,
    /// What the left says when no session is named: how many are working, or how many need the person.
    pub words: String,
    pub words_color: Rgb,
    /// On the right, a mark for each session, or for several that share one.
    pub marks: Vec<Mark>,
    /// With a single session, what it is doing, after its mark.
    pub status: String,
    pub status_color: Rgb,
    /// The left shows the app's own mark in place of words: nothing is running, and this is who is there.
    pub logo: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct UpdateNote {
    pub version: String,
    /// This copy's own version.
    pub current: String,
    /// The page to open for it. Always the same page, whatever was reported.
    pub url: String,
    /// Show the update notice at the bottom of the open panel (Settings ST8.5, Shell MA18).
    pub card: bool,
    /// This copy can install it itself: offer "Install" rather than the page (Settings ST8.9).
    pub install: bool,
    /// "idle", "downloading", "ready" or "failed" (Settings ST8.12).
    pub state: &'static str,
    /// How far the download is, 0 to 100, while downloading and the size is known.
    pub part: Option<u8>,
}

/// The word to fetch the feed at `url` for the install `id` (Settings ST8.10).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FetchUpdate {
    pub url: String,
    pub id: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Empty {
    /// Offer to connect the agents found; otherwise just say nothing is running.
    pub connect: bool,
    pub found: Vec<String>,
}

/// The guided setup while it runs (Panel PN14.3).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SetupView {
    /// The step's name, one of `SETUP_STEPS`.
    pub step: &'static str,
    /// Its number, from 1.
    pub number: usize,
    /// How many steps there are.
    pub count: usize,
    /// A real request waits on a card, so setup is one line above the list (PN14.8).
    pub aside: bool,
    /// `connect`: every agent found on this Mac, as Settings lists it (PN14.5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<AgentRow>>,
    /// `connect` with no agent found: the names of all agents Code Alert works with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supported: Option<Vec<String>>,
    /// `sounds`: the four moments (PN14.6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moments: Option<Vec<SetupMoment>>,
    /// `sounds`: the sounds switch and the volume.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sounds_on: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f32>,
    /// `behaviour`: the two opening switches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand_for_attention: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand_when_done: Option<bool>,
    /// `tour`: the part the tour is at, and its caption (PN14.7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<&'static str>,
}

/// One moment on the `sounds` step.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SetupMoment {
    pub moment: &'static str,
    pub label: &'static str,
    /// The sound now set for it.
    pub sound: String,
    /// What the sound means, when it is one of the app's own.
    pub meaning: Option<&'static str>,
}

/// The moments the `sounds` step lists, in order (PN14.6).
const SETUP_MOMENTS: [&str; 4] = ["needs_you", "finished", "finished_long", "error"];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AgentRow {
    pub id: String,
    pub name: String,
    pub badge: String,
    pub color: Rgb,
    /// "missing", "installed", "partial" or "broken".
    pub status: &'static str,
    pub detail: Option<String>,
    pub file: String,
    pub can: &'static str,
    pub checked: bool,
    pub note: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AgentsView {
    pub found: Vec<AgentRow>,
    pub absent: Vec<String>,
    pub not_yet: Vec<String>,
    pub note: Option<String>,
    pub launcher: String,
    /// (what, path) for the About page.
    pub files: Vec<(String, String)>,
    pub version: String,
    /// (key, name, explanation) of each moment a sound can play at.
    pub sound_moments: Vec<(String, String, String)>,
    pub own_sounds: Vec<String>,
    pub system_sounds: Vec<String>,
    pub custom_sounds: Vec<String>,
    pub sounds_dir: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PlaySound {
    pub path: String,
    pub volume: f32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub live: bool,
    pub open: bool,
    /// The pill is hidden entirely (nothing to show and "hide when idle" is on).
    pub hidden: bool,
    /// There is something to open the panel for.
    pub has_content: bool,
    pub still: bool,
    pub pill_w: f32,
    pub pill_h: f32,
    /// Width of the pill's middle: the notch, or a small gap on screens without one.
    pub middle_w: f32,
    pub has_notch: bool,
    /// One line for the open panel's header.
    pub summary: String,
    pub summary_need: bool,
    /// The closed pill, when there is a session to show.
    pub pill: Option<Pill>,
    pub empty: Option<Empty>,
    /// The guided setup, while it runs.
    pub setup: Option<SetupView>,
    pub sessions: Vec<Card>,
    /// A card whose answer did not take effect, to flash briefly.
    pub flash: Option<ReqId>,
    /// Claim the open/close and jump shortcuts.
    pub hotkeys_base: bool,
    /// Claim the allow and deny shortcuts.
    pub hotkeys_answer: bool,
    /// Sounds to play now.
    pub sounds: Vec<PlaySound>,
    /// The sound to play over and over for as long as it is here (Settings ST4.7).
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    pub loop_sound: Option<PlaySound>,
    /// Call `update` again after this many milliseconds at the latest.
    pub next_wake_ms: Option<u64>,
    pub quit: bool,
    /// Show the settings window now.
    pub show_settings: bool,
    /// Ask this address for the latest release now, once, and report back with `latest_release`.
    pub check_update: Option<String>,
    /// A newer version has been released.
    pub update: Option<UpdateNote>,
    /// The state of the latest look, from the first "Check Now" on: "checking", "failed", "newer" or "current".
    pub update_check: Option<&'static str>,
    /// Have the updater read this feed now, once (Settings ST8.10).
    pub fetch_update: Option<FetchUpdate>,
    /// Let the updater fetch the archive the feed offered (Settings ST8.11).
    pub download_update: bool,
    /// Stop the updater; install nothing (Settings ST8.13).
    pub cancel_update: bool,
    /// Install the fetched version and start it in place of this copy (Settings ST8.12).
    pub relaunch_update: bool,
    pub settings: Settings,
    pub agents: AgentsView,
}

// ---------------------------------------------------------------------------
// The engine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opened {
    Hover,
    Manual,
    Attention,
    Done,
}

/// How the engine was started.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Config {
    /// "live" (the real thing), "samples" (the real thing plus made-up sessions) or "demo" (made-up sessions only,
    /// nothing read or written).
    pub mode: String,
    /// Which made-up sessions a demo shows: "", "asks", "cut", "calm", "busy", "solo", "empty", "update" or "setup-" and a step name.
    pub demo: String,
    /// Open the panel once at the start. The app asks for this when a person started it.
    pub greet: bool,
}

pub struct Engine {
    live: bool,
    home: PathBuf,
    settings: Settings,
    store: Store,
    server: Option<Server>,
    sounds: Sounds,
    watch: OnScreen,
    screen: Screen,
    front_app: Option<String>,
    still: bool,
    /// The person had the panel open: they opened it, or the pointer was in it.
    looked: bool,

    open: bool,
    opened: Opened,
    /// The open panel was opened on purpose for setup, or setup was moved in it: it stays open
    /// until the person closes it (PN14.11).
    kept: bool,
    hover_since: Option<Instant>,
    left_since: Option<Instant>,
    pin_until: Option<Instant>,
    attention_dismissed: bool,
    quiet_since: Option<Instant>,
    flash: Option<(RequestRef, Instant)>,
    /// Which of the working colours each session has. A session keeps its colour for as long as it is listed.
    tints: BTreeMap<String, (usize, u64)>,
    /// Counts the colours handed out, so it is known which was given longest ago.
    tint_turn: u64,

    statuses: BTreeMap<&'static str, Status>,
    notes: BTreeMap<String, String>,
    last_hook_check: Option<Instant>,
    repairs: BTreeMap<&'static str, Vec<Instant>>,
    last_sweep: Instant,

    play: Vec<PlaySound>,
    /// Work was on when the last snapshot was made, to tell when it turns on.
    work_was_on: bool,
    quit: bool,
    show_settings: bool,
    /// A person started this copy, so it may look for a newer version. Recordings and pictures do not.
    looks_for_updates: bool,
    /// When to ask next; nothing yet means at the first chance.
    update_next: Option<Instant>,
    /// The newer version that was found.
    update: Option<String>,
    /// When the latest look went out, until its answer came (Settings ST8.2).
    update_out: Option<Instant>,
    /// "Check Now" asked for a look that goes out with the next snapshot.
    update_by_hand: bool,
    /// The state of the latest look, from the first "Check Now" on.
    update_check: Option<LookState>,
    /// Swift reported that this copy can install a newer version itself (Settings ST8.9).
    updater_able: bool,
    /// Where an install from the app stands.
    install: Install,
    /// The number of the latest install started in this run; 0 before the first.
    install_id: u64,
    /// Since when no request has waited on any card; none while one waits (Settings ST8.12).
    calm_since: Option<Instant>,
    /// Words for the updater that go out with the next snapshot, once each.
    word_fetch: Option<FetchUpdate>,
    word_download: bool,
    word_cancel: bool,
    word_relaunch: bool,
    /// A person started this copy (`greet`), so setup may run in it (PN14.1).
    greeted: bool,
    /// The setup step, as a place in `SETUP_STEPS`, while setup runs. Kept in memory only.
    setup: Option<usize>,
    /// The tour, while its step is shown.
    tour: Option<Tour>,
    /// Labels handed to the tour's requests so far.
    tour_asked: u64,
    /// Setup was aside when last looked at.
    was_aside: bool,
    /// When setup last stopped being aside while it ran: its step has just taken a card's place (PN14.13).
    aside_ended: Option<Instant>,
}

fn remaining(until: Instant, now: Instant) -> Duration {
    until.saturating_duration_since(now).max(Duration::from_millis(10))
}

fn phase_color(phase: Phase) -> Rgb {
    match phase {
        Phase::Ready => FAINT,
        Phase::Thinking | Phase::Tool | Phase::Subagents | Phase::Compacting => WORK,
        Phase::NeedsApproval | Phase::Question | Phase::PlanReview | Phase::Attention => NEED,
        Phase::Done => DONE,
        Phase::Failed => CORAL,
    }
}

impl Engine {
    /// Starts the real thing: loads the preferences, writes the launcher and listens for agents.
    /// `wake` is called from other threads whenever a message arrived.
    pub fn start(config: &Config, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Self, String> {
        let now = Instant::now();
        if config.mode == "demo" {
            let store = match config.demo.as_str() {
                "asks" => demo_store_asks(now),
                "calm" => demo_store_calm(now),
                "busy" => demo_store_busy(now),
                "solo" => {
                    let mut store = demo_store_calm(now);
                    store.sessions.retain(|s| s.key == "claude:w1");
                    store
                }
                // The plan and the question of "asks", as they look when they arrived cut.
                "cut" => {
                    let mut store = demo_store_asks(now);
                    store.sessions.iter_mut().filter_map(|s| s.pending.as_mut()).for_each(|p| p.cut = p.ask != Ask::Approval);
                    store
                }
                "empty" => Store::default(),
                // The sessions of "calm", with a made-up newer version known (Settings ST8.8).
                "update" | "update-installing" | "update-failed" => demo_store_calm(now),
                _ => demo_store(now),
            };
            // A demo reads and writes nothing, so any folder will do for its home.
            let mut engine = Self::with(false, paths::real_home().unwrap_or_default(), Settings::default(), store, None, now);
            // On offer, being installed, or failed to install. Nothing is asked of the updater.
            let install = match config.demo.as_str() {
                "update" => Some(Install::Idle),
                "update-installing" => Some(Install::Downloading { version: String::new(), heard: now, allowed: true, part: Some(40) }),
                "update-failed" => Some(Install::Failed),
                _ => None,
            };
            if let Some(install) = install {
                let version = update::made_up_newer(env!("CARGO_PKG_VERSION"));
                engine.install = match install {
                    Install::Downloading { heard, allowed, part, .. } => Install::Downloading { version: version.clone(), heard, allowed, part },
                    other => other,
                };
                engine.update = Some(version);
                engine.updater_able = true;
            }
            if let Some(step) = config.demo.strip_prefix("setup-").and_then(|n| SETUP_STEPS.iter().position(|s| *s == n)) {
                engine.show_setup_picture(step, now);
            }
            return Ok(engine);
        }
        let home = paths::real_home().ok_or("Code Alert needs a home folder (HOME is not set), so it has nowhere safe to keep its files.")?;
        let settings = Settings::load(&paths::settings_path(&home));
        let socket = paths::socket_path(&home);
        // One copy at a time: a second one would fight over the socket.
        if socket.exists() && std::os::unix::net::UnixStream::connect(&socket).is_ok() {
            return Err("Code Alert is already running.".into());
        }
        // Point the launcher that hooks call at the helper next to this program.
        let helper = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(paths::BRIDGE_NAME)))
            .unwrap_or_else(|| PathBuf::from(paths::BRIDGE_NAME));
        if let Err(e) = installer::write_launcher(&home, &helper) {
            eprintln!("Code Alert could not write its launcher: {e}");
        }
        let server = match Server::start(&socket, wake) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("Code Alert could not start listening for agents: {e}");
                None
            }
        };
        let store = if config.mode == "samples" { demo_store(now) } else { Store::default() };
        let mut engine = Self::with(true, home, settings, store, server, now);
        engine.refresh_statuses(now);
        if config.greet {
            engine.greet(now);
            engine.looks_for_updates = true;
        }
        Ok(engine)
    }

    /// An engine around the given sessions. When not `live` it reads and writes nothing and plays nothing.
    pub fn with(live: bool, home: PathBuf, settings: Settings, store: Store, server: Option<Server>, now: Instant) -> Self {
        Self {
            live,
            home,
            settings,
            store,
            server,
            sounds: Sounds::new(live),
            watch: OnScreen::default(),
            screen: Screen { notch_w: 0.0, bar_h: 24.0 },
            front_app: None,
            still: false,
            looked: false,
            open: false,
            opened: Opened::Manual,
            kept: false,
            hover_since: None,
            left_since: None,
            pin_until: None,
            attention_dismissed: false,
            quiet_since: Some(now),
            flash: None,
            tints: BTreeMap::new(),
            tint_turn: 0,
            statuses: BTreeMap::new(),
            notes: BTreeMap::new(),
            last_hook_check: None,
            repairs: BTreeMap::new(),
            last_sweep: now,
            play: vec![],
            work_was_on: false,
            quit: false,
            show_settings: false,
            looks_for_updates: false,
            update_next: None,
            update: None,
            update_out: None,
            update_by_hand: false,
            update_check: None,
            updater_able: false,
            install: Install::Idle,
            install_id: 0,
            calm_since: Some(now),
            word_fetch: None,
            word_download: false,
            word_cancel: false,
            word_relaunch: false,
            greeted: false,
            setup: None,
            tour: None,
            tour_asked: 0,
            was_aside: false,
            aside_ended: None,
        }
    }

    /// A picture of setup at `step` (PN14.12): the panel open and kept, no session but the tour's,
    /// and two agents made up as found and not connected. Nothing is read, written or played.
    fn show_setup_picture(&mut self, step: usize, now: Instant) {
        self.store = Store::default();
        self.statuses = ["claude", "codex"].into_iter().filter_map(|id| agents::find(id)).map(|a| (a.id, Status::Missing)).collect();
        self.set_step(Some(step), now);
        if let Some(mut tour) = self.tour {
            self.enter_tour_part(&mut tour, TourPart::Asks, now);
            self.tour = Some(tour);
        }
        self.force_open(true, now);
        self.kept = true;
    }

    /// Opens or closes the panel outright (for pictures of it).
    pub fn force_open(&mut self, open: bool, now: Instant) {
        self.open = open;
        self.opened = Opened::Manual;
        self.pin_until = open.then(|| now + Duration::from_secs(3600));
    }

    fn save_settings(&self) {
        if self.live {
            self.settings.save(&paths::settings_path(&self.home));
        }
    }

    fn send(&self, conn: u64, reply: &crate::proto::Reply) {
        if let Some(server) = &self.server {
            server.reply(conn, reply);
        }
    }

    // ------------------------------------------------------------------
    // Hooks
    // ------------------------------------------------------------------

    fn refresh_statuses(&mut self, now: Instant) {
        self.statuses = AGENTS.iter().map(|a| (a.id, installer::status(a, &self.home))).collect();
        self.last_hook_check = Some(now);
    }

    fn connect(&mut self, id: &str) {
        let Some(spec) = agents::find(id) else { return };
        if !self.live {
            return;
        }
        match installer::install(spec, &self.home) {
            Ok(out) => {
                self.settings.managed_agents.insert(spec.id.to_string());
                let note = out.note.unwrap_or_else(|| {
                    if out.changed {
                        "Connected. Restart sessions that are already running so they pick it up.".to_string()
                    } else {
                        "Already connected.".to_string()
                    }
                });
                self.notes.insert(spec.id.to_string(), note);
            }
            Err(e) => {
                self.notes.insert(spec.id.to_string(), e);
            }
        }
    }

    fn disconnect(&mut self, id: &str) {
        let Some(spec) = agents::find(id) else { return };
        if !self.live {
            return;
        }
        let note = match installer::uninstall(spec, &self.home) {
            Ok(_) => {
                // Only an agent that really was disconnected stops being put back.
                self.settings.managed_agents.remove(spec.id);
                "Disconnected.".to_string()
            }
            Err(e) => e,
        };
        self.notes.insert(spec.id.to_string(), note);
    }

    fn connect_all(&mut self, now: Instant) {
        if !self.live {
            return;
        }
        let ids: Vec<&'static str> = AGENTS.iter().filter(|a| installer::detected(a, &self.home)).map(|a| a.id).collect();
        for id in ids {
            self.connect(id);
        }
        self.connected();
        self.refresh_statuses(now);
    }

    /// After a connect: outside setup it counts as being set up; during setup only finishing or skipping does (PN14.10).
    fn connected(&mut self) {
        if !self.setup_running() {
            self.settings.onboarded = true;
        }
        self.save_settings();
    }

    // ------------------------------------------------------------------
    // Setup
    // ------------------------------------------------------------------

    /// Setup can run only in a live engine a person started (PN14.1).
    fn setup_can_run(&self) -> bool {
        self.live && self.greeted
    }

    fn setup_running(&self) -> bool {
        self.setup.is_some()
    }

    /// Moves setup to step `to`, or ends it. Entering the tour starts it; leaving it removes its session.
    fn set_step(&mut self, to: Option<usize>, now: Instant) {
        let (was, is) = (self.setup == Some(TOUR_STEP), to == Some(TOUR_STEP));
        self.setup = to;
        if was && !is {
            self.end_tour(now);
        }
        if is && !was {
            self.start_tour(now);
        }
    }

    fn setup_next(&mut self, now: Instant) {
        self.keep_for_setup();
        match self.setup {
            Some(at) if at + 1 < SETUP_STEPS.len() => self.set_step(Some(at + 1), now),
            Some(_) => self.finish_setup(now),
            None => {}
        }
    }

    fn setup_back(&mut self, now: Instant) {
        self.keep_for_setup();
        if let Some(at) = self.setup {
            self.set_step(Some(at.saturating_sub(1)), now);
        }
    }

    fn setup_skip(&mut self, now: Instant) {
        if self.setup_running() {
            self.finish_setup(now);
        }
    }

    /// "Show Setup Again": from the first step, whatever `onboarded` says, with the panel open.
    fn setup_again(&mut self, now: Instant) {
        if !self.setup_can_run() {
            return;
        }
        self.set_step(Some(0), now);
        // A panel open for a request that still waits stays "opened for attention" (PN14.11's table);
        // otherwise it counts as opened by hand.
        let waiting = self.store.sessions.iter().any(|s| s.pending.is_some());
        if !(self.open && self.opened == Opened::Attention && waiting) {
            self.opened = Opened::Manual;
        }
        self.open = true;
        self.kept = true;
        self.pin_until = Some(now + MANUAL_HOLD);
        self.left_since = None;
    }

    /// A step moved in an open panel while setup runs makes the panel kept (PN14.11).
    fn keep_for_setup(&mut self) {
        if self.open && self.setup_running() {
            self.kept = true;
        }
    }

    /// Closes the panel by the person's hand, or because setup finished: ends any hold.
    fn close(&mut self) {
        self.open = false;
        self.kept = false;
        self.attention_dismissed = true;
        self.pin_until = None;
    }

    /// Finishing or skipping: the person is set up, and a launch no longer starts setup.
    fn finish_setup(&mut self, now: Instant) {
        self.set_step(None, now);
        self.settings.onboarded = true;
        self.save_settings();
        // The panel was there for setup: it closes at once, kept or not (PN14.11).
        if self.open {
            self.close();
        }
    }

    /// A request from a session that is not a sample waits on a card: setup steps aside (PN14.8).
    fn aside(&self) -> bool {
        self.store.sessions.iter().any(|s| !s.sample && s.pending.is_some())
    }

    /// Notes the moment setup stops being aside while it runs.
    fn watch_aside(&mut self, now: Instant) {
        let aside = self.setup_running() && self.aside();
        if self.was_aside && !aside && self.setup_running() {
            self.aside_ended = Some(now);
        }
        self.was_aside = aside;
    }

    /// Within `STEADY` after setup stopped being aside, while it runs: the step has just taken the
    /// place of a card, so a click aimed at that card must not connect or move the step (PN14.13).
    fn steadying(&self, now: Instant) -> bool {
        self.setup_running() && self.aside_ended.is_some_and(|t| now.saturating_duration_since(t) < STEADY)
    }

    // ------------------------------------------------------------------
    // The tour (PN14.7)
    // ------------------------------------------------------------------

    fn tour_ref() -> SessionRef {
        SessionRef { key: TOUR_KEY.to_string(), sample: true }
    }

    /// Adds the tour's session in place of any other samples, at work.
    fn start_tour(&mut self, now: Instant) {
        self.store.clear_samples();
        self.store.sessions.push(tour_session(now));
        self.tour = Some(Tour { part: TourPart::Working, spent: Duration::ZERO, clock: None, conn: 0 });
    }

    /// Removes the tour's session. It is a sample, so nothing is sent for it.
    fn end_tour(&mut self, now: Instant) {
        if self.tour.take().is_some() {
            let released = self.store.remove_at(&Self::tour_ref(), now);
            debug_assert!(released.is_empty(), "a sample holds no connection");
        }
    }

    /// Moves the tour into `part`: sets its session's state and asks for the part's sound.
    fn enter_tour_part(&mut self, tour: &mut Tour, part: TourPart, now: Instant) {
        tour.part = part;
        tour.spent = Duration::ZERO;
        let me = Self::tour_ref();
        match part {
            TourPart::Working => {
                self.store.drive_sample(&me, Phase::Thinking, None, now);
            }
            TourPart::Asks => {
                self.tour_asked += 1;
                tour.conn = self.tour_asked;
                self.store.drive_sample(&me, Phase::NeedsApproval, Some(tour_request(tour.conn, now)), now);
                self.sound("needs_you");
            }
            TourPart::Done => {
                self.store.drive_sample(&me, Phase::Done, None, now);
                self.sound("finished");
            }
            TourPart::End => {}
        }
    }

    /// Moves the tour on: counts the time that passed while it counts, takes in an answer to its
    /// card, steps back for a real request, and ends each timed part when its time is up.
    fn tick_tour(&mut self, now: Instant) {
        let Some(mut tour) = self.tour else { return };
        if let Some(since) = tour.clock.take() {
            tour.spent += now.saturating_duration_since(since);
        }
        let session = self.store.find(&Self::tour_ref());
        let present = session.is_some();
        let asking = session.and_then(|s| s.pending.as_ref()).is_some_and(|p| p.conn == tour.conn);
        let aside = self.aside();
        if !present {
            // Gone some other way ("Show samples", "Clear samples", its row removed).
            tour.part = TourPart::End;
        } else if tour.part == TourPart::Asks && !asking {
            // Its card was answered or passed to the terminal.
            self.enter_tour_part(&mut tour, TourPart::Done, now);
        } else if tour.part == TourPart::Asks && aside {
            // Only real requests are on cards while setup is aside: back to the start, quietly.
            self.enter_tour_part(&mut tour, TourPart::Working, now);
        }
        if present && tour.part.lasts().is_some_and(|l| tour.spent >= l) {
            // Out of time. At `asks` the engine takes the request off the card itself.
            let next = match tour.part {
                // Never into `asks` while aside: `working` starts again instead, quietly.
                TourPart::Working if aside => TourPart::Working,
                TourPart::Working => TourPart::Asks,
                TourPart::Asks => TourPart::Done,
                TourPart::Done | TourPart::End => TourPart::End,
            };
            self.enter_tour_part(&mut tour, next, now);
        }
        // A picture shows its part as it is: no time passes for the tour in a demo (PN14.12).
        let counts = self.live && present && self.open && !aside && tour.part.lasts().is_some();
        tour.clock = counts.then_some(now);
        self.tour = Some(tour);
    }

    fn setup_view(&self) -> Option<SetupView> {
        let at = self.setup?;
        // Only a real request steps setup aside; the tour's own sample does not.
        let aside = self.aside();
        let step = SETUP_STEPS[at];
        let mut view = SetupView {
            step,
            number: at + 1,
            count: SETUP_STEPS.len(),
            aside,
            agents: None,
            supported: None,
            moments: None,
            sounds_on: None,
            volume: None,
            expand_for_attention: None,
            expand_when_done: None,
            part: None,
            caption: None,
        };
        match step {
            "connect" => {
                let rows = self.agent_rows();
                if rows.is_empty() {
                    view.supported = Some(AGENTS.iter().map(|a| a.name.to_string()).collect());
                }
                view.agents = Some(rows);
            }
            "sounds" => {
                view.moments = Some(
                    SETUP_MOMENTS
                        .iter()
                        .filter_map(|m| {
                            let (moment, label, _) = SOUND_MOMENTS.iter().find(|(k, ..)| k == m)?;
                            let sound = self.settings.sounds.get(*moment).cloned().unwrap_or_else(|| "Off".to_string());
                            let meaning = OWN_SOUNDS.iter().find(|(n, ..)| *n == sound).map(|(.., meaning)| *meaning);
                            Some(SetupMoment { moment, label, sound, meaning })
                        })
                        .collect(),
                );
                view.sounds_on = Some(self.settings.sounds_on);
                view.volume = Some(self.settings.volume);
            }
            "behaviour" => {
                view.expand_for_attention = Some(self.settings.expand_for_attention);
                view.expand_when_done = Some(self.settings.expand_when_done);
            }
            "tour" => {
                let part = self.tour.map(|t| t.part).unwrap_or(TourPart::End);
                view.part = Some(part.name());
                view.caption = Some(part.caption());
            }
            _ => {}
        }
        Some(view)
    }

    fn check_hooks(&mut self, now: Instant) {
        let due = self.last_hook_check.map(|t| now.saturating_duration_since(t) >= HOOK_CHECK).unwrap_or(true);
        if !due {
            return;
        }
        self.refresh_statuses(now);
        if !self.settings.auto_repair {
            return;
        }
        let broken: Vec<&'static str> = self
            .statuses
            .iter()
            .filter(|(id, st)| self.settings.managed_agents.contains(**id) && matches!(st, Status::Partial(_) | Status::Missing))
            .map(|(id, _)| *id)
            .collect();
        let mut repaired = false;
        for id in broken {
            let log = self.repairs.entry(id).or_default();
            log.retain(|t| now.saturating_duration_since(*t) < REPAIR_WINDOW);
            if log.len() >= REPAIR_LIMIT {
                self.notes.insert(id.to_string(), "Another tool keeps removing these entries, so Code Alert stopped putting them back. Use Repair to try again.".to_string());
                continue;
            }
            log.push(now);
            if let Some(spec) = agents::find(id) {
                if installer::install(spec, &self.home).is_ok() {
                    self.notes.insert(id.to_string(), "Hooks were changed by another tool and have been put back.".to_string());
                    repaired = true;
                }
            }
        }
        if repaired {
            self.refresh_statuses(now);
        }
    }

    // ------------------------------------------------------------------
    // Opening and closing
    // ------------------------------------------------------------------

    fn reveal(&mut self, reason: Opened, key: &str, now: Instant) {
        if self.settings.smart_suppression {
            // The person is already looking at that agent's terminal.
            let real = SessionRef { key: key.to_string(), sample: false };
            if let (Some(front), Some(s)) = (self.front_app.as_ref(), self.store.find(&real)) {
                // Rex and tmux keep many sessions in one window: having it in front says nothing about this one.
                let shared = ["REX_BLOCK", "TMUX_PANE"].iter().any(|k| s.ctx.env.get(*k).map(|v| !v.is_empty()).unwrap_or(false));
                if !shared && s.ctx.env.get("__CFBundleIdentifier").map(|b| b == front).unwrap_or(false) && !self.open {
                    return;
                }
            }
        }
        match reason {
            Opened::Attention => {
                if !self.settings.expand_for_attention {
                    return;
                }
                self.attention_dismissed = false;
                self.opened = Opened::Attention;
            }
            Opened::Done => {
                if !self.settings.expand_when_done {
                    return;
                }
                let until = now + seconds(self.settings.done_dwell);
                self.pin_until = Some(self.pin_until.map(|t| t.max(until)).unwrap_or(until));
                if !self.open {
                    self.opened = Opened::Done;
                }
            }
            _ => self.opened = reason,
        }
        if !self.open {
            self.kept = false;
        }
        self.open = true;
        self.left_since = None;
    }

    fn toggle(&mut self, now: Instant) {
        if self.open {
            self.close();
        } else {
            // Opened by hand while setup runs: on purpose for it (PN14.11).
            self.open_by_hand(self.setup_running(), now);
        }
    }

    /// Opens the closed panel as by a click, kept for setup or not.
    fn open_by_hand(&mut self, kept: bool, now: Instant) {
        self.open = true;
        self.opened = Opened::Manual;
        self.kept = kept;
        self.pin_until = Some(now + MANUAL_HOLD);
        self.left_since = None;
    }

    fn sound(&mut self, moment: &str) {
        if let Some((file, volume)) = self.sounds.pick(moment, &self.settings, &paths::sounds_dir(&self.home)) {
            self.play.push(PlaySound { path: file.display().to_string(), volume });
        }
    }

    fn handle_effects(&mut self, effects: Vec<Effect>, now: Instant) {
        for e in effects {
            match e {
                Effect::Sound(moment) => self.sound(moment),
                Effect::RevealForAttention(key) => self.reveal(Opened::Attention, &key, now),
                Effect::RevealForDone(key) => self.reveal(Opened::Done, &key, now),
                Effect::Reply(conn, reply) => self.send(conn, &reply),
            }
        }
    }

    /// Messages from agents.
    fn pump(&mut self, now: Instant) {
        let mut incoming = vec![];
        if let Some(server) = &self.server {
            while let Ok(m) = server.rx.try_recv() {
                incoming.push(m);
            }
        }
        for m in incoming {
            match m {
                Incoming::Message { conn, envelope } => {
                    let effects = self.store.apply(&envelope, conn, &self.settings, now);
                    if std::env::var_os("CODE_ALERT_DEBUG").is_some() {
                        eprintln!("code-alert: {} {} -> {} sessions, effects {:?}", envelope.source, envelope.event, self.store.sessions.len(), effects);
                    }
                    self.handle_effects(effects, now);
                }
                Incoming::Closed { conn } => self.store.connection_closed(conn, now),
            }
        }
    }

    /// Carries out an answer from a click or a shortcut; the store applies every guard.
    /// Applies a press, and says whether it took effect.
    fn press(&mut self, press: Press, now: Instant) -> bool {
        match self.store.press(&self.watch, press, self.open, now) {
            Outcome::Send(conn, reply) => {
                self.send(conn, &reply);
                true
            }
            Outcome::Cleared => true,
            Outcome::Flash(card) => {
                self.flash = Some((card, now));
                false
            }
            Outcome::OpenPanel => {
                // An answer shortcut is not one of the ways of opening on purpose for setup (PN14.11).
                if !self.open {
                    self.open_by_hand(false, now);
                }
                false
            }
            Outcome::Nothing => false,
        }
    }

    /// The request `req` names, if it is still the one on its session's card.
    fn pending_mut(&mut self, req: &ReqId) -> Option<&mut Pending> {
        self.store.find_mut(&req.to_ref().session)?.pending.as_mut().filter(|p| p.conn == req.conn)
    }

    /// Marks the session seen and gives back where it runs, if there is somewhere to go. A sample
    /// has no terminal behind it: what it says about one is made up, so it gives back nothing.
    fn seen_and_place(&mut self, ses: &SesId) -> Option<crate::proto::BridgeContext> {
        let s = self.store.find_mut(&ses.to_ref())?;
        s.unread = false;
        (!s.sample).then(|| s.ctx.clone())
    }

    fn jump(&mut self, ses: &SesId) {
        if let Some(ctx) = self.seen_and_place(ses) {
            if self.live {
                jump::jump(&ctx);
            }
        }
        // Going to the tour's own session leaves the panel open (PN14.11, JP3.3).
        let to_tour = self.tour.is_some() && ses.to_ref() == Self::tour_ref();
        if !to_tour {
            self.close();
        }
    }

    fn act(&mut self, action: Act, now: Instant) {
        match action {
            Act::Allow { req } => {
                self.press(Press::Click(req.to_ref(), Decision::Allow), now);
            }
            Act::Deny { req, note } => {
                self.press(Press::Click(req.to_ref(), Decision::Deny(note)), now);
            }
            Act::AllowAlways { req, ticks } => {
                // The ticks are the person's, for exactly this request; the store sends only ticked entries.
                let Some(p) = self.pending_mut(&req) else { return };
                if ticks.len() != p.suggestions.len() {
                    return;
                }
                for (s, t) in p.suggestions.iter_mut().zip(ticks) {
                    s.ticked = t && s.kind != SuggestionKind::NotSendable;
                }
                self.press(Press::Click(req.to_ref(), Decision::AllowAlways), now);
            }
            Act::PassThrough { req } => {
                // Only a request that was handed back has a prompt waiting in the terminal.
                if self.press(Press::Click(req.to_ref(), Decision::PassThrough), now) {
                    // The tour takes in the answer first, so that going there marks its finish seen.
                    self.tick_tour(now);
                    self.jump(&SesId { key: req.key, sample: req.sample });
                }
            }
            Act::Answer { req, picked, typed } => {
                let Some(p) = self.pending_mut(&req) else { return };
                if picked.len() != p.questions.len() || typed.len() != p.questions.len() {
                    return;
                }
                p.picked = picked;
                p.typed = typed;
                if let Some(answers) = gather_answers(p) {
                    self.press(Press::Click(req.to_ref(), Decision::Answer(answers)), now);
                }
            }
            Act::Jump { ses } => self.jump(&ses),
            Act::MarkRead { ses } => {
                if let Some(s) = self.store.find_mut(&ses.to_ref()) {
                    s.unread = false;
                }
            }
            Act::Remove { ses } => {
                for (conn, reply) in self.store.remove_at(&ses.to_ref(), now) {
                    self.send(conn, &reply);
                }
            }
            Act::OpenSettings => {
                self.show_settings = true;
                self.refresh_statuses(now);
            }
            Act::ToggleSounds => {
                self.settings.sounds_on = !self.settings.sounds_on;
                self.save_settings();
            }
            Act::SetupNext | Act::SetupBack | Act::SetupSkip | Act::Connect { .. } | Act::ConnectAll if self.steadying(now) => {}
            Act::SetupNext => self.setup_next(now),
            Act::SetupBack => self.setup_back(now),
            Act::SetupSkip => self.setup_skip(now),
            Act::SetupAgain => self.setup_again(now),
            Act::Toggle => self.toggle(now),
            Act::Escape => {
                if self.open {
                    self.toggle(now);
                }
            }
            Act::Quit => self.quit = true,
            Act::Hotkey { id } => match id.as_str() {
                "toggle" => self.toggle(now),
                "allow" => {
                    self.press(Press::AllowKey, now);
                }
                "deny" => {
                    self.press(Press::DenyKey, now);
                }
                "jump" => {
                    if let Some(ses) = self.store.headline().map(SesId::of) {
                        self.jump(&ses);
                    }
                }
                _ => {}
            },
            Act::SetSettings { mut settings } => {
                // The version put off with "Later" is the engine's to change, not the window's (ST1.5).
                settings.update_skipped = self.settings.update_skipped.clone();
                if *settings != self.settings {
                    self.settings = *settings;
                    self.save_settings();
                }
            }
            Act::Connect { id } => {
                // A demo reads and writes nothing: its made-up statuses stay as they are (PN13.1).
                if !self.live {
                    return;
                }
                self.connect(&id);
                self.connected();
                self.refresh_statuses(now);
            }
            Act::Disconnect { id } => {
                self.disconnect(&id);
                self.save_settings();
                self.refresh_statuses(now);
            }
            Act::ConnectAll => self.connect_all(now),
            Act::RemoveEverything => {
                if !self.live {
                    return;
                }
                let results = installer::uninstall_all(&self.home);
                self.settings.managed_agents.clear();
                let failed: Vec<String> = results.iter().filter_map(|(n, r)| r.as_ref().err().map(|e| format!("{n}: {e}"))).collect();
                let note = if failed.is_empty() {
                    "Removed from every agent. Code Alert's own settings and backups are still in ~/.code-alert; delete that folder too if you are removing the app.".to_string()
                } else {
                    format!("Some could not be removed: {}", failed.join("; "))
                };
                self.notes.insert("*".to_string(), note);
                self.save_settings();
                self.refresh_statuses(now);
            }
            Act::TestSound { name } => {
                if let Some(file) = sound_file(&name, &paths::sounds_dir(&self.home)) {
                    self.play.push(PlaySound { path: file.display().to_string(), volume: self.settings.volume.clamp(0.0, 1.0) });
                }
            }
            Act::ShowSamples => {
                self.store.show_samples(demo_store(now));
                // Not one of the ways of opening on purpose for setup (PN14.11).
                if !self.open {
                    self.kept = false;
                }
                self.open = true;
                self.opened = Opened::Manual;
                self.pin_until = Some(now + Duration::from_secs(8));
                self.left_since = None;
            }
            Act::ClearSamples => self.store.clear_samples(),
            Act::LatestRelease { tag } => {
                self.update_out = None;
                // While a version is being installed the news is held as it was at the click (ST8.10).
                if self.installing() {
                    return;
                }
                // No answer leaves what is known as it is, and is asked for again sooner.
                if !tag.is_empty() {
                    self.update = update::newer(&tag, env!("CARGO_PKG_VERSION"));
                    self.update_next = Some(now + UPDATE_EVERY);
                }
                // Every answer, late ones too, says how the latest look went, once one was asked for by hand.
                if self.update_check.is_some() {
                    self.update_check = Some(match (tag.is_empty(), self.update.is_some()) {
                        (true, _) => LookState::Failed,
                        (false, true) => LookState::Newer,
                        (false, false) => LookState::Current,
                    });
                }
            }
            Act::UpdateLater { version } => {
                if !self.installing() && self.update.as_deref() == Some(version.as_str()) {
                    self.settings.update_skipped = version;
                    self.save_settings();
                }
            }
            Act::CheckUpdateNow => {
                // Only a copy a person started looks; a press while checking does nothing.
                if !(self.live && self.looks_for_updates) || matches!(self.update_check, Some(LookState::Checking(_))) || self.installing() {
                    return;
                }
                self.update_check = Some(LookState::Checking(now));
                // A look already out serves this press too.
                if !self.look_out(now) {
                    self.update_by_hand = true;
                }
            }
            Act::Updater { able } => {
                // Only a copy that may look can install (ST8.9).
                if self.live && self.looks_for_updates {
                    self.updater_able = able;
                }
            }
            Act::UpdateInstall { version } => {
                if !(self.may_install() && self.install == Install::Idle && self.update.as_deref() == Some(version.as_str())) {
                    return;
                }
                self.install_id += 1;
                self.install = Install::Downloading { version, heard: now, allowed: false, part: None };
                self.word_fetch = Some(FetchUpdate { url: update::FEED.to_string(), id: self.install_id });
            }
            Act::UpdateCancel => {
                // Once the word to relaunch is given the swap is under way: Cancel does nothing.
                if self.live && self.installing() && !matches!(self.install, Install::Ready { relaunched: Some(_) }) {
                    self.install = Install::Idle;
                    self.stop_updater();
                }
            }
            Act::UpdateFound { id, version, build, url } => {
                if !self.live || id != self.install_id {
                    return;
                }
                // What the feed offers is weighed once per install.
                let Install::Downloading { version: clicked, heard, allowed: allowed @ false, .. } = &mut self.install else { return };
                // Both of the feed's versions must be the one clicked: the one shown and the one
                // Sparkle compares and installs by.
                if version == *clicked && build == *clicked && update::archive_ok(&url) {
                    *heard = now;
                    *allowed = true;
                    self.word_download = true;
                } else {
                    self.fail_install();
                }
            }
            Act::UpdateProgress { id, state, part } => {
                if !self.live || id != self.install_id {
                    return;
                }
                match (state.as_str(), &mut self.install) {
                    ("downloading", Install::Downloading { heard, part: shown, .. }) => {
                        *heard = now;
                        *shown = part.filter(|p| (0.0..=100.0).contains(p)).map(|p| p.round() as u8);
                    }
                    // Ready only after the archive was let through.
                    ("ready", Install::Downloading { allowed: true, .. }) => self.install = Install::Ready { relaunched: None },
                    ("failed", Install::Downloading { .. } | Install::Ready { .. }) => self.fail_install(),
                    _ => {}
                }
            }
        }
    }

    /// A version is being fetched or is ready to replace this copy.
    fn installing(&self) -> bool {
        matches!(self.install, Install::Downloading { .. } | Install::Ready { .. })
    }

    /// This copy may install a newer version itself (ST8.9): a person started it, Swift said it
    /// can, and no install has failed in this run.
    fn may_install(&self) -> bool {
        self.live && self.looks_for_updates && self.updater_able && self.install != Install::Failed
    }

    /// Takes back every word to the updater not yet given, and tells it to stop.
    fn stop_updater(&mut self) {
        self.word_fetch = None;
        self.word_download = false;
        self.word_relaunch = false;
        self.word_cancel = true;
    }

    /// The install has failed, for the rest of this run (ST8.13).
    fn fail_install(&mut self) {
        self.install = Install::Failed;
        self.stop_updater();
    }

    /// Notes whether a request, real or sample, waits on a card. The tour's is setup's, and setup
    /// does not hold a relaunch (ST8.12).
    fn watch_calm(&mut self, now: Instant) {
        let waiting = self.store.sessions.iter().any(|s| s.pending.is_some() && !(s.sample && s.key == TOUR_KEY));
        if waiting {
            self.calm_since = None;
        } else if self.calm_since.is_none() {
            self.calm_since = Some(now);
        }
    }

    /// The install's clocks: the word to relaunch once all is calm, and the waits that fail it.
    fn tick_install(&mut self, now: Instant) {
        if !self.live {
            return;
        }
        match self.install {
            Install::Downloading { heard, .. } if now.saturating_duration_since(heard) >= INSTALL_WAIT => self.fail_install(),
            Install::Ready { relaunched: Some(at) } if now.saturating_duration_since(at) >= INSTALL_WAIT => self.fail_install(),
            Install::Ready { relaunched: None } if self.calm_since.is_some_and(|c| now.saturating_duration_since(c) >= RELAUNCH_CALM) => {
                self.install = Install::Ready { relaunched: Some(now) };
                self.word_relaunch = true;
            }
            _ => {}
        }
    }

    /// When the install's clocks next need a look.
    fn install_wake(&self) -> Option<Instant> {
        if !self.live {
            return None;
        }
        match self.install {
            Install::Downloading { heard, .. } => Some(heard + INSTALL_WAIT),
            Install::Ready { relaunched: Some(at) } => Some(at + INSTALL_WAIT),
            Install::Ready { relaunched: None } => self.calm_since.map(|c| c + RELAUNCH_CALM),
            Install::Idle | Install::Failed => None,
        }
    }

    fn housekeeping(&mut self, now: Instant) {
        if now.saturating_duration_since(self.last_sweep) >= SWEEP {
            self.last_sweep = now;
            self.store.sweep(&self.settings, now);
            // A second nudge for things that have been waiting a long time.
            if self.settings.reminder_minutes > 0 {
                let limit = Duration::from_secs(self.settings.reminder_minutes as u64 * 60);
                let mut remind = false;
                // The tour's request is never reminded of (PN10.4).
                for s in self.store.sessions.iter_mut().filter(|s| !(s.sample && s.key == TOUR_KEY)) {
                    if let Some(p) = s.pending.as_mut() {
                        if !p.reminded && now.saturating_duration_since(p.since) >= limit {
                            p.reminded = true;
                            remind = true;
                        }
                    }
                }
                if remind {
                    self.sound("reminder");
                }
            }
        }
        let busy = self.store.sessions.iter().any(|s| s.phase.working() || s.phase.needs_person());
        if busy {
            self.quiet_since = None;
        } else if self.quiet_since.is_none() {
            self.quiet_since = Some(now);
        }
        if self.live {
            self.check_hooks(now);
        }
    }

    fn hidden(&self, now: Instant) -> bool {
        // Setup is the one thing a new person has to find, so it is not hidden.
        self.settings.hide_when_idle && !self.open && !self.setup_running() && self.quiet_since.map(|t| now.saturating_duration_since(t) >= IDLE_HIDE).unwrap_or(false)
    }

    /// The agents found on this Mac that have none of Code Alert's hooks.
    fn unconnected(&self) -> Vec<String> {
        if !self.live {
            return vec![];
        }
        AGENTS.iter().filter(|a| self.statuses.get(a.id) == Some(&Status::Missing)).map(|a| a.name.to_string()).collect()
    }

    /// Opens the panel once when the app starts, so that starting it can be seen: on a screen with
    /// a notch a closed pill with no session is exactly behind the notch. It closes by itself.
    /// On a first launch it starts setup (PN14.1).
    fn greet(&mut self, now: Instant) {
        self.greeted = true;
        if self.setup_can_run() && !self.settings.onboarded {
            self.setup = Some(0);
        }
        self.open = true;
        self.opened = Opened::Done;
        // Opened at the start for setup: kept (PN14.11).
        self.kept = self.setup_running();
        self.pin_until = Some(now + GREET);
        self.left_since = None;
        if let Some((file, volume)) = self.sounds.pick("app_start", &self.settings, &paths::sounds_dir(&self.home)) {
            self.play.push(PlaySound { path: file.display().to_string(), volume });
        }
    }

    fn may_look_for_updates(&self) -> bool {
        self.live && self.looks_for_updates && self.settings.check_for_updates
    }

    /// A look asked for in the last 30 seconds still has no answer.
    fn look_out(&self, now: Instant) -> bool {
        self.update_out.is_some_and(|t| now.saturating_duration_since(t) < LOOK_WAIT)
    }

    /// When the day's look is next due: never while another look is out.
    fn daily_look_at(&self, now: Instant) -> Option<Instant> {
        if !self.may_look_for_updates() || self.installing() {
            return None;
        }
        let due = self.update_next.unwrap_or(now);
        Some(match self.update_out.filter(|_| self.look_out(now)) {
            Some(out) => due.max(out + LOOK_WAIT),
            None => due,
        })
    }

    /// The address to ask for the latest release, when it is time or "Check Now" asked. The day's
    /// look counts as done for an hour; an answer puts it a day away. One look is out at a time.
    fn update_check_due(&mut self, now: Instant) -> Option<String> {
        let daily = self.daily_look_at(now).is_some_and(|t| now >= t);
        let by_hand = std::mem::take(&mut self.update_by_hand);
        // No look while a version is being installed (ST8.10).
        if !(daily || by_hand) || self.look_out(now) || self.installing() {
            return None;
        }
        if daily {
            self.update_next = Some(now + UPDATE_RETRY);
        }
        self.update_out = Some(now);
        Some(update::LATEST.to_string())
    }

    /// The state of the latest look, which fails when 30 seconds pass with no answer.
    fn look_state(&mut self, now: Instant) -> Option<&'static str> {
        if let Some(LookState::Checking(since)) = self.update_check {
            if now.saturating_duration_since(since) >= LOOK_WAIT {
                self.update_check = Some(LookState::Failed);
            }
        }
        self.update_check.map(LookState::name)
    }

    /// What the snapshot says of a newer version: always while one is known, with the notice
    /// when nothing stands in its way (Settings ST8.5).
    fn update_note(&self) -> Option<UpdateNote> {
        let version = self.update.clone()?;
        // While a version is being installed the notice stays, whatever the switch and "Later" say (ST8.14).
        let card = (self.installing() || (self.settings.check_for_updates && update::past(&version, &self.settings.update_skipped)))
            && !self.setup_running()
            && !self.store.sessions.iter().any(|s| s.pending.is_some());
        let part = match self.install {
            Install::Downloading { part, .. } => part,
            _ => None,
        };
        Some(UpdateNote {
            version,
            current: env!("CARGO_PKG_VERSION").to_string(),
            url: update::PAGE.to_string(),
            card,
            install: self.updater_able && self.install != Install::Failed,
            state: self.install.name(),
            part,
        })
    }

    fn has_content(&self) -> bool {
        !self.store.sessions.is_empty() || self.setup_running()
    }

    /// Records which cards the front end found on screen, and marks their text as read where it can all be seen.
    fn report(&mut self, seen: Vec<Seen>, now: Instant) {
        let mut placed = vec![];
        if self.open {
            for one in seen {
                let Some(p) = self.pending_mut(&one.req) else { continue };
                // Text that fits, or a box scrolled to its end, counts as read only while on screen.
                if one.readable {
                    p.read = true;
                }
                placed.push((one.req.to_ref(), p.ask, [one.x, one.y]));
            }
        }
        self.watch.report_placed(placed, now);
    }

    /// Opens on hover and closes when the pointer has left, as the preferences say.
    fn follow_pointer(&mut self, pointer_in: bool, typing: bool, now: Instant) {
        if !self.open {
            // With nothing running there is still the panel to see: that the app is there, and its settings.
            if pointer_in && !self.hidden(now) && self.settings.expand_on_hover {
                let since = *self.hover_since.get_or_insert(now);
                if now.saturating_duration_since(since).as_secs_f32() >= self.settings.hover_delay {
                    self.open = true;
                    self.opened = Opened::Hover;
                    self.kept = false;
                    self.left_since = None;
                    self.hover_since = None;
                }
            } else {
                self.hover_since = None;
            }
            return;
        }
        self.hover_since = None;
        if pointer_in {
            self.left_since = None;
            return;
        }
        let since = *self.left_since.get_or_insert(now);
        let away = now.saturating_duration_since(since) >= LEAVE_GRACE;
        let pinned = self.pin_until.map(|t| now < t).unwrap_or(false);
        let waiting = self.store.sessions.iter().any(|s| s.pending.is_some());
        let kept = self.kept && self.setup_running();
        let close = away
            && !pinned
            && !typing
            && match self.opened {
                // Kept for setup: open while setup is not aside (PN14.11).
                _ if kept && !self.aside() => false,
                Opened::Attention => !waiting || self.attention_dismissed,
                // Kept and aside, not opened for attention: it counts as opened by hand.
                Opened::Done if !kept => true,
                Opened::Done | Opened::Hover | Opened::Manual => self.settings.collapse_on_leave,
            };
        if close {
            self.open = false;
            self.kept = false;
            self.pin_until = None;
        }
    }

    /// Takes in what happened since the last call and says what should be on screen now.
    pub fn update(&mut self, input: Input, now: Instant) -> Snapshot {
        if let Some(screen) = input.screen {
            self.screen = screen;
        }
        self.front_app = input.front_app;
        self.still = input.still;
        let was_open = self.open;
        self.pump(now);
        self.watch_calm(now);
        self.watch_aside(now);
        // The tour's time up to now counted as things stood before this call.
        self.tick_tour(now);
        // The cards are judged by where the person saw them when they clicked.
        self.report(input.on_screen, now);
        for a in input.actions {
            self.act(a, now);
            // An answer that ends aside guards the actions after it in the same call too.
            self.watch_aside(now);
        }
        self.housekeeping(now);
        self.watch_aside(now);
        self.follow_pointer(input.pointer_in, input.typing, now);
        // An answer moves the tour on at once, and whether its time counts from here may have changed.
        self.tick_tour(now);
        // A panel the person opened, or put the pointer in, has been looked at. One that opened by
        // itself and closed again has not: nobody may have been there.
        if self.open && (input.pointer_in || matches!(self.opened, Opened::Hover | Opened::Manual)) {
            self.looked = true;
        }
        if !self.open {
            // Work that finished or failed stays marked while the list is open, so it can be told from
            // the rest, and counts as seen once the person closes it.
            if was_open && self.looked {
                self.store.sessions.iter_mut().filter(|s| matches!(s.phase, Phase::Done | Phase::Failed)).for_each(|s| s.unread = false);
            }
            self.looked = false;
            self.watch.report_placed(vec![], now);
        }
        if self.flash.as_ref().map(|(_, at)| now.saturating_duration_since(*at) >= FLASH).unwrap_or(false) {
            self.flash = None;
        }
        self.snapshot(now)
    }

    fn next_wake(&self, now: Instant) -> Option<Duration> {
        let mut wake: Option<Duration> = None;
        let mut at = |d: Duration| wake = Some(wake.map_or(d, |w| w.min(d)));
        if let Some(h) = self.hover_since {
            at(remaining(h + seconds(self.settings.hover_delay), now));
        }
        if self.open {
            at(OPEN_TICK);
            if let Some(l) = self.left_since {
                if now.saturating_duration_since(l) < LEAVE_GRACE {
                    at(remaining(l + LEAVE_GRACE, now));
                }
            }
            if let Some(p) = self.pin_until.filter(|p| *p > now) {
                at(remaining(p, now));
            }
        } else if !self.store.sessions.is_empty() {
            at(CLOSED_TICK);
        }
        if let Some((_, t)) = &self.flash {
            at(remaining(*t + FLASH, now));
        }
        // The end of the tour's timed part, while its time counts.
        if let Some(tour) = self.tour {
            if let (Some(since), Some(lasts)) = (tour.clock, tour.part.lasts()) {
                at(remaining(since + lasts.saturating_sub(tour.spent), now));
            }
        }
        if self.live {
            at(remaining(self.last_hook_check.unwrap_or(now) + HOOK_CHECK, now));
        }
        if let Some(t) = self.daily_look_at(now) {
            at(remaining(t, now));
        }
        if let Some(LookState::Checking(since)) = self.update_check {
            at(remaining(since + LOOK_WAIT, now));
        }
        if let Some(t) = self.install_wake() {
            at(remaining(t, now));
        }
        if self.settings.hide_when_idle && !self.open {
            if let Some(q) = self.quiet_since.filter(|q| now.saturating_duration_since(*q) < IDLE_HIDE) {
                at(remaining(q + IDLE_HIDE, now));
            }
        }
        wake
    }

    // ------------------------------------------------------------------
    // What is on screen
    // ------------------------------------------------------------------

    fn secs(&self, since: Instant, now: Instant) -> f32 {
        if self.still {
            wave::SETTLED
        } else {
            now.saturating_duration_since(since).as_secs_f32()
        }
    }

    fn wave_of(&self, s: &Session, now: Instant) -> Wave {
        Wave {
            phase: wave::phase_code(s.phase),
            since: self.secs(s.phase_since, now),
            long: s.long_finish,
            unread: s.unread,
            kids: vec![],
            tint: self.tint_of(s),
            stalled: self.stalled(s, now).is_some(),
        }
    }

    /// How long a working session has said nothing, once that is longer than the person allows.
    fn stalled(&self, s: &Session, now: Instant) -> Option<Duration> {
        s.stalled(Duration::from_secs(self.settings.stall_minutes as u64 * 60), now)
    }

    /// Wants a look: waiting, failed, finished and not seen, or making no progress.
    fn wants_a_look(&self, s: &Session, now: Instant) -> bool {
        s.phase.needs_person() || (matches!(s.phase, Phase::Failed | Phase::Done) && s.unread) || self.stalled(s, now).is_some()
    }

    /// The closed pill: one session is named with what it is doing; several get a mark each, with
    /// the one that wants a look named, or a count when none or more than one does.
    fn pill(&self, now: Instant) -> Option<Pill> {
        let store = &self.store;
        let order = store.ordered();
        if order.is_empty() && self.setup_running() {
            // Nothing running and setup not finished: say who this is and what there is to do.
            return Some(Pill { name: None, words: "Code Alert".to_string(), words_color: TEXT, marks: vec![], status: "Set up".to_string(), status_color: WORK, logo: false });
        }
        if order.is_empty() {
            // Nothing running: the app's own mark and one mark at rest. A notch would otherwise hide the pill whole.
            let wave = Wave { phase: wave::phase_code(Phase::Ready), since: wave::SETTLED, long: false, unread: false, kids: vec![], tint: DIM, stalled: false };
            return Some(Pill { name: None, words: String::new(), words_color: DIM, marks: vec![Mark { wave, more: 0 }], status: String::new(), status_color: DIM, logo: true });
        }
        let first = &store.sessions[*order.first()?];
        let named = |s: &Session, text: String, verb: &str, verb_color: Rgb| {
            let (_, badge, badge_color) = agents::display(&s.source);
            PillName { agent: s.source.clone(), badge, badge_color, text, verb: verb.to_string(), verb_color }
        };
        if order.len() == 1 {
            let (status, status_color) = match (self.stalled(first, now), first.phase) {
                (Some(quiet), _) => (format!("No progress {}", present::ago(quiet.as_secs())), NEED),
                (None, Phase::Tool) => (first.verb.clone(), phase_color(first.phase)),
                (None, _) => (first.status_text(), phase_color(first.phase)),
            };
            let wave = Wave { kids: self.kids_of(first, now), ..self.wave_of(first, now) };
            return Some(Pill {
                name: Some(named(first, first.display_title(), "", DIM)),
                words: String::new(),
                words_color: DIM,
                marks: vec![Mark { wave, more: 0 }],
                status,
                status_color,
                logo: false,
            });
        }
        let look: Vec<bool> = order.iter().map(|&i| self.wants_a_look(&store.sessions[i], now)).collect();
        let (alone, shared) = share_marks(&look, PILL_MARKS);
        let mut marks: Vec<Mark> = alone.iter().map(|&at| Mark { wave: self.wave_of(&store.sessions[order[at]], now), more: 0 }).collect();
        if !shared.is_empty() {
            // One grey wave for the rest: a working one if there is any, so the mark moves while they do.
            let rest: Vec<usize> = shared.iter().map(|&at| order[at]).collect();
            let shown = rest.iter().copied().find(|&i| store.sessions[i].phase.working()).unwrap_or(rest[0]);
            let wave = Wave { tint: DIM, stalled: false, ..self.wave_of(&store.sessions[shown], now) };
            marks.push(Mark { wave, more: rest.len() });
        }
        let count = |f: &dyn Fn(&Session) -> bool| store.sessions.iter().filter(|s| f(s)).count();
        let waiting = store.waiting_count();
        let failed = count(&|s| s.phase == Phase::Failed && s.unread);
        let stalled = count(&|s| self.stalled(s, now).is_some());
        let working = store.working_count();
        let done = count(&|s| s.phase == Phase::Done && s.unread);
        let (words, words_color) = if waiting > 0 {
            (format!("{waiting} need{} you", if waiting == 1 { "s" } else { "" }), NEED)
        } else if failed > 0 {
            (format!("{failed} failed"), CORAL)
        } else if stalled > 0 {
            (format!("{stalled} stalled"), NEED)
        } else if working > 0 {
            (format!("{working} working"), TEXT)
        } else if done > 0 {
            (format!("{done} done"), DONE)
        } else {
            (format!("{} idle", store.sessions.len()), DIM)
        };
        // Exactly one wants a look: it is named, with why.
        let wanting: Vec<usize> = (0..order.len()).filter(|&at| look[at]).collect();
        let name = (wanting.len() == 1).then(|| {
            let s = &store.sessions[order[wanting[0]]];
            let (verb, color) = match s.phase {
                _ if self.stalled(s, now).is_some() => ("stalled", NEED),
                Phase::Failed => ("failed", CORAL),
                Phase::Done => ("done", DONE),
                _ => ("asks", NEED),
            };
            named(s, if s.project.is_empty() { s.display_title() } else { s.project.clone() }, verb, color)
        });
        Some(Pill { name, words, words_color, marks, status: String::new(), status_color: DIM, logo: false })
    }

    fn tint_of(&self, s: &Session) -> Rgb {
        TINTS[self.tints.get(&s.key).map(|(slot, _)| *slot).unwrap_or(0) % TINTS.len()]
    }

    /// Gives every listed session a working colour: the one it had, or else a new one.
    fn assign_tints(&mut self) {
        let listed: Vec<&String> = self.store.sessions.iter().map(|s| &s.key).collect();
        self.tints.retain(|key, _| listed.contains(&key));
        for key in listed {
            if !self.tints.contains_key(key) {
                let held: Vec<(usize, u64)> = self.tints.values().copied().collect();
                self.tint_turn += 1;
                self.tints.insert(key.clone(), (next_tint(&held, TINTS.len()), self.tint_turn));
            }
        }
    }

    /// The subagents beside the wave in the pill: running ones split off, and ones that just finished come back.
    fn kids_of(&self, s: &Session, now: Instant) -> Vec<[f32; 2]> {
        let secs = |at: Instant| now.saturating_duration_since(at).as_secs_f32();
        if self.still {
            return s.subagents.iter().take(2).map(|_| [wave::SETTLED, -1.0]).collect();
        }
        let running = s.subagents.iter().map(|a| [secs(a.started), -1.0]);
        let back = s.finished.iter().filter_map(|a| a.ended).filter(|e| secs(*e) < 0.5).map(|e| [wave::SETTLED, secs(e)]);
        running.chain(back).take(2).collect()
    }

    fn pill_size(&self, hidden: bool) -> (f32, f32, f32) {
        let s = &self.settings;
        let notch = if self.screen.notch_w > 0.0 { self.screen.notch_w + s.notch_width_adjust } else { 0.0 };
        let h = (self.screen.bar_h + s.notch_height_adjust).max(22.0);
        let middle = if notch > 0.0 { notch } else { NO_NOTCH_GAP };
        if hidden {
            return (notch, h, middle);
        }
        if self.store.sessions.is_empty() && !self.setup_running() {
            // Nothing running: a short wing each side of the middle, so the app can be seen to be there.
            return (middle + IDLE_SIDE * 2.0, h, middle);
        }
        (middle + PILL_SIDE * 2.0, h, middle)
    }

    fn tags(&self, s: &Session) -> Vec<Tag> {
        let plain = |text: String| Tag { text, color: DIM, plain: true };
        let mut out = vec![];
        if s.sample {
            out.push(plain("Sample".to_string()));
        }
        // With the subagent box switched off, the number running is still worth a tag.
        if !self.settings.show_subagents && !s.subagents.is_empty() {
            out.push(Tag { text: count_subagents(s.subagents.len()), color: WORK, plain: false });
        }
        if self.settings.show_model && !s.model.is_empty() {
            out.push(plain(one_line(&s.model, 24)));
        }
        let agent = agent_name(&s.source);
        let host = jump::host_name(&s.ctx);
        // An editor with its own agent would only say its name twice.
        let host = if host == agent { String::new() } else { host };
        out.push(Tag { text: agent, color: agents::display(&s.source).2, plain: false });
        if !host.is_empty() {
            out.push(plain(host));
        }
        out
    }

    fn subs_of(&self, s: &Session, now: Instant) -> Option<Subs> {
        if !self.settings.show_subagents || (s.subagents.is_empty() && s.finished.is_empty()) {
            return None;
        }
        let (running, finished) = subagent_split(s.subagents.len(), s.finished.len());
        let who = agent_name(&s.source);
        let latest = &s.finished[s.finished.len() - finished..];
        let rows = s
            .subagents
            .iter()
            .take(running)
            .chain(latest)
            .map(|a| {
                let waiting = s.subagent_waiting(&a.id);
                let over = a.ended.is_some();
                let phase = match (over, waiting) {
                    (true, _) => Phase::Done,
                    (_, true) => Phase::Attention,
                    _ => Phase::Tool,
                };
                let secs = a.ended.unwrap_or(now).saturating_duration_since(a.started).as_secs();
                let word = if over {
                    "Done"
                } else if waiting {
                    "Waiting"
                } else {
                    "Working"
                };
                SubRow {
                    name: a.name(),
                    state: format!("{word} · {}", present::elapsed(secs)),
                    who: who.clone(),
                    over,
                    waiting,
                    activity: (!over).then(|| a.activity(waiting)),
                    wave: Wave { phase: wave::phase_code(phase), since: self.secs(a.ended.unwrap_or(a.started), now), long: false, unread: true, kids: vec![], tint: self.tint_of(s), stalled: false },
                }
            })
            .collect();
        let more: Vec<String> = [(s.subagents.len() - running, "running"), (s.finished.len() - finished, "done")]
            .iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, word)| format!("{n} more {word}"))
            .collect();
        Some(Subs {
            count: s.subagents.len() + s.finished.len(),
            dark: s.phase.needs_person(),
            rows,
            more: (!more.is_empty()).then(|| more.join(", ")),
            summary: [(s.subagents.len(), "running"), (s.finished.len(), "done")]
                .iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, word)| format!("{n} {word}"))
                .collect::<Vec<_>>()
                .join(", "),
        })
    }

    fn pending_of(&self, s: &Session, p: &Pending) -> PendingView {
        let agent = agents::display(&s.source).0;
        let heading = match p.ask {
            Ask::Approval => {
                let who = if p.from.is_empty() { agent.clone() } else { format!("Subagent “{}”", p.from) };
                format!("{who} wants to {}", request_phrase(&p.tool))
            }
            Ask::Plan => format!("{agent} has a plan and is waiting for your go-ahead"),
            Ask::Question => format!("{agent} asks"),
        };
        PendingView {
            req: ReqId::of(&RequestRef::of(s, p)),
            ask: match p.ask {
                Ask::Approval => "approval",
                Ask::Question => "question",
                Ask::Plan => "plan",
            },
            agent,
            heading,
            detail: p.detail.clone(),
            too_large: p.too_large,
            not_shown: p.not_shown,
            cut_note: if p.cut { CUT_NOTE } else { "" },
            read: p.read,
            can_always: p.can_always,
            suggestions: p
                .suggestions
                .iter()
                .map(|x| SuggestionView {
                    words: suggestion_words(&x.entry),
                    saved: x.entry.get("destination").and_then(|d| d.as_str()).and_then(save_words).map(str::to_string),
                    kind: match x.kind {
                        SuggestionKind::Narrow => "narrow",
                        SuggestionKind::Broad => "broad",
                        SuggestionKind::NotSendable => "not_sendable",
                    },
                    ticked: x.ticked,
                })
                .collect(),
            questions: p
                .questions
                .iter()
                .map(|q| QuestionView {
                    text: q.text.clone(),
                    header: q.header.clone(),
                    multi: q.multi,
                    choices: q.choices.iter().map(|c| ChoiceView { label: c.label.clone(), description: c.description.clone() }).collect(),
                })
                .collect(),
            plan: p.plan.clone(),
            queued: s.queued(),
        }
    }

    fn card_of(&self, s: &Session, first: bool, now: Instant) -> Card {
        let settings = &self.settings;
        let full = gets_full_card(s, first, now);
        let name = s.display_title();
        // Without a name of its own the session already goes by its project.
        let with_project = settings.show_project && !s.project.is_empty() && name != s.project;
        let unread_done = s.phase == Phase::Done && s.unread;
        let stalled = self.stalled(s, now);
        let mut tags = self.tags(s);
        if let Some(quiet) = stalled {
            tags.insert(0, Tag { text: format!("No progress {}", present::ago(quiet.as_secs())), color: NEED, plain: false });
        }

        // What it says under its title: the person's last prompt, and the last reply or what is going on.
        let prompt = one_line(&s.last_prompt, 160);
        let has_prompt = !prompt.is_empty() && one_line(&s.last_prompt, 70) != name;
        // A request says what it needs in its own words right below.
        let line = if s.pending.is_some() {
            None
        } else {
            let reply = if matches!(s.phase, Phase::Done | Phase::Subagents) { plain_reply(&s.message) } else { String::new() };
            let (text, color) = match s.phase {
                _ if !reply.is_empty() => (reply, DIM),
                Phase::Thinking => ("Working…".to_string(), FAINT),
                Phase::Tool | Phase::Subagents | Phase::Compacting | Phase::Ready => (s.phase_text(), FAINT),
                Phase::Done if settings.click_to_jump => ("Done — click to jump".to_string(), DONE),
                _ => (s.phase_text(), phase_color(s.phase)),
            };
            let color = if stalled.is_some() { NEED } else { color };
            // With no prompt to show above it, a reply may use that room.
            Some(Line { text, color, rows: if has_prompt { 1 } else { 3 } })
        };
        let tip = (s.phase == Phase::Done && !s.message.is_empty())
            .then(|| s.message.lines().filter(|l| !l.trim().is_empty()).take(4).map(|l| one_line(l, 90)).collect::<Vec<_>>().join("\n"));

        Card {
            id: SesId::of(s),
            full,
            needs: s.phase.needs_person(),
            wave: self.wave_of(s, now),
            project: with_project.then(|| s.project.clone()),
            worktree: (with_project && !s.worktree.is_empty()).then(|| one_line(&s.worktree, 28)),
            name,
            tags,
            age: (!unread_done).then(|| present::ago(now.saturating_duration_since(s.updated).as_secs())),
            prompt: (full && has_prompt).then_some(prompt),
            line: if full { line } else { None },
            tip,
            subs: if full { self.subs_of(s, now) } else { None },
            pending: s.pending.as_ref().map(|p| self.pending_of(s, p)),
            attention: s.pending.is_none() && s.phase == Phase::Attention,
        }
    }

    /// Every agent found on this Mac, as Settings lists it.
    fn agent_rows(&self) -> Vec<AgentRow> {
        AGENTS
            .iter()
            .filter_map(|spec| {
                let status = self.statuses.get(spec.id)?;
                let (word, detail) = match status {
                    Status::NotDetected => return None,
                    Status::Missing => ("missing", None),
                    Status::Installed => ("installed", None),
                    Status::Partial(missing) => ("partial", Some(format!("Missing or out of date: {}", missing.join(", ")))),
                    Status::Broken(why) => ("broken", Some(why.clone())),
                };
                Some(AgentRow {
                    id: spec.id.to_string(),
                    name: spec.name.to_string(),
                    badge: spec.badge.to_string(),
                    color: spec.color,
                    status: word,
                    detail,
                    file: paths::tilde(&self.home, &self.home.join(spec.target)),
                    can: match spec.answers {
                        Answers::Full => "status, approvals, questions and plans",
                        Answers::AllowDeny => "status; allow / deny when switched on below",
                        Answers::WatchOnly => "status and alerts",
                    },
                    checked: spec.checked,
                    note: self.notes.get(spec.id).cloned(),
                })
            })
            .collect()
    }

    fn agents_view(&self) -> AgentsView {
        let found = self.agent_rows();
        let absent = AGENTS.iter().filter(|a| !found.iter().any(|f| f.id == a.id)).map(|a| a.name.to_string()).collect();
        let home = &self.home;
        AgentsView {
            found,
            absent,
            not_yet: NOT_YET.iter().map(|s| s.to_string()).collect(),
            note: self.notes.get("*").cloned(),
            launcher: paths::tilde(home, &paths::launcher_path(home)),
            files: vec![
                ("Preferences".to_string(), paths::tilde(home, &paths::settings_path(home))),
                ("Helper that agents call".to_string(), paths::tilde(home, &paths::launcher_path(home))),
                ("Backups of agent settings".to_string(), paths::tilde(home, &paths::backups_dir(home))),
            ],
            version: env!("CARGO_PKG_VERSION").to_string(),
            sound_moments: SOUND_MOMENTS.iter().map(|(k, n, h)| (k.to_string(), n.to_string(), h.to_string())).collect(),
            own_sounds: OWN_SOUNDS.iter().map(|(n, ..)| n.to_string()).collect(),
            system_sounds: SYSTEM_SOUNDS.iter().map(|s| s.to_string()).collect(),
            // A picture or demo reads no files, and this folder is the person's own.
            custom_sounds: if self.live { crate::sound::custom_sounds(&paths::sounds_dir(&self.home)) } else { Vec::new() },
            sounds_dir: paths::sounds_dir(&self.home).display().to_string(),
        }
    }

    /// The tour is a demonstration, not real work (Settings spec ST4.7).
    fn work_is_on(&self, now: Instant) -> bool {
        let tour = |s: &Session| s.sample && s.key == TOUR_KEY;
        let sessions = &self.store.sessions;
        sessions.iter().any(|s| s.phase.working() && !tour(s) && self.stalled(s, now).is_none()) && sessions.iter().all(|s| s.pending.is_none())
    }

    fn work_sound(&mut self, now: Instant) -> Option<PlaySound> {
        let on = self.work_is_on(now);
        let turned_on = on && !self.work_was_on;
        self.work_was_on = on;
        if !self.settings.working_loop {
            if turned_on {
                self.sound("working");
            }
            return None;
        }
        if !on || !self.live {
            return None;
        }
        let (file, volume) = self.sounds.looped("working", &self.settings, &paths::sounds_dir(&self.home))?;
        Some(PlaySound { path: file.display().to_string(), volume })
    }

    fn snapshot(&mut self, now: Instant) -> Snapshot {
        let loop_sound = self.work_sound(now);
        self.assign_tints();
        self.watch_calm(now);
        self.tick_install(now);
        let check_update = self.update_check_due(now);
        let update_check = self.look_state(now);
        let update_note = self.update_note();
        let hidden = self.hidden(now);
        let pill = self.pill(now);
        let (pill_w, pill_h, middle_w) = self.pill_size(hidden);
        let store = &self.store;
        let waiting = store.waiting_count();
        let working = store.working_count();
        let stalled = store.sessions.iter().filter(|s| self.stalled(s, now).is_some()).count();
        let summary = if store.sessions.is_empty() {
            "Code Alert".to_string()
        } else if waiting > 0 {
            format!("{waiting} waiting for you")
        } else if stalled > 0 {
            format!("{working} working · {stalled} stalled")
        } else if working > 0 {
            format!("{working} working")
        } else {
            format!("{} session{}", store.sessions.len(), if store.sessions.len() == 1 { "" } else { "s" })
        };
        // Setup takes the place of the empty panel, and nothing offers to connect outside it.
        let empty = (store.sessions.is_empty() && !self.setup_running()).then(|| Empty { connect: false, found: self.unconnected() });
        let setup = self.setup_view();
        let sessions = store.ordered().into_iter().enumerate().map(|(place, i)| self.card_of(&store.sessions[i], place == 0, now)).collect();
        let approval_waiting = store.sessions.iter().any(|s| s.pending.as_ref().map(|p| p.ask != Ask::Question).unwrap_or(false));
        Snapshot {
            live: self.live,
            open: self.open,
            hidden,
            has_content: self.has_content(),
            still: self.still,
            pill_w,
            pill_h,
            middle_w,
            has_notch: self.screen.notch_w > 0.0,
            summary,
            summary_need: waiting > 0 || stalled > 0,
            pill,
            empty,
            setup,
            sessions,
            flash: self.flash.as_ref().map(|(r, _)| ReqId::of(r)),
            hotkeys_base: self.live && self.settings.shortcuts_on,
            // Allow / deny are only claimed while a request is waiting, so they stay free for other apps the rest of the time.
            hotkeys_answer: self.live && self.settings.shortcuts_on && approval_waiting,
            sounds: std::mem::take(&mut self.play),
            loop_sound,
            next_wake_ms: self.next_wake(now).map(|d| d.as_millis() as u64),
            quit: self.quit,
            show_settings: std::mem::take(&mut self.show_settings),
            check_update,
            update: update_note,
            update_check,
            fetch_update: self.word_fetch.take(),
            download_update: std::mem::take(&mut self.word_download),
            cancel_update: std::mem::take(&mut self.word_cancel),
            relaunch_update: std::mem::take(&mut self.word_relaunch),
            settings: self.settings.clone(),
            agents: self.agents_view(),
        }
    }
}

/// Which sessions get a mark of their own in the pill and which share one, as places in the list.
/// `look` says, in the order they are listed, which sessions want a look. Up to `most` sessions each
/// get a mark. With more, only those that want a look do, the first `most - 1` of them, and all the
/// others share the last mark.
fn share_marks(look: &[bool], most: usize) -> (Vec<usize>, Vec<usize>) {
    if look.len() <= most {
        return ((0..look.len()).collect(), vec![]);
    }
    let alone: Vec<usize> = (0..look.len()).filter(|&i| look[i]).take(most.saturating_sub(1)).collect();
    let shared = (0..look.len()).filter(|i| !alone.contains(i)).collect();
    (alone, shared)
}

/// The colour for a new session, given the colours held now as (colour, when it was handed out).
/// A colour nobody holds comes first, the lowest of them. With every colour taken, sessions must
/// share: it is the least shared colour, and among those the one handed out longest ago, so the
/// two sessions that match are as far apart in age as can be.
fn next_tint(held: &[(usize, u64)], colours: usize) -> usize {
    (0..colours)
        .min_by_key(|c| {
            let holders = held.iter().filter(|(slot, _)| slot == c);
            (holders.clone().count(), holders.map(|(_, turn)| *turn).max().unwrap_or(0))
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Envelope;
    use serde_json::json;

    fn engine(store: Store, now: Instant) -> Engine {
        let settings = Settings { onboarded: true, ..Default::default() };
        Engine::with(false, PathBuf::from("/nonexistent-code-alert-home"), settings, store, None, now)
    }

    /// An engine on a notch screen that has found an agent it is not connected to. It is marked
    /// live so that the offer to connect is made, but it has no sounds and its hooks were "just checked".
    fn before_setup(onboarded: bool, now: Instant) -> Engine {
        let settings = Settings { onboarded, ..Default::default() };
        let mut e = Engine::with(false, PathBuf::from("/nonexistent-code-alert-home"), settings, Store::default(), None, now);
        e.live = true;
        e.last_hook_check = Some(now);
        e.statuses.insert(AGENTS[0].id, Status::Missing);
        e.screen = Screen { notch_w: 180.0, bar_h: 32.0 };
        e
    }

    #[test]
    fn before_the_agents_are_connected_the_pill_can_be_seen_beside_the_notch() {
        let now = Instant::now();
        let mut e = before_setup(false, now);
        // Setup runs on a first launch by a person (PN14.1); the pill is looked at closed.
        e.greet(now);
        e.open = false;
        let snap = e.snapshot(now);
        assert!(snap.pill_w > snap.middle_w, "the pill reaches past the notch");
        let pill = snap.pill.expect("a pill with something to read");
        assert_eq!((pill.words.as_str(), pill.status.as_str(), pill.logo), ("Code Alert", "Set up", false));
        assert!(pill.name.is_none() && pill.marks.is_empty());
        // Hiding when idle does not take it away while the offer stands.
        e.settings.hide_when_idle = true;
        let later = now + IDLE_HIDE + Duration::from_secs(5);
        e.last_hook_check = Some(later);
        let snap = e.snapshot(later);
        assert!(!snap.hidden && snap.pill_w > snap.middle_w);
        // Once the person has connected or skipped, nothing running means nothing to see.
        // Once the person has connected or skipped, the pill goes back to resting (below).
        let mut e = before_setup(true, now);
        assert_eq!(e.snapshot(now).pill.unwrap().status, "");
    }

    #[test]
    fn with_nothing_running_a_notch_screen_still_shows_that_the_app_is_there() {
        let now = Instant::now();
        let mut e = before_setup(true, now);
        let snap = e.snapshot(now);
        // A short wing each side of the notch, with one resting mark and no words.
        assert_eq!(snap.pill_w, snap.middle_w + IDLE_SIDE * 2.0);
        let pill = snap.pill.expect("a resting pill");
        assert!(pill.name.is_none() && pill.words.is_empty() && pill.status.is_empty());
        assert!(pill.logo, "the app's mark on the left");
        assert_eq!(pill.marks.len(), 1);
        let wave = &pill.marks[0].wave;
        assert_eq!((wave.phase, wave.tint, wave.unread, wave.stalled), (wave::phase_code(Phase::Ready), DIM, false, false));
        // Someone who wants nothing there can have that: hiding when idle takes it away.
        e.settings.hide_when_idle = true;
        let later = now + IDLE_HIDE + Duration::from_secs(5);
        e.last_hook_check = Some(later);
        let snap = e.snapshot(later);
        assert!(snap.hidden);
        assert_eq!(snap.pill_w, snap.middle_w);
        // A screen without a notch shows the same, around its small middle.
        let mut e = before_setup(true, now);
        e.screen = Screen { notch_w: 0.0, bar_h: 24.0 };
        let snap = e.snapshot(now);
        let pill = snap.pill.expect("a resting pill");
        assert!(pill.logo && pill.marks.len() == 1);
        assert_eq!((snap.middle_w, snap.pill_w), (NO_NOTCH_GAP, NO_NOTCH_GAP + IDLE_SIDE * 2.0));
    }

    #[test]
    fn starting_the_app_opens_the_panel_once_and_it_closes_by_itself() {
        let now = Instant::now();
        // Someone already set up; while setup runs the panel is kept instead (PN14.11).
        {
            let (onboarded, hold) = (true, GREET);
            let mut e = before_setup(onboarded, now);
            e.greet(now);
            assert!(e.snapshot(now).open, "open at the start");
            let mut at = now;
            // Nobody touches it: still open just before the hold ends, closed soon after.
            e.follow_pointer(false, false, at);
            at = now + hold - Duration::from_millis(100);
            e.follow_pointer(false, false, at);
            assert!(e.open, "held for {hold:?}");
            at = now + hold + LEAVE_GRACE + Duration::from_millis(100);
            e.follow_pointer(false, false, at);
            e.follow_pointer(false, false, at + LEAVE_GRACE + Duration::from_millis(100));
            assert!(!e.open, "closed after {hold:?}");
        }
    }

    #[test]
    fn the_pointer_opens_the_panel_with_nothing_running_and_leaving_closes_it() {
        let now = Instant::now();
        let mut e = before_setup(true, now);
        assert!(!e.has_content(), "no session and nothing to connect");
        e.follow_pointer(true, false, now);
        let at = now + Duration::from_millis(200);
        e.follow_pointer(true, false, at);
        assert!(e.open, "resting on the pill opens it without a click");
        // It stays open while the pointer is in it, however long.
        e.follow_pointer(true, false, at + Duration::from_secs(60));
        assert!(e.open);
        let left = at + Duration::from_secs(61);
        e.follow_pointer(false, false, left);
        e.follow_pointer(false, false, left + LEAVE_GRACE + Duration::from_millis(50));
        assert!(!e.open, "and closes once the pointer has left");
    }

    #[test]
    fn starting_the_app_plays_its_sound_unless_sounds_are_off() {
        let now = Instant::now();
        let mut e = before_setup(true, now);
        e.sounds.live = true;
        e.greet(now);
        assert_eq!(e.play.len(), 1);
        assert!(e.play[0].path.ends_with("hello.wav"), "{}", e.play[0].path);
        for change in [|s: &mut Settings| s.sounds_on = false, |s: &mut Settings| { s.sounds.insert("app_start".into(), "Off".into()); }] {
            let mut e = before_setup(true, now);
            e.sounds.live = true;
            change(&mut e.settings);
            e.greet(now);
            assert!(e.play.is_empty());
        }
    }

    #[test]
    fn a_copy_a_person_started_asks_for_the_latest_release_once_a_day() {
        let now = Instant::now();
        let mut e = before_setup(true, now);
        assert_eq!(e.snapshot(now).check_update, None, "a recording or a picture never asks");
        e.looks_for_updates = true;
        assert_eq!(e.snapshot(now).check_update.as_deref(), Some(update::LATEST));
        assert_eq!(e.snapshot(now + Duration::from_secs(5)).check_update, None, "asked once, not at every turn");
        // No answer: asked again after an hour.
        e.act(Act::LatestRelease { tag: String::new() }, now + Duration::from_secs(10));
        assert_eq!(e.snapshot(now + Duration::from_secs(1800)).check_update, None);
        let later = now + UPDATE_RETRY + Duration::from_secs(1);
        assert!(e.snapshot(later).check_update.is_some());
        // An answer: nothing more for a day.
        e.act(Act::LatestRelease { tag: format!("v{}", env!("CARGO_PKG_VERSION")) }, later);
        assert_eq!(e.snapshot(later + UPDATE_EVERY - Duration::from_secs(60)).check_update, None);
        assert!(e.snapshot(later + UPDATE_EVERY + Duration::from_secs(1)).check_update.is_some());
        assert!(e.next_wake(later).is_some_and(|d| d <= UPDATE_EVERY), "it wakes up for the next look");
    }

    #[test]
    fn a_newer_release_is_shown_with_the_fixed_page_and_an_odd_answer_is_not() {
        let now = Instant::now();
        let mut e = before_setup(true, now);
        e.looks_for_updates = true;
        assert_eq!(e.snapshot(now).update, None);
        e.act(Act::LatestRelease { tag: "v99.0.0".into() }, now);
        let current = env!("CARGO_PKG_VERSION").to_string();
        assert_eq!(e.snapshot(now).update, Some(UpdateNote { version: "99.0.0".into(), current, url: update::PAGE.into(), card: true, install: false, state: "idle", part: None }));
        // No answer later on does not take the news away.
        e.act(Act::LatestRelease { tag: String::new() }, now);
        assert!(e.snapshot(now).update.is_some());
        // Switched off: no notice and nothing asked; About still names what is known (ST8.5).
        e.settings.check_for_updates = false;
        let snap = e.snapshot(now + UPDATE_EVERY * 2);
        assert_eq!((snap.update.map(|u| (u.version, u.card)), snap.check_update), (Some(("99.0.0".into(), false)), None));
        e.settings.check_for_updates = true;
        // The same version, an older one, or something that is no version: no news.
        for tag in [format!("v{}", env!("CARGO_PKG_VERSION")), "v0.0.1".to_string(), "https://evil.example/x".to_string(), "v99.0.0-beta".to_string()] {
            e.act(Act::LatestRelease { tag: tag.clone() }, now);
            assert_eq!(e.snapshot(now).update, None, "{tag}");
        }
    }

    #[test]
    fn an_engine_that_was_not_asked_to_greet_starts_closed() {
        let now = Instant::now();
        let mut e = before_setup(false, now);
        assert!(!e.snapshot(now).open);
    }

    fn approval(store: &mut Store, session: &str, conn: u64, command: &str, now: Instant) {
        let payload = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": command}});
        let env = Envelope { v: 1, source: "claude".into(), event: "PermissionRequest".into(), payload, ctx: Default::default(), wait: true };
        store.apply(&env, conn, &Settings::default(), now);
    }

    fn input(pointer_in: bool) -> Input {
        Input { pointer_in, ..Default::default() }
    }

    fn req(e: &Engine) -> ReqId {
        let s = &e.store.sessions[0];
        ReqId::of(&RequestRef::of(s, s.pending.as_ref().unwrap()))
    }

    #[test]
    fn the_panel_opens_after_the_pointer_rests_and_closes_after_it_leaves() {
        let t0 = Instant::now();
        let mut e = engine(demo_store_calm(t0), t0);
        let snap = e.update(input(true), t0);
        assert!(!snap.open, "not before the rest time");
        assert!(snap.next_wake_ms.unwrap() <= 150, "asks to be called when the rest time is over");
        let snap = e.update(input(true), t0 + Duration::from_millis(160));
        assert!(snap.open);
        // The pointer leaves: a short grace, then it closes.
        let t1 = t0 + Duration::from_secs(1);
        let snap = e.update(input(false), t1);
        assert!(snap.open);
        assert!(snap.next_wake_ms.unwrap() <= 350);
        assert!(!e.update(input(false), t1 + Duration::from_millis(360)).open);
    }

    #[test]
    fn it_stays_open_while_typing_and_while_a_request_waits() {
        let t0 = Instant::now();
        let mut e = engine(demo_store_calm(t0), t0);
        e.update(Input { actions: vec![Act::Toggle], pointer_in: true, ..Default::default() }, t0);
        let later = t0 + Duration::from_secs(10);
        e.update(input(false), later);
        let typing = Input { typing: true, ..Default::default() };
        assert!(e.update(typing, later + Duration::from_secs(1)).open, "a text box has the keyboard");
        assert!(!e.update(input(false), later + Duration::from_secs(2)).open);

        // Opened because someone is needed: stays until that is settled or dismissed.
        let mut store = Store::default();
        approval(&mut store, "s", 1, "ls", t0);
        let mut e = engine(store, t0);
        e.reveal(Opened::Attention, "claude:s", t0);
        assert!(e.update(input(false), t0 + Duration::from_secs(30)).open);
        e.update(Input { actions: vec![Act::Escape], ..Default::default() }, t0 + Duration::from_secs(31));
        assert!(!e.open);
    }

    #[test]
    fn an_allow_needs_its_card_on_screen_and_still_for_a_second() {
        let t0 = Instant::now();
        let mut store = Store::default();
        approval(&mut store, "s", 1, "ls", t0);
        let mut e = engine(store, t0);
        e.force_open(true, t0);
        let r = req(&e);
        let seen = |readable| vec![Seen { req: r.clone(), x: 10.0, y: 80.0, readable }];

        // Never reported on screen: nothing happens, not even a flash.
        let snap = e.update(Input { actions: vec![Act::Allow { req: r.clone() }], ..Default::default() }, t0);
        assert!(snap.sessions[0].pending.is_some() && snap.flash.is_none());

        // On screen but only just: the card flashes and the request stays.
        let snap = e.update(Input { on_screen: seen(true), actions: vec![Act::Allow { req: r.clone() }], ..Default::default() }, t0 + Duration::from_millis(100));
        assert_eq!(snap.flash, Some(r.clone()));
        assert!(snap.sessions[0].pending.as_ref().unwrap().read);

        // The flash ends by itself.
        let snap = e.update(Input { on_screen: seen(true), ..Default::default() }, t0 + Duration::from_millis(700));
        assert!(snap.flash.is_none());

        // A second later, in the same place, it counts.
        let snap = e.update(Input { on_screen: seen(true), actions: vec![Act::Allow { req: r.clone() }], ..Default::default() }, t0 + Duration::from_millis(1200));
        assert!(snap.sessions[0].pending.is_none());
    }

    #[test]
    fn text_not_yet_read_holds_an_allow_but_never_a_deny() {
        let t0 = Instant::now();
        let mut store = Store::default();
        approval(&mut store, "s", 1, "ls", t0);
        let mut e = engine(store, t0);
        e.force_open(true, t0);
        let r = req(&e);
        let seen = vec![Seen { req: r.clone(), x: 10.0, y: 80.0, readable: false }];
        e.update(Input { on_screen: seen.clone(), ..Default::default() }, t0);
        let late = t0 + Duration::from_secs(3);
        let snap = e.update(Input { on_screen: seen.clone(), actions: vec![Act::Allow { req: r.clone() }], ..Default::default() }, late);
        assert!(snap.sessions[0].pending.is_some(), "not scrolled to the end yet");
        assert_eq!(snap.flash, Some(r.clone()));
        let snap = e.update(Input { on_screen: seen, actions: vec![Act::Deny { req: r, note: String::new() }], ..Default::default() }, late);
        assert!(snap.sessions[0].pending.is_none());
    }

    #[test]
    fn a_closed_panel_has_no_card_on_screen() {
        let t0 = Instant::now();
        let mut store = Store::default();
        approval(&mut store, "s", 1, "ls", t0);
        let mut e = engine(store, t0);
        let r = req(&e);
        let seen = vec![Seen { req: r.clone(), x: 10.0, y: 80.0, readable: true }];
        e.update(Input { on_screen: seen.clone(), ..Default::default() }, t0);
        let snap = e.update(Input { on_screen: seen, actions: vec![Act::Allow { req: r }], ..Default::default() }, t0 + Duration::from_secs(5));
        assert!(snap.sessions[0].pending.is_some());
        assert!(!snap.sessions[0].pending.as_ref().unwrap().read, "nothing is read through a closed panel");
    }

    #[test]
    fn an_answer_for_a_request_that_left_its_card_does_nothing() {
        let t0 = Instant::now();
        let mut store = Store::default();
        approval(&mut store, "s", 1, "ls", t0);
        approval(&mut store, "s", 2, "rm -rf build", t0);
        let mut e = engine(store, t0);
        e.force_open(true, t0);
        let first = req(&e);
        let stale = ReqId { conn: 2, ..first.clone() };
        let seen = vec![Seen { req: stale.clone(), x: 10.0, y: 80.0, readable: true }];
        e.update(Input { on_screen: seen.clone(), ..Default::default() }, t0);
        let snap = e.update(Input { on_screen: seen, actions: vec![Act::Allow { req: stale }], ..Default::default() }, t0 + Duration::from_secs(5));
        assert_eq!(snap.sessions[0].pending.as_ref().unwrap().req, first);
        assert_eq!(snap.sessions[0].pending.as_ref().unwrap().queued, 1);
    }

    #[test]
    fn answers_and_ticks_must_match_the_request() {
        let t0 = Instant::now();
        let mut e = engine(demo_store_asks(t0), t0);
        e.force_open(true, t0);
        let snap = e.update(Input::default(), t0);
        let card = snap.sessions.iter().find(|c| c.pending.as_ref().map(|p| p.ask == "question").unwrap_or(false)).expect("a question in the demo");
        let p = card.pending.as_ref().unwrap();
        // Too few answers: ignored.
        let snap = e.update(Input { actions: vec![Act::Answer { req: p.req.clone(), picked: vec![], typed: vec![] }], ..Default::default() }, t0);
        assert!(snap.sessions.iter().any(|c| c.pending.as_ref().map(|x| x.req == p.req).unwrap_or(false)));
        let n = p.questions.len();
        let snap = e.update(
            Input { actions: vec![Act::Answer { req: p.req.clone(), picked: vec![vec![0]; n], typed: vec![String::new(); n] }], ..Default::default() },
            t0,
        );
        assert!(!snap.sessions.iter().any(|c| c.pending.as_ref().map(|x| x.req == p.req).unwrap_or(false)));
    }

    fn prompt(store: &mut Store, session: &str, now: Instant) {
        let payload = json!({"session_id": session, "prompt": "do the thing"});
        let env = Envelope { v: 1, source: "claude".into(), event: "UserPromptSubmit".into(), payload, ctx: Default::default(), wait: false };
        store.apply(&env, 0, &Settings::default(), now);
    }

    #[test]
    fn a_working_session_that_says_nothing_is_marked_after_the_time_the_person_set() {
        let t0 = Instant::now();
        let min = |m: u64| t0 + Duration::from_secs(m * 60);
        let mut store = Store::default();
        prompt(&mut store, "a", t0);
        let mut e = engine(store, t0);
        // Five minutes is what it starts with.
        let snap = e.update(Input::default(), min(4));
        assert!(!snap.sessions[0].wave.stalled && !snap.summary.contains("stalled"));
        let snap = e.update(Input::default(), min(6));
        let card = &snap.sessions[0];
        let pill = snap.pill.as_ref().unwrap();
        assert!(card.wave.stalled && pill.marks[0].wave.stalled);
        assert_eq!(card.tags[0].text, "No progress 6m");
        assert_eq!((snap.summary.as_str(), snap.summary_need), ("1 working · 1 stalled", true));
        assert_eq!((pill.status.as_str(), pill.status_color), ("No progress 6m", NEED));
        // The person can wait longer, or switch it off.
        e.settings.stall_minutes = 10;
        assert!(!e.update(Input::default(), min(6)).sessions[0].wave.stalled);
        assert!(e.update(Input::default(), min(11)).sessions[0].wave.stalled);
        e.settings.stall_minutes = 0;
        assert!(!e.update(Input::default(), min(60)).sessions[0].wave.stalled);
        // Anything heard from it clears the mark.
        e.settings.stall_minutes = 5;
        prompt(&mut e.store, "a", min(61));
        assert!(!e.update(Input::default(), min(62)).sessions[0].wave.stalled);
        // One that waits for the person is not stalled, however long that takes.
        approval(&mut e.store, "a", 3, "ls", min(62));
        let snap = e.update(Input::default(), min(90));
        assert!(!snap.sessions[0].wave.stalled && !snap.pill.unwrap().status.contains("progress"));
    }

    #[test]
    fn with_more_sessions_than_marks_the_ones_that_want_a_look_keep_theirs_and_the_rest_share_one() {
        // Up to five: one each.
        assert_eq!(share_marks(&[false, true, false], 5), (vec![0, 1, 2], vec![]));
        assert_eq!(share_marks(&[false; 5], 5), ((0..5).collect(), vec![]));
        // Ten working: one mark for all of them.
        assert_eq!(share_marks(&[false; 10], 5), (vec![], (0..10).collect()));
        // Three of ten want a look.
        let look = [true, true, true, false, false, false, false, false, false, false];
        assert_eq!(share_marks(&look, 5), (vec![0, 1, 2], (3..10).collect()));
        // More want a look than there are marks: four keep theirs, the rest are counted.
        assert_eq!(share_marks(&[true; 8], 5), (vec![0, 1, 2, 3], (4..8).collect()));

        let t0 = Instant::now();
        let mut store = Store::default();
        for i in 0..10 {
            prompt(&mut store, &format!("s{i}"), t0);
        }
        approval(&mut store, "s3", 1, "ls", t0);
        approval(&mut store, "s7", 2, "ls", t0);
        let mut e = engine(store, t0);
        e.update(Input { screen: Some(Screen { notch_w: 180.0, bar_h: 32.0 }), ..Default::default() }, t0);
        let snap = e.update(Input::default(), t0);
        let pill = snap.pill.unwrap();
        assert_eq!(pill.marks.iter().map(|m| m.more).collect::<Vec<_>>(), vec![0, 0, 8]);
        assert!(pill.marks[0].wave.phase == pill.marks[1].wave.phase && pill.marks[2].wave.tint == DIM);
        // Two want a look, so neither is named: the left says how many.
        assert_eq!((pill.name, pill.words.as_str(), pill.words_color), (None, "2 need you", NEED));
        // The pill is as wide as ever.
        assert_eq!(snap.pill_w, 180.0 + 2.0 * PILL_SIDE);
    }

    #[test]
    fn a_failed_session_is_called_out_until_the_person_has_seen_it() {
        let t0 = Instant::now();
        let later = |s: u64| t0 + Duration::from_secs(s);
        let send = |store: &mut Store, session: &str, event: &str, at: Instant| {
            let payload = json!({"session_id": session, "cwd": format!("/nowhere/{session}"), "prompt": "go", "error": "rate limited"});
            let env = Envelope { v: 1, source: "claude".into(), event: event.into(), payload, ctx: Default::default(), wait: false };
            store.apply(&env, 0, &Settings::default(), at);
        };
        let mut store = Store::default();
        send(&mut store, "a", "UserPromptSubmit", t0);
        send(&mut store, "b", "UserPromptSubmit", t0);
        send(&mut store, "b", "StopFailure", t0);
        let mut e = engine(store, t0);
        e.settings.expand_when_done = false;
        let pill = e.update(Input::default(), t0).pill.unwrap();
        assert_eq!(pill.name.map(|n| (n.text, n.verb)), Some(("b".to_string(), "failed".to_string())));
        // The person opens the panel and closes it: seen, so the pill goes back to counting work.
        e.update(Input { actions: vec![Act::Toggle], ..Default::default() }, later(1));
        let closed = e.update(Input { actions: vec![Act::Toggle], ..Default::default() }, later(2));
        assert!(!closed.open);
        let pill = closed.pill.unwrap();
        assert_eq!((pill.name, pill.words.as_str()), (None, "1 working"));
        assert_eq!(e.store.sessions.iter().find(|s| s.key == "claude:b").unwrap().phase, Phase::Failed, "still failed, only seen");
    }

    #[test]
    fn a_card_whose_request_arrived_cut_says_why_it_cannot_be_answered() {
        let t0 = Instant::now();
        let note = |cut: u64| {
            let payload = json!({"session_id": "p", "tool_name": "ExitPlanMode", "tool_input": {"plan": "1. do it"}});
            let ctx = crate::proto::BridgeContext { cut, ..Default::default() };
            let mut store = Store::default();
            store.apply(&Envelope { v: 1, source: "claude".into(), event: "PermissionRequest".into(), payload, ctx, wait: true }, 7, &Settings::default(), t0);
            let mut e = engine(store, t0);
            e.force_open(true, t0);
            let snap = e.update(Input::default(), t0);
            snap.sessions[0].pending.as_ref().unwrap().cut_note
        };
        assert_eq!(note(0), "");
        assert_eq!(note(10), CUT_NOTE);
    }

    #[test]
    fn deciding_in_the_terminal_goes_there_only_when_the_request_was_handed_back() {
        let t0 = Instant::now();
        let mut store = Store::default();
        approval(&mut store, "s", 7, "ls", t0);
        let mut e = engine(store, t0);
        e.force_open(true, t0);
        let live = req(&e);
        // A press for a request that is no longer the one on the card does nothing at all.
        let stale = ReqId { conn: 99, ..live.clone() };
        let snap = e.update(Input { actions: vec![Act::PassThrough { req: stale }], ..Default::default() }, t0);
        assert!(snap.open, "a refused press must not close the panel");
        assert!(e.store.sessions[0].pending.is_some());
        // The real one hands the request back and closes the panel on the way to the terminal.
        let snap = e.update(Input { actions: vec![Act::PassThrough { req: live }], ..Default::default() }, t0);
        assert!(!snap.open);
        assert!(e.store.sessions[0].pending.is_none());
    }

    #[test]
    fn clicking_a_sample_marks_it_seen_and_goes_nowhere() {
        let t0 = Instant::now();
        let mut e = engine(demo_store_calm(t0), t0);
        let s = e.store.sessions.iter_mut().find(|s| s.sample).unwrap();
        s.unread = true;
        assert!(!s.ctx.env.is_empty(), "the sample must say where it runs for this check to mean anything");
        let ses = SesId::of(s);
        assert!(e.seen_and_place(&ses).is_none(), "a sample has nowhere to go");
        assert!(!e.store.find(&ses.to_ref()).unwrap().unread);
        // The same session as a real one does have a place.
        let s = e.store.sessions.iter_mut().find(|s| s.sample).unwrap();
        s.sample = false;
        s.unread = true;
        let real = SesId::of(s);
        assert!(e.seen_and_place(&real).is_some());
        assert!(!e.store.find(&real.to_ref()).unwrap().unread);
        // A name for a session that is not there goes nowhere either.
        assert!(e.seen_and_place(&ses).is_none());
    }

    #[test]
    fn finished_work_counts_as_seen_once_the_person_has_had_the_panel_open() {
        let t0 = Instant::now();
        let later = |s: u64| t0 + Duration::from_secs(s);
        let finish = |store: &mut Store, at: Instant| {
            let env = |event: &str| Envelope { v: 1, source: "claude".into(), event: event.into(), payload: json!({"session_id": "a", "prompt": "go"}), ctx: Default::default(), wait: false };
            store.apply(&env("UserPromptSubmit"), 0, &Settings::default(), at);
            store.apply(&env("Stop"), 0, &Settings::default(), at);
        };
        let mut store = Store::default();
        finish(&mut store, t0);
        let mut e = engine(store, t0);
        e.settings.expand_when_done = false;
        assert!(e.update(Input::default(), t0).sessions[0].wave.unread);
        // The person opens it: still marked while they look, seen once it is closed.
        let open = e.update(Input { actions: vec![Act::Toggle], ..Default::default() }, later(1));
        assert!(open.open && open.sessions[0].wave.unread);
        let closed = e.update(Input { actions: vec![Act::Toggle], ..Default::default() }, later(2));
        assert!(!closed.open && !closed.sessions[0].wave.unread);
        // A panel that opened by itself and closed again was seen by nobody.
        finish(&mut e.store, later(3));
        e.open = true;
        e.opened = Opened::Done;
        // With no pointer in it, it closes by itself.
        let closed = e.update(Input::default(), later(4));
        assert!(!closed.open && closed.sessions[0].wave.unread);
        let close = || Input { actions: vec![Act::Toggle], ..Default::default() };
        // Unless the pointer was in it.
        e.open = true;
        e.opened = Opened::Done;
        e.update(input(true), later(6));
        let closed = e.update(close(), later(7));
        assert!(!closed.open && !closed.sessions[0].wave.unread);
    }

    #[test]
    fn the_pill_names_the_only_session_or_the_one_that_wants_a_look() {
        let t0 = Instant::now();
        let cwd = |store: &mut Store, session: &str, folder: &str| {
            let payload = json!({"session_id": session, "cwd": folder, "prompt": "do the thing"});
            let env = Envelope { v: 1, source: "claude".into(), event: "UserPromptSubmit".into(), payload, ctx: Default::default(), wait: false };
            store.apply(&env, 0, &Settings::default(), t0);
        };
        // One session: its title, its mark and what it is doing.
        let mut store = Store::default();
        cwd(&mut store, "a", "/nowhere/shop");
        let mut e = engine(store, t0);
        let pill = e.update(Input::default(), t0).pill.unwrap();
        let name = pill.name.unwrap();
        assert_eq!((name.text.as_str(), name.verb.as_str(), pill.marks.len()), ("do the thing", "", 1));
        assert!(!pill.status.is_empty() && pill.words.is_empty());
        // Several, all working: nobody is named, the left counts them and each has a mark.
        cwd(&mut e.store, "b", "/nowhere/api");
        cwd(&mut e.store, "c", "/nowhere/docs");
        let snap = e.update(Input::default(), t0);
        let pill = snap.pill.unwrap();
        assert_eq!((pill.name, pill.words.as_str(), pill.marks.len(), pill.status.as_str()), (None, "3 working", 3, ""));
        assert_eq!(e.update(Input::default(), t0).pill.unwrap().words_color, TEXT, "as bright as a title, not greyed");
        let width = snap.pill_w;
        // One of them asks: it is named by its project, with why, and the pill is no wider.
        approval(&mut e.store, "b", 7, "ls", t0);
        let snap = e.update(Input::default(), t0);
        let name = snap.pill.unwrap().name.unwrap();
        assert_eq!((name.text.as_str(), name.verb.as_str(), name.verb_color), ("api", "asks", NEED));
        assert_eq!(snap.pill_w, width);
        // A second one wants a look: the left goes back to a count.
        approval(&mut e.store, "c", 8, "ls", t0);
        let pill = e.update(Input::default(), t0).pill.unwrap();
        assert_eq!((pill.name, pill.words.as_str()), (None, "2 need you"));
    }

    #[test]
    fn past_the_last_colour_sessions_share_the_one_given_longest_ago() {
        let mut held: Vec<(usize, u64)> = vec![];
        for turn in 1..=8 {
            held.push((next_tint(&held, 8), turn));
        }
        // Eight sessions, eight colours, in order.
        assert_eq!(held.iter().map(|h| h.0).collect::<Vec<_>>(), (0..8).collect::<Vec<_>>());
        // The ninth shares with the first, the tenth with the second.
        held.push((next_tint(&held, 8), 9));
        assert_eq!(held[8].0, 0);
        held.push((next_tint(&held, 8), 10));
        assert_eq!(held[9].0, 1);
        // A colour that came free is used before any is shared again.
        held.retain(|h| h.0 != 5);
        assert_eq!(next_tint(&held, 8), 5);
    }

    #[test]
    fn each_session_works_in_its_own_colour_and_keeps_it() {
        let t0 = Instant::now();
        let mut e = engine(demo_store(t0), t0);
        let snap = e.update(Input::default(), t0);
        let tints: Vec<Rgb> = snap.sessions.iter().map(|s| s.wave.tint).collect();
        assert!(tints.len() >= 2 && tints.len() <= TINTS.len());
        for (i, t) in tints.iter().enumerate() {
            assert!(TINTS.contains(t));
            assert!(!tints[..i].contains(t), "two sessions share a colour");
        }
        // Subagents share their session's colour.
        let with_subs = snap.sessions.iter().find(|s| s.subs.is_some()).unwrap();
        assert!(with_subs.subs.as_ref().unwrap().rows.iter().all(|r| r.wave.tint == with_subs.wave.tint));
        // A session keeps its colour when another one leaves the list.
        let kept: Vec<(SesId, Rgb)> = snap.sessions.iter().skip(1).map(|s| (s.id.clone(), s.wave.tint)).collect();
        let gone = snap.sessions[0].id.key.clone();
        e.store.sessions.retain(|s| s.key != gone);
        let snap = e.update(Input::default(), t0);
        for (id, tint) in kept {
            assert_eq!(snap.sessions.iter().find(|s| s.id == id).unwrap().wave.tint, tint);
        }
    }

    #[test]
    fn the_snapshot_describes_the_demo_sessions() {
        let t0 = Instant::now();
        let mut e = engine(demo_store(t0), t0);
        e.update(Input { screen: Some(Screen { notch_w: 180.0, bar_h: 32.0 }), ..Default::default() }, t0);
        let snap = e.update(Input::default(), t0);
        assert_eq!((snap.pill_w, snap.pill_h, snap.middle_w), (180.0 + 2.0 * PILL_SIDE, 32.0, 180.0));
        assert!(snap.pill.is_some() && snap.empty.is_none());
        let first = &snap.sessions[0];
        assert!(first.full && first.needs);
        assert_eq!(first.tags.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), vec!["Sample", "Claude", "iTerm"]);
        assert!(first.pending.as_ref().unwrap().heading.contains("wants to"));
        assert!(first.subs.as_ref().unwrap().rows.len() >= 2);
        // It goes over the wire as JSON.
        let text = serde_json::to_string(&snap).unwrap();
        assert!(text.contains("\"next_wake_ms\""));
        // Nothing running and nothing to connect: an empty panel says so, and the pill rests beside the notch.
        let mut e = engine(Store::default(), t0);
        let snap = e.update(Input { screen: Some(Screen { notch_w: 180.0, bar_h: 32.0 }), ..Default::default() }, t0);
        assert_eq!(snap.empty, Some(Empty { connect: false, found: vec![] }));
        assert_eq!(snap.pill_w, 180.0 + IDLE_SIDE * 2.0);
        assert!(!snap.has_content);
        assert_eq!(snap.next_wake_ms, None, "nothing to wait for");
    }

    #[test]
    fn actions_arrive_as_json() {
        let text = r#"{"pointer_in":true,"on_screen":[{"req":{"key":"claude:s","sample":false,"conn":3},"x":1,"y":2,"readable":true}],
            "actions":[{"t":"allow","req":{"key":"claude:s","sample":false,"conn":3}},{"t":"hotkey","id":"toggle"},{"t":"toggle"},
            {"t":"allow_always","req":{"key":"k","sample":true,"conn":1},"ticks":[true,false]},{"t":"set_settings","settings":{"volume":0.3}}]}"#;
        let input: Input = serde_json::from_str(text).unwrap();
        assert_eq!(input.actions.len(), 5);
        assert!(matches!(&input.actions[4], Act::SetSettings { settings } if settings.volume == 0.3 && settings.hover_delay == 0.15));
    }

    #[test]
    fn hide_when_idle_hides_the_pill_after_half_a_minute() {
        let t0 = Instant::now();
        let mut e = engine(Store::default(), t0);
        e.settings.hide_when_idle = true;
        let snap = e.update(Input::default(), t0);
        assert!(!snap.hidden);
        assert!(snap.next_wake_ms.unwrap() <= 30_000);
        assert!(e.update(Input::default(), t0 + Duration::from_secs(31)).hidden);
    }

    // ------------------------------------------------------------------
    // The looping `working` sound (Settings ST3.8, ST4.7)
    // ------------------------------------------------------------------

    fn loop_home(tag: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("code-alert-loop-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    /// A live engine whose only sound is `working`, an own one.
    fn loop_engine(tag: &str, tweak: impl FnOnce(&mut Settings), now: Instant) -> Engine {
        let mut settings = Settings { onboarded: true, ..Default::default() };
        for v in settings.sounds.values_mut() {
            *v = "Off".into();
        }
        settings.sounds.insert("working".into(), "Wave".into());
        settings.volume = 0.5;
        tweak(&mut settings);
        let mut e = Engine::with(true, loop_home(tag), settings, Store::default(), None, now);
        e.last_hook_check = Some(now);
        e
    }

    fn agent_event(e: &mut Engine, session: &str, event: &str, now: Instant) {
        let payload = json!({"session_id": session, "cwd": format!("/nowhere/{session}"), "prompt": "go"});
        let env = Envelope { v: 1, source: "claude".into(), event: event.into(), payload, ctx: Default::default(), wait: false };
        e.store.apply(&env, 0, &Settings::default(), now);
    }

    fn wave_file() -> String {
        crate::sound::sound_file("Wave", std::path::Path::new("/nonexistent")).unwrap().display().to_string()
    }

    fn the_loop(snap: &Snapshot) -> Option<(String, f32)> {
        snap.loop_sound.as_ref().map(|l| (l.path.clone(), l.volume))
    }

    fn wave_count(snap: &Snapshot) -> usize {
        let wave = wave_file();
        snap.sounds.iter().filter(|s| s.path == wave).count()
    }

    #[test]
    fn loop_sound_follows_a_session_that_starts_and_finishes_work() {
        let t0 = Instant::now();
        let mut e = loop_engine("follows", |_| {}, t0);
        assert_eq!(the_loop(&e.update(Input::default(), t0)), None);
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        assert_eq!(the_loop(&e.update(Input::default(), t0)), Some((wave_file(), 0.5)));
        agent_event(&mut e, "a", "Stop", t0);
        assert_eq!(the_loop(&e.update(Input::default(), t0)), None);
    }

    #[test]
    fn loop_sound_reaches_the_front_end_as_loop_and_is_left_out_when_none() {
        let t0 = Instant::now();
        let mut e = loop_engine("json", |_| {}, t0);
        let quiet = serde_json::to_value(e.update(Input::default(), t0)).unwrap();
        assert!(quiet.get("loop").is_none());
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        let busy = serde_json::to_value(e.update(Input::default(), t0)).unwrap();
        assert_eq!(busy["loop"]["path"], json!(wave_file()));
    }

    #[test]
    fn loop_sound_follows_a_newly_chosen_sound() {
        let t0 = Instant::now();
        let mut e = loop_engine("rechosen", |_| {}, t0);
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        assert_eq!(the_loop(&e.update(Input::default(), t0)).map(|l| l.0), Some(wave_file()));
        let dir = paths::sounds_dir(&e.home);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("barrel.wav"), b"RIFF").unwrap();
        e.settings.sounds.insert("working".into(), "barrel.wav".into());
        assert_eq!(the_loop(&e.update(Input::default(), t0)).map(|l| l.0), Some(dir.join("barrel.wav").display().to_string()));
        std::fs::remove_file(dir.join("barrel.wav")).unwrap();
        assert_eq!(the_loop(&e.update(Input::default(), t0)), None, "a chosen file that is gone plays nothing");
    }

    #[test]
    fn loop_sound_stops_while_a_request_waits_and_returns_when_it_is_answered() {
        let t0 = Instant::now();
        let mut e = loop_engine("request", |_| {}, t0);
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        approval(&mut e.store, "b", 1, "ls", t0);
        let snap = e.update(Input::default(), t0);
        assert_eq!(the_loop(&snap), None);
        e.force_open(true, t0);
        let ask = snap.sessions.iter().find_map(|c| c.pending.as_ref()).expect("b asks").req.clone();
        let seen = vec![Seen { req: ask.clone(), x: 10.0, y: 80.0, readable: true }];
        e.update(Input { on_screen: seen.clone(), ..Default::default() }, t0);
        let t1 = t0 + Duration::from_millis(1200);
        let snap = e.update(Input { on_screen: seen, actions: vec![Act::Allow { req: ask }], ..Default::default() }, t1);
        assert!(snap.sessions.iter().all(|c| c.pending.is_none()), "answered");
        assert_eq!(the_loop(&snap), Some((wave_file(), 0.5)));
    }

    #[test]
    fn loop_sound_is_silent_for_a_stalled_session() {
        let t0 = Instant::now();
        let mut e = loop_engine("stalled", |s| s.stall_minutes = 1, t0);
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        assert!(the_loop(&e.update(Input::default(), t0)).is_some());
        assert_eq!(the_loop(&e.update(Input::default(), t0 + Duration::from_secs(120))), None);
    }

    #[test]
    fn loop_sound_is_silent_with_sounds_off_in_quiet_hours_with_working_off_or_not_live() {
        let t0 = Instant::now();
        let quiet = |s: &mut Settings| {
            let m = crate::sound::minute_of_day();
            s.quiet_hours = true;
            s.quiet_from = (m + 1440 - 1) % 1440;
            s.quiet_until = (m + 3) % 1440;
        };
        let cases: Vec<(&str, Box<dyn FnOnce(&mut Settings)>, bool)> = vec![
            ("off", Box::new(|s| s.sounds_on = false), true),
            ("quiet", Box::new(quiet), true),
            ("none", Box::new(|s| { s.sounds.insert("working".into(), "Off".into()); }), true),
            ("dead", Box::new(|_| {}), false),
        ];
        for (tag, tweak, live) in cases {
            let mut e = loop_engine(&format!("silent-{tag}"), tweak, t0);
            e.live = live;
            agent_event(&mut e, "a", "UserPromptSubmit", t0);
            assert_eq!(the_loop(&e.update(Input::default(), t0)), None, "{tag}");
        }
    }

    #[test]
    fn loop_sound_is_silent_for_the_setup_tours_working_session() {
        let t0 = Instant::now();
        let mut e = loop_engine("tour", |_| {}, t0);
        e.store.sessions.push(crate::model::tour_session(t0));
        assert!(e.store.sessions[0].phase.working());
        assert_eq!(the_loop(&e.update(Input::default(), t0)), None);
    }

    #[test]
    fn loop_sound_with_working_loop_off_plays_once_each_time_work_turns_on() {
        let t0 = Instant::now();
        let mut e = loop_engine("oneshot", |s| s.working_loop = false, t0);
        assert_eq!(wave_count(&e.update(Input::default(), t0)), 0);
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        let snap = e.update(Input::default(), t0);
        assert_eq!((wave_count(&snap), the_loop(&snap)), (1, None));
        // Past the 900 ms repeat guard, so only the engine's own edge detection can keep this silent.
        std::thread::sleep(Duration::from_millis(950));
        let snap = e.update(Input::default(), t0 + Duration::from_secs(1));
        assert_eq!((wave_count(&snap), the_loop(&snap)), (0, None), "not again while work stays on");
        agent_event(&mut e, "a", "Stop", t0);
        assert_eq!(wave_count(&e.update(Input::default(), t0 + Duration::from_secs(2))), 0);
        // The same moment twice inside 900 ms is one sound, judged by the clock.
        std::thread::sleep(Duration::from_millis(950));
        agent_event(&mut e, "a", "UserPromptSubmit", t0);
        let snap = e.update(Input::default(), t0 + Duration::from_secs(3));
        assert_eq!((wave_count(&snap), the_loop(&snap)), (1, None));
    }

    #[test]
    fn loop_sound_default_settings_hold_every_moment_and_working_is_off() {
        let s = Settings::default();
        for (moment, ..) in SOUND_MOMENTS {
            assert!(s.sounds.contains_key(*moment), "{moment}");
        }
        assert_eq!(s.sounds["working"], "Off");
        assert_eq!(SOUND_MOMENTS.last().map(|m| m.0), Some("working"));
        assert!(s.working_loop);
    }

    #[test]
    fn loop_sound_a_file_without_working_loop_reads_it_as_on() {
        let home = loop_home("old-file");
        let path = paths::settings_path(&home);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"onboarded": true, "volume": 0.3}"#).unwrap();
        let s = Settings::load(&path);
        assert!(s.working_loop);
        assert_eq!(s.volume, 0.3);
    }

    #[test]
    fn loop_sound_the_agents_view_lists_the_persons_own_sounds() {
        let t0 = Instant::now();
        let e = loop_engine("custom", |_| {}, t0);
        assert!(e.agents_view().custom_sounds.is_empty());
        let dir = paths::sounds_dir(&e.home);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.wav"), b"x").unwrap();
        assert_eq!(e.agents_view().custom_sounds, vec!["mine.wav".to_string()]);
    }

    #[test]
    fn loop_sound_a_demo_engine_leaves_the_sounds_folder_unread() {
        let t0 = Instant::now();
        let mut e = loop_engine("demo-custom", |_| {}, t0);
        let dir = paths::sounds_dir(&e.home);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.wav"), b"x").unwrap();
        e.live = false;
        assert!(e.agents_view().custom_sounds.is_empty());
    }
}

/// A number of seconds from the settings as a length of time. The file is the person's to edit,
/// and a number too large, or not a number at all, must not stop the app.
fn seconds(value: f32) -> Duration {
    Duration::from_secs_f32(if value.is_finite() { value.clamp(0.0, 3600.0) } else { 0.0 })
}

#[cfg(test)]
mod seconds_tests {
    use super::seconds;
    use std::time::Duration;

    #[test]
    fn a_setting_no_clock_can_hold_is_brought_into_range() {
        assert_eq!(seconds(1e30), Duration::from_secs(3600));
        assert_eq!(seconds(f32::INFINITY), Duration::ZERO);
        assert_eq!(seconds(f32::NAN), Duration::ZERO);
        assert_eq!(seconds(-4.0), Duration::ZERO);
        assert_eq!(seconds(6.0), Duration::from_secs(6));
    }
}

#[cfg(test)]
mod setup_tests {
    use super::*;
    use crate::proto::Envelope;
    use serde_json::json;
    use std::path::Path;

    /// A home folder of its own, with the given agents' folders in it so they count as found.
    fn home_with(tag: &str, agents: &[&str]) -> PathBuf {
        let home = std::env::temp_dir().join(format!("code-alert-setup-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        for id in agents {
            std::fs::create_dir_all(home.join(agents::find(id).unwrap().detect_dir)).unwrap();
        }
        home
    }

    /// A live engine as `start` makes it over `home`, started by a person (`greet`) or not.
    fn live(home: &Path, greet: bool, now: Instant) -> Engine {
        let settings = Settings::load(&paths::settings_path(home));
        let mut e = Engine::with(true, home.to_path_buf(), settings, Store::default(), None, now);
        e.refresh_statuses(now);
        if greet {
            e.greet(now);
        }
        e
    }

    fn act(e: &mut Engine, a: Act, now: Instant) -> Snapshot {
        e.update(Input { actions: vec![a], ..Default::default() }, now)
    }

    fn step(snap: &Snapshot) -> Option<&'static str> {
        snap.setup.as_ref().map(|s| s.step)
    }

    fn saved(home: &Path) -> Settings {
        Settings::load(&paths::settings_path(home))
    }

    fn with_onboarded(home: &Path) {
        Settings { onboarded: true, ..Default::default() }.save(&paths::settings_path(home));
    }

    fn real_session(store: &mut Store, session: &str, now: Instant) {
        let payload = json!({"session_id": session});
        let env = Envelope { v: 1, source: "claude".into(), event: "SessionStart".into(), payload, ctx: Default::default(), wait: false };
        store.apply(&env, 0, &Settings::default(), now);
    }

    #[test]
    fn a_first_launch_by_a_person_starts_setup_at_welcome_whether_or_not_agents_are_found() {
        let now = Instant::now();
        for (tag, found) in [("none", vec![]), ("two", vec!["claude", "codex"])] {
            let home = home_with(&format!("first-{tag}"), &found);
            let mut e = live(&home, true, now);
            let snap = e.update(Input::default(), now);
            let setup = snap.setup.expect("setup runs");
            assert_eq!((setup.step, setup.number, setup.count, setup.aside), ("welcome", 1, 5, false), "{tag}");
            assert!(snap.open, "the panel opens on it");
            assert!(!snap.settings.onboarded);
        }
    }

    #[test]
    fn setup_never_runs_in_a_recording_a_picture_or_for_someone_already_set_up() {
        let now = Instant::now();
        let home = home_with("recording", &["claude"]);
        let mut e = live(&home, false, now);
        assert!(e.update(Input::default(), now).setup.is_none(), "a live engine nobody greeted");
        let mut demo = Engine::with(false, home.clone(), Settings::default(), Store::default(), None, now);
        demo.greet(now);
        assert!(demo.update(Input::default(), now).setup.is_none(), "a picture");
        let home = home_with("set-up", &["claude"]);
        with_onboarded(&home);
        let mut e = live(&home, true, now);
        assert!(e.update(Input::default(), now).setup.is_none(), "onboarded");
    }

    #[test]
    fn next_moves_through_the_five_steps_and_finishing_sets_onboarded_and_saves() {
        let now = Instant::now();
        let home = home_with("next", &[]);
        let mut e = live(&home, true, now);
        let mut seen = vec![step(&e.update(Input::default(), now)).unwrap()];
        for _ in 0..4 {
            let snap = act(&mut e, Act::SetupNext, now);
            let s = snap.setup.as_ref().unwrap();
            assert_eq!(s.number, seen.len() + 1);
            seen.push(s.step);
            assert!(!saved(&home).onboarded, "nothing saved while moving");
        }
        assert_eq!(seen, SETUP_STEPS.to_vec());
        let snap = act(&mut e, Act::SetupNext, now);
        assert!(snap.setup.is_none() && snap.settings.onboarded);
        assert!(saved(&home).onboarded, "saved");
        // Over, a launch no longer starts it.
        let mut again = live(&home, true, now);
        assert!(again.update(Input::default(), now).setup.is_none());
    }

    #[test]
    fn back_returns_one_step_and_does_nothing_on_welcome() {
        let now = Instant::now();
        let home = home_with("back", &[]);
        let mut e = live(&home, true, now);
        assert_eq!(step(&act(&mut e, Act::SetupBack, now)), Some("welcome"));
        act(&mut e, Act::SetupNext, now);
        assert_eq!(step(&act(&mut e, Act::SetupBack, now)), Some("welcome"));
        for _ in 0..4 {
            act(&mut e, Act::SetupNext, now);
        }
        assert_eq!(step(&act(&mut e, Act::SetupBack, now)), Some("behaviour"));
        assert!(!e.settings.onboarded);
    }

    #[test]
    fn skip_ends_setup_from_any_step() {
        let now = Instant::now();
        for (at, name) in SETUP_STEPS.iter().enumerate() {
            let home = home_with(&format!("skip-{at}"), &[]);
            let mut e = live(&home, true, now);
            for _ in 0..at {
                act(&mut e, Act::SetupNext, now);
            }
            assert_eq!(step(&e.update(Input::default(), now)), Some(*name));
            let snap = act(&mut e, Act::SetupSkip, now);
            assert!(snap.setup.is_none() && snap.settings.onboarded, "skipped from {name}");
            assert!(saved(&home).onboarded);
        }
    }

    #[test]
    fn moving_is_ignored_when_setup_is_not_running() {
        let now = Instant::now();
        let home = home_with("idle", &[]);
        with_onboarded(&home);
        for greet in [true, false] {
            let mut e = live(&home, greet, now);
            for a in [Act::SetupNext, Act::SetupBack, Act::SetupSkip] {
                let snap = act(&mut e, a, now);
                assert!(snap.setup.is_none());
            }
        }
        // Not yet onboarded but not greeted: still nothing, and nothing is set.
        let home = home_with("idle-new", &[]);
        let mut e = live(&home, false, now);
        for a in [Act::SetupNext, Act::SetupBack, Act::SetupSkip] {
            let snap = act(&mut e, a, now);
            assert!(snap.setup.is_none() && !snap.settings.onboarded);
        }
        assert!(!saved(&home).onboarded);
    }

    #[test]
    fn setup_again_starts_at_welcome_opens_the_panel_and_leaves_onboarded() {
        let now = Instant::now();
        let home = home_with("again", &[]);
        with_onboarded(&home);
        let mut e = live(&home, true, now);
        act(&mut e, Act::Toggle, now);
        assert!(!e.open);
        let snap = act(&mut e, Act::SetupAgain, now);
        assert_eq!(step(&snap), Some("welcome"));
        assert!(snap.open && snap.settings.onboarded);
        act(&mut e, Act::SetupNext, now);
        act(&mut e, Act::SetupNext, now);
        // Asked for again partway: back to the start.
        assert_eq!(step(&act(&mut e, Act::SetupAgain, now)), Some("welcome"));
        for _ in 0..5 {
            act(&mut e, Act::SetupNext, now);
        }
        assert!(e.setup.is_none() && e.settings.onboarded && saved(&home).onboarded);
    }

    #[test]
    fn setup_again_does_nothing_where_setup_cannot_run() {
        let now = Instant::now();
        let mut demo = Engine::with(false, PathBuf::from("/nonexistent-code-alert-home"), Settings::default(), Store::default(), None, now);
        let snap = act(&mut demo, Act::SetupAgain, now);
        assert!(snap.setup.is_none() && !snap.open);
        let home = home_with("again-recording", &[]);
        let mut e = live(&home, false, now);
        let snap = act(&mut e, Act::SetupAgain, now);
        assert!(snap.setup.is_none() && !snap.open);
    }

    #[test]
    fn connecting_during_setup_does_not_end_it_and_afterwards_sets_onboarded_as_before() {
        let now = Instant::now();
        let home = home_with("connect", &["claude", "codex"]);
        let mut e = live(&home, true, now);
        act(&mut e, Act::SetupNext, now);
        let snap = act(&mut e, Act::Connect { id: "claude".into() }, now);
        assert_eq!(step(&snap), Some("connect"));
        assert!(!snap.settings.onboarded && !saved(&home).onboarded);
        assert!(snap.settings.managed_agents.contains("claude"), "the connect itself happened");
        let snap = act(&mut e, Act::ConnectAll, now);
        assert_eq!(step(&snap), Some("connect"));
        assert!(!snap.settings.onboarded && !saved(&home).onboarded);
        assert!(snap.settings.managed_agents.contains("codex"));

        // Setup not running: a connect from Settings sets onboarded, as it always has.
        for a in [Act::Connect { id: "claude".into() }, Act::ConnectAll] {
            let home = home_with("connect-later", &["claude"]);
            let mut e = live(&home, false, now);
            let snap = act(&mut e, a, now);
            assert!(snap.settings.onboarded && saved(&home).onboarded);
        }
    }

    #[test]
    fn while_setup_runs_there_is_something_to_open_for_and_the_pill_says_set_up() {
        let now = Instant::now();
        let home = home_with("pill", &[]);
        let mut e = live(&home, true, now);
        e.screen = Screen { notch_w: 180.0, bar_h: 32.0 };
        e.open = false;
        e.settings.hide_when_idle = true;
        let later = now + IDLE_HIDE + Duration::from_secs(5);
        let snap = e.snapshot(later);
        assert!(snap.has_content && !snap.hidden);
        assert_eq!(snap.pill_w, 180.0 + PILL_SIDE * 2.0, "full width");
        let pill = snap.pill.expect("a pill");
        assert_eq!((pill.words.as_str(), pill.status.as_str(), pill.logo), ("Code Alert", "Set up", false));
        assert!(pill.name.is_none() && pill.marks.is_empty());
        assert!(snap.empty.is_none() || !snap.empty.unwrap().connect);
        // With a session listed the pill is the session's.
        real_session(&mut e.store, "s", later);
        let pill = e.snapshot(later).pill.unwrap();
        assert!(pill.name.is_some() && pill.status != "Set up");
    }

    #[test]
    fn with_setup_over_and_nothing_running_the_panel_is_empty_and_the_pill_rests() {
        let now = Instant::now();
        let home = home_with("rest", &["claude"]);
        let mut e = live(&home, true, now);
        act(&mut e, Act::SetupSkip, now);
        let snap = e.update(Input::default(), now);
        assert_eq!(snap.empty, Some(Empty { connect: false, found: vec![agents::find("claude").unwrap().name.to_string()] }));
        assert!(!snap.has_content);
        let pill = snap.pill.unwrap();
        assert!(pill.logo && pill.marks.len() == 1);
    }

    #[test]
    fn the_old_offer_actions_are_no_longer_accepted() {
        for t in ["set_up_agents", "skip_set_up"] {
            assert!(serde_json::from_value::<Act>(json!({ "t": t })).is_err(), "{t}");
        }
        for t in ["setup_next", "setup_back", "setup_skip", "setup_again"] {
            assert!(serde_json::from_value::<Act>(json!({ "t": t })).is_ok(), "{t}");
        }
    }

    #[test]
    fn after_a_quit_setup_starts_at_welcome_again() {
        let now = Instant::now();
        let home = home_with("quit", &[]);
        let mut e = live(&home, true, now);
        act(&mut e, Act::SetupNext, now);
        act(&mut e, Act::SetupNext, now);
        assert!(act(&mut e, Act::Quit, now).quit);
        drop(e);
        let mut e = live(&home, true, now);
        assert_eq!(step(&e.update(Input::default(), now)), Some("welcome"));
    }

    #[test]
    fn a_real_request_waiting_puts_setup_aside_without_changing_its_step() {
        let now = Instant::now();
        let home = home_with("aside", &[]);
        let mut e = live(&home, true, now);
        act(&mut e, Act::SetupNext, now);
        let payload = json!({"session_id": "s", "tool_name": "Bash", "tool_input": {"command": "ls"}});
        let env = Envelope { v: 1, source: "claude".into(), event: "PermissionRequest".into(), payload, ctx: Default::default(), wait: true };
        e.store.apply(&env, 1, &Settings::default(), now);
        let setup = e.snapshot(now).setup.unwrap();
        assert_eq!((setup.step, setup.aside), ("connect", true));
    }

    fn go_to(e: &mut Engine, name: &str, now: Instant) -> Snapshot {
        let mut snap = e.update(Input::default(), now);
        for _ in 0..SETUP_STEPS.len() {
            if step(&snap) == Some(name) {
                break;
            }
            snap = act(e, Act::SetupNext, now);
        }
        assert_eq!(step(&snap), Some(name));
        snap
    }

    fn broken_claude(home: &Path) {
        std::fs::write(home.join(agents::find("claude").unwrap().target), "{ not json").unwrap();
    }

    const CONNECTED: &str = "Connected. Restart sessions that are already running so they pick it up.";

    #[test]
    fn connect_lists_every_agent_found_in_settings_order_and_shows_the_note_after_a_connect() {
        let now = Instant::now();
        // Found in the reverse of Settings order on purpose: the list follows AGENTS.
        let home = home_with("conn-list", &["codex", "claude"]);
        let mut e = live(&home, true, now);
        let snap = go_to(&mut e, "connect", now);
        let setup = snap.setup.unwrap();
        let rows = setup.agents.expect("connect carries the agents");
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["claude", "codex"]);
        assert!(rows.iter().all(|r| r.status == "missing" && r.note.is_none()));
        assert!(setup.supported.is_none(), "agents were found");

        let snap = act(&mut e, Act::Connect { id: "claude".into() }, now);
        let rows = snap.setup.unwrap().agents.unwrap();
        assert_eq!((rows[0].status, rows[0].note.as_deref()), ("installed", Some(CONNECTED)));
        assert_eq!((rows[1].status, rows[1].note.as_deref()), ("missing", None));

        // Connecting what is connected changes nothing, and still says so.
        let snap = act(&mut e, Act::Connect { id: "claude".into() }, now);
        let rows = snap.setup.unwrap().agents.unwrap();
        assert_eq!((rows[0].status, rows[0].note.as_deref()), ("installed", Some("Already connected.")));

        let snap = act(&mut e, Act::ConnectAll, now);
        let rows = snap.setup.unwrap().agents.unwrap();
        assert!(rows.iter().all(|r| r.status == "installed" && r.note.is_some()));
    }

    #[test]
    fn a_connect_that_fails_leaves_the_row_broken_with_its_note() {
        let now = Instant::now();
        let home = home_with("conn-broken", &["claude", "codex"]);
        broken_claude(&home);
        let mut e = live(&home, true, now);
        go_to(&mut e, "connect", now);
        let snap = act(&mut e, Act::Connect { id: "claude".into() }, now);
        let rows = snap.setup.unwrap().agents.unwrap();
        assert_eq!(rows[0].status, "broken");
        assert!(rows[0].note.as_ref().is_some_and(|n| !n.is_empty()));
        assert_ne!(rows[1].status, "broken");
    }

    #[test]
    fn with_no_agent_found_connect_is_empty_and_names_every_agent_and_next_still_works() {
        let now = Instant::now();
        let home = home_with("conn-none", &[]);
        let mut e = live(&home, true, now);
        let snap = go_to(&mut e, "connect", now);
        let setup = snap.setup.unwrap();
        assert_eq!(setup.agents, Some(vec![]));
        let all: Vec<String> = AGENTS.iter().map(|a| a.name.to_string()).collect();
        assert_eq!(setup.supported, Some(all));
        assert_eq!(step(&act(&mut e, Act::SetupNext, now)), Some("sounds"));
    }

    #[test]
    fn only_the_connect_step_carries_the_agents() {
        let now = Instant::now();
        let home = home_with("conn-only", &["claude"]);
        let mut e = live(&home, true, now);
        for name in SETUP_STEPS {
            let setup = go_to(&mut e, name, now).setup.unwrap();
            assert_eq!(setup.agents.is_some(), name == "connect", "{name}");
            assert_eq!(setup.moments.is_some(), name == "sounds", "{name}");
            assert_eq!(setup.sounds_on.is_some() && setup.volume.is_some(), name == "sounds", "{name}");
            assert_eq!(setup.expand_for_attention.is_some() && setup.expand_when_done.is_some(), name == "behaviour", "{name}");
        }
    }

    #[test]
    fn sounds_lists_the_four_moments_with_their_sound_and_meaning() {
        let now = Instant::now();
        let home = home_with("sounds", &[]);
        let mut e = live(&home, true, now);
        let setup = go_to(&mut e, "sounds", now).setup.unwrap();
        let moments = setup.moments.unwrap();
        let got: Vec<(&str, &str, &str, Option<&str>)> =
            moments.iter().map(|m| (m.moment, m.label, m.sound.as_str(), m.meaning)).collect();
        assert_eq!(
            got,
            [
                ("needs_you", "Needs you", "Knock knock", Some("Two knocks that go up and stay up: something is waiting for you.")),
                ("finished", "Finished", "Done", Some("A light touch that settles down: the turn is finished.")),
                ("finished_long", "Long task finished", "Big finish", Some("Three chords that come home: a long task is finished.")),
                ("error", "Error", "Alarm chord", Some("A rough chord that does not resolve: something broke.")),
            ]
        );
        assert_eq!((setup.sounds_on, setup.volume), (Some(true), Some(Settings::default().volume)));
    }

    #[test]
    fn every_own_sound_has_its_sentence_and_the_sounds_that_are_not_the_apps_have_none() {
        let sentences: Vec<(&str, &str)> = OWN_SOUNDS.iter().map(|(n, _, _, m)| (*n, *m)).collect();
        assert_eq!(
            sentences,
            [
                ("Done", "A light touch that settles down: the turn is finished."),
                ("Big finish", "Three chords that come home: a long task is finished."),
                ("Knock knock", "Two knocks that go up and stay up: something is waiting for you."),
                ("Alarm chord", "A rough chord that does not resolve: something broke."),
                ("Wave", "A swell into an open chord: the agent is tidying its memory."),
                ("Hello", "Three light steps up: Code Alert has started."),
            ]
        );
        let now = Instant::now();
        let home = home_with("sounds-other", &[]);
        let mut e = live(&home, true, now);
        let mut s = e.update(Input::default(), now).settings;
        s.sounds.insert("needs_you".into(), "Glass".into());
        s.sounds.insert("finished".into(), "Off".into());
        s.sounds.insert("error".into(), "Wave".into());
        act(&mut e, Act::SetSettings { settings: Box::new(s) }, now);
        let moments = go_to(&mut e, "sounds", now).setup.unwrap().moments.unwrap();
        let got: Vec<(&str, Option<&str>)> = moments.iter().map(|m| (m.sound.as_str(), m.meaning)).collect();
        assert_eq!(got[0], ("Glass", None));
        assert_eq!(got[1], ("Off", None));
        assert_eq!(got[2], ("Big finish", Some("Three chords that come home: a long task is finished.")));
        assert_eq!(got[3], ("Wave", Some("A swell into an open chord: the agent is tidying its memory.")));
    }

    #[test]
    fn the_switches_and_volume_change_through_set_settings_and_a_try_plays_with_sounds_off() {
        let now = Instant::now();
        let home = home_with("switches", &[]);
        let mut e = live(&home, true, now);
        go_to(&mut e, "sounds", now);
        let mut s = e.update(Input::default(), now).settings;
        s.sounds_on = false;
        s.volume = 0.25;
        let setup = act(&mut e, Act::SetSettings { settings: Box::new(s) }, now).setup.unwrap();
        assert_eq!((setup.sounds_on, setup.volume), (Some(false), Some(0.25)));
        assert_eq!(step(&e.update(Input::default(), now)), Some("sounds"));
        let snap = act(&mut e, Act::TestSound { name: "Done".into() }, now);
        assert_eq!(snap.sounds.len(), 1, "a try plays with sounds switched off");
        assert!(snap.sounds[0].path.ends_with("done.wav") && snap.sounds[0].volume == 0.25);

        go_to(&mut e, "behaviour", now);
        // Each switch alone, so that the two cannot be swapped unnoticed.
        let (a, d) = (e.settings.expand_for_attention, e.settings.expand_when_done);
        change(&mut e, now, |s| s.expand_for_attention = !a);
        let setup = e.update(Input::default(), now).setup.unwrap();
        assert_eq!((setup.expand_for_attention, setup.expand_when_done), (Some(!a), Some(d)));
        assert!(saved(&home).expand_for_attention == !a && saved(&home).expand_when_done == d);
        change(&mut e, now, |s| s.expand_for_attention = a);
        change(&mut e, now, |s| s.expand_when_done = !d);
        let setup = e.update(Input::default(), now).setup.unwrap();
        assert_eq!((setup.expand_for_attention, setup.expand_when_done), (Some(a), Some(!d)));
        assert!(saved(&home).expand_for_attention == a && saved(&home).expand_when_done == !d);
    }

    // ------------------------------------------------------------------
    // The tour (PN14.7, PN14.8)
    // ------------------------------------------------------------------

    const WORKING: &str = "This is an agent at work. Its wave moves while it works.";
    const ASKS: &str = "Amber means it needs you. Answer here, without leaving your work.";
    const DONE_CAPTION: &str = "Finished work is marked until you have seen it.";
    const END: &str = "A click on a session takes you to its terminal. Start an agent and it will appear here.";

    fn tour_id() -> SesId {
        SesId { key: crate::model::TOUR_KEY.into(), sample: true }
    }

    /// A first launch moved on to the tour, with the panel open.
    fn at_tour(tag: &str, now: Instant) -> (PathBuf, Engine) {
        let home = home_with(tag, &[]);
        let mut e = live(&home, true, now);
        go_to(&mut e, "tour", now);
        (home, e)
    }

    fn look(e: &mut Engine, now: Instant, pointer_in: bool) -> Snapshot {
        e.update(Input { pointer_in, ..Default::default() }, now)
    }

    /// `secs` seconds pass, the front end asking each second, with the pointer in the panel or not.
    /// Gives back the last snapshot and every sound asked for on the way.
    fn wait(e: &mut Engine, now: &mut Instant, secs: u64, pointer_in: bool) -> (Snapshot, Vec<PlaySound>) {
        let mut heard = vec![];
        let mut snap = look(e, *now, pointer_in);
        heard.append(&mut snap.sounds);
        for _ in 0..secs {
            *now += Duration::from_secs(1);
            snap = look(e, *now, pointer_in);
            heard.append(&mut snap.sounds);
        }
        (snap, heard)
    }

    fn part(snap: &Snapshot) -> (Option<&'static str>, Option<&'static str>) {
        snap.setup.as_ref().map(|s| (s.part, s.caption)).unwrap_or((None, None))
    }

    fn tour_card(snap: &Snapshot) -> Option<&Card> {
        snap.sessions.iter().find(|c| c.id == tour_id())
    }

    fn tour_phase(e: &Engine) -> Option<Phase> {
        e.store.find(&tour_id().to_ref()).map(|s| s.phase)
    }

    /// How many of `sounds` are the one set for `moment`.
    fn heard(e: &Engine, sounds: &[PlaySound], moment: &str) -> usize {
        let file = sound_file(&e.settings.sounds[moment], &paths::sounds_dir(&e.home)).unwrap().display().to_string();
        sounds.iter().filter(|s| s.path == file).count()
    }

    fn real_ask(e: &mut Engine, session: &str, conn: u64, now: Instant) -> ReqId {
        let payload = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "ls"}});
        let env = Envelope { v: 1, source: "claude".into(), event: "PermissionRequest".into(), payload, ctx: Default::default(), wait: true };
        e.store.apply(&env, conn, &Settings::default(), now);
        ReqId { key: format!("claude:{session}"), sample: false, conn }
    }

    fn change(e: &mut Engine, now: Instant, f: impl FnOnce(&mut Settings)) {
        let mut s = e.settings.clone();
        f(&mut s);
        act(e, Act::SetSettings { settings: Box::new(s) }, now);
    }

    #[test]
    fn entering_the_tour_adds_one_sample_task_removes_other_samples_and_starts_working() {
        let now = Instant::now();
        let home = home_with("tour-enter", &[]);
        let mut e = live(&home, true, now);
        real_session(&mut e.store, "mine", now);
        act(&mut e, Act::ShowSamples, now);
        assert!(e.store.sessions.iter().filter(|s| s.sample).count() > 1);
        let snap = go_to(&mut e, "tour", now);
        let samples: Vec<&Card> = snap.sessions.iter().filter(|c| c.id.sample).collect();
        assert_eq!(samples.len(), 1);
        assert_eq!((samples[0].id.clone(), samples[0].name.as_str()), (tour_id(), "Sample task"));
        assert!(samples[0].tags.iter().any(|t| t.text == "Sample"));
        assert!(snap.sessions.iter().any(|c| !c.id.sample), "a real session stays");
        assert_eq!(part(&snap), (Some("working"), Some(WORKING)));
        assert_eq!(tour_phase(&e), Some(Phase::Thinking));
        // Only the tour carries a part.
        assert_eq!(part(&act(&mut e, Act::SetupBack, now)), (None, None));
    }

    #[test]
    fn with_the_panel_open_the_tour_goes_through_its_parts_with_captions_and_sounds() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-parts", now);
        let (snap, sounds) = wait(&mut e, &mut now, 3, true);
        assert_eq!(part(&snap).0, Some("working"));
        assert!(sounds.is_empty());
        let (snap, sounds) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap), (Some("asks"), Some(ASKS)));
        assert_eq!(heard(&e, &sounds, "needs_you"), 1);
        let card = tour_card(&snap).unwrap();
        let pending = card.pending.as_ref().expect("a request on its card");
        assert_eq!(pending.ask, "approval");
        assert!(pending.detail.contains("npm test"));
        assert!(card.needs);
        // Nobody answers: 20 seconds of open time later the engine takes it off the card itself.
        let (snap, sounds) = wait(&mut e, &mut now, 19, true);
        assert_eq!(part(&snap).0, Some("asks"));
        assert!(sounds.is_empty(), "no second needs_you");
        let (snap, sounds) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap), (Some("done"), Some(DONE_CAPTION)));
        assert!(tour_card(&snap).unwrap().pending.is_none());
        assert_eq!(heard(&e, &sounds, "finished"), 1);
        assert_eq!(tour_phase(&e), Some(Phase::Done));
        let (snap, _) = wait(&mut e, &mut now, 3, true);
        assert_eq!(part(&snap).0, Some("done"));
        let (snap, sounds) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap), (Some("end"), Some(END)));
        assert!(sounds.is_empty());
        assert_eq!(tour_phase(&e), Some(Phase::Done), "still listed as finished");
        let (snap, sounds) = wait(&mut e, &mut now, 60, true);
        assert_eq!(part(&snap).0, Some("end"));
        assert!(tour_card(&snap).is_some() && sounds.is_empty());
        assert_eq!(step(&snap), Some("tour"));
    }

    #[test]
    fn each_answer_on_its_card_moves_the_tour_to_done_at_once_with_the_finished_sound() {
        let answers: [fn(ReqId, usize) -> Act; 4] = [
            |req, _| Act::Allow { req },
            |req, _| Act::Deny { req, note: "not now".into() },
            |req, n| Act::AllowAlways { req, ticks: vec![true; n] },
            |req, _| Act::PassThrough { req },
        ];
        for (i, answer) in answers.iter().enumerate() {
            let mut now = Instant::now();
            let (_, mut e) = at_tour(&format!("tour-answer-{i}"), now);
            let (snap, _) = wait(&mut e, &mut now, 4, true);
            let pending = tour_card(&snap).unwrap().pending.clone().unwrap();
            let seen = || vec![Seen { req: pending.req.clone(), x: 0.0, y: 0.0, readable: true }];
            e.update(Input { pointer_in: true, on_screen: seen(), ..Default::default() }, now);
            now += Duration::from_secs(1);
            let a = answer(pending.req.clone(), pending.suggestions.len());
            let snap = e.update(Input { pointer_in: true, on_screen: seen(), actions: vec![a], ..Default::default() }, now);
            assert_eq!(part(&snap).0, Some("done"), "answer {i}");
            assert_eq!(heard(&e, &snap.sounds, "finished"), 1, "answer {i}");
            assert_eq!(tour_phase(&e), Some(Phase::Done), "answer {i}");
            assert!(e.store.find(&tour_id().to_ref()).unwrap().pending.is_none());
        }
    }

    #[test]
    fn no_time_passes_for_the_tour_while_the_panel_is_closed() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-closed", now);
        assert!(!act(&mut e, Act::Toggle, now).open);
        let (snap, _) = wait(&mut e, &mut now, 30, false);
        assert!(!snap.open);
        assert_eq!(part(&snap).0, Some("working"));
        assert_eq!(part(&act(&mut e, Act::Toggle, now)).0, Some("working"));
        let (snap, _) = wait(&mut e, &mut now, 3, true);
        assert_eq!(part(&snap).0, Some("working"), "the 30 seconds closed did not count");
        let (snap, _) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap).0, Some("asks"));
        act(&mut e, Act::Toggle, now);
        let (snap, sounds) = wait(&mut e, &mut now, 60, false);
        assert!(!snap.open && sounds.is_empty());
        assert_eq!(part(&snap).0, Some("asks"));
        let snap = act(&mut e, Act::Toggle, now);
        assert_eq!(part(&snap).0, Some("asks"));
        assert!(tour_card(&snap).unwrap().pending.is_some());
    }

    #[test]
    fn next_wake_covers_the_end_of_each_timed_part() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-wake", now);
        wait(&mut e, &mut now, 3, true);
        let snap = look(&mut e, now + Duration::from_millis(500), true);
        assert_eq!(part(&snap).0, Some("working"));
        assert!(snap.next_wake_ms.unwrap() <= 500, "{:?}", snap.next_wake_ms);
        now += Duration::from_secs(1);
        let (snap, _) = wait(&mut e, &mut now, 19, true);
        assert_eq!(part(&snap).0, Some("asks"));
        let snap = look(&mut e, now + Duration::from_millis(700), true);
        assert!(snap.next_wake_ms.unwrap() <= 300, "{:?}", snap.next_wake_ms);
        now += Duration::from_secs(1);
        let (snap, _) = wait(&mut e, &mut now, 3, true);
        assert_eq!(part(&snap).0, Some("done"));
        let snap = look(&mut e, now + Duration::from_millis(800), true);
        assert!(snap.next_wake_ms.unwrap() <= 200, "{:?}", snap.next_wake_ms);
    }

    #[test]
    fn with_sounds_off_or_in_quiet_hours_the_tour_asks_for_no_sound() {
        let quiet_now = |s: &mut Settings| {
            let m = crate::sound::minute_of_day();
            s.quiet_hours = true;
            s.quiet_from = (m + 1440 - 1) % 1440;
            s.quiet_until = (m + 3) % 1440;
        };
        let off = |s: &mut Settings| s.sounds_on = false;
        for (i, f) in [&off as &dyn Fn(&mut Settings), &quiet_now].iter().enumerate() {
            let mut now = Instant::now();
            let home = home_with(&format!("tour-silent-{i}"), &[]);
            let mut e = live(&home, true, now);
            change(&mut e, now, f);
            go_to(&mut e, "tour", now);
            let (snap, sounds) = wait(&mut e, &mut now, 30, true);
            assert_eq!(part(&snap).0, Some("end"));
            assert!(sounds.is_empty(), "{i}");
        }
    }

    #[test]
    fn the_tours_request_is_never_reminded_of_while_a_real_one_is() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-remind", now);
        change(&mut e, now, |s| {
            s.reminder_minutes = 1;
            s.sounds.insert("reminder".into(), "Wave".into());
        });
        let (snap, _) = wait(&mut e, &mut now, 4, true);
        assert_eq!(part(&snap).0, Some("asks"));
        act(&mut e, Act::Toggle, now);
        let (snap, sounds) = wait(&mut e, &mut now, 90, false);
        assert_eq!(part(&snap).0, Some("asks"));
        assert_eq!(heard(&e, &sounds, "reminder"), 0);
        real_ask(&mut e, "r", 9, now);
        let (_, sounds) = wait(&mut e, &mut now, 70, false);
        assert_eq!(heard(&e, &sounds, "reminder"), 1, "a real request still gets one");
    }

    #[test]
    fn a_real_request_at_any_step_puts_setup_aside_and_its_answer_brings_it_back() {
        for name in SETUP_STEPS {
            let now = Instant::now();
            let home = home_with(&format!("tour-aside-{name}"), &[]);
            let mut e = live(&home, true, now);
            go_to(&mut e, name, now);
            let req = real_ask(&mut e, "r", 4, now);
            let setup = look(&mut e, now, true).setup.unwrap();
            assert_eq!((setup.step, setup.aside), (name, true));
            let setup = act(&mut e, Act::Deny { req, note: String::new() }, now).setup.unwrap();
            assert_eq!((setup.step, setup.aside), (name, false));
        }
    }

    #[test]
    fn a_real_request_during_asks_sends_the_tour_back_to_working_and_alone_takes_the_shortcuts() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-aside-asks", now);
        let (snap, _) = wait(&mut e, &mut now, 4, true);
        let tour_req = tour_card(&snap).unwrap().pending.clone().unwrap().req;
        let real = real_ask(&mut e, "r", 4, now);
        let snap = look(&mut e, now, true);
        assert!(snap.setup.as_ref().unwrap().aside);
        assert_eq!(part(&snap).0, Some("working"));
        assert!(snap.sounds.is_empty(), "no sound");
        let waiting: Vec<&SesId> = snap.sessions.iter().filter(|c| c.pending.is_some()).map(|c| &c.id).collect();
        assert_eq!(waiting, [&SesId { key: real.key.clone(), sample: false }]);
        // No time passes for the tour while aside.
        let (snap, sounds) = wait(&mut e, &mut now, 30, true);
        assert_eq!(part(&snap).0, Some("working"));
        assert!(sounds.is_empty());
        // The front end reports what it last drew, the tour's old card too: only the real one is a target.
        let seen = || vec![Seen { req: tour_req.clone(), x: 0.0, y: 0.0, readable: true }, Seen { req: real.clone(), x: 0.0, y: 100.0, readable: true }];
        e.update(Input { pointer_in: true, on_screen: seen(), ..Default::default() }, now);
        now += Duration::from_secs(1);
        let hotkey = Act::Hotkey { id: "allow".into() };
        let snap = e.update(Input { pointer_in: true, on_screen: seen(), actions: vec![hotkey], ..Default::default() }, now);
        assert!(snap.sessions.iter().all(|c| c.pending.is_none()), "the real request was the one allowed");
        assert!(!snap.setup.as_ref().unwrap().aside);
        assert_eq!(part(&snap).0, Some("working"));
        // Aside over: working runs its 4 seconds, then asks follows.
        let (snap, _) = wait(&mut e, &mut now, 3, true);
        assert_eq!(part(&snap).0, Some("working"));
        // The same moment twice within 900 ms is one sound (PN10.3), counted on the wall clock; this
        // test's 35 seconds took a few milliseconds of it.
        e.sounds = Sounds::new(true);
        let (snap, sounds) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap).0, Some("asks"));
        assert_eq!(heard(&e, &sounds, "needs_you"), 1);
    }

    #[test]
    fn a_real_request_during_working_stops_its_clock_until_answered() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-aside-working", now);
        wait(&mut e, &mut now, 2, true);
        let real = real_ask(&mut e, "r", 4, now);
        let (snap, _) = wait(&mut e, &mut now, 30, true);
        assert_eq!(part(&snap).0, Some("working"));
        act(&mut e, Act::Deny { req: real, note: String::new() }, now);
        let (snap, _) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap).0, Some("working"));
        let (snap, _) = wait(&mut e, &mut now, 1, true);
        assert_eq!(part(&snap).0, Some("asks"));
    }

    #[test]
    fn when_the_tours_session_goes_some_other_way_the_tour_shows_end_with_no_session() {
        let gone: [fn() -> Act; 3] = [|| Act::ShowSamples, || Act::ClearSamples, || Act::Remove { ses: tour_id() }];
        for (i, how) in gone.iter().enumerate() {
            for asking in [false, true] {
                let mut now = Instant::now();
                let (_, mut e) = at_tour(&format!("tour-gone-{i}-{asking}"), now);
                if asking {
                    wait(&mut e, &mut now, 4, true);
                }
                let snap = act(&mut e, how(), now);
                assert_eq!(part(&snap), (Some("end"), Some(END)), "{i}");
                assert!(tour_card(&snap).is_none());
                let (snap, sounds) = wait(&mut e, &mut now, 30, true);
                assert_eq!(part(&snap).0, Some("end"));
                assert!(tour_card(&snap).is_none() && sounds.is_empty());
            }
        }
    }

    #[test]
    fn leaving_the_tour_or_ending_setup_removes_its_session() {
        let now = Instant::now();
        let leave: [(Act, Option<&str>); 4] =
            [(Act::SetupBack, Some("behaviour")), (Act::SetupSkip, None), (Act::SetupNext, None), (Act::SetupAgain, Some("welcome"))];
        for (i, (a, to)) in leave.into_iter().enumerate() {
            let (_, mut e) = at_tour(&format!("tour-leave-{i}"), now);
            let snap = act(&mut e, a, now);
            assert_eq!(step(&snap), to);
            assert!(tour_card(&snap).is_none() && e.store.sessions.is_empty(), "{i}");
        }
        // Coming back starts it again.
        let mut now = now;
        let (_, mut e) = at_tour("tour-again", now);
        wait(&mut e, &mut now, 10, true);
        act(&mut e, Act::SetupBack, now);
        let snap = act(&mut e, Act::SetupNext, now);
        assert_eq!(part(&snap).0, Some("working"));
        assert_eq!(e.store.sessions.len(), 1);
    }

    #[test]
    fn no_real_session_changes_at_any_point_of_the_tour() {
        let mut now = Instant::now();
        let home = home_with("tour-real", &[]);
        let mut e = live(&home, true, now);
        // One with the tour's own key, and one that has finished.
        real_session(&mut e.store, "setup-tour", now);
        real_session(&mut e.store, "other", now);
        let state = |e: &Engine| -> Vec<(String, Phase, bool, bool, Instant, Instant, String)> {
            e.store.sessions.iter().filter(|s| !s.sample).map(|s| (s.key.clone(), s.phase, s.pending.is_some(), s.unread, s.updated, s.phase_since, s.title.clone())).collect()
        };
        let before = state(&e);
        go_to(&mut e, "tour", now);
        let (snap, _) = wait(&mut e, &mut now, 4, true);
        assert_eq!(part(&snap).0, Some("asks"));
        assert_eq!(state(&e), before);
        let req = tour_card(&snap).unwrap().pending.clone().unwrap().req;
        act(&mut e, Act::Deny { req, note: String::new() }, now);
        let (snap, _) = wait(&mut e, &mut now, 10, true);
        assert_eq!(part(&snap).0, Some("end"));
        assert_eq!(state(&e), before);
        act(&mut e, Act::SetupNext, now);
        assert_eq!(state(&e), before);
    }

    #[test]
    fn a_real_request_as_working_runs_out_never_lets_the_tour_ask() {
        let mut now = Instant::now();
        let (_, mut e) = at_tour("tour-aside-edge", now);
        wait(&mut e, &mut now, 3, true);
        now += Duration::from_millis(900);
        assert_eq!(part(&look(&mut e, now, true)).0, Some("working"));
        real_ask(&mut e, "r", 4, now);
        now += Duration::from_millis(200);
        let snap = look(&mut e, now, true);
        assert!(snap.setup.as_ref().unwrap().aside);
        assert_eq!(part(&snap).0, Some("working"));
        assert!(e.store.find(&tour_id().to_ref()).unwrap().pending.is_none(), "no request on its card");
        assert_eq!(heard(&e, &snap.sounds, "needs_you"), 0);
    }

    #[test]
    fn setup_asked_for_again_is_something_to_open_for_and_keeps_the_pill() {
        let now = Instant::now();
        let home = home_with("again-content", &[]);
        with_onboarded(&home);
        let mut e = live(&home, true, now);
        e.settings.hide_when_idle = true;
        act(&mut e, Act::SetupAgain, now);
        act(&mut e, Act::Toggle, now);
        assert!(e.settings.onboarded && e.store.sessions.is_empty() && !e.open);
        let snap = e.snapshot(now + IDLE_HIDE + Duration::from_secs(5));
        assert!(snap.has_content && !snap.hidden);
    }

    // ------------------------------------------------------------------
    // Staying open (PN14.11)
    // ------------------------------------------------------------------

    /// A request from a real session, arriving as from an agent: it may open the panel.
    fn real_ask_arrives(e: &mut Engine, session: &str, conn: u64, now: Instant) -> ReqId {
        let payload = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "ls"}});
        let env = Envelope { v: 1, source: "claude".into(), event: "PermissionRequest".into(), payload, ctx: Default::default(), wait: true };
        let settings = e.settings.clone();
        let effects = e.store.apply(&env, conn, &settings, now);
        e.handle_effects(effects, now);
        ReqId { key: format!("claude:{session}"), sample: false, conn }
    }

    /// The pointer rests on the closed pill until the panel opens by hover.
    fn hover_open(e: &mut Engine, now: &mut Instant) {
        look(e, *now, true);
        *now += Duration::from_millis(200);
        assert!(look(e, *now, true).open, "opened by hover");
    }

    #[test]
    fn a_panel_opened_for_setup_at_launch_stays_open_until_closed_by_hand() {
        let mut now = Instant::now();
        let home = home_with("kept-launch", &[]);
        let mut e = live(&home, true, now);
        let (snap, _) = wait(&mut e, &mut now, 60, false);
        assert!(snap.open, "no hold runs out on it");
        act(&mut e, Act::SetupNext, now);
        let snap = act(&mut e, Act::Toggle, now);
        assert!(!snap.open, "a click on the pill closes it");
        assert_eq!(step(&snap), Some("connect"), "the step is kept");
        assert_eq!(snap.pill.unwrap().status, "Set up");
        let snap = act(&mut e, Act::Toggle, now);
        assert!(snap.open && step(&snap) == Some("connect"));
        let (snap, _) = wait(&mut e, &mut now, 60, false);
        assert!(snap.open, "opened by a click, it is kept again");
        assert!(!act(&mut e, Act::Escape, now).open, "Escape closes it");
        act(&mut e, Act::Hotkey { id: "toggle".into() }, now);
        let (snap, _) = wait(&mut e, &mut now, 60, false);
        assert!(snap.open, "opened by the shortcut, it is kept");
        assert!(!act(&mut e, Act::Hotkey { id: "toggle".into() }, now).open, "the shortcut closes it");
    }

    #[test]
    fn setup_asked_for_again_opens_a_kept_panel() {
        let mut now = Instant::now();
        let home = home_with("kept-again", &[]);
        with_onboarded(&home);
        let mut e = live(&home, true, now);
        let (snap, _) = wait(&mut e, &mut now, 10, false);
        assert!(!snap.open, "set up already: held 4 seconds and closed as before");
        act(&mut e, Act::SetupAgain, now);
        let (snap, _) = wait(&mut e, &mut now, 60, false);
        assert!(snap.open && step(&snap) == Some("welcome"));
    }

    #[test]
    fn a_panel_opened_by_hover_closes_as_usual_until_the_person_moves_a_step() {
        for press in [Act::SetupNext, Act::SetupBack] {
            let mut now = Instant::now();
            let home = home_with("kept-hover", &[]);
            let mut e = live(&home, true, now);
            act(&mut e, Act::Toggle, now);
            hover_open(&mut e, &mut now);
            now += Duration::from_secs(1);
            assert!(look(&mut e, now, false).open);
            now += Duration::from_millis(360);
            let snap = look(&mut e, now, false);
            assert!(!snap.open, "closed 350 ms after the pointer left");
            assert_eq!(step(&snap), Some("welcome"));
            now += Duration::from_secs(1);
            hover_open(&mut e, &mut now);
            e.update(Input { pointer_in: true, actions: vec![press.clone()], ..Default::default() }, now);
            let (snap, _) = wait(&mut e, &mut now, 60, false);
            assert!(snap.open, "kept once a step was moved: {press:?}");
        }
    }

    #[test]
    fn a_panel_opened_for_a_finished_task_while_setup_runs_closes_after_its_hold() {
        let mut now = Instant::now();
        let home = home_with("kept-done", &[]);
        let mut e = live(&home, true, now);
        act(&mut e, Act::Toggle, now);
        real_session(&mut e.store, "s", now);
        e.reveal(Opened::Done, "claude:s", now);
        let (snap, _) = wait(&mut e, &mut now, 5, false);
        assert!(snap.open && step(&snap) == Some("welcome"), "it shows the step");
        let (snap, _) = wait(&mut e, &mut now, 2, false);
        assert!(!snap.open, "closed once the hold was over");
    }

    #[test]
    fn a_kept_panel_stays_open_while_a_real_request_waits_and_after_it_is_answered() {
        let mut now = Instant::now();
        let home = home_with("kept-attention", &[]);
        let mut e = live(&home, true, now);
        wait(&mut e, &mut now, 10, false);
        let req = real_ask_arrives(&mut e, "r", 4, now);
        let (snap, _) = wait(&mut e, &mut now, 60, false);
        assert!(snap.open && snap.setup.as_ref().unwrap().aside);
        act(&mut e, Act::Deny { req, note: String::new() }, now);
        let (snap, _) = wait(&mut e, &mut now, 60, false);
        assert!(snap.open && !snap.setup.as_ref().unwrap().aside, "aside ended with it, so it stays open");
    }

    #[test]
    fn a_kept_panel_while_aside_and_not_opened_for_attention_follows_the_rules_for_a_click() {
        for collapse in [true, false] {
            let mut now = Instant::now();
            let home = home_with(&format!("kept-aside-{collapse}"), &[]);
            let mut e = live(&home, true, now);
            change(&mut e, now, |s| {
                s.expand_for_attention = false;
                s.collapse_on_leave = collapse;
            });
            // The pointer is in the panel until the request comes, then leaves.
            wait(&mut e, &mut now, 10, true);
            real_ask_arrives(&mut e, "r", 4, now);
            assert!(look(&mut e, now, false).open);
            now += Duration::from_millis(400);
            assert_eq!(look(&mut e, now, false).open, !collapse, "collapse_on_leave {collapse}");
        }
    }

    #[test]
    fn going_to_a_real_session_or_another_sample_closes_a_kept_panel() {
        let now = Instant::now();
        let home = home_with("kept-jump-real", &[]);
        let mut e = live(&home, true, now);
        real_session(&mut e.store, "s", now);
        assert!(!act(&mut e, Act::Jump { ses: SesId { key: "claude:s".into(), sample: false } }, now).open);
        let mut e = live(&home, true, now);
        act(&mut e, Act::ShowSamples, now);
        let sample = SesId::of(e.store.sessions.iter().find(|s| s.sample).unwrap());
        assert!(!act(&mut e, Act::Jump { ses: sample }, now).open);
    }

    #[test]
    fn going_to_the_tours_session_marks_it_seen_and_leaves_the_panel_open() {
        let ways: [&str; 3] = ["row", "shortcut", "terminal"];
        for way in ways {
            for kept in [true, false] {
                let mut now = Instant::now();
                let (_, mut e) = at_tour(&format!("tour-go-{way}-{kept}"), now);
                if !kept {
                    act(&mut e, Act::Toggle, now);
                    hover_open(&mut e, &mut now);
                }
                let (snap, _) = wait(&mut e, &mut now, 4, true);
                let pending = tour_card(&snap).unwrap().pending.clone().unwrap();
                let seen = || vec![Seen { req: pending.req.clone(), x: 0.0, y: 0.0, readable: true }];
                let go = match way {
                    "terminal" => Act::PassThrough { req: pending.req.clone() },
                    _ => {
                        // Finished first, so that there is something to mark seen.
                        act(&mut e, Act::Deny { req: pending.req.clone(), note: String::new() }, now);
                        assert!(e.store.find(&tour_id().to_ref()).unwrap().unread);
                        if way == "row" { Act::Jump { ses: tour_id() } } else { Act::Hotkey { id: "jump".into() } }
                    }
                };
                e.update(Input { pointer_in: true, on_screen: seen(), ..Default::default() }, now);
                now += Duration::from_secs(1);
                let snap = e.update(Input { pointer_in: true, on_screen: seen(), actions: vec![go], ..Default::default() }, now);
                assert!(snap.open, "{way} kept {kept}");
                assert_eq!(part(&snap).0, Some("done"), "{way} kept {kept}");
                assert!(!e.store.find(&tour_id().to_ref()).unwrap().unread, "seen: {way} kept {kept}");
            }
        }
    }

    #[test]
    fn finishing_or_skipping_setup_closes_the_panel_at_once() {
        for (i, finish) in [Act::SetupSkip, Act::SetupNext].into_iter().enumerate() {
            for kept in [true, false] {
                let mut now = Instant::now();
                let (_, mut e) = at_tour(&format!("kept-finish-{i}-{kept}"), now);
                if !kept {
                    act(&mut e, Act::Toggle, now);
                    hover_open(&mut e, &mut now);
                }
                let snap = e.update(Input { pointer_in: true, actions: vec![finish.clone()], ..Default::default() }, now);
                assert!(snap.setup.is_none() && !snap.open, "{finish:?} kept {kept}");
            }
        }
    }

    // ------------------------------------------------------------------
    // Pictures of each step (PN14.12, PN13.2)
    // ------------------------------------------------------------------

    fn picture(name: &str) -> Engine {
        let config = Config { mode: "demo".into(), demo: name.into(), greet: false };
        Engine::start(&config, Arc::new(|| {})).unwrap()
    }

    #[test]
    fn a_setup_picture_shows_the_open_panel_at_its_step_and_asks_for_no_sound() {
        let now = Instant::now();
        for (i, name) in SETUP_STEPS.iter().enumerate() {
            let mut e = picture(&format!("setup-{name}"));
            let snap = e.update(Input::default(), now);
            let setup = snap.setup.as_ref().unwrap_or_else(|| panic!("{name}: setup in the snapshot"));
            assert_eq!((setup.step, setup.number, setup.count, setup.aside), (*name, i + 1, 5, false));
            assert!(snap.open, "{name}: open");
            assert!(snap.sounds.is_empty(), "{name}: no sound");
            assert!(!snap.settings.onboarded, "{name}");
        }
    }

    #[test]
    fn the_connect_picture_lists_two_made_up_agents_as_found_and_not_connected() {
        let mut e = picture("setup-connect");
        let snap = e.update(Input::default(), Instant::now());
        let agents = snap.setup.unwrap().agents.unwrap();
        assert_eq!(agents.len(), 2);
        assert!(agents.iter().all(|a| a.status == "missing" && a.note.is_none()));
        assert!(snap.sessions.is_empty());
    }

    #[test]
    fn the_tour_picture_has_the_tour_session_alone_at_asks_with_its_request_on_the_card() {
        let mut e = picture("setup-tour");
        let snap = e.update(Input::default(), Instant::now());
        let setup = snap.setup.as_ref().unwrap();
        assert_eq!((setup.part, setup.caption), (Some("asks"), Some(ASKS)));
        assert_eq!(snap.sessions.len(), 1);
        let card = tour_card(&snap).expect("the tour's session");
        assert!(card.pending.is_some());
    }

    #[test]
    fn the_other_setup_pictures_list_no_session() {
        for name in ["welcome", "connect", "sounds", "behaviour"] {
            let mut e = picture(&format!("setup-{name}"));
            assert!(e.update(Input::default(), Instant::now()).sessions.is_empty(), "{name}");
        }
    }

    #[test]
    fn the_older_demo_names_show_no_setup_and_the_same_sessions_as_before() {
        for name in ["asks", "calm", "busy", "solo", "empty", "cut", "", "setup", "setup-nonsense"] {
            let mut e = picture(name);
            let snap = e.update(Input::default(), Instant::now());
            assert!(snap.setup.is_none(), "{name}");
            assert!(!snap.open, "{name}");
        }
        assert!(picture("empty").update(Input::default(), Instant::now()).sessions.is_empty());
        assert_eq!(picture("busy").update(Input::default(), Instant::now()).sessions.len(), 10);
        assert!(!picture("setup-nonsense").update(Input::default(), Instant::now()).sessions.is_empty(), "falls through to the samples");
    }

    // ------------------------------------------------------------------
    // Steady after aside (PN14.13), and the final-review fixes
    // ------------------------------------------------------------------

    fn statuses_of(snap: &Snapshot) -> Vec<&'static str> {
        snap.setup.as_ref().and_then(|s| s.agents.as_ref()).map(|rows| rows.iter().map(|r| r.status).collect()).unwrap_or_default()
    }

    fn hooks_written(home: &Path, id: &str) -> bool {
        home.join(agents::find(id).unwrap().target).exists()
    }

    /// A first launch at `name`, where a real request stepped setup aside and was just answered at `now`.
    fn aside_just_ended(tag: &str, name: &str, now: Instant) -> (PathBuf, Engine) {
        let home = home_with(tag, &["claude", "codex"]);
        let mut e = live(&home, true, now);
        go_to(&mut e, name, now);
        let req = real_ask(&mut e, "r", 4, now);
        assert!(look(&mut e, now, true).setup.unwrap().aside);
        let snap = act(&mut e, Act::Deny { req, note: String::new() }, now);
        assert!(!snap.setup.as_ref().unwrap().aside);
        (home, e)
    }

    #[test]
    fn for_a_second_after_aside_ends_a_connect_is_ignored_and_then_taken() {
        let now = Instant::now();
        let (home, mut e) = aside_just_ended("steady-connect", "connect", now);
        let snap = act(&mut e, Act::Connect { id: "claude".into() }, now + Duration::from_millis(200));
        assert_eq!(statuses_of(&snap), ["missing", "missing"]);
        assert!(!hooks_written(&home, "claude") && !e.settings.managed_agents.contains("claude"), "nothing written");
        let snap = act(&mut e, Act::Connect { id: "claude".into() }, now + Duration::from_millis(1100));
        assert_eq!(statuses_of(&snap), ["installed", "missing"]);
        assert!(hooks_written(&home, "claude"));
    }

    #[test]
    fn for_a_second_after_aside_ends_connect_all_is_ignored_and_then_taken() {
        let now = Instant::now();
        let (home, mut e) = aside_just_ended("steady-all", "connect", now);
        let snap = act(&mut e, Act::ConnectAll, now + Duration::from_millis(200));
        assert_eq!(statuses_of(&snap), ["missing", "missing"]);
        assert!(!hooks_written(&home, "claude") && !hooks_written(&home, "codex"), "nothing written");
        let snap = act(&mut e, Act::ConnectAll, now + Duration::from_millis(1100));
        assert_eq!(statuses_of(&snap), ["installed", "installed"]);
    }

    #[test]
    fn for_a_second_after_aside_ends_the_step_does_not_move() {
        let now = Instant::now();
        let soon = now + Duration::from_millis(200);
        let later = now + Duration::from_millis(1100);
        for (a, to) in [(Act::SetupNext, Some("sounds")), (Act::SetupBack, Some("welcome")), (Act::SetupSkip, None)] {
            let (home, mut e) = aside_just_ended(&format!("steady-{a:?}"), "connect", now);
            let snap = act(&mut e, a.clone(), soon);
            assert_eq!(step(&snap), Some("connect"), "{a:?} ignored");
            assert!(!snap.settings.onboarded && !saved(&home).onboarded, "{a:?}");
            let snap = act(&mut e, a.clone(), later);
            assert_eq!(step(&snap), to, "{a:?} taken");
        }
    }

    #[test]
    fn with_no_aside_next_is_taken_at_once_every_time() {
        let now = Instant::now();
        let home = home_with("steady-quick", &[]);
        let mut e = live(&home, true, now);
        assert_eq!(step(&act(&mut e, Act::SetupNext, now)), Some("connect"));
        assert_eq!(step(&act(&mut e, Act::SetupNext, now + Duration::from_millis(100))), Some("sounds"));
    }

    #[test]
    fn with_setup_not_running_a_connect_right_after_an_answer_is_taken_at_once() {
        let now = Instant::now();
        let home = home_with("steady-off", &["claude"]);
        let mut e = live(&home, true, now);
        act(&mut e, Act::SetupSkip, now);
        let req = real_ask(&mut e, "r", 4, now);
        look(&mut e, now, true);
        act(&mut e, Act::Deny { req, note: String::new() }, now);
        act(&mut e, Act::Connect { id: "claude".into() }, now + Duration::from_millis(200));
        assert!(hooks_written(&home, "claude") && e.statuses.get("claude") == Some(&Status::Installed));
    }

    #[test]
    fn setup_asked_for_again_over_a_panel_open_for_a_request_keeps_it_open_while_the_request_waits() {
        let mut now = Instant::now();
        let home = home_with("again-attention", &[]);
        let mut e = live(&home, true, now);
        change(&mut e, now, |s| {
            s.expand_for_attention = true;
            s.collapse_on_leave = true;
        });
        act(&mut e, Act::SetupSkip, now);
        assert!(!e.open);
        real_ask_arrives(&mut e, "r", 4, now);
        assert!(look(&mut e, now, false).open, "opened for attention");
        act(&mut e, Act::SetupAgain, now);
        let (snap, _) = wait(&mut e, &mut now, 10, false);
        assert!(snap.open, "still open while the request waits");
        assert!(snap.setup.as_ref().unwrap().aside && snap.sessions.iter().any(|c| c.pending.is_some()));
    }

    #[test]
    fn a_panel_opened_by_an_answer_shortcut_while_setup_runs_is_not_kept() {
        let mut now = Instant::now();
        let home = home_with("shortcut-open", &[]);
        let mut e = live(&home, true, now);
        change(&mut e, now, |s| s.collapse_on_leave = true);
        act(&mut e, Act::Toggle, now);
        assert!(!e.open);
        let req = real_ask(&mut e, "r", 4, now);
        let snap = act(&mut e, Act::Hotkey { id: "allow".into() }, now);
        assert!(snap.open, "the shortcut opened the panel");
        let seen = || vec![Seen { req: req.clone(), x: 0.0, y: 0.0, readable: true }];
        e.update(Input { pointer_in: true, on_screen: seen(), ..Default::default() }, now);
        now += Duration::from_secs(1);
        let hotkey = Act::Hotkey { id: "allow".into() };
        let snap = e.update(Input { pointer_in: true, on_screen: seen(), actions: vec![hotkey], ..Default::default() }, now);
        assert!(snap.sessions.iter().all(|c| c.pending.is_none()), "answered");
        let (snap, _) = wait(&mut e, &mut now, 10, false);
        assert!(!snap.open, "closed as it does without setup");
        assert_eq!(step(&snap), Some("welcome"));
    }

    #[test]
    fn in_the_tour_picture_no_time_passes_for_the_tour() {
        let mut e = picture("setup-tour");
        let mut now = Instant::now();
        let (snap, sounds) = wait(&mut e, &mut now, 60, true);
        assert!(snap.open);
        assert_eq!(part(&snap), (Some("asks"), Some(ASKS)));
        assert!(tour_card(&snap).unwrap().pending.is_some(), "its request is on the card");
        assert!(sounds.is_empty());
    }

    #[test]
    fn a_connect_in_the_connect_picture_reads_nothing_and_leaves_the_made_up_agents() {
        for a in [Act::Connect { id: "claude".into() }, Act::ConnectAll] {
            let mut e = picture("setup-connect");
            let now = Instant::now();
            let snap = act(&mut e, a.clone(), now);
            let agents = snap.setup.unwrap().agents.unwrap();
            let got: Vec<(&str, &str)> = agents.iter().map(|r| (r.id.as_str(), r.status)).collect();
            assert_eq!(got, [("claude", "missing"), ("codex", "missing")], "{a:?}");
            assert!(agents.iter().all(|r| r.note.is_none()), "{a:?}");
        }
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    use crate::proto::Envelope;
    use serde_json::json;
    use std::path::Path;

    const CURRENT: &str = env!("CARGO_PKG_VERSION");
    const WAIT: Duration = Duration::from_secs(30);

    fn home(tag: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("code-alert-update-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    fn onboarded(home: &Path, skipped: &str) {
        Settings { onboarded: true, update_skipped: skipped.into(), ..Default::default() }.save(&paths::settings_path(home));
    }

    /// A live engine over `home` as `start` makes it: by a person (`greet`, so it looks) or not.
    fn live(home: &Path, person: bool, now: Instant) -> Engine {
        let settings = Settings::load(&paths::settings_path(home));
        let mut e = Engine::with(true, home.to_path_buf(), settings, Store::default(), None, now);
        e.refresh_statuses(now);
        if person {
            e.greet(now);
            e.looks_for_updates = true;
        }
        e
    }

    /// A person's live engine that already took its first look and was told of `tag`.
    fn told(tag_: &str, skipped: &str, now: Instant) -> Engine {
        let h = home(tag_);
        onboarded(&h, skipped);
        let mut e = live(&h, true, now);
        assert!(e.update(Input::default(), now).check_update.is_some());
        act(&mut e, Act::LatestRelease { tag: tag_.into() }, now);
        e
    }

    fn act(e: &mut Engine, a: Act, now: Instant) -> Snapshot {
        e.update(Input { actions: vec![a], ..Default::default() }, now)
    }

    fn approval(store: &mut Store, session: &str, now: Instant) {
        let payload = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "ls"}});
        let env = Envelope { v: 1, source: "claude".into(), event: "PermissionRequest".into(), payload, ctx: Default::default(), wait: true };
        store.apply(&env, 7, &Settings::default(), now);
    }

    fn card(snap: &Snapshot) -> Option<bool> {
        snap.update.as_ref().map(|u| u.card)
    }

    #[test]
    fn news_carries_both_versions_the_fixed_page_and_the_notice() {
        let now = Instant::now();
        let h = home("news");
        onboarded(&h, "");
        let mut e = live(&h, true, now);
        assert!(act(&mut e, Act::Toggle, now).check_update.is_some(), "the first look");
        assert!(!e.open, "closed before the news comes");
        let later = now + Duration::from_secs(10);
        let snap = act(&mut e, Act::LatestRelease { tag: "v99.0.0".into() }, later);
        assert_eq!(snap.update, Some(UpdateNote { version: "99.0.0".into(), current: CURRENT.into(), url: update::PAGE.into(), card: true, install: false, state: "idle", part: None }));
        assert!(snap.sounds.is_empty(), "no sound for news");
        assert!(!snap.has_content, "the notice alone is nothing to open for");
        assert!(!snap.open, "the panel does not open for it");
    }

    #[test]
    fn the_notice_gives_way_and_about_keeps_the_news() {
        let now = Instant::now();
        // The switch off.
        let mut e = told("99.0.0", "", now);
        let mut s = e.settings.clone();
        s.check_for_updates = false;
        let snap = act(&mut e, Act::SetSettings { settings: Box::new(s) }, now);
        assert_eq!(card(&snap), Some(false), "switched off: About still names it");
        // A real request waiting on a card.
        let mut e = told("99.0.0", "", now);
        approval(&mut e.store, "s1", now);
        assert_eq!(card(&e.update(Input::default(), now)), Some(false));
        // A sample request.
        let mut e = told("99.0.0", "", now);
        e.store.show_samples(demo_store(now));
        assert!(e.store.sessions.iter().any(|s| s.sample && s.pending.is_some()));
        assert_eq!(card(&e.update(Input::default(), now)), Some(false));
        // Setup running.
        let mut e = told("99.0.0", "", now);
        act(&mut e, Act::SetupAgain, now);
        assert!(e.setup_running());
        assert_eq!(card(&e.update(Input::default(), now)), Some(false));
        act(&mut e, Act::SetupSkip, now);
        assert_eq!(card(&e.update(Input::default(), now)), Some(true), "back once setup ends");
    }

    #[test]
    fn later_is_saved_for_that_version_and_kept_across_a_quit() {
        let now = Instant::now();
        let mut e = told("99.0.0", "", now);
        let snap = act(&mut e, Act::UpdateLater { version: "99.0.0".into() }, now);
        assert_eq!(card(&snap), Some(false));
        assert_eq!(snap.update.as_ref().unwrap().version, "99.0.0", "About still names it");
        let saved = Settings::load(&paths::settings_path(&e.home));
        assert_eq!(saved.update_skipped, "99.0.0");
        // A new run on the same home that learns of the same version shows no notice.
        let mut again = live(&e.home.clone(), true, now);
        again.update(Input::default(), now);
        let snap = act(&mut again, Act::LatestRelease { tag: "v99.0.0".into() }, now);
        assert_eq!(card(&snap), Some(false));
        // A still newer one is shown again.
        let snap = act(&mut again, Act::LatestRelease { tag: "v99.0.1".into() }, now);
        assert_eq!(card(&snap), Some(true));
    }

    #[test]
    fn later_for_another_version_or_with_no_news_does_nothing() {
        let now = Instant::now();
        let mut e = told("99.0.0", "", now);
        let snap = act(&mut e, Act::UpdateLater { version: "98.0.0".into() }, now);
        assert_eq!(card(&snap), Some(true));
        assert_eq!(e.settings.update_skipped, "");
        assert!(!paths::settings_path(&e.home).exists() || Settings::load(&paths::settings_path(&e.home)).update_skipped.is_empty());
        let h = home("later-nothing");
        onboarded(&h, "");
        let mut e = live(&h, true, now);
        let snap = act(&mut e, Act::UpdateLater { version: "99.0.0".into() }, now);
        assert_eq!(snap.update, None);
        assert_eq!(e.settings.update_skipped, "");
        assert_eq!(Settings::load(&paths::settings_path(&h)).update_skipped, "");
    }

    #[test]
    fn the_skipped_version_hides_it_and_older_ones_only() {
        let now = Instant::now();
        for (known, skipped, shown) in [
            ("99.3.0", "99.3.0", false),
            ("99.2.0", "99.3.0", false),
            ("99.3", "99.3.0", false),
            ("99.3.0", "99.3", false),
            ("99.3.1", "99.3.0", true),
            ("99.3.0", "", true),
            ("99.3.0", "junk", true),
        ] {
            let mut e = told(known, skipped, now);
            assert_eq!(card(&e.update(Input::default(), now)), Some(shown), "{known} after {skipped:?}");
        }
    }

    #[test]
    fn the_settings_window_cannot_change_the_skipped_version() {
        let now = Instant::now();
        let mut e = told("99.0.0", "98.0.0", now);
        let mut s = e.settings.clone();
        s.update_skipped = "99.0.0".into();
        act(&mut e, Act::SetSettings { settings: Box::new(s.clone()) }, now);
        assert_eq!(e.settings.update_skipped, "98.0.0");
        // The rest of what it sent is taken.
        s.volume = 0.2;
        act(&mut e, Act::SetSettings { settings: Box::new(s) }, now);
        assert_eq!((e.settings.update_skipped.as_str(), e.settings.volume), ("98.0.0", 0.2));
        assert_eq!(Settings::load(&paths::settings_path(&e.home)).update_skipped, "98.0.0");
    }

    #[test]
    fn check_now_asks_at_once_also_with_the_switch_off() {
        let now = Instant::now();
        let h = home("now-off");
        Settings { onboarded: true, check_for_updates: false, ..Default::default() }.save(&paths::settings_path(&h));
        let mut e = live(&h, true, now);
        let snap = e.update(Input::default(), now);
        assert_eq!((snap.check_update, snap.update_check), (None, None), "nothing before it");
        let snap = act(&mut e, Act::CheckUpdateNow, now);
        assert_eq!(snap.check_update.as_deref(), Some(update::LATEST));
        assert_eq!(snap.update_check, Some("checking"));
        let later = now + Duration::from_secs(1);
        assert_eq!(e.update(Input::default(), later).check_update, None, "asked once");
        let snap = act(&mut e, Act::LatestRelease { tag: "v99.0.0".into() }, later);
        assert_eq!(snap.update_check, Some("newer"));
        assert_eq!(card(&snap), Some(false), "the switch is off: About names it, no notice");
    }

    #[test]
    fn check_now_does_nothing_where_nobody_started_the_copy() {
        let now = Instant::now();
        let config = Config { mode: "demo".into(), demo: "calm".into(), greet: false };
        let mut demo = Engine::start(&config, Arc::new(|| {})).unwrap();
        let mut recording = live(&home("now-recording"), false, now);
        let mut not_live = Engine::with(false, home("now-notlive"), Settings::default(), Store::default(), None, now);
        not_live.looks_for_updates = true;
        for e in [&mut demo, &mut recording, &mut not_live] {
            let snap = act(e, Act::CheckUpdateNow, now);
            assert_eq!((snap.check_update, snap.update_check), (None, None));
        }
    }

    #[test]
    fn the_state_of_a_look_follows_each_answer() {
        let now = Instant::now();
        let h = home("states");
        onboarded(&h, "");
        let mut e = live(&h, true, now);
        e.update(Input::default(), now);
        act(&mut e, Act::LatestRelease { tag: String::new() }, now);
        let mut t = now + Duration::from_secs(1);
        for (tag, state) in [
            (String::new(), "failed"),
            ("v99.0.0".to_string(), "newer"),
            (format!("v{CURRENT}"), "current"),
            ("v0.0.1".to_string(), "current"),
            ("nightly".to_string(), "current"),
        ] {
            assert_eq!(act(&mut e, Act::CheckUpdateNow, t).update_check, Some("checking"), "{tag:?}");
            t += Duration::from_secs(1);
            assert_eq!(act(&mut e, Act::LatestRelease { tag: tag.clone() }, t).update_check, Some(state), "{tag:?}");
            t += Duration::from_secs(1);
        }
    }

    #[test]
    fn a_look_with_no_answer_fails_after_thirty_seconds_and_a_late_answer_still_counts() {
        let now = Instant::now();
        let mut e = told("99.0.0", "", now);
        let t = now + Duration::from_secs(5);
        act(&mut e, Act::CheckUpdateNow, t);
        let snap = e.update(Input::default(), t + Duration::from_secs(10));
        assert_eq!(snap.update_check, Some("checking"));
        assert!(snap.next_wake_ms.is_some_and(|ms| ms <= 20_000), "wakes for the end of the wait: {:?}", snap.next_wake_ms);
        // Near the end, with the panel closed and nothing else due, only the end of the wait is
        // left to wake for: the hook check is a full 20 seconds away again.
        let snap = e.update(Input::default(), t + Duration::from_secs(25));
        assert_eq!(snap.update_check, Some("checking"));
        let ms = snap.next_wake_ms.expect("a wake for the end of the wait");
        assert!(ms > 0 && ms <= 5_000, "wakes for the end of the wait: {ms}");
        let snap = e.update(Input::default(), t + WAIT);
        assert_eq!(snap.update_check, Some("failed"));
        assert_eq!(snap.update.as_ref().map(|u| u.version.as_str()), Some("99.0.0"), "a failed look takes away no news");
        let snap = act(&mut e, Act::LatestRelease { tag: format!("v{CURRENT}") }, t + WAIT + Duration::from_secs(5));
        assert_eq!(snap.update_check, Some("current"), "the late answer sets it");
        assert_eq!(snap.update, None);
        // A later daily answer sets it too.
        let day = t + UPDATE_EVERY + Duration::from_secs(60);
        assert!(e.update(Input::default(), day).check_update.is_some());
        assert_eq!(act(&mut e, Act::LatestRelease { tag: "v99.1.0".into() }, day).update_check, Some("newer"));
    }

    #[test]
    fn the_days_turn_waits_behind_a_look_that_is_out() {
        let now = Instant::now();
        let h = home("daily-behind");
        onboarded(&h, "");
        let mut e = live(&h, true, now);
        assert!(e.update(Input::default(), now).check_update.is_some(), "the first look");
        // The answer puts the next day's look a day away.
        act(&mut e, Act::LatestRelease { tag: format!("v{CURRENT}") }, now);
        // Check Now ten seconds before the day's look falls due; no answer comes.
        let asked = now + UPDATE_EVERY - Duration::from_secs(10);
        let snap = act(&mut e, Act::CheckUpdateNow, asked);
        assert_eq!(snap.check_update.as_deref(), Some(update::LATEST), "the look the person asked for");
        // From just before the due time to the end of the wait, no second address and no busy loop.
        for secs in 1..30 {
            let snap = e.update(Input::default(), asked + Duration::from_secs(secs));
            assert_eq!(snap.check_update, None, "{secs}s: one look is out");
            assert_eq!(snap.update_check, Some("checking"), "{secs}s");
            let ms = snap.next_wake_ms.expect("a wake");
            assert!(ms >= 100, "{secs}s: the due day's look must not make the engine wake at once: {ms}");
        }
        // Once the wait is over the day's look, long due, is asked for.
        let snap = e.update(Input::default(), asked + WAIT);
        assert_eq!(snap.check_update.as_deref(), Some(update::LATEST));
    }

    #[test]
    fn one_look_at_a_time_serves_both() {
        let now = Instant::now();
        let h = home("one-look");
        onboarded(&h, "");
        let mut e = live(&h, true, now);
        assert!(e.update(Input::default(), now).check_update.is_some(), "the day's look");
        let t = now + Duration::from_secs(5);
        let snap = act(&mut e, Act::CheckUpdateNow, t);
        assert_eq!((snap.check_update, snap.update_check), (None, Some("checking")));
        // Pressed again while checking: nothing more.
        let snap = act(&mut e, Act::CheckUpdateNow, t + Duration::from_secs(1));
        assert_eq!((snap.check_update, snap.update_check), (None, Some("checking")));
        let snap = act(&mut e, Act::LatestRelease { tag: "v99.0.0".into() }, t + Duration::from_secs(2));
        assert_eq!(snap.update_check, Some("newer"));
        assert_eq!(card(&snap), Some(true));
        // The look is in: the next press asks again.
        assert!(act(&mut e, Act::CheckUpdateNow, t + Duration::from_secs(3)).check_update.is_some());
    }

    #[test]
    fn a_look_out_with_no_answer_for_thirty_seconds_no_longer_holds_back_check_now() {
        let now = Instant::now();
        let h = home("stale-look");
        onboarded(&h, "");
        let mut e = live(&h, true, now);
        assert!(e.update(Input::default(), now).check_update.is_some());
        let snap = act(&mut e, Act::CheckUpdateNow, now + WAIT + Duration::from_secs(1));
        assert!(snap.check_update.is_some());
    }

    #[test]
    fn the_update_picture_is_calm_with_a_made_up_newer_version_and_asks_nothing() {
        let config = Config { mode: "demo".into(), demo: "update".into(), greet: false };
        let mut e = Engine::start(&config, Arc::new(|| {})).unwrap();
        let now = Instant::now();
        let snap = e.update(Input::default(), now);
        let calm = demo_store_calm(now);
        assert_eq!(snap.sessions.len(), calm.sessions.len());
        let note = snap.update.clone().expect("news");
        assert!(note.card);
        assert_eq!((note.current.as_str(), note.url.as_str()), (CURRENT, update::PAGE));
        assert!(update::newer(&note.version, CURRENT).is_some(), "{} is newer", note.version);
        assert_eq!(snap.check_update, None);
        assert_eq!(act(&mut e, Act::CheckUpdateNow, now).check_update, None);
        assert!(!e.live, "a demo reads and writes nothing");
    }

    // ------------------------------------------------------------------
    // Installing from the app (ST8.9 to ST8.14)
    // ------------------------------------------------------------------

    const ARCHIVE: &str = "https://github.com/bryan-inagaki/code-alert/releases/download/v99.0.0/Code-Alert-99.0.0.zip";

    fn note(snap: &Snapshot) -> &UpdateNote {
        snap.update.as_ref().expect("news")
    }

    fn state(snap: &Snapshot) -> &'static str {
        note(snap).state
    }

    /// A person's live engine that knows of 99.0.0 and was told by Swift that it can install.
    fn able(now: Instant) -> Engine {
        let mut e = told("99.0.0", "", now);
        assert!(act(&mut e, Act::Updater { able: true }, now).update.unwrap().install);
        e
    }

    fn install(e: &mut Engine, now: Instant) -> Snapshot {
        act(e, Act::UpdateInstall { version: "99.0.0".into() }, now)
    }

    /// What Swift reports for a feed whose two versions agree.
    fn found(e: &mut Engine, version: &str, url: &str, now: Instant) -> Snapshot {
        found_build(e, version, version, url, now)
    }

    fn found_build(e: &mut Engine, version: &str, build: &str, url: &str, now: Instant) -> Snapshot {
        let id = e.install_id;
        act(e, Act::UpdateFound { id, version: version.into(), build: build.into(), url: url.into() }, now)
    }

    fn progress(e: &mut Engine, state: &str, part: Option<f64>, now: Instant) -> Snapshot {
        let id = e.install_id;
        act(e, Act::UpdateProgress { id, state: state.into(), part }, now)
    }

    /// An engine with 99.0.0 fetched, checked and ready to replace this copy at `now`.
    fn ready(now: Instant) -> Engine {
        let mut e = able(now);
        install(&mut e, now);
        assert!(found(&mut e, "99.0.0", ARCHIVE, now).download_update);
        progress(&mut e, "ready", None, now);
        assert_eq!(e.install, Install::Ready { relaunched: None });
        e
    }

    #[test]
    fn install_is_offered_only_where_a_person_started_the_copy_and_swift_said_it_can() {
        let now = Instant::now();
        let mut e = told("99.0.0", "", now);
        assert!(!note(&e.update(Input::default(), now)).install, "before any updater report");
        assert!(!note(&act(&mut e, Act::Updater { able: false }, now)).install);
        assert!(note(&act(&mut e, Act::Updater { able: true }, now)).install);
        // A live copy nobody started: whatever is reported.
        let mut recording = live(&home("install-recording"), false, now);
        recording.update = Some("99.0.0".into());
        assert!(!note(&act(&mut recording, Act::Updater { able: true }, now)).install);
        assert_eq!(install(&mut recording, now).fetch_update, None);
        // A demo: whatever is reported.
        let config = Config { mode: "demo".into(), demo: "calm".into(), greet: false };
        let mut demo = Engine::start(&config, Arc::new(|| {})).unwrap();
        demo.update = Some("99.0.0".into());
        assert!(!note(&act(&mut demo, Act::Updater { able: true }, now)).install);
    }

    #[test]
    fn the_click_asks_for_the_fixed_feed_once_with_a_new_id_each_time() {
        let now = Instant::now();
        let mut e = able(now);
        let snap = install(&mut e, now);
        assert_eq!(state(&snap), "downloading");
        assert_eq!(snap.fetch_update, Some(FetchUpdate { url: update::FEED.into(), id: 1 }));
        assert_eq!(update::FEED, "https://github.com/bryan-inagaki/code-alert/releases/latest/download/appcast.xml");
        assert_eq!(e.update(Input::default(), now).fetch_update, None, "once");
        assert!(act(&mut e, Act::UpdateCancel, now).cancel_update);
        let snap = install(&mut e, now + Duration::from_secs(1));
        assert_eq!(snap.fetch_update, Some(FetchUpdate { url: update::FEED.into(), id: 2 }), "a second install in the same run");
    }

    #[test]
    fn the_click_does_nothing_unless_it_is_for_the_known_version_and_this_copy_can_install_and_is_idle() {
        let now = Instant::now();
        let mut e = able(now);
        let snap = act(&mut e, Act::UpdateInstall { version: "98.0.0".into() }, now);
        assert_eq!((snap.fetch_update.clone(), state(&snap)), (None, "idle"), "another version");
        let mut e = told("99.0.0", "", now);
        let snap = install(&mut e, now);
        assert_eq!((snap.fetch_update.clone(), state(&snap)), (None, "idle"), "install false");
        // Downloading, ready or failed: nothing more.
        let mut e = able(now);
        install(&mut e, now);
        assert_eq!(install(&mut e, now).fetch_update, None, "downloading");
        let mut e = ready(now);
        assert_eq!(install(&mut e, now).fetch_update, None, "ready");
        let mut e = able(now);
        install(&mut e, now);
        progress(&mut e, "failed", None, now);
        let snap = install(&mut e, now);
        assert_eq!((snap.fetch_update.clone(), state(&snap)), (None, "failed"));
    }

    #[test]
    fn the_click_works_with_the_switch_off_and_the_version_put_off() {
        let now = Instant::now();
        let mut e = told("99.0.0", "99.0.0", now);
        let mut s = e.settings.clone();
        s.check_for_updates = false;
        act(&mut e, Act::SetSettings { settings: Box::new(s) }, now);
        assert_eq!(card(&act(&mut e, Act::Updater { able: true }, now)), Some(false));
        let snap = install(&mut e, now);
        assert!(snap.fetch_update.is_some());
        assert_eq!(state(&snap), "downloading");
        assert_eq!(card(&snap), Some(true), "the notice shows the install");
    }

    #[test]
    fn what_the_feed_offers_is_let_through_only_for_the_clicked_version_from_this_projects_releases() {
        let now = Instant::now();
        let mut e = able(now);
        install(&mut e, now);
        let snap = found(&mut e, "99.0.0", ARCHIVE, now);
        assert!(snap.download_update);
        assert_eq!(state(&snap), "downloading");
        assert!(!e.update(Input::default(), now).download_update, "once");
        let long = format!("{}{}", update::ARCHIVES, "a".repeat(301 - update::ARCHIVES.len()));
        let refused = [
            ("99.0.1", ARCHIVE.to_string()),
            ("v99.0.0", ARCHIVE.to_string()),
            ("99.0.0", "https://example.com/bryan-inagaki/code-alert/releases/download/v99.0.0/a.zip".to_string()),
            ("99.0.0", ARCHIVE.replace("https:", "http:")),
            ("99.0.0", ARCHIVE.replace("github.com", "github.com.evil.example")),
            ("99.0.0", ARCHIVE.replace("code-alert", "other-repo")),
            ("99.0.0", ARCHIVE.replace("v99.0.0/", "v99.0.0@evil.example/")),
            ("99.0.0", ARCHIVE.replace("v99.0.0/", "../../x/")),
            ("99.0.0", ARCHIVE.replace("v99.0.0/", "%2e%2e/")),
            ("99.0.0", ARCHIVE.replace("v99.0.0/", "v99.0.0\\")),
            ("99.0.0", ARCHIVE.replace("Code-Alert-", "Code Alert ")),
            ("99.0.0", ARCHIVE.replace("Code-Alert-", "Code\u{1}Alert-")),
            ("99.0.0", long),
        ];
        for (version, url) in refused {
            let mut e = able(now);
            install(&mut e, now);
            let snap = found(&mut e, version, &url, now);
            assert!(!snap.download_update, "{version} {url:?}");
            assert!(snap.cancel_update, "{version} {url:?}");
            assert_eq!(state(&snap), "failed", "{version} {url:?}");
            assert!(!note(&snap).install, "{version} {url:?}");
        }
    }

    #[test]
    fn the_version_sparkle_compares_must_also_be_the_clicked_one() {
        let now = Instant::now();
        for build in ["99.0.1", "100", "", "98.0.0", "99.0.0 "] {
            let mut e = able(now);
            install(&mut e, now);
            let snap = found_build(&mut e, "99.0.0", build, ARCHIVE, now);
            assert!(!snap.download_update, "{build:?}");
            assert!(snap.cancel_update, "{build:?}");
            assert_eq!(state(&snap), "failed", "{build:?}");
        }
        // The other way round: a matching build with another shown version.
        let mut e = able(now);
        install(&mut e, now);
        assert_eq!(state(&found_build(&mut e, "99.0.1", "99.0.0", ARCHIVE, now)), "failed");
    }

    #[test]
    fn a_second_report_of_what_the_feed_offers_for_the_same_install_is_ignored() {
        let now = Instant::now();
        let mut e = able(now);
        install(&mut e, now);
        assert!(found(&mut e, "99.0.0", ARCHIVE, now).download_update);
        for (version, url) in [("99.0.0", ARCHIVE), ("99.0.1", ARCHIVE), ("99.0.0", "https://example.com/a.zip")] {
            let snap = found(&mut e, version, url, now);
            assert_eq!((snap.download_update, snap.cancel_update, state(&snap)), (false, false, "downloading"), "{version} {url}");
        }
    }

    #[test]
    fn a_report_for_another_install_or_out_of_turn_changes_nothing() {
        let now = Instant::now();
        let mut e = able(now);
        install(&mut e, now);
        let snap = act(&mut e, Act::UpdateFound { id: 2, version: "99.0.0".into(), build: "99.0.0".into(), url: ARCHIVE.into() }, now);
        assert!(!snap.download_update);
        let snap = act(&mut e, Act::UpdateProgress { id: 0, state: "failed".into(), part: None }, now);
        assert_eq!(state(&snap), "downloading");
        let snap = act(&mut e, Act::UpdateProgress { id: 2, state: "ready".into(), part: None }, now);
        assert_eq!(state(&snap), "downloading");
        // Idle: before any install, and after a cancel.
        let mut e = able(now);
        for a in [
            Act::UpdateFound { id: 0, version: "99.0.0".into(), build: "99.0.0".into(), url: ARCHIVE.into() },
            Act::UpdateProgress { id: 0, state: "ready".into(), part: None },
            Act::UpdateProgress { id: 0, state: "failed".into(), part: None },
        ] {
            let snap = act(&mut e, a, now);
            assert_eq!((state(&snap), snap.download_update, snap.cancel_update), ("idle", false, false));
        }
        install(&mut e, now);
        act(&mut e, Act::UpdateCancel, now);
        assert_eq!(state(&found(&mut e, "99.0.0", ARCHIVE, now)), "idle");
        assert_eq!(state(&progress(&mut e, "failed", None, now)), "idle");
        // Failed.
        let mut e = able(now);
        install(&mut e, now);
        progress(&mut e, "failed", None, now);
        let snap = found(&mut e, "99.0.0", ARCHIVE, now);
        assert_eq!((state(&snap), snap.download_update, snap.cancel_update), ("failed", false, false));
        let snap = progress(&mut e, "ready", None, now);
        assert_eq!((state(&snap), snap.relaunch_update), ("failed", false));
    }

    #[test]
    fn ready_comes_only_after_the_archive_was_let_through() {
        let now = Instant::now();
        let mut e = able(now);
        install(&mut e, now);
        assert_eq!(state(&progress(&mut e, "ready", None, now)), "downloading");
    }

    #[test]
    fn the_download_shows_how_far_it_is() {
        let now = Instant::now();
        let mut e = able(now);
        install(&mut e, now);
        found(&mut e, "99.0.0", ARCHIVE, now);
        let snap = progress(&mut e, "downloading", Some(40.0), now);
        assert_eq!((state(&snap), note(&snap).part), ("downloading", Some(40)));
        for odd in [Some(100.5), Some(250.0), Some(-1.0), Some(f64::NAN), None] {
            assert_eq!(note(&progress(&mut e, "downloading", odd, now)).part, None, "{odd:?}");
        }
        assert_eq!(note(&progress(&mut e, "downloading", Some(100.0), now)).part, Some(100));
        assert_eq!(note(&progress(&mut e, "ready", None, now)).part, None, "only while downloading");
    }

    #[test]
    fn the_relaunch_waits_for_five_calm_seconds() {
        let now = Instant::now();
        // Calm for longer than five seconds before ready: at once.
        let mut e = able(now);
        let t = now + Duration::from_secs(10);
        install(&mut e, t);
        found(&mut e, "99.0.0", ARCHIVE, t);
        let snap = progress(&mut e, "ready", None, t);
        assert!(snap.relaunch_update);
        assert_eq!(state(&snap), "ready");
        assert!(!e.update(Input::default(), t + Duration::from_secs(1)).relaunch_update, "once");
        // Ready at once after the engine started: five seconds later.
        let mut e = ready(now);
        let snap = e.update(Input::default(), now + Duration::from_secs(4));
        assert!(!snap.relaunch_update);
        assert!(snap.next_wake_ms.is_some_and(|ms| ms <= 1_000), "{:?}", snap.next_wake_ms);
        assert!(e.update(Input::default(), now + Duration::from_secs(5)).relaunch_update);
    }

    #[test]
    fn a_waiting_request_real_or_sample_holds_the_relaunch_and_starts_the_five_seconds_again() {
        let now = Instant::now();
        // A real request at four seconds.
        let mut e = ready(now);
        approval(&mut e.store, "s1", now + Duration::from_secs(4));
        let snap = e.update(Input::default(), now + Duration::from_secs(4));
        assert!(!snap.relaunch_update);
        assert_eq!(card(&snap), Some(false), "a waiting request has the whole panel");
        assert!(!e.update(Input::default(), now + Duration::from_secs(30)).relaunch_update, "held while it waits");
        e.store.sessions.iter_mut().for_each(|s| s.pending = None);
        let answered = now + Duration::from_secs(31);
        assert!(!e.update(Input::default(), answered).relaunch_update);
        assert!(!e.update(Input::default(), answered + Duration::from_millis(4_900)).relaunch_update);
        assert!(e.update(Input::default(), answered + Duration::from_secs(5)).relaunch_update);
        // Sample requests hold it too, until cleared.
        let mut e = ready(now);
        act(&mut e, Act::ShowSamples, now + Duration::from_secs(4));
        assert!(!e.update(Input::default(), now + Duration::from_secs(20)).relaunch_update);
        let cleared = now + Duration::from_secs(21);
        assert!(!act(&mut e, Act::ClearSamples, cleared).relaunch_update);
        assert!(e.update(Input::default(), cleared + Duration::from_secs(5)).relaunch_update);
    }

    #[test]
    fn setup_does_not_hold_the_relaunch() {
        let now = Instant::now();
        let mut e = ready(now);
        act(&mut e, Act::SetupAgain, now);
        e.set_step(Some(TOUR_STEP), now);
        if let Some(mut tour) = e.tour {
            e.enter_tour_part(&mut tour, TourPart::Asks, now);
            e.tour = Some(tour);
        }
        assert!(e.setup_running());
        assert!(e.store.sessions.iter().any(|s| s.sample && s.key == TOUR_KEY && s.pending.is_some()), "the tour asks");
        let snap = e.update(Input::default(), now + Duration::from_secs(5));
        assert!(snap.relaunch_update);
        assert_eq!(card(&snap), Some(false), "no notice while setup runs");
    }

    #[test]
    fn cancel_stops_the_updater_once_and_the_person_can_install_again() {
        let now = Instant::now();
        let mut e = able(now);
        install(&mut e, now);
        let snap = act(&mut e, Act::UpdateCancel, now);
        assert!(snap.cancel_update);
        assert_eq!(state(&snap), "idle");
        assert!(note(&snap).install);
        assert!(!e.update(Input::default(), now).cancel_update, "once");
        assert!(install(&mut e, now).fetch_update.is_some(), "installs again");
        // Ready.
        let mut e = ready(now);
        let snap = act(&mut e, Act::UpdateCancel, now + Duration::from_secs(1));
        assert_eq!((snap.cancel_update, snap.relaunch_update, state(&snap)), (true, false, "idle"));
        assert!(!e.update(Input::default(), now + Duration::from_secs(10)).relaunch_update, "no relaunch after a cancel");
        // Idle or failed: nothing.
        let mut e = able(now);
        assert!(!act(&mut e, Act::UpdateCancel, now).cancel_update);
        install(&mut e, now);
        progress(&mut e, "failed", None, now);
        let snap = act(&mut e, Act::UpdateCancel, now);
        assert_eq!((snap.cancel_update, state(&snap)), (false, "failed"));
    }

    #[test]
    fn cancel_does_nothing_once_the_word_to_relaunch_was_given() {
        let now = Instant::now();
        let mut e = ready(now);
        let relaunched = now + Duration::from_secs(5);
        assert!(e.update(Input::default(), relaunched).relaunch_update);
        let snap = act(&mut e, Act::UpdateCancel, relaunched + Duration::from_secs(1));
        assert_eq!((snap.cancel_update, state(&snap)), (false, "ready"));
        assert_eq!(e.install, Install::Ready { relaunched: Some(relaunched) });
        // The sixty seconds after the word still fail it, with cancel_update.
        let t = relaunched + Duration::from_secs(60);
        let snap = e.update(Input::default(), t);
        assert_failed(&mut e, snap, t, "no relaunch after a refused cancel");
    }

    #[test]
    fn check_now_during_an_install_does_nothing_when_no_look_is_out() {
        let now = Instant::now();
        let mut e = able(now);
        // The first look was answered by `told`; none is out.
        install(&mut e, now);
        let snap = act(&mut e, Act::CheckUpdateNow, now + Duration::from_secs(1));
        assert_eq!((snap.check_update.clone(), snap.update_check), (None, None));
        found(&mut e, "99.0.0", ARCHIVE, now + Duration::from_secs(2));
        progress(&mut e, "ready", None, now + Duration::from_secs(2));
        approval(&mut e.store, "s1", now + Duration::from_secs(2));
        let snap = act(&mut e, Act::CheckUpdateNow, now + Duration::from_secs(3));
        assert_eq!((snap.check_update.clone(), snap.update_check, state(&snap)), (None, None, "ready"));
    }

    /// The install failed in `e`: `failed`, `cancel_update` once, and `install` false for the rest
    /// of the run, also after a new report from Swift.
    fn assert_failed(e: &mut Engine, snap: Snapshot, now: Instant, why: &str) {
        assert_eq!(state(&snap), "failed", "{why}");
        assert!(snap.cancel_update, "{why}");
        assert!(!snap.relaunch_update && !snap.download_update, "{why}");
        assert!(!note(&snap).install, "{why}");
        assert!(!e.update(Input::default(), now).cancel_update, "{why}: once");
        let snap = act(e, Act::Updater { able: true }, now);
        assert!(!note(&snap).install, "{why}: also after a new updater report");
        assert_eq!(install(e, now).fetch_update, None, "{why}");
    }

    #[test]
    fn a_failure_a_silent_download_and_a_relaunch_that_did_not_happen_each_fail_the_install() {
        let now = Instant::now();
        // Swift says it failed.
        let mut e = able(now);
        install(&mut e, now);
        let snap = progress(&mut e, "failed", None, now);
        assert_failed(&mut e, snap, now, "reported");
        // Ready, then failed.
        let mut e = ready(now);
        let snap = progress(&mut e, "failed", None, now);
        assert_failed(&mut e, snap, now, "failed when ready");
        // Sixty seconds of downloading with no report of the current install.
        let mut e = able(now);
        install(&mut e, now);
        let snap = e.update(Input::default(), now + Duration::from_secs(50));
        assert!(snap.next_wake_ms.is_some_and(|ms| ms <= 10_000), "{:?}", snap.next_wake_ms);
        assert_eq!(state(&snap), "downloading");
        // A report of the current install starts the wait again; one of another does not.
        found(&mut e, "99.0.0", ARCHIVE, now + Duration::from_secs(50));
        act(&mut e, Act::UpdateProgress { id: 9, state: "downloading".into(), part: Some(1.0) }, now + Duration::from_secs(100));
        assert_eq!(state(&e.update(Input::default(), now + Duration::from_secs(109))), "downloading");
        let t = now + Duration::from_secs(110);
        let snap = e.update(Input::default(), t);
        assert_failed(&mut e, snap, t, "silent");
        // Sixty seconds after the word to relaunch, this copy still runs.
        let mut e = ready(now);
        let relaunched = now + Duration::from_secs(5);
        assert!(e.update(Input::default(), relaunched).relaunch_update);
        let snap = e.update(Input::default(), relaunched + Duration::from_secs(55));
        assert!(snap.next_wake_ms.is_some_and(|ms| ms <= 5_000), "{:?}", snap.next_wake_ms);
        assert_eq!(state(&snap), "ready");
        let t = relaunched + Duration::from_secs(60);
        let snap = e.update(Input::default(), t);
        assert_failed(&mut e, snap, t, "no relaunch");
    }

    #[test]
    fn while_installing_the_news_is_held_and_no_look_is_asked_for() {
        let now = Instant::now();
        let h = home("held");
        Settings { onboarded: true, update_skipped: "99.0.0".into(), check_for_updates: false, ..Default::default() }.save(&paths::settings_path(&h));
        let mut e = live(&h, true, now);
        let snap = act(&mut e, Act::CheckUpdateNow, now);
        assert!(snap.check_update.is_some());
        act(&mut e, Act::LatestRelease { tag: "v99.0.0".into() }, now);
        act(&mut e, Act::Updater { able: true }, now);
        assert_eq!(card(&e.update(Input::default(), now)), Some(false), "switched off and put off");
        // A look the person asked for, still out, then the click.
        act(&mut e, Act::CheckUpdateNow, now + Duration::from_secs(1));
        let snap = install(&mut e, now + Duration::from_secs(2));
        assert_eq!(card(&snap), Some(true), "shown while installing, whatever the switch and Later say");
        assert_eq!(snap.update_check, Some("checking"));
        for (i, tag) in ["v99.1.0", "v0.0.1", "v99.0.0", "", "junk"].into_iter().enumerate() {
            let t = now + Duration::from_secs(3 + i as u64);
            let snap = act(&mut e, Act::LatestRelease { tag: tag.into() }, t);
            assert_eq!(note(&snap).version, "99.0.0", "{tag:?}");
            assert_eq!(snap.update_check, Some("checking"), "{tag:?}");
            let snap = act(&mut e, Act::CheckUpdateNow, t);
            assert_eq!(snap.check_update, None, "{tag:?}: Check Now does nothing");
        }
        // Later does nothing.
        let mut e = able(now);
        install(&mut e, now);
        act(&mut e, Act::UpdateLater { version: "99.0.0".into() }, now);
        assert_eq!(e.settings.update_skipped, "");
        // The day's turn is not asked for, from downloading to ready.
        let mut e = able(now);
        let mut t = now;
        install(&mut e, t);
        found(&mut e, "99.0.0", ARCHIVE, t);
        let day = now + UPDATE_EVERY + Duration::from_secs(60);
        while t < day {
            t += Duration::from_secs(50);
            let snap = progress(&mut e, "downloading", Some(10.0), t);
            assert_eq!(snap.check_update, None);
            assert!(snap.next_wake_ms.is_some_and(|ms| ms >= 100), "no busy wake for an overdue look");
        }
        // Held by a waiting request, so ready lasts.
        approval(&mut e.store, "s1", t);
        progress(&mut e, "ready", None, t);
        let snap = e.update(Input::default(), t + Duration::from_secs(1));
        assert_eq!((snap.check_update.clone(), state(&snap), card(&snap)), (None, "ready", Some(false)));
        // After a cancel the day's look, long due, goes out.
        assert!(act(&mut e, Act::UpdateCancel, t + Duration::from_secs(2)).check_update.is_some());
    }

    #[test]
    fn the_install_pictures_show_their_state_and_ask_nothing() {
        let now = Instant::now();
        for (name, install, state, part) in [("update", true, "idle", None), ("update-installing", true, "downloading", Some(40)), ("update-failed", false, "failed", None)] {
            let config = Config { mode: "demo".into(), demo: name.into(), greet: false };
            let mut e = Engine::start(&config, Arc::new(|| {})).unwrap();
            let snap = e.update(Input::default(), now);
            assert_eq!(snap.sessions.len(), demo_store_calm(now).sessions.len(), "{name}");
            let n = note(&snap).clone();
            assert!(n.card, "{name}");
            assert!(update::newer(&n.version, CURRENT).is_some(), "{name}");
            assert_eq!((n.install, n.state, n.part), (install, state, part), "{name}");
            // Held open for an hour: nothing times out, nothing is asked of the network or the updater.
            for a in [Act::UpdateInstall { version: n.version.clone() }, Act::CheckUpdateNow, Act::UpdateCancel] {
                let snap = act(&mut e, a, now + Duration::from_secs(3600));
                assert_eq!((snap.check_update.clone(), snap.fetch_update.clone(), snap.cancel_update, snap.download_update, snap.relaunch_update), (None, None, false, false, false), "{name}");
                assert_eq!((note(&snap).state, note(&snap).part), (state, part), "{name}");
            }
            // Reports from an updater are ignored: a demo never starts one.
            for a in [
                Act::UpdateFound { id: e.install_id, version: n.version.clone(), build: n.version.clone(), url: ARCHIVE.into() },
                Act::UpdateProgress { id: e.install_id, state: "ready".into(), part: None },
                Act::UpdateProgress { id: e.install_id, state: "failed".into(), part: None },
                Act::UpdateProgress { id: e.install_id, state: "downloading".into(), part: Some(90.0) },
            ] {
                let snap = act(&mut e, a, now + Duration::from_secs(3600));
                assert_eq!((snap.cancel_update, snap.download_update, snap.relaunch_update), (false, false, false), "{name}");
                assert_eq!((note(&snap).state, note(&snap).part), (state, part), "{name}");
            }
        }
    }
}
