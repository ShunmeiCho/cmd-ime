#if os(macOS)
import AppKit
import Foundation
import KeyboardSwitcherCore

/// The short-lived process the lab selects from, rather than this one.
///
/// Measured 2026-09-20: when the process that then synthesises the keystrokes is also the one
/// that called TISSelectInputSource, WeType took every letter as committed latin (3 of 3),
/// while the same selection made by a separate process composed every time (3 of 3). A lab
/// that selected in-process would therefore report a failure of its own making.
///
/// The child only selects. It sends no key of its own, because nothing in it checks the focus.
enum LabChild {
    /// How long the child may take to see its selection arrive. It ends as soon as it does; what it waits by
    /// itself is short, and a run must not stop because a Mac was slow once.
    private static let confirmMs = 1000

    /// The file this process runs. `CommandLine.arguments[0]` is only what was typed: found through PATH it has
    /// no folder, and would name a file in the current one.
    static func ownPath() -> String? {
        // PROC_PIDPATHINFO_MAXSIZE, which Swift does not import.
        var path = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        guard proc_pidpath(getpid(), &path, UInt32(path.count)) > 0 else { return nil }
        return String(decoding: path.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
    }

    /// What the lab needs of what `source select --json` says.
    private struct Answer: Decodable {
        let confirmed: Bool
    }

    static func select(_ sourceID: String, with executable: String?) throws {
        func stop(_ reason: String) -> LabStop { .notSelected(source: sourceID, reason: reason) }
        guard let executable else { throw stop("keyboardctl did not find its own file.") }
        let child = Process()
        child.executableURL = URL(fileURLWithPath: executable)
        // It says itself why it did not select, and the run ends on that.
        child.arguments = SourceCommandPolicy.selectOnlyArguments(id: sourceID).filter { $0 != "--quiet" } + [String(confirmMs), "--json"]
        let said = Pipe()
        child.standardOutput = said
        do {
            try child.run()
        } catch {
            throw stop("\(executable) did not start: \(error.localizedDescription)")
        }
        let answer = said.fileHandleForReading.readDataToEndOfFile()
        child.waitUntilExit()
        guard child.terminationReason == .exit, child.terminationStatus == 0 else {
            throw stop("\(executable) ended with \(child.terminationReason == .exit ? "code" : "signal") \(child.terminationStatus).")
        }
        // It ends well too when something else selected another source while it waited.
        guard (try? JSONDecoder().decode(Answer.self, from: answer))?.confirmed == true else {
            throw stop("\(executable) did not say that it selected the source.")
        }
    }
}

/// Sources and apps for the reliability lab, on the machine it runs on.
struct MacLabStage: LabStage {
    let clientBundleID: String
    private let service = MacInputSourceService()

    init(clientBundleID: String) {
        self.clientBundleID = clientBundleID
    }

    func select(_ sourceID: String) throws {
        try LabChild.select(sourceID, with: LabChild.ownPath())
    }

    func currentSource() -> InputSourceInfo? {
        try? service.currentInputSource()
    }

    func recipes() -> [ActivationRecipe] {
        ActivationRecipeStore().load().recipes
    }

    func reactivateClient() {
        NSRunningApplication.runningApplications(withBundleIdentifier: clientBundleID).first?.activate(options: [])
    }

    /// Activates `bundleID`, launching it if needed, and waits until it is in front.
    func bringToFront(_ bundleID: String) -> Bool {
        if let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first {
            app.activate(options: [])
        } else {
            let opener = Process()
            opener.executableURL = URL(fileURLWithPath: "/usr/bin/open")
            opener.arguments = ["-b", bundleID]
            guard (try? opener.run()) != nil else { return false }
            opener.waitUntilExit()
        }
        for _ in 0..<40 {
            settle(milliseconds: 100)
            if frontmostBundleID() == bundleID { return true }
        }
        return false
    }

    func frontmostBundleID() -> String? {
        // NSWorkspace refreshes through the run loop; a CLI that never pumps it reads a stale value.
        CFRunLoopRunInMode(.defaultMode, 0.02, false)
        return NSWorkspace.shared.frontmostApplication?.bundleIdentifier
    }

    func settle(milliseconds: Int) {
        RunLoop.current.run(until: Date(timeIntervalSinceNow: Double(milliseconds) / 1000))
    }
}
#endif
