import AppKit
import Foundation

@main
struct ModifierTapStateTest {
    static func main() throws {
        var tracker = WireTypeModifierTapTracker()

        expect(
            !tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: .control,
                shortcut: .control
            ),
            "Control press must not toggle"
        )
        expect(
            tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: [],
                shortcut: .control
            ),
            "Control release after a clean tap must toggle"
        )

        _ = tracker.handleFlagsChanged(
            keyCode: 62,
            modifierFlags: .control,
            shortcut: .control
        )
        expect(
            tracker.handleFlagsChanged(
                keyCode: 62,
                modifierFlags: [],
                shortcut: .control
            ),
            "Right Control must also toggle"
        )

        _ = tracker.handleFlagsChanged(
            keyCode: 59,
            modifierFlags: .control,
            shortcut: .control
        )
        tracker.noteKeyDown()
        expect(
            !tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: [],
                shortcut: .control
            ),
            "Control plus another key must not toggle"
        )

        _ = tracker.handleFlagsChanged(
            keyCode: 59,
            modifierFlags: .control,
            shortcut: .control
        )
        _ = tracker.handleFlagsChanged(
            keyCode: 56,
            modifierFlags: [.control, .shift],
            shortcut: .control
        )
        expect(
            !tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: [],
                shortcut: .control
            ),
            "A second modifier must cancel the Control tap"
        )

        expect(
            !tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: [.control, .function],
                shortcut: .control
            ),
            "Control pressed while Function is held must not start a tap"
        )
        expect(
            !tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: .function,
                shortcut: .control
            ),
            "Control plus Function must not toggle on release"
        )

        _ = tracker.handleFlagsChanged(
            keyCode: 56,
            modifierFlags: .shift,
            shortcut: .shift
        )
        expect(
            tracker.handleFlagsChanged(
                keyCode: 56,
                modifierFlags: [],
                shortcut: .shift
            ),
            "Shift tap must toggle when configured"
        )

        _ = tracker.handleFlagsChanged(
            keyCode: 60,
            modifierFlags: .shift,
            shortcut: .shift
        )
        tracker.noteKeyDown()
        expect(
            !tracker.handleFlagsChanged(
                keyCode: 60,
                modifierFlags: [],
                shortcut: .shift
            ),
            "Shift plus a letter must not toggle"
        )

        expect(
            !tracker.handleFlagsChanged(
                keyCode: 59,
                modifierFlags: .control,
                shortcut: .disabled
            ),
            "Disabled shortcut must ignore modifier taps"
        )

        let migrated = try JSONDecoder().decode(
            WireTypeToggleShortcut.self,
            from: Data("\"control-backquote\"".utf8)
        )
        expect(migrated == .control, "Legacy shortcut must migrate to Control tap")
        expect(
            WireTypeProductSettings.defaults.toggleShortcut == .control,
            "Control tap must be the default"
        )

        print("modifier tap state tests passed")
    }

    private static func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
        guard condition() else {
            fputs("modifier tap state test failed: \(message)\n", stderr)
            exit(1)
        }
    }
}
