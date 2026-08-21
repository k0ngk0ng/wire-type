import AppKit
import Carbon.HIToolbox
import InputMethodKit

@objc(WireTypeInputController)
final class WireTypeInputController: IMKInputController {
    private var bridge: WireTypeSessionBridge?
    private var latestUpdate: WireTypeUpdate?
    private var modifierTapTracker = WireTypeModifierTapTracker()

    override init!(server: IMKServer!, delegate: Any!, client inputClient: Any!) {
        NSLog("WireType input controller initializing")
        AppRuntime.shared.start()
        do {
            bridge = try AppRuntime.shared.makeSession()
        } catch {
            NSLog("WireType session creation failed: %@", String(describing: error))
        }
        super.init(server: server, delegate: delegate, client: inputClient)
        NSLog("WireType input controller ready")
    }

    required init?(coder: NSCoder) {
        super.init()
    }

    override func recognizedEvents(_ sender: Any!) -> Int {
        Int(NSEvent.EventTypeMask.keyDown.union(.flagsChanged).rawValue)
    }

    override func activateServer(_ sender: Any!) {
        NSLog("WireType input controller activated")
        modifierTapTracker.reset()
        do {
            bridge = try AppRuntime.shared.makeSession()
        } catch {
            bridge = nil
            NSLog("WireType settings reload failed: %@", String(describing: error))
        }
        _ = apply(event: ["type": "focus-in"], client: sender)
    }

    override func deactivateServer(_ sender: Any!) {
        NSLog("WireType input controller deactivated")
        modifierTapTracker.reset()
        _ = apply(event: ["type": "focus-out"], client: sender)
        AppRuntime.shared.candidates?.hide()
    }

