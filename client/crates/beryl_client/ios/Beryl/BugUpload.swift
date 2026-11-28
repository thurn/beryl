// Uploads the bug reports the app saves to the receiver the build names (docs/beryl-3d.md,
// "Uploading reports from an iPhone"). The Rust library writes each report and bundles it
// (beryl_bug_archive); this file only moves the bundles over HTTPS, on a serial queue of its
// own, and never changes a report folder.

import Foundation

final class BugUploader: NSObject, URLSessionTaskDelegate {
    /// The failed tries allowed in one foreground, and the first and longest wait after one.
    private static let maxTries = 6
    private static let firstDelay = 5.0
    private static let longestDelay = 300.0

    private let queue = DispatchQueue(label: "ca.thurn.beryl.bug-upload")
    private let endpoint: URL?
    /// The bugs folder, as the library last named it with BERYL_REQUEST_BUGS_SAVED.
    private var folder: URL?
    /// Bumped whenever the loop stops, so that a reply or a wait of an older loop is ignored.
    private var generation = 0
    private var running = false
    /// The tries that failed since the app last came to the foreground.
    private var failures = 0
    private var task: URLSessionUploadTask?
    private lazy var session = URLSession(
        configuration: .default, delegate: self, delegateQueue: nil)

    private let receipts: URL
    private let archives: URL

    override init() {
        endpoint = BugUploader.configuredEndpoint()
        let files = FileManager.default
        receipts = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("bug-uploads/receipts", isDirectory: true)
        archives = files.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("bug-uploads", isDirectory: true)
        super.init()
    }

    /// The endpoint from the Info.plist key BerylBugEndpoint (or, in a debug build, the launch
    /// environment's BERYL_BUG_ENDPOINT), or nil, which turns uploading off. Only an https URL
    /// is accepted, and in a debug build also http to 127.0.0.1 with a port.
    private static func configuredEndpoint() -> URL? {
        var text = Bundle.main.object(forInfoDictionaryKey: "BerylBugEndpoint") as? String ?? ""
        #if DEBUG
            if let set = ProcessInfo.processInfo.environment["BERYL_BUG_ENDPOINT"], !set.isEmpty {
                text = set
            }
        #endif
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        guard let url = URL(string: trimmed), let scheme = url.scheme?.lowercased(),
            url.host != nil
        else {
            print("beryl: the bug endpoint is not a URL: \(trimmed)")
            return nil
        }
        if scheme == "https" { return url }
        #if DEBUG
            if scheme == "http", url.host == "127.0.0.1", url.port != nil { return url }
        #endif
        print("beryl: the bug endpoint must be https: \(trimmed)")
        return nil
    }

    /// The library saved a report into `folder`, or named it at the start: upload what is due.
    func wake(folder path: String) {
        queue.async {
            self.folder = URL(fileURLWithPath: path, isDirectory: true)
            self.start()
        }
    }

    /// The app came to the foreground: start again from the first try.
    func foreground() {
        queue.async {
            self.failures = 0
            self.start()
        }
    }

    /// The app went to the background: stop, and leave what is left for the next foreground.
    func background() {
        queue.async { self.stop() }
    }

    #if DEBUG
        /// The bugs folder the library named, for the smoke test's report.
        var bugsFolder: URL? { queue.sync { folder } }
    #endif

    private func start() {
        guard endpoint != nil, folder != nil, !running else { return }
        running = true
        next(generation)
    }

    private func stop() {
        generation += 1
        running = false
        task?.cancel()
        task = nil
    }

    /// Report folders as `beryl_session::bugs::archive::active` finds them: named by a report
    /// ID and holding report.md. That leaves out `done/` and hidden staging folders.
    private func pending() -> [URL] {
        guard let folder,
            let names = try? FileManager.default.contentsOfDirectory(atPath: folder.path)
        else { return [] }
        let id = try! NSRegularExpression(pattern: "^[0-9]{8}-[0-9]{6}-[a-z0-9-]{1,80}$")
        return names.sorted().filter { name in
            id.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil
                && FileManager.default.fileExists(
                    atPath: folder.appendingPathComponent(name).appendingPathComponent(
                        "report.md"
                    ).path)
                && !FileManager.default.fileExists(atPath: receipt(name).path)
        }.map { folder.appendingPathComponent($0, isDirectory: true) }
    }

