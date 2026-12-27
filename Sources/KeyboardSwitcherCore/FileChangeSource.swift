#if os(macOS)
import Foundation

/// Reports every change of one file, by whoever makes it and however many symbolic links lead to it.
///
/// It watches the file, because an editor that writes in place leaves the folder untouched, and the
/// folders of the file and of every link on the way, because a save that replaces the file, or a link
/// that is pointed elsewhere, shows only there.
@MainActor
public final class FileChangeSource {
    private let path: String
    private let onChange: @MainActor () -> Void
    private var sources: [DispatchSourceFileSystemObject] = []
    private var seen: State?

    public init(url: URL, onChange: @escaping @MainActor () -> Void) {
        path = url.path
        self.onChange = onChange
        watch()
    }

    public func stop() {
        sources.forEach { $0.cancel() }
        sources = []
    }

    /// Which file the path leads to, and which contents it has as far as the file system can tell.
    private struct State: Equatable {
        /// The links on the way, then the file.
        var steps: [String]
        var device: dev_t = 0
        var inode: ino_t = 0
        var size: off_t = 0
        var modified = timespec()

        init(of path: String) {
            steps = [path]
            // As many links as the system itself follows.
            while steps.count <= Int(MAXSYMLINKS), let next = Self.target(of: steps[steps.count - 1]) {
                steps.append(next)
            }
            var info = stat()
            if stat(path, &info) == 0 {
                (device, inode, size, modified) = (info.st_dev, info.st_ino, info.st_size, info.st_mtimespec)
            }
        }

        private static func target(of path: String) -> String? {
            guard let target = try? FileManager.default.destinationOfSymbolicLink(atPath: path) else { return nil }
            guard !target.hasPrefix("/") else { return target }
            // From the folder the link is really in, which can itself be reached through a link.
            let folder = URL(fileURLWithPath: (path as NSString).deletingLastPathComponent).resolvingSymlinksInPath().path
            return folder + "/" + target
        }

        var folders: Set<String> {
            Set(steps.map { ($0 as NSString).deletingLastPathComponent })
        }

        static func == (one: State, other: State) -> Bool {
            one.steps == other.steps && one.device == other.device && one.inode == other.inode && one.size == other.size
                && one.modified.tv_sec == other.modified.tv_sec && one.modified.tv_nsec == other.modified.tv_nsec
        }
    }

    private func watch() {
        var state = State(of: path)
        // What changes while the sources are being opened is seen by none of them, so it is looked at
        // once more after that. Whoever writes without a pause is heard by the next source.
        for _ in 0..<3 {
            stop()
            sources = open(state)
            let now = State(of: path)
            if now == state { break }
            state = now
        }
        seen = state
    }

    private func open(_ state: State) -> [DispatchSourceFileSystemObject] {
        let folders = state.folders.map { folder in
            Self.source(for: folder, events: [.write, .delete, .rename]) { [weak self] in
                guard let self else { return }
                let before = self.seen
                self.watch()
                // Other files come and go in these folders.
                if self.seen != before { self.onChange() }
            }
        }
        // Nil while there is no file; its folder tells when there is one.
        let file = Self.source(for: path, events: [.write, .extend, .delete, .rename]) { [weak self] in
            self?.watch()
            self?.onChange()
        }
        return (folders + [file]).compactMap { $0 }
    }

    private static func source(
        for path: String, events: DispatchSource.FileSystemEvent, handler: @escaping @MainActor () -> Void
    ) -> DispatchSourceFileSystemObject? {
        let descriptor = Darwin.open(path, O_EVTONLY)
        guard descriptor >= 0 else { return nil }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: events, queue: .main)
        source.setEventHandler { MainActor.assumeIsolated { handler() } }
        source.setCancelHandler { close(descriptor) }
        source.resume()
        return source
    }
}
#endif
