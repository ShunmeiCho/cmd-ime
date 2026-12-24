import AppKit
import Carbon
import KeyboardSwitcherCore

/// Follows which app is in front and drives App Memory and App Rules (CONTEXT.md): remembers the
/// input source last used in each app, selects what a rule, the memory or the default slot asks
/// for when an app comes back, and puts back the source a password field replaced. The decisions
/// live in `AppMemoryTracker`; this class only observes, reads the current state and asks the
/// monitor to switch, so a restore obeys the same supersession and Kana rules as a trigger.
@MainActor
final class AppMemoryController {
    private let inputSources: InputSourceService
    private let monitor: () -> EventTapMonitor?
    private let sources: () -> [InputSourceInfo]
    private let slotForSourceID: (String) -> InputRole?
    private let sourceForSlot: (InputRole) -> InputSourceInfo?
    private var settings = AppActivationSettings()
    private var tracker = AppMemoryTracker(ownAppID: AppMemoryController.ownAppID)
    private var activationObserver: NSObjectProtocol?
    private var secureInputEndPoll: Timer?
    private var publishedMemory: [String: String] = [:]
    /// Reads the page in front of a browser for website rules, on its own thread.
    private lazy var websites = WebsiteWatcher { [weak self] reading in
        MainActor.assumeIsolated { self?.websiteDidRead(reading) }
    }
    /// What the watcher was last pointed at, so it is only retargeted when that changes.
    private var websiteTarget: WebsiteTarget?
    /// Asks for the program in the terminal's focused pane for Program Rules, on its own thread.
    private lazy var programs = ProgramWatcher(
        onReading: { [weak self] reading in
            MainActor.assumeIsolated { self?.programDidRead(reading) }
        },
        onPaneFocus: { [weak self] pid, paneID, time in
            MainActor.assumeIsolated { self?.paneDidFocus(pid: pid, paneID: paneID, at: time) }
        },
        onSlowRead: { [weak self] _, generation in
            MainActor.assumeIsolated { self?.extendHold(generation: generation) }
        }
    )
    private var programTarget: ProgramTarget?
    /// Notices a launcher panel taking the keyboard, on its own thread.
    private lazy var launchers = LauncherWatcher { [weak self] pid, changedAfter in
        MainActor.assumeIsolated { self?.launcherDidChange(pid: pid, changedAfter: changedAfter) }
    }
    /// The launcher whose panel has the keyboard, as the watcher last said; it counts as the app in front.
    private var launcherInFront: NSRunningApplication?
    /// Whether `launchers` polls right now.
    private var isWatchingLaunchers = false
    /// Polling stopped under a panel; once the screen is in use again, the app underneath counts as
    /// coming to the front.
    private var hasUnfinishedPanel = false
    private var screenObservers: [(center: NotificationCenter, token: NSObjectProtocol)] = []
    private var screenRecheck: Timer?
    /// The generation whose wait for the page already has its expiry scheduled.
    private var heldGeneration: Int?
    /// Which expiry ends a wait that a read of another machine's panes asked to extend.
    private var holdExtension = SurfaceHoldExtension()
    /// Where a tracker built by the next `start()` begins counting.
    private var nextGenerationBase = 0

    private struct WebsiteTarget: Equatable {
        let pid: pid_t
        let generation: Int
        let rules: [WebsiteRule]
    }

    private struct ProgramTarget: Equatable {
        let pid: pid_t
        let generation: Int
        let rules: [ProgramRule]
        let readsOverSSH: Bool
    }

    private(set) var isActive = false
    /// App id to remembered source id, every time that changes.
    var onMemoryChange: (([String: String]) -> Void)?

    init(
        inputSources: InputSourceService,
        monitor: @escaping () -> EventTapMonitor?,
        sources: @escaping () -> [InputSourceInfo],
        slotForSourceID: @escaping (String) -> InputRole?,
        sourceForSlot: @escaping (InputRole) -> InputSourceInfo?
    ) {
        self.inputSources = inputSources
        self.monitor = monitor
        self.sources = sources
        self.slotForSourceID = slotForSourceID
        self.sourceForSlot = sourceForSlot
    }

