#if os(macOS)
import AppKit
import ApplicationServices
import CoreGraphics
import Foundation
import KeyboardSwitcherCore

/// Runs the reliability lab: for every slot, switch the way the user switches, then type into a
/// real third-party text client and read back what came out.
///
/// The text client is TextEdit rather than a window of our own. A freshly focused window inside
/// this process is the client least likely to reproduce a switch that reports success and types
/// latin, which is the whole failure this exists to catch.
struct LabRunner {
    static let textEditID = "com.apple.TextEdit"

    private let config: SwitcherConfig
    /// Empty runs every slot; otherwise only these slot ids, for narrowing a failure down.
    private let onlySlots: Set<String>
    private let options: LabOptions
    private let service = MacInputSourceService()
    private let stage: MacLabStage

    /// The client is TextEdit unless the options name another app, which is given a local page holding one
    /// focused text area. That is how a browser is measured.
    init(config: SwitcherConfig, onlySlots: Set<String>, options: LabOptions) {
        var options = options
        if options.clientBundleID.isEmpty { options.clientBundleID = Self.textEditID }
        options.clientName = Self.name(ofClient: options.clientBundleID)
        self.config = config
        self.onlySlots = onlySlots
        self.options = options
        stage = MacLabStage(clientBundleID: options.clientBundleID)
    }

    private var clientBundleID: String { options.clientBundleID }
    private var clientName: String { options.clientName }

    func run(json: Bool) throws {
        guard AXIsProcessTrusted() else {
            fputs(
                "error: the lab types into \(clientName) and reads the text back, which needs Accessibility.\n"
                    + "Grant it to the program running keyboardctl in System Settings > Privacy & Security > Accessibility.\n",
                stderr
            )
            exit(6)
        }
        if let awayBundleID = options.awayBundleID {
            guard config.rememberInputSourcePerApp else {
                fputs("error: --away measures App Memory; turn on \"Remember input source per app\" in CmdIME first.\n", stderr)
                exit(9)
            }
            guard awayBundleID != clientBundleID else {
                fputs("error: --away needs an app other than the client (\(clientBundleID)).\n", stderr)
                exit(9)
            }
        }
        do {
            report(try measure(), json: json)
        } catch let stop as LabStop {
            Self.end(on: stop, client: clientName)
        }
    }

    static func end(on stop: LabStop, client: String) -> Never {
        fputs("error: \(stop.message(client: client))\n", stderr)
        exit(stop.exitCode)
    }

    private func measure() throws -> [LabSlotResult] {
        let sources = try service.listInputSources()
        let originalSource = try? service.currentInputSource()
        defer { if let originalSource { _ = try? service.selectInputSource(id: originalSource.id) } }

        // A name of its own for every run: a draft left open by an earlier run is not this one.
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("cmd-ime-lab-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let document = try openScratchDocument(in: folder)
        let typist = try LabTypist(
            confirming: document, on: MacLabDesktop(draftIsPage: clientBundleID != Self.textEditID)
        )
        let session = LabSession(config: config, sources: sources, options: options, typist: typist, stage: stage)
        return try config.slots
            .filter { onlySlots.isEmpty || onlySlots.contains($0.id.rawValue) }
            .compactMap { try session.run($0) }
    }

    // MARK: - Driving the client

    /// The name the report uses for the client, since a result only holds for the client it ran in.
    private static func name(ofClient clientBundleID: String) -> String {
        guard clientBundleID != Self.textEditID,
              let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: clientBundleID) else {
            return clientBundleID == Self.textEditID ? "TextEdit" : clientBundleID
        }
        return FileManager.default.displayName(atPath: url.path).replacingOccurrences(of: ".app", with: "")
    }

    /// Opens the draft of this run in the client. Whether it got the focus is `LabTypist`'s to confirm.
    private func openScratchDocument(in folder: URL) throws -> URL {
        let isTextEdit = clientBundleID == Self.textEditID
        let url = folder.appendingPathComponent(isTextEdit ? "cmd-ime-lab.txt" : "cmd-ime-lab.html")
        try (isTextEdit ? "" : Self.scratchPage).write(to: url, atomically: true, encoding: .utf8)
        let opener = Process()
        opener.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        opener.arguments = ["-b", clientBundleID, url.path]
        try opener.run()
        opener.waitUntilExit()
        for _ in 0..<80 {
            stage.settle(milliseconds: 100)
            if stage.frontmostBundleID() == clientBundleID {
                if !isTextEdit {
                    // Chromium builds its accessibility tree only when asked; without this the
                    // text area's value is not readable. Then let the page load and focus.
                    let app = NSRunningApplication.runningApplications(withBundleIdentifier: clientBundleID).first
                    if let app {
                        AXUIElementSetAttributeValue(
                            AXUIElementCreateApplication(app.processIdentifier),
                            "AXManualAccessibility" as CFString, kCFBooleanTrue
                        )
                    }
                    stage.settle(milliseconds: 1500)
                }
                return url
            }
        }
        throw LabStop.draftNotConfirmed
    }

    /// One text area that takes focus on load, and nothing else that could catch a key.
    static let scratchPage = """
        <!doctype html><meta charset="utf-8"><title>cmd-ime-lab</title>
        <textarea id="t" autofocus style="width:90vw;height:60vh;font-size:24px"></textarea>
        <script>window.addEventListener("load", function () { document.getElementById("t").focus(); });</script>
        """

    // MARK: - Report

    private func report(_ results: [LabSlotResult], json: Bool) {
        let macOS = ProcessInfo.processInfo.operatingSystemVersionString
        if json {
            for result in results {
                for (index, record) in result.records.enumerated() {
                    print(LabLine(record, of: result.slot, attempt: index + 1, client: clientName, macOS: macOS).text)
                }
            }
            return
        }
        let judged = results.filter(\.isJudged)
        let passed = judged.filter(\.passed)
        // The client is part of the claim: a number without it is not one we could defend.
        print("\(passed.count) of \(judged.count) slots produce the right language in \(clientName)")
        print("macOS \(macOS), \(options.attempts) attempts per slot\n")
        for result in results {
            let shape = LabRunShape(verdicts: result.verdicts)
            print("  \(result.slot.name)  [\(result.plan.target.localizedName)]  via \(result.plan.trigger)")
            // The run as a picture: where the failures sit matters as much as how many there are.
            print("    \(result.verdicts.map(Self.mark).joined())")
            print("    \(shape.summary)")
            for case let .notThroughApp(reason) in result.verdicts.prefix(1) {
                print("      not through the app: \(reason)")
            }
            for (index, record) in result.records.enumerated() where record.verdict != .pass {
                print("      attempt \(index + 1): \(record.note)")
            }
            if case let .fail(failure) = result.verdicts.first(where: { if case .fail = $0 { return true } else { return false } }),
               let known = LabKnownIssue.note(sourceID: result.plan.target.id, failure: failure) {
                print("      \(known)")
            }
        }
    }

    /// One character per attempt, so a thirty-attempt run reads at a glance.
    private static func mark(_ verdict: LabVerdict) -> String {
        switch verdict {
        case .pass: "."
        case .fail: "x"
        case .unjudged: "?"
        case .notThroughApp: "~"
        case .void: "-"
        }
    }
}
#endif
