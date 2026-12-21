// Text, localized keys, pictures, labels, drawing by the app (Canvas).
import Foundation
import FoundationNew
import DeveloperToolsSupport

// MARK: keys

public protocol _FormatSpecifiable: Equatable {
    associatedtype _Arg: CVarArg
    var _arg: _Arg { get }
    var _specifier: String { get }
}
extension Int: _FormatSpecifiable { public var _arg: Int64 { Int64(self) }; public var _specifier: String { "%lld" } }
extension Int8: _FormatSpecifiable { public var _arg: Int32 { Int32(self) }; public var _specifier: String { "%d" } }
extension Int16: _FormatSpecifiable { public var _arg: Int32 { Int32(self) }; public var _specifier: String { "%d" } }
extension Int32: _FormatSpecifiable { public var _arg: Int32 { self }; public var _specifier: String { "%d" } }
extension Int64: _FormatSpecifiable { public var _arg: Int64 { self }; public var _specifier: String { "%lld" } }
extension UInt: _FormatSpecifiable { public var _arg: UInt64 { UInt64(self) }; public var _specifier: String { "%llu" } }
extension UInt8: _FormatSpecifiable { public var _arg: UInt32 { UInt32(self) }; public var _specifier: String { "%u" } }
extension UInt16: _FormatSpecifiable { public var _arg: UInt32 { UInt32(self) }; public var _specifier: String { "%u" } }
extension UInt32: _FormatSpecifiable { public var _arg: UInt32 { self }; public var _specifier: String { "%u" } }
extension UInt64: _FormatSpecifiable { public var _arg: UInt64 { self }; public var _specifier: String { "%llu" } }
extension Float: _FormatSpecifiable { public var _arg: Float { self }; public var _specifier: String { "%f" } }
extension Double: _FormatSpecifiable { public var _arg: Double { self }; public var _specifier: String { "%lf" } }
extension CGFloat: _FormatSpecifiable { public var _arg: Double { native }; public var _specifier: String { "%lf" } }

@frozen public struct LocalizedStringKey: Equatable, ExpressibleByStringInterpolation {
    var key: String
    var hasFormatting: Bool = false
    var arguments: [FormatArgument]
    @usableFromInline struct FormatArgument: Equatable {
        var text: String, part: Text?
        init(_ t: String, _ p: Text? = nil) { text = t; part = p }
        @usableFromInline static func == (a: FormatArgument, b: FormatArgument) -> Bool { a.text == b.text }
    }
    public init(_ value: String) { key = value; arguments = [] }
    public init(stringLiteral value: String) { key = value; arguments = [] }
    public init(stringInterpolation: StringInterpolation) { key = stringInterpolation.key; arguments = stringInterpolation.args; hasFormatting = !arguments.isEmpty }
    public struct StringInterpolation: StringInterpolationProtocol {
        var key = ""
        var args: [FormatArgument] = []
        public init(literalCapacity: Int, interpolationCount: Int) {}
        mutating func add(_ spec: String, _ a: FormatArgument) { key += spec; args.append(a) }
        public mutating func appendLiteral(_ literal: String) { for c in literal { if c == "%" { key += "%%" } else { key.append(c) } } }
        public mutating func appendInterpolation(_ string: String) { add("%@", FormatArgument(string)) }
        public mutating func appendInterpolation<T>(_ value: T) where T: _FormatSpecifiable {
            if let i = value as? any BinaryInteger { func go<I: BinaryInteger>(_ i: I) -> String { i.formatted() }; add(value._specifier, FormatArgument(go(i))) }
            else { add(value._specifier, FormatArgument(String(format: value._specifier, arguments: [value._arg]))) }
        }
        public mutating func appendInterpolation<T>(_ value: T, specifier: String) where T: _FormatSpecifiable { add(specifier, FormatArgument(String(format: specifier, arguments: [value._arg]))) }
        public mutating func appendInterpolation(_ text: Text) { add("%@", FormatArgument(text.string, text)) }
        public mutating func appendInterpolation(_ image: Image) { add("%@", FormatArgument("", Text(image))) }
        public mutating func appendInterpolation(_ attributedString: AttributedString) { let t = Text(attributedString); add("%@", FormatArgument(t.string, t)) }
        public mutating func appendInterpolation(_ date: Date, style: Text.DateStyle) { let t = Text(date, style: style); add("%@", FormatArgument(t.string, t)) }
        public mutating func appendInterpolation<F: FormatStyle>(_ input: F.FormatInput, format: F) where F.FormatInput: Equatable, F.FormatOutput == String { add("%@", FormatArgument(format.format(input))) }
        public mutating func appendInterpolation<Subject: NSObject>(_ subject: Subject, formatter: Formatter? = nil) { add("%@", FormatArgument(formatter?.shown(subject) ?? "")) }
        public mutating func appendInterpolation(_ resource: LocalizedStringResource) { add("%@", FormatArgument(String(localized: resource))) }
        /// For apps built against Machdock's first SwiftUI.
        @_disfavoredOverload mutating func appendInterpolation<T>(_ value: T) where T: CustomStringConvertible { add("%@", FormatArgument(value.description)) }
    }
    /// The translated text cut at its arguments.
    func pieces(_ table: String? = nil, _ bundle: Bundle? = nil) -> [FormatArgument] {
        let s = bundle != nil || table != nil ? (bundle ?? .main).localizedString(forKey: ns(key), value: nil, table: table.map { ns($0) }) as String : translated(key)
        if arguments.isEmpty { return [FormatArgument(hasFormatting || s.has("%%") && !key.has("%%") ? s.split(separator: "%", omittingEmptySubsequences: true).joined(separator: "%") : s)] }
        var out: [FormatArgument] = [], plain = "", next = 0
        let c = Array(s)
        var i = 0
        while i < c.count {
            if c[i] != "%" { plain.append(c[i]); i += 1; continue }
            if i + 1 < c.count, c[i + 1] == "%" { plain.append("%"); i += 2; continue }
            var j = i + 1, n = 0
            while j < c.count, let d = c[j].wholeNumberValue, c[j].isASCII { n = n * 10 + d; j += 1 }
            let numbered = j < c.count && c[j] == "$" && n > 0
            if numbered { j += 1 }
            while j < c.count, !(c[j].isLetter || c[j] == "@") || "lhqzt".contains(c[j]) { j += 1 }
            let at = numbered ? n - 1 : next
            if !numbered { next += 1 }
            if at < arguments.count { if !plain.isEmpty { out.append(FormatArgument(plain)); plain = "" }; out.append(arguments[at]) }
            i = j + 1
        }
        if !plain.isEmpty { out.append(FormatArgument(plain)) }
        return out
    }
    var text: String { pieces().reduce("") { $0 + $1.text } }
}

