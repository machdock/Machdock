import Foundation
import Swift

@F public protocol AttributedStringKey {
    associatedtype Value: Hashable
    static var name: String { get }
    static var runBoundaries: AttributedString.AttributeRunBoundaries? { get }
    static var inheritedByAddedText: Bool { get }
    static var invalidationConditions: Set<AttributedString.AttributeInvalidationCondition>? { get }
}
@F extension AttributedStringKey {
    public static var runBoundaries: AttributedString.AttributeRunBoundaries? { nil }
    public static var inheritedByAddedText: Bool { true }
    public static var invalidationConditions: Set<AttributedString.AttributeInvalidationCondition>? { nil }
    public var description: String { Self.name }
}
@F public protocol DecodingConfigurationProviding { associatedtype DecodingConfiguration; static var decodingConfiguration: DecodingConfiguration { get } }
@F public protocol EncodingConfigurationProviding { associatedtype EncodingConfiguration; static var encodingConfiguration: EncodingConfiguration { get } }
@F public protocol AttributeScope {}
@F @frozen public enum AttributeScopes {}
@F @dynamicMemberLookup @frozen public enum AttributeDynamicLookup {
    public subscript<T>(_: T.Type) -> T where T: AttributedStringKey { get { fatalError() } }
    public subscript<T>(dynamicMember keyPath: KeyPath<AttributeScopes.FoundationAttributes, T>) -> T where T: AttributedStringKey { self[T.self] }
}
@F public struct InlinePresentationIntent: OptionSet, Hashable, Codable {
    public let rawValue: UInt
    public init(rawValue: UInt) { self.rawValue = rawValue }
    public static var emphasized: Self { Self(rawValue: 1) }
    public static var stronglyEmphasized: Self { Self(rawValue: 2) }
    public static var code: Self { Self(rawValue: 4) }
    public static var strikethrough: Self { Self(rawValue: 32) }
    public static var softBreak: Self { Self(rawValue: 64) }
    public static var lineBreak: Self { Self(rawValue: 128) }
}
@F extension AttributeScopes {
    public struct FoundationAttributes: AttributeScope {
        public let link: LinkAttribute
        public let inlinePresentationIntent: InlinePresentationIntentAttribute
        public let byteCount: ByteCountAttribute
        public let languageIdentifier: LanguageIdentifierAttribute
        @frozen public enum LinkAttribute: AttributedStringKey { public typealias Value = URL; public static var name: String { "NSLink" } }
        @frozen public enum LanguageIdentifierAttribute: AttributedStringKey { public typealias Value = String; public static var name: String { "NSLanguage" } }
        @frozen public enum InlinePresentationIntentAttribute: AttributedStringKey { public typealias Value = InlinePresentationIntent; public static var name: String { "NSInlinePresentationIntent" } }
        @frozen public enum ByteCountAttribute: AttributedStringKey {
            public typealias Value = Component
            public static var name: String { "Foundation.ByteCountFormatter" }
            public enum Component: Hashable { case value, spelledOutValue, unit(Unit), actualByteCount }
            public enum Unit: Hashable { case byte, kb, mb, gb, tb, pb, eb, zb, yb }
        }
    }
    public var foundation: FoundationAttributes.Type { FoundationAttributes.self }
}

@F @dynamicMemberLookup public struct AttributeContainer: Equatable, Hashable, CustomStringConvertible {
    var all: [String: AnyHashable] = [:]
    public init() {}
    public subscript<T>(_: T.Type) -> T.Value? where T: AttributedStringKey {
        get { all[T.name]?.base as? T.Value }
        set { all[T.name] = newValue.map { AnyHashable($0) } }
    }
    public subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> K.Value? where K: AttributedStringKey {
        get { self[K.self] }
        set { self[K.self] = newValue }
    }
    public subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> Builder<K> where K: AttributedStringKey { Builder(container: self) }
    public static subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> Builder<K> where K: AttributedStringKey { Builder(container: AttributeContainer()) }
    public struct Builder<T> where T: AttributedStringKey {
        var container: AttributeContainer
        public func callAsFunction(_ value: T.Value) -> AttributeContainer { var c = container; c[T.self] = value; return c }
    }
    public mutating func merge(_ other: AttributeContainer, mergePolicy: AttributedString.AttributeMergePolicy = .keepNew) {
        for (k, v) in other.all where mergePolicy == .keepNew || all[k] == nil { all[k] = v }
    }
    public func merging(_ other: AttributeContainer, mergePolicy: AttributedString.AttributeMergePolicy = .keepNew) -> AttributeContainer { var c = self; c.merge(other, mergePolicy: mergePolicy); return c }
    public var description: String { "\(all)" }
    /// For Machdock's own user interface layer: every attribute by name.
    public var _wmAll: [String: AnyHashable] { all }
}

