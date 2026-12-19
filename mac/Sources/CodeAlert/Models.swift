// What the Rust core says should be on screen (app/src/engine.rs, `Snapshot`), and the person's
// preferences. Property names match the JSON exactly.

import Foundation

struct SesId: Codable, Hashable {
    var key: String
    var sample: Bool

    var json: [String: Any] { ["key": key, "sample": sample] }
}

struct ReqId: Codable, Hashable {
    var key: String
    var sample: Bool
    var conn: UInt64

    var json: [String: Any] { ["key": key, "sample": sample, "conn": NSNumber(value: conn)] }
    var session: SesId { SesId(key: key, sample: sample) }
}

/// How a creature looks. `since` counts from when the snapshot was made.
struct Wave: Codable, Equatable {
    var phase: UInt8
    var since: Float
    var long: Bool
    var unread: Bool
    /// Subagents beside it: seconds since each split off, and since it came back (-1 while it runs).
    var kids: [[Float]]
    /// The colour it works in, so sessions can be told apart. Other states keep their own colours.
    var tint: [Int]
    /// At work, but nothing heard from it for longer than the person allows.
    var stalled = false
}

/// One mark in the closed pill: a session, or several that share it.
struct Mark: Codable, Equatable {
    var wave: Wave
    /// How many sessions it stands for when that is more than one, else 0.
    var more: Int
}

struct Tag: Codable, Equatable {
    var text: String
    var color: [Int]
    var plain: Bool
}

struct Line: Codable, Equatable {
    var text: String
    var color: [Int]
    var rows: Int
}

struct SubRow: Codable, Equatable {
    var name: String
    var state: String
    var who: String
    var over: Bool
    var waiting: Bool
    var activity: String?
    var wave: Wave
}

struct Subs: Codable, Equatable {
    var count: Int
    var dark: Bool
    var rows: [SubRow]
    var more: String?
    /// How many are running and how many are done, in words.
    var summary: String
}

struct SuggestionView: Codable, Equatable {
    var words: String
    var saved: String?
    /// "narrow", "broad" or "not_sendable".
    var kind: String
    var ticked: Bool
}

struct ChoiceView: Codable, Equatable {
    var label: String
    var description: String
}

struct QuestionView: Codable, Equatable {
    var text: String
    var header: String
    var multi: Bool
    var choices: [ChoiceView]
}

struct PendingView: Codable, Equatable {
    var req: ReqId
    /// "approval", "question" or "plan".
    var ask: String
    var agent: String
    var heading: String
    var detail: String
    var too_large: Bool
    var not_shown: Int
    var cut_note: String
    var read: Bool
    var can_always: Bool
    var suggestions: [SuggestionView]
    var questions: [QuestionView]
    var plan: String
    var queued: Int
}

struct Card: Codable, Equatable, Identifiable {
    var id: SesId
    var full: Bool
    var needs: Bool
    var wave: Wave
    var project: String?
    var worktree: String?
    var name: String
    var tags: [Tag]
    var age: String?
    var prompt: String?
    var line: Line?
    var tip: String?
    var subs: Subs?
    var pending: PendingView?
    var attention: Bool
}

/// The session the pill names on its left.
struct PillName: Codable, Equatable {
    /// The agent's id, such as "claude".
    var agent: String
    var badge: String
    var badge_color: [Int]
    var text: String
    /// Why it is named among several ("asks", "failed"), or nothing.
    var verb: String
    var verb_color: [Int]
}

/// The closed pill: what it shows depends on how many sessions there are, its size does not.
struct Pill: Codable, Equatable {
    var name: PillName?
    /// What the left says when no session is named.
    var words: String
    var words_color: [Int]
    var marks: [Mark]
    /// With a single session, what it is doing.
    var status: String
    var status_color: [Int]
    /// The left shows the app's own mark in place of words.
    var logo: Bool
}

struct UpdateNote: Codable, Equatable {
    var version: String
    /// This copy's own version.
    var current: String
    var url: String
    /// Show the update notice at the bottom of the open panel (Shell MA18).
    var card: Bool
    /// This copy can install it itself: the button reads "Install" (Settings ST8.9).
    var install: Bool
    /// "idle", "downloading", "ready" or "failed" (Settings ST8.12).
    var state: String
    /// How far the download is, 0 to 100, while downloading and the size is known.
    var part: Int?
}

/// The word to have the updater read the feed at `url`, for the install `id` (Settings ST8.10).
struct FetchUpdate: Codable, Equatable {
    var url: String
    var id: UInt64
}

struct EmptyState: Codable, Equatable {
    var connect: Bool
    var found: [String]
}

/// One moment on setup's `sounds` step.
struct SetupMoment: Codable, Equatable {
    var moment: String
    var label: String
    /// The sound now set for it.
    var sound: String
    /// What the sound means, when it is one of the app's own.
    var meaning: String?
}

