import CmdimeCore
import Foundation

/// What was true when an app-memory event happened, read by the caller at that moment.
public struct AppMemoryContext: Equatable, Encodable, Sendable {
    /// A switch CmdIME requested has not been confirmed or abandoned yet. Changes seen
    /// meanwhile are intermediate (the Kana prelude, a retry) and are not the user's choice.
    public var isOwnSwitchPending: Bool
    /// The pending switch is a restore this tracker asked for, not a trigger the user pressed.
    public var isRestorePending: Bool
    /// The app in front holds secure keyboard input (a password field is focused), so macOS may
    /// have forced an ASCII source that the user never chose. The holder the system reports is the
    /// app that was in front when secure input was turned on, so a background process that turns
    /// it on is charged to that one app; that fails safe and is narrower than a system-wide gate.
    public var isSecureInputInFrontmostApp: Bool
    /// When the trigger behind the pending switch was pressed (the caller's monotonic clock); nil
    /// for a restore.
    public var triggerPressedAt: TimeInterval?

    /// A switch the user asked for with a trigger is still in flight. An app coming to the front
    /// meanwhile must not start an automatic switch: it would supersede the trigger.
    public var isTriggerPending: Bool {
        Core.ask("memory.isTriggerPending", ["moment": self], otherwise: isOwnSwitchPending)
    }

    public init(
        isOwnSwitchPending: Bool = false,
        isRestorePending: Bool = false,
        isSecureInputInFrontmostApp: Bool = false,
        triggerPressedAt: TimeInterval? = nil
    ) {
        self.isOwnSwitchPending = isOwnSwitchPending
        self.isRestorePending = isRestorePending
        self.isSecureInputInFrontmostApp = isSecureInputInFrontmostApp
        self.triggerPressedAt = triggerPressedAt
    }
}

/// What the page in front of a browser is, as far as website rules care. The page address itself
/// never leaves the reader: only the domain of the matched rule, which the user wrote, does.
public enum WebsiteContext: Equatable, Sendable {
    /// Focus is outside a page (address bar, tab strip) or the page could not be read.
    case unknown
    case noRule
    /// The domain of the matching website rule.
    case rule(String)
}

extension WebsiteContext: Codable {
    private enum CodingKeys: String, CodingKey {
        case kind, key
    }

    public init(from decoder: any Decoder) throws {
        let answer = try decoder.container(keyedBy: CodingKeys.self)
        self = switch try answer.decode(String.self, forKey: .kind) {
        case "rule": .rule(try answer.decode(String.self, forKey: .key))
        case "noRule": .noRule
        default: .unknown
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var context = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .unknown: try context.encode("unknown", forKey: .kind)
        case .noRule: try context.encode("noRule", forKey: .kind)
        case let .rule(key):
            try context.encode("rule", forKey: .kind)
            try context.encode(key, forKey: .key)
        }
    }
}

/// One read, stamped so that a result that arrives late can be told from a current one.
public struct WebsiteReading: Equatable, Encodable, Sendable {
    public var pid: Int32
    /// `AppMemoryTracker.activationGeneration` when the watcher was pointed at this browser.
    public var generation: Int
    /// Counts up per watcher; an older read never overrides a newer one.
    public var sequence: Int
    public var context: WebsiteContext
    /// For a terminal, the pane the program was read in, as its multiplexer names it. Nil for a
    /// page, and for a terminal window that shows no pane the reader can name.
    public var paneID: String?
    /// The context is unknown because focus was seen to be outside a page, in the address bar or among
    /// the tabs, and not because the page could not be read.
    public var isFocusOutsidePage: Bool

    public init(
        pid: Int32, generation: Int, sequence: Int, context: WebsiteContext, paneID: String? = nil, isFocusOutsidePage: Bool = false
    ) {
        self.pid = pid
        self.generation = generation
        self.sequence = sequence
        self.context = context
        self.paneID = paneID
        self.isFocusOutsidePage = isFocusOutsidePage
    }
}

/// What the program in a terminal's focused pane is, as far as Program Rules care: the same three
/// answers as for a page, with the program's name in `rule`. A surface no source can answer for
/// (a plain terminal tab) is `noRule`, not `unknown`: there is nothing to wait for.
public typealias ProgramContext = WebsiteContext
/// One read of that program, stamped like a read of a page.
public typealias ProgramReading = WebsiteReading

