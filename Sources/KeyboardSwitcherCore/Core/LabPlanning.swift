import CmdimeCore

/// One key going down or up in a gesture.
public struct LabStroke: Codable, Equatable, Sendable {
    public let keyCode: Int
    public let isDown: Bool
    public let flags: UInt64
    public let isModifier: Bool
    public let waitMs: Int

    var event: LabKeyEvent {
        LabKeyEvent(keyCode: keyCode, isDown: isDown, flags: flags, kind: isModifier ? .modifier : .key)
    }
}

/// Who made the switch: the running app, on the slot's own trigger, or the lab itself.
public enum LabRoute: String, Codable, Sendable {
    case app, direct
}

/// What one attempt at a slot does, and what its text is held against. The core decides all of it.
public struct LabPlan: Codable, Equatable, Sendable {
    /// Where the attempt starts, and the keys that show the source has the client.
    public struct Start: Codable, Equatable, Sendable {
        public let source: InputSourceInfo
        public let keyCodes: [Int]
        public let commitKeyCode: Int?
        let expectation: LabExpectation?
    }

    public let target: InputSourceInfo
    public let route: LabRoute
    /// The trigger as the settings name it.
    public let trigger: String
    /// The physical keys pressed; nil when the attempt presses none.
    public let gesture: String?
    public let strokes: [LabStroke]
    public let start: Start
    public let startsFromTarget: Bool
    let isTelling: Bool
    public let expectation: LabExpectation?
    public let keyCodes: [Int]
    public let commitKeyCode: Int?
    public let expectedText: String

    /// Nil when no installed source stands for the slot.
    public static func forSlot(
        _ slot: InputRole, config: SwitcherConfig, sources: [InputSourceInfo], selectsItself: Bool = false, selectsAgain: Bool = false
    ) -> LabPlan? {
        config.ask("lab.plan", [
            "slot": slot, "sources": sources, "selectsItself": selectsItself, "selectsAgain": selectsAgain,
        ])
    }

    /// What the text says about the switch.
    public struct Outcome: Decodable, Equatable, Sendable {
        public let verdict: LabVerdict
        /// The text is what the slot should give, whoever made the switch.
        public let matched: Bool
        /// The text itself when it matched, since several are right; else an example.
        public let expectedText: String
    }

    /// The baseline is nil when the run was told not to look at the start.
    public func outcome(before: String, baseline: String?, text: String) -> Outcome {
        Core.ask("lab.outcome", ["plan": self, "before": before, "baseline": baseline, "text": text],
                 otherwise: Outcome(verdict: .notJudged, matched: false, expectedText: expectedText))
    }

    /// The flags a modifier key has while it is held on its own.
    public static func modifierFlags(keyCode: Int) -> UInt64 {
        Core.ask("lab.modifierFlags", ["keyCode": keyCode], otherwise: 0)
    }
}
