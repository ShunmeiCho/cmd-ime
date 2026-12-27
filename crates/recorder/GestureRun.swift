// Plays one plan into a fresh old EventTapMonitor and writes down, step by step, what it did: which
// binding fired with which evidence epoch, what became of the event, whether Caps Lock was reported.
//
// Swift says nothing like "binding i fired". A switch reports its slot, and each binding has slots of
// its own (Board), so the slot names the binding; a peek reports nothing but that it happened, and at
// most one binding peeks. The epoch is the evidence epoch the old build passed with the action: while
// the switch reports, the recorder makes the epoch it expects the current one, and onTriggeredSwitch
// says whether it was. The state that epoch is read from is the old build's own, made visible by the
// visibility patch; a peek's epoch can only be read from there.

import AppKit
import XCTest
@testable import KeyboardSwitcherCore

struct Outcome {
    let input: J
    let answers: J
    let counts: [String: Int]
}

/// Lets the caret read stand-in wait until the plan lets it go.
final class ReadGate: @unchecked Sendable {
    private let semaphore = DispatchSemaphore(value: 0)
    private let holds: Bool

    init(holds: Bool) {
        self.holds = holds
    }

    func pass() {
        if holds { semaphore.wait() }
    }

    func open() {
        if holds { semaphore.signal() }
    }
}

private final class Flag: @unchecked Sendable {
    var isUp = false
}

final class GestureRun {
    static let outcomes = ["fire.tap", "fire.double", "fire.flush", "fire.chord", "fire.peek", "epoch.none", "epoch.old",
                           "fate.swallow", "fate.spaceFirst", "capsLock", "settle", "startsEpoch", "keepsEpoch"]
    /// What a dropWaitingTap step found: a waiting tap it dropped, one outside its window, or none.
    static let dropOutcomes = ["drop.dropped", "drop.kept", "drop.none"]
    /// A live flush timer must have this much left before a step, and a step must take less than the
    /// difference, or the timer could fire inside a step that did not mean to wait.
    private static let margin = 0.06
    private static let longestStep = 0.04

    private struct Stall: Error {
        let reason: String
    }
    /// Why plays were tried again, over the whole recording, for the tally.
    nonisolated(unsafe) static var stalls: [String: Int] = [:]
    static let stallReasons = ["timer due at a step", "step ran long before its fires were read", "step ran long",
                               "timer started late"]
    private struct TooNear: Error {}
    private struct Before {
        let trigger: UUID
        let press: [Int: UUID]
        let pending: UUID?
    }
    private enum Kind {
        case settle, modifier(Int), key, other
    }
    private struct Owner {
        let index: Int
        let kind: Kind
        let before: Before
        /// The epoch made current while the switch reports.
        let used: UUID
        let probed: Bool
    }

    private let plan: Plan
    private let gate: ReadGate
    private let sources: MadeUpSources
    private var config: SwitcherConfig
    private var monitor: EventTapMonitor!
    private var clock: TimeInterval = 0
    private var globalHandler: ((NSEvent) -> Void)?
    private var localHandler: ((NSEvent) -> NSEvent?)?
    /// pressedAt: the monitor's pendingTriggerAt while the switch reports, the press that asked for it.
    private var switches: [(role: String, triggered: Bool, pressedAt: TimeInterval?)] = []
    /// The clock when onTriggerPress was called during the step being taken.
    private var press: TimeInterval?
    private var peeks = 0
    private var capsReports: [Bool] = []
    private var posted: [CGEvent] = []
    private var messages = 0
    private var kanaKeys = 0
    private var epochs: [UUID: Int] = [:]
    private var steps: [J] = []
    private var answers: [[String: J]] = []
    private var anchor: (timer: Timer, at: Int, window: Int)?
    private var held: Owner?
    private var counts: [String: Int] = [:]

    /// Nil when a time of the plan lands too near a window the old build really waits for; a stalled
    /// machine only makes it try again.
    static func outcome(of plan: Plan) -> Outcome? {
        for _ in 0..<6 {
            let run = GestureRun(plan)
            defer { run.finish() }
            do {
                return try run.play()
            } catch is TooNear {
                return nil
            } catch let stall as Stall {
                stalls[stall.reason, default: 0] += 1
                continue
            } catch {
                preconditionFailure("a play failed: \(error)")
            }
        }
        preconditionFailure("the machine stalled six times running; record again when it is quieter")
    }