/// App Memory and App Rules (see CONTEXT.md) as one state machine: the input source last
/// active while each app was in front, what to select when an app comes back (a rule, the
/// remembered source or the default slot, per `AppActivationSettings`), and the source to put back
/// after a password field. Keyed by an app id (bundle id, or the executable path for apps without
/// one); held in memory only. The core does it all; the caller says what happened.
///
/// `slotOfSource` names the slot a source belongs to, so that a slot already in place is left.
/// Every `at` is on the caller's monotonic clock, in seconds.
public struct AppMemoryTracker: Equatable, Sendable {
    public enum Restore: Equatable, Sendable {
        case none
        /// Bring back a concrete source (remembered, or replaced by a password field); worth
        /// showing the indicator for.
        case select(sourceID: String)
        /// Select a slot an App Rule or the default names; worth showing the indicator for.
        case selectSlot(InputRole)
        /// A restore meant for an app the user already left is still on its way. Put back the
        /// source that was there before it, silently, so it does not land in this app.
        case putBack(sourceID: String)
    }

    /// What the caller follows between events.
    private struct View: Decodable, Equatable, Sendable {
        struct Watch: Decodable, Equatable, Sendable {
            let pid: Int32
            let generation: Int
        }

        let front: String?
        let generation: Int
        let remembered: [String: String]
        let website: Watch?
        let program: Watch?
        let isHolding: Bool
        let awaitsSecureInputEnd: Bool
        let panelOpenedAfter: TimeInterval?
    }

    private struct Held: Decodable, Equatable, Sendable {
        /// The core's, passed back as it came.
        let state: String
        let view: View
        /// The sources whose slot the next event may need, besides the one selected then.
        let comparedSources: Set<String>

        private enum CodingKeys: CodingKey {
            case state, view, comparedSources
        }

        /// Remembers nothing and has nothing to select.
        init(following front: String?, _ generation: Int) {
            state = ""
            view = View(
                front: front, generation: generation, remembered: [:], website: nil, program: nil,
                isHolding: false, awaitsSecureInputEnd: false, panelOpenedAfter: nil
            )
            comparedSources = []
        }
    }

    private struct Surface: Encodable {
        let kind: SurfaceKind
        let pid: Int32

        /// A browser wins when a caller names both, which no caller does.
        init?(browserPID: Int32?, terminalPID: Int32?) {
            if let browserPID {
                (kind, pid) = (.browser, browserPID)
            } else if let terminalPID {
                (kind, pid) = (.terminal, terminalPID)
            } else {
                return nil
            }
        }
    }

    private enum SurfaceKind: String, Encodable {
        case browser, terminal
    }

    /// CmdIME's own id: its settings window is never an app to remember or restore.
    public let ownAppID: String?
    public private(set) var settings: AppActivationSettings
    private var held: Held

    /// `frontBrowserPID` when the app in front as following starts is a browser, `frontTerminalPID`
    /// when it is a terminal: its page or program is read from then on, but nothing waits or is
    /// selected for an app that was already in front. A caller that builds a new tracker passes an
    /// `activationGeneration` above the old one's, so numbers are never reused.
    public init(
        ownAppID: String?,
        frontmostAppID: String? = nil,
        frontBrowserPID: Int32? = nil,
        frontTerminalPID: Int32? = nil,
        activationGeneration: Int = 0,
        settings: AppActivationSettings = AppActivationSettings(remembersPerApp: true)
    ) {
        self.ownAppID = ownAppID
        self.settings = settings
        held = Core.ask("memory.new", [
            "ownApp": ownAppID,
            "front": frontmostAppID,
            "surface": Surface(browserPID: frontBrowserPID, terminalPID: frontTerminalPID),
            "generation": activationGeneration,
            "settings": settings,
        ], otherwise: Held(following: frontmostAppID, activationGeneration))
    }

    public var frontmostAppID: String? {
        held.view.front
    }

    /// Counts every change of `frontmostAppID`, of the rules it is read against and of the user's own
    /// choice. A read carries the value it was made under, so a late one is told apart.
    public var activationGeneration: Int {
        held.view.generation
    }

