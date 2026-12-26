@testable import CmdimeCore
import CmdimeFFI
import Foundation
import Testing

private struct Text: Encodable {
    let text: String
}

private struct Trigger: Decodable, Equatable {
    let kind: String
    let keyCode: Int
    let keyName: String
    let modifiers: [String]
}

private struct Code: Encodable {
    let keyCode: Int
}

struct CoreCallTests {
    @Test func aCallReachesTheCoreAndComesBack() throws {
        let trigger: Trigger = try Core.call("shortcut.parse", Text(text: "ctrl+option+j"))
        #expect(trigger == Trigger(kind: "keyPress", keyCode: 38, keyName: "j", modifiers: ["option", "control"]))
    }

    @Test func theLibraryNamesWhatItWasBuiltFrom() {
        #expect(Core.build.wholeMatch(of: /cmdime-core-build:[0-9a-f]{64};/) != nil, "script/build_rust_core.sh names it")
    }

    @Test func aResultCanBeNothing() throws {
        let trigger: Trigger? = try Core.call("shortcut.oneShot", Code(keyCode: 999))
        #expect(trigger == nil)
    }

    @Test func aRefusalNamesItsReason() throws {
        let error = #expect(throws: CoreError.self) { try Core.call("shortcut.parse", Text(text: "option+nope"), as: Trigger.self) }
        #expect(error?.kind == "unknownKey")
        #expect(error?.about(as: String.self) == "nope")
    }

    @Test func anUnknownFunctionIsRefused() {
        let error = #expect(throws: CoreError.self) { try Core.call("nothing.here", Text(text: ""), as: Bool.self) }
        #expect(error?.kind == "unknownFunction")
    }

    @Test func inputThatIsNoJSONIsRefused() {
        let answer = String(decoding: Core.answer(to: "shortcut.parse", input: Data([0xFF, 0xFE, 0x00])), as: UTF8.self)
        #expect(answer.contains("unreadableInput"))
    }

    @Test func aNameThatIsNoUTF8IsRefused() {
        let buffer = Data([0xC3, 0x28]).lent { cmdime_call($0, CmdimeBytes(data: nil, count: 0), CmdimeBytes(data: nil, count: 0)) }
        defer { cmdime_free(buffer) }
        #expect(buffer.data != nil)
        #expect(String(decoding: UnsafeBufferPointer(start: buffer.data, count: buffer.count), as: UTF8.self).contains("unknownFunction"))
    }

    @Test func anEmptyFileIsNotAMissingOne() throws {
        struct Opened: Decodable {
            let kind: String
        }
        let missing: Opened = try Core.call("config.open", [String: String]())
        let empty: Opened = try Core.call("config.open", [String: String](), file: Data())
        #expect(missing.kind == "firstRun")
        #expect(empty.kind == "unreadable")
    }
}

struct ArbiterTests {
    private static let leftCommand = Data("""
    [{"trigger": {"kind": "oneShotModifier", "keyCode": 55, "keyName": "left-command", "modifiers": []},
      "action": {"type": "switchInputSource", "role": "english"}, "enabled": true}]
    """.utf8)
    private static let commandFlags: UInt64 = 0x10_0008

    private func flags(_ flags: UInt64, at time: TimeInterval) -> KeyEvent {
        KeyEvent(kind: .flagsChanged, keyCode: 55, flags: flags, happenedAt: time, arrivedAt: time)
    }

    @Test func aTapFiresItsBinding() {
        let arbiter = Arbiter()
        #expect(arbiter.setBindings(Self.leftCommand))
        #expect(arbiter.handle(flags(Self.commandFlags, at: 1)).fired.isEmpty)
        let verdict = arbiter.handle(flags(0, at: 1.05))
        #expect(verdict.fired == [Verdict.Fired(binding: 0, epoch: 1, pressedAt: 1.05)])
        #expect(verdict.fate == .pass)
        #expect(verdict.capsLock == nil)
        #expect(verdict.deadline == nil)
    }

    @Test func bindingsThatDoNotReadLeaveTheOldOnes() {
        let arbiter = Arbiter()
        #expect(arbiter.setBindings(Self.leftCommand))
        #expect(!arbiter.setBindings(Data("nonsense".utf8)))
        _ = arbiter.handle(flags(Self.commandFlags, at: 1))
        #expect(arbiter.handle(flags(0, at: 1.05)).fired.count == 1)
    }

    @Test func aFreedNumberIsRefused() {
        let number = cmdime_arbiter_new()
        cmdime_arbiter_free(number)
        cmdime_arbiter_free(number)
        #expect(!cmdime_arbiter_wants_text(number))
        let event = CmdimeKeyEvent(
            key_code: 55, flags: Self.commandFlags, happened_at: 1, arrived_at: 1, typed: 0, kind: 2, is_repeat: false, is_own: false
        )
        #expect(cmdime_arbiter_handle(number, event).fired_count == 0)
        #expect(cmdime_arbiter_handle(number, event).deadline.isNaN)
    }

    @Test func manyThreadsTakeTurns() async {
        let arbiter = Arbiter()
        arbiter.setBindings(Self.leftCommand)
        let press = flags(Self.commandFlags, at: 1)
        let release = flags(0, at: 1.05)
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<8 {
                group.addTask {
                    for _ in 0..<500 {
                        _ = arbiter.handle(press)
                        _ = arbiter.handle(release)
                        arbiter.interrupted()
                    }
                }
            }
        }
        arbiter.interrupted()
        _ = arbiter.handle(press)
        #expect(arbiter.handle(release).fired.count == 1)
    }
}
