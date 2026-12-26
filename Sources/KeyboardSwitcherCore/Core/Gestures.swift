import CmdimeCore
import Foundation

/// How long a tap may take and how long it waits for a second one, in seconds.
public enum TapTiming {
    private struct Timings: Decodable {
        let doubleTapWindow: TimeInterval
        let doubleTapOnlyWindow: TimeInterval
        let maximumTapHold: TimeInterval
    }

    private static let timings: Timings = Core.ask(
        "gesture.timings", otherwise: Timings(doubleTapWindow: 0, doubleTapOnlyWindow: 0, maximumTapHold: 0)
    )

    /// The window a single tap waits for a second tap.
    public static let doubleTapWindow = timings.doubleTapWindow
    /// The window on a key whose only binding is a double tap.
    static let doubleTapOnlyWindow = timings.doubleTapOnlyWindow
    /// A modifier held longer than this is held for something else, not tapped.
    static let maximumTapHold = timings.maximumTapHold
}

/// A key a remap posts.
struct PostedKey: Decodable, Equatable, Sendable {
    let keyCode: Int
    let flags: UInt64

    /// The key each binding posts, nil for one that posts nothing.
    static func all(for bindings: [KeyBinding]) -> [PostedKey?] {
        Core.ask("gesture.postedKeys", ["bindings": bindings], otherwise: bindings.map { _ in nil })
    }
}

/// Auto space (issue #10): a space between Chinese and Latin text when a trigger crosses from one to the
/// other. The arbiter keeps the state; these are the two questions around it.
enum AutoSpace {
    /// Whether a switch goes into Chinese (true) or out of it (false), nil when it crosses no boundary.
    static func crossing(from previous: InputSourceInfo?, to target: InputSourceInfo) -> Bool? {
        Core.ask("autoSpace.crossing", ["previous": previous, "target": target], as: String?.self).map { $0 == "intoChinese" }
    }

    static func classify(_ beforeCaret: String?) -> Arbiter.BeforeCaret {
        switch Core.ask("autoSpace.before", ["text": beforeCaret], as: String?.self) {
        case "han": .han
        case "asciiLetterOrDigit": .asciiLetterOrDigit
        case "noSpaceNeeded": .noSpaceNeeded
        default: .unknown
        }
    }
}

extension SwitcherConfig {
    /// Whether a trigger pressed under these settings proves nothing about the next ones.
    func startsEpoch(with next: SwitcherConfig) -> Bool {
        ask("triggers.startsEpoch", ["next": next], otherwise: true)
    }
}