    /// While a launcher panel is in front: the last time it was seen not to be there yet, if known.
    public var panelOpenedAfter: TimeInterval? {
        held.view.panelOpenedAfter
    }

    public func rememberedSourceID(for appID: String) -> String? {
        held.view.remembered[appID]
    }

    /// Every app with a remembered source, by app id.
    public var rememberedSources: [String: String] {
        held.view.remembered
    }

    /// Something is to be selected once secure input ends in the app in front: the caller watches for
    /// that and calls `secureInputEnded`.
    public var isAwaitingSecureInputEnd: Bool {
        held.view.awaitsSecureInputEnd
    }

    /// The browser whose page in front should be read now, with the generation to stamp reads
    /// with. Nil when the app in front is not a browser, there is no website rule, or the browser
    /// is "Keep as is".
    public var websiteWatch: (pid: Int32, generation: Int)? {
        held.view.website.map { ($0.pid, $0.generation) }
    }

    /// The terminal whose focused pane should be asked for its program now, with the generation to
    /// stamp reads with. Nil when the app in front is not a terminal, there is no Program Rule,
    /// the rules are paused, or the terminal is "Keep as is".
    public var programWatch: (pid: Int32, generation: Int)? {
        held.view.program.map { ($0.pid, $0.generation) }
    }

    /// The browser's own target is waiting for the first read of its page (or the terminal's for
    /// its program); the caller ends the wait with `websiteHoldExpired` or `programHoldExpired`
    /// when no read arrives in time.
    public var isWebsiteHoldWaiting: Bool {
        held.view.isHolding
    }

    /// New settings from the config. Memory of an app that no longer uses it is dropped, so what
    /// the Apps page lists is what can be restored.
    /// `context` says what the monitor is doing right now: only a restore still pending there can
    /// be put back, never a trigger that has since replaced it.
    @discardableResult
    public mutating func update(settings: AppActivationSettings, context: AppMemoryContext = AppMemoryContext()) -> Restore {
        self.settings = settings
        return take("settings", ["settings": settings, "moment": context])
    }

    /// The selected input source changed while `frontmostAppID` was in front.
    public mutating func sourceChanged(to sourceID: String, context: AppMemoryContext, at time: TimeInterval = 0) {
        take("sourceChanged", ["source": sourceID, "moment": context, "at": time])
    }

    /// A switch CmdIME made was confirmed. Changes are ignored while one is pending, so the
    /// confirmed target is what gets remembered for the app in front, unless that app holds
    /// secure input, where nothing is remembered.
    public mutating func switchConfirmed(sourceID: String, context: AppMemoryContext) {
        take("switchConfirmed", ["source": sourceID, "moment": context])
    }

    /// A switch the user asked for with a trigger was confirmed while `actualFrontmostAppID` is in
    /// front. The activation notification for that app can still be on its way: it then finds the app
    /// already in front and does nothing.
    public mutating func triggerConfirmed(
        sourceID: String,
        actualFrontmostAppID: String?,
        isRegularApp: Bool = true,
        context: AppMemoryContext,
        browserPID: Int32? = nil,
        terminalPID: Int32? = nil,
        at time: TimeInterval = 0
    ) {
        take("triggerConfirmed", [
            "source": sourceID,
            "seenApp": actualFrontmostAppID,
            "isRegular": isRegularApp,
            "surface": Surface(browserPID: browserPID, terminalPID: terminalPID),
            "moment": context,
            "at": time,
        ])
    }

    /// Secure input ended while `frontmostAppID` stayed in front. If the source is still the one
    /// macOS forced, says to select the one it replaced. In a terminal, a pane whose program is
    /// known to have a slot rule gets that slot instead: the rule is what the pane is for.
    public mutating func secureInputEnded(
        currentSourceID: String?,
        context: AppMemoryContext,
        slotOfSource: (String) -> InputRole? = { _ in nil }
    ) -> Restore {
        take("secureInputEnded", ["moment": context], current: currentSourceID, slotOfSource)
    }

