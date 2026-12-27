// 应用记忆: what App Memory restores as apps, pages, panes and sources change, recorded from
// AppMemoryTracker event by event. The events are made up; no app or source on the system is read.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

final class RecordMemory: XCTestCase {
    static let seed: UInt64 = 0x4D45_4D4F_5259_4150

    func testRecord() throws {
        try requireRecording()
        let recording = Recording(className: "应用记忆", file: "memory.jsonl", prefix: "memory",
                                  recorder: "crates/recorder/MemoryRecorder.swift", seed: Self.seed)
        var random = Random(seed: Self.seed)
        recordManual(recording)
        for _ in 0..<560 {
            recordRandom(recording, &random)
        }
        recordAddressBar(recording)
        recordTwoSpellings(recording)
        recordMoreSpellings(recording)
        recordAddressBarUnknown(recording)
        recordSpellingAfterChoice(recording)
        recordLauncherRandom(recording)
        recordPanelReturnTests(recording)
        writePopulations(recordPanelOrderTests(recording))
        recordComposedApps(recording)
        precondition(recording.count(of: "random") >= 500)
        recording.save()
    }

    // MARK: The made-up world

    static let ownApp = "dev.example.cmdime"
    static let editor = "com.example.editor"
    static let chat = "com.example.chat"
    static let safari = "com.apple.Safari"
    static let chrome = "com.google.Chrome"
    static let ghostty = "com.mitchellh.ghostty"
    static let raycast = "com.raycast.macos"
    static let agent = "com.example.menubar"
    static let apps = [editor, chat, safari, chrome, ghostty, raycast, agent, ownApp]
    static let pids: [String: Int32] = [safari: 101, chrome: 102, ghostty: 201]
    static let browsers: Set<String> = [safari, chrome]
    static let abc = "com.apple.keylayout.ABC"
    static let pinyin = "com.apple.inputmethod.SCIM.ITABC"
    static let hiragana = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
    static let korean = "com.apple.inputmethod.Korean.2SetKorean"
    static let sources = [abc, pinyin, hiragana, korean]
    static let slotOfSource = [abc: "english", pinyin: "chinese", hiragana: "japanese"]
    static let slots = ["english", "chinese", "japanese"]
    static let domains = ["example.com", "docs.example.com", "mail.example.org"]
    static let programs = ["vim", "claude", "htop"]

    func surfaceJSON(app: String?) -> J {
        guard let app, let pid = Self.pids[app] else { return .null }
        return obj(["kind": .string(Self.browsers.contains(app) ? "browser" : "terminal"), "pid": .int(Int(pid))])
    }

    func browserPID(_ app: String?) -> Int32? {
        app.flatMap { Self.browsers.contains($0) ? Self.pids[$0] : nil }
    }

    func terminalPID(_ app: String?) -> Int32? {
        app.flatMap { Self.browsers.contains($0) ? nil : Self.pids[$0] }
    }

    func momentJSON(_ moment: AppMemoryContext) -> J {
        obj(["isOwnSwitchPending": .bool(moment.isOwnSwitchPending), "isRestorePending": .bool(moment.isRestorePending),
             "isSecureInputInFrontmostApp": .bool(moment.isSecureInputInFrontmostApp),
             "triggerPressedAt": moment.triggerPressedAt.map(J.double) ?? .null])
    }

    func randomSettings(_ random: inout Random) -> AppActivationSettings {
        let target = { (random: inout Random) -> AppRuleTarget in
            random.chance(25) ? .keepAsIs : .slot(InputRole(rawValue: random.chance(90) ? random.pick(Self.slots) : "gone"))
        }
        let rules = (0..<random.within(0...3)).map { _ in
            AppRule(appID: random.pick(Self.apps), target: target(&random), rememberInstead: random.chance(30))
        }
        let websites = (0..<random.within(0...2)).map { _ in
            WebsiteRule(domain: random.pick(Self.domains), includesSubdomains: random.chance(70), target: target(&random))
        }
        let programs = (0..<random.within(0...2)).map { _ in ProgramRule(name: random.pick(Self.programs), target: target(&random)) }
        return AppActivationSettings(
            remembersPerApp: random.chance(70), rules: rules,
            defaultSlot: random.chance(35) ? InputRole(rawValue: random.pick(Self.slots + ["gone"])) : nil,
            restoresAfterPasswordField: random.chance(60), slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
            websiteRules: websites, programRules: programs, programRulesPaused: random.chance(10),
            launcherSlot: random.chance(50) ? InputRole(rawValue: random.pick(Self.slots)) : nil)
    }

