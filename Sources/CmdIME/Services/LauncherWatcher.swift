import AppKit
import ApplicationServices
import KeyboardSwitcherCore

/// Notices a launcher panel (Raycast, Spotlight, Alfred) taking the keyboard, off the main thread.
///
/// A panel never changes the frontmost app or the menu bar owner, and macOS posts nothing when it
/// opens or closes; the system-wide focused application is the one place it shows (2026-10-04 probe,
/// `.claude/work/launcher-probe/results.md`). So this polls that attribute on its own thread while
/// it runs, and posts to main only when the panel in front changes. Main never waits on it.
final class LauncherWatcher: NSObject, @unchecked Sendable {
    /// A panel is noticed at most this late; the probe saw one poll at this rate catch every open.
    private static let pollInterval: TimeInterval = 0.1
    /// One read must not hold the next poll for long.
    private static let readBudget: Float = 0.1

    /// Gets the pid of the launcher whose panel now has the keyboard, or nil, and the last time a read
    /// found it otherwise (system uptime), on main.
    @MainActor var onChange: ((pid_t?, TimeInterval?) -> Void)?
    /// Started on main and read by the keyboard listener's thread, which asks for a look.
    private let watching = NSLock()
    private var startedThread: Thread?
    private var thread: Thread? { watching.withLock { startedThread } }
    /// Counts `setRunning` calls; touched only on main. A change posted under an older run is dropped
    /// there, so a panel seen before a stop never lands after the next start.
    private var run = 0

    // Touched only on the watcher thread.
    private var timer: Timer?
    private var runNumber = 0
    private var systemWide: AXUIElement?
    private var presence = LauncherPresence()
    private var lastFocusedPID: pid_t?
    private var lastFocusedIsLauncher = false

    /// Starts or stops polling. Called on main; returns at once.
    func setRunning(_ running: Bool) {
        if thread == nil {
            guard running else { return }
            let thread = Thread { [weak self] in self?.runThread() }
            thread.name = "CmdIME launcher watcher"
            thread.qualityOfService = .userInitiated
            thread.start()
            watching.withLock { startedThread = thread }
        }
        guard let thread else { return }
        run += 1
        perform(#selector(apply(_:)), on: thread, with: Run(isRunning: running, number: run), waitUntilDone: false)
    }

    /// Looks once more now, for a trigger that was pressed at `pressedAt` (system uptime): which panel it
    /// was pressed in can only be told from a look made at that moment. From any thread; returns at once.
    func look(pressedAt: TimeInterval) {
        guard let thread else { return }
        perform(#selector(look(forPressAt:)), on: thread, with: NSNumber(value: pressedAt), waitUntilDone: false)
    }

    private final class Run: NSObject {
        let isRunning: Bool
        let number: Int

        init(isRunning: Bool, number: Int) {
            self.isRunning = isRunning
            self.number = number
        }
    }

    private func runThread() {
        // A port keeps the run loop alive while stopped.
        RunLoop.current.add(Port(), forMode: .default)
        while !Thread.current.isCancelled {
            RunLoop.current.run(mode: .default, before: .distantFuture)
        }
    }

    @objc private func apply(_ run: Run) {
        dispatchPrecondition(condition: .notOnQueue(.main))
        timer?.invalidate()
        timer = nil
        runNumber = run.number
        guard run.isRunning else {
            // Stopping ends any panel: main hears nothing more until polling starts again.
            presence = LauncherPresence()
            systemWide = nil
            return
        }
        // Starting from no panel: the first launcher read is posted even if one showed before the stop.
        presence = LauncherPresence()
        let systemWide = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(systemWide, Self.readBudget)
        self.systemWide = systemWide
        let timer = Timer(timeInterval: Self.pollInterval, repeats: true) { [weak self] _ in self?.poll() }
        RunLoop.current.add(timer, forMode: .default)
        self.timer = timer
    }

    @objc private func look(forPressAt pressedAt: NSNumber) {
        guard let systemWide else { return }
        let begunAt = ProcessInfo.processInfo.systemUptime
        let found = read(systemWide)
        let endedAt = ProcessInfo.processInfo.systemUptime
        if presence.recordLook(found, pressedAt: pressedAt.doubleValue, begunAt: begunAt, endedAt: endedAt) { postChange() }
    }

    private func poll() {
        guard let systemWide else { return }
        let begunAt = ProcessInfo.processInfo.systemUptime
        let found = read(systemWide)
        if presence.record(found, at: begunAt, endedAt: ProcessInfo.processInfo.systemUptime) { postChange() }
    }

    private func postChange() {
        let pid = presence.launcherPID
        let changedAfter = presence.changedAfter
        let posted = runNumber
        DispatchQueue.main.async { [weak self] in
            guard let self, self.run == posted else { return }
            MainActor.assumeIsolated { self.onChange?(pid, changedAfter) }
        }
    }

    private func read(_ systemWide: AXUIElement) -> LauncherPresence.Read {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(systemWide, kAXFocusedApplicationAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else {
            return .failed
        }
        var pid: pid_t = 0
        guard AXUIElementGetPid(value as! AXUIElement, &pid) == .success else { return .failed }
        // The bundle id is looked up only when the focused process changes.
        if pid != lastFocusedPID {
            lastFocusedPID = pid
            let bundleID = NSRunningApplication(processIdentifier: pid)?.bundleIdentifier
            lastFocusedIsLauncher = bundleID.map(LauncherCatalog.isLauncher) ?? false
        }
        return lastFocusedIsLauncher ? .launcher(pid) : .other
    }
}
