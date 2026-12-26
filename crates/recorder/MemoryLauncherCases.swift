// 应用记忆: random runs around launcher panels, and app and source ids written two ways. Added after the
// fourth recording, so these go last and no earlier case changes its id. Times lie on a grid of 0.05 s,
// kept as whole ticks, so that a press and a panel change can fall on exactly the same time.

import Foundation
import XCTest
@testable import KeyboardSwitcherCore

extension RecordMemory {
    private static let launcherSeed: UInt64 = 0x4C41_554E_4348_5041
    static let launcherCases = 400
    private static let typingApps = [editor, chat, safari, ghostty]
    private static let panelApps = [raycast, spotlight]

    private func seconds(_ ticks: Int) -> TimeInterval {
        Double(ticks) / 20
    }

    /// Three times in four, a time 0 to 0.30 s before now, in steps of 0.05 s.
    private func sometimeBefore(_ random: inout Random, _ tick: Int) -> TimeInterval? {
        random.chance(75) ? seconds(tick - random.within(0...6)) : nil
    }

    private func launcherSettings(_ random: inout Random) -> AppActivationSettings {
        let target = { (random: inout Random) -> AppRuleTarget in
            random.chance(30) ? .keepAsIs : .slot(InputRole(rawValue: random.pick(Self.slots)))
        }
        let rules = (0..<random.within(0...2)).map { _ in
            AppRule(appID: random.pick(Self.typingApps), target: target(&random), rememberInstead: random.chance(30))
        }
        let websites = random.chance(40)
            ? [WebsiteRule(domain: random.pick(Self.domains), includesSubdomains: random.chance(70), target: target(&random))] : []
        let programs = random.chance(40) ? [ProgramRule(name: random.pick(Self.programs), target: target(&random))] : []
        return AppActivationSettings(
            remembersPerApp: random.chance(50), rules: rules,
            defaultSlot: random.chance(20) ? InputRole(rawValue: random.pick(Self.slots)) : nil,
            restoresAfterPasswordField: random.chance(60), slotIDs: Set(Self.slots.map(InputRole.init(rawValue:))),
            websiteRules: websites, programRules: programs, programRulesPaused: false,
            launcherSlot: random.chance(85) ? InputRole(rawValue: random.pick(Self.slots)) : nil)
    }