    func randomMoment(_ random: inout Random) -> AppMemoryContext {
        guard random.chance(15) else { return AppMemoryContext() }
        return AppMemoryContext(isOwnSwitchPending: random.chance(50), isRestorePending: random.chance(40),
                                isSecureInputInFrontmostApp: random.chance(30))
    }

    // MARK: One run of events

    final class Run {
        var tracker: AppMemoryTracker
        var steps: [J] = []
        var answers: [J] = []
        var current: String?
        var sequence = 0
        var at = 1.0

        init(tracker: AppMemoryTracker, current: String?) {
            self.tracker = tracker
            self.current = current
        }
    }

    func restoreJSON(_ restore: AppMemoryTracker.Restore) -> J {
        switch restore {
        case .none: return obj(["kind": "none"])
        case let .select(sourceID): return obj(["kind": "select", "sourceID": .string(sourceID)])
        case let .selectSlot(slot): return obj(["kind": "selectSlot", "slot": .string(slot.rawValue)])
        case let .putBack(sourceID): return obj(["kind": "putBack", "sourceID": .string(sourceID)])
        }
    }

    func view(_ tracker: AppMemoryTracker) -> J {
        let watch = { (watch: (pid: Int32, generation: Int)?) -> J in
            watch.map { obj(["pid": .int(Int($0.pid)), "generation": .int($0.generation)]) } ?? .null
        }
        return obj([
            "front": str(tracker.frontmostAppID),
            "generation": .int(tracker.activationGeneration),
            "remembered": .object(tracker.rememberedSources.mapValues(J.string)),
            "website": watch(tracker.websiteWatch),
            "program": watch(tracker.programWatch),
            "isHolding": .bool(tracker.isWebsiteHoldWaiting),
            "awaitsSecureInputEnd": .bool(tracker.isAwaitingSecureInputEnd),
            "panelOpenedAfter": tracker.panelOpenedAfter.map(J.double) ?? .null,
        ])
    }

    func finish(_ run: Run, _ step: [String: J], _ restore: AppMemoryTracker.Restore) {
        run.steps.append(.object(step))
        run.answers.append(obj(["restore": restoreJSON(restore), "view": view(run.tracker)]))
        // The platform would carry out a restore; the next event sees the source it selected.
        switch restore {
        case let .select(sourceID), let .putBack(sourceID): run.current = sourceID
        case let .selectSlot(slot): run.current = Self.slotOfSource.first { $0.value == slot.rawValue }?.key ?? run.current
        case .none: break
        }
    }

    let slotOf: (String) -> InputRole? = { RecordMemory.slotOfSource[$0].map(InputRole.init(rawValue:)) }
    var slotOfSourceJSON: J { .object(Self.slotOfSource.mapValues(J.string)) }

    func settingsStep(_ run: Run, _ settings: AppActivationSettings, _ moment: AppMemoryContext) {
        let restore = run.tracker.update(settings: settings, context: moment)
        finish(run, ["event": "settings", "settings": RecordRules.settingsJSON(settings), "moment": momentJSON(moment)], restore)
    }

    func appActivated(_ run: Run, app: String, seen: String?, isRegular: Bool, moment: AppMemoryContext,
                      panelChangedAfter: TimeInterval? = nil) {
        let front = seen ?? app
        activate(run, app: app, seen: seen, isRegular: isRegular, browserPID: browserPID(front), terminalPID: terminalPID(front),
                 moment: moment, panelChangedAfter: panelChangedAfter)
    }

