import Foundation
import Swift

@F public protocol FormatStyle: Decodable, Encodable, Hashable {
    associatedtype FormatInput
    associatedtype FormatOutput
    func format(_ value: FormatInput) -> FormatOutput
    func locale(_ locale: Locale) -> Self
}
@F extension FormatStyle { public func locale(_ locale: Locale) -> Self { self } }
@F public protocol ParseStrategy: Decodable, Encodable, Hashable {
    associatedtype ParseInput
    associatedtype ParseOutput
    func parse(_ value: ParseInput) throws -> ParseOutput
}
@F public protocol ParseableFormatStyle: FormatStyle {
    associatedtype Strategy: ParseStrategy where Strategy.ParseInput == FormatOutput, Strategy.ParseOutput == FormatInput
    var parseStrategy: Strategy { get }
}
@F public struct StringStyle: FormatStyle {
    public init() {}
    public func format(_ value: String) -> String { value }
}
struct ParseError: LocalizedError {
    let text: String
    var errorDescription: String? { "Cannot parse \(text)." }
    var failureReason: String? { nil }
    var recoverySuggestion: String? { nil }
    var helpAnchor: String? { nil }
}

// MARK: numbers

@F public enum NumberFormatStyleConfiguration {
    public struct Grouping: Codable, Hashable {
        var on: Bool
        public static var automatic: Grouping { Grouping(on: true) }
        public static var never: Grouping { Grouping(on: false) }
    }
    public struct Precision: Codable, Hashable {
        var p: NumberShape.Digits
        public static func significantDigits<R>(_ limits: R) -> Precision where R: RangeExpression, R.Bound == Int { let r = bounds(limits); return Precision(p: .init(sigMin: r.0, sigMax: r.1)) }
        public static func significantDigits(_ digits: Int) -> Precision { Precision(p: .init(sigMin: digits, sigMax: digits)) }
        public static func integerAndFractionLength<R1, R2>(integerLimits: R1, fractionLimits: R2) -> Precision where R1: RangeExpression, R2: RangeExpression, R1.Bound == Int, R2.Bound == Int {
            let i = bounds(integerLimits), f = bounds(fractionLimits)
            return Precision(p: .init(intMin: i.0, fracMin: f.0, fracMax: f.1))
        }
        public static func integerAndFractionLength(integer: Int, fraction: Int) -> Precision { Precision(p: .init(intMin: integer, fracMin: fraction, fracMax: fraction)) }
        public static func integerLength<R>(_ limits: R) -> Precision where R: RangeExpression, R.Bound == Int { Precision(p: .init(intMin: bounds(limits).0)) }
        public static func integerLength(_ length: Int) -> Precision { Precision(p: .init(intMin: length)) }
        public static func fractionLength<R>(_ limits: R) -> Precision where R: RangeExpression, R.Bound == Int { let f = bounds(limits); return Precision(p: .init(fracMin: f.0, fracMax: f.1)) }
        public static func fractionLength(_ length: Int) -> Precision { Precision(p: .init(fracMin: length, fracMax: length)) }
        static func bounds<R: RangeExpression>(_ r: R) -> (Int, Int) where R.Bound == Int { let x = r.relative(to: 0..<41); return (Swift.max(0, x.lowerBound), Swift.max(x.lowerBound, Swift.min(40, x.upperBound - 1))) }
    }
    public struct SignDisplayStrategy: Codable, Hashable {
        var kind: Int
        public static var automatic: SignDisplayStrategy { .init(kind: 0) }
        public static var never: SignDisplayStrategy { .init(kind: 1) }
        public static func always(includingZero: Bool = true) -> SignDisplayStrategy { .init(kind: includingZero ? 2 : 3) }
    }
    public struct DecimalSeparatorDisplayStrategy: Codable, Hashable {
        var always: Bool
        public static var automatic: DecimalSeparatorDisplayStrategy { .init(always: false) }
        public static var always: DecimalSeparatorDisplayStrategy { .init(always: true) }
    }
    public struct Notation: Codable, Hashable {
        var kind: Int
        public static var automatic: Notation { .init(kind: 0) }
        public static var scientific: Notation { .init(kind: 1) }
        public static var compactName: Notation { .init(kind: 2) }
    }
    public typealias RoundingRule = FloatingPointRoundingRule
}
@F public enum CurrencyFormatStyleConfiguration {
    public typealias Grouping = NumberFormatStyleConfiguration.Grouping
    public typealias Precision = NumberFormatStyleConfiguration.Precision
    public struct Presentation: Codable, Hashable {
        var kind: Int
        public static var standard: Presentation { .init(kind: 0) }
        public static var narrow: Presentation { .init(kind: 0) }
        public static var isoCode: Presentation { .init(kind: 1) }
        public static var fullName: Presentation { .init(kind: 1) }
    }
}

