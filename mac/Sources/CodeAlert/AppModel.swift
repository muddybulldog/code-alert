// The one object the views watch. It hands what happened to the Rust core and publishes what the
// core says should be on screen. Everything here runs on the main thread.

import AppKit
import CCodeAlert
import SwiftUI

/// Width of the two small "ears" that blend the panel into the screen edge.
let EAR: CGFloat = 7
/// Seconds the open/close animation takes.
let OPEN_SECONDS = 0.30

struct ScreenInfo: Equatable {
    var frame: CGRect
    var notchWidth: CGFloat
    /// Height of the strip the pill lives in: the notch, or the menu bar.
    var barHeight: CGFloat

    /// The screen with the menu bar.
    static func current() -> ScreenInfo {
        guard let screen = NSScreen.screens.first else {
            return ScreenInfo(frame: CGRect(x: 0, y: 0, width: 1512, height: 982), notchWidth: 0, barHeight: 24)
        }
        let frame = screen.frame
        var bar = max(0, frame.maxY - screen.visibleFrame.maxY)
        if bar < 20 {
            // The menu bar is set to hide itself; use its usual height.
            bar = 24
        }
        var notch: CGFloat = 0
        let top = screen.safeAreaInsets.top
        if top > 0, let left = screen.auxiliaryTopLeftArea, let right = screen.auxiliaryTopRightArea {
            let width = frame.width - left.width - right.width
            if width > 20 {
                notch = width
                bar = top
            }
        }
        return ScreenInfo(frame: frame, notchWidth: notch, barHeight: bar)
    }
}

/// Says what is going on, on standard error, when CODE_ALERT_DEBUG is set.
let debugging = ProcessInfo.processInfo.environment["CODE_ALERT_DEBUG"] != nil

func debug(_ text: @autoclosure () -> String) {
    if debugging {
        FileHandle.standardError.write("code-alert: \(text())\n".data(using: .utf8)!)
    }
}

final class AppModel: ObservableObject {
    static var shared: AppModel?

    @Published private(set) var snap: Snapshot
    /// When `snap` was made; the creatures count on from here.
    private(set) var snapTime = Date()
    /// Height the open list wants.
    @Published var contentHeight: CGFloat = 90
    /// The list is in the window (while open, and until the closing animation is over).
    @Published var showList = false
    /// The panel has finished opening and is not closing: its cards count as on screen.
    var fullyOpen = false

    var screen = ScreenInfo.current()
    /// The pointer is on the panel's window.
    var pointerIn: () -> Bool = { false }
    /// A text box in the panel has the keyboard.
    var typing: () -> Bool = { false }
    /// Called after every snapshot with the one before it.
    var onSnapshot: ((Snapshot, Snapshot) -> Void)?

    // What the list reports about itself, for the "on screen for a second" and "read to the end" rules.
    var viewport = CGSize.zero
    private var cardFrames: [ReqId: CGRect] = [:]
    private var cardReadable: [ReqId: Bool] = [:]
    private var forms: [ReqId: FormState] = [:]
    private var lastSaid: [String] = []

    private var queued: [[String: Any]] = []
    private var timer: Timer?
    private var scheduled = false
    private var playing: [NSSound] = []
    private var looping: (path: String, sound: NSSound)?
    /// The updater, in a live copy a person started and in no other (Shell MA19.1).
    var updater: Updater?

    init() {
        guard let first = AppModel.ask(AppModel.input(screen: screen, extra: [:])) else {
            fatalError("Code Alert's core did not answer.")
        }
        snap = AppModel.kept(first)
        NotificationCenter.default.addObserver(forName: NSApplication.willTerminateNotification, object: nil, queue: .main) { [weak self] _ in
            self?.follow(loop: nil)
        }
        schedule(first)
        // The first answer can already ask for a sound: the one for the app starting.
        for sound in first.sounds {
            play(sound)
        }
        follow(loop: first.loop)
        if let address = first.check_update {
            askForLatestRelease(address)
        }
    }

    // ------------------------------------------------------------------
    // Sizes that follow from the snapshot
    // ------------------------------------------------------------------