    /// appActivated with the browser or terminal pid given, as the launcher panel tests pass it.
    @discardableResult
    func activate(_ run: Run, app: String, seen: String?, isRegular: Bool, browserPID: Int32?, terminalPID: Int32?,
                  moment: AppMemoryContext, panelChangedAfter: TimeInterval?) -> AppMemoryTracker.Restore {
        let restore = run.tracker.appActivated(app, isRegularApp: isRegular, currentSourceID: run.current, context: moment,
                                               actualFrontmostAppID: seen, browserPID: browserPID, terminalPID: terminalPID,
                                               panelChangedAfter: panelChangedAfter, slotOfSource: slotOf)
        let surface: J = browserPID.map { obj(["kind": "browser", "pid": .int(Int($0))]) }
            ?? terminalPID.map { obj(["kind": "terminal", "pid": .int(Int($0))]) } ?? .null
        finish(run, ["event": "appActivated", "app": .string(app), "isRegular": .bool(isRegular), "seenApp": str(seen),
                     "surface": surface, "current": str(run.current), "moment": momentJSON(moment),
                     "panelChangedAfter": panelChangedAfter.map(J.double) ?? .null, "slotOfSource": slotOfSourceJSON], restore)
        return restore
    }

    func sourceChanged(_ run: Run, _ source: String, moment: AppMemoryContext) {
        run.current = source
        run.tracker.sourceChanged(to: source, context: moment, at: run.at)
        finish(run, ["event": "sourceChanged", "source": .string(source), "moment": momentJSON(moment), "at": .double(run.at)], .none)
    }

    func switchConfirmed(_ run: Run, _ source: String, moment: AppMemoryContext) {
        run.current = source
        run.tracker.switchConfirmed(sourceID: source, context: moment)
        finish(run, ["event": "switchConfirmed", "source": .string(source), "moment": momentJSON(moment)], .none)
    }

    func triggerConfirmed(_ run: Run, _ source: String, seen: String?, isRegular: Bool, moment: AppMemoryContext) {
        run.current = source
        run.tracker.triggerConfirmed(sourceID: source, actualFrontmostAppID: seen, isRegularApp: isRegular, context: moment,
                                     browserPID: browserPID(seen), terminalPID: terminalPID(seen), at: run.at)
        finish(run, ["event": "triggerConfirmed", "source": .string(source), "seenApp": str(seen), "isRegular": .bool(isRegular),
                     "surface": surfaceJSON(app: seen), "moment": momentJSON(moment), "at": .double(run.at)], .none)
    }

    func secureInputEnded(_ run: Run, moment: AppMemoryContext) {
        let restore = run.tracker.secureInputEnded(currentSourceID: run.current, context: moment, slotOfSource: slotOf)
        finish(run, ["event": "secureInputEnded", "current": str(run.current), "moment": momentJSON(moment),
                     "slotOfSource": slotOfSourceJSON], restore)
    }

    func contextJSON(_ context: WebsiteContext) -> J {
        switch context {
        case .unknown: return obj(["kind": "unknown"])
        case .noRule: return obj(["kind": "noRule"])
        case let .rule(key): return obj(["kind": "rule", "key": .string(key)])
        }
    }

