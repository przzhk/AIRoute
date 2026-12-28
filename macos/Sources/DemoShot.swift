import SwiftUI
import ScreenCaptureKit

/// `--demo --shot <file.png>`: the app photographs its own window (no Screen Recording permission needed
/// for a process's own windows) and quits. For design work and review.
@MainActor
enum DemoShot {
    static func take(to path: String, windowTitle: String) async {
        do {
            let content = try await SCShareableContent.currentProcess
            // our own AppKit window, matched by number (SwiftUI also keeps screen-sized helper windows)
            let number = NSApp.windows.first { $0.isVisible && $0.title == windowTitle }?.windowNumber
            guard let target = content.windows.first(where: { Int($0.windowID) == number }) else {
                print("shot: no window \(windowTitle): \(NSApp.windows.map { "\($0.title) \($0.isVisible) \($0.frame.size)" })"); return
            }
            let filter = SCContentFilter(desktopIndependentWindow: target)
            let config = SCStreamConfiguration()
            config.width = Int(target.frame.width * CGFloat(filter.pointPixelScale))
            config.height = Int(target.frame.height * CGFloat(filter.pointPixelScale))
            config.showsCursor = false
            config.ignoreShadowsSingleWindow = true
            config.includeChildWindows = true
            let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
            let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
            try png?.write(to: URL(fileURLWithPath: path))
            print("shot: \(path) \(image.width)x\(image.height)")
        } catch {
            print("shot failed: \(error)")
        }
        fflush(stdout)
    }
}

/// `--demo --show=server --server=<host>,<user>,<port>[,install]`: walks the own-server sheet with a fake
/// key file, so every step can be looked at without typing a password.
@MainActor
enum DemoServer {
    static func run(_ store: Store) async {
        guard Flags.demo, let spec = Flags.value("--server")?.split(separator: ",").map(String.init), spec.count >= 3 else { return }
        let flow = store.server
        (flow.host, flow.user, flow.port, flow.keyPath) = (spec[0], spec[1], spec[2], "/demo/key")
        await flow.connect(store)
        // the demo backend treats every key file as locked
        if flow.step == .keyLocked { flow.passphrase = "demo"; await flow.connect(store) }
        if spec.count > 3, case .plan(let plan) = flow.step { await flow.install(store, plan) }
    }
}
