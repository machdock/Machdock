// Newer parts of Foundation (macOS 12 to 15), written for Machdock from the public API documentation.
// The build script turns a leading `@F` into the attributes that place a declaration in module Foundation.
import Foundation
import Swift

@F public protocol _FormatSpecifiable: Equatable {
    associatedtype _Arg: CVarArg
    var _arg: _Arg { get }
    var _specifier: String { get }
}
@F extension Int: _FormatSpecifiable { public var _arg: Int64 { Int64(self) }; public var _specifier: String { "%lld" } }
@F extension Int8: _FormatSpecifiable { public var _arg: Int32 { Int32(self) }; public var _specifier: String { "%d" } }
@F extension Int16: _FormatSpecifiable { public var _arg: Int32 { Int32(self) }; public var _specifier: String { "%d" } }
@F extension Int32: _FormatSpecifiable { public var _arg: Int32 { self }; public var _specifier: String { "%d" } }
@F extension Int64: _FormatSpecifiable { public var _arg: Int64 { self }; public var _specifier: String { "%lld" } }
@F extension UInt: _FormatSpecifiable { public var _arg: UInt64 { UInt64(self) }; public var _specifier: String { "%llu" } }
@F extension UInt8: _FormatSpecifiable { public var _arg: UInt32 { UInt32(self) }; public var _specifier: String { "%u" } }
@F extension UInt16: _FormatSpecifiable { public var _arg: UInt32 { UInt32(self) }; public var _specifier: String { "%u" } }
@F extension UInt32: _FormatSpecifiable { public var _arg: UInt32 { self }; public var _specifier: String { "%u" } }
@F extension UInt64: _FormatSpecifiable { public var _arg: UInt64 { self }; public var _specifier: String { "%llu" } }
@F extension Float: _FormatSpecifiable { public var _arg: Float { self }; public var _specifier: String { "%f" } }
@F extension Double: _FormatSpecifiable { public var _arg: Double { self }; public var _specifier: String { "%lf" } }
@F extension CGFloat: _FormatSpecifiable { public var _arg: Double { Double(self.native) }; public var _specifier: String { "%lf" } }

enum Piece: Hashable, Codable {
    case text(String), int(Int64), uint(UInt64), small(Int32), usmall(UInt32), real(Double), float(Float)
    init(_ a: any CVarArg) {
        switch a {
        case let v as Int64: self = .int(v)
        case let v as UInt64: self = .uint(v)
        case let v as Int32: self = .small(v)
        case let v as UInt32: self = .usmall(v)
        case let v as Float: self = .float(v)
        case let v as Double: self = .real(v)
        default: self = .text("\(a)")
        }
    }
    var arg: CVarArg {
        switch self {
        case .text(let s): return s._bridgeToObjectiveC()
        case .int(let v): return v
        case .uint(let v): return v
        case .small(let v): return v
        case .usmall(let v): return v
        case .real(let v): return v
        case .float(let v): return v
        }
    }
}

@F extension String {
    public struct LocalizationValue: Equatable, Codable, ExpressibleByStringInterpolation {
        var key: String
        var args: [Piece]
        public init(_ value: String) { key = value; args = [] }
        public init(stringLiteral value: String) { key = value; args = [] }
        public init(stringInterpolation: StringInterpolation) { key = stringInterpolation.key; args = stringInterpolation.args }
        public static func == (a: LocalizationValue, b: LocalizationValue) -> Bool { a.key == b.key && a.args == b.args }

