import Foundation
import KeyboardSwitcherCore

/// Calls `onChange` on the main thread shortly after config.json is written by anyone,
/// the app itself included (`ConfigReload` tells those writes apart).
@MainActor
final class ConfigFileWatcher {
    /// Bursts of events from one save (write, rename, attribute change) collapse into one call.
    private static let settleDelay: TimeInterval = 0.3

    private let onChange: @MainActor () -> Void
    private var source: FileChangeSource?
    private var pendingChange: DispatchWorkItem?

    init(fileURL: URL, onChange: @escaping @MainActor () -> Void) {
        self.onChange = onChange
        // The folder is watched too, so it has to be there.
        try? FileManager.default.createDirectory(at: fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        source = FileChangeSource(url: fileURL) { [weak self] in self?.scheduleChange() }
    }

    func stop() {
        pendingChange?.cancel()
        source?.stop()
        source = nil
    }

    private func scheduleChange() {
        pendingChange?.cancel()
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { self?.onChange() }
        }
        pendingChange = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.settleDelay, execute: work)
    }
}
