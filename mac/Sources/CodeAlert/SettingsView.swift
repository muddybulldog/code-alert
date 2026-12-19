// The settings window: ordinary Mac controls over the preferences the core keeps.

import SwiftUI

struct SettingsView: View {
    @ObservedObject var model: AppModel
    @State var tab = "agents"

    var body: some View {
        TabView(selection: $tab) {
            AgentsTab(model: model).tabItem { Label("Agents", systemImage: "person.2") }.tag("agents")
            PanelTab(model: model).tabItem { Label("Panel", systemImage: "rectangle.topthird.inset.filled") }.tag("panel")
            SoundsTab(model: model).tabItem { Label("Sounds", systemImage: "speaker.wave.2") }.tag("sounds")
            ShortcutsTab(model: model).tabItem { Label("Shortcuts", systemImage: "keyboard") }.tag("shortcuts")
            AboutTab(model: model).tabItem { Label("About", systemImage: "info.circle") }.tag("about")
        }
        .padding(.top, 8)
        .frame(minWidth: 620, minHeight: 420)
    }
}

/// A switch with a label and an optional explanation.
private struct Switch: View {
    let label: String
    var help = ""
    @Binding var value: Bool

    var body: some View {
        Toggle(isOn: $value) {
            Text(label)
            if !help.isEmpty {
                Text(help)
            }
        }
    }
}

/// A slider with its value written beside it. It moves in steps of `step`.
private struct SliderRow: View {
    let label: String
    @Binding var value: Double
    let range: ClosedRange<Double>
    let step: Double
    var suffix = ""
    var digits = 0

    var body: some View {
        let stepped = Binding(get: { value }, set: { value = min(range.upperBound, max(range.lowerBound, ($0 / step).rounded() * step)) })
        LabeledContent(label) {
            HStack(spacing: 8) {
                Slider(value: stepped, in: range)
                    .frame(width: 220)
                    .accessibilityLabel(label)
                Text(String(format: "%.\(digits)f", value) + suffix)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .frame(width: 58, alignment: .trailing)
            }
        }
    }
}

private struct StatusChip: View {
    let status: String

    var body: some View {
        let (text, color): (String, Color) =
            switch status {
            case "installed": ("Connected", .green)
            case "partial": ("Needs repair", .orange)
            case "broken": ("Can't read settings", .red)
            default: ("Not connected", .secondary)
            }
        Text(text)
            .font(.caption)
            .foregroundStyle(color)
            .padding(.horizontal, 8)
            .padding(.vertical, 2)
            .background(Capsule().fill(color.opacity(0.14)))
    }
}

private struct AgentsTab: View {
    @ObservedObject var model: AppModel
    @State private var confirmRemove = false

    var body: some View {
        let agents = model.snap.agents
        Form {
            Section {
                Text("Code Alert learns what an agent is doing through a small hook entry in that agent's own settings. Connecting adds the entries (after saving a backup); disconnecting takes them out again and leaves everything else untouched.")
                    .foregroundStyle(.secondary)
            }
            Section("On this Mac") {
                if agents.found.isEmpty {
                    Text("No supported agent was found in your home folder yet.").foregroundStyle(.secondary)
                }
                ForEach(agents.found) { agent in
                    row(agent)
                }
                HStack {
                    if !agents.found.isEmpty {
                        Button("Connect All") { model.send("connect_all") }
                    }
                    Button("Remove Everything Code Alert Added…") { confirmRemove = true }
                    Spacer()
                }
                if let note = agents.note {
                    Text(note).font(.callout).foregroundStyle(.secondary)
                }
            }
            Section("Behaviour") {
                Switch(label: "Put hooks back when another tool removes them", help: "Checked every 20 seconds for connected agents; gives up after three repairs in ten minutes.", value: model.binding(\.auto_repair))
                Switch(label: "Leave approvals to the agent's own prompt", help: "The panel only points at a waiting approval; you answer it in the terminal.", value: model.binding(\.native_approvals))
                Switch(label: "Answer Cursor's command approvals in the panel", help: "Off: Cursor decides by its own rules and the panel only watches.", value: model.binding(\.cursor_answers))
            }
            Section("Also supported when installed") {
                Text(agents.absent.joined(separator: "  ·  ")).foregroundStyle(.secondary)
            }
            Section("Not in this version yet") {
                Text(agents.not_yet.joined(separator: "  ·  ")).foregroundStyle(.secondary)
                Text("Any other tool can report in by piping a JSON message to \(agents.launcher) --source <name> --event <EventName>.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .formStyle(.grouped)
        .confirmationDialog("Remove Code Alert's entries from every agent?", isPresented: $confirmRemove) {
            Button("Remove", role: .destructive) { model.send("remove_everything") }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Each agent's settings keep everything else. You can connect them again at any time.")
        }
    }

    private func row(_ agent: AgentRow) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Badge(letters: agent.badge, color: Color(agent.color), size: 26, agent: agent.id)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    Text(agent.name).fontWeight(.semibold)
                    StatusChip(status: agent.status)
                }
                Text("\(agent.file)  ·  \(agent.can)\(agent.checked ? "" : "  ·  layout not yet checked on a real install")")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                if let detail = agent.detail {
                    Text(detail).font(.caption).foregroundStyle(agent.status == "broken" ? .red : .orange)
                }
                if let note = agent.note {
                    Text(note).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 8)
            switch agent.status {
            case "installed":
                Button("Disconnect") { model.send(["t": "disconnect", "id": agent.id]) }
            case "partial":
                Button("Repair") { model.send(["t": "connect", "id": agent.id]) }
                Button("Disconnect") { model.send(["t": "disconnect", "id": agent.id]) }
            case "broken":
                Button("Try Again") { model.send(["t": "connect", "id": agent.id]) }
            default:
                Button("Connect") { model.send(["t": "connect", "id": agent.id]) }
            }
        }
        .padding(.vertical, 2)
    }
}

