import AppKit

final class WireTypeApplicationDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        AppRuntime.shared.start()
        if AppRuntime.shared.startupError != nil {
            NSApplication.shared.terminate(nil)
        }
    }
}

let application = NSApplication.shared
let delegate = WireTypeApplicationDelegate()
application.delegate = delegate
application.setActivationPolicy(.accessory)

// InputMethodKit may try to connect as soon as the input source is selected.
// Register the IMKServer before entering AppKit's event loop; waiting for
// applicationDidFinishLaunching leaves a window where macOS cannot find the
// service and immediately falls back to the previous input source.
AppRuntime.shared.start()
application.run()
