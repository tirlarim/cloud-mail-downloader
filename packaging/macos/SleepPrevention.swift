import Foundation

/// Keeps the Mac from idle sleep while downloads are in progress, as Safari does.
/// The display can still sleep, and closing the lid still puts the Mac to sleep.
@MainActor
final class SleepPrevention {
    private var activity: NSObjectProtocol?

    func update(active: Bool) {
        if active, activity == nil {
            activity = ProcessInfo.processInfo.beginActivity(
                options: [.userInitiated, .idleSystemSleepDisabled],
                reason: "Downloading files"
            )
        } else if !active, let activity {
            ProcessInfo.processInfo.endActivity(activity)
            self.activity = nil
        }
    }
}
