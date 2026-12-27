// The hand-written 手势 cases. Times are exact: a gap too near a window stops the recording.

import AppKit
import XCTest
@testable import KeyboardSwitcherCore

enum GestureCases {
    static let required = ["单击", "双击", "只绑双击", "和弦", "左右键区分", "按住过久", "自动重复", "录快捷键前后", "tap停用再启用",
                           "鼠标点击取消", "补空格"]

    private static let lCmd = 55, rCmd = 54, lOpt = 58, rOpt = 61, lShift = 56, rShift = 60, lCtrl = 59, rCtrl = 62
    private static let keyJ = 38, keyA = 0, keyN = 45, keyB = 11, key1 = 18
    private static let abc = GestureWorld.abc, pinyin = GestureWorld.pinyin, us = GestureWorld.us, hiragana = GestureWorld.hiragana

    enum Does {
        case to(String)
        case toggle(String, String)
        case peek
    }

    static func board(_ entries: [(KeyTrigger, Does)], disabled: Set<Int> = []) -> Board {
        var board = Board(slots: [], bindings: [])
        for (number, entry) in entries.enumerated() {
            let isEnabled = !disabled.contains(number)
            switch entry.1 {
            case let .to(source):
                let id = "m\(number + 1)"
                board.slots.append(Slot(id: id, source: source))
                board.bindings.append(KeyBinding(trigger: entry.0, action: .switchInputSource(InputRole(rawValue: id)), enabled: isEnabled))
            case let .toggle(first, second):
                let ids = ["m\(number + 1)a", "m\(number + 1)b"]
                board.slots += [Slot(id: ids[0], source: first), Slot(id: ids[1], source: second)]
                board.bindings.append(KeyBinding(trigger: entry.0, action: .toggleSlots(InputRole(rawValue: ids[0]), InputRole(rawValue: ids[1])),
                                                 enabled: isEnabled))
            case .peek:
                board.bindings.append(KeyBinding(trigger: entry.0, action: .showIndicator, enabled: isEnabled))
            }
        }
        return board
    }

    static func t(_ text: String) -> KeyTrigger { GestureWorld.parse(text) }
    static func dt(_ text: String) -> KeyTrigger { GestureWorld.doubleTap(text) }

    final class Book {
        let recording: Recording
        private(set) var names: [String] = []

        init(_ recording: Recording) {
            self.recording = recording
        }

        func add(_ name: String, _ note: String, _ board: Board, autoSpace: Bool = false, reader: String? = nil, holdsRead: Bool = false,
                 current: String? = nil, _ build: (inout Script) -> Void) {
            var script = Script(strict: true)
            build(&script)
            let plan = Plan(board: board, autoSpace: autoSpace, reader: reader, holdsRead: holdsRead, current: current, steps: script.steps)
            guard let outcome = GestureRun.outcome(of: plan) else { preconditionFailure("\(name), \(note): a time is too near a window") }
            recording.add("manual", "gesture.replay", outcome.input, ok(outcome.answers),
                          extra: ["case": .string(name), "note": .string(note), "intervals_ms": .array(script.gaps.map(J.int))])
            names.append(name)
        }
    }

    static func record(_ recording: Recording) -> [String] {
        let book = Book(recording)
        singleTaps(book)
        doubleTaps(book)
        doubleOnly(book)
        chords(book)
        sides(book)
        heldTooLong(book)
        repeats(book)
        capturing(book)
        tapReenabled(book)
        pointer(book)
        autoSpace(book)
        autoSpaceInterrupted(book)
        capsLock(book)
        return book.names
    }

    /// A release the tap never sees, each with a tap binding and with a chord binding. Added after the first
    /// recording, so these go last and no earlier case changes its id.
    static func recordLostReleases(_ recording: Recording) {
        let book = Book(recording)
        let bindings = [("a tap binding", board([(t("left-command"), .to(abc)), (t("right-command"), .to(pinyin))])),
                        ("a chord binding", board([(t("cmd+j"), .to(abc))]))]
        for (binding, plan) in bindings {
            book.add("tap停用再启用", "left Command's release is lost, a letter with no flags, a left Command tap; \(binding)", plan) {
                $0.press(lCmd, after: 0)
                $0.lose(lCmd)
                $0.down(keyJ, after: 100)
                $0.up(keyJ, after: 50)
                $0.tap(lCmd, after: 100)
            }
        }
        for (binding, plan) in bindings {
            book.add("左右键区分", "both Command keys down, only the right one's release comes, a right Command tap; \(binding)", plan) {
                $0.press(lCmd, after: 0)
                $0.press(rCmd, after: 30)
                $0.release(rCmd, after: 40)
                $0.lose(lCmd)
                $0.tap(rCmd, after: 100)
            }
        }
        for (binding, plan) in bindings {
            book.add("录快捷键前后", "a release lost while recording, a left Command tap after; \(binding)", plan) {
                $0.act(.capture(true), after: 0)
                $0.press(lCmd, after: 30)
                $0.lose(lCmd)
                $0.act(.capture(false), after: 60)
                $0.tap(lCmd, after: 100)
            }
        }
    }

