// Native actions requested by the the client library.

import UIKit

extension TableController {
    /// The request's string is borrowed from Rust, so copy it before another FFI call.
    func perform(_ request: BerylRequest) {
        switch Int(request.kind) {
        case BERYL_REQUEST_SHARE:
            guard let text = request.text else { return }
            share(URL(fileURLWithPath: String(cString: text)))
        case BERYL_REQUEST_HAPTIC:
            let style: UIImpactFeedbackGenerator.FeedbackStyle =
                request.haptic == UInt32(BERYL_HAPTIC_MEDIUM) ? .medium : .light
            UIImpactFeedbackGenerator(style: style).impactOccurred()
            #if DEBUG
                logHostEvent("haptic")
            #endif
        case BERYL_REQUEST_OPEN_URL:
            guard let text = request.text, let url = URL(string: String(cString: text)) else {
                return
            }
            UIApplication.shared.open(url) { opened in
                #if DEBUG
                    logHostEvent(opened ? "open-url" : "open-url failed: \(url)")
                #endif
            }
        case BERYL_REQUEST_BEGIN_TEXT_ENTRY:
            let text = request.text.map { String(cString: $0) } ?? ""
            textEntry.begin(
                text: text,
                rect: CGRect(
                    x: CGFloat(request.x), y: CGFloat(request.y),
                    width: CGFloat(request.width), height: CGFloat(request.height)))
            #if DEBUG
                logHostEvent("begin-text-entry")
            #endif
        case BERYL_REQUEST_END_TEXT_ENTRY:
            textEntry.end()
        case BERYL_REQUEST_BUGS_SAVED:
            guard let text = request.text else { return }
            bugUploader.wake(folder: String(cString: text))
        default:
            break
        }
    }

    private func share(_ file: URL) {
        guard FileManager.default.fileExists(atPath: file.path) else {
            print("beryl: cannot share missing file \(file.path)")
            return
        }
        guard let root = view.window?.rootViewController, root.presentedViewController == nil else {
            print("beryl: cannot present the share sheet")
            return
        }
        let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = root.view
        root.present(sheet, animated: true) {
            #if DEBUG
                logHostEvent("share")
            #endif
        }
    }

    #if DEBUG
        func simulateRequest(_ event: String) {
            var request = BerylRequest()
            switch event {
            case "haptic":
                request.kind = UInt32(BERYL_REQUEST_HAPTIC)
                request.haptic = UInt32(BERYL_HAPTIC_MEDIUM)
                perform(request)
            case "share":
                let logs = try? FileManager.default.contentsOfDirectory(
                    at: documentsDirectory, includingPropertiesForKeys: nil)
                guard let file = logs?.filter({ $0.pathExtension == "jsonl" })
                    .max(by: { $0.lastPathComponent < $1.lastPathComponent })
                else {
                    logHostEvent("share failed: no frame log")
                    return
                }
                request.kind = UInt32(BERYL_REQUEST_SHARE)
                file.path.withCString {
                    request.text = $0
                    perform(request)
                }
            case "open-url":
                request.kind = UInt32(BERYL_REQUEST_OPEN_URL)
                "https://example.com".withCString {
                    request.text = $0
                    perform(request)
                }
            case "save-bug":
                guard let folder = bugUploader.bugsFolder, saveSmokeReport(in: folder) else {
                    logHostEvent("save-bug failed: no bugs folder")
                    return
                }
                request.kind = UInt32(BERYL_REQUEST_BUGS_SAVED)
                folder.path.withCString {
                    request.text = $0
                    perform(request)
                }
                logHostEvent("save-bug")
            default:
                break
            }
        }
    #endif
}

#if DEBUG
    /// Writes a report as the library does, into a hidden folder renamed into place, with the
    /// files a phone's report holds, for `just client ios-smoke --upload`. Returns whether it
    /// was written.
    private func saveSmokeReport(in folder: URL) -> Bool {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.timeZone = TimeZone(identifier: "UTC")
        format.dateFormat = "yyyyMMdd-HHmmss"
        let id = "\(format.string(from: Date()))-smoke-upload"
        let staging = folder.appendingPathComponent(".tmp-\(id)", isDirectory: true)
        let report = """
            ---
            id: \(id)
            title: "Smoke upload"
            kind: bug
            status: open
            ticket:
            created: \(ISO8601DateFormatter().string(from: Date()))
            client_run: 0123456789abcdef0123456789abcdef
            ---

            # Smoke upload

            Saved by the iOS smoke test.

            """
        let files: [String: Data] = [
            "report.md": Data(report.utf8),
            "screenshot.png": Data("png".utf8),
            "tree.txt": Data("tree".utf8),
            "frames.jsonl": Data("{\"input\": {\"at_ms\": 1.0}}\n".utf8),
        ]
        do {
            try FileManager.default.createDirectory(
                at: staging, withIntermediateDirectories: true)
            for (name, data) in files {
                try data.write(to: staging.appendingPathComponent(name))
            }
            try FileManager.default.moveItem(
                at: staging, to: folder.appendingPathComponent(id, isDirectory: true))
            return true
        } catch {
            print("beryl: could not save the smoke report: \(error)")
            return false
        }
    }

    private var documentsDirectory: URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    }

    func logHostEvent(_ event: String) {
        let file = documentsDirectory.appendingPathComponent("host.log")
        let line = Data((event + "\n").utf8)
        do {
            if FileManager.default.fileExists(atPath: file.path) {
                let handle = try FileHandle(forWritingTo: file)
                defer { try? handle.close() }
                try handle.seekToEnd()
                try handle.write(contentsOf: line)
            } else {
                try line.write(to: file)
            }
        } catch {
            print("beryl: could not write host.log: \(error)")
        }
    }
#endif