    /// Follows apps only while some per-app setting is on and the listener runs: paused means
    /// CmdIME leaves input sources alone. Stopping forgets everything.
    func update(settings: AppActivationSettings, isListening: Bool) {
        self.settings = settings
        let shouldRun = isListening && settings.isAnythingOn
        if shouldRun, isActive {
            // New settings can retire a website switch still on its way.
            let restore = tracker.update(
                settings: settings,
                context: context(frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier)
            )
            publishMemory()
            syncWebsiteWatch()
            syncLauncherWatch()
            perform(restore)
        } else if shouldRun {
            start()
        } else if isActive {
            stop()
        }
    }

    /// A trigger was just pressed; the switch it asks for comes later.
    func triggerDidPress() {
        guard isActive else { return }
        launchers.look()
    }

    /// The selected input source changed, by any route.
    func sourceDidChange() {
        guard isActive, isPermitted, let current = currentSourceID() else { return }
        let frontmost = NSWorkspace.shared.frontmostApplication?.processIdentifier
        tracker.sourceChanged(to: current, context: context(frontmostPID: frontmost), at: Self.now)
        afterTrackerChange()
    }

    /// The monitor confirmed a switch it made (a trigger or a restore). It reports before it ends
    /// the switch, so a trigger still reads as pending here; for one, the app really in front is
    /// read now rather than waiting for its activation notification, which may come later.
    func switchDidConfirm(sourceID: String) {
        guard isActive else { return }
        let frontmost = NSWorkspace.shared.frontmostApplication
        let context = context(frontmostPID: frontmost?.processIdentifier)
        if context.isTriggerPending {
            let actual = actualFrontmostApp()
            tracker.triggerConfirmed(
                sourceID: sourceID,
                actualFrontmostAppID: Self.appID(of: actual),
                isRegularApp: actual?.countsAsApp ?? false,
                context: context,
                browserPID: Self.browserPID(of: actual),
                terminalPID: Self.terminalPID(of: actual),
                at: Self.now
            )
        } else {
            tracker.switchConfirmed(sourceID: sourceID, context: context)
        }
        afterTrackerChange()
    }

    func forget(appID: String) {
        tracker.forget(appID)
        publishMemory()
    }

    func forgetAll() {
        tracker.forgetAll()
        afterTrackerChange()
    }