    var headerHeight: CGFloat { max(CGFloat(snap.pill_h), 30) }
    var openWidth: CGFloat { max(CGFloat(snap.settings.max_width), CGFloat(snap.pill_w) + 60) }
    var openHeight: CGFloat {
        min(headerHeight + contentHeight + 12, max(CGFloat(snap.settings.max_height), headerHeight + 80))
    }
    var textSize: CGFloat { CGFloat(snap.settings.text_size) }

    // ------------------------------------------------------------------
    // Talking to the core
    // ------------------------------------------------------------------

    private static func input(screen: ScreenInfo, extra: [String: Any]) -> [String: Any] {
        var input = extra
        input["screen"] = ["notch_w": Double(screen.notchWidth), "bar_h": Double(screen.barHeight)]
        input["still"] = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier {
            input["front_app"] = front
        }
        return input
    }

    private static func ask(_ input: [String: Any]) -> Snapshot? {
        guard let data = try? JSONSerialization.data(withJSONObject: input), let text = String(data: data, encoding: .utf8) else { return nil }
        guard let out = text.withCString({ ca_update($0) }) else { return nil }
        defer { ca_free(out) }
        let answer = Data(bytes: out, count: strlen(out))
        do {
            return try JSONDecoder().decode(Snapshot.self, from: answer)
        } catch {
            debug("\(String(data: answer.prefix(300), encoding: .utf8) ?? "?") (\(error))")
            return nil
        }
    }

    /// Something the person did; the core hears about it right away.
    func send(_ action: [String: Any]) {
        debug("send \(action)")
        queued.append(action)
        update()
    }

    func send(_ name: String) {
        send(["t": name])
    }