struct NumberShape: Codable, Hashable {
    struct Digits: Codable, Hashable { var sigMin: Int?, sigMax: Int?, intMin: Int?, fracMin: Int?, fracMax: Int? }
    enum Unit: Codable, Hashable { case none, percent, currency(String, Int) }
    var digits = Digits()
    var grouping = true
    var sign = 0
    var dot = false
    var notation = 0
    var scale = 1.0
    var step: Double?
    var rule = 0
    var unit = Unit.none
    var locale: Locale

    static func number(_ r: FloatingPointRoundingRule) -> Int {
        switch r { case .up: return 1; case .down: return 2; case .towardZero: return 3; case .awayFromZero: return 4; case .toNearestOrAwayFromZero: return 5; default: return 0 }
    }
    var rounding: FloatingPointRoundingRule { [.toNearestOrEven, .up, .down, .towardZero, .awayFromZero, .toNearestOrAwayFromZero][rule] }

    func text(_ input: Double, whole: Bool) -> String {
        if input.isNaN { return "NaN" }
        var v = input * scale, suffix = "", fracMin = digits.fracMin ?? 0, fracMax = digits.fracMax ?? (whole ? 0 : 6)
        if case .percent = unit { if !whole { v *= 100; if digits.fracMax == nil { fracMax = 6 } } }
        if case .currency(let c, _) = unit, digits.fracMax == nil { let n = ["JPY", "KRW", "VND"].contains(c) ? 0 : 2; fracMin = n; fracMax = n }
        if v.isInfinite { return v < 0 ? "-∞" : "∞" }
        if notation == 2 {
            for (limit, name) in [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")] where abs(v) >= limit {
                v /= limit; suffix = name
                break
            }
            if digits.fracMax == nil { fracMax = abs(v) < 10 ? 1 : 0; fracMin = 0 }
        }
        var exponent: Int?
        if notation == 1, v != 0 {
            var e = 0
            while abs(v) >= 10 { v /= 10; e += 1 }
            while abs(v) < 1 { v *= 10; e -= 1 }
            exponent = e
        }
        if let s = step, s > 0 { v = (v / s).rounded(rounding) * s }
        if let m = digits.sigMax, v != 0 {
            var e = 0, x = abs(v)
            while x >= 10 { x /= 10; e += 1 }
            while x < 1 { x *= 10; e -= 1 }
            fracMax = Swift.max(0, m - 1 - e); fracMin = Swift.max(0, (digits.sigMin ?? 1) - 1 - e)
        }
        fracMax = Swift.min(15, Swift.max(fracMax, fracMin))
        if rule != 0, step == nil { var p = 1.0; for _ in 0..<fracMax { p *= 10 }; let r = (v * p).rounded(rounding) / p; if r.isFinite { v = r } }
        var parts = String(format: "%.\(fracMax)f", arguments: [abs(v)]).split(separator: ".", omittingEmptySubsequences: false).map(String.init)
        var frac = parts.count > 1 ? parts[1] : ""
        while frac.count > fracMin, frac.last == "0" { frac.removeLast() }
        while parts[0].count < (digits.intMin ?? 1) { parts[0] = "0" + parts[0] }
        if digits.intMin == 0, parts[0] == "0", !frac.isEmpty { parts[0] = "" }
        let zero = !(parts[0] + frac).contains { $0 != "0" }
        var out = ""
        let sep = locale.groupingSeparator ?? ","
        for (i, c) in parts[0].enumerated() {
            if grouping, i > 0, (parts[0].count - i) % 3 == 0 { out += sep }
            out.append(c)
        }
        if !frac.isEmpty || dot { out += (locale.decimalSeparator ?? ".") + frac }
        if let e = exponent { out += "E\(e)" }
        out += suffix
        let german = ["de", "fr", "es", "it", "ru", "pl", "cs", "sv", "fi", "nb", "da", "uk"].contains(locale.languageCode ?? "en")
        switch unit {
        case .none: break
        case .percent: out += german ? "\u{a0}%" : "%"
        case .currency(let c, let p):
            let s = p == 1 ? c : ["USD": "$", "EUR": "€", "GBP": "£", "JPY": "¥"][c] ?? c
            out = german ? "\(out)\u{a0}\(s)" : s.count > 1 ? "\(s)\u{a0}\(out)" : s + out
        }
        if v < 0, !zero, sign != 1 { return "-" + out }
        return (sign == 2 || sign == 3 && !zero) && v >= 0 ? "+" + out : out
    }
    func value(_ s: String) throws -> Double {
        var t = ""
        let dot = locale.decimalSeparator ?? "."
        for c in s where c.isNumber || String(c) == dot || c == "-" || c == "E" { t += String(c) == dot ? "." : String(c) }
        guard let v = Double(t) else { throw ParseError(text: s) }
        if case .percent = unit { return v / 100 / scale }
        return v / scale
    }
}

