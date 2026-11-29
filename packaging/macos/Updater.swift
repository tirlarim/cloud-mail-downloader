import AppKit
import Sparkle

@MainActor
final class UpdateUserDriver: SPUStandardUserDriver {
    override func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        super.showUpdaterError(Self.displayError(for: error), acknowledgement: acknowledgement)
    }

    private static func displayError(for error: any Error) -> any Error {
        var cause: NSError? = error as NSError
        while let current = cause {
            let detail = current.localizedDescription
            // Sparkle 2.10 reports the HTTP status only in its innermost download error.
            if current.domain == SUSparkleErrorDomain, current.code == SUError.downloadError.rawValue,
               detail.hasPrefix("A network error occurred while downloading https://github.com/"),
               detail.hasSuffix(" (404)") {
                return NSError(domain: current.domain, code: current.code, userInfo: [
                    NSLocalizedDescriptionKey: "GitHub returned 404 for the update.",
                    NSLocalizedRecoverySuggestionErrorKey: "The author may have made the repository private or removed it. The release or update file may also be missing.",
                    NSUnderlyingErrorKey: error,
                ])
            }
            cause = current.userInfo[NSUnderlyingErrorKey] as? NSError
        }
        return error
    }
}