    private init(_ plan: Plan) {
        self.plan = plan
        gate = ReadGate(holds: plan.holdsRead)
        sources = MadeUpSources(GestureWorld.sources, current: plan.current)
        config = GestureWorld.config(plan.board, autoSpace: plan.autoSpace)
        monitor = EventTapMonitor(
            config: config, inputSources: sources,
            addGlobalMouseDownMonitor: { [weak self] _, handler in
                self?.globalHandler = handler
                return "global"
            },
            addLocalMouseDownMonitor: { [weak self] _, handler in
                self?.localHandler = handler
                return "local"
            },
            removeMouseDownMonitor: { [weak self] token in
                if (token as? String) == "global" { self?.globalHandler = nil } else { self?.localHandler = nil }
            },
            now: { [weak self] in self?.clock ?? 0 }
        )
        listen()
        monitor.installMouseDownMonitor()
        epochs[monitor.triggerEvidenceEpoch] = 0
    }

    private func listen() {
        monitor.onSwitch = { [weak self] role, _ in
            guard let self else { return }
            self.switches.append((role.rawValue, false, self.monitor.pendingTriggerAt))
        }
        monitor.onTriggerPress = { [weak self] in
            guard let self else { return }
            precondition(self.press == nil, "one step pressed two triggers")
            self.press = self.clock
        }
        monitor.onTriggeredSwitch = { [weak self] role, _, _ in
            guard let self, let last = self.switches.last, last.role == role.rawValue else {
                preconditionFailure("a triggered switch came without its switch")
            }
            self.switches[self.switches.count - 1].triggered = true
        }
        monitor.onPeek = { [weak self] in self?.peeks += 1 }
        monitor.onCapsLockChange = { [weak self] in self?.capsReports.append($0) }
        monitor.onMessage = { [weak self] _ in self?.messages += 1 }
        monitor.onSilentSwitch = { _ in preconditionFailure("no switch here is silent") }
        monitor.autoSpaceKeyPoster = { [weak self] in self?.posted.append($0) }
        monitor.kanaKeyPoster = { [weak self] in self?.kanaKeys += 1 }
        let gate = gate
        if let text = plan.reader {
            monitor.characterBeforeCaret = { gate.pass(); return text }
        }
    }

    private func finish() {
        monitor.stop()
        for _ in 0..<8 { gate.open() }
        monitor = nil
    }

    private func play() throws -> Outcome {
        let bindings = J.encoded(config.bindings)
        for step in plan.steps {
            if let anchor {
                let since = step.at - anchor.at
                if abs(since - anchor.window) < 40 { throw TooNear() }
                if since > anchor.window { try settle() }
            }
            try take(step)
        }
        if anchor != nil { try settle() }
        precondition(held == nil, "a step held the main queue to the end")
        precondition(kanaKeys == 0, "a Kana key would have been posted")
        return Outcome(input: obj(["bindings": bindings, "steps": .array(steps)]), answers: .array(answers.map { J.object($0) }),
                       counts: counts)
    }

    private func snapshot() -> Before {
        Before(trigger: monitor.triggerEvidenceEpoch, press: monitor.modifierEvidenceEpochs, pending: monitor.pendingTapEvidenceEpoch)
    }

    private func count(_ key: String) {
        counts[key, default: 0] += 1
    }

    // MARK: Steps

    private func take(_ step: Step) throws {
        if let anchor, anchor.timer.fireDate.timeIntervalSinceNow < Self.margin { throw Stall(reason: "timer due at a step") }
        let started = Date()
        let hadAnchor = anchor != nil
        clock = Double(step.at) / 1000
        let before = snapshot()
        let wasPending = monitor.isSwitchPending
        posted = []
        press = nil
        if held != nil {
            guard case .down = step.act else {
                preconditionFailure("only a key that fires nothing may follow a step that holds the main queue")
            }
        }
        var startsEpoch: Bool?
        var fate: String?
        switch step.act {
        case let .update(board):
            config = GestureWorld.config(board, autoSpace: plan.autoSpace)
            monitor.updateConfig(config)
            let changed = monitor.triggerEvidenceEpoch != before.trigger
            if changed { epochs[monitor.triggerEvidenceEpoch] = epochs.count }
            startsEpoch = changed
            count(changed ? "startsEpoch" : "keepsEpoch")
        case .releaseRead:
            gate.open()
            drain()
            precondition(switches.isEmpty && peeks == 0 && capsReports.isEmpty, "letting the read go set something off")
            return
        default:
            fate = perform(step.act)
        }
        if let fate, fate != "pass" { count("fate.\(fate)") }
        let requested = !wasPending && monitor.isSwitchPending
        let kind = Self.kind(of: step.act)
        let used = candidate(kind, before) ?? before.trigger
        if requested { monitor.triggerEvidenceEpoch = used }
        let index = append(stepJSON(step, startsEpoch: startsEpoch), fate: fate)
        if let press {
            answers[index]["press"] = .double(press)
            self.press = nil
        }
        let owner = Owner(index: index, kind: kind, before: before, used: used, probed: requested)
        if step.holdsDrain {
            precondition(held == nil && requested, "a held step must start a switch")
            held = owner
            injectSpace()
        } else {
            drain()
            // A step that took this long may have let the flush timer fire inside it; what fired would then
            // be put down to the step.
            if hadAnchor, Date().timeIntervalSince(started) > Self.longestStep {
                throw Stall(reason: "step ran long before its fires were read")
            }
            let reported = !switches.isEmpty
            if let earlier = held {
                precondition(!requested && fate != "swallow", "a second switch would supersede the held one")
                settleFires(earlier, at: index)
                held = nil
            } else {
                settleFires(owner, at: index)
            }
            if requested || reported { injectSpace() }
        }
        if hadAnchor, Date().timeIntervalSince(started) > Self.longestStep { throw Stall(reason: "step ran long") }
        try follow(at: step.at)
    }