struct Piece2: Hashable { var count: Int; var attributes: AttributeContainer }

@F public protocol AttributedStringProtocol: CustomStringConvertible, Hashable {
    var startIndex: AttributedString.Index { get }
    var endIndex: AttributedString.Index { get }
    var runs: AttributedString.Runs { get }
    var characters: AttributedString.CharacterView { get }
    subscript<K>(_: K.Type) -> K.Value? where K: AttributedStringKey { get set }
    subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> K.Value? where K: AttributedStringKey { get set }
    subscript<R>(bounds: R) -> AttributedSubstring where R: RangeExpression, R.Bound == AttributedString.Index { get }
}
@F extension AttributedStringProtocol {
    var whole: AttributedString { let b = runs.base; return b.part(startIndex.n, endIndex.n) }
    public func settingAttributes(_ attributes: AttributeContainer) -> AttributedString { var s = whole; s.setAttributes(attributes); return s }
    public func mergingAttributes(_ attributes: AttributeContainer, mergePolicy: AttributedString.AttributeMergePolicy = .keepNew) -> AttributedString { var s = whole; s.mergeAttributes(attributes, mergePolicy: mergePolicy); return s }
    public func replacingAttributes(_ attributes: AttributeContainer, with others: AttributeContainer) -> AttributedString { var s = whole; s.replaceAttributes(attributes, with: others); return s }
    public func index(afterCharacter i: AttributedString.Index) -> AttributedString.Index { .init(n: i.n + 1) }
    public func index(beforeCharacter i: AttributedString.Index) -> AttributedString.Index { .init(n: i.n - 1) }
    public func index(_ i: AttributedString.Index, offsetByCharacters distance: Int) -> AttributedString.Index { .init(n: i.n + distance) }
    public func range<T>(of text: T, options: Int = 0, locale: Locale? = nil) -> Range<AttributedString.Index>? where T: StringProtocol {
        let hay = Array(whole.plain), need = Array(String(text))
        guard !need.isEmpty, hay.count >= need.count else { return nil }
        for i in 0...(hay.count - need.count) where Array(hay[i..<i + need.count]) == need { return .init(n: startIndex.n + i) ..< .init(n: startIndex.n + i + need.count) }
        return nil
    }
    public var description: String { whole.plain }
}

