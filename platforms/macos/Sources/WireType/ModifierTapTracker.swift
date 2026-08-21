import AppKit

struct WireTypeModifierTapTracker {
    private var trackedKeyCode: UInt16?

    mutating func reset() {
        trackedKeyCode = nil
    }

    mutating func noteKeyDown() {
        reset()
    }

    mutating func handleFlagsChanged(
        keyCode: UInt16,
        modifierFlags: NSEvent.ModifierFlags,
        shortcut: WireTypeToggleShortcut
    ) -> Bool {
        guard let target = modifierTarget(for: shortcut) else {
            reset()
            return false
        }
        guard target.keyCodes.contains(keyCode) else {
            reset()
            return false
        }

        let shortcutFlags = modifierFlags.intersection([
            .shift, .control, .option, .command, .function,
        ])
        if modifierFlags.contains(target.flag) {
            guard trackedKeyCode == nil, shortcutFlags == target.flag else {
                reset()
                return false
            }
            trackedKeyCode = keyCode
            return false
        }

        let shouldToggle = trackedKeyCode == keyCode && shortcutFlags.isEmpty
        reset()
        return shouldToggle
    }

    private func modifierTarget(
        for shortcut: WireTypeToggleShortcut
    ) -> (flag: NSEvent.ModifierFlags, keyCodes: Set<UInt16>)? {
        switch shortcut {
        case .control: return (.control, [59, 62])
        case .shift: return (.shift, [56, 60])
        case .disabled: return nil
        }
    }
}
