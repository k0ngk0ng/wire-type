import Foundation
import InputMethodKit

final class AppRuntime: NSObject {
    static let shared = AppRuntime()

    private(set) var server: IMKServer?
    private(set) var candidates: IMKCandidates?
    private(set) var engine: WireTypeEngineBridge?
    private(set) var settings = WireTypeProductSettings.defaults
    private(set) var settingsURL: URL?
    private(set) var userDataURL: URL?
    private(set) var dictionaryStoreURL: URL?
    private(set) var bundledDictionaryURL: URL?
    private(set) var startupError: Error?
    private lazy var settingsWindowController = WireTypeSettingsWindowController(runtime: self)
    private var tutorialPresentedThisLaunch = false
    private var engineInitializationStarted = false

    private override init() {
        super.init()
    }

    func start() {
        guard startupError == nil else { return }
        startServerIfNeeded()
        startEngineIfNeeded()
    }

    private func startServerIfNeeded() {
        guard server == nil, startupError == nil else { return }
        NSLog("WireType IMK server starting")
        do {
            guard let connectionName = Bundle.main.object(
                forInfoDictionaryKey: "InputMethodConnectionName"
            ) as? String,
                let bundleIdentifier = Bundle.main.bundleIdentifier
            else {
                throw WireTypeBridgeError.message("Input method bundle metadata is incomplete")
            }
            let server = IMKServer(name: connectionName, bundleIdentifier: bundleIdentifier)
            self.server = server
            candidates = IMKCandidates(
                server: server,
                panelType: kIMKSingleColumnScrollingCandidatePanel
            )
            candidates?.setDismissesAutomatically(false)
            candidates?.setAttributes([
                IMKCandidatesSendServerKeyEventFirst: true,
                NSAttributedString.Key.font: NSFont.systemFont(ofSize: 16),
            ])
            updateCandidateConfiguration()
            NSLog("WireType IMK server ready")
        } catch {
            startupError = error
            NSLog("WireType IMK server failed to start: %@", String(describing: error))
        }
    }

