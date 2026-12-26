import AppKit
import Foundation
import KeyboardSwitcherCore

enum SelfUpdateError: Error, LocalizedError {
    case notInstalledAsApp
    case locationNotWritable(String)
    case unknownVersion(String)
    case downloadFailed(String)
    case checksumUnavailable
    case checksumMismatch(expected: String, actual: String)
    case unpackFailed
    case signatureInvalid
    case signedByAnotherTeam
    case wrongVersion(found: String)
    case replaceFailed(String)

    init(_ failure: UpdatePackageCheck.Failure) {
        self = switch failure {
        case let .checksumMismatch(expected, actual): .checksumMismatch(expected: expected, actual: actual)
        case .unpackFailed: .unpackFailed
        case .signatureInvalid: .signatureInvalid
        case .signedByAnotherTeam: .signedByAnotherTeam
        case let .wrongVersion(found): .wrongVersion(found: found)
        }
    }

    var errorDescription: String? {
        switch self {
        case .notInstalledAsApp: String(localized: "This copy is not an app bundle, so it cannot replace itself.")
        case let .locationNotWritable(path): String(localized: "CmdIME cannot write to \(path). Update with the install command instead.")
        case let .unknownVersion(version): String(localized: "\"\(version)\" is not a release version.")
        case let .downloadFailed(reason): String(localized: "The download failed: \(reason)")
        case .checksumUnavailable: String(localized: "The release has no published checksum, so the download was not installed.")
        case let .checksumMismatch(expected, actual):
            String(localized: "Checksum mismatch (expected \(String(expected.prefix(12)))…, got \(String(actual.prefix(12)))…). Nothing was installed.")
        case .unpackFailed: String(localized: "The downloaded archive could not be unpacked.")
        case .signatureInvalid: String(localized: "The downloaded app's code signature is not valid. Nothing was installed.")
        case .signedByAnotherTeam: String(localized: "The downloaded app is signed by a different developer. Nothing was installed.")
        case let .wrongVersion(found): String(localized: "The archive contains version \(found), not the one requested.")
        case let .replaceFailed(reason): String(localized: "The app could not be replaced: \(reason)")
        }
    }
}

/// Downloads a release, verifies it, and swaps it in for the running bundle. The same
/// steps as `script/install.sh`, plus a code-signature check the script cannot do: the new
/// app must be validly signed by the team that signed this one, which also keeps the
/// Accessibility and Input Monitoring approvals (they follow the signing identity).
enum SelfUpdater {
    enum Stage: String {
        case downloading = "Downloading…"
        case verifying = "Verifying…"
        case installing = "Installing…"

        var displayName: String {
            switch self {
            case .downloading: String(localized: "Downloading…")
            case .verifying: String(localized: "Verifying…")
            case .installing: String(localized: "Installing…")
            }
        }
    }

    static var canUpdateInPlace: Bool {
        let bundle = Bundle.main.bundleURL
        return bundle.pathExtension == "app"
            && FileManager.default.isWritableFile(atPath: bundle.deletingLastPathComponent().path)
    }

    /// Returns after the new bundle is in place. The caller relaunches.
    @MainActor
    static func install(version: String, onStage: (Stage) -> Void) async throws {
        let bundle = Bundle.main.bundleURL
        guard bundle.pathExtension == "app" else { throw SelfUpdateError.notInstalledAsApp }
        let parent = bundle.deletingLastPathComponent()
        guard FileManager.default.isWritableFile(atPath: parent.path) else {
            throw SelfUpdateError.locationNotWritable(parent.path)
        }
        guard let urls = UpdatePackage.assetURLs(version: version) else {
            throw SelfUpdateError.unknownVersion(version)
        }

        // On the same volume as the target, so the final swap is a rename.
        let workDirectory = try FileManager.default.url(
            for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: bundle, create: true
        )
        defer { try? FileManager.default.removeItem(at: workDirectory) }

        onStage(.downloading)
        let zipURL = workDirectory.appendingPathComponent("CmdIME.zip")
        let checksumText: String
        do {
            let (checksumData, checksumResponse) = try await URLSession.shared.data(from: urls.checksum)
            guard (checksumResponse as? HTTPURLResponse)?.statusCode == 200 else { throw SelfUpdateError.checksumUnavailable }
            checksumText = String(decoding: checksumData, as: UTF8.self)
            let (downloaded, response) = try await URLSession.shared.download(from: urls.zip)
            guard (response as? HTTPURLResponse)?.statusCode == 200 else {
                throw SelfUpdateError.downloadFailed(String(localized: "the server answered \((response as? HTTPURLResponse)?.statusCode ?? 0)"))
            }
            try FileManager.default.moveItem(at: downloaded, to: zipURL)
        } catch let error as SelfUpdateError {
            throw error
        } catch {
            throw SelfUpdateError.downloadFailed(error.localizedDescription)
        }

        onStage(.verifying)
        guard let expected = UpdatePackage.publishedChecksum(from: checksumText) else {
            throw SelfUpdateError.checksumUnavailable
        }
        let newApp: URL
        do {
            newApp = try await UpdatePackageCheck().verifiedApp(
                in: zipURL, checksum: expected,
                unpackingTo: workDirectory.appendingPathComponent("unpacked", isDirectory: true),
                version: version, replacing: bundle
            )
        } catch let failure as UpdatePackageCheck.Failure {
            throw SelfUpdateError(failure)
        }

        onStage(.installing)
        do {
            _ = try FileManager.default.replaceItemAt(bundle, withItemAt: newApp)
        } catch {
            throw SelfUpdateError.replaceFailed(error.localizedDescription)
        }
    }
}