/// The guided setup while it runs (engine.rs `SetupView`; Panel PN14.3). Each step's own data is
/// there only on that step.
struct SetupInfo: Codable, Equatable {
    /// "welcome", "connect", "sounds", "behaviour" or "tour".
    var step: String
    /// Its number, from 1, and how many steps there are.
    var number: Int
    var count: Int
    /// A real request waits on a card: setup is one line above the list (PN14.8).
    var aside: Bool
    /// `connect`: every agent found, as Settings lists them.
    var agents: [AgentRow]?
    /// `connect` with no agent found: the agents Code Alert works with.
    var supported: [String]?
    /// `sounds`.
    var moments: [SetupMoment]?
    var sounds_on: Bool?
    var volume: Double?
    /// `behaviour`.
    var expand_for_attention: Bool?
    var expand_when_done: Bool?
    /// `tour`: the part it is at, and that part's caption.
    var part: String?
    var caption: String?
}

struct AgentRow: Codable, Equatable, Identifiable {
    var id: String
    var name: String
    var badge: String
    var color: [Int]
    /// "missing", "installed", "partial" or "broken".
    var status: String
    var detail: String?
    var file: String
    var can: String
    var checked: Bool
    var note: String?
}

struct AgentsView: Codable, Equatable {
    var found: [AgentRow]
    var absent: [String]
    var not_yet: [String]
    var note: String?
    var launcher: String
    var files: [[String]]
    var version: String
    var sound_moments: [[String]]
    var own_sounds: [String]
    var system_sounds: [String]
    var custom_sounds: [String]
    var sounds_dir: String
}

struct PlaySound: Codable, Equatable {
    var path: String
    var volume: Double
}

/// The person's preferences, as kept in ~/.code-alert/settings.json (app/src/settings.rs).
struct Settings: Codable, Equatable {
    var onboarded: Bool
    /// The version whose notice was put off with "Later". Only the engine changes it.
    var update_skipped: String
    var expand_on_hover: Bool
    var hover_delay: Double
    var collapse_on_leave: Bool
    var expand_for_attention: Bool
    var expand_when_done: Bool
    var done_dwell: Double
    var smart_suppression: Bool
    var hide_when_idle: Bool
    var max_width: Double
    var max_height: Double
    var notch_width_adjust: Double
    var notch_height_adjust: Double
    var text_size: Double
    /// "Show the project" (saved under an older name).
    var title_project: Bool
    /// "Show the AI model" (saved under an older name).
    var model_tag: Bool
    var show_subagents: Bool
    var click_to_jump: Bool
    var idle_cleanup_minutes: Int
    var reminder_minutes: Int
    var stall_minutes: Int
    var long_task_minutes: Int
    var sounds_on: Bool
    var volume: Double
    var sounds: [String: String]
    var sound_set: Int
    var working_loop: Bool
    var quiet_hours: Bool
    var quiet_from: Int
    var quiet_until: Int
    var managed_agents: [String]
    var auto_repair: Bool
    var cursor_answers: Bool
    var native_approvals: Bool
    var shortcuts_on: Bool
    var check_for_updates: Bool
}

struct Snapshot: Codable, Equatable {
    var live: Bool
    var open: Bool
    var hidden: Bool
    var has_content: Bool
    var still: Bool
    var pill_w: Double
    var pill_h: Double
    var middle_w: Double
    var has_notch: Bool
    var summary: String
    var summary_need: Bool
    var pill: Pill?
    var empty: EmptyState?
    /// The guided setup, while it runs; absent otherwise.
    var setup: SetupInfo?
    var sessions: [Card]
    var flash: ReqId?
    var hotkeys_base: Bool
    var hotkeys_answer: Bool
    var sounds: [PlaySound]
    /// The sound to repeat for as long as it is here (Settings ST4.7).
    var loop: PlaySound?
    var next_wake_ms: UInt64?
    var quit: Bool
    var show_settings: Bool
    /// Ask this address for the latest release now, once.
    var check_update: String?
    /// A newer version has been released.
    var update: UpdateNote?
    /// How the latest look went, from the first "Check Now" on: "checking", "failed", "newer" or "current".
    var update_check: String?
    /// The updater's words, each for one snapshot only (Shell MA19.3).
    var fetch_update: FetchUpdate?
    var download_update: Bool
    var cancel_update: Bool
    var relaunch_update: Bool
    var settings: Settings
    var agents: AgentsView
}

/// What the person has filled in on one request's card. It belongs to that request alone, so a
/// request that takes another's place starts afresh.
final class FormState: ObservableObject {
    @Published var feedback = ""
    @Published var feedbackOpen = false
    @Published var rememberOpen = false
    @Published var ticks: [Bool]
    @Published var step = 0
    @Published var picked: [[Int]]
    @Published var typed: [String]

    init(_ p: PendingView) {
        ticks = p.suggestions.map { $0.ticked && $0.kind != "not_sendable" }
        picked = p.questions.map { _ in [] }
        typed = p.questions.map { _ in "" }
    }
}
