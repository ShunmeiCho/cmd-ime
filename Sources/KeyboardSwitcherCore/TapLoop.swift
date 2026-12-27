#if os(macOS)
import CoreFoundation
import Foundation

/// The run loop the event taps sit on: a thread of its own, so that a busy main thread never holds a key back.
final class TapLoop: @unchecked Sendable {
    let runLoop: CFRunLoop
    private let ownsThread: Bool

    init(threadName: String) {
        // Set before the signal, read after it.
        nonisolated(unsafe) var started: CFRunLoop!
        let isReady = DispatchSemaphore(value: 0)
        let thread = Thread {
            started = CFRunLoopGetCurrent()
            // A run loop with nothing on it ends at once.
            var context = CFRunLoopSourceContext()
            CFRunLoopAddSource(started, CFRunLoopSourceCreate(kCFAllocatorDefault, 0, &context), .commonModes)
            isReady.signal()
            CFRunLoopRun()
        }
        thread.name = threadName
        thread.qualityOfService = .userInteractive
        thread.start()
        isReady.wait()
        runLoop = started
        ownsThread = true
    }

    /// A run loop that somebody else runs.
    init(_ runLoop: CFRunLoop) {
        self.runLoop = runLoop
        ownsThread = false
    }

    /// Runs `work` on the loop's thread and waits for it.
    func sync(_ work: @escaping () -> Void) {
        guard CFRunLoopGetCurrent() !== runLoop else {
            work()
            return
        }
        let isDone = DispatchSemaphore(value: 0)
        perform {
            work()
            isDone.signal()
        }
        isDone.wait()
    }

    /// Ends the thread once what it is doing now is done.
    func end() {
        guard ownsThread else { return }
        // A stop from outside is lost when the loop has not begun to run yet.
        perform { CFRunLoopStop(CFRunLoopGetCurrent()) }
    }

    private func perform(_ work: @escaping () -> Void) {
        CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue, work)
        CFRunLoopWakeUp(runLoop)
    }

    /// One alarm on the loop's thread, off until it is set.
    final class Alarm: @unchecked Sendable {
        /// Kept because the timer is not: it only points at its run loop, and taking it off one that is just
        /// going away with its thread is a crash.
        private let loop: TapLoop
        private let timer: CFRunLoopTimer
        private static let never = Date.distantFuture.timeIntervalSinceReferenceDate

        init(on loop: TapLoop, ring: @escaping () -> Void) {
            self.loop = loop
            // It has to repeat: a timer that does not is gone after the first time.
            timer = CFRunLoopTimerCreateWithHandler(kCFAllocatorDefault, Self.never, Self.never, 0, 0) { _ in ring() }
            CFRunLoopAddTimer(loop.runLoop, timer, .commonModes)
        }

        /// Nil turns it off. From any thread.
        func set(in seconds: TimeInterval?) {
            CFRunLoopTimerSetNextFireDate(timer, seconds.map { CFAbsoluteTimeGetCurrent() + $0 } ?? Self.never)
        }

        deinit {
            CFRunLoopTimerInvalidate(timer)
        }
    }
}
#endif
