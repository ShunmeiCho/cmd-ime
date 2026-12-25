// The hand-written 手势 cases of dropWaitingTap: a launcher panel closed, and the tap made while it showed
// no longer waits for a second one. Added after the first recordings, so these go last.

import AppKit
import XCTest
@testable import KeyboardSwitcherCore

extension GestureCases {
    private static let leftCommand = 55, rightCommand = 54, rightOption = 61
    private static let letterA = 0
    private static let dropName = "面板关闭丢单击"

    private static func drop(_ script: inout Script, madeSince: Int, before: Int, after gap: Int) {
        script.act(.dropWaitingTap(madeSince: madeSince, before: before), after: gap)
    }

    static func recordDrops(_ recording: Recording) {
        let book = Book(recording)
        dropsInside(book)
        dropEdges(book)
        dropsNothing(book)
        dropsWithModifierDown(book)
        tapsAfterDrop(book)
        dropsDoubleOnly(book)
        dropsWithAutoSpace(book)
    }

    /// Left Command taps to ABC and double taps to Pinyin, so a single tap waits 220 ms.
    private static var waiting: Board {
        board([(t("left-command"), .to(GestureWorld.abc)), (dt("left-command"), .to(GestureWorld.pinyin))])
    }

    private static func dropsInside(_ book: Book) {
        book.add(dropName, "a waiting tap made inside the window is dropped: nothing fires", waiting) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 0, before: 100, after: 40)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
    }

    private static func dropEdges(_ book: Book) {
        book.add(dropName, "a tap made exactly at madeSince is inside the window and dropped", waiting) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 60, before: 100, after: 40)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
        book.add(dropName, "a tap made exactly at before is outside the window: it still fires when the wait ends", waiting) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 0, before: 60, after: 40)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
        book.add(dropName, "a tap made before madeSince is outside the window: it still fires when the wait ends", waiting) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 61, before: 200, after: 40)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
    }

    private static func dropsNothing(_ book: Book) {
        book.add(dropName, "no waiting tap: the tap already fired when its wait ended, the drop does nothing", waiting) {
            $0.tap(leftCommand)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
            drop(&$0, madeSince: 0, before: 1000, after: 30)
        }
        book.add(dropName, "no waiting tap: nothing was tapped yet, and a tap after the drop waits as ever", waiting) {
            drop(&$0, madeSince: 0, before: 1000, after: 0)
            $0.tap(leftCommand, after: 100)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
    }

    private static func dropsWithModifierDown(_ book: Book) {
        let withOption = board([(t("left-command"), .to(GestureWorld.abc)), (dt("left-command"), .to(GestureWorld.pinyin)),
                                (t("right-option"), .to(GestureWorld.us)), (dt("right-option"), .to(GestureWorld.hiragana))])
        book.add(dropName, "right Option is down when the left Command tap is dropped; its release is still a single tap", withOption) {
            $0.tap(leftCommand)
            $0.press(rightOption, after: 40)
            drop(&$0, madeSince: 0, before: 1000, after: 30)
            $0.release(rightOption, after: 50)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
        book.add(dropName, "left Command is down again when its first tap is dropped; the release is a single tap, not a double", waiting) {
            $0.tap(leftCommand)
            $0.press(leftCommand, after: 50)
            drop(&$0, madeSince: 0, before: 100, after: 30)
            $0.release(leftCommand, after: 50)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
    }

    private static func tapsAfterDrop(_ book: Book) {
        book.add(dropName, "after the drop the same key tapped again is a new single tap, not a double tap with the dropped one", waiting) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 0, before: 100, after: 40)
            $0.tap(leftCommand, after: 50)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
        book.add(dropName, "after the drop two quick taps make a double tap", waiting) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 0, before: 100, after: 40)
            $0.tap(leftCommand, after: 50)
            $0.tap(leftCommand, after: 50)
            $0.down(letterA, after: 400)
            $0.up(letterA, after: 30)
        }
    }

    private static func dropsDoubleOnly(_ book: Book) {
        let only = board([(dt("left-command"), .to(GestureWorld.abc))])
        book.add(dropName, "a key with only a double tap bound: the dropped tap is no first tap, the next one waits again", only) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 0, before: 100, after: 100)
            $0.tap(leftCommand, after: 50)
            $0.down(letterA, after: 500)
            $0.up(letterA, after: 30)
        }
        book.add(dropName, "a key with only a double tap bound: a tap outside the window still makes a double tap", only) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 61, before: 100, after: 100)
            $0.tap(leftCommand, after: 50)
            $0.down(letterA, after: 500)
            $0.up(letterA, after: 30)
        }
    }

    private static func dropsWithAutoSpace(_ book: Book) {
        let spacing = board([(t("left-command"), .to(GestureWorld.abc)), (t("right-command"), .to(GestureWorld.pinyin)),
                             (dt("right-command"), .to(GestureWorld.hiragana))])
        book.add(dropName, "auto space waits for the next key when the drop finds no waiting tap", spacing, autoSpace: true, reader: "中",
                 current: GestureWorld.pinyin) {
            $0.tap(leftCommand)
            drop(&$0, madeSince: 0, before: 1000, after: 100)
            $0.down(letterA, after: 30)
            $0.up(letterA, after: 30)
        }
        book.add(dropName, "auto space waits for the next key and a right Command tap waits for a second one; the drop takes only the tap",
                 spacing, autoSpace: true, reader: "中", current: GestureWorld.pinyin) {
            $0.tap(leftCommand)
            $0.tap(rightCommand, after: 100)
            drop(&$0, madeSince: 0, before: 1000, after: 40)
            $0.down(letterA, after: 30)
            $0.up(letterA, after: 30)
        }
    }
}