@F public struct IntegerFormatStyle<Value>: Codable, Hashable where Value: BinaryInteger {
    var shape: NumberShape
    public var locale: Locale { get { shape.locale } set { shape.locale = newValue } }
    public init(locale: Locale = .autoupdatingCurrent) { shape = NumberShape(locale: locale) }
    func with(_ f: (inout NumberShape) -> Void) -> Self { var s = self; f(&s.shape); return s }
    public func grouping(_ group: NumberFormatStyleConfiguration.Grouping) -> Self { with { $0.grouping = group.on } }
    public func precision(_ p: NumberFormatStyleConfiguration.Precision) -> Self { with { $0.digits = p.p } }
    public func sign(strategy: NumberFormatStyleConfiguration.SignDisplayStrategy) -> Self { with { $0.sign = strategy.kind } }
    public func decimalSeparator(strategy: NumberFormatStyleConfiguration.DecimalSeparatorDisplayStrategy) -> Self { with { $0.dot = strategy.always } }
    public func rounded(rule: FloatingPointRoundingRule = .toNearestOrEven, increment: Int? = nil) -> Self { with { $0.rule = NumberShape.number(rule); $0.step = increment.map { Double($0) } } }
    public func scale(_ multiplicand: Double) -> Self { with { $0.scale = multiplicand } }
    public func notation(_ n: NumberFormatStyleConfiguration.Notation) -> Self { with { $0.notation = n.kind } }

