import Foundation

private struct FinderDownload: Decodable {
    let id: String
    let status: String
    let downloadedBytes: Int64
    let totalBytes: Int64
    let bytesPerSecond: Int64
    let savePath: String
}

private struct FinderDownloadList: Decodable {
    let downloads: [FinderDownload]
}

/// Publishes file progress for active downloads. Finder draws it on each
/// `<name>.download` workspace, as it does for Safari downloads, and its cancel
/// button pauses the download so the partial data stays resumable. While any
/// download is in progress, the Mac does not go to sleep when idle.
@MainActor
final class FinderProgress {
    private static let visible: Set<String> = ["queued", "resolving", "downloading", "retry_waiting", "verifying", "repairing"]
    private let manager: DownloadManager
    private let queue = DispatchQueue(label: "Finder progress")
    private var timer: DispatchSourceTimer?
    private var published: [String: (url: URL, progress: Progress)] = [:]
    private let sleepPrevention = SleepPrevention()

    init(manager: DownloadManager) {
        self.manager = manager
    }

    func start() {
        guard timer == nil else { return }
        let manager = self.manager
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: 1, leeway: .milliseconds(250))
        timer.setEventHandler { [weak self] in
            guard let raw = try? manager.fetch("api/downloads"),
                  let list = try? JSONDecoder().decode(FinderDownloadList.self, from: raw) else { return }
            DispatchQueue.main.async { self?.apply(list.downloads) }
        }
        timer.resume()
        self.timer = timer
    }

    func stop() {
        timer?.cancel()
        timer = nil
        for entry in published.values { entry.progress.unpublish() }
        published.removeAll()
        sleepPrevention.update(active: false)
    }

    private func apply(_ downloads: [FinderDownload]) {
        guard timer != nil else { return }
        var active = Set<String>()
        for download in downloads where Self.visible.contains(download.status) {
            let url = URL(fileURLWithPath: download.savePath + ".download", isDirectory: true)
            active.insert(download.id)
            if let entry = published[download.id], entry.url == url, !entry.progress.isCancelled {
                update(entry.progress, with: download)
                continue
            }
            published.removeValue(forKey: download.id)?.progress.unpublish()
            let progress = makeProgress(id: download.id, url: url)
            update(progress, with: download)
            progress.publish()
            published[download.id] = (url, progress)
        }
        for (id, entry) in published where !active.contains(id) {
            entry.progress.unpublish()
            published.removeValue(forKey: id)
        }
        sleepPrevention.update(active: !active.isEmpty)
    }

    private func update(_ progress: Progress, with download: FinderDownload) {
        let total = download.totalBytes
        progress.totalUnitCount = total > 0 ? total : -1
        progress.completedUnitCount = total > 0 ? min(download.downloadedBytes, total) : download.downloadedBytes
        let speed = download.bytesPerSecond
        progress.throughput = speed > 0 ? Int(speed) : nil
        progress.estimatedTimeRemaining = speed > 0 && total > download.downloadedBytes
            ? TimeInterval(total - download.downloadedBytes) / TimeInterval(speed) : nil
    }

    private func makeProgress(id: String, url: URL) -> Progress {
        let progress = Progress(parent: nil, userInfo: [
            .fileOperationKindKey: Progress.FileOperationKind.downloading,
            .fileURLKey: url,
        ])
        progress.kind = .file
        progress.isPausable = false
        progress.isCancellable = true
        let manager = self.manager
        let queue = self.queue
        progress.cancellationHandler = { [weak self] in
            queue.async { try? manager.send("api/downloads/\(id)/actions", json: ["action": "pause"]) }
            DispatchQueue.main.async { self?.forgetCancelled(id) }
        }
        return progress
    }

    private func forgetCancelled(_ id: String) {
        guard let entry = published[id], entry.progress.isCancelled else { return }
        entry.progress.unpublish()
        published.removeValue(forKey: id)
    }
}
