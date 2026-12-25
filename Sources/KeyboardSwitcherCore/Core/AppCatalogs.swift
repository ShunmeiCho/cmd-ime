import CmdimeCore
import Foundation

/// The apps the core knows by bundle id. The lists are part of the build, so they are asked for once.
private struct KnownApps: Decodable, Sendable {
    struct Browser: Decodable, Sendable {
        let id: String
        let engine: BrowserCatalog.Engine
        let isMeasured: Bool
    }

    let browsers: [Browser]
    let launchers: Set<String>
    let terminals: Set<String>

    static let all: KnownApps = Core.ask("catalog.tables", otherwise: KnownApps(browsers: [], launchers: [], terminals: []))
}

private struct AboutApp: Decodable {
    let isBrowser: Bool
    let name: String?

    static let unknown = AboutApp(isBrowser: false, name: nil)
}

/// The browsers whose page address CmdIME reads for website rules. An app that is not listed is
/// never read, unless it says it opens web pages.
public enum BrowserCatalog {
    public enum Engine: String, Decodable, Sendable {
        case webkit
        case chromium
        case gecko
    }

    private static let browsers = Dictionary(uniqueKeysWithValues: KnownApps.all.browsers.map { ($0.id, $0) })

    public static var bundleIDs: Set<String> { Set(browsers.keys) }

    /// Nil for an app that is not a listed browser.
    public static func engine(for bundleID: String) -> Engine? {
        browsers[bundleID]?.engine
    }

    public static func isBrowser(_ bundleID: String) -> Bool {
        browsers[bundleID] != nil
    }

    /// Whether an app says it opens web pages: its Info.plist `CFBundleURLTypes` lists `http` or
    /// `https`. That is how macOS itself decides what may be the default browser, so a browser
    /// this catalog has never heard of is still read for website rules. A few apps that are not
    /// browsers register the schemes too (a downloader, a link picker); reading them finds no
    /// page and changes nothing. A terminal that registers them, as iTerm2 does, is still a terminal.
    public static func declaresWebSchemes(urlTypes: Any?, by bundleID: String = "") -> Bool {
        let types = urlTypes as? [[String: Any]] ?? []
        let schemes = types.flatMap { $0["CFBundleURLSchemes"] as? [String] ?? [] }
        return Core.ask("catalog.app", ["app": bundleID, "schemes": schemes], as: AboutApp.self, otherwise: .unknown).isBrowser
    }

    /// Whether the address read was measured on this browser. The rest are listed because they share
    /// an engine with one of these, and nobody has run the read against them yet.
    public static func isMeasured(_ bundleID: String) -> Bool {
        browsers[bundleID]?.isMeasured ?? false
    }
}

/// Apps that show terminal panes, by bundle id: the only apps asked which program is in front for
/// Program Rules. A multiplexer runs inside any of them, so the list names terminals, not sources.
public enum TerminalCatalog {
    public static func isTerminal(_ bundleID: String) -> Bool {
        KnownApps.all.terminals.contains(bundleID)
    }
}

/// Launchers whose panel takes the keyboard without becoming the frontmost app, by bundle id.
/// While one shows, App Memory and App Rules treat it as the app in front.
public enum LauncherCatalog {
    public static func isLauncher(_ bundleID: String) -> Bool {
        KnownApps.all.launchers.contains(bundleID)
    }

    /// The name to show for a launcher whose app name hides it: on macOS 27 Spotlight is the Siri AI app.
    public static func displayName(for appID: String) -> String? {
        Core.ask("catalog.app", ["app": appID], as: AboutApp.self, otherwise: .unknown).name
    }

    /// Whether an app is somewhere the user types, for App Memory: a regular app, or a launcher,
    /// which is an accessory app but has a text field of its own.
    public static func countsAsApp(bundleID: String?, isRegularApp: Bool) -> Bool {
        Core.ask("catalog.countsAsApp", ["app": bundleID, "isRegular": isRegularApp], otherwise: isRegularApp)
    }
}