    public struct Percent: Codable, Hashable {
        var shape: NumberShape
        public var locale: Locale { get { shape.locale } set { shape.locale = newValue } }
        public init(locale: Locale = .autoupdatingCurrent) { shape = NumberShape(unit: .percent, locale: locale) }
        func with(_ f: (inout NumberShape) -> Void) -> Self { var s = self; f(&s.shape); return s }
        public func grouping(_ group: NumberFormatStyleConfiguration.Grouping) -> Self { with { $0.grouping = group.on } }
        public func precision(_ p: NumberFormatStyleConfiguration.Precision) -> Self { with { $0.digits = p.p } }
        public func sign(strategy: NumberFormatStyleConfiguration.SignDisplayStrategy) -> Self { with { $0.sign = strategy.kind } }
        public func rounded(rule: FloatingPointRoundingRule = .toNearestOrEven, increment: Int? = nil) -> Self { with { $0.rule = NumberShape.number(rule); $0.step = increment.map { Double($0) } } }
        public func scale(_ multiplicand: Double) -> Self { with { $0.scale = multiplicand } }
    }
    public struct Currency: Codable, Hashable {
        var shape: NumberShape
        public let currencyCode: String
        public init(code: String, locale: Locale = .autoupdatingCurrent) { currencyCode = code; shape = NumberShape(unit: .currency(code, 0), locale: locale) }
        func with(_ f: (inout NumberShape) -> Void) -> Self { var s = self; f(&s.shape); return s }
        public func grouping(_ group: NumberFormatStyleConfiguration.Grouping) -> Self { with { $0.grouping = group.on } }
        public func precision(_ p: NumberFormatStyleConfiguration.Precision) -> Self { with { $0.digits = p.p } }
        public func presentation(_ p: CurrencyFormatStyleConfiguration.Presentation) -> Self { let c = currencyCode; return with { $0.unit = .currency(c, p.kind) } }
    }
}
@F extension IntegerFormatStyle: FormatStyle {
    public func format(_ value: Value) -> String { shape.text(Double(value), whole: true) }
    public func locale(_ locale: Locale) -> Self { with { $0.locale = locale } }
}
@F extension IntegerFormatStyle.Percent: FormatStyle {
    public func format(_ value: Value) -> String { shape.text(Double(value), whole: true) }
    public func locale(_ locale: Locale) -> Self { with { $0.locale = locale } }
}
@F extension IntegerFormatStyle.Currency: FormatStyle {
    public func format(_ value: Value) -> String { shape.text(Double(value), whole: true) }
    public func locale(_ locale: Locale) -> Self { with { $0.locale = locale } }
}
@F public struct IntegerParseStrategy<Format>: Codable, Hashable where Format: FormatStyle, Format.FormatInput: BinaryInteger {
    public var formatStyle: Format
    public var lenient: Bool
    var shape: NumberShape
    init(_ f: Format, _ s: NumberShape, _ l: Bool) { formatStyle = f; shape = s; lenient = l }
}
@F extension IntegerParseStrategy: ParseStrategy {
    public func parse(_ value: String) throws -> Format.FormatInput {
        var s = shape
        if case .percent = s.unit { s.unit = .none }
        guard let v = Format.FormatInput(exactly: try s.value(value).rounded()) else { throw ParseError(text: value) }
        return v
    }
}
@F extension IntegerParseStrategy where Format == IntegerFormatStyle<Int> {
    public init(format: Format, lenient: Bool = true) { self.init(format, format.shape, lenient) }
}
@F extension IntegerFormatStyle: ParseableFormatStyle { public var parseStrategy: IntegerParseStrategy<Self> { IntegerParseStrategy(self, shape, true) } }
@F extension IntegerFormatStyle.Percent: ParseableFormatStyle { public var parseStrategy: IntegerParseStrategy<Self> { IntegerParseStrategy(self, shape, true) } }
@F extension IntegerFormatStyle.Currency: ParseableFormatStyle { public var parseStrategy: IntegerParseStrategy<Self> { IntegerParseStrategy(self, shape, true) } }

@F public struct FloatingPointFormatStyle<Value>: Codable, Hashable where Value: BinaryFloatingPoint {
    var shape: NumberShape
    public var locale: Locale { get { shape.locale } set { shape.locale = newValue } }
    public init(locale: Locale = .autoupdatingCurrent) { shape = NumberShape(locale: locale) }
    func with(_ f: (inout NumberShape) -> Void) -> Self { var s = self; f(&s.shape); return s }
    public func grouping(_ group: NumberFormatStyleConfiguration.Grouping) -> Self { with { $0.grouping = group.on } }
    public func precision(_ p: NumberFormatStyleConfiguration.Precision) -> Self { with { $0.digits = p.p } }
    public func sign(strategy: NumberFormatStyleConfiguration.SignDisplayStrategy) -> Self { with { $0.sign = strategy.kind } }
    public func decimalSeparator(strategy: NumberFormatStyleConfiguration.DecimalSeparatorDisplayStrategy) -> Self { with { $0.dot = strategy.always } }
    public func rounded(rule: FloatingPointRoundingRule = .toNearestOrEven, increment: Double? = nil) -> Self { with { $0.rule = NumberShape.number(rule); $0.step = increment } }
    public func scale(_ multiplicand: Double) -> Self { with { $0.scale = multiplicand } }
    public func notation(_ n: NumberFormatStyleConfiguration.Notation) -> Self { with { $0.notation = n.kind } }