    private func startEngineIfNeeded() {
        guard server != nil,
              engine == nil,
              !engineInitializationStarted,
              startupError == nil
        else { return }
        guard let dictionaryURL = Bundle.main.url(
            forResource: "wiretype-v1",
            withExtension: "wtd"
        ) else {
            startupError = WireTypeBridgeError.message("Bundled runtime dictionary is missing")
            return
        }
        engineInitializationStarted = true
        NSLog("WireType engine starting")
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                let applicationSupport = try FileManager.default.url(
                    for: .applicationSupportDirectory,
                    in: .userDomainMask,
                    appropriateFor: nil,
                    create: true
                )
                let directory = applicationSupport.appendingPathComponent(
                    "WireType",
                    isDirectory: true
                )
                try FileManager.default.createDirectory(
                    at: directory,
                    withIntermediateDirectories: true
                )
                let settingsURL = directory.appendingPathComponent("settings.json")
                let userDataURL = directory.appendingPathComponent("user.sqlite3")
                let dictionaryStoreURL = directory.appendingPathComponent(
                    "dictionaries",
                    isDirectory: true
                )
                let load = try WireTypeSettingsBridge.load(from: settingsURL)
                let activeDictionaryURL = try WireTypeDictionaryStoreBridge.activeURL(
                    storeURL: dictionaryStoreURL,
                    bundledURL: dictionaryURL
                )
                let engine = try WireTypeEngineBridge(
                    dictionaryURL: activeDictionaryURL,
                    userDataURL: userDataURL
                )
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.settingsURL = settingsURL
                    self.userDataURL = userDataURL
                    self.dictionaryStoreURL = dictionaryStoreURL
                    self.bundledDictionaryURL = dictionaryURL
                    self.settings = load.settings
                    self.engine = engine
                    if let warning = load.warning {
                        NSLog("WireType settings warning: %@", warning)
                    }
                    self.updateCandidateConfiguration()
                    NSLog("WireType engine ready")
                }
            } catch {
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.startupError = error
                    NSLog("WireType engine failed to start: %@", String(describing: error))
                }
            }
        }
    }

    func makeSession() throws -> WireTypeSessionBridge {
        try reloadSettings()
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is unavailable")
        }
        return try engine.makeSession(settings: settings.engine)
    }

    func reloadSettings() throws {
        guard let settingsURL else { return }
        let load = try WireTypeSettingsBridge.load(from: settingsURL)
        settings = load.settings
        if let warning = load.warning {
            NSLog("WireType settings warning: %@", warning)
        }
        updateCandidateConfiguration()
    }

    @discardableResult
    func saveSettings(_ value: WireTypeProductSettings) throws -> WireTypeProductSettings {
        guard let settingsURL else {
            throw WireTypeBridgeError.message("WireType settings path is unavailable")
        }
        let saved = try WireTypeSettingsBridge.save(value, to: settingsURL)
        settings = saved
        updateCandidateConfiguration()
        return saved
    }

    @discardableResult
    func resetSettings() throws -> WireTypeProductSettings {
        guard let settingsURL else {
            throw WireTypeBridgeError.message("WireType settings path is unavailable")
        }
        let reset = try WireTypeSettingsBridge.reset(at: settingsURL)
        settings = reset
        updateCandidateConfiguration()
        return reset
    }

    private func updateCandidateConfiguration() {
        let allSelectionKeys = [18, 19, 20, 21, 23, 22, 26, 28, 25, 29]
        let count = min(max(settings.engine.pageSize, 1), allSelectionKeys.count)
        candidates?.setSelectionKeys(Array(allSelectionKeys.prefix(count)))
    }

    @objc func showSettings(_ sender: Any?) {
        settingsWindowController.present()
    }

    @objc func showTutorial(_ sender: Any?) {
        settingsWindowController.present(tutorial: true)
    }

    func showTutorialIfNeeded() {
        guard !tutorialPresentedThisLaunch, !settings.tutorialDismissed else { return }
        tutorialPresentedThisLaunch = true
        DispatchQueue.main.async { [weak self] in
            self?.settingsWindowController.present(tutorial: true)
        }
    }

    func installDictionary(
        from sourceURL: URL,
        completion: @escaping (Result<URL, Error>) -> Void
    ) {
        guard let storeURL = dictionaryStoreURL,
              let bundledURL = bundledDictionaryURL,
              let userDataURL
        else {
            completion(.failure(WireTypeBridgeError.message("词典路径尚未初始化")))
            return
        }
        updateDictionary(
            operation: {
                try WireTypeDictionaryStoreBridge.install(
                    storeURL: storeURL,
                    sourceURL: sourceURL
                )
                return try WireTypeDictionaryStoreBridge.activeURL(
                    storeURL: storeURL,
                    bundledURL: bundledURL
                )
            },
            userDataURL: userDataURL,
            completion: completion
        )
    }

    func rollbackDictionary(completion: @escaping (Result<URL, Error>) -> Void) {
        guard let storeURL = dictionaryStoreURL, let userDataURL else {
            completion(.failure(WireTypeBridgeError.message("词典路径尚未初始化")))
            return
        }
        updateDictionary(
            operation: {
                try WireTypeDictionaryStoreBridge.rollback(storeURL: storeURL)
            },
            userDataURL: userDataURL,
            completion: completion
        )
    }

    private func updateDictionary(
        operation: @escaping () throws -> URL,
        userDataURL: URL,
        completion: @escaping (Result<URL, Error>) -> Void
    ) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result: Result<(URL, WireTypeEngineBridge), Error>
            do {
                let activeURL = try operation()
                let replacement = try WireTypeEngineBridge(
                    dictionaryURL: activeURL,
                    userDataURL: userDataURL
                )
                result = .success((activeURL, replacement))
            } catch {
                result = .failure(error)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                switch result {
                case let .success((activeURL, replacement)):
                    self.engine = replacement
                    completion(.success(activeURL))
                case let .failure(error):
                    completion(.failure(error))
                }
            }
        }
    }
}