// MARK: text

struct RunStyle {
    var color = RGBA(), font = Font.body, under = false, strike = false, textCase: Text.Case?
    func run(_ s: String) -> Run { Run(text: textCase == .uppercase ? s.uppercased() : textCase == .lowercase ? s.lowercased() : s, font: font.provider, color: color, under: under, strike: strike) }
}
@usableFromInline class AnyTextStorage {
    func runs(_ s: RunStyle) -> [Run] { [] }
    var text: String { runs(RunStyle()).reduce("") { $0 + $1.text } }
}
final class KeyStorage: AnyTextStorage {
    let key: LocalizedStringKey, table: String?, bundle: Bundle?
    init(_ k: LocalizedStringKey, _ t: String?, _ b: Bundle?) { key = k; table = t; bundle = b }
    override func runs(_ s: RunStyle) -> [Run] {
        let p = key.pieces(table, bundle)
        if !p.contains(where: { $0.part != nil }) {
            let t = p.reduce("") { $0 + $1.text }
            // Markdown only where the text asks for it
            if t.has("**") || t.has("](") || t.contains("`") || (t.contains("*") && !t.has("* ")), let a = try? AttributedString(markdown: t, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)) { return AttributedStorage(a).runs(s) }
            return [s.run(t)]
        }
        return p.flatMap { $0.part?.runs(s) ?? [s.run($0.text)] }
    }
}
final class JoinedStorage: AnyTextStorage { let a: Text, b: Text; init(_ a: Text, _ b: Text) { self.a = a; self.b = b }; override func runs(_ s: RunStyle) -> [Run] { a.runs(s) + b.runs(s) } }
final class LaterStorage: AnyTextStorage { let f: () -> String; init(_ f: @escaping () -> String) { self.f = f }; override func runs(_ s: RunStyle) -> [Run] { [s.run(f())] } }
final class ImageStorage: AnyTextStorage { let i: Image; init(_ i: Image) { self.i = i }; override func runs(_ s: RunStyle) -> [Run] { var r = s.run(""); r.image = i; return [r] } }
final class AttributedStorage: AnyTextStorage {
    let a: AttributedString
    init(_ a: AttributedString) { self.a = a }
    override func runs(_ s: RunStyle) -> [Run] {
        a.runs.map { r in
            var q = s
            let at = r.attributes
            if let f = at[AttributeScopes.SwiftUIAttributes.FontAttribute.self] { q.font = f }
            if let f = at[AttributeScopes.SwiftUIAttributes.ForegroundColorAttribute.self] { q.color = f.rgba }
            if let f = at[AttributeScopes.AppKitAttributes.ForegroundColorAttribute.self] { q.color = Color(f).rgba }
            if at[AttributeScopes.SwiftUIAttributes.UnderlineStyleAttribute.self] != nil { q.under = true }
            if at[AttributeScopes.SwiftUIAttributes.StrikethroughStyleAttribute.self] != nil { q.strike = true }
            if let i = at[AttributeScopes.FoundationAttributes.InlinePresentationIntentAttribute.self] {
                if i.contains(.stronglyEmphasized) { q.font = q.font.bold() }
                if i.contains(.emphasized) { q.font = q.font.italic() }
                if i.contains(.code) { q.font = q.font.monospaced() }
                if i.contains(.strikethrough) { q.strike = true }
            }
            if at[AttributeScopes.FoundationAttributes.LinkAttribute.self] != nil { q.color = RGBA(r: 0, g: 0.41, b: 0.85) }
            return q.run(String(a.characters[r.range]))
        }
    }
    /// The only link of the text, if it has one.
    var link: URL? { for r in a.runs { if let u = r.attributes[AttributeScopes.FoundationAttributes.LinkAttribute.self] { return u } }; return nil }
}
extension AttributeScopes {
    public struct SwiftUIAttributes: AttributeScope {
        public let font: FontAttribute
        public let foregroundColor: ForegroundColorAttribute
        public let backgroundColor: BackgroundColorAttribute
        public let strikethroughStyle: StrikethroughStyleAttribute
        public let underlineStyle: UnderlineStyleAttribute
        public let kern: KerningAttribute
        public let tracking: TrackingAttribute
        public let baselineOffset: BaselineOffsetAttribute
        public let appKit: AppKitAttributes
        public let foundation: FoundationAttributes
        @frozen public enum FontAttribute: AttributedStringKey { public typealias Value = Font; public static let name = "SwiftUI.Font" }
        @frozen public enum ForegroundColorAttribute: AttributedStringKey { public typealias Value = Color; public static let name = "SwiftUI.ForegroundColor" }
        @frozen public enum BackgroundColorAttribute: AttributedStringKey { public typealias Value = Color; public static let name = "SwiftUI.BackgroundColor" }
        @frozen public enum StrikethroughStyleAttribute: AttributedStringKey { public typealias Value = Text.LineStyle; public static let name = "SwiftUI.StrikethroughStyle" }
        @frozen public enum UnderlineStyleAttribute: AttributedStringKey { public typealias Value = Text.LineStyle; public static let name = "SwiftUI.UnderlineStyle" }
        @frozen public enum KerningAttribute: AttributedStringKey { public typealias Value = CGFloat; public static let name = "SwiftUI.Kern" }
        @frozen public enum TrackingAttribute: AttributedStringKey { public typealias Value = CGFloat; public static let name = "SwiftUI.Tracking" }
        @frozen public enum BaselineOffsetAttribute: AttributedStringKey { public typealias Value = CGFloat; public static let name = "SwiftUI.BaselineOffset" }
    }
    public var swiftUI: SwiftUIAttributes.Type { SwiftUIAttributes.self }
}
extension AttributeDynamicLookup {
    public subscript<T>(dynamicMember keyPath: KeyPath<AttributeScopes.SwiftUIAttributes, T>) -> T where T: AttributedStringKey { self[T.self] }
}

