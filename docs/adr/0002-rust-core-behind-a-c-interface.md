---
status: accepted
---

# The switching rules live in a Rust core behind a hand-written C interface

The rules for what a key press means, which source a slot stands for and which rule applies are needed on two platforms. They move out of Swift into a Rust crate that calls no platform library, and each platform keeps a thin shell: on the Mac, Swift keeps the interface, the event tap, Accessibility and the input-source calls.

Versions and counts below are from 2026-12-25; the counts are the crates cargo builds for a library that only adds the tool, against 10 for the whole workspace now.

## Bridging approach

Swift calls the core through a C interface written by hand. It has two ways in. Everything that is not a key press goes through one function that takes a name and JSON and gives JSON back. The settings file is JSON already, these calls happen a few times per user action, and the same function replays the recorded cases the tests compare against, so the path the tests check is the path the app runs. Key presses take plain C structs and an arbiter named by a number, because they run for every key. Nothing unwinds across the interface, and a number whose arbiter is gone is refused instead of read.

SwiftPM cannot run cargo: its build plugins may not use the network or write outside their own folder. `script/build_rust_core.sh` therefore builds the library first and lays it out as an xcframework, which the Swift package links as a local binary target. The framework is a build product and is not committed.

Rejected:

- UniFFI 0.33: generates the Swift side, types included. It brings 51 crates, 81 with its generator, under the MPL-2.0; its documentation calls Swift 6 support partial; and it still needs a C path of its own for key presses, where its generated lifting would run for every key.
- swift-bridge 0.1: 18 crates. Its generated package carries a binary target the same way as ours, so it saves the wrapper file and nothing of the build, and it is not at 1.0.
- One C function per operation instead of names and JSON: checked by the compiler on both sides, but about ninety functions with a struct for each settings type, written twice.

## Crate layout

Two crates. `cmdime-core` holds the decisions and is what a Windows shell uses directly; `cmdime-ffi` is the Mac's C interface to it and the only crate with unsafe code. `crates/CmdimeCore` is a small Swift package that wraps the C interface, so that no other Swift file sees a pointer. The Windows shell gets a workspace of its own under `windows/`, which the one at the root leaves out.

Rejected:

- One crate for everything: the C interface and its unsafe code would come along to Windows, which has no use for them.
- A crate per area (gestures, settings, rules): they share the settings types and are always released together, so the borders would add public interface and nothing else.
- Keeping the decisions in Swift and sharing recorded cases between two implementations: no bridge at all, but every change to a gesture would be made twice.

## Event tap thread and language

The tap is made and answered in Swift, on a thread and a run loop of its own; every key it gets goes to the arbiter in the core through the C interface. ADR 0003 has the details.

Rejected:

- The tap in Rust: it would need bindings to Core Graphics and Core Foundation for a few calls that Swift has already, and the switch it leads to goes back to Swift on the main thread anyway.
- The tap on the main run loop, as before: whatever holds the main thread holds every key.

## Ordering during a stall

A letter typed right after a trigger waits for the switch, but only for a moment: when the main thread is held up for longer, the letter goes to the source still selected and the switch follows. ADR 0003 gives the limits and the reasons.

Rejected:

- Waiting however long it takes: a held-up main thread would hold typing again.
- Not waiting: letters would now and then overtake the switch with nothing held up.
