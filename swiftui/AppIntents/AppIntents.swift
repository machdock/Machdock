// Machdock's own AppIntents: shortcuts can be declared, Windows has nothing that would run them.
import Foundation
import FoundationNew
import _Concurrency

public protocol _SupportsAppDependencies {}
public protocol PersistentlyIdentifiable { static var persistentIdentifier: String { get } }
public protocol ParameterSummary {}
public struct _EmptyParameterSummary: ParameterSummary { var dummy = 0 }
public struct IntentDescription: Sendable, ExpressibleByStringLiteral {
    public let descriptionText: LocalizedStringResource
    public init(_ text: LocalizedStringResource, categoryName: LocalizedStringResource? = nil, searchKeywords: [LocalizedStringResource] = []) { descriptionText = text }
    public init(stringLiteral value: String) { descriptionText = LocalizedStringResource(stringLiteral: value) }
}
public struct IntentDialog: Sendable { var dummy = 0 }
public enum IntentAuthenticationPolicy: Sendable { case alwaysAllowed, requiresAuthentication, requiresLocalDeviceAuthentication }
public struct IntentModes: OptionSet, Sendable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }
    public static var background: IntentModes { .init(rawValue: 1) }
    public static var foreground: IntentModes { .init(rawValue: 2) }
}
public protocol IntentResult { associatedtype Value; var value: Value? { get } }
public struct IntentResultContainer<Value, OpensIntent, Snippet, Dialog>: IntentResult { public var value: Value? }
extension IntentResult { public static func result() -> Self where Self == IntentResultContainer<Never, Never, Never, Never> { .init(value: nil) } }

public protocol AppIntent: PersistentlyIdentifiable, _SupportsAppDependencies, Sendable {
    associatedtype SummaryContent: ParameterSummary
    associatedtype PerformResult: IntentResult
    static var title: LocalizedStringResource { get }
    static var description: IntentDescription? { get }
    static var parameterSummary: SummaryContent { get }
    static var openAppWhenRun: Bool { get }
    static var isDiscoverable: Bool { get }
    static var authenticationPolicy: IntentAuthenticationPolicy { get }
    static var supportedModes: IntentModes { get }
    func perform() async throws -> PerformResult
    init()
}
extension AppIntent {
    public static var persistentIdentifier: String { String(describing: Self.self) }
    public static var description: IntentDescription? { nil }
    public static var parameterSummary: some ParameterSummary { _EmptyParameterSummary() }
    public static var openAppWhenRun: Bool { false }
    public static var isDiscoverable: Bool { true }
    public static var authenticationPolicy: IntentAuthenticationPolicy { .alwaysAllowed }
    public static var supportedModes: IntentModes { .background }
}

// MARK: parameters

public protocol _IntentValue { associatedtype ValueType; associatedtype UnwrappedType }
extension String: _IntentValue { public typealias ValueType = String; public typealias UnwrappedType = String }
extension Int: _IntentValue { public typealias ValueType = Int; public typealias UnwrappedType = Int }
extension Double: _IntentValue { public typealias ValueType = Double; public typealias UnwrappedType = Double }
extension Bool: _IntentValue { public typealias ValueType = Bool; public typealias UnwrappedType = Bool }
extension Optional: _IntentValue where Wrapped: _IntentValue { public typealias ValueType = Wrapped.ValueType; public typealias UnwrappedType = Wrapped.UnwrappedType }
public enum InputConnectionBehavior: Sendable { case `default`, connectToPreviousIntentResult, never }
extension String {
    public struct IntentInputOptions: Sendable {
        public enum KeyboardType: Sendable { case `default`, asciiCapable, numbersAndPunctuation, URL, numberPad, phonePad, namePhonePad, emailAddress, decimalPad, webSearch, asciiCapableNumberPad }
        public enum CapitalizationType: Sendable { case none, words, sentences, allCharacters }
        var dummy = 0
        public init(keyboardType: _const KeyboardType = .default, capitalizationType: _const CapitalizationType = .sentences, multiline: _const Bool = false, autocorrect: _const Bool = true, smartQuotes: _const Bool = true, smartDashes: _const Bool = true) {}
    }
}
@propertyWrapper public final class IntentParameter<Value: _IntentValue>: @unchecked Sendable {
    var stored: Value?
    init(stored: Value?) { self.stored = stored }
    public var wrappedValue: Value {
        get { if let v = stored { return v }; if let v = Optional<Any>.none as? Value { return v }; fatalError("parameter without a value") }
        set { stored = newValue }
    }
    public var projectedValue: IntentParameter<Value> { self }
}
extension IntentParameter where Value.ValueType == String {
    public convenience init(title: LocalizedStringResource, description: LocalizedStringResource? = nil, default value: _const Value.UnwrappedType? = nil, inputOptions: String.IntentInputOptions? = nil, requestValueDialog: IntentDialog? = nil, inputConnectionBehavior: _const InputConnectionBehavior = .default) { self.init(stored: value as? Value) }
}

// MARK: shortcuts

public enum AppShortcutPhraseToken: Sendable { case applicationName }
public struct AppShortcutPhrase<Intent>: ExpressibleByStringInterpolation, Sendable {
    public struct StringInterpolation: StringInterpolationProtocol {
        var text = ""
        public init(literalCapacity: Int, interpolationCount: Int) {}
        public mutating func appendLiteral(_ literal: String) { text += literal }
        public mutating func appendInterpolation(_ token: AppShortcutPhraseToken) {}
    }
    let text: String
    public init(stringLiteral value: String) { text = value }
    public init(stringInterpolation: StringInterpolation) { text = stringInterpolation.text }
}
public enum ShortcutTileColor: Sendable { case red, orange, tangerine, yellow, lime, teal, lightBlue, blue, navy, grape, purple, pink, grayBlue, grayGreen, grayBrown }
public struct AppShortcut: Sendable {
    var dummy = 0
    public init<Intent: AppIntent>(intent: Intent, phrases: [AppShortcutPhrase<Intent>], shortTitle: LocalizedStringResource, systemImageName: _const String) {}
}
@resultBuilder public enum AppShortcutsBuilder {
    public static func buildExpression(_ shortcut: AppShortcut) -> [AppShortcut] { [shortcut] }
    public static func buildBlock(_ shortcuts: [AppShortcut]...) -> [AppShortcut] { shortcuts.flatMap { $0 } }
}
public protocol AppShortcutsProvider {
    @AppShortcutsBuilder static var appShortcuts: [AppShortcut] { get }
    static var shortcutTileColor: ShortcutTileColor { get }
}
extension AppShortcutsProvider { public static var shortcutTileColor: ShortcutTileColor { .blue } }
