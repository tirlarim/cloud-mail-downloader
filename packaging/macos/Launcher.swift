import AppKit
import Darwin
import Foundation
import Sparkle

enum LauncherError: LocalizedError {
    case failed(String)
    var errorDescription: String? {
        if case let .failed(message) = self { return message }
        return nil
    }
}

// Shared lifecycle state is protected by the lock; requests use a copied URL.
final class DownloadManager: @unchecked Sendable {
    private let lifecycle = NSLock()
    private var stopping = false
    private var childProcess: Process?
    private var serviceURL: URL?
    private var log: FileHandle?

    var process: Process? {
        lifecycle.lock()
        defer { lifecycle.unlock() }
        return childProcess
    }

    var address: URL? {
        lifecycle.lock()
        defer { lifecycle.unlock() }
        return serviceURL
    }

    private func isStopping() -> Bool {
        lifecycle.lock()
        defer { lifecycle.unlock() }
        return stopping
    }

    private func availablePort() throws -> UInt16 {
        let descriptor = socket(AF_INET, SOCK_STREAM, 0)
        guard descriptor >= 0 else { throw LauncherError.failed("Cannot prepare a local connection.") }
        defer { Darwin.close(descriptor) }
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        address.sin_port = UInt16(3040).bigEndian
        func bindAddress() -> Int32 {
            withUnsafePointer(to: &address) {
                $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                    Darwin.bind(descriptor, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
                }
            }
        }
        var result = bindAddress()
        if result != 0 {
            address.sin_port = 0
            result = bindAddress()
        }
        guard result == 0 else { throw LauncherError.failed("Cannot prepare a local connection.") }
        var size = socklen_t(MemoryLayout<sockaddr_in>.size)
        let named = withUnsafeMutablePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { getsockname(descriptor, $0, &size) }
        }
        guard named == 0 else { throw LauncherError.failed("Cannot prepare a local connection.") }
        return UInt16(bigEndian: address.sin_port)
    }

    func fetch(_ path: String) throws -> Data {
        try request(path)
    }

    func send(_ path: String, json: [String: String]) throws {
        _ = try request(path, method: "POST", body: JSONSerialization.data(withJSONObject: json))
    }

    private func request(_ path: String, method: String = "GET", body: Data? = nil) throws -> Data {
        guard let address else { throw LauncherError.failed("The download manager has not started.") }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.connectionProxyDictionary = [:]
        configuration.timeoutIntervalForRequest = 2
        let session = URLSession(configuration: configuration)
        defer { session.invalidateAndCancel() }
        var request = URLRequest(url: address.appendingPathComponent(path))
        request.httpMethod = method
        if let body {
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let semaphore = DispatchSemaphore(value: 0)
        var received: Data?
        let task = session.dataTask(with: request) { data, response, _ in
            if let response = response as? HTTPURLResponse, response.statusCode == 200 { received = data }
            semaphore.signal()
        }
        task.resume()
        guard semaphore.wait(timeout: .now() + 3) == .success, let received else {
            task.cancel()
            throw LauncherError.failed("The download manager is not responding.")
        }
        return received
    }

    func start(data: URL, logs: URL) throws {
        lifecycle.lock()
        var unlocked = false
        defer { if !unlocked { lifecycle.unlock() } }
        guard !stopping else { throw LauncherError.failed("Startup was cancelled.") }
        let files = FileManager.default
        let bundle = Bundle.main.bundleURL
        let backend = bundle.appendingPathComponent("Contents/Helpers/cloud-mail-downloader")
        let aria2 = bundle.appendingPathComponent("Contents/Helpers/aria2c")
        let web = bundle.appendingPathComponent("Contents/Resources/web")
        guard files.isExecutableFile(atPath: backend.path), files.isExecutableFile(atPath: aria2.path),
              files.fileExists(atPath: web.appendingPathComponent("index.html").path) else {
            throw LauncherError.failed("The application is incomplete. Download a fresh copy of the disk image.")
        }
        for directory in [data, logs] {
            try files.createDirectory(at: directory, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        }
        let logfile = logs.appendingPathComponent("application.log")
        if !files.fileExists(atPath: logfile.path) {
            files.createFile(atPath: logfile.path, contents: nil, attributes: [.posixPermissions: 0o600])
        }
        log = try FileHandle(forWritingTo: logfile)
        try log?.seekToEnd()
        let port = try availablePort()
        serviceURL = URL(string: "http://127.0.0.1:\(port)")!
        let child = Process()
        child.executableURL = backend
        child.currentDirectoryURL = data
        var environment = ProcessInfo.processInfo.environment
        environment["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
        environment["CLOUDMAIL_BIND"] = "127.0.0.1:\(port)"
        environment["CLOUDMAIL_DATA_DIR"] = data.path
        environment["CLOUDMAIL_WEB_DIR"] = web.path
        environment["CLOUDMAIL_ARIA2"] = aria2.path
        environment["CLOUDMAIL_PARENT_PID"] = String(getpid())
        child.environment = environment
        child.standardInput = FileHandle.nullDevice
        child.standardOutput = log
        child.standardError = log
        childProcess = child
        try child.run()
        unlocked = true
        lifecycle.unlock()
        let deadline = Date().addingTimeInterval(30)
        while Date() < deadline, child.isRunning, !isStopping() {
            if let raw = try? fetch("api/health"),
               let health = try? JSONSerialization.jsonObject(with: raw) as? [String: Any],
               health["status"] as? String == "ok" {
                return
            }
            Thread.sleep(forTimeInterval: 0.15)
        }
        stop()
        throw LauncherError.failed("Cloud Mail Downloader could not start. Check the application log for details.")
    }

    func stop() {
        lifecycle.lock()
        defer { lifecycle.unlock() }
        stopping = true
        if let process = childProcess, process.isRunning {
            process.terminate()
            let deadline = Date().addingTimeInterval(25)
            while process.isRunning, Date() < deadline { Thread.sleep(forTimeInterval: 0.1) }
            if process.isRunning { Darwin.kill(process.processIdentifier, SIGKILL) }
            process.waitUntilExit()
        }
        try? log?.close()
        log = nil
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    private let manager = DownloadManager()
    private let status = NSTextField(wrappingLabelWithString: "Starting your download manager…")
    private let openButton = NSButton(title: "Open Downloads", target: nil, action: nil)
    private var window: NSWindow?
    private var quitting = false
    private var updater: SPUUpdater?
    private var finderProgress: FinderProgress?
    private let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Cloud Mail Downloader/Web", isDirectory: true)
    private let logs = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Logs/Cloud Mail Downloader Web", isDirectory: true)

    func applicationDidFinishLaunching(_ notification: Notification) {
        let menu = NSMenu()
        let applicationItem = NSMenuItem()
        menu.addItem(applicationItem)
        let applicationMenu = NSMenu()
        applicationItem.submenu = applicationMenu
        applicationMenu.addItem(withTitle: "Open Downloads", action: #selector(openDownloads), keyEquivalent: "o").target = self
        applicationMenu.addItem(withTitle: "Check for Updates…", action: #selector(checkForUpdates), keyEquivalent: "").target = self
        applicationMenu.addItem(withTitle: "Show Logs", action: #selector(showLogs), keyEquivalent: "").target = self
        applicationMenu.addItem(.separator())
        applicationMenu.addItem(withTitle: "Quit Cloud Mail Downloader", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        NSApplication.shared.mainMenu = menu

        let bundle = Bundle.main
        if bundle.object(forInfoDictionaryKey: "SUFeedURL") != nil {
            let driver = UpdateUserDriver(hostBundle: bundle, delegate: nil)
            let updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: driver, delegate: nil)
            do {
                try updater.start()
                self.updater = updater
            } catch {
                NSLog("Could not start Sparkle: %@", error.localizedDescription)
            }
        }

        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 430, height: 170),
                              styleMask: [.titled, .closable, .miniaturizable], backing: .buffered, defer: false)
        window.title = "Cloud Mail Downloader"
        window.isReleasedWhenClosed = false
        let title = NSTextField(labelWithString: "Cloud Mail Downloader")
        title.font = .boldSystemFont(ofSize: 20)
        status.preferredMaxLayoutWidth = 375
        openButton.target = self
        openButton.action = #selector(openDownloads)
        openButton.bezelStyle = .rounded
        openButton.isEnabled = false
        let stack = NSStackView(views: [title, status, openButton])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 15
        stack.translatesAutoresizingMaskIntoConstraints = false
        window.contentView?.addSubview(stack)
        if let content = window.contentView {
            NSLayoutConstraint.activate([
                stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 25),
                stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -25),
                stack.centerYAnchor.constraint(equalTo: content.centerYAnchor),
            ])
        }
        window.center()
        window.makeKeyAndOrderFront(nil)
        self.window = window
        NSApplication.shared.activate(ignoringOtherApps: true)
        let manager = self.manager
        let data = support.appendingPathComponent("data", isDirectory: true)
        let logs = self.logs
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                try manager.start(data: data, logs: logs)
                DispatchQueue.main.async {
                    guard !self.quitting else { return }
                    self.status.stringValue = "Ready. Use your browser to add files and follow their progress. Quit this app when you want to stop downloads."
                    self.openButton.isEnabled = true
                    manager.process?.terminationHandler = { _ in
                        DispatchQueue.main.async {
                            self.finderProgress?.stop()
                            if !self.quitting { self.showFailure("The download manager stopped. Reopen the app to continue your downloads.") }
                        }
                    }
                    let finderProgress = FinderProgress(manager: manager)
                    finderProgress.start()
                    self.finderProgress = finderProgress
                    self.openDownloads()
                }
            } catch {
                DispatchQueue.main.async {
                    if !self.quitting { self.showFailure(error.localizedDescription) }
                }
            }
        }
    }

    private func showFailure(_ message: String) {
        status.stringValue = message
        openButton.isEnabled = false
        let alert = NSAlert()
        alert.messageText = "Cannot open downloads"
        alert.informativeText = message
        alert.addButton(withTitle: "Quit")
        alert.addButton(withTitle: "Show Logs")
        if alert.runModal() == .alertSecondButtonReturn { showLogs() }
        NSApplication.shared.terminate(nil)
    }

    @objc private func openDownloads() {
        if let address = manager.address, openButton.isEnabled { NSWorkspace.shared.open(address) }
    }

    @objc private func showLogs() { NSWorkspace.shared.open(logs) }

    @objc private func checkForUpdates() {
        guard !quitting, let updater, updater.canCheckForUpdates else { return }
        updater.checkForUpdates()
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        if menuItem.action == #selector(checkForUpdates) {
            return !quitting && updater?.canCheckForUpdates == true
        }
        return true
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        window?.makeKeyAndOrderFront(nil)
        openDownloads()
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !quitting else { return .terminateLater }
        quitting = true
        finderProgress?.stop()
        status.stringValue = "Stopping downloads and saving progress…"
        openButton.isEnabled = false
        let manager = self.manager
        DispatchQueue.global(qos: .userInitiated).async {
            manager.stop()
            DispatchQueue.main.async { sender.reply(toApplicationShouldTerminate: true) }
        }
        return .terminateLater
    }
}