private struct PanelTab: View {
    @ObservedObject var model: AppModel

    var body: some View {
        let s = model.snap.settings
        Form {
            Section("Layout") {
                SliderRow(label: "Widest the open panel gets", value: model.binding(\.max_width), range: 380...760, step: 10, suffix: " pt")
                SliderRow(label: "Tallest the open panel gets", value: model.binding(\.max_height), range: 240...800, step: 10, suffix: " pt")
                SliderRow(label: "Text size", value: model.binding(\.text_size), range: 11...16, step: 0.5, suffix: " pt", digits: 1)
            }
            Section("Opening and closing") {
                Switch(label: "Open when the pointer rests on it", value: model.binding(\.expand_on_hover))
                if s.expand_on_hover {
                    SliderRow(label: "Rest time before it opens", value: model.binding(\.hover_delay), range: 0...1, step: 0.05, suffix: " s", digits: 2)
                }
                Switch(label: "Close when the pointer leaves", value: model.binding(\.collapse_on_leave))
                Switch(label: "Open when you are needed", help: "For approvals, questions and plans. Off: the pill just turns amber.", value: model.binding(\.expand_for_attention))
                Switch(label: "Open when an agent finishes", value: model.binding(\.expand_when_done))
                if s.expand_when_done {
                    SliderRow(label: "How long it stays open", value: model.binding(\.done_dwell), range: 2...20, step: 1, suffix: " s")
                }
                Switch(label: "Stay closed while that agent's terminal is in front", help: "You are already looking at it. Rex and tmux hold many sessions in one window, so the panel still opens for those.", value: model.binding(\.smart_suppression))
                Switch(label: "Hide when idle", help: "Disappears after 30 seconds with no agent working; comes back on activity.", value: model.binding(\.hide_when_idle))
            }
            Section("Session cards") {
                Switch(label: "Clicking a session goes to its terminal", value: model.binding(\.click_to_jump))
                Switch(label: "Show the project", help: "Before the session's name, with the git worktree if it is in one.", value: model.binding(\.title_project))
                Switch(label: "Show the AI model", help: "As a tag next to the agent.", value: model.binding(\.model_tag))
                Switch(label: "Show subagents", help: "What each one is doing, under its session. When off, the session only says how many are running.", value: model.binding(\.show_subagents))
                Picker("Forget quiet sessions after", selection: model.binding(\.idle_cleanup_minutes)) {
                    ForEach([30, 60, 120, 240, 480, 1440, 0], id: \.self) { m in
                        Text(m == 0 ? "Never" : m == 30 ? "30 minutes" : "\(m / 60) hour\(m == 60 ? "" : "s")").tag(m)
                    }
                }
            }
            Section {
                SliderRow(label: "Notch width", value: model.binding(\.notch_width_adjust), range: -40...80, step: 1, suffix: " pt")
                SliderRow(label: "Notch height", value: model.binding(\.notch_height_adjust), range: -10...20, step: 1, suffix: " pt")
            } header: {
                Text("Fine tuning")
            } footer: {
                Text("If the pill does not line up with your Mac's notch, nudge it here. 0 uses what macOS reports.")
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .formStyle(.grouped)
    }
}

private struct SoundsTab: View {
    @ObservedObject var model: AppModel

    var body: some View {
        let s = model.snap.settings
        let agents = model.snap.agents
        Form {
            Section("Sounds") {
                Switch(label: "Play sounds", value: model.binding(\.sounds_on))
                SliderRow(label: "Volume", value: model.binding(\.volume), range: 0...1, step: 0.05, digits: 2)
            }
            Section("When") {
                ForEach(agents.sound_moments, id: \.self) { moment in
                    if moment.count == 3 {
                        soundRow(key: moment[0], name: moment[1], help: moment[2], agents: agents)
                    }
                }
                Button("Open Sounds Folder") { openSoundsFolder(agents.sounds_dir) }
            }
            Section("Quiet hours") {
                Switch(label: "No sounds during quiet hours", help: "The range may cross midnight.", value: model.binding(\.quiet_hours))
                if s.quiet_hours {
                    DatePicker("From", selection: time(\.quiet_from), displayedComponents: .hourAndMinute)
                    DatePicker("Until", selection: time(\.quiet_until), displayedComponents: .hourAndMinute)
                }
            }
            Section("Reminders") {
                Picker("Remind me once about a request still waiting", selection: model.binding(\.reminder_minutes)) {
                    ForEach([0, 1, 2, 3, 5, 10, 30, 60], id: \.self) { m in
                        Text(m == 0 ? "Off" : "After \(m) min").tag(m)
                    }
                }
                Picker("A task counts as long after", selection: model.binding(\.long_task_minutes)) {
                    ForEach([1, 2, 3, 5, 10, 15, 20, 30], id: \.self) { m in
                        Text("\(m) min of work").tag(m)
                    }
                }
                .help("A long task plays the Long task finished sound when it ends. Time spent waiting for you is not counted.")
                Picker("Mark a working agent that has gone quiet", selection: model.binding(\.stall_minutes)) {
                    ForEach([0, 2, 3, 5, 10, 15, 20, 30, 60], id: \.self) { m in
                        Text(m == 0 ? "Never" : "After \(m) min").tag(m)
                    }
                }
                Text("A long command and one that hangs look the same from here: neither says anything until it ends. Pick a time longer than your slowest build or test run.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }

    private func openSoundsFolder(_ path: String) {
        let url = URL(fileURLWithPath: path, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    private func soundRow(key: String, name: String, help: String, agents: AgentsView) -> some View {
        let chosen = Binding<String>(
            get: { model.snap.settings.sounds[key] ?? "Off" },
            set: { sound in
                var s = model.snap.settings
                s.sounds[key] = sound
                model.setSettings(s)
                // Hear what was picked.
                model.send(["t": "test_sound", "name": sound])
            })
        let known = Set(["Off"] + agents.own_sounds + agents.system_sounds + agents.custom_sounds)
        return LabeledContent {
            HStack(spacing: 6) {
                if key == "working" {
                    Toggle("Loop", isOn: model.binding(\.working_loop))
                        .toggleStyle(.checkbox)
                }
                Picker(name, selection: chosen) {
                    Text("Off").tag("Off")
                    Divider()
                    ForEach(agents.own_sounds, id: \.self) { Text($0).tag($0) }
                    Divider()
                    ForEach(agents.system_sounds, id: \.self) { Text($0).tag($0) }
                    if !agents.custom_sounds.isEmpty {
                        Divider()
                        Section("Your sounds") {
                            ForEach(agents.custom_sounds, id: \.self) { Text($0).tag($0) }
                        }
                    }
                    if !known.contains(chosen.wrappedValue) {
                        Divider()
                        Text("\(chosen.wrappedValue) (missing)").tag(chosen.wrappedValue)
                    }
                }
                .labelsHidden()
                .frame(width: 150)
                Button {
                    model.send(["t": "test_sound", "name": chosen.wrappedValue])
                } label: {
                    Image(systemName: "play.fill")
                }
                .help("Play it")
                .accessibilityLabel("Play the sound for \(name)")
            }
        } label: {
            Text(name)
            Text(help)
        }
    }

    /// A time of day kept as minutes after midnight.
    private func time(_ path: WritableKeyPath<Settings, Int>) -> Binding<Date> {
        Binding(
            get: {
                let m = model.snap.settings[keyPath: path]
                return Calendar.current.date(bySettingHour: (m / 60) % 24, minute: m % 60, second: 0, of: Date()) ?? Date()
            },
            set: { date in
                let c = Calendar.current.dateComponents([.hour, .minute], from: date)
                model.binding(path).wrappedValue = (c.hour ?? 0) * 60 + (c.minute ?? 0)
            })
    }
}

private struct ShortcutsTab: View {
    @ObservedObject var model: AppModel

    var body: some View {
        let on = model.snap.settings.shortcuts_on
        Form {
            Section("Keyboard") {
                Switch(label: "Use keyboard shortcuts", help: "They work from any app.", value: model.binding(\.shortcuts_on))
            }
            Section("Shortcuts") {
                ForEach(
                    [
                        ["⌃ ⌥ Space", "Open or close the panel", ""],
                        ["⌃ ⌥ Y", "Allow the request at the top", "Only taken while something is waiting"],
                        ["⌃ ⌥ N", "Deny the request at the top", "Only taken while something is waiting"],
                        ["⌃ ⌥ J", "Go to the session at the top", ""],
                    ], id: \.self
                ) { row in
                    LabeledContent {
                        Text(row[0])
                            .font(.system(.body, design: .monospaced))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(RoundedRectangle(cornerRadius: 6).fill(.quaternary))
                    } label: {
                        Text(row[1]).foregroundStyle(on ? .primary : .secondary)
                        if !row[2].isEmpty {
                            Text(row[2])
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }
}

private struct AboutTab: View {
    @ObservedObject var model: AppModel

    /// What the latest look said, beside "Check Now" (Settings ST8.7). A newer version is named by
    /// the line above, so it adds nothing.
    private func checkSaid(_ state: String?, version: String) -> String? {
        switch state {
        case "checking": return "Checking…"
        case "current": return "Code Alert \(version) is up to date."
        case "failed": return "Couldn't check. Try again later."
        default: return nil
        }
    }

    /// A version is being installed: Check Now is dimmed (Settings ST8.7).
    private var installing: Bool {
        let state = model.snap.update?.state
        return state == "downloading" || state == "ready"
    }

    /// What the line naming a newer version offers (Shell MA18.4, Settings ST7.7): Install where this
    /// copy can install it, the page otherwise, and while it installs, how far it is.
    @ViewBuilder
    private func newerVersion(_ update: UpdateNote, page: URL) -> some View {
        switch update.state {
        case "downloading":
            Text(update.part.map { "Downloading… \($0)%" } ?? "Downloading…")
        case "ready":
            Text("Ready. Restarts when nothing is waiting on you.")
            Button("Cancel") { model.send("update_cancel") }
        case "failed":
            Text("Couldn't install it. Use the download page.")
            Button("Open the Download Page") { NSWorkspace.shared.open(page) }
        default:
            if update.install {
                Button("Install") { model.send(["t": "update_install", "version": update.version]) }
                    .help("Download Code Alert \(update.version) and restart into it")
            } else {
                Button("Open the Download Page") { NSWorkspace.shared.open(page) }
            }
        }
    }

    var body: some View {
        let agents = model.snap.agents
        Form {
            Section("Code Alert") {
                LabeledContent("Version", value: agents.version)
                if let update = model.snap.update, let page = URL(string: update.url) {
                    LabeledContent("Version \(update.version) is available.") {
                        newerVersion(update, page: page)
                    }
                }
                Switch(label: "Check for updates", help: "Asks GitHub once a day for the number of the latest version. Nothing about you or your work is sent.", value: model.binding(\.check_for_updates))
                LabeledContent {
                    Button("Check Now") { model.send("check_update_now") }
                        .disabled(model.snap.update_check == "checking" || installing)
                } label: {
                    Text("Look for a newer version now")
                    if let said = checkSaid(model.snap.update_check, version: agents.version) {
                        Text(said)
                    }
                }
                Text("A panel at the top of your screen for the coding agents running on this Mac. Your sessions stay on this computer: no account, no licence, and nothing about them sent anywhere.")
                    .foregroundStyle(.secondary)
            }
            Section("Try it") {
                LabeledContent("Go through setup again: connecting agents, sounds, and a short tour in the panel.") {
                    Button("Show Setup Again") { model.send("setup_again") }
                }
                LabeledContent("Put a few made-up sessions in the panel to see how it looks.") {
                    Button("Show Sample Sessions") { model.send("show_samples") }
                    Button("Clear Them") { model.send("clear_samples") }
                }
            }
            Section("Files") {
                ForEach(agents.files, id: \.self) { file in
                    if file.count == 2 {
                        LabeledContent(file[0]) {
                            Text(file[1]).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
                        }
                    }
                }
            }
            Section {
                Button("Quit Code Alert") { model.send("quit") }
            }
        }
        .formStyle(.grouped)
    }
}
