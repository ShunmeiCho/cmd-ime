#if os(macOS)
import AppKit
import ApplicationServices
import Foundation

/// A tap on the event stream.
protocol EventTap: AnyObject, Sendable {
    func add(to runLoop: CFRunLoop)
    func enable(_ isOn: Bool)
    /// Call on the thread of its run loop: the handler is not running then and does not run again.
    func remove()
}

/// What the listener asks of the system, so that a test can start one without permissions or real keys.
struct EventTapAccess: Sendable {
    /// Runs on the run loop the tap was added to. Nil keeps the event from everyone after the tap.
    typealias Handler = @Sendable (CGEventType, CGEvent) -> Unmanaged<CGEvent>?

    var isPermitted: @Sendable () -> Bool
    var isCapsLockOn: @Sendable () -> Bool
    /// Nil when macOS refuses. A tap that only listens cannot hold an event back or change it.
    var makeTap: @Sendable (_ events: [CGEventType], _ isListenOnly: Bool, _ handler: @escaping Handler) -> (any EventTap)?
    /// What is posted after keys may have gone by unseen.
    var gapSignals: @Sendable () -> [(center: NotificationCenter, name: Notification.Name)]
    /// Sends a key of ours to whatever has the keyboard.
    var post: @Sendable (CGEvent) -> Void

    static let system = EventTapAccess(
        isPermitted: { MacPermissionStatus.current().isReady },
        isCapsLockOn: { CGEventSource.flagsState(.combinedSessionState).contains(.maskAlphaShift) },
        makeTap: { SystemEventTap(events: $0, isListenOnly: $1, handler: $2) },
        gapSignals: {
            [
                (NSWorkspace.shared.notificationCenter, NSWorkspace.didWakeNotification),
                (DistributedNotificationCenter.default(), Notification.Name("com.apple.screenIsUnlocked")),
            ]
        },
        post: { $0.post(tap: .cghidEventTap) }
    )
}

private final class SystemEventTap: EventTap, @unchecked Sendable {
    private let handler: EventTapAccess.Handler
    private var port: CFMachPort?
    private var source: CFRunLoopSource?

    init?(events: [CGEventType], isListenOnly: Bool, handler: @escaping EventTapAccess.Handler) {
        self.handler = handler
        let tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: isListenOnly ? .listenOnly : .defaultTap,
            eventsOfInterest: events.reduce(0) { $0 | CGEventMask(1 << $1.rawValue) },
            callback: { _, type, event, tap in
                guard let tap else { return Unmanaged.passUnretained(event) }
                return Unmanaged<SystemEventTap>.fromOpaque(tap).takeUnretainedValue().handler(type, event)
            },
            userInfo: Unmanaged.passUnretained(self).toOpaque()
        )
        guard let tap else { return nil }
        port = tap
        source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
    }

    func add(to runLoop: CFRunLoop) {
        CFRunLoopAddSource(runLoop, source, .commonModes)
    }

    func enable(_ isOn: Bool) {
        guard let port else { return }
        CGEvent.tapEnable(tap: port, enable: isOn)
    }

    func remove() {
        guard let port else { return }
        CGEvent.tapEnable(tap: port, enable: false)
        // Takes its run loop source with it.
        CFMachPortInvalidate(port)
        self.port = nil
        source = nil
    }
}

public enum EventTapError: Error, LocalizedError {
    case missingPermissions
    case failedToCreateEventTap

    public var errorDescription: String? {
        switch self {
        case .missingPermissions:
            CoreLocalization.text("Accessibility and Input Monitoring permissions are required before keyboard control can start.")
        case .failedToCreateEventTap:
            CoreLocalization.text("Failed to create keyboard event tap. Grant Accessibility and Input Monitoring permissions, then retry.")
        }
    }
}
#endif