    @objc(handleEvent:client:)
    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event else { return false }
        if event.type == .flagsChanged {
            return handleModifierFlagsChanged(event, client: sender)
        }
        guard event.type == .keyDown else { return false }
        modifierTapTracker.noteKeyDown()
        NSLog("WireType received key event")
        // Engine loads on a background queue; without this guard, keys pressed
        // during boot fall through to the client and appear as raw letters.
        if AppRuntime.shared.engine == nil {
            return AppRuntime.shared.startupError == nil
        }
        if latestUpdate?.compositionVisible != true {
            refreshSurroundingText(from: sender)
        }
        guard let engineEvent = engineEvent(from: event) else { return false }
        return apply(event: engineEvent, client: sender)
    }

    override func composedString(_ sender: Any!) -> Any! {
        latestUpdate?.preedit.text ?? ""
    }

    override func originalString(_ sender: Any!) -> NSAttributedString! {
        NSAttributedString(string: latestUpdate?.preedit.text ?? "")
    }

    override func selectionRange() -> NSRange {
        let caret = latestUpdate?.preedit.caret ?? 0
        return NSRange(location: caret, length: 0)
    }

    override func candidates(_ sender: Any!) -> [Any]! {
        latestUpdate?.candidates.map {
            NSAttributedString(string: displayText(for: $0))
        } ?? []
    }

    override func candidateSelected(_ candidateString: NSAttributedString!) {
        guard let text = candidateString?.string,
              let candidate = latestUpdate?.candidates.first(where: { displayText(for: $0) == text })
        else { return }
        _ = apply(
            event: ["type": "select-candidate", "index": candidate.absoluteIndex],
            client: client()
        )
    }

    override func commitComposition(_ sender: Any!) {
        _ = apply(event: ["type": "commit"], client: sender)
    }

    override func hidePalettes() {
        AppRuntime.shared.candidates?.hide()
    }

    override func menu() -> NSMenu! {
        let menu = NSMenu(title: "WireType")
        let settingsItem = NSMenuItem(
            title: "WireType 设置…",
            action: #selector(AppRuntime.showSettings(_:)),
            keyEquivalent: ","
        )
        settingsItem.target = AppRuntime.shared
        menu.addItem(settingsItem)
        let tutorialItem = NSMenuItem(
            title: "使用教程…",
            action: #selector(AppRuntime.showTutorial(_:)),
            keyEquivalent: ""
        )
        tutorialItem.target = AppRuntime.shared
        menu.addItem(tutorialItem)
        menu.addItem(.separator())
        let shortcutTitle: String
        switch AppRuntime.shared.settings.toggleShortcut {
        case .control: shortcutTitle = "内部中英文切换：轻按 Control"
        case .shift: shortcutTitle = "内部中英文切换：轻按 Shift"
        case .disabled: shortcutTitle = "内部中英文切换快捷键：已关闭"
        }
        let item = NSMenuItem(
            title: shortcutTitle,
            action: nil,
            keyEquivalent: ""
        )
        item.isEnabled = false
        menu.addItem(item)
        return menu
    }

    private func handleModifierFlagsChanged(_ event: NSEvent, client sender: Any?) -> Bool {
        let shouldToggle = modifierTapTracker.handleFlagsChanged(
            keyCode: event.keyCode,
            modifierFlags: event.modifierFlags,
            shortcut: AppRuntime.shared.settings.toggleShortcut
        )
        guard shouldToggle else { return false }
        return apply(event: ["type": "toggle-input-mode"], client: sender)
    }

    private func apply(event: [String: Any], client sender: Any?) -> Bool {
        guard let bridge = sessionBridge() else { return false }
        do {
            let update = try bridge.handle(event)
            latestUpdate = update
            updateClient(sender, with: update)
            updateCandidates(with: update)
            NSLog(
                "WireType update handled=%@ preeditLength=%d candidates=%d commit=%@",
                update.handled ? "true" : "false",
                update.preedit.text.utf8.count,
                update.candidates.count,
                update.commitText == nil ? "false" : "true"
            )
            return update.handled
        } catch {
            NSLog("WireType event failed: %@", String(describing: error))
            return false
        }
    }

    private func refreshSurroundingText(from sender: Any?) {
        guard let bridge = sessionBridge(),
              let client = sender as? NSTextInputClient
        else { return }
        let selection = client.selectedRange()
        guard selection.location != NSNotFound else { return }
        let start = selection.location > 64 ? selection.location - 64 : 0
        let proposedRange = NSRange(location: start, length: selection.location - start)
        var actualRange = NSRange(location: NSNotFound, length: 0)
        guard let text = client.attributedSubstring(
            forProposedRange: proposedRange,
            actualRange: &actualRange
        )?.string else { return }
        do {
            latestUpdate = try bridge.handle([
                "type": "set-surrounding-text",
                "text": text,
            ])
        } catch {
            NSLog("WireType surrounding text refresh failed: %@", String(describing: error))
        }
    }

    private func sessionBridge() -> WireTypeSessionBridge? {
        if let bridge {
            return bridge
        }
        do {
            let created = try AppRuntime.shared.makeSession()
            bridge = created
            return created
        } catch {
            NSLog("WireType session is not ready: %@", String(describing: error))
            return nil
        }
    }

    private func updateClient(_ sender: Any?, with update: WireTypeUpdate) {
        guard let client = sender as? IMKTextInput else { return }
        let replacementRange = NSRange(location: NSNotFound, length: NSNotFound)
        if let commitText = update.commitText {
            client.insertText(commitText, replacementRange: replacementRange)
        }
        if update.compositionVisible {
            client.setMarkedText(
                update.preedit.text,
                selectionRange: NSRange(location: update.preedit.caret, length: 0),
                replacementRange: replacementRange
            )
        } else {
            client.setMarkedText(
                "",
                selectionRange: NSRange(location: 0, length: 0),
                replacementRange: replacementRange
            )
        }
    }

    private func updateCandidates(with update: WireTypeUpdate) {
        guard let candidates = AppRuntime.shared.candidates else { return }
        candidates.update()
        if update.candidateWindowVisible {
            candidates.show(kIMKLocateCandidatesBelowHint)
        } else {
            candidates.hide()
        }
    }

    private func displayText(for candidate: WireTypeCandidate) -> String {
        if AppRuntime.shared.settings.showCodeHints, !candidate.code.isEmpty {
            return "\(candidate.text)    \(candidate.code)"
        }
        return candidate.text
    }

    private func engineEvent(from event: NSEvent) -> [String: Any]? {
        let key: Any
        let noShortcutModifiers = !event.modifierFlags.contains(.shift)
            && !event.modifierFlags.contains(.control)
            && !event.modifierFlags.contains(.option)
            && !event.modifierFlags.contains(.command)
        let pageKeys = AppRuntime.shared.settings.pageKeys
        switch event.keyCode {
        case 51: key = "backspace"
        case 117: key = "delete"
        case 123: key = "left"
        case 124: key = "right"
        case 125: key = "down"
        case 126: key = "up"
        case 116 where pageKeys == .pageUpPageDown: key = "page-up"
        case 121 where pageKeys == .pageUpPageDown: key = "page-down"
        case 27 where noShortcutModifiers && pageKeys == .minusEquals: key = "page-up"
        case 24 where noShortcutModifiers && pageKeys == .minusEquals: key = "page-down"
        case 33 where noShortcutModifiers && pageKeys == .brackets: key = "page-up"
        case 30 where noShortcutModifiers && pageKeys == .brackets: key = "page-down"
        case 53: key = "escape"
        case 49: key = "space"
        case 36, 76: key = "enter"
        case 115: key = "home"
        case 119: key = "end"
        default:
            guard let character = event.charactersIgnoringModifiers?.first else { return nil }
            if character == "'",
               noShortcutModifiers,
               AppRuntime.shared.settings.boundaryKeyEnabled,
               latestUpdate?.compositionVisible == true
            {
                key = "boundary"
            } else {
                key = ["character": String(character)]
            }
        }
        let modifiers: [String: Bool] = [
            "shift": event.modifierFlags.contains(.shift),
            "control": event.modifierFlags.contains(.control),
            "alt": event.modifierFlags.contains(.option),
            "command": event.modifierFlags.contains(.command),
            "caps_lock": event.modifierFlags.contains(.capsLock),
        ]
        return [
            "type": "key",
            "event": ["key": key, "modifiers": modifiers],
        ]
    }
}
