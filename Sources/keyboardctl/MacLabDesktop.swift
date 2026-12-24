#if os(macOS)
import AppKit
import ApplicationServices
import Foundation
import KeyboardSwitcherCore

/// The lab's hands and eyes on this Mac.
struct MacLabDesktop: LabDesktop {
    /// The draft is a page in a browser rather than a TextEdit document.
    let draftIsPage: Bool
    private let outlet = LabKeyOutlet()

    init(draftIsPage: Bool) {
        self.draftIsPage = draftIsPage
    }

    func focus() -> LabFocus? {
        // NSWorkspace refreshes through the run loop; a CLI that never pumps it reads a stale value.
        CFRunLoopRunInMode(.defaultMode, 0.02, false)
        // The system-wide focused application, not only the frontmost one: a launcher panel takes
        // the keyboard without ever becoming frontmost.
        guard let focusedApp = Self.element(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute) else {
            return nil
        }
        var processID: pid_t = 0
        guard AXUIElementGetPid(focusedApp, &processID) == .success else { return nil }
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == processID else {
            return LabFocus(processID: processID, document: nil, isTextArea: false, element: focusedApp)
        }
        guard let focused = Self.element(AXUIElementCreateApplication(processID), kAXFocusedUIElementAttribute) else {
            return nil
        }
        return LabFocus(
            processID: processID,
            document: draftIsPage ? Self.pageURL(from: focused) : Self.windowDocument(of: focused),
            isTextArea: Self.value(focused, kAXRoleAttribute) as? String == kAXTextAreaRole,
            element: focused
        )
    }

    func post(_ event: LabKeyEvent) {
        outlet.post(event)
    }

    func text(of element: AnyObject) -> String? {
        Self.value(element as! AXUIElement, kAXValueAttribute) as? String
    }

    func setText(_ text: String, of element: AnyObject) -> Bool {
        AXUIElementSetAttributeValue(element as! AXUIElement, kAXValueAttribute as CFString, text as CFString) == .success
    }

    func wait(milliseconds: Int) {
        RunLoop.current.run(until: Date(timeIntervalSinceNow: Double(milliseconds) / 1000))
    }

    private static func windowDocument(of element: AXUIElement) -> URL? {
        guard let window = Self.element(element, kAXWindowAttribute),
              let address = value(window, kAXDocumentAttribute) as? String else { return nil }
        return URL(string: address)
    }

    /// The address of the page the focus is in, so another tab of the same browser is not the draft.
    private static func pageURL(from focused: AXUIElement) -> URL? {
        var element = focused
        var chain: [AXUIElement] = []
        var roles: [String] = []
        var reachedTop = false
        while roles.count < WebAreaPath.maxSteps {
            let role = value(element, kAXRoleAttribute) as? String ?? ""
            chain.append(element)
            roles.append(role)
            if role == kAXWindowRole || role == kAXApplicationRole {
                reachedTop = true
                break
            }
            guard let parent = Self.element(element, kAXParentAttribute) else { break }
            element = parent
        }
        guard let index = WebAreaPath.outermostWebArea(rolesFromFocus: roles, reachedTop: reachedTop) else { return nil }
        return value(chain[index], "AXURL") as? URL
    }

    private static func element(_ parent: AXUIElement, _ attribute: String) -> AXUIElement? {
        guard let value = value(parent, attribute), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    private static func value(_ element: AXUIElement, _ attribute: String) -> CFTypeRef? {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success ? value : nil
    }
}
#endif
