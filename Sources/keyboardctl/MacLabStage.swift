#if os(macOS)
import AppKit
import Foundation
import KeyboardSwitcherCore

/// Sources and apps for the reliability lab, on the machine it runs on.
struct MacLabStage: LabStage {
    let clientBundleID: String
    private let service = MacInputSourceService()

    init(clientBundleID: String) {
        self.clientBundleID = clientBundleID
    }

    /// Selects from a short-lived child process rather than this one.
    ///
    /// Measured 2026-09-20: when the process that then synthesises the keystrokes is also the one
    /// that called TISSelectInputSource, WeType took every letter as committed latin (3 of 3),
    /// while the same selection made by a separate process composed every time (3 of 3). A lab
    /// that selected in-process would therefore report a failure of its own making.
    ///
    /// The child only selects. It sends no key of its own, because nothing in it checks the focus.
    func select(_ sourceID: String) {
        let child = Process()
        child.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
        child.arguments = SourceCommandPolicy.selectOnlyArguments(id: sourceID)
        try? child.run()
        child.waitUntilExit()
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
