import AppKit
import Carbon.HIToolbox

final class SmokeTextView: NSTextView {
    var desiredInputSourceID: String?

    override func becomeFirstResponder() -> Bool {
        let becameFirstResponder = super.becomeFirstResponder()
        if becameFirstResponder {
            DispatchQueue.main.async { [weak self] in
                self?.selectDesiredInputSource()
            }
        }
        return becameFirstResponder
    }

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        selectDesiredInputSource()
    }

    override func keyDown(with event: NSEvent) {
        selectDesiredInputSource()
        super.keyDown(with: event)
    }

    func selectDesiredInputSource() {
        guard let desiredInputSourceID,
              inputContext?.selectedKeyboardInputSource != desiredInputSourceID
        else { return }
        inputContext?.selectedKeyboardInputSource = desiredInputSourceID
        print(
            "context_input_source=\(inputContext?.selectedKeyboardInputSource ?? "missing")"
        )
    }
}

final class SmokeClientDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?
    private var textView: SmokeTextView?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 640, height: 360),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "WireType Input Smoke"
        window.center()

        let scrollView = NSScrollView(frame: window.contentView?.bounds ?? .zero)
        scrollView.autoresizingMask = [.width, .height]
        scrollView.hasVerticalScroller = true

        let textView = SmokeTextView(frame: scrollView.bounds)
        textView.autoresizingMask = [.width, .height]
        textView.font = .systemFont(ofSize: 28)
        textView.isRichText = false
        textView.string = ""
        scrollView.documentView = textView
        window.contentView = scrollView

        self.window = window
        self.textView = textView

        window.makeKeyAndOrderFront(nil)
        NSApplication.shared.activate(ignoringOtherApps: true)
        window.makeFirstResponder(textView)

        if let inputSourceID = ProcessInfo.processInfo.environment[
            "WIRETYPE_SMOKE_INPUT_SOURCE_ID"
        ] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                self.selectInputSource(inputSourceID)
            }
        }
        if ProcessInfo.processInfo.environment["WIRETYPE_SMOKE_TYPE_YH"] == "1" {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.25) {
                self.sendSmokeSequence()
            }
        }
        if let value = ProcessInfo.processInfo.environment[
            "WIRETYPE_SMOKE_EXIT_AFTER_SECONDS"
        ], let seconds = Double(value), seconds > 0 {
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
                NSApplication.shared.terminate(nil)
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    private func selectInputSource(_ inputSourceID: String) {
        let filter = [kTISPropertyInputSourceID as String: inputSourceID] as CFDictionary
        guard let unmanaged = TISCreateInputSourceList(filter, false) else {
            print("input_source_lookup=failed")
            return
        }
        let sources = unmanaged.takeRetainedValue() as NSArray
        guard let source = sources.firstObject else {
            print("input_source_lookup=missing")
            return
        }
        let inputSource = source as! TISInputSource
        let status = TISSelectInputSource(inputSource)
        print("input_source_select_status=\(status)")
        textView?.desiredInputSourceID = inputSourceID
        textView?.selectDesiredInputSource()
        let availableSources = textView?.inputContext?.keyboardInputSources ?? []
        print("context_has_input_source=\(availableSources.contains(inputSourceID))")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
            guard let current = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
                  let identifier = TISGetInputSourceProperty(
                    current,
                    kTISPropertyInputSourceID
                  )
            else {
                print("current_input_source=missing")
                return
            }
            let property = Unmanaged<CFTypeRef>.fromOpaque(identifier).takeUnretainedValue()
            guard CFGetTypeID(property) == CFStringGetTypeID() else {
                print("current_input_source=invalid")
                return
            }
            print("current_input_source=\(property as! String)")
        }
    }

    private func sendSmokeSequence() {
        guard CGPreflightPostEventAccess() else {
            print("input_event_test=skipped_missing_post_event_access")
            return
        }
        print("input_event_post_access=true")
        let keys: [UInt16] = [16, 4, 125, 49]
        send(keys: keys, index: 0)
    }

    private func send(keys: [UInt16], index: Int) {
        guard index < keys.count else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
                guard let self, let textView = self.textView else { return }
                print("text_view=\(textView.string)")
            }
            return
        }
        let keyCode = keys[index]
        let eventSource = CGEventSource(stateID: .hidSystemState)
        guard let keyDown = CGEvent(
            keyboardEventSource: eventSource,
            virtualKey: keyCode,
            keyDown: true
        ), let keyUp = CGEvent(
            keyboardEventSource: eventSource,
            virtualKey: keyCode,
            keyDown: false
        ) else {
            print("key_event_creation=failed key_code=\(keyCode)")
            return
        }
        keyDown.post(tap: .cghidEventTap)
        keyUp.post(tap: .cghidEventTap)
        print("key_code_\(keyCode)_posted=true")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
            self?.send(keys: keys, index: index + 1)
        }
    }
}

let application = NSApplication.shared
let delegate = SmokeClientDelegate()
application.delegate = delegate
application.setActivationPolicy(.regular)
application.run()