@F @dynamicMemberLookup public struct AttributedString: AttributedStringProtocol, ExpressibleByStringLiteral {
    var text: [Character] = []
    var parts: [Piece2] = []
    public enum AttributeMergePolicy { case keepNew, keepCurrent }
    public struct AttributeRunBoundaries: Hashable { var kind: Int; public static var paragraph: Self { .init(kind: 0) } }
    public struct AttributeInvalidationCondition: Hashable { var kind: Int; public static var textChanged: Self { .init(kind: 0) } }
    public struct FormattingOptions: OptionSet, Codable {
        public let rawValue: UInt
        public init(rawValue: UInt) { self.rawValue = rawValue }
        public static var applyReplacementIndexAttribute: Self { Self(rawValue: 1) }
    }
    public struct Index: Comparable, Hashable {
        var n: Int
        init(n: Int) { self.n = n }
        public static func == (a: Index, b: Index) -> Bool { a.n == b.n }
        public static func < (a: Index, b: Index) -> Bool { a.n < b.n }
        public init?<S>(_ sourcePosition: String.Index, within target: S) where S: AttributedStringProtocol {
            let w = target.whole.plain
            guard sourcePosition <= w.endIndex else { return nil }
            n = target.startIndex.n + w.distance(from: w.startIndex, to: sourcePosition)
        }
    }
    public init() {}
    public init(_ string: String, attributes: AttributeContainer = AttributeContainer()) { text = Array(string); parts = text.isEmpty ? [] : [Piece2(count: text.count, attributes: attributes)] }
    public init(_ substring: Substring, attributes: AttributeContainer = AttributeContainer()) { self.init(String(substring), attributes: attributes) }
    public init(stringLiteral value: String) { self.init(value) }
    public init(_ substring: AttributedSubstring) { self = substring.base.part(substring.low, substring.high) }
    public init(_ nsStr: NSAttributedString) { self.init(nsStr.string as String) }
    public init(localized keyAndValue: String.LocalizationValue, options: FormattingOptions = [], table: String? = nil, bundle: Bundle? = nil, locale: Locale? = nil, comment: StaticString? = nil) {
        self = markdown(translate(keyAndValue.key, keyAndValue, table, bundle))
    }
    public init(localized key: StaticString, defaultValue: String.LocalizationValue, options: FormattingOptions = [], table: String? = nil, bundle: Bundle? = nil, locale: Locale? = nil, comment: StaticString? = nil) {
        self = markdown(translate(key.description, defaultValue, table, bundle))
    }
    public init(localized resource: LocalizedStringResource) { self = markdown(String(localized: resource)) }
    public init(markdown text: String, options: MarkdownParsingOptions = MarkdownParsingOptions(), baseURL: URL? = nil) throws { self = Foundation_markdown(text) }
    public struct MarkdownParsingOptions: Hashable {
        public enum InterpretedSyntax: Hashable { case full, inlineOnly, inlineOnlyPreservingWhitespace }
        public enum FailurePolicy: Hashable { case throwError, returnPartiallyParsedIfPossible }
        public var allowsExtendedAttributes: Bool
        public var interpretedSyntax: InterpretedSyntax
        public var failurePolicy: FailurePolicy
        public var languageCode: String?
        public init(allowsExtendedAttributes: Bool = false, interpretedSyntax: InterpretedSyntax = .full, failurePolicy: FailurePolicy = .throwError, languageCode: String? = nil) {
            self.allowsExtendedAttributes = allowsExtendedAttributes; self.interpretedSyntax = interpretedSyntax; self.failurePolicy = failurePolicy; self.languageCode = languageCode
        }
    }
    var plain: String { String(text) }
    /// Pieces between two positions.
    func cut(_ a: Int, _ b: Int) -> [Piece2] {
        var out: [Piece2] = [], at = 0
        for p in parts { let l = Swift.max(a, at), h = Swift.min(b, at + p.count); if l < h { out.append(Piece2(count: h - l, attributes: p.attributes)) }; at += p.count }
        return out
    }
    func part(_ a: Int, _ b: Int) -> AttributedString { var s = AttributedString(); s.text = Array(text[a..<b]); s.parts = cut(a, b); return s }
    mutating func join() {
        var out: [Piece2] = []
        for p in parts where p.count > 0 { if let l = out.last, l.attributes == p.attributes { out[out.count - 1].count += p.count } else { out.append(p) } }
        parts = out
    }
    mutating func replace(_ a: Int, _ b: Int, _ s: AttributedString) {
        let before = cut(0, a), after = cut(b, text.count)
        text.replaceSubrange(a..<b, with: s.text); parts = before + s.parts + after; join()
    }
    mutating func change(_ a: Int, _ b: Int, _ f: (inout AttributeContainer) -> Void) {
        let before = cut(0, a), after = cut(b, text.count)
        parts = before + cut(a, b).map { var p = $0; f(&p.attributes); return p } + after; join()
    }
    func common<K: AttributedStringKey>(_ a: Int, _ b: Int, _: K.Type) -> K.Value? {
        let all = cut(a, b)
        guard let v = all.first?.attributes[K.self], all.allSatisfy({ $0.attributes[K.self] == v }) else { return nil }
        return v
    }
    public var startIndex: Index { Index(n: 0) }
    public var endIndex: Index { Index(n: text.count) }
    public var runs: Runs { Runs(base: self, low: 0, high: text.count) }
    public var characters: CharacterView {
        get { CharacterView(base: self, low: 0, high: text.count) }
        _modify { var v = CharacterView(base: self, low: 0, high: text.count); self = AttributedString(); defer { self = v.base.part(v.low, v.high) }; yield &v }
    }
    public var unicodeScalars: UnicodeScalarView { UnicodeScalarView(scalars: Array(plain.unicodeScalars)) }
    public struct UnicodeScalarView: Sequence { var scalars: [Unicode.Scalar]; public func makeIterator() -> IndexingIterator<[Unicode.Scalar]> { scalars.makeIterator() } }
    public subscript<K>(_: K.Type) -> K.Value? where K: AttributedStringKey {
        get { common(0, text.count, K.self) }
        set { change(0, text.count) { $0[K.self] = newValue } }
    }
    public subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> K.Value? where K: AttributedStringKey {
        get { self[K.self] }
        set { self[K.self] = newValue }
    }
    public subscript<R>(bounds: R) -> AttributedSubstring where R: RangeExpression, R.Bound == Index {
        get { let r = bounds.relative(to: characters); return AttributedSubstring(base: self, low: r.lowerBound.n, high: r.upperBound.n) }
        _modify {
            let r = bounds.relative(to: characters)
            var s = AttributedSubstring(base: self, low: r.lowerBound.n, high: r.upperBound.n)
            self = AttributedString()
            defer { self = s.base }
            yield &s
        }
        set { let r = bounds.relative(to: characters); replace(r.lowerBound.n, r.upperBound.n, AttributedString(newValue)) }
    }
    public mutating func setAttributes(_ attributes: AttributeContainer) { change(0, text.count) { $0 = attributes } }
    public mutating func mergeAttributes(_ attributes: AttributeContainer, mergePolicy: AttributeMergePolicy = .keepNew) { change(0, text.count) { $0.merge(attributes, mergePolicy: mergePolicy) } }
    public mutating func replaceAttributes(_ attributes: AttributeContainer, with others: AttributeContainer) {
        change(0, text.count) { c in
            guard attributes.all.allSatisfy({ c.all[$0.key] == $0.value }) else { return }
            for k in attributes.all.keys { c.all[k] = nil }
            c.merge(others)
        }
    }
    public mutating func append<S>(_ s: S) where S: AttributedStringProtocol { replace(text.count, text.count, s.whole) }
    public mutating func insert<S>(_ s: S, at index: Index) where S: AttributedStringProtocol { replace(index.n, index.n, s.whole) }
    public mutating func removeSubrange<R>(_ range: R) where R: RangeExpression, R.Bound == Index { let r = range.relative(to: characters); replace(r.lowerBound.n, r.upperBound.n, AttributedString()) }
    public mutating func replaceSubrange<R, S>(_ range: R, with s: S) where R: RangeExpression, S: AttributedStringProtocol, R.Bound == Index { let r = range.relative(to: characters); replace(r.lowerBound.n, r.upperBound.n, s.whole) }
    public static func + (a: AttributedString, b: AttributedString) -> AttributedString { var s = a; s.append(b); return s }
    public static func + <T>(a: AttributedString, b: T) -> AttributedString where T: AttributedStringProtocol { var s = a; s.append(b); return s }
    public static func += (a: inout AttributedString, b: AttributedString) { a.append(b) }
    public static func += <T>(a: inout AttributedString, b: T) where T: AttributedStringProtocol { a.append(b) }
    public static func == (a: AttributedString, b: AttributedString) -> Bool { a.text == b.text && a.parts == b.parts }
    public func hash(into h: inout Hasher) { h.combine(text); h.combine(parts) }
    public typealias StringLiteralType = String
    public typealias ExtendedGraphemeClusterLiteralType = String
    public typealias UnicodeScalarLiteralType = String

