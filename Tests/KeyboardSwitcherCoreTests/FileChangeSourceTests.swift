#if os(macOS)
import Foundation
import Testing
@testable import KeyboardSwitcherCore

/// The settings file as people keep it: config.json can be a link into a folder of dotfiles.
@MainActor
struct FileChangeSourceTests {
    private final class Folder {
        let url: URL

        init() throws {
            url = FileManager.default.temporaryDirectory.appendingPathComponent("cmdime-\(UUID().uuidString)")
            for name in ["settings", "dotfiles", "other"] {
                try FileManager.default.createDirectory(at: url.appendingPathComponent(name), withIntermediateDirectories: true)
            }
        }

        deinit { try? FileManager.default.removeItem(at: url) }

        var config: URL { url.appendingPathComponent("settings/config.json") }
        var target: URL { url.appendingPathComponent("dotfiles/config.json") }
        var second: URL { url.appendingPathComponent("other/config.json") }

        func link(to target: URL) throws {
            try? FileManager.default.removeItem(at: config)
            try FileManager.default.createSymbolicLink(at: config, withDestinationURL: target)
        }
    }

    @MainActor
    private final class Counter {
        private(set) var count = 0
        private(set) var source: FileChangeSource?

        init(_ url: URL) {
            source = FileChangeSource(url: url) { [weak self] in self?.count += 1 }
        }

        /// Whether `change` is reported. One save can be reported more than once.
        func notices(_ change: () throws -> Void) async throws -> Bool {
            try await Task.sleep(for: .milliseconds(50))
            let before = count
            try change()
            for _ in 0..<100 where count == before {
                try await Task.sleep(for: .milliseconds(20))
            }
            return count > before
        }
    }

    private func save(_ text: String, to url: URL) throws {
        try Data(text.utf8).write(to: url, options: .atomic)
    }

    private func writeInPlace(_ text: String, to url: URL) throws {
        let handle = try FileHandle(forWritingTo: url)
        try handle.truncate(atOffset: 0)
        try handle.write(contentsOf: Data(text.utf8))
        try handle.close()
    }

    @Test("each save that replaces the file a link leads to is noticed")
    func targetReplacedTwice() async throws {
        let folder = try Folder()
        try save("one", to: folder.target)
        try folder.link(to: folder.target)
        let counter = Counter(folder.config)

        #expect(try await counter.notices { try save("two", to: folder.target) })
        #expect(try await counter.notices { try save("three", to: folder.target) })
        #expect(try await counter.notices { try writeInPlace("four", to: folder.target) })
    }

    @Test("a link pointed at another file is noticed, and so is every change of that file from then on")
    func linkPointedElsewhere() async throws {
        let folder = try Folder()
        try save("one", to: folder.target)
        try save("another", to: folder.second)
        try folder.link(to: folder.target)
        let counter = Counter(folder.config)

        #expect(try await counter.notices { try folder.link(to: folder.second) })
        #expect(try await counter.notices { try save("two", to: folder.second) })
        #expect(try await counter.notices { try save("three", to: folder.second) })
    }

    @Test("a link that leads to another link is followed to the end")
    func linkToALink() async throws {
        let folder = try Folder()
        try save("one", to: folder.second)
        try FileManager.default.createSymbolicLink(atPath: folder.target.path, withDestinationPath: "../other/config.json")
        try folder.link(to: folder.target)
        let counter = Counter(folder.config)

        #expect(try await counter.notices { try save("two", to: folder.second) })
        #expect(try await counter.notices { try save("three", to: folder.second) })
    }

    @Test("a plain file is watched as before: made, replaced, written in place, deleted")
    func plainFile() async throws {
        let folder = try Folder()
        let counter = Counter(folder.config)

        #expect(try await counter.notices { try save("one", to: folder.config) })
        #expect(try await counter.notices { try save("two", to: folder.config) })
        #expect(try await counter.notices { try writeInPlace("three", to: folder.config) })
        #expect(try await counter.notices { try FileManager.default.removeItem(at: folder.config) })
    }

    @Test("another file in the same folder is no change of this one")
    func otherFile() async throws {
        let folder = try Folder()
        try save("one", to: folder.target)
        try folder.link(to: folder.target)
        let counter = Counter(folder.config)
        try await Task.sleep(for: .milliseconds(50))

        try save("something else", to: folder.url.appendingPathComponent("dotfiles/notes.txt"))
        // The next change of the file itself is reported after the other one was looked at.
        #expect(try await counter.notices { try save("two", to: folder.target) })
        let reported = counter.count
        try save("more of it", to: folder.url.appendingPathComponent("dotfiles/notes.txt"))
        try await Task.sleep(for: .milliseconds(300))
        #expect(counter.count == reported)
    }
}
#endif
