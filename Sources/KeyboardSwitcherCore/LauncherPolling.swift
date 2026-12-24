import Foundation

/// When the launcher watcher has to read the focused application ten times a second. No panel can
/// take the keyboard on a sleeping or locked screen, and without a setting that a panel could set
/// off there is nothing to do about one.
public enum LauncherPolling {
    public struct Screen: Equatable, Sendable {
        public var isDisplayAsleep: Bool
        /// Locked, or another user has the screen.
        public var isLocked: Bool

        public init(isDisplayAsleep: Bool = false, isLocked: Bool = false) {
            self.isDisplayAsleep = isDisplayAsleep
            self.isLocked = isLocked
        }

        public var isInUse: Bool { !isDisplayAsleep && !isLocked }
    }

    /// How long a missed wake or unlock notice can keep the watcher off.
    public static let recheckInterval: TimeInterval = 15

    public static func isNeeded(settings: AppActivationSettings, screen: Screen) -> Bool {
        settings.launchersMatter && screen.isInUse
    }

    /// Seconds until the screen has to be looked at again; nil when no look at it would change
    /// anything. The notices that end a pause can get lost, so a pause never relies on them alone.
    public static func recheckDelay(settings: AppActivationSettings, screen: Screen) -> TimeInterval? {
        settings.launchersMatter && !screen.isInUse ? recheckInterval : nil
    }
}
