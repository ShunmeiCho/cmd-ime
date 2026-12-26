#if os(macOS)
import Foundation
import XCTest
@testable import KeyboardSwitcherCore

/// How long one call into the rules takes, with settings of the size a heavy user has. Copied into the
/// tests of the tree to measure; the same file compiles before and after the rules moved to Rust.
final class CallCostTests: XCTestCase {
    private let sources = [
        InputSourceInfo(id: "com.apple.keylayout.ABC", localizedName: "ABC", languages: ["en"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.SCIM.ITABC", localizedName: "Pinyin - Simplified", languages: ["zh-Hans"], isSelectCapable: true),
        InputSourceInfo(id: "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", localizedName: "Hiragana", languages: ["ja"], isSelectCapable: true),
    ]

    private func settings(rules: Int) -> SwitcherConfig {
        var config = SwitcherConfig.default
        config.rememberInputSourcePerApp = true
        config.appRules = (0 ..< rules).map { AppRule(appID: "com.example.app\($0)", target: .slot(.english)) }
        config.websiteRules = (0 ..< rules).map { WebsiteRule(domain: "site\($0).example", target: .slot(.chinese)) }
        return config
    }

    private func report(_ name: String, rules: Int, _ body: () throws -> Void) rethrows {
        for _ in 0 ..< 20 { try body() }
        var times: [Double] = []
        for _ in 0 ..< 300 {
            let start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            try body()
            times.append(Double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - start) / 1e6)
        }
        times.sort()
        print(String(format: "call-cost rules=%d %@ p50_ms=%.3f p95_ms=%.3f max_ms=%.3f", rules, name, times[150], times[285], times[299]))
    }

    func testCallCost() throws {
        for rules in [5, 100] {
            let config = settings(rules: rules)
            let written = try JSONEncoder().encode(config)
            report("match-one-slot", rules: rules) { _ = InputSourceMatcher.match(for: .japanese, sources: sources, config: config) }
            report("activation-settings", rules: rules) { _ = AppActivationSettings(config: config) }
            var tracker = AppMemoryTracker(ownAppID: "com.example.own", frontmostAppID: "com.example.app0", settings: AppActivationSettings(config: config))
            var turn = 0
            report("app-activated", rules: rules) {
                turn += 1
                _ = tracker.appActivated("com.example.app\(turn % 3)", currentSourceID: sources[turn % 2].id, context: AppMemoryContext())
            }
            try report("settings-decoded", rules: rules) { _ = try JSONDecoder().decode(SwitcherConfig.self, from: written) }
            try report("settings-encoded", rules: rules) { _ = try JSONEncoder().encode(config) }
        }
    }
}
#endif
