#if os(macOS)
import CoreGraphics
import Foundation

/// Sends the lab's keyboard events to the system. `LabTypist` is its only caller.
public final class LabKeyOutlet {
    private let source = CGEventSource(stateID: .hidSystemState)

    public init() {}

    public func post(_ event: LabKeyEvent) {
        let isKana = event.kind == .kana
        guard let keyEvent = CGEvent(
            keyboardEventSource: isKana ? nil : source,
            virtualKey: CGKeyCode(event.keyCode),
            keyDown: event.isDown
        ) else { return }
        if event.kind == .modifier { keyEvent.type = .flagsChanged }
        keyEvent.flags = CGEventFlags(rawValue: event.flags)
        if isKana {
            keyEvent.setIntegerValueField(.eventSourceUserData, value: EventTapMonitor.syntheticEventMarker)
        }
        keyEvent.post(tap: .cghidEventTap)
    }
}
#endif