@usableFromInline class AnyTextModifier { func change(_ s: inout RunStyle) {} }
final class TextChange: AnyTextModifier { let f: (inout RunStyle) -> Void; init(_ f: @escaping (inout RunStyle) -> Void) { self.f = f }; override func change(_ s: inout RunStyle) { f(&s) } }

@frozen public struct Text: Equatable, View, Primitive {
    @usableFromInline @frozen enum Storage: Equatable {
        case verbatim(String), anyTextStorage(AnyTextStorage)
        @usableFromInline static func == (a: Storage, b: Storage) -> Bool { a.text == b.text }
        var text: String { switch self { case .verbatim(let s): return s; case .anyTextStorage(let s): return s.text } }
    }
    @usableFromInline @frozen enum Modifier: Equatable {
        case color(Color?), font(Font?), italic, weight(Font.Weight?), kerning(CGFloat), tracking(CGFloat), baseline(CGFloat), rounded, anyTextModifier(AnyTextModifier)
        @usableFromInline static func == (a: Modifier, b: Modifier) -> Bool { false }
    }
    @usableFromInline var storage: Storage
    @usableFromInline var modifiers: [Modifier] = []
    @inlinable public init(verbatim content: String) { storage = .verbatim(content) }
    @_disfavoredOverload public init<S: StringProtocol>(_ content: S) { storage = .verbatim(String(content)) }
    public init(_ key: LocalizedStringKey, tableName: String? = nil, bundle: Bundle? = nil, comment: StaticString? = nil) { storage = .anyTextStorage(KeyStorage(key, tableName, bundle)) }
    public init(_ attributedContent: AttributedString) { storage = .anyTextStorage(AttributedStorage(attributedContent)) }
    public init(_ resource: LocalizedStringResource) { storage = .verbatim(String(localized: resource)) }
    public init(_ image: Image) { storage = .anyTextStorage(ImageStorage(image)) }
    public init<F: FormatStyle>(_ input: F.FormatInput, format: F) where F.FormatInput: Equatable, F.FormatOutput == String { storage = .verbatim(format.format(input)) }
    public init<Subject: NSObject>(_ subject: Subject, formatter: Formatter) { storage = .verbatim(formatter.shown(subject) ?? "") }
    public init(_ date: Date, style: DateStyle) { storage = .anyTextStorage(LaterStorage { style.text(date) }) }
    public init(_ dates: ClosedRange<Date>) { let (a, b) = (dates.lowerBound, dates.upperBound); storage = .anyTextStorage(LaterStorage { DateStyle.time.text(a) + " – " + DateStyle.time.text(b) }) }
    public struct DateStyle: Equatable, Codable, Sendable {
        var n = 0
        public static let time = DateStyle(n: 0), date = DateStyle(n: 1), relative = DateStyle(n: 2), offset = DateStyle(n: 3), timer = DateStyle(n: 4)
        func text(_ d: Date) -> String {
            switch n {
            case 0: return d.formatted(date: .omitted, time: .shortened)
            case 1: return d.formatted(date: .long, time: .omitted)
            default:
                var s = Int(abs(d.timeIntervalSinceNow))
                let hours = s / 3600; s %= 3600
                let sec = s % 60, tail = (s / 60, sec < 10 ? "0\(sec)" : "\(sec)")
                return hours > 0 ? "\(hours):\(tail.0 < 10 ? "0" : "")\(tail.0):\(tail.1)" : "\(tail.0):\(tail.1)"
            }
        }
    }
    public enum TruncationMode: Hashable, Sendable { case head, tail, middle }
    public enum Case: Hashable, Sendable { case uppercase, lowercase }
    public struct Scale: Hashable, Sendable { var n = 0; public static let `default` = Scale(), secondary = Scale(n: 1) }
    public struct LineStyle: Hashable, Sendable {
        public struct Pattern: Hashable, Sendable { var n = 0; public static let solid = Pattern(), dot = Pattern(n: 1), dash = Pattern(n: 2), dashDot = Pattern(n: 3), dashDotDot = Pattern(n: 4) }
        var pattern = Pattern.solid, color: Color?
        public init(pattern: Pattern = .solid, color: Color? = nil) { self.pattern = pattern; self.color = color }
        public static let single = LineStyle()
    }
    public typealias Body = Never
    public static func == (a: Text, b: Text) -> Bool { a.string == b.string }
    var string: String { storage.text }
    func with(_ m: Modifier) -> Text { var t = self; t.modifiers.append(m); return t }
    func change(_ f: @escaping (inout RunStyle) -> Void) -> Text { with(.anyTextModifier(TextChange(f))) }
    public func foregroundColor(_ color: Color?) -> Text { with(.color(color)) }
    public func foregroundStyle<S: ShapeStyle>(_ style: S) -> Text { change { s in var e = EnvironmentValues(); e.foreground = .color(s.color); s.color = paint(of: style, e).flat } }
    public func font(_ font: Font?) -> Text { with(.font(font)) }
    public func fontWeight(_ weight: Font.Weight?) -> Text { with(.weight(weight)) }
    public func fontDesign(_ design: Font.Design?) -> Text { change { if design == .monospaced { $0.font = $0.font.monospaced() } } }
    public func fontWidth(_ width: Font.Width?) -> Text { self }
    public func bold() -> Text { with(.weight(.bold)) }
    public func bold(_ isActive: Bool) -> Text { isActive ? bold() : self }
    public func italic() -> Text { with(.italic) }
    public func italic(_ isActive: Bool) -> Text { isActive ? italic() : self }
    public func monospaced(_ isActive: Bool = true) -> Text { change { $0.font = $0.font.with(mono: isActive) } }
    public func monospacedDigit() -> Text { self }
    public func strikethrough(_ active: Bool = true, color: Color? = nil) -> Text { change { $0.strike = active } }
    public func strikethrough(_ isActive: Bool = true, pattern: LineStyle.Pattern, color: Color? = nil) -> Text { strikethrough(isActive, color: color) }
    public func underline(_ active: Bool = true, color: Color? = nil) -> Text { change { $0.under = active } }
    public func underline(_ isActive: Bool = true, pattern: LineStyle.Pattern, color: Color? = nil) -> Text { underline(isActive, color: color) }
    public func kerning(_ kerning: CGFloat) -> Text { with(.kerning(kerning)) }
    public func tracking(_ tracking: CGFloat) -> Text { with(.tracking(tracking)) }
    public func baselineOffset(_ baselineOffset: CGFloat) -> Text { with(.baseline(baselineOffset)) }
    public func textScale(_ scale: Scale, isEnabled: Bool = true) -> Text { self }
    public func accessibilityLabel(_ label: Text) -> Text { self }
    public func accessibilityLabel(_ labelKey: LocalizedStringKey) -> Text { self }
    public func accessibilityLabel<S: StringProtocol>(_ label: S) -> Text { self }
    public static func + (a: Text, b: Text) -> Text { var t = Text(verbatim: ""); t.storage = .anyTextStorage(JoinedStorage(a, b)); return t }
    func runs(_ base: RunStyle) -> [Run] {
        var s = base
        for m in modifiers.reversed() {
            switch m {
            case .color(let x): if let x = x { s.color = x.rgba }
            case .font(let f): if let f = f { s.font = f }
            case .weight(let w): if let w = w { s.font = s.font.with(bold: w.isBold) }
            case .italic: s.font = s.font.italic()
            case .anyTextModifier(let a): a.change(&s)
            default: break
            }
        }
        switch storage { case .verbatim(let t): return [s.run(t)]; case .anyTextStorage(let a): return a.runs(s) }
    }
    func nodes(_ c: Ctx) -> [Node] {
        let e = c.env
        var s = RunStyle(color: e.foreground.flat, font: e.textFont, under: e[EK.under.self], strike: e[EK.strike.self], textCase: e.textCase)
        s.font = e.textFont
        var r = runs(s)
        if !e.isEnabled { r = r.map { var q = $0; q.color.a *= 0.4; return q } }
        let a: Double = e.multilineTextAlignment == .center ? 0.5 : e.multilineTextAlignment == .trailing ? 1 : 0
        let n = TextNode(r, TextLook(lines: e.lineLimit, align: a, trunc: e.truncationMode))
        if case .anyTextStorage(let st) = storage, let u = (st as? AttributedStorage)?.link {
            return [ButtonNode(n, .link, e.isEnabled, c.path + "link") { e.openURL(u) }]
        }
        return [n]
    }
}