    public struct CharacterView: BidirectionalCollection, RangeReplaceableCollection {
        var base: AttributedString, low: Int, high: Int
        init(base: AttributedString, low: Int, high: Int) { self.base = base; self.low = low; self.high = high }
        public init() { base = AttributedString(); low = 0; high = 0 }
        public typealias Element = Character
        public typealias Index = AttributedString.Index
        public var startIndex: Index { Index(n: low) }
        public var endIndex: Index { Index(n: high) }
        public func index(before i: Index) -> Index { Index(n: i.n - 1) }
        public func index(after i: Index) -> Index { Index(n: i.n + 1) }
        public func index(_ i: Index, offsetBy distance: Int) -> Index { Index(n: i.n + distance) }
        public func distance(from a: Index, to b: Index) -> Int { b.n - a.n }
        @usableFromInline func _index(_ i: Index, offsetBy distance: Int) -> Index { Index(n: i.n + distance) }
        @usableFromInline func _distance(from a: Index, to b: Index) -> Int { b.n - a.n }
        public subscript(i: Index) -> Character {
            get { base.text[i.n] }
            set { base.text[i.n] = newValue }
        }
        public mutating func replaceSubrange<C>(_ r: Range<Index>, with new: C) where C: Collection, C.Element == Character {
            let a = base.cut(Swift.max(0, r.lowerBound.n - 1), Swift.min(base.text.count, r.lowerBound.n + 1)).first?.attributes ?? AttributeContainer()
            base.replace(r.lowerBound.n, r.upperBound.n, AttributedString(String(new), attributes: a))
            high += new.count - (r.upperBound.n - r.lowerBound.n)
        }
    }
    public struct Runs: BidirectionalCollection, Equatable, CustomStringConvertible {
        var base: AttributedString, low: Int, high: Int
        public struct Index: Comparable {
            var i: Int
            public static func == (a: Index, b: Index) -> Bool { a.i == b.i }
            public static func < (a: Index, b: Index) -> Bool { a.i < b.i }
        }
        @dynamicMemberLookup public struct Run: Equatable, CustomStringConvertible {
            var low: Int, high: Int
            public var attributes: AttributeContainer
            public var range: Range<AttributedString.Index> { AttributedString.Index(n: low) ..< AttributedString.Index(n: high) }
            public subscript<K>(_: K.Type) -> K.Value? where K: AttributedStringKey { attributes[K.self] }
            public subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> K.Value? where K: AttributedStringKey { attributes[K.self] }
            public var description: String { "\(low)..<\(high) \(attributes)" }
        }
        public typealias Element = Run
        public var startIndex: Index { Index(i: 0) }
        public var endIndex: Index { Index(i: base.cut(low, high).count) }
        public func index(before i: Index) -> Index { Index(i: i.i - 1) }
        public func index(after i: Index) -> Index { Index(i: i.i + 1) }
        public subscript(position: Index) -> Run {
            var at = low
            let all = base.cut(low, high)
            for p in all[..<position.i] { at += p.count }
            return Run(low: at, high: at + all[position.i].count, attributes: all[position.i].attributes)
        }
        public subscript(position: AttributedString.Index) -> Run { first { $0.low <= position.n && position.n < $0.high }! }
        public static func == (a: Runs, b: Runs) -> Bool { a.base == b.base && a.low == b.low && a.high == b.high }
        public var description: String { map { $0.description }.joined(separator: "\n") }
    }
}
func Foundation_markdown(_ s: String) -> AttributedString { markdown(s) }