    /// isFocusOutsidePage goes into the case only: the Swift code has no such field and reads the page the same either way.
    func pageRead(_ run: Run, browser: Bool, reading: WebsiteReading, seen: String?, seenPID: Int32?, moment: AppMemoryContext,
                  isFocusOutsidePage: Bool? = nil) {
        let restore = browser
            ? run.tracker.websiteRead(reading, actualFrontmostAppID: seen, actualBrowserPID: seenPID, currentSourceID: run.current,
                                      context: moment, slotOfSource: slotOf)
            : run.tracker.programRead(reading, actualFrontmostAppID: seen, actualTerminalPID: seenPID, currentSourceID: run.current,
                                      context: moment, slotOfSource: slotOf)
        let readingJSON = obj(["pid": .int(Int(reading.pid)), "generation": .int(reading.generation), "sequence": .int(reading.sequence),
                               "context": contextJSON(reading.context), "paneID": str(reading.paneID),
                               "isFocusOutsidePage": isFocusOutsidePage.map(J.bool) ?? .null])
        finish(run, ["event": "pageRead", "kind": .string(browser ? "browser" : "terminal"), "reading": readingJSON, "seenApp": str(seen),
                     "seenPID": seenPID.map { .int(Int($0)) } ?? .null, "current": str(run.current), "moment": momentJSON(moment),
                     "slotOfSource": slotOfSourceJSON], restore)
    }

    func holdExpired(_ run: Run, browser: Bool, generation: Int, seen: String?, seenPID: Int32?, moment: AppMemoryContext) {
        let restore = browser
            ? run.tracker.websiteHoldExpired(generation: generation, actualFrontmostAppID: seen, actualBrowserPID: seenPID,
                                             currentSourceID: run.current, context: moment, slotOfSource: slotOf)
            : run.tracker.programHoldExpired(generation: generation, actualFrontmostAppID: seen, actualTerminalPID: seenPID,
                                             currentSourceID: run.current, context: moment, slotOfSource: slotOf)
        finish(run, ["event": "holdExpired", "kind": .string(browser ? "browser" : "terminal"), "generation": .int(generation),
                     "seenApp": str(seen), "seenPID": seenPID.map { .int(Int($0)) } ?? .null, "current": str(run.current),
                     "moment": momentJSON(moment), "slotOfSource": slotOfSourceJSON], restore)
    }

    func paneFocused(_ run: Run, pid: Int32, pane: String, seen: String?, seenPID: Int32?) {
        run.tracker.paneFocused(pid: pid, paneID: pane, at: run.at, actualFrontmostAppID: seen, actualTerminalPID: seenPID)
        finish(run, ["event": "paneFocused", "pid": .int(Int(pid)), "pane": .string(pane), "at": .double(run.at), "seenApp": str(seen),
                     "seenPID": seenPID.map { .int(Int($0)) } ?? .null], .none)
    }

    func save(_ recording: Recording, _ kind: String, _ run: Run, start: [String: J], extra: [String: J] = [:]) {
        var input = start
        input["steps"] = .array(run.steps)
        recording.add(kind, "memory.replay", .object(input), ok(.array(run.answers)), extra: extra)
    }

    func begin(_ settings: AppActivationSettings, front: String?, generation: Int = 0, current: String?) -> (Run, [String: J]) {
        let tracker = AppMemoryTracker(ownAppID: Self.ownApp, frontmostAppID: front, frontBrowserPID: browserPID(front),
                                       frontTerminalPID: terminalPID(front), activationGeneration: generation, settings: settings)
        let start: [String: J] = ["ownApp": .string(Self.ownApp), "front": str(front), "surface": front == nil ? .null : surfaceJSON(app: front),
                                  "generation": .int(generation), "settings": RecordRules.settingsJSON(settings)]
        return (Run(tracker: tracker, current: current), start)
    }

    // MARK: Random runs