// MARK: images

@usableFromInline class AnyImageProviderBox {
    var name = "", system = false, resizable = false, template: Bool?, scale = 1.0, ns: NSImage?, size: Sz?, paint: ((inout GraphicsContext) -> Void)?
    init() {}
    init(_ n: String, _ s: Bool) { name = n; system = s }
    init(_ i: NSImage) { ns = i }
    func copy(_ f: (AnyImageProviderBox) -> Void) -> AnyImageProviderBox {
        let b = AnyImageProviderBox(name, system)
        (b.resizable, b.template, b.scale, b.ns, b.size, b.paint) = (resizable, template, scale, ns, size, paint)
        f(b)
        return b
    }
}
@frozen public struct Image: Equatable, View, Primitive {
    @usableFromInline var provider: AnyImageProviderBox
    init(_ b: AnyImageProviderBox) { provider = b }
    public init(systemName: String) { provider = AnyImageProviderBox(systemName, true) }
    public init(systemName: String, variableValue: Double?) { provider = AnyImageProviderBox(systemName, true) }
    public init(_ name: String, bundle: Bundle? = nil) {
        if let b = bundle, b !== Bundle.main { provider = AnyImageProviderBox(NSImage.wmImage(in: b, name: name as NSString)) } else { provider = AnyImageProviderBox(name, false) }
    }
    public init(_ name: String, bundle: Bundle? = nil, label: Text) { self.init(name, bundle: bundle) }
    public init(decorative name: String, bundle: Bundle? = nil) { self.init(name, bundle: bundle) }
    public init(nsImage: NSImage) { provider = AnyImageProviderBox(nsImage) }
    public init(_ resource: ImageResource) { provider = AnyImageProviderBox(NSImage.wmImage(in: resource._wmBundle, name: resource._wmName as NSString)) }
    public init(_ cgImage: CGImage, scale: CGFloat, orientation: Orientation = .up, label: Text) { self.init(decorative: cgImage, scale: scale, orientation: orientation) }
    public init(decorative cgImage: CGImage, scale: CGFloat, orientation: Orientation = .up) { provider = AnyImageProviderBox(NSImage(wmCG: cgImage, size: CGSize())) }
    public init(size: CGSize, label: Text? = nil, opaque: Bool = false, colorMode: ColorRenderingMode = .nonLinear, renderer: @escaping (inout GraphicsContext) -> Void) {
        provider = AnyImageProviderBox(); provider.size = Sz(w: size.width.native, h: size.height.native); provider.paint = renderer
    }
    public enum ResizingMode: Sendable { case tile, stretch }
    public enum Scale: Hashable, Sendable { case small, medium, large }
    public enum Interpolation: Sendable { case none, low, medium, high }
    public enum TemplateRenderingMode: Sendable { case template, original }
    @frozen public enum Orientation: UInt8, CaseIterable, Hashable, Sendable { case up, upMirrored, down, downMirrored, left, leftMirrored, right, rightMirrored }
    public enum DynamicRange: Hashable, Sendable { case standard, constrainedHigh, high }
    public func resizable(capInsets: EdgeInsets = EdgeInsets(), resizingMode: ResizingMode = .stretch) -> Image { Image(provider.copy { $0.resizable = true }) }
    public func interpolation(_ interpolation: Interpolation) -> Image { self }
    public func antialiased(_ isAntialiased: Bool) -> Image { self }
    public func renderingMode(_ renderingMode: TemplateRenderingMode?) -> Image { Image(provider.copy { $0.template = renderingMode.map { $0 == .template } }) }
    public func symbolRenderingMode(_ mode: SymbolRenderingMode?) -> Image { self }
    public func symbolColorRenderingMode(_ mode: SymbolColorRenderingMode?) -> Image { self }
    public func allowedDynamicRange(_ range: DynamicRange?) -> Image { self }
    public static func == (a: Image, b: Image) -> Bool { a.provider === b.provider || (a.provider.name == b.provider.name && a.provider.ns === b.provider.ns && a.provider.paint == nil && b.provider.paint == nil) }
    public typealias Body = Never
    func measure(_ points: Double, _ o: inout [Double]) {
        if let s = provider.size { o = [s.w, s.h] }
        else if let n = provider.ns { _ = wm_image_ns_size(Unmanaged.passUnretained(n).toOpaque(), &o) }
        else { wm_image_size(provider.name, provider.system ? 1 : 0, points, &o) }
    }
    func draw(_ r: R, _ color: RGBA, _ h: Host) {
        if let p = provider.paint {
            let s = provider.size ?? Sz(w: r.w, h: r.h)
            wm_push(h.view, Aff(s.w > 0 ? r.w / s.w : 1, 0, 0, s.h > 0 ? r.h / s.h : 1, r.x, r.y).list, 1)
            var g = GraphicsContext(h, s, color)
            p(&g)
            wm_pop(h.view)
        } else if let n = provider.ns {
            let own = wm_image_ns_size(Unmanaged.passUnretained(n).toOpaque(), nil) != 0
            wm_image_ns(h.view, r.list, Unmanaged.passUnretained(n).toOpaque(), provider.template ?? own ? 1 : 0, color.list)
        } else { wm_image(h.view, r.list, provider.name, provider.system ? 1 : provider.template == true ? 2 : 0, color.list) }
    }
    func nodes(_ c: Ctx) -> [Node] {
        let k = c.env.imageScale == .small ? 0.8 : c.env.imageScale == .large ? 1.25 : 1
        return [ImageNode(self, c.env.textFont.provider.size * k, c.env.ink.flat)]
    }
}