    /// `appID` came to the front. Remembers `currentSourceID` for the app being left, since a
    /// change notification can arrive late or not at all, then says what to select, if anything.
    /// An app that is not a regular app (a menu bar agent, or a system alert such as
    /// UserNotificationCenter) is not somewhere the user types: its activation is ignored, so
    /// nothing is remembered for it and a change made meanwhile stays with the app underneath.
    /// CmdIME itself always counts, whatever its activation policy at that moment.
    ///
    /// An activation notice is a prompt to look, not a record of what is in front: notices can
    /// queue up behind other main-thread work. With `actualFrontmostAppID` (the app that owns the
    /// menu bar when the notice is handled) the tracker reconciles to that app instead of the one
    /// named in the notice; `isRegularApp` then describes that app. A late notice for an app
    /// already left becomes a no-op, so it cannot undo a trigger confirmed since; a round trip
    /// that completed before any of its notices was handled reads as never having left.
    ///
    /// `panelChangedAfter` is for a launcher panel that opened or closed: the last time it was seen
    /// not to have yet. A trigger pressed since then was pressed in `appID`, not in the app being
    /// left, even when it was confirmed before this call. That holds because the caller looks at the
    /// panel as each trigger is pressed: whatever changed later has that look before it. Nil when no
    /// such time is known.
    public mutating func appActivated(
        _ noticedAppID: String,
        isRegularApp: Bool = true,
        currentSourceID: String?,
        context: AppMemoryContext,
        actualFrontmostAppID: String? = nil,
        browserPID: Int32? = nil,
        terminalPID: Int32? = nil,
        panelChangedAfter: TimeInterval? = nil,
        slotOfSource: (String) -> InputRole? = { _ in nil }
    ) -> Restore {
        take("appActivated", [
            "app": noticedAppID,
            "isRegular": isRegularApp,
            "seenApp": actualFrontmostAppID,
            "surface": Surface(browserPID: browserPID, terminalPID: terminalPID),
            "panelChangedAfter": panelChangedAfter,
            "moment": context,
        ], current: currentSourceID, slotOfSource)
    }

    /// A read of the page in front of the browser came back. A result for another pid, an older
    /// generation, an older read or a browser no longer in front is dropped. The first read after
    /// the browser came to the front decides what it waited for; later ones switch only when the
    /// page moves to another rule, to no rule or from no rule to one.
    public mutating func websiteRead(
        _ reading: WebsiteReading,
        actualFrontmostAppID: String? = nil,
        actualBrowserPID: Int32? = nil,
        currentSourceID: String?,
        context: AppMemoryContext,
        slotOfSource: (String) -> InputRole? = { _ in nil }
    ) -> Restore {
        read(.browser, reading, seen: actualFrontmostAppID, actualBrowserPID, currentSourceID, context, slotOfSource)
    }

    /// The program in the terminal's focused pane was read. Stamps, the first read after the
    /// terminal came to the front and a change of program are handled as for a page, with one
    /// difference: a program without a rule changes nothing once the terminal is in front.
    public mutating func programRead(
        _ reading: ProgramReading,
        actualFrontmostAppID: String? = nil,
        actualTerminalPID: Int32? = nil,
        currentSourceID: String?,
        context: AppMemoryContext,
        slotOfSource: (String) -> InputRole? = { _ in nil }
    ) -> Restore {
        read(.terminal, reading, seen: actualFrontmostAppID, actualTerminalPID, currentSourceID, context, slotOfSource)
    }

    /// Focus moved to the pane `paneID` of the terminal in front; the notice was received at
    /// `time`, which can be well before it is handled here. A notice for the pane already known to be
    /// in focus changes nothing. A Program Rule is applied again every time a pane comes into focus,
    /// by the next read of the new pane; reads of the pane just left are stale. A trigger whose first
    /// read is still to come stands only when it was confirmed after the notice was received, that
    /// is, in the new pane. A notice for a terminal that is not being read is dropped.
    public mutating func paneFocused(
        pid: Int32,
        paneID: String,
        at time: TimeInterval,
        actualFrontmostAppID: String? = nil,
        actualTerminalPID: Int32? = nil
    ) {
        take("paneFocused", [
            "pid": pid, "pane": paneID, "at": time, "seenApp": actualFrontmostAppID, "seenPID": actualTerminalPID,
        ])
    }