    /// Nothing in flight, a restore on its way, a trigger's switch on its way, or a password field.
    private func launcherMoment(_ random: inout Random, _ tick: Int) -> AppMemoryContext {
        switch random.below(100) {
        case 0..<50: return AppMemoryContext()
        case 50..<65: return AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true)
        case 65..<88: return AppMemoryContext(isOwnSwitchPending: true, triggerPressedAt: sometimeBefore(&random, tick))
        default: return AppMemoryContext(isOwnSwitchPending: random.chance(30), isSecureInputInFrontmostApp: true)
        }
    }

    /// How a press compares with the time the panel was last seen without it, and, on an activation, with
    /// the panel change it brings, for the tally.
    private func notePress(_ moment: AppMemoryContext, _ run: Run, changedAfter: TimeInterval? = nil, _ tally: inout [String: Int]) {
        guard let pressed = moment.triggerPressedAt else { return }
        let relation = { (time: TimeInterval) in pressed < time ? "earlier" : pressed == time ? "equal" : "later" }
        if let opened = run.tracker.panelOpenedAfter {
            tally["press \(relation(opened)) than panelOpenedAfter", default: 0] += 1
        } else {
            tally["press, no panelOpenedAfter", default: 0] += 1
        }
        if let changedAfter { tally["press \(relation(changedAfter)) than the step's panelChangedAfter", default: 0] += 1 }
    }

    func recordLauncherRandom(_ recording: Recording) {
        var random = Random(seed: Self.launcherSeed)
        var tally: [String: Int] = [:]
        for _ in 0..<Self.launcherCases {
            launcherRun(recording, &random, &tally)
        }
        if let folder = Place.env("CMD_IME_EVIDENCE_DIR") {
            let rows = ["what\tsteps"] + tally.keys.sorted().map { "\($0)\t\(tally[$0, default: 0])" }
            try? Data((rows.joined(separator: "\n") + "\n").utf8)
                .write(to: URL(fileURLWithPath: folder).appendingPathComponent("memory-launcher-tally.tsv"))
        }
        let relations = ["earlier", "equal", "later"].flatMap { ["press \($0) than panelOpenedAfter", "press \($0) than the step's panelChangedAfter"] }
        for key in relations + ["panel opens", "panel closes"] {
            precondition(tally[key, default: 0] >= 10, "too few launcher runs with \(key)")
        }
    }

    private func launcherRun(_ recording: Recording, _ random: inout Random, _ tally: inout [String: Int]) {
        let settings = launcherSettings(&random)
        let (run, start) = begin(settings, front: random.pick(Self.typingApps), generation: random.within(0...3),
                                 current: random.pick(Self.sources))
        var tick = 20 * random.within(1...5)
        run.at = seconds(tick)
        var under: String?
        for _ in 0..<random.within(4...14) {
            tick += random.chance(30) ? 0 : random.within(1...4)
            run.at = seconds(tick)
            let front = run.tracker.frontmostAppID
            let isPanelUp = front.map(Self.panelApps.contains) ?? false
            let seen: String? = random.chance(10) ? random.pick(Self.typingApps + Self.panelApps) : nil
            switch random.below(20) {
            case 0..<8:
                let app: String
                if random.chance(50) {
                    // Opens or closes the panel.
                    app = isPanelUp ? (random.chance(70) ? under ?? random.pick(Self.typingApps) : random.pick(Self.typingApps))
                        : random.pick(Self.panelApps)
                } else {
                    app = isPanelUp ? random.pick(Self.panelApps) : random.pick(Self.typingApps)
                }
                let isLauncher = Self.panelApps.contains(app)
                if isLauncher, !isPanelUp { under = front }
                if isLauncher != isPanelUp { tally[isLauncher ? "panel opens" : "panel closes", default: 0] += 1 }
                let moment = launcherMoment(&random, tick)
                let changedAfter = sometimeBefore(&random, tick)
                notePress(moment, run, changedAfter: changedAfter, &tally)
                appActivated(run, app: app, seen: seen, isRegular: isLauncher ? random.chance(90) : random.chance(95), moment: moment,
                             panelChangedAfter: changedAfter)
            case 8, 9:
                let moment = launcherMoment(&random, tick)
                notePress(moment, run, &tally)
                sourceChanged(run, random.pick(Self.sources), moment: moment)
            case 10, 11:
                switchConfirmed(run, random.pick(Self.sources), moment: AppMemoryContext(isOwnSwitchPending: true,
                                                                                         isRestorePending: random.chance(70)))
            case 12, 13, 14:
                let moment = AppMemoryContext(isOwnSwitchPending: random.chance(85), isSecureInputInFrontmostApp: random.chance(8),
                                              triggerPressedAt: sometimeBefore(&random, tick))
                notePress(moment, run, &tally)
                triggerConfirmed(run, random.pick(Self.sources), seen: random.chance(60) ? front : seen, isRegular: true, moment: moment)
            case 15:
                secureInputEnded(run, moment: launcherMoment(&random, tick))
            case 16, 17, 18:
                launcherPageRead(run, &random, tick, seen: seen)
            default:
                let browser = front == Self.safari || front != Self.ghostty && random.chance(50)
                holdExpired(run, browser: browser, generation: run.tracker.activationGeneration, seen: seen, seenPID: nil,
                            moment: launcherMoment(&random, tick))
            }
        }
        save(recording, "random", run, start: start)
    }

    private func launcherPageRead(_ run: Run, _ random: inout Random, _ tick: Int, seen: String?) {
        let front = run.tracker.frontmostAppID
        let browser = front == Self.safari || front != Self.ghostty && random.chance(50)
        let watch = browser ? run.tracker.websiteWatch : run.tracker.programWatch
        let pid = watch?.pid ?? (browser ? 101 : 201)
        let generation = random.chance(85) ? (watch?.generation ?? run.tracker.activationGeneration) : random.within(0...5)
        run.sequence += 1
        let context: WebsiteContext = random.chance(15) ? .unknown
            : random.chance(35) ? .noRule : .rule(random.pick(browser ? Self.domains : Self.programs))
        let reading = WebsiteReading(pid: pid, generation: generation, sequence: run.sequence, context: context,
                                     paneID: browser ? nil : "%1")
        pageRead(run, browser: browser, reading: reading, seen: seen, seenPID: nil, moment: launcherMoment(&random, tick))
    }

    // MARK: Ids written two ways

    func recordComposedApps(_ recording: Recording) {
        let slotIDs = Set(Self.slots.map(InputRole.init(rawValue:)))
        let memory = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs, launcherSlot: .english)
        let composed = "com.example.caf\u{00E9}", decomposed = "com.example.cafe\u{0301}"
        do {
            let ownComposed = "dev.example.cmdim\u{00E9}", ownDecomposed = "dev.example.cmdime\u{0301}"
            let (run, start) = beginPanel(memory, ownApp: ownComposed, front: Self.editor)
            run.current = Self.abc
            sourceChanged(run, Self.pinyin, moment: AppMemoryContext())
            appActivated(run, app: ownDecomposed, seen: nil, isRegular: true, moment: AppMemoryContext())
            sourceChanged(run, Self.hiragana, moment: AppMemoryContext())
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start, extra: ["case": "own app id composed, the app coming to the front decomposed"])
        }
        do {
            let (run, start) = beginPanel(memory, front: composed)
            run.current = Self.abc
            sourceChanged(run, Self.pinyin, moment: AppMemoryContext())
            appActivated(run, app: Self.raycast, seen: nil, isRegular: true, moment: AppMemoryContext(), panelChangedAfter: 1)
            switchConfirmed(run, Self.abc, moment: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))
            appActivated(run, app: decomposed, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start,
                 extra: ["case": "the app under the panel composed before the panel opens, decomposed after it closes"])
        }
        recordComposedSources(recording, memory)
        do {
            let settings = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: slotIDs,
                                                 websiteRules: [WebsiteRule(domain: "example.com", target: .slot(.chinese))])
            let (run, start) = beginPanel(settings, front: Self.editor)
            run.current = Self.abc
            activate(run, app: composed, seen: nil, isRegular: true, browserPID: 101, terminalPID: nil, moment: AppMemoryContext(),
                     panelChangedAfter: nil)
            let reading = WebsiteReading(pid: 101, generation: run.tracker.activationGeneration, sequence: 1, context: .rule("example.com"))
            pageRead(run, browser: true, reading: reading, seen: decomposed, seenPID: 101, moment: AppMemoryContext())
            save(recording, "manual", run, start: start, extra: ["case": "a page read whose seen app is decomposed, the browser in front composed"])
        }
        recordMoreComposedApps(recording, memory)
    }

    /// A source a password field forced away from, which comes back with its id written the other way: once
    /// on its own when the field ends, once as the restore lands.
    private func recordComposedSources(_ recording: Recording, _ memory: AppActivationSettings) {
        let composed = "com.example.input.caf\u{00E9}", decomposed = "com.example.input.cafe\u{0301}"
        let secure = AppMemoryContext(isSecureInputInFrontmostApp: true)
        do {
            let (run, start) = beginPanel(memory, front: Self.editor)
            run.current = Self.abc
            sourceChanged(run, composed, moment: AppMemoryContext())
            sourceChanged(run, Self.abc, moment: secure)
            run.current = decomposed
            secureInputEnded(run, moment: AppMemoryContext())
            save(recording, "manual", run, start: start,
                 extra: ["case": "forced away by a password field composed, current decomposed when the field ends"])
        }
        do {
            let (run, start) = beginPanel(memory, front: Self.editor)
            run.current = Self.abc
            sourceChanged(run, composed, moment: AppMemoryContext())
            sourceChanged(run, Self.abc, moment: secure)
            secureInputEnded(run, moment: AppMemoryContext())
            switchConfirmed(run, decomposed, moment: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: AppMemoryContext())
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: AppMemoryContext())
            save(recording, "manual", run, start: start,
                 extra: ["case": "forced away by a password field composed, the restore lands decomposed"])
        }
    }

    /// Six more, added after the fifth recording, each meant to reach one comparison of ids in 95edfae (named in a
    /// comment above it). Composed is U+00E9, decomposed is e and U+0301.
    private func recordMoreComposedApps(_ recording: Recording, _ memory: AppActivationSettings) {
        let composed = "com.example.caf\u{00E9}", decomposed = "com.example.cafe\u{0301}"
        let quiet = AppMemoryContext()
        // AppMemory.swift:570; with memory per app on, the memory would give the same answer
        do {
            let forgetful = AppActivationSettings(restoresAfterPasswordField: true, slotIDs: memory.slotIDs, launcherSlot: .english)
            let (run, start) = beginPanel(forgetful, front: composed)
            run.current = Self.abc
            sourceChanged(run, Self.pinyin, moment: quiet)
            appActivated(run, app: Self.raycast, seen: nil, isRegular: true, moment: quiet, panelChangedAfter: 1)
            switchConfirmed(run, Self.abc, moment: AppMemoryContext(isOwnSwitchPending: true, isRestorePending: true))
            appActivated(run, app: decomposed, seen: nil, isRegular: true, moment: quiet)
            save(recording, "manual", run, start: start,
                 extra: ["case": "the app under the panel composed before the panel opens, decomposed after it closes; no memory per app"])
        }
        // AppMemory.swift:451, the app already in front
        do {
            let ruled = AppActivationSettings(remembersPerApp: true, rules: [AppRule(appID: composed, target: .slot(.english))],
                                              restoresAfterPasswordField: true, slotIDs: memory.slotIDs, launcherSlot: .english)
            let (run, start) = beginPanel(ruled, front: Self.editor)
            run.current = Self.hiragana
            appActivated(run, app: composed, seen: nil, isRegular: true, moment: quiet)
            sourceChanged(run, Self.pinyin, moment: quiet)
            appActivated(run, app: decomposed, seen: nil, isRegular: true, moment: quiet)
            save(recording, "manual", run, start: start,
                 extra: ["case": "an app with a rule for the English slot comes to the front composed, then is noticed again decomposed"])
        }
        recordMoreComposedSources(recording, memory)
    }

    private func recordMoreComposedSources(_ recording: Recording, _ memory: AppActivationSettings) {
        let composed = "com.example.input.caf\u{00E9}", decomposed = "com.example.input.cafe\u{0301}"
        let quiet = AppMemoryContext()
        let secure = AppMemoryContext(isSecureInputInFrontmostApp: true)
        // AppMemory.swift:397
        do {
            let (run, start) = beginPanel(memory, front: Self.editor)
            run.current = Self.pinyin
            sourceChanged(run, Self.abc, moment: quiet)
            sourceChanged(run, composed, moment: secure)
            run.current = decomposed
            secureInputEnded(run, moment: quiet)
            save(recording, "manual", run, start: start,
                 extra: ["case": "a password field puts its source in composed over ABC; current decomposed when the field ends"])
        }
        // AppMemory.swift:598-600
        do {
            let (run, start) = beginPanel(memory, front: Self.editor)
            run.current = Self.abc
            sourceChanged(run, decomposed, moment: quiet)
            sourceChanged(run, composed, moment: secure)
            secureInputEnded(run, moment: quiet)
            save(recording, "manual", run, start: start,
                 extra: ["case": "the user's source decomposed; under secure input the same source is reported composed"])
        }
        // AppMemory.swift:507
        do {
            let (run, start) = beginPanel(memory, front: Self.editor)
            run.current = Self.abc
            sourceChanged(run, decomposed, moment: quiet)
            appActivated(run, app: Self.chat, seen: nil, isRegular: true, moment: quiet)
            sourceChanged(run, composed, moment: quiet)
            appActivated(run, app: Self.editor, seen: nil, isRegular: true, moment: quiet)
            save(recording, "manual", run, start: start,
                 extra: ["case": "the editor remembers its source decomposed; the source as it comes back composed"])
        }
        // AppMemory.swift:318, in a browser waiting for its first page read, so that the generation shows a choice
        do {
            let browsing = AppActivationSettings(remembersPerApp: true, restoresAfterPasswordField: true, slotIDs: memory.slotIDs,
                                                 websiteRules: [WebsiteRule(domain: "example.com", target: .slot(.chinese))],
                                                 launcherSlot: .english)
            let (run, start) = beginPanel(browsing, front: Self.editor)
            run.current = Self.abc
            appActivated(run, app: Self.chrome, seen: nil, isRegular: true, moment: quiet)
            sourceChanged(run, composed, moment: quiet)
            sourceChanged(run, decomposed, moment: quiet)
            save(recording, "manual", run, start: start,
                 extra: ["case": "in a browser waiting for its first page read, a source chosen composed, then the same source reported decomposed"])
        }
    }
}
