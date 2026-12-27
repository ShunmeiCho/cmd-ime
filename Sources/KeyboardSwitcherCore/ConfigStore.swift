import Foundation

public struct ConfigLoadResult: Equatable, Sendable {
    public let config: SwitcherConfig
    /// Non-nil when an existing on-disk config was unreadable and got moved aside for recovery.
    public let recoveredBackupURL: URL?

    public let isFirstRun: Bool
    public let migratedFromVersion: Int?

    public init(
        config: SwitcherConfig,
        recoveredBackupURL: URL?,
        isFirstRun: Bool = false,
        migratedFromVersion: Int? = nil
    ) {
        self.config = config
        self.recoveredBackupURL = recoveredBackupURL
        self.isFirstRun = isFirstRun
        self.migratedFromVersion = migratedFromVersion
    }
}

public enum ConfigStoreError: Error, LocalizedError {
    case backupFailed(URL, underlying: any Error)
    /// The file is there and cannot be used. Nothing on disk was touched.
    case unreadable(URL, reason: String)

    public var errorDescription: String? {
        switch self {
        case let .unreadable(url, reason):
            "cannot use the settings file \(url.path): \(reason)"
        case let .backupFailed(url, underlying):
            CoreLocalization.text("Could not back up previous settings to %@: %@", String(describing: url.path), String(describing: underlying.localizedDescription))
        }
    }
}

public struct ConfigStore: Sendable {
    public var url: URL

    public init(url: URL = ConfigStore.defaultURL) {
        self.url = url
    }

    public static var defaultURL: URL {
        FileManager.default
            .homeDirectoryForCurrentUser
            .appendingPathComponent(".config/cmd-ime/config.json")
    }

    public var legacyBackupURL: URL {
        url.appendingPathExtension("v1.bak")
    }

    /// The file as it is, empty when it is there and cannot be read, nil when there is none.
    private var fileData: Data? {
        FileManager.default.fileExists(atPath: url.path) ? (try? Data(contentsOf: url)) ?? Data() : nil
    }

    /// Based on the on-disk shape, not its version: old binaries can drop `slots`.
    public var needsSlotsMigration: Bool {
        guard let fileData else { return false }
        return (try? SettingsFile.text(for: .default, over: fileData))?.backup == .beforeSlots
    }

    /// The settings as they are on disk, before any migration.
    public func load() throws -> SwitcherConfig {
        try SettingsFile.read(Data(contentsOf: url))
    }

    public func loadOrDefault() throws -> SwitcherConfig {
        FileManager.default.fileExists(atPath: url.path) ? try load() : .default
    }

    /// Loads the config, but never silently destroys an existing-yet-unreadable file.
    /// - File absent: returns `.default` with no backup.
    /// - File decodes: migrates in memory only; leaves the original bytes untouched.
    /// - File present but unreadable/corrupt: moves it aside to a unique
    ///   `<name>.corrupt.<uuid>` backup,
    ///   returns `.default`, and reports the backup URL so the caller can surface it.
    ///   A file existed, so this is no first run: the setup guide stays finished.
    /// - The core fails, which says nothing about the file: throws and leaves the file. What the caller goes on with
    ///   instead is not saved over it: see `refuseOnceTheCoreFailed`.
    public func loadOrRecover() throws -> ConfigLoadResult {
        switch try SettingsFile.open(fileData) {
        case let .firstRun(config):
            return ConfigLoadResult(config: config, recoveredBackupURL: nil, isFirstRun: true)
        case let .loaded(config, migratedFrom):
            return ConfigLoadResult(config: config, recoveredBackupURL: nil, migratedFromVersion: migratedFrom)
        case let .unreadable(_, replacement):
            try refuseOnceTheCoreFailed()
            let backupURL = url.appendingPathExtension("corrupt.\(UUID().uuidString)")
            try FileManager.default.moveItem(at: url, to: backupURL)
            // Write the replacement out now. Moving the unreadable file aside and returning a
            // config only in memory leaves no config on disk at all, which is what a user saw
            // when an older build met a binding it did not understand: the file was simply gone.
            _ = try? save(replacement)
            return ConfigLoadResult(config: replacement, recoveredBackupURL: backupURL)
        }
    }

