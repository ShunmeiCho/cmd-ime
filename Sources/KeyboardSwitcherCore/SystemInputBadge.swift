#if os(macOS)
import Foundation

/// The preference behind macOS's badge. Tests stand in for it, so no test writes a system setting.
protocol SystemInputBadgePreference: AnyObject {
    /// What macOS goes by, whichever layer sets it (a configuration profile can pin it).
    var effectiveValue: Any? { get }
    /// What is stored where `write` writes, nil without the key.
    var storedValue: Any? { get }
    /// Nil removes the key.
    func write(_ value: Any?)
}

/// Where CmdIME notes what it did to that preference: the app's own defaults.
protocol SystemInputBadgeNotes: AnyObject {
    func object(forKey key: String) -> Any?
    func set(_ value: Any?, forKey key: String)
    func removeObject(forKey key: String)
}

extension UserDefaults: SystemInputBadgeNotes {}

/// Keeps macOS's badge hidden while CmdIME's bubble is on, and puts back what the user had. The
/// only system-wide preference CmdIME writes.
public final class SystemInputBadge {
    enum NoteKey {
        /// Set by CmdIME 0.18.4 and earlier, which wrote the Boolean `false` and noted no original.
        static let legacyMark = "systemInputBadgeHiddenByCmdIME"
        /// While CmdIME hides the badge: a dictionary with the value from before under "original",
        /// empty when the key was missing.
        static let before = "systemInputBadgeBeforeCmdIME"
        /// The user changed the value after CmdIME wrote it. Theirs stays until the bubble is
        /// turned off, which is how they hand the badge back to CmdIME.
        static let leftToUser = "systemInputBadgeLeftToUser"
    }

    private let version: OperatingSystemVersion
    private let preference: SystemInputBadgePreference
    private let notes: SystemInputBadgeNotes

    public convenience init() {
        self.init(version: ProcessInfo.processInfo.operatingSystemVersion,
                  preference: GlobalBadgePreference(), notes: UserDefaults.standard)
    }

    init(version: OperatingSystemVersion, preference: SystemInputBadgePreference, notes: SystemInputBadgeNotes) {
        self.version = version
        self.preference = preference
        self.notes = notes
    }

    /// Call at launch and whenever the bubble's setting may have changed. Where hiding backfires
    /// (`SystemInputIndicator.hidesBadge`) this undoes what an earlier CmdIME wrote.
    public func sync(bubbleOn: Bool) throws {
        if !bubbleOn { notes.removeObject(forKey: NoteKey.leftToUser) }
        try apply(hiding: bubbleOn && SystemInputIndicator.hidesBadge(on: version), bubbleOn: bubbleOn)
    }

    /// CmdIME is quitting for good: the user gets the badge back, the bubble's setting stays.
    public func restoreBeforeQuitting() throws {
        // A note from CmdIME means the bubble is on: turning it off takes the note away.
        try apply(hiding: false, bubbleOn: true)
    }

    private func apply(hiding: Bool, bubbleOn: Bool) throws {
        let stored = preference.storedValue
        let hasNote = notes.object(forKey: NoteKey.before) != nil
            || (notes.object(forKey: NoteKey.legacyMark) as? NSNumber)?.boolValue == true
        // CmdIME writes the Boolean `false` and nothing else, so any other value is the user's.
        let isOurs = hasNote && Self.isSame(stored, false)
        if hasNote, !isOurs {
            forgetOriginal()
            // Noted whether or not this run hides the badge: the next launch, or the next macOS, may.
            if bubbleOn { notes.set(true, forKey: NoteKey.leftToUser) }
        }
        let action = SystemInputIndicator.sync(
            bubbleOn: hiding && notes.object(forKey: NoteKey.leftToUser) == nil,
            isHidden: isOurs || SystemInputIndicator.isHidden(storedValue: preference.effectiveValue),
            hiddenByCmdIME: isOurs
        )
        switch action {
        case .keep:
            return
        case .hide:
            let note: [String: Any] = stored.map { ["original": $0] } ?? [:]
            notes.set(note, forKey: NoteKey.before)
            preference.write(false)
            guard SystemInputIndicator.isHidden(storedValue: preference.effectiveValue) else {
                preference.write(stored)
                forgetOriginal()
                throw SystemInputIndicator.WriteError.notApplied
            }
        case .restore:
            let original = (notes.object(forKey: NoteKey.before) as? [String: Any])?["original"]
            preference.write(original)
            guard Self.isSame(preference.storedValue, original) else {
                throw SystemInputIndicator.WriteError.notApplied
            }
            forgetOriginal()
            guard !SystemInputIndicator.isHidden(storedValue: preference.effectiveValue) else {
                throw SystemInputIndicator.WriteError.notApplied
            }
        }
    }

    private func forgetOriginal() {
        notes.removeObject(forKey: NoteKey.before)
        notes.removeObject(forKey: NoteKey.legacyMark)
    }

    /// Same value and same type: the number 0 and the Boolean `false` are equal objects, but only
    /// one of them can be CmdIME's.
    static func isSame(_ first: Any?, _ second: Any?) -> Bool {
        switch (first, second) {
        case (nil, nil):
            return true
        case let (first?, second?):
            let first = first as CFTypeRef
            let second = second as CFTypeRef
            return CFGetTypeID(first) == CFGetTypeID(second) && CFEqual(first, second)
        default:
            return false
        }
    }
}

private final class GlobalBadgePreference: SystemInputBadgePreference {
    private let key = SystemInputIndicator.preferenceKey as CFString

    // The SDK header says the App functions take no kCFPreferencesAnyApplication, but HIToolbox
    // itself reads this key that way (macOS 27.2), so reading it the same way shows what macOS sees.

    var effectiveValue: Any? {
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication)
        return CFPreferencesCopyAppValue(key, kCFPreferencesAnyApplication)
    }

    var storedValue: Any? {
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication)
        return CFPreferencesCopyValue(key, kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)
    }

    func write(_ value: Any?) {
        CFPreferencesSetAppValue(key, value.map { $0 as CFPropertyList }, kCFPreferencesAnyApplication)
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication)
    }
}
#endif