    /// Asks the core again soon, once, however many things asked for it.
    func updateSoon(after delay: TimeInterval = 0) {
        if scheduled { return }
        scheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            self?.scheduled = false
            self?.update()
        }
    }

    func update() {
        let extra: [String: Any] = [
            "pointer_in": pointerIn(),
            "typing": typing(),
            "on_screen": onScreen(),
            "actions": queued,
        ]
        queued = []
        guard let new = AppModel.ask(AppModel.input(screen: screen, extra: extra)) else { return }
        take(new)
    }

    private func take(_ new: Snapshot) {
        for sound in new.sounds {
            play(sound)
        }
        follow(loop: new.loop)
        if let address = new.check_update {
            askForLatestRelease(address)
        }
        let old = snap
        snapTime = Date()
        // The updater does what the engine says, and nothing when there is none (Shell MA19.3).
        updater?.follow(new)
        let kept = AppModel.kept(new)
        if kept != old {
            snap = kept
        }
        let live = Set(new.sessions.compactMap { $0.pending?.req })
        forms = forms.filter { live.contains($0.key) }
        cardFrames = cardFrames.filter { live.contains($0.key) }
        cardReadable = cardReadable.filter { live.contains($0.key) }
        schedule(new)
        onSnapshot?(new, old)
    }

    /// The snapshot without what it asks for once, so that a later comparison does not ask again.
    private static func kept(_ snapshot: Snapshot) -> Snapshot {
        var kept = snapshot
        kept.sounds = []
        kept.check_update = nil
        kept.fetch_update = nil
        kept.download_update = false
        kept.cancel_update = false
        kept.relaunch_update = false
        return kept
    }

    private func schedule(_ snapshot: Snapshot) {
        timer?.invalidate()
        timer = nil
        guard let ms = snapshot.next_wake_ms else { return }
        let seconds = max(0.01, Double(ms) / 1000)
        let t = Timer(timeInterval: seconds, repeats: false) { [weak self] _ in self?.update() }
        // Long waits may be late; short ones (the hover delay) should be on time.
        t.tolerance = seconds >= 1 ? min(seconds * 0.1, 1) : 0
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    /// Asks the address the engine gave for the name of the latest release, and hands the engine
    /// what came back; the engine decides what it means. Nothing is sent but the request: no
    /// cookies, nothing kept, nothing that says who is asking. No answer is reported as no name.
    private func askForLatestRelease(_ address: String) {
        guard let url = URL(string: address), url.scheme == "https" else { return }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalAndRemoteCacheData, timeoutInterval: 15)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("Code-Alert", forHTTPHeaderField: "User-Agent")
        request.httpShouldHandleCookies = false
        URLSession(configuration: .ephemeral).dataTask(with: request) { [weak self] data, response, _ in
            var tag = ""
            if let data, data.count < 1_000_000, (response as? HTTPURLResponse)?.statusCode == 200,
               let answer = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
               let name = answer["tag_name"] as? String, name.count <= 40 {
                tag = name
            }
            DispatchQueue.main.async { self?.send(["t": "latest_release", "tag": tag]) }
        }.resume()
    }

    /// Settings ST4.7, Shell MA1.9: the engine decides what loops; this only follows it.
    private func follow(loop: PlaySound?) {
        guard let loop else {
            if looping != nil { debug("loop stops") }
            looping?.sound.stop()
            looping = nil
            return
        }
        if let current = looping, current.path == loop.path {
            current.sound.volume = Float(loop.volume)
            return
        }
        looping?.sound.stop()
        looping = nil
        guard let s = NSSound(contentsOfFile: loop.path, byReference: true) else { return }
        s.volume = Float(loop.volume)
        s.loops = true
        debug("loop plays \(loop.path): \(s.play())")
        looping = (loop.path, s)
    }

    private func play(_ sound: PlaySound) {
        guard let s = NSSound(contentsOfFile: sound.path, byReference: true) else { return }
        s.volume = Float(sound.volume)
        playing.append(s)
        s.play()
        DispatchQueue.main.asyncAfter(deadline: .now() + s.duration + 0.5) { [weak self] in
            self?.playing.removeAll { $0 === s }
        }
    }

    // ------------------------------------------------------------------
    // Preferences
    // ------------------------------------------------------------------

    func setSettings(_ settings: Settings) {
        guard settings != snap.settings, let data = try? JSONEncoder().encode(settings),
            let object = try? JSONSerialization.jsonObject(with: data)
        else { return }
        // Shown at once, so a slider follows the pointer.
        snap.settings = settings
        send(["t": "set_settings", "settings": object])
    }

    func binding<T>(_ path: WritableKeyPath<Settings, T>) -> Binding<T> {
        Binding(
            get: { self.snap.settings[keyPath: path] },
            set: { value in
                var s = self.snap.settings
                s[keyPath: path] = value
                self.setSettings(s)
            })
    }

    // ------------------------------------------------------------------
    // What the cards report
    // ------------------------------------------------------------------

    func form(for p: PendingView) -> FormState {
        if let f = forms[p.req] { return f }
        let f = FormState(p)
        forms[p.req] = f
        return f
    }

    /// Where a card's text box and buttons are, in the list's own space. `nil` when it has gone.
    func place(_ req: ReqId, _ frame: CGRect?) {
        if cardFrames[req] == frame { return }
        cardFrames[req] = frame
        updateSoon(after: 0.05)
    }

    /// The whole action text of this request can be seen: it fits, or its box is scrolled to the end.
    func readable(_ req: ReqId, _ value: Bool) {
        if cardReadable[req] == value { return }
        cardReadable[req] = value
        updateSoon(after: 0.05)
    }

    func setViewport(_ size: CGSize) {
        if viewport == size { return }
        viewport = size
        updateSoon(after: 0.05)
    }

    func setFullyOpen(_ value: Bool) {
        if fullyOpen == value { return }
        fullyOpen = value
        updateSoon()
    }

    /// The cards wholly on screen, top to bottom. Nothing unless the panel is fully open.
    private func onScreen() -> [[String: Any]] {
        guard snap.open, fullyOpen, viewport.height > 0 else {
            lastSaid = []
            return []
        }
        let visible = CGRect(origin: .zero, size: viewport).insetBy(dx: -0.5, dy: -0.5)
        var seen: [(ReqId, CGRect)] = []
        for card in snap.sessions {
            guard let req = card.pending?.req, let frame = cardFrames[req], visible.contains(frame) else { continue }
            seen.append((req, frame))
        }
        seen.sort { $0.1.minY < $1.1.minY }
        let said = seen.map { "\($0.0.key)#\($0.0.conn) at \(Int($0.1.minX)),\(Int($0.1.minY)) readable \(cardReadable[$0.0] ?? false)" }
        if said != lastSaid {
            lastSaid = said
            debug("on screen: \(said)")
        }
        return seen.map { req, frame in
            ["req": req.json, "x": Double(frame.minX), "y": Double(frame.minY), "readable": cardReadable[req] ?? false]
        }
    }
}