    private func start() {
        tracker = AppMemoryTracker(
            ownAppID: Self.ownAppID,
            frontmostAppID: Self.trackedAppID(of: actualFrontmostApp()),
            frontBrowserPID: Self.browserPID(of: actualFrontmostApp()),
            frontTerminalPID: Self.terminalPID(of: actualFrontmostApp()),
            // Never a number an earlier run used: a read or an expiry left over from it stays stale.
            activationGeneration: nextGenerationBase,
            settings: settings
        )
        // Only activations are observed, never terminations: an app that quits and comes back
        // keeps its memory, because apps are keyed by bundle id or path, not by process.
        activationObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil,
            queue: .main
        ) { [weak self] notification in
            let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            MainActor.assumeIsolated { self?.appDidActivate(app) }
        }
        isActive = true
        observeScreen()
        syncLauncherWatch()
        sourceDidChange()
    }

    private func stop() {
        if let activationObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(activationObserver)
        }
        activationObserver = nil
        for observer in screenObservers { observer.center.removeObserver(observer.token) }
        screenObservers = []
        nextGenerationBase = tracker.activationGeneration + 1
        heldGeneration = nil
        tracker.forgetAll()
        isActive = false
        syncLauncherWatch()
        hasUnfinishedPanel = false
        afterTrackerChange()
    }

    /// Everything that may end or begin a pause of the launcher watcher. Each notice only prompts a
    /// look at the screen itself, so their order and a lost one do not matter.
    private func observeScreen() {
        let workspace = NSWorkspace.shared.notificationCenter
        let distributed = DistributedNotificationCenter.default()
        let notices: [(NotificationCenter, Notification.Name)] = [
            (workspace, NSWorkspace.screensDidSleepNotification),
            (workspace, NSWorkspace.screensDidWakeNotification),
            (workspace, NSWorkspace.sessionDidResignActiveNotification),
            (workspace, NSWorkspace.sessionDidBecomeActiveNotification),
            (distributed, Notification.Name("com.apple.screenIsLocked")),
            (distributed, Notification.Name("com.apple.screenIsUnlocked")),
        ]
        screenObservers = notices.map { center, name in
            let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.syncLauncherWatch()
                    // The session can still read as locked while its notice goes out.
                    self?.recheckScreen(after: 1)
                }
            }
            return (center, token)
        }
    }

    private func recheckScreen(after delay: TimeInterval?) {
        screenRecheck?.invalidate()
        screenRecheck = delay.map { delay in
            let timer = Timer.scheduledTimer(withTimeInterval: delay, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated { self?.syncLauncherWatch() }
            }
            timer.tolerance = delay / 5
            return timer
        }
    }

    /// Starts or stops the launcher watcher to match the settings and the screen.
    private func syncLauncherWatch() {
        let screen = Self.screen()
        let isNeeded = isActive && LauncherPolling.isNeeded(settings: settings, screen: screen)
        recheckScreen(after: isActive ? LauncherPolling.recheckDelay(settings: settings, screen: screen) : nil)
        if isNeeded != isWatchingLaunchers {
            isWatchingLaunchers = isNeeded
            launchers.setRunning(isNeeded)
            if !isNeeded, launcherInFront != nil {
                launcherInFront = nil
                hasUnfinishedPanel = true
            }
        }
        // Not on a locked screen: nothing may switch while its password field is up.
        guard isActive, hasUnfinishedPanel, screen.isInUse else { return }
        hasUnfinishedPanel = false
        appDidActivate(actualFrontmostApp())
    }

    private static func screen() -> LauncherPolling.Screen {
        let session = CGSessionCopyCurrentDictionary() as? [String: Any]
        let isLocked = session?["CGSSessionScreenIsLocked"] as? Bool ?? false
        let isOnConsole = session?["kCGSSessionOnConsoleKey"] as? Bool ?? true
        return LauncherPolling.Screen(
            isDisplayAsleep: CGDisplayIsAsleep(CGMainDisplayID()) != 0, isLocked: isLocked || !isOnConsole
        )
    }

    private func appDidActivate(_ app: NSRunningApplication?, panelChangedAfter: TimeInterval? = nil) {
        guard isActive, let app, let noticedID = Self.appID(of: app) else { return }
        // Someone is at the screen, whatever its last notice said.
        if screenRecheck != nil { syncLauncherWatch() }
        guard isPermitted else {
            // Nothing is read once permission is gone, a browser's pages included.
            syncWebsiteWatch()
            return
        }
        // Reconcile to what is in front now; the notice may be stale (see AppMemoryTracker.appActivated).
        let actual = actualFrontmostApp() ?? app
        let restore = tracker.appActivated(
            noticedID,
            isRegularApp: actual.countsAsApp,
            currentSourceID: currentSourceID(),
            // Secure input belongs to the process in front, which a system alert can be; identity comes from `actual`.
            context: context(frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier),
            actualFrontmostAppID: Self.appID(of: actual),
            browserPID: Self.browserPID(of: actual),
            terminalPID: Self.terminalPID(of: actual),
            panelChangedAfter: panelChangedAfter,
            slotOfSource: slotForSourceID
        )
        let targetBefore = websiteTarget
        let programTargetBefore = programTarget
        afterTrackerChange()
        // A read made while another app was briefly in front was dropped; with the browser back
        // and the watcher still on it, ask for a fresh one. The same goes for a terminal.
        if websiteTarget != nil, websiteTarget == targetBefore {
            websites.refresh()
        }
        if programTarget != nil, programTarget == programTargetBefore {
            programs.refresh()
        }
        perform(restore)
    }

    /// A launcher panel took the keyboard (`pid`) or gave it back (nil). macOS posts no activation
    /// for either, so this is one: of the launcher, or of the app underneath when the panel hides.
    /// It comes up to a poll late; `changedAfter` is the last time the watcher saw no change yet.
    private func launcherDidChange(pid: pid_t?, changedAfter: TimeInterval?) {
        guard isActive else { return }
        if pid == nil, let changedAfter, let openedAfter = tracker.panelOpenedAfter {
            monitor()?.dropWaitingTap(madeSince: openedAfter, before: changedAfter)
        }
        launcherInFront = pid.flatMap { NSRunningApplication(processIdentifier: $0) }
        appDidActivate(actualFrontmostApp(), panelChangedAfter: changedAfter)
    }

    /// A read of the program in the terminal's focused pane came back from the watcher thread:
    /// a prompt to look, like a read of a page.
    private func programDidRead(_ reading: ProgramReading) {
        guard isActive, isPermitted else {
            syncWebsiteWatch()
            return
        }
        let restore = tracker.programRead(
            reading,
            actualFrontmostAppID: Self.appID(of: actualFrontmostApp()),
            actualTerminalPID: Self.terminalPID(of: actualFrontmostApp()),
            currentSourceID: currentSourceID(),
            context: context(frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier),
            slotOfSource: slotForSourceID
        )
        afterTrackerChange()
        perform(restore)
    }

    /// Focus moved to the pane `paneID` of the terminal; the watcher received the notice at
    /// `time`. For a new pane the tracker starts a new generation, which points the watcher at
    /// it, and the read that follows applies the pane's rule.
    private func paneDidFocus(pid: pid_t, paneID: String, at time: TimeInterval) {
        guard isActive, isPermitted else { return }
        tracker.paneFocused(
            pid: pid,
            paneID: paneID,
            at: time,
            actualFrontmostAppID: Self.appID(of: actualFrontmostApp()),
            actualTerminalPID: Self.terminalPID(of: actualFrontmostApp())
        )
        afterTrackerChange()
    }

    /// A read of the page in front came back from the watcher thread. Like an activation notice it
    /// is a prompt to look: the tracker drops it unless it is for the browser in front now.
    private func websiteDidRead(_ reading: WebsiteReading) {
        guard isActive, isPermitted else {
            syncWebsiteWatch()
            return
        }
        let restore = tracker.websiteRead(
            reading,
            actualFrontmostAppID: Self.appID(of: actualFrontmostApp()),
            actualBrowserPID: Self.browserPID(of: actualFrontmostApp()),
            currentSourceID: currentSourceID(),
            context: context(frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier),
            slotOfSource: slotForSourceID
        )
        afterTrackerChange()
        perform(restore)
    }

    /// The browser's own target waited for its page and no read came in time.
    private func websiteHoldDidExpire(generation: Int, isExtended: Bool = false) {
        guard isActive, isPermitted, holdExtension.counts(generation: generation, isExtended: isExtended) else { return }
        let actual = actualFrontmostApp()
        let context = context(frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier)
        // The wait belongs to a browser or to a terminal; the tracker ignores the other's expiry.
        let restore = tracker.programWatch == nil
            ? tracker.websiteHoldExpired(
                generation: generation,
                actualFrontmostAppID: Self.appID(of: actual),
                actualBrowserPID: Self.browserPID(of: actual),
                currentSourceID: currentSourceID(),
                context: context,
                slotOfSource: slotForSourceID
            )
            : tracker.programHoldExpired(
                generation: generation,
                actualFrontmostAppID: Self.appID(of: actual),
                actualTerminalPID: Self.terminalPID(of: actual),
                currentSourceID: currentSourceID(),
                context: context,
                slotOfSource: slotForSourceID
            )
        afterTrackerChange()
        perform(restore)
    }

    /// Points the watcher at the browser the tracker wants read, and bounds the wait for its page.
    private func syncWebsiteWatch() {
        // Pages are read only while following runs and CmdIME is still permitted to.
        let watch = isActive && isPermitted ? tracker.websiteWatch : nil
        let target = watch.map { WebsiteTarget(pid: $0.pid, generation: $0.generation, rules: settings.websiteRules) }
        if target != websiteTarget {
            websiteTarget = target
            websites.retarget(pid: target?.pid, generation: target?.generation ?? 0, rules: target?.rules ?? [])
        }
        let programWatch = isActive && isPermitted ? tracker.programWatch : nil
        let program = programWatch.map {
            ProgramTarget(pid: $0.pid, generation: $0.generation, rules: settings.programRules,
                          readsOverSSH: settings.readsHerdrMachinesOverSSH)
        }
        if program != programTarget {
            programTarget = program
            programs.retarget(pid: program?.pid, generation: program?.generation ?? 0, rules: program?.rules ?? [],
                              readsOverSSH: program?.readsOverSSH ?? false)
        }
        guard isActive, tracker.isWebsiteHoldWaiting, heldGeneration != tracker.activationGeneration else { return }
        let generation = tracker.activationGeneration
        heldGeneration = generation
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.websiteHoldBudget) { [weak self] in
            self?.websiteHoldDidExpire(generation: generation)
        }
    }

    /// How long a browser's own target waits for the first read of its page.
    private static let websiteHoldBudget: TimeInterval = 0.25

    /// The watcher is reading another machine's panes for `generation`: a terminal's own target
    /// still waiting for that read waits `HerdrRemote.holdBudget` instead, counted from now.
    private func extendHold(generation: Int) {
        let waiting = isActive && tracker.isWebsiteHoldWaiting && heldGeneration == tracker.activationGeneration
            ? tracker.activationGeneration : nil
        guard holdExtension.extend(generation: generation, waitingGeneration: waiting) else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + HerdrRemote.holdBudget) { [weak self] in
            self?.websiteHoldDidExpire(generation: generation, isExtended: true)
        }
    }

    private func perform(_ restore: AppMemoryTracker.Restore) {
        guard let monitor = monitor() else { return }
        switch restore {
        case .none:
            return
        case .select(let sourceID):
            // A source uninstalled since it was remembered is skipped, not an error.
            guard let source = selectableSource(sourceID) else { return }
            monitor.requestSwitch(to: source, reportingAs: slotForSourceID(source.id))
        case .selectSlot(let slot):
            // Resolved here so the switch is a source switch the tracker can put back if the
            // app is left before it lands; a slot with no matching source is skipped.
            guard let source = sourceForSlot(slot) else { return }
            monitor.requestSwitch(to: source, reportingAs: slot)
        case .putBack(let sourceID):
            guard let source = selectableSource(sourceID) else { return }
            monitor.requestSwitch(to: source, reportingAs: nil)
        }
    }

    private func afterTrackerChange() {
        publishMemory()
        watchSecureInputEnd()
        syncWebsiteWatch()
    }

    private func publishMemory() {
        let memory = isActive ? tracker.rememberedSources : [:]
        guard memory != publishedMemory else { return }
        publishedMemory = memory
        onMemoryChange?(memory)
    }

    /// macOS posts nothing when secure input ends, and leaving a password field does not change
    /// the source back, so the end is polled for, only while a replaced source waits to return.
    private func watchSecureInputEnd() {
        guard isActive, tracker.isAwaitingSecureInputEnd else {
            secureInputEndPoll?.invalidate()
            secureInputEndPoll = nil
            return
        }
        guard secureInputEndPoll == nil else { return }
        secureInputEndPoll = Timer.scheduledTimer(withTimeInterval: Self.secureInputPollInterval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.checkSecureInputEnded() }
        }
    }

    private func checkSecureInputEnded() {
        let frontmost = NSWorkspace.shared.frontmostApplication
        guard !Self.isSecureInputHeld(byPID: frontmost?.processIdentifier) else { return }
        secureInputEndPoll?.invalidate()
        secureInputEndPoll = nil
        guard isActive, isPermitted, Self.appID(of: actualFrontmostApp()) == tracker.frontmostAppID else {
            _ = tracker.secureInputEnded(currentSourceID: nil, context: AppMemoryContext())
            return
        }
        let restore = tracker.secureInputEnded(
            currentSourceID: currentSourceID(),
            context: context(frontmostPID: frontmost?.processIdentifier),
            slotOfSource: slotForSourceID
        )
        perform(restore)
    }

    private static let secureInputPollInterval: TimeInterval = 0.25

    /// The clock the tracker orders choices and pane focus changes by; the watcher reads the same one.
    private static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    private func selectableSource(_ id: String) -> InputSourceInfo? {
        InputSourceMatcher.selectableSources(from: sources()).first { $0.id == id }
    }

    private func context(frontmostPID: pid_t?) -> AppMemoryContext {
        let monitor = monitor()
        return AppMemoryContext(
            isOwnSwitchPending: monitor?.isSwitchPending ?? false,
            isRestorePending: monitor?.isSourceSwitchPending ?? false,
            isSecureInputInFrontmostApp: Self.isSecureInputHeld(byPID: frontmostPID),
            triggerPressedAt: monitor?.pendingTriggerAt
        )
    }

    /// Permissions can be revoked while the listener object still exists; nothing is recorded
    /// or restored once they are gone. Accessibility is cheap to read on every event; the Input
    /// Monitoring preflight costs a round trip to tccd, so it is re-read at most once a second,
    /// which bursts of notifications (a Kana prelude, a Cmd-Tab) would otherwise repeat.
    private var isPermitted: Bool {
        guard AXIsProcessTrusted() else { return false }
        let now = Date()
        if let checked = inputMonitoringCheck, now.timeIntervalSince(checked.at) < Self.inputMonitoringRecheckInterval {
            return checked.granted
        }
        let granted = CGPreflightListenEventAccess()
        inputMonitoringCheck = (granted, now)
        return granted
    }
    private var inputMonitoringCheck: (granted: Bool, at: Date)?
    private static let inputMonitoringRecheckInterval: TimeInterval = 1

    private func currentSourceID() -> String? {
        (try? inputSources.currentInputSource())?.id
    }

    /// Secure input is system-wide, so only the app the system names as its holder counts. That
    /// name is the app that was in front when secure input was turned on, not the process that
    /// turned it on: a background holder is charged to that one app, and App Memory stays off for
    /// it until secure input ends. When the holder cannot be read, assume the app in front, so
    /// nothing forced gets remembered.
    private static func isSecureInputHeld(byPID pid: pid_t?) -> Bool {
        guard IsSecureEventInputEnabled() else { return false }
        guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
              let holder = session["kCGSSessionSecureInputPID"] as? Int else {
            return true
        }
        return pid.map { Int($0) == holder } ?? true
    }

    private static let ownAppID = appID(of: .current)

    /// The app the user is in: a launcher whose panel has the keyboard, else the menu bar owner,
    /// which a system alert or menu bar agent in front does not take over, so it is the last
    /// regular app underneath. Falls back to the frontmost app when nothing owns the menu bar.
    private func actualFrontmostApp() -> NSRunningApplication? {
        if let launcherInFront, !launcherInFront.isTerminated {
            return launcherInFront
        }
        return NSWorkspace.shared.menuBarOwningApplication ?? NSWorkspace.shared.frontmostApplication
    }


    /// Bundle id, or the executable path for an app without one.
    private static func appID(of app: NSRunningApplication?) -> String? {
        app?.cmdIMEAppID
    }

    /// The pid when `app` is a browser whose pages can be read for website rules.
    private static func browserPID(of app: NSRunningApplication?) -> pid_t? {
        guard let app, let bundleID = app.bundleIdentifier, isBrowser(app, bundleID: bundleID) else { return nil }
        return app.processIdentifier
    }

    /// The pid when `app` is a terminal whose focused pane can be asked for its program.
    private static func terminalPID(of app: NSRunningApplication?) -> pid_t? {
        guard let app, let bundleID = app.bundleIdentifier, TerminalCatalog.isTerminal(bundleID) else { return nil }
        return app.processIdentifier
    }

    /// A listed browser, or any app that registers for web addresses. The Info.plist answer is
    /// kept per app id: it is asked on every activation.
    private static func isBrowser(_ app: NSRunningApplication, bundleID: String) -> Bool {
        if BrowserCatalog.isBrowser(bundleID) { return true }
        if let known = opensWebPages[bundleID] { return known }
        let urlTypes = app.bundleURL.flatMap { Bundle(url: $0) }?.infoDictionary?["CFBundleURLTypes"]
        let answer = bundleID != ownAppID && BrowserCatalog.declaresWebSchemes(urlTypes: urlTypes)
        opensWebPages[bundleID] = answer
        return answer
    }

    private static var opensWebPages: [String: Bool] = [:]

    /// The app in front when following starts, if it is one the tracker follows (see
    /// `AppMemoryTracker.appActivated`): a regular app, or CmdIME.
    private static func trackedAppID(of app: NSRunningApplication?) -> String? {
        guard let app, let id = appID(of: app) else { return nil }
        return app.countsAsApp || id == ownAppID ? id : nil
    }
}