// MARK: styles with slots

/// Part of a style's configuration: the views the app gave.
struct Slot { let f: (Ctx) -> [Node]; init(_ f: @escaping (Ctx) -> [Node]) { self.f = f }; init<V: View>(_ v: V) { f = { build(v, $0) } } }
/// View made by a function, for results apps see only as `some View`.
struct Raw: View, Primitive {
    let f: (Ctx) -> [Node]
    init(_ f: @escaping (Ctx) -> [Node]) { self.f = f }
    typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { f(c) }
}
/// One row of nodes.
func row(_ n: [Node], _ gap: Double = 6) -> Node { n.count == 1 ? n[0] : StackNode(n, false, 0.5, gap) }

public struct LabelStyleConfiguration {
    public struct Title: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("title")) } }
    public struct Icon: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("icon")) } }
    public var title: Title, icon: Icon
}
public protocol LabelStyle {
    associatedtype Body: View
    @ViewBuilder func makeBody(configuration: Configuration) -> Body
    typealias Configuration = LabelStyleConfiguration
}
public struct DefaultLabelStyle: LabelStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { HStack(spacing: 6) { configuration.icon; configuration.title } } }
public struct TitleAndIconLabelStyle: LabelStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { HStack(spacing: 6) { configuration.icon; configuration.title } } }
public struct TitleOnlyLabelStyle: LabelStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { configuration.title } }
public struct IconOnlyLabelStyle: LabelStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { configuration.icon } }
extension LabelStyle where Self == DefaultLabelStyle { public static var automatic: DefaultLabelStyle { .init() } }
extension LabelStyle where Self == TitleAndIconLabelStyle { public static var titleAndIcon: TitleAndIconLabelStyle { .init() } }
extension LabelStyle where Self == TitleOnlyLabelStyle { public static var titleOnly: TitleOnlyLabelStyle { .init() } }
extension LabelStyle where Self == IconOnlyLabelStyle { public static var iconOnly: IconOnlyLabelStyle { .init() } }
struct LabelStyleKey: EnvironmentKey { static var defaultValue: (any LabelStyle)? { nil } }