@main
struct Launcher {
    @MainActor static func main() {
        let hold = CommandLine.arguments.contains("--smoke-test-hold")
        if CommandLine.arguments.contains("--smoke-test") || hold {
            let manager = DownloadManager()
            let base = ProcessInfo.processInfo.environment["CLOUDMAIL_SMOKE_DIRECTORY"].map { URL(fileURLWithPath: $0) }
                ?? FileManager.default.temporaryDirectory
            let root = base.appendingPathComponent("cloudmail-smoke-\(UUID().uuidString)")
            defer { try? FileManager.default.removeItem(at: root) }
            do {
                try manager.start(data: root.appendingPathComponent("data"), logs: root.appendingPathComponent("logs"))
                let html = try manager.fetch("")
                guard String(data: html, encoding: .utf8)?.contains("id=\"root\"") == true else {
                    throw LauncherError.failed("The bundled interface did not load.")
                }
                _ = try manager.fetch("api/downloads")
                let record = root.appendingPathComponent("data/aria2.pid")
                let ariaPID = Int32((try String(contentsOf: record, encoding: .utf8)).trimmingCharacters(in: .whitespacesAndNewlines))
                if hold, let process = manager.process, let address = manager.address, let ariaPID {
                    let state: [String: Any] = ["backendPID": process.processIdentifier, "ariaPID": ariaPID, "url": address.absoluteString]
                    let raw = try JSONSerialization.data(withJSONObject: state, options: [.sortedKeys])
                    print(String(decoding: raw, as: UTF8.self))
                    fflush(stdout)
                    while true { Thread.sleep(forTimeInterval: 1) }
                }
                manager.stop()
                if let ariaPID, Darwin.kill(ariaPID, 0) == 0 {
                    throw LauncherError.failed("aria2 did not stop with the application.")
                }
                let cancelled = DownloadManager()
                cancelled.stop()
                do {
                    try cancelled.start(data: root.appendingPathComponent("cancelled"), logs: root.appendingPathComponent("cancelled-logs"))
                    cancelled.stop()
                    throw LauncherError.failed("Cancelled startup unexpectedly succeeded.")
                } catch {
                    guard cancelled.process == nil else { throw error }
                }
                print("Bundled application smoke test passed: backend, interface, queue, aria2 and clean shutdown.")
                exit(0)
            } catch {
                manager.stop()
                fputs("Smoke test failed: \(error.localizedDescription)\n", stderr)
                if let log = try? String(contentsOf: root.appendingPathComponent("logs/application.log"), encoding: .utf8) {
                    fputs(String(log.suffix(8192)), stderr)
                }
                exit(1)
            }
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.regular)
        let delegate = AppDelegate()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }
}