    private func recordRandom(_ recording: Recording, _ random: inout Random) {
        let settings = randomSettings(&random)
        let front: String? = random.chance(80) ? random.pick(Self.apps) : nil
        let (run, start) = begin(settings, front: front, generation: random.within(0...3), current: random.pick(Self.sources))
        for _ in 0..<random.within(3...14) {
            run.at += Double(random.within(1...40)) / 20
            let moment = randomMoment(&random)
            let frontApp = run.tracker.frontmostAppID
            let seen: String? = random.chance(12) ? random.pick(Self.apps) : nil
            switch random.below(20) {
            case 0...5:
                // Mostly the apps people type in, so that there is something to remember and restore.
                let app = random.pick(Self.apps + [Self.editor, Self.chat, Self.editor, Self.chat, Self.safari, Self.ghostty])
                let isRegular = app == Self.agent || app == Self.raycast ? random.chance(20) : random.chance(95)
                appActivated(run, app: app, seen: seen, isRegular: isRegular, moment: moment)
            case 6, 7:
                sourceChanged(run, random.pick(Self.sources), moment: moment)
            case 8:
                switchConfirmed(run, random.pick(Self.sources), moment: moment)
            case 9, 10:
                triggerConfirmed(run, random.pick(Self.sources), seen: random.chance(50) ? frontApp : seen,
                                 isRegular: random.chance(90), moment: moment)
            case 11:
                secureInputEnded(run, moment: moment)
            case 12, 13, 14:
                let browser = frontApp.map(Self.browsers.contains) ?? random.chance(50)
                let watch = browser ? run.tracker.websiteWatch : run.tracker.programWatch
                let pid = random.chance(85) ? (watch?.pid ?? random.pick([101, 102, 201])) : random.pick([101, 102, 201, 999])
                let generation = random.chance(85) ? (watch?.generation ?? run.tracker.activationGeneration) : random.within(0...5)
                run.sequence += random.chance(90) ? 1 : -1
                let keys = browser ? Self.domains : Self.programs
                let context: WebsiteContext = random.chance(15) ? .unknown : random.chance(30) ? .noRule : .rule(random.pick(keys))
                let pane: String? = browser ? nil : (random.chance(70) ? random.pick(["%1", "%2", "%3"]) : nil)
                let reading = WebsiteReading(pid: pid, generation: generation, sequence: run.sequence, context: context, paneID: pane)
                pageRead(run, browser: browser, reading: reading, seen: seen, seenPID: random.chance(10) ? random.pick([101, 201, 999]) : nil,
                         moment: moment)
            case 15:
                let browser = frontApp.map(Self.browsers.contains) ?? random.chance(50)
                let generation = random.chance(80) ? run.tracker.activationGeneration : random.within(0...5)
                holdExpired(run, browser: browser, generation: generation, seen: seen,
                            seenPID: random.chance(10) ? random.pick([101, 201, 999]) : nil, moment: moment)
            case 16:
                paneFocused(run, pid: random.chance(85) ? 201 : 999, pane: random.pick(["%1", "%2", "%3"]), seen: seen,
                            seenPID: random.chance(10) ? random.pick([201, 999]) : nil)
            case 17:
                settingsStep(run, random.chance(70) ? randomSettings(&random) : settings, moment)
            case 18:
                let app = random.pick(Self.apps)
                run.tracker.forget(app)
                finish(run, ["event": "forget", "app": .string(app)], .none)
            default:
                run.tracker.forgetAll()
                finish(run, ["event": "forgetAll"], .none)
            }
        }
        save(recording, "random", run, start: start)
    }

    // MARK: Written by hand

