import Foundation

enum WireTypeScriptMode: String, Codable, CaseIterable {
    case simplified
    case traditional
    case all
}

enum WireTypePunctuationMode: String, Codable, CaseIterable {
    case chinese
    case ascii
}

enum WireTypePageKeyBinding: String, Codable, CaseIterable {
    case pageUpPageDown = "page-up-page-down"
    case minusEquals = "minus-equals"
    case brackets
}

enum WireTypeToggleShortcut: String, Codable, CaseIterable {
    case control
    case shift
    case disabled

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let value = try container.decode(String.self)
        switch value {
        case "control", "control-backquote": self = .control
        case "shift": self = .shift
        case "disabled": self = .disabled
        default:
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Unknown WireType toggle shortcut: \(value)"
            )
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(rawValue)
    }
}

enum WireTypeCandidateTheme: String, Codable, CaseIterable {
    case system
    case light
    case dark
}

struct WireTypeEngineSettings: Codable, Equatable {
    var pageSize: Int
    var maximumCandidates: Int
    var scriptMode: WireTypeScriptMode
    var includeExtended: Bool
    var includeProperNames: Bool
    var punctuationMode: WireTypePunctuationMode
    var learningEnabled: Bool

    enum CodingKeys: String, CodingKey {
        case pageSize = "page_size"
        case maximumCandidates = "maximum_candidates"
        case scriptMode = "script_mode"
        case includeExtended = "include_extended"
        case includeProperNames = "include_proper_names"
        case punctuationMode = "punctuation_mode"
        case learningEnabled = "learning_enabled"
    }

    static let defaults = WireTypeEngineSettings(
        pageSize: 9,
        maximumCandidates: 90,
        scriptMode: .simplified,
        includeExtended: false,
        includeProperNames: false,
        punctuationMode: .chinese,
        learningEnabled: true
    )
}

struct WireTypeProductSettings: Codable, Equatable {
    var schemaVersion: UInt32
    var engine: WireTypeEngineSettings
    var pageKeys: WireTypePageKeyBinding
    var toggleShortcut: WireTypeToggleShortcut
    var candidateTheme: WireTypeCandidateTheme
    var showCodeHints: Bool
    var boundaryKeyEnabled: Bool
    var tutorialDismissed: Bool

    static let defaults = WireTypeProductSettings(
        schemaVersion: 1,
        engine: .defaults,
        pageKeys: .pageUpPageDown,
        toggleShortcut: .control,
        candidateTheme: .system,
        showCodeHints: true,
        boundaryKeyEnabled: false,
        tutorialDismissed: false
    )
}

struct WireTypeSettingsLoad: Decodable {
    let settings: WireTypeProductSettings
    let warning: String?
}

struct WireTypeSelectionRecord: Codable {
    var query: String
    var text: String
    var count: UInt64
    var lastUsedMs: Int64

    enum CodingKeys: String, CodingKey {
        case query
        case text
        case count
        case lastUsedMs = "last_used_ms"
    }
}

struct WireTypeUserPhrase: Codable, Equatable {
    var text: String
    var code: String
    var initialsLength: Int
    var frequency: Int64
    var scriptClass: String
    var schemeVersion: UInt32
    var createdAtMs: Int64
    var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case text
        case code
        case initialsLength = "initials_length"
        case frequency
        case scriptClass = "script_class"
        case schemeVersion = "scheme_version"
        case createdAtMs = "created_at_ms"
        case updatedAtMs = "updated_at_ms"
    }

    static func new(text: String, code: String, initialsLength: Int) -> Self {
        Self(
            text: text,
            code: code,
            initialsLength: initialsLength,
            frequency: 1,
            scriptClass: "common",
            schemeVersion: 1,
            createdAtMs: 0,
            updatedAtMs: 0
        )
    }
}

struct WireTypeUserDataExport: Codable {
    var version: UInt32
    var selections: [WireTypeSelectionRecord]
    var phrases: [WireTypeUserPhrase]
    var suppressedCandidates: [String]

    enum CodingKeys: String, CodingKey {
        case version
        case selections
        case phrases
        case suppressedCandidates = "suppressed_candidates"
    }
}
