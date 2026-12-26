import Foundation

/// The badge macOS 14 and later draw under the text cursor whenever the input source changes,
/// CmdIME's own switches included: the change itself raises it, so nothing in the switch path
/// can leave it out. The only off switch is the hidden global preference
/// `TSMLanguageIndicatorEnabled` (where `defaults write -g` writes), and a missing key means the
/// badge shows. Apps already open keep showing it until they relaunch; with it off, Control+Space
/// falls back to the older chooser in the middle of the screen.
public enum SystemInputIndicator {
    static let preferenceKey = "TSMLanguageIndicatorEnabled"

    /// Reads a stored value however it was written: a Boolean (CmdIME, `-bool`), a number
    /// (`-int`), or a string (a bare `defaults write ... 0` stores "0").
    static func isHidden(storedValue: Any?) -> Bool {
        switch storedValue {
        case let flag as Bool:
            return !flag
        case let number as NSNumber:
            return !number.boolValue
        case let text as String:
            return ["0", "false", "no"].contains(text.lowercased())
        default:
            return false
        }
    }

    public enum Sync: Equatable {
        case hide, restore, keep
    }

    /// macOS's badge stays hidden while CmdIME's bubble is on, so a switch shows one bubble, and
    /// comes back when the bubble goes off. Restoring undoes only a value CmdIME wrote: a badge the
    /// user hid by hand stays hidden.
    public static func sync(bubbleOn: Bool, isHidden: Bool, hiddenByCmdIME: Bool) -> Sync {
        if bubbleOn { return isHidden ? .keep : .hide }
        return isHidden && hiddenByCmdIME ? .restore : .keep
    }

    /// Where the badge is left alone. On macOS 27.0 an explicit `false` makes the badge appear and
    /// a missing key keeps it away (measured, issue #9), so hiding it there does the opposite. 27.1
    /// was never measured and is treated the same: not writing leaves such a Mac as it is without
    /// CmdIME. On 27.2 a missing key shows the badge again and code analysis has `false` hiding it.
    private static let versionsLeftAlone = AppVersion("27.0")..<AppVersion("27.2")

    /// Whether CmdIME hides macOS's badge on this version of macOS; before macOS 14 there is none.
    public static func hidesBadge(on version: OperatingSystemVersion) -> Bool {
        let version = AppVersion("\(version.majorVersion).\(version.minorVersion)")
        return version >= AppVersion("14.0") && !versionsLeftAlone.contains(version)
    }

    public enum WriteError: Error {
        /// macOS still reports the old value after the write (a configuration profile can pin it).
        case notApplied
    }
}