@F @dynamicMemberLookup public struct AttributedSubstring: AttributedStringProtocol {
    public private(set) var base: AttributedString
    var low: Int, high: Int
    init(base: AttributedString, low: Int, high: Int) { self.base = base; self.low = low; self.high = high }
    public init() { base = AttributedString(); low = 0; high = 0 }
    public var startIndex: AttributedString.Index { .init(n: low) }
    public var endIndex: AttributedString.Index { .init(n: high) }
    public var runs: AttributedString.Runs { .init(base: base, low: low, high: high) }
    public var characters: AttributedString.CharacterView { .init(base: base, low: low, high: high) }
    public subscript<K>(_: K.Type) -> K.Value? where K: AttributedStringKey {
        get { base.common(low, high, K.self) }
        set { base.change(low, high) { $0[K.self] = newValue } }
    }
    public subscript<K>(dynamicMember keyPath: KeyPath<AttributeDynamicLookup, K>) -> K.Value? where K: AttributedStringKey {
        get { self[K.self] }
        set { self[K.self] = newValue }
    }
    public subscript<R>(bounds: R) -> AttributedSubstring where R: RangeExpression, R.Bound == AttributedString.Index {
        let r = bounds.relative(to: characters); return AttributedSubstring(base: base, low: r.lowerBound.n, high: r.upperBound.n)
    }
    public mutating func setAttributes(_ attributes: AttributeContainer) { base.change(low, high) { $0 = attributes } }
    public mutating func mergeAttributes(_ attributes: AttributeContainer, mergePolicy: AttributedString.AttributeMergePolicy = .keepNew) { base.change(low, high) { $0.merge(attributes, mergePolicy: mergePolicy) } }
    public static func == (a: AttributedSubstring, b: AttributedSubstring) -> Bool { a.whole == b.whole }
    public func hash(into h: inout Hasher) { h.combine(whole) }
}
@F extension String { public init(_characters characters: AttributedString.CharacterView) { self = String(characters.base.text[characters.low..<characters.high]) } }
@F extension Range where Bound == AttributedString.Index {
    public init?<S>(_ range: NSRange, in s: S) where S: AttributedStringProtocol {
        let u = s.whole.plain.utf16
        guard let a = u.index(u.startIndex, offsetBy: Int(range.location), limitedBy: u.endIndex), let b = u.index(a, offsetBy: Int(range.length), limitedBy: u.endIndex),
              let l = AttributedString.Index(a, within: s), let h = AttributedString.Index(b, within: s) else { return nil }
        self = l..<h
    }
    public init?<R, S>(_ range: R, in s: S) where R: RangeExpression, S: AttributedStringProtocol, R.Bound == String.Index {
        let r = range.relative(to: s.whole.plain)
        guard let l = AttributedString.Index(r.lowerBound, within: s), let h = AttributedString.Index(r.upperBound, within: s) else { return nil }
        self = l..<h
    }
}
@F extension String { public init(_ characters: Slice<AttributedString.CharacterView>) { self = String(Array(characters)) } }