/// What a launcher with no rule and nothing remembered opens in. Persisted as the optional config
/// key `launcherDefault`; a missing or unreadable one is `.english`, the behaviour 0.17.0 shipped.
public enum LauncherDefault: Hashable, Sendable {
    /// The first slot whose language is English.
    case english
    /// This slot; a slot deleted since falls back to English.
    case slot(InputRole)
    /// Whatever other apps without a rule get (the default slot, or no change).
    case sameAsOtherApps
}

extension LauncherDefault: Codable {
    private enum CodingKeys: String, CodingKey {
        case kind
        case slot
    }

    private enum Kind: String, Codable {
        case english
        case slot
        case sameAsOtherApps = "apps"
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        switch try container.decode(Kind.self, forKey: .kind) {
        case .english: self = .english
        case .slot: self = .slot(try container.decode(InputRole.self, forKey: .slot))
        case .sameAsOtherApps: self = .sameAsOtherApps
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .english:
            try container.encode(Kind.english, forKey: .kind)
        case .slot(let slot):
            try container.encode(Kind.slot, forKey: .kind)
            try container.encode(slot, forKey: .slot)
        case .sameAsOtherApps:
            try container.encode(Kind.sameAsOtherApps, forKey: .kind)
        }
    }
}

/// Which launcher panel has the keyboard, from repeated reads of the focused application.
/// The caller reads Accessibility and names the result. A single failed read does not end
/// a panel that is showing (a read can fail while windows change); a second one in a row does.
public struct LauncherPresence: Equatable, Sendable {
    public enum Read: Equatable, Sendable {
        /// The focused application is a catalog launcher with this pid.
        case launcher(Int32)
        /// The focused application is anything else.
        case other
        /// The focused application could not be read.
        case failed
    }

    /// The launcher whose panel shows, or nil.
    public private(set) var launcherPID: Int32?
    /// The last change of `launcherPID` came after this read, the last one to find things as they
    /// were before it; nil when no read had.
    public private(set) var changedAfter: TimeInterval?
    /// The core's, passed back as it came.
    private var state: JSONValue?

    public init() {}

    /// A read that takes longer cannot say when what it found was so, and a look made for a trigger
    /// tells which side of a change the press was on only when it comes right after the press.
    public static let maximumLookDelay: TimeInterval = Core.ask("launcher.maximumLookDelay", otherwise: 0)

    /// Takes the extra read made for a trigger pressed at `pressedAt`. After a failed or late one
    /// nobody can say whether the press came before the next change or after it, so that change gets
    /// no `changedAfter`. A failed one does not count towards hiding a panel: enough of those in a
    /// row stand for a time only between timed reads.
    public mutating func recordLook(
        _ read: Read, pressedAt: TimeInterval, begunAt: TimeInterval, endedAt: TimeInterval
    ) -> Bool {
        step(["step": "look", "read": read, "pressedAt": pressedAt, "begunAt": begunAt, "endedAt": endedAt])
    }

    /// Takes one read, begun at `time`; true when `launcherPID` changed.
    public mutating func record(_ read: Read, at time: TimeInterval = 0, endedAt: TimeInterval? = nil) -> Bool {
        step(["step": "read", "read": read, "at": time, "endedAt": endedAt])
    }

    private mutating func step(_ input: CoreInput) -> Bool {
        struct Step: Decodable {
            struct Answer: Decodable {
                let changed: Bool
                let launcher: Int32?
                let changedAfter: TimeInterval?
            }

            let state: JSONValue
            let answer: Answer
        }
        guard let step = Core.ask("launcher.step", state.map { input.with("state", $0) } ?? input, as: Step?.self) else { return false }
        state = step.state
        launcherPID = step.answer.launcher
        changedAfter = step.answer.changedAfter
        return step.answer.changed
    }
}

extension LauncherPresence.Read: Encodable {
    private enum CodingKeys: String, CodingKey {
        case kind, pid
    }

    public func encode(to encoder: any Encoder) throws {
        var read = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .launcher(pid):
            try read.encode("launcher", forKey: .kind)
            try read.encode(pid, forKey: .pid)
        case .other: try read.encode("other", forKey: .kind)
        case .failed: try read.encode("failed", forKey: .kind)
        }
    }
}
