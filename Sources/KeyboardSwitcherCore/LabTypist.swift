import Foundation

/// What has the keyboard focus, as read just now.
public struct LabFocus {
    public let processID: Int32
    /// The file shown by the window or page holding the focused element; nil when it shows none.
    public let document: URL?
    /// The focused element takes text the way the scratch draft does. An address bar or a find
    /// field in the same window does not.
    public let isTextArea: Bool
    /// The focused element itself, so text is read from and written to this one element and never
    /// to whatever has the focus a moment later.
    public let element: AnyObject

    public init(processID: Int32, document: URL?, isTextArea: Bool, element: AnyObject) {
        self.processID = processID
        self.document = document
        self.isTextArea = isTextArea
        self.element = element
    }
}

/// One keyboard event the lab sends.
public struct LabKeyEvent: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case key
        /// A modifier tap travels as a flags change.
        case modifier
        /// The Kana key of a switch, marked as CmdIME's own so a running CmdIME leaves it alone.
        case kana
    }

    public let keyCode: Int
    public let isDown: Bool
    /// Raw `CGEventFlags`.
    public let flags: UInt64
    public let kind: Kind

    public init(keyCode: Int, isDown: Bool, flags: UInt64 = 0, kind: Kind = .key) {
        self.keyCode = keyCode
        self.isDown = isDown
        self.flags = flags
        self.kind = kind
    }
}

/// Everything the lab does to the outside world while typing, so a test can stand in for it.
public protocol LabDesktop {
    /// nil when the focus cannot be read.
    func focus() -> LabFocus?
    func post(_ event: LabKeyEvent)
    /// nil when the element's text cannot be read.
    func text(of element: AnyObject) -> String?
    /// False when the element refuses the text.
    func setText(_ text: String, of element: AnyObject) -> Bool
    func wait(milliseconds: Int)
}

/// Why the lab stopped before it was done.
public enum LabStop: Error, Equatable, Sendable {
    /// The scratch draft never got the focus, so no key was sent.
    case draftNotConfirmed
    case focusMoved
    case focusUnreadable
    case draftNotEmptied
    /// The process started to select `source` did not do it.
    case notSelected(source: String, reason: String)

    public var exitCode: Int32 {
        switch self {
        case .draftNotConfirmed: 7
        case .focusMoved, .focusUnreadable: 8
        case .draftNotEmptied: 10
        case .notSelected: 11
        }
    }

    public func message(client: String) -> String {
        switch self {
        case .draftNotConfirmed:
            "the lab's own draft in \(client) did not get the keyboard focus, so nothing was typed."
        case .focusMoved:
            "the keyboard focus left the lab's own draft in \(client), so the run stopped."
        case .focusUnreadable:
            "the lab could not read what has the keyboard focus in \(client), so the run stopped."
        case .draftNotEmptied:
            "the lab's own draft in \(client) could not be emptied, so the run stopped."
        case let .notSelected(source, reason):
            "the lab could not select \(source), so the run stopped: \(reason)"
        }
    }
}

/// The only way the lab types. It exists once the scratch draft of this run is confirmed to have
/// the focus, and it checks the same draft again right before every press: the user can click away
/// at any moment, and a key must never land in whatever they clicked on.
public final class LabTypist {
    private let desktop: any LabDesktop
    private let draft: URL
    private let processID: Int32

    /// Waits for `draft` to get the focus and sends nothing until then.
    public init(confirming draft: URL, on desktop: any LabDesktop, timeoutMs: Int = 8000) throws {
        self.desktop = desktop
        self.draft = draft
        var waited = 0
        while true {
            if let focus = desktop.focus(), Self.shows(draft, focus) {
                processID = focus.processID
                return
            }
            guard waited < timeoutMs else { throw LabStop.draftNotConfirmed }
            desktop.wait(milliseconds: 100)
            waited += 100
        }
    }

    private static func shows(_ draft: URL, _ focus: LabFocus) -> Bool {
        guard focus.isTextArea, let document = focus.document, document.isFileURL else { return false }
        return document.resolvingSymlinksInPath().path == draft.resolvingSymlinksInPath().path
    }

    /// The draft's element, provided it has the focus right now. Every key and every look at the draft comes through
    /// here first, so none follows once the core has failed: what is left to do may rest on an answer it never gave.
    private func focusedDraft() throws -> AnyObject {
        if let fault = CoreFault.first { throw fault }
        guard let focus = desktop.focus() else { throw LabStop.focusUnreadable }
        guard focus.processID == processID, Self.shows(draft, focus) else { throw LabStop.focusMoved }
        return focus.element
    }

    /// The release always follows its press, wherever the focus went in between: a key left down
    /// would repeat into the next app.
    public func press(_ keyCode: Int) throws {
        _ = try focusedDraft()
        desktop.post(LabKeyEvent(keyCode: keyCode, isDown: true))
        desktop.wait(milliseconds: 30)
        desktop.post(LabKeyEvent(keyCode: keyCode, isDown: false))
        desktop.wait(milliseconds: 30)
    }

    public func tapModifier(_ keyCode: Int, flags: UInt64) throws {
        _ = try focusedDraft()
        desktop.post(LabKeyEvent(keyCode: keyCode, isDown: true, flags: flags, kind: .modifier))
        desktop.wait(milliseconds: 60)
        desktop.post(LabKeyEvent(keyCode: keyCode, isDown: false, kind: .modifier))
    }

    /// Sends a gesture. Every key that went down comes up again, wherever the focus went in between, and
    /// nothing more goes down once it left.
    public func play(_ strokes: [LabStroke]) throws {
        var held: Set<Int> = []
        var stop: (any Error)?
        for stroke in strokes {
            if stroke.isDown {
                if stop == nil {
                    do { _ = try focusedDraft() } catch { stop = error }
                }
                guard stop == nil else { continue }
                held.insert(stroke.keyCode)
            } else if held.remove(stroke.keyCode) == nil {
                continue
            }
            desktop.post(stroke.event)
            desktop.wait(milliseconds: stroke.waitMs)
        }
        if let stop { throw stop }
    }

    /// Moves to `target`, with the Kana key first when its input method needs one. `select` only
    /// selects: a key sent from there would miss the check made here.
    public func enter(
        _ target: InputSourceInfo,
        current: InputSourceInfo?,
        userRecipes: [ActivationRecipe],
        select: () throws -> Void
    ) throws {
        if SwitchActivationPolicy.needsKanaPrelude(target: target, current: current, userRecipes: userRecipes) {
            _ = try focusedDraft()
            for isDown in [true, false] {
                desktop.post(LabKeyEvent(keyCode: SwitchActivationPolicy.kanaKeyCode, isDown: isDown, kind: .kana))
            }
            let delay = SwitchActivationPolicy.kanaToSelectDelay(for: target, userRecipes: userRecipes)
            desktop.wait(milliseconds: Int((delay * 1000).rounded()))
        }
        try select()
    }

    /// Empties the draft by writing to its element. Command+A and Delete would do the same to
    /// another document if the focus moved between the check and the keys.
    public func emptyDraft() throws {
        let element = try focusedDraft()
        guard desktop.setText("", of: element) else { throw LabStop.draftNotEmptied }
        for _ in 0..<10 {
            desktop.wait(milliseconds: 80)
            if desktop.text(of: element) == "" { return }
        }
        throw LabStop.draftNotEmptied
    }

    /// The draft's text; empty when the client does not give it.
    public func draftText() throws -> String {
        desktop.text(of: try focusedDraft()) ?? ""
    }
}