    public struct Percent: Codable, Hashable {
        var shape: NumberShape
        public var locale: Locale { get { shape.locale } set { shape.locale = newValue } }
        public init(locale: Locale = .autoupdatingCurrent) { shape = NumberShape(unit: .percent, locale: locale) }
        func with(_ f: (inout NumberShape) -> Void) -> Self { var s = self; f(&s.shape); return s }
        public func grouping(_ group: NumberFormatStyleConfiguration.Grouping) -> Self { with { $0.grouping = group.on } }
        public func precision(_ p: NumberFormatStyleConfiguration.Precision) -> Self { with { $0.digits = p.p } }
        public func sign(strategy: NumberFormatStyleConfiguration.SignDisplayStrategy) -> Self { with { $0.sign = strategy.kind } }
        public func rounded(rule: FloatingPointRoundingRule = .toNearestOrEven, increment: Double? = nil) -> Self { with { $0.rule = NumberShape.number(rule); $0.step = increment } }
        public func scale(_ multiplicand: Double) -> Self { with { $0.scale = multiplicand } }
    }
    public struct Currency: Codable, Hashable {
        var shape: NumberShape
        public let currencyCode: String
        public init(code: String, locale: Locale = .autoupdatingCurrent) { currencyCode = code; shape = NumberShape(unit: .currency(code, 0), locale: locale) }
        func with(_ f: (inout NumberShape) -> Void) -> Self { var s = self; f(&s.shape); return s }
        public func grouping(_ group: NumberFormatStyleConfiguration.Grouping) -> Self { with { $0.grouping = group.on } }
        public func precision(_ p: NumberFormatStyleConfiguration.Precision) -> Self { with { $0.digits = p.p } }
        public func presentation(_ p: CurrencyFormatStyleConfiguration.Presentation) -> Self { let c = currencyCode; return with { $0.unit = .currency(c, p.kind) } }
    }
}
@F extension FloatingPointFormatStyle: FormatStyle {
    public func format(_ value: Value) -> String { shape.text(Double(value), whole: false) }
    public func locale(_ locale: Locale) -> Self { with { $0.locale = locale } }
}
@F extension FloatingPointFormatStyle.Percent: FormatStyle {
    public func format(_ value: Value) -> String { shape.text(Double(value), whole: false) }
    public func locale(_ locale: Locale) -> Self { with { $0.locale = locale } }
}
@F extension FloatingPointFormatStyle.Currency: FormatStyle {
    public func format(_ value: Value) -> String { shape.text(Double(value), whole: false) }
    public func locale(_ locale: Locale) -> Self { with { $0.locale = locale } }
}
@F public struct FloatingPointParseStrategy<Format>: Codable, Hashable where Format: FormatStyle, Format.FormatInput: BinaryFloatingPoint {
    public var formatStyle: Format
    public var lenient: Bool
    var shape: NumberShape
    init(_ f: Format, _ s: NumberShape, _ l: Bool) { formatStyle = f; shape = s; lenient = l }
}
@F extension FloatingPointParseStrategy: ParseStrategy {
    public func parse(_ value: String) throws -> Format.FormatInput { Format.FormatInput(try shape.value(value)) }
}
@F extension FloatingPointFormatStyle: ParseableFormatStyle { public var parseStrategy: FloatingPointParseStrategy<Self> { FloatingPointParseStrategy(self, shape, true) } }
@F extension FloatingPointFormatStyle.Percent: ParseableFormatStyle { public var parseStrategy: FloatingPointParseStrategy<Self> { FloatingPointParseStrategy(self, shape, true) } }
@F extension FloatingPointFormatStyle.Currency: ParseableFormatStyle { public var parseStrategy: FloatingPointParseStrategy<Self> { FloatingPointParseStrategy(self, shape, true) } }