public struct Label<Title, Icon>: View, Primitive where Title: View, Icon: View {
    var title: Title, icon: Icon
    public typealias Body = Never
    public init(@ViewBuilder title: () -> Title, @ViewBuilder icon: () -> Icon) { self.title = title(); self.icon = icon() }
    func nodes(_ c: Ctx) -> [Node] {
        func go<S: LabelStyle>(_ s: S) -> [Node] {
            var s = s, e = c
            e.env[LabelStyleKey.self] = nil
            installProperties(&s, c.child("style"))
            return build(s.makeBody(configuration: LabelStyleConfiguration(title: .init(s: Slot(title)), icon: .init(s: Slot(icon)))), e)
        }
        if let s = c.env[LabelStyleKey.self] { return go(s).map { LabelNode($0) } }
        return [LabelNode(row(build(icon, c.child("icon")) + build(title, c.child("title"))))]
    }
}
/// Marks a label, so that menus can tell its title from its picture.
final class LabelNode: Wrapper {}
extension Label where Title == Text, Icon == Image {
    public init(_ titleKey: LocalizedStringKey, systemImage name: String) { title = Text(titleKey); icon = Image(systemName: name) }
    public init(_ titleKey: LocalizedStringKey, image name: String) { title = Text(titleKey); icon = Image(name) }
    public init(_ titleKey: LocalizedStringKey, image resource: ImageResource) { title = Text(titleKey); icon = Image(resource) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage name: String) { self.title = Text(title); icon = Image(systemName: name) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, image name: String) { self.title = Text(title); icon = Image(name) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, image resource: ImageResource) { self.title = Text(title); icon = Image(resource) }
    public init(_ titleResource: LocalizedStringResource, systemImage name: String) { title = Text(titleResource); icon = Image(systemName: name) }
}
extension Label where Title == LabelStyleConfiguration.Title, Icon == LabelStyleConfiguration.Icon {
    public init(_ configuration: LabelStyleConfiguration) { title = configuration.title; icon = configuration.icon }
}
extension View { public func labelStyle<S: LabelStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[LabelStyleKey.self] = style })) } }

// MARK: drawing by the app

