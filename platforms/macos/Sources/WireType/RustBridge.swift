import Foundation

enum WireTypeBridgeError: Error, CustomStringConvertible {
    case message(String)

    var description: String {
        switch self {
        case let .message(message): message
        }
    }
}

struct WireTypePreedit: Decodable {
    let text: String
    let caret: Int
}

struct WireTypeCandidate: Decodable {
    let absoluteIndex: Int
    let text: String
    let code: String
    let annotation: String

    enum CodingKeys: String, CodingKey {
        case absoluteIndex = "absolute_index"
        case text
        case code
        case annotation
    }
}

struct WireTypeUpdate: Decodable {
    let handled: Bool
    let preedit: WireTypePreedit
    let candidates: [WireTypeCandidate]
    let highlightedIndex: Int?
    let commitText: String?
    let compositionVisible: Bool
    let candidateWindowVisible: Bool

    enum CodingKeys: String, CodingKey {
        case handled
        case preedit
        case candidates
        case highlightedIndex = "highlighted_index"
        case commitText = "commit_text"
        case compositionVisible = "composition_visible"
        case candidateWindowVisible = "candidate_window_visible"
    }
}

private struct WireTypeDiagnosticRequest: Encodable {
    let outputPath: String
    let settingsPath: String?
    let platform: String
    let appVersion: String
    let logPaths: [String]
}

struct WireTypeSystemCandidate: Decodable {
    let code: String
    let initialsLength: Int
    let explanation: String
    let isPrimary: Bool
    let matchCost: UInt32

    enum CodingKeys: String, CodingKey {
        case code
        case initialsLength = "initials_length"
        case explanation
        case isPrimary = "is_primary"
        case matchCost = "match_cost"
    }
}

final class WireTypeEngineBridge: @unchecked Sendable {
    private var engine: OpaquePointer?

    init(dictionaryURL: URL, userDataURL: URL) throws {
        var created: OpaquePointer?
        var error = WireTypeBuffer()
        let status = dictionaryURL.path.withCString { dictionaryPath in
            userDataURL.path.withCString { userDataPath in
                wiretype_engine_create(dictionaryPath, userDataPath, &created, &error)
            }
        }
        guard status == WIRETYPE_STATUS_OK, let created else {
            throw WireTypeBridgeError.message(Self.consume(&error) ?? "Unable to create WireType engine")
        }
        engine = created
        var warning = WireTypeBuffer()
        error = WireTypeBuffer()
        if wiretype_engine_user_data_warning_json(created, &warning, &error) == WIRETYPE_STATUS_OK,
           let warningJSON = Self.consume(&warning),
           warningJSON != "null"
        {
            NSLog("WireType: %@", warningJSON)
        } else {
            _ = Self.consume(&error)
        }
    }

    deinit {
        if let engine {
            wiretype_engine_destroy(engine)
        }
    }

    func makeSession(settings: WireTypeEngineSettings = .defaults) throws -> WireTypeSessionBridge {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        let settingsJSON = try JSONEncoder().encode(settings)
        var session: OpaquePointer?
        var error = WireTypeBuffer()
        let status = settingsJSON.withUnsafeBytes { bytes in
            wiretype_session_create(
                engine,
                bytes.bindMemory(to: UInt8.self).baseAddress,
                bytes.count,
                &session,
                &error
            )
        }
        guard status == WIRETYPE_STATUS_OK, let session else {
            throw WireTypeBridgeError.message(Self.consume(&error) ?? "Unable to create WireType session")
        }
        return WireTypeSessionBridge(session: session)
    }

    func exportUserData() throws -> WireTypeUserDataExport {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = wiretype_engine_user_export_json(engine, &output, &error)
        guard status == WIRETYPE_STATUS_OK,
              let data = Self.consume(&output)?.data(using: .utf8)
        else {
            throw WireTypeBridgeError.message(Self.consume(&error) ?? "Unable to export user data")
        }
        return try JSONDecoder().decode(WireTypeUserDataExport.self, from: data)
    }

    func importUserData(_ userData: WireTypeUserDataExport) throws {
        try withEncodedInput(userData, operationName: "import user data") { engine, bytes, error in
            wiretype_engine_user_import_json(engine, bytes.baseAddress, bytes.count, error)
        }
    }