/// Inline Markdown: **bold**, *italic*, `code`, ~~struck~~ and [text](address).
func markdown(_ s: String) -> AttributedString {
    var out = AttributedString(), plain = "", intent: InlinePresentationIntent = []
    let c = Array(s)
    var i = 0
    func find(_ end: [Character], from: Int) -> Int? {
        var k = from
        while k + end.count <= c.count { if Array(c[k..<k + end.count]) == end { return k }; k += 1 }
        return nil
    }
    func flush() {
        guard !plain.isEmpty else { return }
        var a = AttributeContainer()
        if !intent.isEmpty { a[AttributeScopes.FoundationAttributes.InlinePresentationIntentAttribute.self] = intent }
        out.append(AttributedString(plain, attributes: a)); plain = ""
    }
    while i < c.count {
        if c[i] == "\\", i + 1 < c.count, "\\`*_{}[]()#+-.!~".contains(c[i + 1]) { plain.append(c[i + 1]); i += 2; continue }
        if c[i] == "`", let e = find(["`"], from: i + 1) {
            flush(); intent.insert(.code); plain = String(c[(i + 1)..<e]); flush(); intent.remove(.code); i = e + 1; continue
        }
        if c[i] == "[", let m = find(["]", "("], from: i + 1), let e = find([")"], from: m + 2), let u = URL(string: String(c[(m + 2)..<e])) {
            flush()
            var t = markdown(String(c[(i + 1)..<m]))
            t[AttributeScopes.FoundationAttributes.LinkAttribute.self] = u
            out.append(t); i = e + 1; continue
        }
        var done = false
        for (mark, kind) in [(["*", "*"], InlinePresentationIntent.stronglyEmphasized), (["_", "_"], .stronglyEmphasized), (["~", "~"], .strikethrough), (["*"], .emphasized), (["_"], .emphasized)] as [([Character], InlinePresentationIntent)] where i + mark.count <= c.count && Array(c[i..<i + mark.count]) == mark {
            if intent.contains(kind) { flush(); intent.remove(kind); i += mark.count; done = true; break }
            let inWord = mark[0] == "_" && i > 0 && (c[i - 1].isLetter || c[i - 1].isNumber)
            if !inWord, i + mark.count < c.count, !c[i + mark.count].isWhitespace, find(mark, from: i + mark.count + 1) != nil { flush(); intent.insert(kind); i += mark.count; done = true; break }
        }
        if !done { plain.append(c[i]); i += 1 }
    }
    flush()
    return out
}