    private static func singleTaps(_ book: Book) {
        let name = "单击"
        let plain = board([(t("left-command"), .to(abc))])
        book.add(name, "a tap fires on release", plain) { $0.tap(lCmd) }
        let both = board([(t("left-command"), .to(abc)), (dt("left-command"), .to(pinyin))])
        book.add(name, "with a double tap bound too, the tap waits out the window", both) {
            $0.tap(lCmd)
            $0.down(keyA, after: 400)
            $0.up(keyA, after: 50)
        }
        book.add(name, "a disabled binding does nothing", board([(t("left-command"), .to(abc))], disabled: [0])) { $0.tap(lCmd) }
        book.add(name, "held 700 ms is still a tap", plain) { $0.tap(lCmd, hold: 700) }
        var renamed = t("left-command")
        renamed.keyName = "right-command"
        book.add(name, "a one-shot binding whose key name is not its key's", board([(roundTrip(renamed).0, .to(abc))])) { $0.tap(lCmd) }
        var withModifier = t("left-command")
        withModifier.modifiers = [.shift]
        book.add(name, "a one-shot binding that also asks for Shift", board([(roundTrip(withModifier).0, .to(abc))])) { $0.tap(lCmd) }
        var withSide = t("left-command")
        withSide.modifierSides = [.command: .left]
        book.add(name, "a one-shot binding with a side set", board([(roundTrip(withSide).0, .to(abc))])) { $0.tap(lCmd) }
        book.add(name, "a right Option tap peeks", board([(t("right-option"), .peek)])) { $0.tap(rOpt) }
        book.add(name, "Command tapped while Shift is held is a chord", plain) {
            $0.press(lShift, after: 0)
            $0.tap(lCmd, after: 30)
            $0.release(lShift, after: 30)
        }
        book.add(name, "Fn held does not stop a tap", plain) {
            $0.fn(true, after: 0)
            $0.tap(lCmd, after: 30)
            $0.fn(false, after: 30)
        }
        book.add(name, "a Toggle on a tap", board([(t("right-shift"), .toggle(abc, pinyin))]), current: pinyin) {
            $0.tap(rShift)
            $0.tap(rShift, after: 400)
        }
    }