@F extension BinaryInteger {
    public func formatted() -> String { IntegerFormatStyle<Self>().format(self) }
    public func formatted<S>(_ format: S) -> S.FormatOutput where Self == S.FormatInput, S: FormatStyle { format.format(self) }
    public func formatted<S>(_ format: S) -> S.FormatOutput where S: FormatStyle, S.FormatInput: BinaryInteger { format.format(S.FormatInput(self)) }
}
@F extension BinaryFloatingPoint {
    public func formatted() -> String { FloatingPointFormatStyle<Self>().format(self) }
    public func formatted<S>(_ format: S) -> S.FormatOutput where Self == S.FormatInput, S: FormatStyle { format.format(self) }
    public func formatted<S>(_ format: S) -> S.FormatOutput where S: FormatStyle, S.FormatInput: BinaryFloatingPoint { format.format(S.FormatInput(self)) }
}
@F extension BinaryInteger {
    public init<S>(_ value: S.ParseInput, strategy: S) throws where S: ParseStrategy, S.ParseOutput == Self { self = try strategy.parse(value) }
    public init<S>(_ value: String, format: S, lenient: Bool = true) throws where S: ParseableFormatStyle, S.FormatInput == Self, S.FormatOutput == String { self = try format.parseStrategy.parse(value) }
}
@F extension BinaryFloatingPoint {
    public init<S>(_ value: S.ParseInput, strategy: S) throws where S: ParseStrategy, S.ParseOutput == Self { self = try strategy.parse(value) }
    public init<S>(_ value: String, format: S, lenient: Bool = true) throws where S: ParseableFormatStyle, S.FormatInput == Self, S.FormatOutput == String { self = try format.parseStrategy.parse(value) }
}
//@EACH Int Int8 Int16 Int32 Int64 UInt UInt8 UInt16 UInt32 UInt64
@F extension FormatStyle where Self == IntegerFormatStyle<@T> { public static var number: Self { Self() } }
@F extension FormatStyle where Self == IntegerFormatStyle<@T>.Percent { public static var percent: Self { Self() } }
//@END
@F extension FormatStyle {
    public static func currency<Value>(code: String) -> Self where Self == IntegerFormatStyle<Value>.Currency, Value: BinaryInteger { Self(code: code) }
    public static func currency<Value>(code: String) -> Self where Self == FloatingPointFormatStyle<Value>.Currency, Value: BinaryFloatingPoint { Self(code: code) }
}
//@EACH Double Float
@F extension FormatStyle where Self == FloatingPointFormatStyle<@T> { public static var number: Self { Self() } }
@F extension FormatStyle where Self == FloatingPointFormatStyle<@T>.Percent { public static var percent: Self { Self() } }
//@END

// MARK: sizes of files

@F public struct ByteCountFormatStyle: FormatStyle {
    public enum Style: Int, Codable, Hashable { case file = 0, memory, decimal, binary }
    public struct Units: OptionSet, Codable, Hashable {
        public var rawValue: UInt
        public init(rawValue: UInt) { self.rawValue = rawValue == 0 ? 0xFFFF : rawValue }
        public static var bytes: Units { Units(rawValue: 1) }
        public static var kb: Units { Units(rawValue: 2) }
        public static var mb: Units { Units(rawValue: 4) }
        public static var gb: Units { Units(rawValue: 8) }
        public static var tb: Units { Units(rawValue: 16) }
        public static var pb: Units { Units(rawValue: 32) }
        public static var eb: Units { Units(rawValue: 64) }
        public static var zb: Units { Units(rawValue: 128) }
        public static var ybOrHigher: Units { Units(rawValue: 0xFF00) }
        public static var all: Units { Units(rawValue: 0xFFFF) }
        public static var `default`: Units { Units(rawValue: 0xFFFF) }
    }
    public var style: Style
    public var allowedUnits: Units
    public var spellsOutZero: Bool
    public var includesActualByteCount: Bool
    public var locale: Locale
    public init(style: Style = .file, allowedUnits: Units = .all, spellsOutZero: Bool = true, includesActualByteCount: Bool = false, locale: Locale = .autoupdatingCurrent) {
        self.style = style; self.allowedUnits = allowedUnits; self.spellsOutZero = spellsOutZero; self.includesActualByteCount = includesActualByteCount; self.locale = locale
    }
    var pair: (Int64) -> (String, String) {
        { value in
            let base = self.style == .file || self.style == .decimal ? 1000.0 : 1024.0
            let names = ["byte", "kB", "MB", "GB", "TB", "PB", "EB"]
            var i = 0, v = abs(Double(value))
            while i < 6, v >= base || !self.allowedUnits.contains(Units(rawValue: 1 << UInt(i))) {
                if !(0..<7).contains(where: { $0 > i && self.allowedUnits.contains(Units(rawValue: 1 << UInt($0))) }) { break }
                v /= base; i += 1
            }
            let digits = i == 0 ? 0 : i == 1 ? 0 : i == 2 ? 1 : 2
            var s = NumberShape(locale: self.locale)
            s.digits = .init(fracMin: 0, fracMax: digits)
            let n = self.spellsOutZero && value == 0 ? "Zero" : (value < 0 ? "-" : "") + s.text(v, whole: false)
            return (n, i == 0 ? (value == 1 || value == -1 ? "byte" : value == 0 && self.spellsOutZero && self.allowedUnits.contains(.kb) ? "kB" : "bytes") : names[i])
        }
    }
    public func format(_ value: Int64) -> String {
        let p = pair(value)
        var out = "\(p.0) \(p.1)"
        if includesActualByteCount, p.1 != "bytes", p.1 != "byte" { out += " (\(NumberShape(locale: locale).text(Double(value), whole: true)) bytes)" }
        return out
    }
    public func locale(_ locale: Locale) -> Self { var s = self; s.locale = locale; return s }
    public var attributed: Attributed { Attributed(base: self) }
    public struct Attributed: FormatStyle {
        var base: ByteCountFormatStyle
        public func format(_ value: Int64) -> AttributedString {
            typealias B = AttributeScopes.FoundationAttributes.ByteCountAttribute
            let p = base.pair(value)
            var v = AttributeContainer(), u = AttributeContainer()
            v[B.self] = .value
            let units: [String: B.Unit] = ["kB": .kb, "MB": .mb, "GB": .gb, "TB": .tb, "PB": .pb, "EB": .eb]
            u[B.self] = .unit(units[p.1] ?? .byte)
            return AttributedString(p.0, attributes: v) + AttributedString(" ") + AttributedString(p.1, attributes: u)
        }
        public func locale(_ locale: Locale) -> Self { Attributed(base: base.locale(locale)) }
    }
}
@F extension FormatStyle where Self == ByteCountFormatStyle {
    public static func byteCount(style: ByteCountFormatStyle.Style, allowedUnits: ByteCountFormatStyle.Units = .all, spellsOutZero: Bool = true, includesActualByteCount: Bool = false) -> Self {
        Self(style: style, allowedUnits: allowedUnits, spellsOutZero: spellsOutZero, includesActualByteCount: includesActualByteCount)
    }
}

