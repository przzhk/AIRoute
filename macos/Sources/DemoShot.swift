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