    /// No read arrived in time after the browser came to the front: its own target applies.
    /// Like a read, the expiry is only a prompt to look: when another app is in front by now (its
    /// activation notice still on its way), the wait is dropped and nothing is selected there.
    public mutating func websiteHoldExpired(
        generation: Int,
        actualFrontmostAppID: String? = nil,
        actualBrowserPID: Int32? = nil,
        currentSourceID: String?,
        context: AppMemoryContext,
        slotOfSource: (String) -> InputRole? = { _ in nil }
    ) -> Restore {
        holdExpired(.browser, generation, seen: actualFrontmostAppID, actualBrowserPID, currentSourceID, context, slotOfSource)
    }

    /// No read of the program arrived in time after the terminal came to the front: the terminal's
    /// own target applies, under the same checks as `websiteHoldExpired`.
    public mutating func programHoldExpired(
        generation: Int,
        actualFrontmostAppID: String? = nil,
        actualTerminalPID: Int32? = nil,
        currentSourceID: String?,
        context: AppMemoryContext,
        slotOfSource: (String) -> InputRole? = { _ in nil }
    ) -> Restore {
        holdExpired(.terminal, generation, seen: actualFrontmostAppID, actualTerminalPID, currentSourceID, context, slotOfSource)
    }

    public mutating func forget(_ appID: String) {
        take("forget", ["app": appID])
    }

    public mutating func forgetAll() {
        take("forgetAll", [:])
    }

    // MARK: - One event

    private mutating func read(
        _ kind: SurfaceKind, _ reading: WebsiteReading, seen appID: String?, _ pid: Int32?,
        _ currentSourceID: String?, _ context: AppMemoryContext, _ slotOfSource: (String) -> InputRole?
    ) -> Restore {
        take("pageRead", ["kind": kind, "reading": reading, "seenApp": appID, "seenPID": pid, "moment": context],
             current: currentSourceID, slotOfSource)
    }

    private mutating func holdExpired(
        _ kind: SurfaceKind, _ generation: Int, seen appID: String?, _ pid: Int32?,
        _ currentSourceID: String?, _ context: AppMemoryContext, _ slotOfSource: (String) -> InputRole?
    ) -> Restore {
        take("holdExpired", ["kind": kind, "generation": generation, "seenApp": appID, "seenPID": pid, "moment": context],
             current: currentSourceID, slotOfSource)
    }

    private mutating func take(
        _ event: String, _ input: CoreInput, current: String?, _ slotOfSource: (String) -> InputRole?
    ) -> Restore {
        guard let current else { return take(event, input.with("slotOfSource", slots(of: held.comparedSources, slotOfSource))) }
        let slots = slots(of: held.comparedSources.union([current]), slotOfSource)
        return take(event, input.with("current", current).with("slotOfSource", slots))
    }

    private func slots(of sources: Set<String>, _ slotOfSource: (String) -> InputRole?) -> [String: InputRole] {
        Dictionary(uniqueKeysWithValues: sources.compactMap { source in slotOfSource(source).map { (source, $0) } })
    }

    @discardableResult
    private mutating func take(_ event: String, _ input: CoreInput) -> Restore {
        struct Step: Decodable {
            let restore: Restore
            let held: Held

            private enum CodingKeys: CodingKey {
                case restore
            }

            init(from decoder: any Decoder) throws {
                restore = try decoder.container(keyedBy: CodingKeys.self).decode(Restore.self, forKey: .restore)
                held = try Held(from: decoder)
            }
        }
        guard let step = Core.ask("memory.step", input.with("event", event).with("state", held.state), as: Step?.self) else {
            return .none
        }
        held = step.held
        return step.restore
    }
}

extension AppMemoryTracker.Restore: Decodable {
    private enum CodingKeys: String, CodingKey {
        case kind, sourceID, slot
    }

    public init(from decoder: any Decoder) throws {
        let answer = try decoder.container(keyedBy: CodingKeys.self)
        self = switch try answer.decode(String.self, forKey: .kind) {
        case "select": .select(sourceID: try answer.decode(String.self, forKey: .sourceID))
        case "selectSlot": .selectSlot(try answer.decode(InputRole.self, forKey: .slot))
        case "putBack": .putBack(sourceID: try answer.decode(String.self, forKey: .sourceID))
        default: .none
        }
    }
}