// MARK: lists

@F public struct ListFormatStyle<Style, Base>: FormatStyle where Style: FormatStyle, Base: Sequence, Style.FormatInput == Base.Element, Style.FormatOutput == String {
    public enum Width: Int, Codable, Hashable { case standard, short, narrow }
    public enum ListType: Int, Codable, Hashable { case and, or }
    var memberStyle: Style
    public var width: Width
    public var listType: ListType
    public var locale: Locale
    public init(memberStyle: Style) { self.memberStyle = memberStyle; width = .standard; listType = .and; locale = .autoupdatingCurrent }
    public func format(_ value: Base) -> String {
        let all = value.map { memberStyle.format($0) }
        let german = locale.languageCode == "de"
        let word = listType == .and ? (german ? "und" : width == .standard ? "and" : "&") : (german ? "oder" : "or")
        guard all.count > 1 else { return all.first ?? "" }
        if width == .narrow, listType == .and { return all.joined(separator: ", ") }
        if all.count == 2 { return "\(all[0]) \(word) \(all[1])" }
        return all.dropLast().joined(separator: ", ") + (german ? " " : ", ") + word + " " + all[all.count - 1]
    }
    public func locale(_ locale: Locale) -> Self { var s = self; s.locale = locale; return s }
}
@F extension FormatStyle {
    public static func list<MemberStyle, Base>(memberStyle: MemberStyle, type: Self.ListType, width: Self.Width = .standard) -> Self where Self == ListFormatStyle<MemberStyle, Base> {
        var s = ListFormatStyle<MemberStyle, Base>(memberStyle: memberStyle); s.listType = type; s.width = width
        return s
    }
    public static func list<Base>(type: Self.ListType, width: Self.Width = .standard) -> Self where Self == ListFormatStyle<StringStyle, Base> {
        var s = ListFormatStyle<StringStyle, Base>(memberStyle: StringStyle()); s.listType = type; s.width = width
        return s
    }
}
@F extension Sequence {
    public func formatted<S>(_ style: S) -> S.FormatOutput where Self == S.FormatInput, S: FormatStyle { style.format(self) }
}
@F extension Sequence where Element == String {
    public func formatted() -> String { ListFormatStyle<StringStyle, Self>(memberStyle: StringStyle()).format(self) }
}