@frozen public struct GraphicsContext {
    final class Target { let h: Host, size: Sz, color: RGBA; init(_ h: Host, _ s: Sz, _ c: RGBA) { self.h = h; size = s; color = c } }
    @usableFromInline final class Storage { let t: Target; var aff = Aff(), alpha = 1.0, clips: [[Double]] = []; init(_ t: Target) { self.t = t } }
    @usableFromInline var storage: Storage
    init(_ h: Host, _ s: Sz, _ c: RGBA) { storage = Storage(Target(h, s, c)) }
    public struct Shading: Sendable {
        let f: @Sendable (Target, EnvironmentValues) -> Paint
        public static var backdrop: Shading { .init { _, _ in .color(RGBA(a: 0)) } }
        public static var foreground: Shading { .init { t, _ in .color(t.color) } }
        public static func color(_ color: Color) -> Shading { .init { _, e in color.paint(e) } }
        public static func color(_ colorSpace: Color.RGBColorSpace = .sRGB, red: Double, green: Double, blue: Double, opacity: Double = 1) -> Shading { let c = RGBA(r: red, g: green, b: blue, a: opacity); return .init { _, _ in .color(c) } }
        public static func color(_ colorSpace: Color.RGBColorSpace = .sRGB, white: Double, opacity: Double = 1) -> Shading { color(colorSpace, red: white, green: white, blue: white, opacity: opacity) }
        public static func style<S: ShapeStyle>(_ style: S) -> Shading { .init { _, e in paint(of: style, e) } }
        public static func linearGradient(_ gradient: Gradient, startPoint: CGPoint, endPoint: CGPoint, options: GradientOptions = GradientOptions()) -> Shading { .init { t, e in
            paint(of: LinearGradient(gradient: gradient, startPoint: UnitPoint(x: CGFloat(startPoint.x.native / max(t.size.w, 1)), y: CGFloat(startPoint.y.native / max(t.size.h, 1))), endPoint: UnitPoint(x: CGFloat(endPoint.x.native / max(t.size.w, 1)), y: CGFloat(endPoint.y.native / max(t.size.h, 1)))), e)
        } }
        public static func radialGradient(_ gradient: Gradient, center: CGPoint, startRadius: CGFloat, endRadius: CGFloat, options: GradientOptions = GradientOptions()) -> Shading { .init { t, e in
            paint(of: RadialGradient(gradient: gradient, center: UnitPoint(x: CGFloat(center.x.native / max(t.size.w, 1)), y: CGFloat(center.y.native / max(t.size.h, 1))), startRadius: startRadius, endRadius: endRadius), e)
        } }
    }
    public struct GradientOptions: OptionSet, Sendable { public let rawValue: UInt32; public init(rawValue: UInt32) { self.rawValue = rawValue }; public static var `repeat`: Self { .init(rawValue: 1) }; public static var mirror: Self { .init(rawValue: 2) }; public static var linearColor: Self { .init(rawValue: 4) } }
    @frozen public struct ClipOptions: OptionSet, Sendable { public let rawValue: UInt32; public init(rawValue: UInt32) { self.rawValue = rawValue }; public static var inverse: ClipOptions { .init(rawValue: 1) } }
    @frozen public struct FilterOptions: OptionSet, Sendable { public let rawValue: UInt32; public init(rawValue: UInt32) { self.rawValue = rawValue }; public static var linearColor: FilterOptions { .init(rawValue: 1) } }
    public struct Filter: Sendable {
        public static func shadow(color: Color = Color.black, radius: CGFloat, x: CGFloat = 0, y: CGFloat = 0) -> Filter { Filter() }
        public static func blur(radius: CGFloat) -> Filter { Filter() }
        public static func opacity(_ amount: Double) -> Filter { Filter() }
        public static func colorMultiply(_ color: Color) -> Filter { Filter() }
        public static func brightness(_ amount: Double) -> Filter { Filter() }
    }
    public struct BlendMode: RawRepresentable, Equatable, Sendable { public let rawValue: Int32; public init(rawValue: Int32) { self.rawValue = rawValue }; public static var normal: Self { .init(rawValue: 0) }; public static var clear: Self { .init(rawValue: 16) }; public static var copy: Self { .init(rawValue: 17) }; public static var destinationOut: Self { .init(rawValue: 23) }; public static var sourceIn: Self { .init(rawValue: 18) } }
    public struct ResolvedText { var text: Text; public var shading: Shading = .foreground; public func measure(in size: CGSize) -> CGSize { CGSize(TextNode(text.runs(RunStyle()), TextLook()).size(Prop(w: size.width.native, h: size.height.native))) } }
    public struct ResolvedImage { var image: Image; public let size: CGSize; public let baseline: CGFloat; public var shading: Shading? }
    private var target: Target { storage.t }
    private mutating func own() { let s = Storage(storage.t); s.aff = storage.aff; s.alpha = storage.alpha; s.clips = storage.clips; storage = s }
    public var opacity: Double { get { storage.alpha } set { own(); storage.alpha = newValue } }
    public var blendMode: BlendMode { get { .normal } set {} }
    public var environment: EnvironmentValues { target.h.env }
    public var transform: CGAffineTransform {
        get { var t = CGAffineTransform(); let a = storage.aff; t.a = CGFloat(a.a); t.b = CGFloat(a.b); t.c = CGFloat(a.c); t.d = CGFloat(a.d); t.tx = CGFloat(a.x); t.ty = CGFloat(a.y); return t }
        set { own(); storage.aff = Aff(newValue) }
    }
    public var clipBoundingRect: CGRect { CGRect(R(w: target.size.w, h: target.size.h)) }
    public mutating func scaleBy(x: CGFloat, y: CGFloat) { own(); storage.aff = Aff.scale(x.native, y.native).then(storage.aff) }
    public mutating func translateBy(x: CGFloat, y: CGFloat) { own(); storage.aff = Aff.move(x.native, y.native).then(storage.aff) }
    public mutating func rotate(by angle: Angle) { own(); storage.aff = Aff.turn(angle.radians).then(storage.aff) }
    public mutating func concatenate(_ matrix: CGAffineTransform) { own(); storage.aff = Aff(matrix).then(storage.aff) }
    public mutating func clip(to path: Path, style: FillStyle = FillStyle(), options: ClipOptions = ClipOptions()) { own(); storage.clips.append(Path.map(path.nums, storage.aff)) }
    public mutating func addFilter(_ filter: Filter, options: FilterOptions = FilterOptions()) {}
    private func within(_ f: () -> Void) {
        let v = target.h.view
        for c in storage.clips { wm_clip_path(v, c, Int32(c.count)) }
        wm_push(v, storage.aff.list, storage.alpha)
        f()
        for _ in 0...storage.clips.count { wm_pop(v) }
    }
    public func drawLayer(content: (inout GraphicsContext) throws -> Void) rethrows { var g = self; g.own(); try content(&g) }
    public func fill(_ path: Path, with shading: Shading, style: FillStyle = FillStyle()) { within { target.h.draw(path.nums, shading.f(target, environment), R(w: target.size.w, h: target.size.h), style.isEOFilled, nil) } }
    public func stroke(_ path: Path, with shading: Shading, style: StrokeStyle) { within { target.h.draw(path.nums, shading.f(target, environment), R(w: target.size.w, h: target.size.h), false, style) } }
    public func stroke(_ path: Path, with shading: Shading, lineWidth: CGFloat = 1) { stroke(path, with: shading, style: StrokeStyle(lineWidth: lineWidth)) }
    public func resolve(_ image: Image) -> ResolvedImage { var o = [0.0, 0.0]; image.measure(13, &o); return ResolvedImage(image: image, size: CGSize(Sz(w: o[0], h: o[1])), baseline: CGFloat(o[1])) }
    public func resolve(_ text: Text) -> ResolvedText { ResolvedText(text: text) }
    public func resolve(_ shading: Shading) -> Shading { shading }
    public func draw(_ image: ResolvedImage, in rect: CGRect, style: FillStyle = FillStyle()) { within { image.image.draw(rect.r, image.shading?.f(target, environment).flat ?? target.color, target.h) } }
    public func draw(_ image: ResolvedImage, at point: CGPoint, anchor: UnitPoint = .center) { draw(image, in: CGRect(around(point, image.size, anchor))) }
    public func draw(_ image: Image, in rect: CGRect, style: FillStyle = FillStyle()) { draw(resolve(image), in: rect, style: style) }
    public func draw(_ image: Image, at point: CGPoint, anchor: UnitPoint = .center) { draw(resolve(image), at: point, anchor: anchor) }
    private func around(_ p: CGPoint, _ s: CGSize, _ a: UnitPoint) -> R { R(x: p.x.native - s.width.native * a.x.native, y: p.y.native - s.height.native * a.y.native, w: s.width.native, h: s.height.native) }
    public func draw(_ text: ResolvedText, in rect: CGRect) { within { TextNode(text.text.runs(RunStyle(color: text.shading.f(target, environment).flat)), TextLook()).place(rect.r, target.h) } }
    public func draw(_ text: ResolvedText, at point: CGPoint, anchor: UnitPoint = .center) { draw(text, in: CGRect(around(point, text.measure(in: CGSize(Sz(w: 1e6, h: 1e6))), anchor))) }
    public func draw(_ text: Text, in rect: CGRect) { draw(resolve(text), in: rect) }
    public func draw(_ text: Text, at point: CGPoint, anchor: UnitPoint = .center) { draw(resolve(text), at: point, anchor: anchor) }
}
public struct Canvas<Symbols: View>: View, Primitive {
    public var symbols: Symbols, renderer: (inout GraphicsContext, CGSize) -> Void, isOpaque: Bool, colorMode: ColorRenderingMode, rendersAsynchronously: Bool
    public init(opaque: Bool = false, colorMode: ColorRenderingMode = .nonLinear, rendersAsynchronously: Bool = false, renderer: @escaping (inout GraphicsContext, CGSize) -> Void, @ViewBuilder symbols: () -> Symbols) { self.symbols = symbols(); self.renderer = renderer; isOpaque = opaque; self.colorMode = colorMode; self.rendersAsynchronously = rendersAsynchronously }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let f = renderer, color = c.env.foreground.flat
        return [PlacedNode(FillNode(.color(RGBA(a: 0))), after: { r, h in
            wm_push(h.view, Aff.move(r.x, r.y).list, 1)
            var g = GraphicsContext(h, Sz(w: r.w, h: r.h), color)
            f(&g, CGSize(Sz(w: r.w, h: r.h)))
            wm_pop(h.view)
        })]
    }
}
extension Canvas where Symbols == EmptyView {
    public init(opaque: Bool = false, colorMode: ColorRenderingMode = .nonLinear, rendersAsynchronously: Bool = false, renderer: @escaping (inout GraphicsContext, CGSize) -> Void) { self.init(opaque: opaque, colorMode: colorMode, rendersAsynchronously: rendersAsynchronously, renderer: renderer) { EmptyView() } }
}