        public struct StringInterpolation: StringInterpolationProtocol {
            var key = ""
            var args: [Piece] = []
            public init(literalCapacity: Int, interpolationCount: Int) {}
            public mutating func appendLiteral(_ literal: String) { key += literal.split(separator: "%", omittingEmptySubsequences: false).joined(separator: "%%") }
            public mutating func appendInterpolation(_ string: String) { key += "%@"; args.append(.text(string)) }
            public mutating func appendInterpolation(_ substring: Substring) { key += "%@"; args.append(.text(String(substring))) }
            public mutating func appendInterpolation<T>(_ value: T) where T: _FormatSpecifiable { key += value._specifier; args.append(Piece(value._arg)) }
            public mutating func appendInterpolation<T>(_ value: T, specifier: String) where T: _FormatSpecifiable { key += specifier; args.append(Piece(value._arg)) }
            public mutating func appendInterpolation<T, F>(_ value: T, format: F) where T == F.FormatInput, F: FormatStyle, F.FormatOutput: StringProtocol {
                key += "%@"; args.append(.text(String(format.format(value))))
            }
            public mutating func appendInterpolation(_ attributed: AttributedString) { key += "%@"; args.append(.text(attributed.plain)) }
            public mutating func appendInterpolation(_ resource: LocalizedStringResource) { key += "%@"; args.append(.text(String(localized: resource))) }
            public mutating func appendInterpolation<T>(_ value: T) where T: CustomLocalizedStringResourceConvertible { key += "%@"; args.append(.text(String(localized: value.localizedStringResource))) }
            public typealias StringLiteralType = String
        }
        public typealias ExtendedGraphemeClusterLiteralType = String
        public typealias StringLiteralType = String
        public typealias UnicodeScalarLiteralType = String
    }
    public struct LocalizationOptions {
        public var replacements: [any CVarArg]?
        public init() {}
    }
    public init(localized keyAndValue: LocalizationValue, table: String? = nil, bundle: Bundle? = nil, locale: Locale = .current, comment: StaticString? = nil) {
        self = translate(keyAndValue.key, keyAndValue, table, bundle)
    }
    public init(localized keyAndValue: LocalizationValue, options: LocalizationOptions, table: String? = nil, bundle: Bundle? = nil, locale: Locale = .current, comment: StaticString? = nil) {
        self = translate(keyAndValue.key, keyAndValue, table, bundle)
    }
    public init(localized key: StaticString, defaultValue: LocalizationValue, table: String? = nil, bundle: Bundle? = nil, locale: Locale = .current, comment: StaticString? = nil) {
        self = translate(key.description, defaultValue, table, bundle)
    }
    public init(localized key: StaticString, defaultValue: LocalizationValue, options: LocalizationOptions, table: String? = nil, bundle: Bundle? = nil, locale: Locale = .current, comment: StaticString? = nil) {
        self = translate(key.description, defaultValue, table, bundle)
    }
    public init(localized resource: LocalizedStringResource) {
        self = translate(resource.key, resource.defaultValue, resource.table, resource.bundle.bundle)
    }
    public init(localized resource: LocalizedStringResource, options: LocalizationOptions) {
        self = translate(resource.key, resource.defaultValue, resource.table, resource.bundle.bundle)
    }
}
/// Whether the text has an escaped percent sign.
func hasPair(_ s: String) -> Bool { var last = false; for b in s.utf8 { if b == 37 { if last { return true }; last = true } else { last = false } }; return false }
func translate(_ key: String, _ value: String.LocalizationValue, _ table: String?, _ bundle: Bundle?) -> String {
    let s = (bundle ?? Bundle.main).localizedString(forKey: key as NSString, value: value.key as NSString, table: table.map { $0 as NSString }) as String
    let plain = !hasPair(s) || value.args.isEmpty && !hasPair(value.key)
    if value.args.isEmpty && plain { return s }
    return String(format: s, arguments: value.args.map { $0.arg })
}

