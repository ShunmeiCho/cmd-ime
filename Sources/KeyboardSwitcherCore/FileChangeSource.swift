#if os(macOS)
import Foundation

/// Reports every change of one file, by whoever makes it.
///
/// It watches the folder, because a save that replaces the file atomically gives it a new inode, and
/// the file, because an editor that writes in place leaves the folder untouched.
@MainActor
public final class FileChangeSource {
    private let url: URL
    private let onChange: @MainActor () -> Void
    private var directorySource: DispatchSourceFileSystemObject?
    private var fileSource: DispatchSourceFileSystemObject?

    public init(url: URL, onChange: @escaping @MainActor () -> Void) {
        self.url = url
        self.onChange = onChange
        directorySource = Self.source(for: url.deletingLastPathComponent(), events: .write) { [weak self] in
            self?.watchFile()
            self?.onChange()
        }
        watchFile()
    }

    public func stop() {
        directorySource?.cancel()
        fileSource?.cancel()
        directorySource = nil
        fileSource = nil
    }

    /// Re-armed on every folder event: after an atomic save the old descriptor points
    /// at a file that is no longer the one at this path.
    private func watchFile() {
        fileSource?.cancel()
        fileSource = Self.source(for: url, events: [.write, .extend, .delete, .rename]) { [weak self] in
            self?.onChange()
        }
    }

    /// Nil when the path cannot be opened (no file yet); the folder source covers its creation.
    private static func source(
        for url: URL, events: DispatchSource.FileSystemEvent, handler: @escaping @MainActor () -> Void
    ) -> DispatchSourceFileSystemObject? {
        let descriptor = open(url.path, O_EVTONLY)
        guard descriptor >= 0 else { return nil }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: events, queue: .main)
        source.setEventHandler { MainActor.assumeIsolated { handler() } }
        source.setCancelHandler { close(descriptor) }
        source.resume()
        return source
    }
}
#endif