    func systemCandidates(for text: String) throws -> [WireTypeSystemCandidate] {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        let input = try JSONEncoder().encode(text)
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = input.withUnsafeBytes { bytes in
            wiretype_engine_system_candidates_for_text_json(
                engine,
                bytes.bindMemory(to: UInt8.self).baseAddress,
                bytes.count,
                &output,
                &error
            )
        }
        guard status == WIRETYPE_STATUS_OK,
              let data = Self.consume(&output)?.data(using: .utf8)
        else {
            throw WireTypeBridgeError.message(
                Self.consume(&error) ?? "Unable to load system encodings"
            )
        }
        return try JSONDecoder().decode([WireTypeSystemCandidate].self, from: data)
    }

    func upsertUserPhrase(_ phrase: WireTypeUserPhrase) throws {
        try withEncodedInput(phrase, operationName: "save user phrase") { engine, bytes, error in
            wiretype_engine_user_phrase_upsert_json(engine, bytes.baseAddress, bytes.count, error)
        }
    }

    func deleteUserPhrase(text: String, code: String) throws {
        let key = ["text": text, "code": code]
        try withEncodedInput(key, operationName: "delete user phrase") { engine, bytes, error in
            wiretype_engine_user_phrase_delete_json(engine, bytes.baseAddress, bytes.count, error)
        }
    }

    func clearUserData() throws {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        var error = WireTypeBuffer()
        let status = wiretype_engine_user_clear(engine, &error)
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(Self.consume(&error) ?? "Unable to clear user data")
        }
    }

    func clearLearning() throws {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        var error = WireTypeBuffer()
        let status = wiretype_engine_user_clear_learning(engine, &error)
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(Self.consume(&error) ?? "Unable to clear learning")
        }
    }

    func flushUserData(timeoutMilliseconds: UInt64 = 5_000) throws {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        var error = WireTypeBuffer()
        let status = wiretype_engine_user_flush(engine, timeoutMilliseconds, &error)
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(Self.consume(&error) ?? "Unable to flush user data")
        }
    }

    func writeDiagnostics(
        to outputURL: URL,
        settingsURL: URL?,
        platform: String,
        appVersion: String,
        logURLs: [URL] = []
    ) throws {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        let request = WireTypeDiagnosticRequest(
            outputPath: outputURL.path,
            settingsPath: settingsURL?.path,
            platform: platform,
            appVersion: appVersion,
            logPaths: logURLs.map(\.path)
        )
        let data = try JSONEncoder().encode(request)
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = data.withUnsafeBytes { bytes in
            wiretype_engine_write_diagnostics_json(
                engine,
                bytes.bindMemory(to: UInt8.self).baseAddress,
                bytes.count,
                &output,
                &error
            )
        }
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(
                Self.consume(&error) ?? "Unable to write diagnostics"
            )
        }
        _ = Self.consume(&output)
    }

    private func withEncodedInput<Value: Encodable>(
        _ value: Value,
        operationName: String,
        operation: (
            OpaquePointer,
            UnsafeBufferPointer<UInt8>,
            UnsafeMutablePointer<WireTypeBuffer>
        ) -> Int32
    ) throws {
        guard let engine else {
            throw WireTypeBridgeError.message("WireType engine is closed")
        }
        let data = try JSONEncoder().encode(value)
        var error = WireTypeBuffer()
        let status = data.withUnsafeBytes { rawBytes in
            let bytes = rawBytes.bindMemory(to: UInt8.self)
            return operation(engine, bytes, &error)
        }
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(
                Self.consume(&error) ?? "Unable to \(operationName)"
            )
        }
    }

    fileprivate static func consume(_ buffer: inout WireTypeBuffer) -> String? {
        guard let data = buffer.data else { return nil }
        let bytes = Data(bytes: data, count: buffer.length)
        wiretype_buffer_free(buffer)
        buffer = WireTypeBuffer()
        return String(data: bytes, encoding: .utf8)
    }
}

