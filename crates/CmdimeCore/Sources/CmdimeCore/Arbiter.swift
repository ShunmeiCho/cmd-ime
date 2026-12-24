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

    init(_ verdict: CmdimeVerdict) {
        let all = verdict.fired_count == 0 ? [] : [verdict.fired.0, verdict.fired.1].prefix(Int(verdict.fired_count))
        fired = all.map { Fired(binding: Int($0.binding), epoch: $0.has_epoch ? $0.epoch : nil) }
        fate = Fate(rawValue: verdict.fate) ?? .pass
        capsLock = verdict.caps_lock < 0 ? nil : verdict.caps_lock == 1
        deadline = verdict.deadline.isNaN ? nil : verdict.deadline
    }
}

/// The gesture decisions of one listener. Safe from any thread: the core lets one call in at a time.
public final class Arbiter: Sendable {
    public enum Interruption: UInt8, Sendable {
        case tapReenabled = 0
        case wake = 1
        case unlock = 2
    }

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

    /// The wait the last verdict's deadline named ran out.
    public func waitOver() -> Verdict {
        Verdict(cmdime_arbiter_wait_over(number))
    }

    /// Whether the next key's character matters.
    public var wantsText: Bool {
        cmdime_arbiter_wants_text(number)
    }

    /// Whether a click or a scroll would cancel something.
    public var watchesPointer: Bool {
        cmdime_arbiter_watches_pointer(number)
    }

    /// A mouse button went down, or the user scrolled.
    @discardableResult
    public func pointerUsed(isClick: Bool) -> Verdict {
        Verdict(cmdime_arbiter_pointer_used(number, isClick))
    }

    /// The settings window records a shortcut, or stopped.
    public func setCapturing(_ isCapturing: Bool) {
        cmdime_arbiter_set_capturing(number, isCapturing)
    }

    /// Events may have been missed.
    public func interrupted(by interruption: Interruption) {
        cmdime_arbiter_interrupted(number, interruption.rawValue)
    }

    public func stop() {
        cmdime_arbiter_stop(number)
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