@F public struct LocalizedStringResource: Equatable, Codable, ExpressibleByStringInterpolation {
    public let key: String
    public let defaultValue: String.LocalizationValue
    public let table: String?
    public var locale: Locale
    let bundle: BundleDescription
    public enum BundleDescription {
        case main
        case forClass(AnyClass)
        case atURL(URL)
        var bundle: Bundle {
            switch self {
            case .main: return .main
            case .forClass(let c): return Bundle(for: c)
            case .atURL(let u): return Bundle(path: u.path as NSString) ?? .main
            }
        }
        var text: String {
            switch self {
            case .main: return ""
            case .forClass(let c): return "\(c)"
            case .atURL(let u): return u.path
            }
        }
    }
    public init(_ keyAndValue: String.LocalizationValue, table: String? = nil, locale: Locale = .current, bundle: BundleDescription = .main, comment: StaticString? = nil) {
        key = keyAndValue.key; defaultValue = keyAndValue; self.table = table; self.locale = locale; self.bundle = bundle
    }
    public init(_ key: StaticString, defaultValue: String.LocalizationValue, table: String? = nil, locale: Locale = .current, bundle: BundleDescription = .main, comment: StaticString? = nil) {
        self.key = key.description; self.defaultValue = defaultValue; self.table = table; self.locale = locale; self.bundle = bundle
    }
    public init(stringLiteral value: String) { self.init(String.LocalizationValue(value)) }
    public init(stringInterpolation: String.LocalizationValue.StringInterpolation) { self.init(String.LocalizationValue(stringInterpolation: stringInterpolation)) }
    public static func == (a: LocalizedStringResource, b: LocalizedStringResource) -> Bool {
        a.key == b.key && a.defaultValue == b.defaultValue && a.table == b.table && a.locale == b.locale && a.bundle.text == b.bundle.text
    }
    enum CodingKeys: String, CodingKey { case key, defaultValue, table, locale, bundle }
    public init(from d: Decoder) throws {
        let c = try d.container(keyedBy: CodingKeys.self)
        key = try c.decode(String.self, forKey: .key)
        defaultValue = try c.decode(String.LocalizationValue.self, forKey: .defaultValue)
        table = try c.decodeIfPresent(String.self, forKey: .table)
        locale = try c.decode(Locale.self, forKey: .locale)
        let b = try c.decode(String.self, forKey: .bundle)
        bundle = b.hasPrefix("/") ? .atURL(URL(fileURLWithPath: b)) : .main
    }
    public func encode(to e: Encoder) throws {
        var c = e.container(keyedBy: CodingKeys.self)
        try c.encode(key, forKey: .key); try c.encode(defaultValue, forKey: .defaultValue); try c.encodeIfPresent(table, forKey: .table)
        try c.encode(locale, forKey: .locale); try c.encode(bundle.text, forKey: .bundle)
    }
    public typealias ExtendedGraphemeClusterLiteralType = String
    public typealias StringLiteralType = String
    public typealias UnicodeScalarLiteralType = String
}
@F public protocol CustomLocalizedStringResourceConvertible {
    var localizedStringResource: LocalizedStringResource { get }
}
@F extension LocalizedStringResource: CustomLocalizedStringResourceConvertible {
    public var localizedStringResource: LocalizedStringResource { self }
}

// MARK: languages and regions

