// Native actions requested by the the client library.

import UIKit

extension TableController {
    /// The request's string is borrowed from Rust, so copy it before another FFI call.
    func perform(_ request: VellumRequest) {
        switch Int(request.kind) {
        case VELLUM_REQUEST_SHARE:
            guard let text = request.text else { return }
            share(URL(fileURLWithPath: String(cString: text)))
        case VELLUM_REQUEST_HAPTIC:
            let style: UIImpactFeedbackGenerator.FeedbackStyle =
                request.haptic == UInt32(VELLUM_HAPTIC_MEDIUM) ? .medium : .light
            UIImpactFeedbackGenerator(style: style).impactOccurred()
            #if DEBUG
                logHostEvent("haptic")
            #endif
        case VELLUM_REQUEST_OPEN_URL:
            guard let text = request.text, let url = URL(string: String(cString: text)) else {
                return
            }
            UIApplication.shared.open(url) { opened in
                #if DEBUG
                    logHostEvent(opened ? "open-url" : "open-url failed: \(url)")
                #endif
            }
        case VELLUM_REQUEST_BEGIN_TEXT_ENTRY:
            let text = request.text.map { String(cString: $0) } ?? ""
            textEntry.begin(
                text: text,
                rect: CGRect(
                    x: CGFloat(request.x), y: CGFloat(request.y),
                    width: CGFloat(request.width), height: CGFloat(request.height)))
            #if DEBUG
                logHostEvent("begin-text-entry")
            #endif
        case VELLUM_REQUEST_END_TEXT_ENTRY:
            textEntry.end()
        default:
            break
        }
    }

    private func share(_ file: URL) {
        guard FileManager.default.fileExists(atPath: file.path) else {
            print("vellum: cannot share missing file \(file.path)")
            return
        }
        guard let root = view.window?.rootViewController, root.presentedViewController == nil else {
            print("vellum: cannot present the share sheet")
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
            var request = VellumRequest()
            switch event {
            case "haptic":
                request.kind = UInt32(VELLUM_REQUEST_HAPTIC)
                request.haptic = UInt32(VELLUM_HAPTIC_MEDIUM)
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
                request.kind = UInt32(VELLUM_REQUEST_SHARE)
                file.path.withCString {
                    request.text = $0
                    perform(request)
                }
            case "open-url":
                request.kind = UInt32(VELLUM_REQUEST_OPEN_URL)
                "https://example.com".withCString {
                    request.text = $0
                    perform(request)
                }
            default:
                break
            }
        }
    #endif
}

#if DEBUG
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
            print("vellum: could not write host.log: \(error)")
        }
    }
#endif
