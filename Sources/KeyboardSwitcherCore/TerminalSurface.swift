import Foundation

/// What CmdIME says to a local Herdr server, and how it tells that Herdr is what a terminal window
/// shows. Pure: the socket and the window title are read by the caller.
public enum HerdrSurface {
    /// The focus events a pane, tab or workspace switch pushes.
    private static let focusEventTypes = ["pane.focused", "tab.focused", "workspace.focused"]

    public static var paneListRequest: Data {
        request(method: "pane.list", params: [:])
    }

    public static func processInfoRequest(paneID: String) -> Data {
        request(method: "pane.process_info", params: ["pane_id": paneID])
    }

    public static var focusSubscriptionRequest: Data {
        request(method: "events.subscribe", params: ["subscriptions": focusEventTypes.map { ["type": $0] }])
    }

    /// One request line, newline included.
    private static func request(method: String, params: [String: Any]) -> Data {
        let body: [String: Any] = ["id": "cmd-ime", "method": method, "params": params]
        // The values above are strings, arrays and dictionaries of strings: always serializable.
        var line = (try? JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])) ?? Data()
        line.append(UInt8(ascii: "\n"))
        return line
    }
}