    /// Loads the config for a command run by hand, and never writes. A file that is there and cannot
    /// be used is an error for the user to fix, not a reason to replace it: the running app picks up
    /// whatever is on disk, so a replacement here would reset the app too.
    public func loadWithoutRecovering() throws -> ConfigLoadResult {
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
            return ConfigLoadResult(config: .default, recoveredBackupURL: nil, isFirstRun: true)
        } catch let error as CocoaError where error.code == .fileReadNoPermission {
            throw ConfigStoreError.unreadable(url, reason: "no permission to read it")
        } catch {
            throw ConfigStoreError.unreadable(url, reason: Self.oneLine(error.localizedDescription))
        }
        switch try SettingsFile.open(data) {
        case let .loaded(config, migratedFrom):
            return ConfigLoadResult(config: config, recoveredBackupURL: nil, migratedFromVersion: migratedFrom)
        case let .unreadable(why, _):
            throw ConfigStoreError.unreadable(url, reason: why.reason)
        case let .firstRun(config):
            return ConfigLoadResult(config: config, recoveredBackupURL: nil, isFirstRun: true)
        }
    }

    /// The command line prints the reason on the line that names the file.
    private static func oneLine(_ text: String) -> String {
        text.split(whereSeparator: \.isNewline).joined(separator: " ")
    }

    /// Copies the current on-disk bytes before a reset, preserving all earlier backups.
    /// An absent config needs no backup; a failed backup must prevent the reset.
    public func backUpBeforeReset() throws -> URL? {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: url.path) else { return nil }

        var backupURL = url.appendingPathExtension("before-reset.bak")
        do {
            if fileManager.fileExists(atPath: backupURL.path) {
                let attributes = try fileManager.attributesOfItem(atPath: backupURL.path)
                guard attributes[.type] as? FileAttributeType == .typeRegular else {
                    throw CocoaError(.fileWriteFileExists)
                }
                repeat {
                    backupURL = url.appendingPathExtension("before-reset.\(UUID().uuidString).bak")
                } while fileManager.fileExists(atPath: backupURL.path)
            }
            try fileManager.copyItem(at: url, to: backupURL)
            return backupURL
        } catch {
            throw ConfigStoreError.backupFailed(backupURL, underlying: error)
        }
    }

    /// Returns the replacement only after both backup and persistence succeed.
    public func resettingSlots(in config: SwitcherConfig, from sources: [InputSourceInfo]) throws -> SwitcherConfig {
        let replacement = config.rebuildingSlots(from: sources)
        try refuseOnceTheCoreFailed()
        _ = try backUpBeforeReset()
        try save(replacement)
        return replacement
    }

    /// Everything that writes settings asks this first. The settings in hand after a fault of the core may not be the
    /// user's, whatever they went through since, and which call failed does not matter: the file is the better one.
    func refuseOnceTheCoreFailed() throws(CoreFault) {
        if let fault = CoreFault.first { throw fault }
    }

    /// Returns the newly created migration backup, or nil when no migration was needed.
    @discardableResult
    public func save(_ config: SwitcherConfig) throws -> URL? {
        try save(config, as: nil)
    }

    /// Writes the settings with whatever the file holds that this build does not know, or a text of
    /// their own (an import's) in their place.
    @discardableResult
    func save(_ config: SwitcherConfig, as importedText: String?) throws -> URL? {
        try refuseOnceTheCoreFailed()
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let file = try SettingsFile.text(for: config, over: fileData)
        var createdBackupURL: URL?
        switch file.backup {
        case .beforeSlots:
            let fileManager = FileManager.default
            var backupURL = legacyBackupURL
            do {
                if fileManager.fileExists(atPath: backupURL.path) {
                    let attributes = try fileManager.attributesOfItem(atPath: backupURL.path)
                    guard attributes[.type] as? FileAttributeType == .typeRegular else {
                        throw CocoaError(.fileWriteFileExists)
                    }
                    repeat {
                        backupURL = legacyBackupURL.appendingPathExtension(UUID().uuidString)
                    } while fileManager.fileExists(atPath: backupURL.path)
                }
                try fileManager.copyItem(at: url, to: backupURL)
                createdBackupURL = backupURL
            } catch {
                throw ConfigStoreError.backupFailed(backupURL, underlying: error)
            }
        case .unreadable:
            // The running app now picks up hand edits, so it can meet a half-finished one
            // that does not decode. Saving over it would lose the edit; copy it aside first.
            let backupURL = url.appendingPathExtension("unreadable.\(UUID().uuidString).bak")
            do {
                try FileManager.default.copyItem(at: url, to: backupURL)
            } catch {
                throw ConfigStoreError.backupFailed(backupURL, underlying: error)
            }
        case nil:
            break
        }
        try Data((importedText ?? file.text).utf8).write(to: url, options: .atomic)
        return createdBackupURL
    }
}