    private static func doubleTaps(_ book: Book) {
        let name = "双击"
        let both = board([(t("left-command"), .to(abc)), (dt("left-command"), .to(pinyin))])
        book.add(name, "two taps 100 ms apart fire the double tap only", both) {
            $0.tap(lCmd)
            $0.tap(lCmd, after: 100)
        }
        book.add(name, "two taps 300 ms apart are two single taps", both) {
            $0.tap(lCmd)
            $0.tap(lCmd, after: 300)
        }
        book.add(name, "three taps: a double tap, then the third waits", both) {
            $0.tap(lCmd)
            $0.tap(lCmd, after: 100)
            $0.tap(lCmd, after: 100)
        }
        var tweaked = both
        tweaked.tweak = 1
        book.add(name, "the settings change between the taps: the double tap proves nothing", both) {
            $0.tap(lCmd)
            $0.act(.update(tweaked), after: 50)
            $0.tap(lCmd, after: 50)
        }
        book.add(name, "the settings stay the same between the taps", both) {
            $0.tap(lCmd)
            $0.act(.update(both), after: 50)
            $0.tap(lCmd, after: 50)
        }
        let plain = board([(t("left-command"), .to(abc))])
        var plainTweaked = plain
        plainTweaked.tweak = 1
        book.add(name, "the settings change between press and release: the tap carries the old epoch", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.update(plainTweaked), after: 30)
            $0.release(lCmd, after: 30)
        }
        let shifts = board([(t("left-shift"), .to(abc)), (dt("right-shift"), .to(pinyin)), (t("right-shift"), .to(us))])
        book.add(name, "left Shift then right Shift is no double tap", shifts) {
            $0.tap(lShift)
            $0.tap(rShift, after: 100)
        }
        let toggles = board([(dt("left-option"), .toggle(abc, pinyin)), (t("left-option"), .peek)])
        book.add(name, "a double tap that toggles, a single tap that peeks", toggles, current: abc) {
            $0.tap(lOpt)
            $0.tap(lOpt, after: 100)
            $0.tap(lOpt, after: 400)
        }
    }

    private static func doubleOnly(_ book: Book) {
        let name = "只绑双击"
        let only = board([(dt("left-command"), .to(abc))])
        book.add(name, "one tap does nothing", only) {
            $0.tap(lCmd)
            $0.down(keyA, after: 450)
            $0.up(keyA, after: 30)
        }
        book.add(name, "the second tap ends 300 ms after the first: still a double tap", only) {
            $0.tap(lCmd)
            $0.tap(lCmd, after: 260, hold: 40)
        }
        book.add(name, "taps 100 ms apart", only) {
            $0.tap(lCmd)
            $0.tap(lCmd, after: 100)
        }
        book.add(name, "taps 400 ms apart: the first is dropped, the second waits", only) {
            $0.tap(lCmd)
            $0.tap(lCmd, after: 400)
        }
        book.add(name, "a key between the taps", only) {
            $0.tap(lCmd)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
            $0.tap(lCmd, after: 30)
        }
    }

    private static func chords(_ book: Book) {
        let name = "和弦"
        let cmdJ = board([(t("cmd+j"), .to(abc))])
        book.add(name, "Command+J fires on J and swallows J both ways", cmdJ) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 40)
            $0.up(keyJ, after: 60)
            $0.release(lCmd, after: 40)
        }
        book.add(name, "J pressed with Command held ends the Command tap", board([(t("left-command"), .to(pinyin)), (t("cmd+j"), .to(abc))])) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 40)
            $0.up(keyJ, after: 60)
            $0.release(lCmd, after: 40)
        }
        book.add(name, "a synthetic chord: the Command flag without a Command key", cmdJ) {
            $0.down(keyJ, after: 0, extra: GestureWorld.command)
            $0.up(keyJ, after: 50, extra: GestureWorld.command)
        }
        book.add(name, "Shift held too: Command+J does not match", cmdJ) {
            $0.press(lCmd, after: 0)
            $0.press(lShift, after: 20)
            $0.down(keyJ, after: 30)
            $0.up(keyJ, after: 40)
            $0.release(lShift, after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "Caps Lock on or Fn held does not stop Option+1", board([(t("option+1"), .to(abc))])) {
            $0.caps(true, after: 0)
            $0.press(lOpt, after: 30)
            $0.down(key1, after: 30)
            $0.up(key1, after: 40)
            $0.release(lOpt, after: 30)
            $0.fn(true, after: 30)
            $0.press(lOpt, after: 30)
            $0.down(key1, after: 30)
            $0.up(key1, after: 40)
            $0.release(lOpt, after: 30)
            $0.fn(false, after: 30)
            $0.caps(false, after: 30)
        }
        book.add(name, "Fn+J needs Fn", board([(t("fn+j"), .to(abc))])) {
            $0.down(keyJ, after: 0, extra: GestureWorld.fn)
            $0.up(keyJ, after: 50, extra: GestureWorld.fn)
            $0.down(keyJ, after: 50)
            $0.up(keyJ, after: 50)
        }
        book.add(name, "Caps Lock+J needs Caps Lock", board([(t("capslock+j"), .to(abc))])) {
            $0.down(keyJ, after: 0)
            $0.up(keyJ, after: 50)
            $0.caps(true, after: 50)
            $0.down(keyJ, after: 50)
            $0.up(keyJ, after: 50)
        }
        book.add(name, "two modifiers held together: neither is a tap", board([(t("left-command"), .to(abc)), (t("left-shift"), .to(pinyin))])) {
            $0.press(lCmd, after: 0)
            $0.press(lShift, after: 30)
            $0.release(lShift, after: 40)
            $0.release(lCmd, after: 40)
        }
        book.add(name, "an unbound key while Command is held ends the tap", board([(t("left-command"), .to(abc))])) {
            $0.press(lCmd, after: 0)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "the same chord bound twice: the first wins", board([(t("cmd+j"), .to(abc)), (t("cmd+j"), .to(pinyin))])) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 40)
            $0.up(keyJ, after: 60)
            $0.release(lCmd, after: 40)
        }
    }

    private static func sides(_ book: Book) {
        let name = "左右键区分"
        let pair = board([(t("left-command"), .to(abc)), (t("right-command"), .to(pinyin))])
        book.add(name, "left and right Command each have a slot", pair) {
            $0.tap(lCmd)
            $0.tap(rCmd, after: 100)
        }
        let three = board([(t("cmd+j"), .to(us)), (t("left-cmd+j"), .to(abc)), (t("right-cmd+j"), .to(pinyin))])
        book.add(name, "Command+J by the side bit on the event", three) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 30)
            $0.up(keyJ, after: 30)
            $0.release(lCmd, after: 30)
            $0.press(rCmd, after: 30)
            $0.down(keyJ, after: 30)
            $0.up(keyJ, after: 30)
            $0.release(rCmd, after: 30)
            $0.down(keyJ, after: 30, extra: GestureWorld.command)
            $0.up(keyJ, after: 30, extra: GestureWorld.command)
            $0.press(lCmd, after: 30)
            $0.press(rCmd, after: 30)
            $0.down(keyJ, after: 30)
            $0.up(keyJ, after: 30)
            $0.release(rCmd, after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "right Command pressed while left is held", pair) {
            $0.press(lCmd, after: 0)
            $0.press(rCmd, after: 30)
            $0.release(rCmd, after: 40)
            $0.release(lCmd, after: 40)
            $0.tap(rCmd, after: 100)
        }
        book.add(name, "one event says both Command keys are up", pair) {
            $0.press(lCmd, after: 0)
            $0.press(rCmd, after: 30)
            $0.release(rCmd, after: 40, wholeFamily: true)
            $0.tap(lCmd, after: 100)
        }
        book.add(name, "events without side bits", pair) {
            $0.press(lCmd, after: 0, dropping: true)
            $0.release(lCmd, after: 60, dropping: true)
            $0.press(rCmd, after: 100, dropping: true)
            $0.release(rCmd, after: 60, dropping: true)
        }
        book.add(name, "a left Shift tap does not fire right Shift", board([(t("right-shift"), .to(abc))])) { $0.tap(lShift) }
        book.add(name, "right Control and left Option", board([(t("right-control"), .to(abc)), (t("left-option"), .to(pinyin))])) {
            $0.tap(rCtrl)
            $0.tap(lOpt, after: 100)
            $0.tap(lCtrl, after: 100)
        }
    }

    private static func heldTooLong(_ book: Book) {
        let name = "按住过久"
        let plain = board([(t("left-command"), .to(abc))])
        book.add(name, "held 850 ms is no tap", plain) { $0.tap(lCmd, hold: 850) }
        book.add(name, "held 760 ms is still a tap", plain) { $0.tap(lCmd, hold: 760) }
        let both = board([(t("left-command"), .to(abc)), (dt("left-command"), .to(pinyin))])
        book.add(name, "a first tap held too long starts no double tap", both) {
            $0.tap(lCmd, hold: 900)
            $0.tap(lCmd, after: 100)
        }
        book.add(name, "a chord held long is still a chord", board([(t("cmd+j"), .to(abc))])) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 900)
            $0.up(keyJ, after: 100)
            $0.release(lCmd, after: 100)
        }
        var tweaked = plain
        tweaked.tweak = 1
        book.add(name, "held too long with the settings changing meanwhile", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.update(tweaked), after: 400)
            $0.release(lCmd, after: 500)
        }
    }

    private static func repeats(_ book: Book) {
        let name = "自动重复"
        let cmdJ = board([(t("cmd+j"), .to(abc))])
        book.add(name, "Command+J held: only the first press fires; the repeats are swallowed and fire nothing, before and after Command goes up", cmdJ) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 30)
            $0.down(keyJ, after: 60, isRepeat: true)
            $0.down(keyJ, after: 60, isRepeat: true)
            $0.release(lCmd, after: 30)
            $0.down(keyJ, after: 60, isRepeat: true)
            $0.up(keyJ, after: 30)
        }
        book.add(name, "an unbound key repeats through", cmdJ) {
            $0.down(keyA, after: 0)
            $0.down(keyA, after: 60, isRepeat: true)
            $0.down(keyA, after: 60, isRepeat: true)
            $0.up(keyA, after: 30)
        }
        book.add(name, "recording starts while J repeats", cmdJ) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 30)
            $0.act(.capture(true), after: 30)
            $0.down(keyJ, after: 60, isRepeat: true)
            $0.act(.capture(false), after: 30)
            $0.up(keyJ, after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "the other Command joins while J repeats", board([(t("left-cmd+j"), .to(abc))])) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 30)
            $0.press(rCmd, after: 30)
            $0.down(keyJ, after: 60, isRepeat: true)
            $0.up(keyJ, after: 30)
            $0.release(rCmd, after: 30)
            $0.release(lCmd, after: 30)
        }
    }

    private static func capturing(_ book: Book) {
        let name = "录快捷键前后"
        let plain = board([(t("left-command"), .to(abc))])
        book.add(name, "no tap while recording, a tap after", plain) {
            $0.act(.capture(true), after: 0)
            $0.tap(lCmd, after: 30)
            $0.act(.capture(false), after: 30)
            $0.tap(lCmd, after: 30)
        }
        book.add(name, "pressed before recording, released during it", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.capture(true), after: 30)
            $0.release(lCmd, after: 30)
            $0.act(.capture(false), after: 30)
        }
        book.add(name, "pressed during recording, released after it", plain) {
            $0.act(.capture(true), after: 0)
            $0.press(lCmd, after: 30)
            $0.act(.capture(false), after: 30)
            $0.release(lCmd, after: 30)
        }
        let both = board([(t("left-command"), .to(abc)), (dt("left-command"), .to(pinyin))])
        book.add(name, "recording starts while a tap waits for the second", both) {
            $0.tap(lCmd)
            $0.act(.capture(true), after: 40)
            $0.act(.capture(false), after: 40)
            $0.tap(lCmd, after: 40)
        }
        book.add(name, "J pressed during recording, released after it", board([(t("cmd+j"), .to(abc))])) {
            $0.act(.capture(true), after: 0)
            $0.press(lCmd, after: 30)
            $0.down(keyJ, after: 30)
            $0.act(.capture(false), after: 30)
            $0.up(keyJ, after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "recording turned on twice, then off", plain) {
            $0.act(.capture(true), after: 0)
            $0.act(.capture(true), after: 30)
            $0.act(.capture(false), after: 30)
            $0.tap(lCmd, after: 30)
        }
    }

    private static func tapReenabled(_ book: Book) {
        let name = "tap停用再启用"
        let plain = board([(t("left-command"), .to(abc))])
        book.add(name, "the tap is turned off and on during a press: the tap still fires", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.tapReenabled(byUser: false), after: 30)
            $0.release(lCmd, after: 30)
        }
        let both = board([(t("left-command"), .to(abc)), (dt("left-command"), .to(pinyin))])
        book.add(name, "turned off by user input between two taps: still a double tap", both) {
            $0.tap(lCmd)
            $0.act(.tapReenabled(byUser: true), after: 50)
            $0.tap(lCmd, after: 50)
        }
        let cmdJ = board([(t("cmd+j"), .to(abc))])
        book.add(name, "J swallowed, the tap turned off and on, J's release still swallowed", cmdJ) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 30)
            $0.act(.tapReenabled(byUser: false), after: 30)
            $0.up(keyJ, after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "the listener stops and starts during a press", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.stop, after: 30)
            $0.release(lCmd, after: 30)
            $0.tap(lCmd, after: 100)
        }
        book.add(name, "the listener stops and starts while J is swallowed", cmdJ) {
            $0.press(lCmd, after: 0)
            $0.down(keyJ, after: 30)
            $0.act(.stop, after: 30)
            $0.up(keyJ, after: 30)
            $0.release(lCmd, after: 30)
        }
    }

    private static func pointer(_ book: Book) {
        let name = "鼠标点击取消"
        let plain = board([(t("left-command"), .to(abc))])
        book.add(name, "a click while Command is held", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.click(local: false), after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "a scroll while Command is held", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.scroll(local: false), after: 30)
            $0.release(lCmd, after: 30)
        }
        let both = board([(t("left-command"), .to(abc)), (dt("left-command"), .to(pinyin))])
        book.add(name, "a click between two taps: the second starts over", both) {
            $0.tap(lCmd)
            $0.act(.click(local: false), after: 50)
            $0.tap(lCmd, after: 50)
        }
        book.add(name, "a click in CmdIME's own window", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.click(local: true), after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "a scroll in CmdIME's own window", plain) {
            $0.press(lCmd, after: 0)
            $0.act(.scroll(local: true), after: 30)
            $0.release(lCmd, after: 30)
        }
        book.add(name, "a click and a scroll with no gesture going on", plain) {
            $0.act(.click(local: false), after: 0)
            $0.act(.scroll(local: false), after: 30)
            $0.tap(lCmd, after: 30)
        }
    }

    private static let space = board([(t("left-command"), .to(abc)), (t("right-command"), .to(pinyin)), (t("right-option"), .peek),
                                      (t("shift+a"), .to(us))])

    private static func autoSpace(_ book: Book) {
        let name = "补空格"
        let board = space
        book.add(name, "Pinyin to English after Han: a space before the next letter, once", board, autoSpace: true, reader: "中",
                 current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
            $0.down(keyB, after: 30)
            $0.up(keyB, after: 30)
        }
        book.add(name, "English to Pinyin after a letter: a space before the pinyin", board, autoSpace: true, reader: "s", current: abc) {
            $0.tap(rCmd)
            $0.down(keyN, after: 100)
            $0.up(keyN, after: 30)
        }
        book.add(name, "into Pinyin a digit gets no space and ends the chance", board, autoSpace: true, reader: "s", current: abc) {
            $0.tap(rCmd)
            $0.down(key1, after: 100)
            $0.up(key1, after: 30)
            $0.down(keyN, after: 30)
            $0.up(keyN, after: 30)
        }
        book.add(name, "a letter with Command gets no space and ends the chance", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100, extra: GestureWorld.command)
            $0.up(keyA, after: 30, extra: GestureWorld.command)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        book.add(name, "a repeat first gets no space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100, isRepeat: true)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        book.add(name, "a bound chord first fires and ends the chance", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.press(lShift, after: 100)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
            $0.release(lShift, after: 30)
            $0.down(keyB, after: 30)
            $0.up(keyB, after: 30)
        }
        book.add(name, "a peek between keeps the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.tap(rOpt, after: 100)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
        }
        book.add(name, "a scroll keeps the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.act(.scroll(local: false), after: 100)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        book.add(name, "a click drops the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.act(.click(local: false), after: 100)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        book.add(name, "CmdIME's own key passes and keeps the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100, own: true)
            $0.up(keyA, after: 30, own: true)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        book.add(name, "no Han before the caret: no space", board, autoSpace: true, reader: "a", current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
        }
        book.add(name, "switching to the source in front crosses nothing", board, autoSpace: true, reader: "中", current: abc) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
        }
        book.add(name, "auto space off", board, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
        }
        book.add(name, "into Japanese: no space", GestureCases.board([(t("left-command"), .to(hiragana))]), autoSpace: true, reader: "中",
                 current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
        }
        book.add(name, "nothing could be read: no space", board, autoSpace: true, reader: "", current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
        }
    }

    private static func autoSpaceInterrupted(_ book: Book) {
        let name = "补空格"
        let board = space
        book.add(name, "a key typed while the caret is still being read gets no space", board, autoSpace: true, reader: "中",
                 holdsRead: true, current: pinyin) {
            $0.tap(lCmd)
            $0.down(keyA, after: 100)
            $0.up(keyA, after: 30)
            $0.act(.releaseRead, after: 30)
            $0.down(keyB, after: 30)
            $0.up(keyB, after: 30)
        }
        book.add(name, "a key typed before the next switch is confirmed: the request already dropped the space", board,
                 autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.press(rCmd, after: 100)
            $0.release(rCmd, after: 60, holdsDrain: true)
            $0.down(keyA, after: 10)
            $0.up(keyA, after: 30)
        }
        book.add(name, "recording a shortcut drops the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.act(.capture(true), after: 100)
            $0.act(.capture(false), after: 30)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        book.add(name, "the listener stopping and starting keeps the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.act(.stop, after: 100)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
        var tweaked = board
        tweaked.tweak = 1
        book.add(name, "new settings with auto space still on keep the space", board, autoSpace: true, reader: "中", current: pinyin) {
            $0.tap(lCmd)
            $0.act(.update(tweaked), after: 100)
            $0.down(keyA, after: 30)
            $0.up(keyA, after: 30)
        }
    }

    private static func capsLock(_ book: Book) {
        book.add("大写锁定", "the first reading only seeds; a Shift event says nothing about the lock", board([(t("left-shift"), .to(abc))])) {
            $0.caps(true, after: 0)
            $0.caps(false, after: 50)
            $0.caps(false, after: 50)
            $0.caps(true, after: 50)
            $0.tap(lShift, after: 50)
            $0.caps(false, after: 50)
        }
    }
}
