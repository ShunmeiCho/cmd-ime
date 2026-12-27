import CmdimeFFI
import Foundation

/// One keyboard event as the arbiter takes it. Times are seconds on one monotonic clock.
public struct KeyEvent: Equatable, Sendable {
    public enum Kind: UInt8, Sendable {
        case keyDown = 0
        case keyUp = 1
        case flagsChanged = 2
    }

    public var kind: Kind
    public var keyCode: Int64
    /// The event's raw modifier flags, the bits of the single keys included.
    public var flags: UInt64
    public var isRepeat: Bool
    /// Posted by CmdIME itself.
    public var isOwn: Bool
    /// The one character the key types. Needed only while Arbiter.wantsText.
    public var typed: Unicode.Scalar?
    /// The event's own stamp.
    public var happenedAt: TimeInterval
    public var arrivedAt: TimeInterval

    public init(
        kind: Kind,
        keyCode: Int64,
        flags: UInt64,
        isRepeat: Bool = false,
        isOwn: Bool = false,
        typed: Unicode.Scalar? = nil,
        happenedAt: TimeInterval,
        arrivedAt: TimeInterval
    ) {
        self.kind = kind
        self.keyCode = keyCode
        self.flags = flags
        self.isRepeat = isRepeat
        self.isOwn = isOwn
        self.typed = typed
        self.happenedAt = happenedAt
        self.arrivedAt = arrivedAt
    }
}

/// What an event asks for: carry out what fired, in order, then let the event go its way.
public struct Verdict: Equatable, Sendable {
    public struct Fired: Equatable, Sendable {
        /// The binding's place in the list the arbiter was given.
        public let binding: Int
        /// The epoch the whole gesture belongs to, nil when the settings changed halfway through it.
        public let epoch: UInt64?
        /// When the trigger was pressed. A tap that waited for a second one was made before this event.
        public let pressedAt: TimeInterval
    }

    public enum Fate: UInt8, Sendable {
        case pass = 0
        case swallow = 1
        /// Swallow the key, post a space and then the key again.
        case spaceFirst = 2
    }

    public let fired: [Fired]
    public let fate: Fate
    /// Caps Lock turned on or off.
    public let capsLock: Bool?
    /// When to call waitOver, nil when nothing waits.
    public let deadline: TimeInterval?
    /// When a trigger was pressed just now that switches, or may once its wait is over. Look at once
    /// whether a launcher panel has the keyboard, so that every later change of that has a look before it.
    public let pressedAt: TimeInterval?

    init(_ verdict: CmdimeVerdict) {
        let all = verdict.fired_count == 0 ? [] : [verdict.fired.0, verdict.fired.1].prefix(Int(verdict.fired_count))
        fired = all.map { Fired(binding: Int($0.binding), epoch: $0.has_epoch ? $0.epoch : nil, pressedAt: $0.pressed_at) }
        fate = Fate(rawValue: verdict.fate) ?? .pass
        capsLock = verdict.caps_lock < 0 ? nil : verdict.caps_lock == 1
        deadline = verdict.deadline.isNaN ? nil : verdict.deadline
        pressedAt = verdict.pressed_at.isNaN ? nil : verdict.pressed_at
    }
}

/// The gesture decisions of one listener. Safe from any thread: the core lets one call in at a time.
public final class Arbiter: Sendable {
    private let number = cmdime_arbiter_new()

    public init() {}

    deinit {
        cmdime_arbiter_free(number)
    }

    /// The bindings as JSON, the way the settings file writes them. False when they do not read; the
    /// old ones stay then.
    @discardableResult
    public func setBindings(_ json: Data, startsEpoch: Bool = true) -> Bool {
        json.lent { cmdime_arbiter_set_bindings(number, $0, startsEpoch) }
    }

    /// The epoch a trigger pressed now belongs to. What fired under another one proves nothing about
    /// the bindings of today.
    public var epoch: UInt64 {
        cmdime_arbiter_epoch(number)
    }

    public func handle(_ event: KeyEvent) -> Verdict {
        Verdict(cmdime_arbiter_handle(number, CmdimeKeyEvent(
            key_code: event.keyCode,
            flags: event.flags,
            happened_at: event.happenedAt,
            arrived_at: event.arrivedAt,
            typed: event.typed?.value ?? 0,
            kind: event.kind.rawValue,
            is_repeat: event.isRepeat,
            is_own: event.isOwn
        )))
    }

    /// The timer for the last verdict's deadline went off. The answer has a deadline again when the
    /// wait goes on.
    public func waitOver(at now: TimeInterval) -> Verdict {
        Verdict(cmdime_arbiter_wait_over(number, now))
    }

    /// Whether the next key's character matters.
    public var wantsText: Bool {
        cmdime_arbiter_wants_text(number)
    }

    /// Until when a click or a scroll would cancel something, as things stand at this time: nil when there
    /// is nothing to cancel, and `infinity` when that has no end of its own.
    public func watchesPointer(from now: TimeInterval) -> TimeInterval? {
        let end = cmdime_arbiter_watches_pointer_until(number, now)
        return end > 0 ? end : nil
    }

    /// A mouse button went down, or the user scrolled.
    @discardableResult
    public func pointerUsed(isClick: Bool) -> Verdict {
        Verdict(cmdime_arbiter_pointer_used(number, isClick))
    }

    /// Drops a tap that waits for a second one when it was made in a launcher panel that has closed since:
    /// seen last without the panel at `openedAfter`, and last with it at `closedAfter`.
    @discardableResult
    public func dropWaitingTap(madeSince openedAfter: TimeInterval, before closedAfter: TimeInterval) -> Verdict {
        Verdict(cmdime_arbiter_drop_waiting_tap(number, openedAfter, closedAfter))
    }

    /// The settings window records a shortcut, or stopped.
    public func setCapturing(_ isCapturing: Bool) {
        cmdime_arbiter_set_capturing(number, isCapturing)
    }

    /// Events may have gone by unseen: the listener was stopped, the tap was off, the Mac slept or the screen
    /// was locked. Nothing half done counts any more.
    public func interrupted() {
        cmdime_arbiter_interrupted(number)
    }

    public func seedCapsLock(isOn: Bool) {
        cmdime_arbiter_seed_caps_lock(number, isOn)
    }

    /// A trigger switch crossed the boundary between Chinese and Latin. Gives the number to report
    /// what is before the caret with.
    public func armSpace(intoChinese: Bool) -> Int64 {
        cmdime_arbiter_arm_space(number, intoChinese ? 1 : 0)
    }

    public enum BeforeCaret: UInt8, Sendable {
        case han = 0
        case asciiLetterOrDigit = 1
        case noSpaceNeeded = 2
        case unknown = 3
    }

    public func read(beforeCaret: BeforeCaret, generation: Int64) {
        cmdime_arbiter_read_before_caret(number, beforeCaret.rawValue, generation)
    }

    public func cancelSpace() {
        cmdime_arbiter_cancel_space(number)
    }
}