enum WireTypeSettingsBridge {
    static func load(from url: URL) throws -> WireTypeSettingsLoad {
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = url.path.withCString { path in
            wiretype_settings_load_json(path, &output, &error)
        }
        guard status == WIRETYPE_STATUS_OK,
              let data = WireTypeEngineBridge.consume(&output)?.data(using: .utf8)
        else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "Unable to load settings"
            )
        }
        return try JSONDecoder().decode(WireTypeSettingsLoad.self, from: data)
    }

    static func save(_ settings: WireTypeProductSettings, to url: URL) throws -> WireTypeProductSettings {
        let input = try JSONEncoder().encode(settings)
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = url.path.withCString { path in
            input.withUnsafeBytes { bytes in
                wiretype_settings_save_json(
                    path,
                    bytes.bindMemory(to: UInt8.self).baseAddress,
                    bytes.count,
                    &output,
                    &error
                )
            }
        }
        guard status == WIRETYPE_STATUS_OK,
              let data = WireTypeEngineBridge.consume(&output)?.data(using: .utf8)
        else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "Unable to save settings"
            )
        }
        return try JSONDecoder().decode(WireTypeProductSettings.self, from: data)
    }

    static func reset(at url: URL) throws -> WireTypeProductSettings {
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = url.path.withCString { path in
            wiretype_settings_reset_json(path, &output, &error)
        }
        guard status == WIRETYPE_STATUS_OK,
              let data = WireTypeEngineBridge.consume(&output)?.data(using: .utf8)
        else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "Unable to reset settings"
            )
        }
        return try JSONDecoder().decode(WireTypeProductSettings.self, from: data)
    }
}

enum WireTypeDictionaryStoreBridge {
    static func activeURL(storeURL: URL, bundledURL: URL) throws -> URL {
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = storeURL.path.withCString { storePath in
            bundledURL.path.withCString { bundledPath in
                wiretype_dictionary_active_path_json(
                    storePath,
                    bundledPath,
                    &output,
                    &error
                )
            }
        }
        return try decodeURL(status: status, output: &output, error: &error)
    }

    static func install(storeURL: URL, sourceURL: URL) throws {
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = storeURL.path.withCString { storePath in
            sourceURL.path.withCString { sourcePath in
                wiretype_dictionary_install_json(
                    storePath,
                    sourcePath,
                    &output,
                    &error
                )
            }
        }
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "Unable to install dictionary"
            )
        }
        _ = WireTypeEngineBridge.consume(&output)
    }

    static func rollback(storeURL: URL) throws -> URL {
        var output = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = storeURL.path.withCString { storePath in
            wiretype_dictionary_rollback_json(storePath, &output, &error)
        }
        return try decodeURL(status: status, output: &output, error: &error)
    }

    private static func decodeURL(
        status: Int32,
        output: inout WireTypeBuffer,
        error: inout WireTypeBuffer
    ) throws -> URL {
        guard status == WIRETYPE_STATUS_OK,
              let data = WireTypeEngineBridge.consume(&output)?.data(using: .utf8)
        else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "Unable to resolve dictionary"
            )
        }
        let path = try JSONDecoder().decode(String.self, from: data)
        return URL(fileURLWithPath: path)
    }
}

final class WireTypeSessionBridge {
    private var session: OpaquePointer?
    private let encoder = JSONSerialization.self
    private let decoder = JSONDecoder()

    fileprivate init(session: OpaquePointer) {
        self.session = session
    }

    deinit {
        if let session {
            wiretype_session_destroy(session)
        }
    }

    func handle(_ event: [String: Any]) throws -> WireTypeUpdate {
        guard let session else {
            throw WireTypeBridgeError.message("WireType session is closed")
        }
        let data = try encoder.data(withJSONObject: event)
        var update = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = data.withUnsafeBytes { bytes in
            wiretype_session_handle_json(
                session,
                bytes.bindMemory(to: UInt8.self).baseAddress,
                bytes.count,
                &update,
                &error
            )
        }
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "WireType event failed"
            )
        }
        guard let output = WireTypeEngineBridge.consume(&update)?.data(using: .utf8) else {
            throw WireTypeBridgeError.message("WireType returned invalid UTF-8")
        }
        return try decoder.decode(WireTypeUpdate.self, from: output)
    }

    func snapshot() throws -> WireTypeUpdate {
        guard let session else {
            throw WireTypeBridgeError.message("WireType session is closed")
        }
        var update = WireTypeBuffer()
        var error = WireTypeBuffer()
        let status = wiretype_session_snapshot_json(session, &update, &error)
        guard status == WIRETYPE_STATUS_OK else {
            throw WireTypeBridgeError.message(
                WireTypeEngineBridge.consume(&error) ?? "WireType snapshot failed"
            )
        }
        guard let output = WireTypeEngineBridge.consume(&update)?.data(using: .utf8) else {
            throw WireTypeBridgeError.message("WireType returned invalid UTF-8")
        }
        return try decoder.decode(WireTypeUpdate.self, from: output)
    }
}