    private func settle() throws {
        let before = snapshot()
        let used = before.pending ?? before.trigger
        monitor.triggerEvidenceEpoch = used
        let deadline = Date(timeIntervalSinceNow: 2)
        while monitor.pendingSingleTapTimer?.isValid == true {
            precondition(Date() < deadline, "the flush timer never fired")
            RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.002))
        }
        drain()
        precondition(press == nil, "a flushed tap is dated by its release, not pressed again")
        count("settle")
        let index = append(obj(["step": "settle"]), fate: nil)
        let reported = !switches.isEmpty
        settleFires(Owner(index: index, kind: .settle, before: before, used: used, probed: true), at: index)
        if reported { injectSpace() }
        anchor = nil
    }

    private func perform(_ act: Act) -> String? {
        switch act {
        case let .flags(key, flags, _, own):
            let event = GestureWorld.event(key, down: true, flags: flags, typed: "", isRepeat: false, own: own, type: .flagsChanged)
            return fate(of: monitor.handleFlagsChangedForTesting(event), event)
        case let .down(key, flags, typed, isRepeat, own):
            let event = GestureWorld.event(key, down: true, flags: flags, typed: typed, isRepeat: isRepeat, own: own)
            return fate(of: monitor.handleKeyDownForTesting(event), event)
        case let .up(key, flags, own):
            let event = GestureWorld.event(key, down: false, flags: flags, typed: "", isRepeat: false, own: own)
            return fate(of: monitor.handleKeyUpForTesting(event), event)
        case let .click(local):
            point(GestureWorld.click(), local: local)
        case let .scroll(local):
            point(GestureWorld.scroll(), local: local)
        case let .capture(isOn):
            monitor.isCapturingShortcut = isOn
        case .stop:
            // The listener stops and starts again; start() itself would read the real Caps Lock.
            monitor.stop()
            monitor.installMouseDownMonitor()
        case let .tapReenabled(byUser):
            let event = GestureWorld.event(0, down: true, flags: 0, typed: "", isRepeat: false, own: false)
            guard let proxy = OpaquePointer(bitPattern: 1) else { preconditionFailure("no proxy") }
            let back = monitor.handleEvent(proxy: proxy, type: byUser ? .tapDisabledByUserInput : .tapDisabledByTimeout, event: event)
            precondition(back?.takeUnretainedValue() === event, "a tap-disabled event is not passed on")
        case let .dropWaitingTap(madeSince, before):
            let wasWaiting = monitor.pendingSingleTapTimer != nil
            monitor.dropWaitingTap(madeSince: Double(madeSince) / 1000, before: Double(before) / 1000)
            count(!wasWaiting ? "drop.none" : monitor.pendingSingleTapTimer == nil ? "drop.dropped" : "drop.kept")
        case .update, .releaseRead:
            preconditionFailure("handled by take")
        }
        return nil
    }

    private func point(_ event: NSEvent, local: Bool) {
        if local {
            guard let handler = localHandler else { preconditionFailure("no local mouse monitor") }
            precondition(handler(event) === event, "the local monitor keeps the event")
        } else {
            guard let handler = globalHandler else { preconditionFailure("no global mouse monitor") }
            handler(event)
        }
    }

    private func fate(of result: Unmanaged<CGEvent>?, _ event: CGEvent) -> String {
        let posts = posted
        posted = []
        guard let result else {
            if posts.isEmpty { return "swallow" }
            let key = event.getIntegerValueField(.keyboardEventKeycode)
            precondition(posts.map { $0.getIntegerValueField(.keyboardEventKeycode) } == [49, 49, key]
                && posts.map { $0.type } == [.keyDown, .keyUp, .keyDown]
                && posts.allSatisfy { EventTapMonitor.isOwnSyntheticEvent($0) },
                "auto space posted something else")
            return "spaceFirst"
        }
        precondition(result.takeUnretainedValue() === event && posts.isEmpty, "the event came back changed")
        return "pass"
    }

    // MARK: The main queue and the flush timer

    private func drain() {
        // Counted turns alone run out on a busy machine, where a timer fires late; a switch in flight ends within
        // EventTapMonitor.pendingSwitchBudget either way, so the wait is bounded by time as well.
        var rounds = 0
        let deadline = Date(timeIntervalSinceNow: 3)
        repeat {
            turn()
            rounds += 1
            precondition(rounds < 2000 || Date() < deadline, "the main queue never settled")
        } while monitor.isSwitchPending || (isReading && !plan.holdsRead)
        turn()
    }

    private var isReading: Bool {
        if case .reading = monitor.autoSpace.phase { return true }
        return false
    }

    private func turn() {
        let flag = Flag()
        DispatchQueue.main.async { flag.isUp = true }
        let deadline = Date(timeIntervalSinceNow: 2)
        while !flag.isUp {
            precondition(Date() < deadline, "the main queue did not run")
            RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.001))
        }
    }

    /// Notes a flush timer the step scheduled, with the window it waits.
    private func follow(at time: Int) throws {
        guard let timer = monitor.pendingSingleTapTimer, timer.isValid else {
            anchor = nil
            return
        }
        if let anchor, anchor.timer === timer { return }
        let remaining = timer.fireDate.timeIntervalSinceNow
        let window = remaining > 0.285 ? 350 : 220
        if remaining < Double(window) / 1000 - 0.03 { throw Stall(reason: "timer started late") }
        anchor = (timer, time, window)
    }

    // MARK: What fired

    private static func kind(of act: Act) -> Kind {
        switch act {
        case let .flags(key, _, _, _): .modifier(key)
        case .down: .key
        default: .other
        }
    }

    /// The epoch the old build passes with an action fired by this step, by the state before it.
    private func candidate(_ kind: Kind, _ before: Before) -> UUID? {
        switch kind {
        case .settle: before.pending
        case let .modifier(key): before.press[key]
        case .key: before.trigger
        case .other: nil
        }
    }

    /// The same, with the one rule the old build adds: a double tap whose taps lie in different epochs
    /// proves nothing (EventTapMonitor.swift, handleFlagsChanged, the evidenceEpoch line of .trigger).
    private func expected(_ kind: Kind, _ binding: KeyBinding, _ before: Before) -> UUID? {
        guard case let .modifier(key) = kind else { return candidate(kind, before) }
        let press = before.press[key]
        return binding.trigger.gesture == .doubleTap && before.pending != press ? nil : press
    }

    private func settleFires(_ owner: Owner, at index: Int) {
        let real = owner.before.trigger
        if owner.probed {
            monitor.triggerEvidenceEpoch = real
            // The real comparison would have failed: the old build cancels auto space then.
            if owner.used != real, switches.contains(where: { $0.triggered }) { monitor.cancelAutoSpace() }
        }
        precondition(messages == switches.count, "a switch did not go through")
        precondition(switches.count + peeks <= 1, "one step fired twice")
        precondition(capsReports.count <= 1, "Caps Lock was reported twice")
        precondition(!monitor.isCapturingShortcut || switches.isEmpty && peeks == 0, "a binding fired while recording")
        var fired: [J] = []
        for change in switches {
            let number = bindingIndex(role: change.role)
            let expectedEpoch = expected(owner.kind, config.bindings[number], owner.before)
            precondition((expectedEpoch == owner.used) == change.triggered,
                         "the evidence epoch is not the one the old build's state says")
            fired.append(fire(number, epoch: change.triggered ? owner.used : nil, pressedAt: change.pressedAt, owner))
        }
        if peeks > 0 {
            fired.append(fire(peekIndex(), epoch: nil, pressedAt: nil, owner))
        }
        answers[owner.index]["fired"] = .array(fired)
        if let isOn = capsReports.first {
            answers[index]["capsLock"] = .bool(isOn)
            count("capsLock")
        }
        switches = []
        peeks = 0
        messages = 0
        capsReports = []
    }

    private func fire(_ number: Int, epoch: UUID?, pressedAt: TimeInterval?, _ owner: Owner) -> J {
        let binding = config.bindings[number]
        switch owner.kind {
        case .settle: count("fire.flush")
        case .modifier: count(binding.trigger.gesture == .doubleTap ? "fire.double" : "fire.tap")
        case .key: count("fire.chord")
        case .other: preconditionFailure("only key events and the end of a wait fire (answer \(owner.index))")
        }
        if binding.action.type == .showIndicator {
            // The old build shows the indicator without saying which epoch asked for it, or when.
            count("fire.peek")
            return obj(["binding": .int(number)])
        }
        guard let pressedAt else { preconditionFailure("a trigger's switch came without the time of its press") }
        guard let epoch else {
            count("epoch.none")
            return obj(["binding": .int(number), "pressedAt": .double(pressedAt)])
        }
        guard let value = epochs[epoch] else { preconditionFailure("an epoch the recorder never saw") }
        if epoch != owner.before.trigger { count("epoch.old") }
        return obj(["binding": .int(number), "epoch": .int(value), "pressedAt": .double(pressedAt)])
    }

    private func bindingIndex(role: String) -> Int {
        let found = config.bindings.indices.filter { number in
            let action = config.bindings[number].action
            switch action.type {
            case .switchInputSource: return action.role?.rawValue == role
            case .toggleSlots: return (action.roles ?? []).contains { $0.rawValue == role }
            default: return false
            }
        }
        precondition(found.count == 1, "the slot \(role) does not name one binding")
        return found[0]
    }

    private func peekIndex() -> Int {
        let found = config.bindings.indices.filter { config.bindings[$0].action.type == .showIndicator }
        precondition(found.count == 1, "a peek fired but \(found.count) bindings peek")
        return found[0]
    }

    // MARK: Writing it down

    private func append(_ step: J, fate: String?) -> Int {
        steps.append(step)
        var answer: [String: J] = ["fired": .array([])]
        if let fate { answer["fate"] = .string(fate) }
        answers.append(answer)
        return answers.count - 1
    }

    /// Where auto space stands after a switch was asked for or confirmed. A switch request ends the
    /// last chance of a space and a confirmed trigger switch may arm a new one; the core leaves both to
    /// the platform, so the vector tells it the old build's state.
    private func injectSpace() {
        var fields: [String: J] = ["step": "armSpace"]
        switch monitor.autoSpace.phase {
        case .idle:
            fields["direction"] = "intoLatin"
            fields["before"] = "noSpaceNeeded"
        case let .reading(_, direction):
            fields["direction"] = .string(Self.name(direction))
        case let .spaceBeforeNextKey(direction):
            fields["direction"] = .string(Self.name(direction))
            fields["before"] = direction == .intoLatin ? "han" : "asciiLetterOrDigit"
        }
        _ = append(.object(fields), fate: nil)
    }

    private static func name(_ direction: AutoSpace.Direction) -> String {
        switch direction {
        case .intoLatin: "intoLatin"
        case .intoChinese: "intoChinese"
        }
    }

    private func stepJSON(_ step: Step, startsEpoch: Bool?) -> J {
        stepFields(step, startsEpoch: startsEpoch).compacted
    }

    private func stepFields(_ step: Step, startsEpoch: Bool?) -> J {
        let at = J.double(Double(step.at) / 1000)
        switch step.act {
        case let .flags(key, flags, _, own):
            return obj(["step": "flags", "key": .int(key), "flags": .int(Int(flags)), "at": at, "own": own ? true : .null])
        case let .down(key, flags, typed, isRepeat, own):
            return obj(["step": "down", "key": .int(key), "flags": .int(Int(flags)), "at": at, "typed": .string(typed),
                        "repeat": isRepeat ? true : .null, "own": own ? true : .null])
        case let .up(key, flags, own):
            return obj(["step": "up", "key": .int(key), "flags": .int(Int(flags)), "at": at, "own": own ? true : .null])
        case .click:
            return obj(["step": "click"])
        case .scroll:
            return obj(["step": "scroll"])
        case let .capture(isOn):
            return obj(["step": "capture", "on": .bool(isOn)])
        case .stop:
            return obj(["step": "stop"])
        case .tapReenabled:
            return obj(["step": "tapReenabled"])
        case let .dropWaitingTap(madeSince, before):
            return obj(["step": "dropWaitingTap", "madeSince": .double(Double(madeSince) / 1000),
                        "before": .double(Double(before) / 1000)])
        case .update:
            return obj(["step": "bindings", "bindings": J.encoded(config.bindings), "startsEpoch": .bool(startsEpoch ?? false)])
        case .releaseRead:
            preconditionFailure("letting a read go is not a step of the core")
        }
    }
}