    private func recordManual(_ recording: Recording) {
        let memory = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true,
                                           slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))))
        // An app gets back the source it had.
        do {
            let (run, start) = begin(memory, front: Self.editor, current: Self.abc)
            sourceChanged(run, Self.pinyin, moment: AppMemoryContext())
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            sourceChanged(run, Self.hiragana, moment: AppMemoryContext())
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext())
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        // A password field forces ASCII; its end puts the source back.
        do {
            let (run, start) = begin(memory, front: Self.editor, current: Self.pinyin)
            let secure = AppMemoryContext(isSecureInputInFrontmostApp: true)
            sourceChanged(run, Self.abc, moment: secure)
            secureInputEnded(run, moment: AppMemoryContext())
            sourceChanged(run, Self.abc, moment: secure)
            secureInputEnded(run, moment: secure)
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        // A launcher is not a regular app, but it has a slot of its own.
        do {
            let settings = AppActivationSettings(remembersPerApp: true, defaultSlot: .japanese, restoresAfterPasswordField: false,
                                                 slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))), launcherSlot: .english)
            let (run, start) = begin(settings, front: Self.editor, current: Self.hiragana)
            appActivated(run, app: Self.raycast, seen: nil, isRegular: false, moment: AppMemoryContext())
            appActivated(run, app: Self.raycast, seen: nil, isRegular: true, moment: AppMemoryContext())
            appActivated(run, app: Self.agent, seen: nil, isRegular: false, moment: AppMemoryContext())
            appActivated(run, app: Self.ownApp, seen: nil, isRegular: false, moment: AppMemoryContext())
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        // A website rule waits for the page to be read, and a late read is ignored.
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true,
                                                 slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
                                                 websiteRules: [WebsiteRule(domain: "example.com", target: .slot(.chinese))])
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
            let generation = run.tracker.activationGeneration
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: generation, sequence: 2, context: .rule("example.com")),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: generation, sequence: 1, context: .noRule),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: generation, sequence: 3, context: .noRule),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            holdExpired(run, browser: true, generation: generation, seen: nil, seenPID: nil, moment: AppMemoryContext())
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext())
            appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
            holdExpired(run, browser: true, generation: run.tracker.activationGeneration, seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        // A program rule in a terminal pane, panes switching, and a rule paused.
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true,
                                                 slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
                                                 programRules: [ProgramRule(name: "vim", target: .slot(.english))])
            let (run, start) = begin(settings, front: Self.chat, current: Self.pinyin)
            appActivated(run, app: Self.ghostty, seen: nil, isRegular: true, moment: AppMemoryContext())
            let generation = run.tracker.activationGeneration
            pageRead(run, browser: false, reading: WebsiteReading(pid: 201, generation: generation, sequence: 1, context: .rule("vim"),
                                                                  paneID: "%1"), seen: nil, seenPID: nil, moment: AppMemoryContext())
            paneFocused(run, pid: 201, pane: "%2", seen: nil, seenPID: nil)
            pageRead(run, browser: false, reading: WebsiteReading(pid: 201, generation: generation, sequence: 2, context: .noRule,
                                                                  paneID: "%2"), seen: nil, seenPID: nil, moment: AppMemoryContext())
            triggerConfirmed(run, Self.hiragana, seen: Self.ghostty, isRegular: true, moment: AppMemoryContext())
            paneFocused(run, pid: 201, pane: "%1", seen: nil, seenPID: nil)
            pageRead(run, browser: false, reading: WebsiteReading(pid: 201, generation: generation, sequence: 3, context: .rule("vim"),
                                                                  paneID: "%1"), seen: nil, seenPID: nil, moment: AppMemoryContext())
            var paused = settings
            paused.programRulesPaused = true
            settingsStep(run, paused, AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        // Keep as is: nothing is remembered and nothing is put back.
        do {
            let settings = AppActivationSettings(remembersPerApp: true, rules: [AppRule(appID: Self.chat, target: .keepAsIs)],
                                                 defaultSlot: .english, restoresAfterPasswordField: true,
                                                 slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))))
            let (run, start) = begin(settings, front: Self.editor, current: Self.pinyin)
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            sourceChanged(run, Self.hiragana, moment: AppMemoryContext(isSecureInputInFrontmostApp: true))
            secureInputEnded(run, moment: AppMemoryContext())
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext())
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            run.tracker.forget(Self.editor)
            finish(run, ["event": "forget", "app": .string(Self.editor)], .none)
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        // A switch of CmdIME's own and a restore in flight.
        do {
            let (run, start) = begin(memory, front: Self.editor, current: Self.abc)
            sourceChanged(run, Self.pinyin, moment: AppMemoryContext())
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            sourceChanged(run, Self.hiragana, moment: AppMemoryContext(isOwnSwitchPending: true))
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext(isOwnSwitchPending: true))
            appActivated(run, app: Self.editor, seen: Self.chat, isRegular: true, moment: AppMemoryContext())
            switchConfirmed(run, Self.korean, moment: AppMemoryContext())
            run.tracker.forgetAll()
            finish(run, ["event": "forgetAll"], .none)
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
    }

    /// A new tab has no rule; the trigger key changes the source, then a page with a rule is read. Pressed in the
    /// address bar first, then in the page. Added after the first recording, so these go last and no id moves.
    private func recordAddressBar(_ recording: Recording) {
        let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true,
                                             slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
                                             websiteRules: [WebsiteRule(domain: "example.com", target: .slot(.chinese))])
        for isInAddressBar in [true, false] {
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
            let generation = run.tracker.activationGeneration
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: generation, sequence: 1, context: .noRule),
                     seen: nil, seenPID: nil, moment: AppMemoryContext(), isFocusOutsidePage: isInAddressBar ? true : nil)
            run.at += 1
            triggerConfirmed(run, Self.hiragana, seen: Self.safari, isRegular: true, moment: AppMemoryContext())
            run.at += 1
            // The trigger starts a new generation; a read stamped with the one before it would be stale.
            precondition(run.tracker.activationGeneration != generation, "the trigger no longer starts a generation")
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: run.tracker.activationGeneration, sequence: 2,
                                                                 context: .rule("example.com")),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
    }

    /// A rule's key with é as U+00E9, the page's or program's key with e and U+0301. Added after the first
    /// recording, so these go last and no id moves.
    private func recordTwoSpellings(_ recording: Recording) {
        let slotIDs = Set(Self.slots.map(InputRole.init(rawValue:)))
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs,
                                                 websiteRules: [WebsiteRule(domain: "caf\u{00E9}.com", target: .slot(.chinese))])
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
            let reading = WebsiteReading(pid: 101, generation: run.tracker.activationGeneration, sequence: 1, context: .rule("cafe\u{0301}.com"))
            pageRead(run, browser: true, reading: reading, seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs,
                                                 programRules: [ProgramRule(name: "caf\u{00E9}", target: .slot(.english))])
            let (run, start) = begin(settings, front: Self.chat, current: Self.pinyin)
            appActivated(run, app: Self.ghostty, seen: nil, isRegular: true, moment: AppMemoryContext())
            let reading = WebsiteReading(pid: 201, generation: run.tracker.activationGeneration, sequence: 1, context: .rule("cafe\u{0301}"),
                                         paneID: "%1")
            pageRead(run, browser: false, reading: reading, seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start)
        }
    }

    /// The same page or program read twice, its key composed and then decomposed, with a switch by hand between;
    /// an app rule and App Memory with the app id stored the other way. Added after the second recording, so these
    /// go last and no id moves.
    private func recordMoreSpellings(_ recording: Recording) {
        let slotIDs = Set(Self.slots.map(InputRole.init(rawValue:)))
        let cafe = "caf\u{00E9}", cafeApart = "cafe\u{0301}"
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs,
                                                 websiteRules: [WebsiteRule(domain: cafe + ".com", target: .slot(.chinese))])
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
            let generation = run.tracker.activationGeneration
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: generation, sequence: 1, context: .rule(cafe + ".com")),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            run.at += 1
            sourceChanged(run, Self.hiragana, moment: AppMemoryContext())
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: generation, sequence: 2,
                                                                 context: .rule(cafeApart + ".com")),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start, extra: ["case": "a page read composed, switched by hand, read decomposed"])
        }
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs,
                                                 programRules: [ProgramRule(name: cafe, target: .slot(.english))])
            let (run, start) = begin(settings, front: Self.chat, current: Self.pinyin)
            appActivated(run, app: Self.ghostty, seen: nil, isRegular: true, moment: AppMemoryContext())
            let generation = run.tracker.activationGeneration
            pageRead(run, browser: false, reading: WebsiteReading(pid: 201, generation: generation, sequence: 1, context: .rule(cafe),
                                                                  paneID: "%1"), seen: nil, seenPID: nil, moment: AppMemoryContext())
            run.at += 1
            sourceChanged(run, Self.hiragana, moment: AppMemoryContext())
            pageRead(run, browser: false, reading: WebsiteReading(pid: 201, generation: generation, sequence: 2, context: .rule(cafeApart),
                                                                  paneID: "%1"), seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start, extra: ["case": "a program read composed, switched by hand, read decomposed"])
        }
        let app = "com.example.caf\u{00E9}", appApart = "com.example.cafe\u{0301}"
        do {
            let settings = AppActivationSettings(remembersPerApp: true, rules: [AppRule(appID: app, target: .slot(.japanese))],
                                                 restoresAfterPasswordField: true, slotIDs: slotIDs)
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: appApart, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start, extra: ["case": "an app rule's id composed, the app in front decomposed"])
        }
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs)
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: app, seen: nil, isRegular: true, moment: AppMemoryContext())
            sourceChanged(run, Self.pinyin, moment: AppMemoryContext())
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            // Left on another source, so that coming back shows whether what was remembered is put back.
            sourceChanged(run, Self.abc, moment: AppMemoryContext())
            appActivated(run, app: appApart, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start,
                 extra: ["case": "remembered for the id composed, left on another source, back with it decomposed"])
        }
    }

    /// The page case of recordMoreSpellings again, read so that the second spelling reaches the comparison with
    /// the page before. A choice by hand in a browser starts a new generation (a read stamped with the old one is
    /// stale) whose first read only records the page; the read after that switches only when the page moved to
    /// another rule. Added after the third recording's first runs, so it goes last.
    private func recordSpellingAfterChoice(_ recording: Recording) {
        let cafe = "caf\u{00E9}", cafeApart = "cafe\u{0301}"
        let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true,
                                             slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
                                             websiteRules: [WebsiteRule(domain: cafe + ".com", target: .slot(.chinese))])
        let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
        appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
        pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: run.tracker.activationGeneration, sequence: 1,
                                                             context: .rule(cafe + ".com")),
                 seen: nil, seenPID: nil, moment: AppMemoryContext())
        run.at += 1
        sourceChanged(run, Self.hiragana, moment: AppMemoryContext())
        let chosen = run.tracker.activationGeneration
        pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: chosen, sequence: 2, context: .rule(cafe + ".com")),
                 seen: nil, seenPID: nil, moment: AppMemoryContext())
        pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: chosen, sequence: 3,
                                                             context: .rule(cafeApart + ".com")),
                 seen: nil, seenPID: nil, moment: AppMemoryContext())
        save(recording, "manual", run, start: start,
             extra: ["case": "a page read composed, switched by hand, read composed in the new generation, then decomposed"])
    }

    /// The address bar again, as recordAddressBar meant it: the first read does not know the page, and the second
    /// read comes with the generation the trigger key left. Added after the second recording, so these go last.
    private func recordAddressBarUnknown(_ recording: Recording) {
        let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true,
                                             slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
                                             websiteRules: [WebsiteRule(domain: "example.com", target: .slot(.chinese))])
        for isInAddressBar in [true, false] {
            let (run, start) = begin(settings, front: Self.editor, current: Self.abc)
            appActivated(run, app: Self.safari, seen: nil, isRegular: true, moment: AppMemoryContext())
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: run.tracker.activationGeneration, sequence: 1,
                                                                 context: .unknown),
                     seen: nil, seenPID: nil, moment: AppMemoryContext(), isFocusOutsidePage: isInAddressBar ? true : nil)
            run.at += 1
            triggerConfirmed(run, Self.hiragana, seen: Self.safari, isRegular: true, moment: AppMemoryContext())
            run.at += 1
            pageRead(run, browser: true, reading: WebsiteReading(pid: 101, generation: run.tracker.activationGeneration, sequence: 2,
                                                                 context: .rule("example.com")),
                     seen: nil, seenPID: nil, moment: AppMemoryContext())
            save(recording, "manual", run, start: start,
                 extra: ["case": .string(isInAddressBar ? "unknown page, trigger in the address bar, then a rule read"
                                                        : "unknown page, trigger in the page, then a rule read")])
        }
    }
}