    private func receipt(_ id: String) -> URL {
        receipts.appendingPathComponent("\(id).json")
    }

    private func next(_ loop: Int) {
        guard loop == generation, running else { return }
        guard let report = pending().first, let endpoint else {
            running = false
            #if DEBUG
                logHostEvent("bug-upload idle")
            #endif
            return
        }
        let id = report.lastPathComponent
        let archive = archives.appendingPathComponent("\(id).zip")
        try? FileManager.default.createDirectory(at: archives, withIntermediateDirectories: true)
        guard beryl_bug_archive(report.path, archive.path) else {
            retry(loop, id, "could not bundle the report")
            return
        }
        var request = URLRequest(url: endpoint, timeoutInterval: 60)
        request.httpMethod = "POST"
        request.setValue("application/zip", forHTTPHeaderField: "Content-Type")
        let task = session.uploadTask(with: request, fromFile: archive) {
            [weak self] _, response, error in
            try? FileManager.default.removeItem(at: archive)
            let status = (response as? HTTPURLResponse)?.statusCode
            self?.queue.async { self?.finished(loop, id, status, error) }
        }
        self.task = task
        task.resume()
    }

    private func finished(_ loop: Int, _ id: String, _ status: Int?, _ error: Error?) {
        guard loop == generation else { return }
        task = nil
        switch status {
        case 202:
            settle(loop, id, "uploaded", 202)
        // A redirect is refused (see below) and ends the task with its response. Like any
        // other 4xx, it is final: the report is not sent again.
        case .some(300..<500):
            print("beryl: the bug receiver rejected \(id) with \(status!)")
            settle(loop, id, "rejected", status!)
        default:
            retry(loop, id, error.map { "\($0.localizedDescription)" } ?? "status \(status ?? 0)")
        }
    }

    /// A try that may succeed later: wait, longer each time, unless the foreground's tries are
    /// spent.
    private func retry(_ loop: Int, _ id: String, _ reason: String) {
        failures += 1
        print("beryl: bug upload of \(id) failed (\(failures)): \(reason)")
        #if DEBUG
            logHostEvent("bug-upload failed: \(id)")
        #endif
        guard failures < BugUploader.maxTries else {
            running = false
            return
        }
        let delay = min(
            BugUploader.firstDelay * pow(2, Double(failures - 1)), BugUploader.longestDelay)
        queue.asyncAfter(deadline: .now() + delay) { [weak self] in self?.next(loop) }
    }

    /// Records the final answer for `id` and goes on to the next report. Without its receipt
    /// the report would be sent again at once, so a receipt that cannot be written counts as a
    /// failed try.
    private func settle(_ loop: Int, _ id: String, _ outcome: String, _ status: Int) {
        if record(id, outcome, status) {
            next(loop)
        } else {
            retry(loop, id, "could not write the receipt")
        }
    }

    private func record(_ id: String, _ outcome: String, _ status: Int) -> Bool {
        let receipt: [String: Any] = [
            "status": outcome, "code": status,
            "time": ISO8601DateFormatter().string(from: Date()),
        ]
        do {
            try FileManager.default.createDirectory(
                at: receipts, withIntermediateDirectories: true)
            let data = try JSONSerialization.data(withJSONObject: receipt)
            try data.write(to: self.receipt(id), options: .atomic)
        } catch {
            print("beryl: could not write the upload receipt of \(id): \(error)")
            return false
        }
        #if DEBUG
            logHostEvent("bug-upload \(outcome): \(id)")
        #endif
        return true
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
        completionHandler: @escaping (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}