@F extension Locale {
    public struct LanguageCode: Hashable, Codable, ExpressibleByStringLiteral {
        public let identifier: String
        public init(_ identifier: String) { self.identifier = identifier }
        public init(stringLiteral value: String) { identifier = value }
        public static func == (a: LanguageCode, b: LanguageCode) -> Bool { a.identifier.lowercased() == b.identifier.lowercased() }
        public func hash(into h: inout Hasher) { h.combine(identifier.lowercased()) }
        public static var english: LanguageCode { "en" }
        public static var german: LanguageCode { "de" }
        public static var french: LanguageCode { "fr" }
        public static var spanish: LanguageCode { "es" }
        public static var italian: LanguageCode { "it" }
        public static var japanese: LanguageCode { "ja" }
        public static var chinese: LanguageCode { "zh" }
        public static var korean: LanguageCode { "ko" }
        public static var russian: LanguageCode { "ru" }
        public static var portuguese: LanguageCode { "pt" }
    }
    public struct Region: Hashable, Codable, ExpressibleByStringLiteral {
        public let identifier: String
        public init(_ identifier: String) { self.identifier = identifier }
        public init(stringLiteral value: String) { identifier = value }
        public static func == (a: Region, b: Region) -> Bool { a.identifier.uppercased() == b.identifier.uppercased() }
        public func hash(into h: inout Hasher) { h.combine(identifier.uppercased()) }
        public static var unitedStates: Region { "US" }
        public static var germany: Region { "DE" }
    }
    public struct Script: Hashable, Codable, ExpressibleByStringLiteral {
        public let identifier: String
        public init(_ identifier: String) { self.identifier = identifier }
        public init(stringLiteral value: String) { identifier = value }
        public static var latin: Script { "Latn" }
        public static var hanSimplified: Script { "Hans" }
        public static var hanTraditional: Script { "Hant" }
    }
    public struct Language: Hashable, Codable {
        public var languageCode: LanguageCode?
        public var script: Script?
        public var region: Region?
        public init(languageCode: LanguageCode? = nil, script: Script? = nil, region: Region? = nil) { self.languageCode = languageCode; self.script = script; self.region = region }
        public init(identifier: String) {
            for (i, p) in identifier.split(whereSeparator: { $0 == "-" || $0 == "_" }).enumerated() {
                let s = String(p)
                if i == 0 { languageCode = LanguageCode(s) } else if s.count == 4 { script = Script(s) } else if region == nil { region = Region(s) }
            }
        }
        public var minimalIdentifier: String { ([languageCode?.identifier, script?.identifier] + [nil, region?.identifier]).compactMap { $0 }.joined(separator: "-") }
        public var maximalIdentifier: String {
            let l = languageCode?.identifier ?? "und"
            let t = region.map { ["TW", "HK", "MO"].contains($0.identifier) } ?? false
            let known: [String: (String, String)] = ["en": ("Latn", "US"), "de": ("Latn", "DE"), "fr": ("Latn", "FR"), "es": ("Latn", "ES"), "it": ("Latn", "IT"), "pt": ("Latn", "BR"),
                "ja": ("Jpan", "JP"), "ko": ("Kore", "KR"), "zh": (t ? "Hant" : "Hans", "CN"), "ru": ("Cyrl", "RU"), "uk": ("Cyrl", "UA"), "ar": ("Arab", "EG"), "he": ("Hebr", "IL"), "el": ("Grek", "GR")]
            let k = known[l] ?? ("Latn", "")
            let r = region?.identifier ?? (script?.identifier == "Hant" ? "TW" : k.1)
            return [l, script?.identifier ?? k.0, r].filter { !$0.isEmpty }.joined(separator: "-")
        }
        public var parent: Language? { region != nil ? Language(languageCode: languageCode, script: script) : nil }
        public var characterDirection: LanguageDirection {
            ["ar", "he", "fa", "ur", "yi", "dv", "ps", "sd", "ug"].contains(languageCode?.identifier ?? "") ? .rightToLeft : .leftToRight
        }
        public var lineLayoutDirection: LanguageDirection { .topToBottom }
        public func isEquivalent(to l: Language) -> Bool { maximalIdentifier == l.maximalIdentifier }
        public func hasCommonParent(with l: Language) -> Bool { languageCode == l.languageCode }
    }
    public var language: Language { Language(identifier: identifier) }
    public var region: Region? { regionCode.map { Region($0) } }
    public init(languageCode: LanguageCode? = nil, script: Script? = nil, languageRegion: Region? = nil) {
        self.init(identifier: [languageCode?.identifier, script?.identifier, languageRegion?.identifier].compactMap { $0 }.joined(separator: "_"))
    }
    public init(languageComponents: Language) { self.init(languageCode: languageComponents.languageCode, script: languageComponents.script, languageRegion: languageComponents.region) }
}
