// Plain value types: edges, alignment, colours, fonts.
import Foundation
import DeveloperToolsSupport

@frozen public enum Edge: Int8, CaseIterable, Sendable {
    case top, leading, bottom, trailing
    @frozen public struct Set: OptionSet, Sendable {
        public typealias Element = Edge.Set
        public let rawValue: Int8
        public init(rawValue: Int8) { self.rawValue = rawValue }
        public static let top = Set(rawValue: 1)
        public static let leading = Set(rawValue: 2)
        public static let bottom = Set(rawValue: 4)
        public static let trailing = Set(rawValue: 8)
        public static let all = Set(rawValue: 15)
        public static let horizontal = Set(rawValue: 10)
        public static let vertical = Set(rawValue: 5)
        public init(_ e: Edge) { self.init(rawValue: 1 << e.rawValue) }
    }
}
@frozen public struct EdgeInsets: Equatable, Sendable {
    public var top: CGFloat, leading: CGFloat, bottom: CGFloat, trailing: CGFloat
    @inlinable public init(top: CGFloat, leading: CGFloat, bottom: CGFloat, trailing: CGFloat) {
        self.top = top; self.leading = leading; self.bottom = bottom; self.trailing = trailing
    }
    @inlinable public init() { self.init(top: 0, leading: 0, bottom: 0, trailing: 0) }
    @usableFromInline init(_all all: CGFloat) { self.init(top: all, leading: all, bottom: all, trailing: all) }
}
@frozen public enum Axis: Int8, CaseIterable, Sendable {
    case horizontal, vertical
    @frozen public struct Set: OptionSet, Sendable {
        public typealias Element = Axis.Set
        public let rawValue: Int8
        public init(rawValue: Int8) { self.rawValue = rawValue }
        public static let horizontal = Set(rawValue: 1)
        public static let vertical = Set(rawValue: 2)
    }
}

@frozen public struct AlignmentKey: Hashable, Sendable {
    @usableFromInline let bits: UInt
    init(_ b: UInt) { bits = b }
}
@frozen public struct HorizontalAlignment: Equatable, Sendable {
    public let key: AlignmentKey
    @usableFromInline init(key: AlignmentKey) { self.key = key }
    public static let leading = HorizontalAlignment(key: AlignmentKey(0)), center = HorizontalAlignment(key: AlignmentKey(1)), trailing = HorizontalAlignment(key: AlignmentKey(2))
    public static let listRowSeparatorLeading = HorizontalAlignment(key: AlignmentKey(0)), listRowSeparatorTrailing = HorizontalAlignment(key: AlignmentKey(2))
}
@frozen public struct VerticalAlignment: Equatable, Sendable {
    public let key: AlignmentKey
    @usableFromInline init(key: AlignmentKey) { self.key = key }
    public static let top = VerticalAlignment(key: AlignmentKey(0)), center = VerticalAlignment(key: AlignmentKey(1)), bottom = VerticalAlignment(key: AlignmentKey(2))
    public static let firstTextBaseline = VerticalAlignment(key: AlignmentKey(1)), lastTextBaseline = VerticalAlignment(key: AlignmentKey(1))
}
@frozen public struct Alignment: Equatable, Sendable {
    public var horizontal: HorizontalAlignment
    public var vertical: VerticalAlignment
    @inlinable public init(horizontal: HorizontalAlignment, vertical: VerticalAlignment) { self.horizontal = horizontal; self.vertical = vertical }
    public static let center = Alignment(horizontal: .center, vertical: .center)
    public static let leading = Alignment(horizontal: .leading, vertical: .center)
    public static let trailing = Alignment(horizontal: .trailing, vertical: .center)
    public static let top = Alignment(horizontal: .center, vertical: .top)
    public static let bottom = Alignment(horizontal: .center, vertical: .bottom)
    public static let topLeading = Alignment(horizontal: .leading, vertical: .top)
    public static let topTrailing = Alignment(horizontal: .trailing, vertical: .top)
    public static let bottomLeading = Alignment(horizontal: .leading, vertical: .bottom)
    public static let bottomTrailing = Alignment(horizontal: .trailing, vertical: .bottom)
    public static let leadingFirstTextBaseline = Alignment(horizontal: .leading, vertical: .firstTextBaseline), centerFirstTextBaseline = Alignment(horizontal: .center, vertical: .firstTextBaseline), trailingFirstTextBaseline = Alignment(horizontal: .trailing, vertical: .firstTextBaseline)
}
@frozen public enum TextAlignment: Hashable, CaseIterable, Sendable { case leading, center, trailing }

// MARK: colour

struct RGBA: Equatable { var r = 0.0, g = 0.0, b = 0.0, a = 1.0 }
@usableFromInline class AnyColorBox {
    let get: () -> RGBA
    var accent = false
    init(_ g: @escaping () -> RGBA) { get = g }
}
extension AnyColorBox: @unchecked Sendable {}
@frozen public struct Color: Hashable, Sendable {
    @usableFromInline var provider: AnyColorBox
    init(_ g: @escaping () -> RGBA) { provider = AnyColorBox(g) }
    init(_ c: RGBA) { self.init { c } }
    var rgba: RGBA { provider.get() }
    var isAccent: Bool { provider.accent }
    public static func == (a: Color, b: Color) -> Bool { let x = a.rgba, y = b.rgba; return x.r == y.r && x.g == y.g && x.b == y.b && x.a == y.a }
    public func hash(into h: inout Hasher) { h.combine(rgba.r); h.combine(rgba.g); h.combine(rgba.b) }

    public init(_ name: String, bundle: Bundle? = nil) {
        self.init {
            var v = [0.0, 0.0, 0.0, 1.0]
            if wm_color_named(name, &v) == 0 { log("Farbe „\(name)“ fehlt"); return RGBA(a: 0) }
            return RGBA(r: v[0], g: v[1], b: v[2], a: v[3])
        }
    }
    public init(_ color: NSColor) {
        self.init {
            var v = [0.0, 0.0, 0.0, 1.0]
            wm_color_ns(Unmanaged.passUnretained(color).toOpaque(), &v)
            return RGBA(r: v[0], g: v[1], b: v[2], a: v[3])
        }
    }
    public init(nsColor: NSColor) { self.init(nsColor) }
    public init(_ color: CGColor) { self.init(NSColor.wmFrom(cg: color) ?? NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)) }
    public init(cgColor: CGColor) { self.init(cgColor) }
    public init(_ resource: ColorResource) { self.init(resource._wmName) }
    public init<T: Hashable & ShapeStyle>(_ color: T) where T.Resolved == Color.Resolved { self.init { color.resolve(in: EnvironmentValues()).rgba } }
    public init(_ resolved: Resolved) { self.init { resolved.rgba } }
    var ns: NSColor { let c = rgba; return NSColor(srgbRed: CGFloat(c.r), green: CGFloat(c.g), blue: CGFloat(c.b), alpha: CGFloat(c.a)) }
    public var cgColor: CGColor? { ns.cgColor }
    static func lin(_ v: Double) -> Float { Float(v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)) }
    static func srgb(_ v: Float) -> Double { let d = Double(v); return d <= 0.0031308 ? d * 12.92 : 1.055 * pow(d, 1 / 2.4) - 0.055 }
    @frozen public struct Resolved: Hashable, ShapeStyle, Paintable {
        public var linearRed: Float, linearGreen: Float, linearBlue: Float, opacity: Float
        public init(colorSpace: RGBColorSpace = .sRGB, red: Float, green: Float, blue: Float, opacity: Float = 1) { self.init(RGBA(r: Double(red), g: Double(green), b: Double(blue), a: Double(opacity))) }
        init(_ c: RGBA) { linearRed = Color.lin(c.r); linearGreen = Color.lin(c.g); linearBlue = Color.lin(c.b); opacity = Float(c.a) }
        var rgba: RGBA { RGBA(r: red_, g: Color.srgb(linearGreen), b: Color.srgb(linearBlue), a: Double(opacity)) }
        private var red_: Double { Color.srgb(linearRed) }
        public var red: Float { Float(red_) }
        public var green: Float { Float(Color.srgb(linearGreen)) }
        public var blue: Float { Float(Color.srgb(linearBlue)) }
        public var cgColor: CGColor { Color(rgba).ns.cgColor }
        func paint(_ e: EnvironmentValues) -> Paint { .color(rgba) }
    }
    public func resolve(in environment: EnvironmentValues) -> Resolved { Resolved(isAccent ? environment.accent.rgba : rgba) }
    public enum RGBColorSpace: Sendable { case sRGB, sRGBLinear, displayP3 }
    public init(_ space: RGBColorSpace = .sRGB, red: Double, green: Double, blue: Double, opacity: Double = 1) { self.init { RGBA(r: red, g: green, b: blue, a: opacity) } }
    public init(_ space: RGBColorSpace = .sRGB, white: Double, opacity: Double = 1) { self.init { RGBA(r: white, g: white, b: white, a: opacity) } }
    public init(hue h: Double, saturation s: Double, brightness v: Double, opacity: Double = 1) {
        self.init {
            func f(_ n: Double) -> Double { let k = (n + h * 6).truncatingRemainder(dividingBy: 6); return v - v * s * max(0, min(k, 4 - k, 1)) }
            return RGBA(r: f(5), g: f(3), b: f(1), a: opacity)
        }
    }
    static func hex(_ x: Int, _ a: Double = 1) -> Color { Color { RGBA(r: Double(x >> 16 & 255) / 255, g: Double(x >> 8 & 255) / 255, b: Double(x & 255) / 255, a: a) } }
    public static let clear = Color.hex(0, 0)
    public static let black = Color.hex(0)
    public static let white = Color.hex(0xFFFFFF)
    public static let gray = Color.hex(0x8E8E93)
    public static let red = Color.hex(0xFF3B30)
    public static let green = Color.hex(0x28CD41)
    public static let blue = Color.hex(0x007AFF)
    public static let orange = Color.hex(0xFF9500)
    public static let yellow = Color.hex(0xFFCC00)
    public static let pink = Color.hex(0xFF2D55)
    public static let purple = Color.hex(0xAF52DE)
    public static let primary = Color.hex(0, 0.85)
    public static let secondary = Color.hex(0, 0.5)
    public static let teal = Color.hex(0x59ADC4), cyan = Color.hex(0x55BEF0), mint = Color.hex(0x00C7BE), brown = Color.hex(0xA2845E), indigo = Color.hex(0x5856D6)
    public static let accentColor: Color = { let c = Color.hex(0x007AFF); c.provider.accent = true; return c }()
    public func opacity(_ o: Double) -> Color { let p = provider; return Color { var c = p.get(); c.a *= o; return c } }
}

@_silgen_name("pow") func pow(_ x: Double, _ y: Double) -> Double
extension NSColor { public convenience init(_ color: Color) { let c = color.rgba; self.init(srgbRed: CGFloat(c.r), green: CGFloat(c.g), blue: CGFloat(c.b), alpha: CGFloat(c.a)) } }

// MARK: font

@usableFromInline class AnyFontBox {
    let size: Double, bold: Bool, mono: Bool, italic: Bool
    init(_ s: Double, _ b: Bool, _ m: Bool = false, _ i: Bool = false) { size = s; bold = b; mono = m; italic = i }
    /// For `wm_text`.
    var flags: Int32 { (bold ? 1 : 0) | (mono ? 64 : 0) | (italic ? 128 : 0) }
}
extension AnyFontBox: @unchecked Sendable {}
@_silgen_name("wm_font_ns") func wm_font_ns(_ f: UnsafeRawPointer, _ out: UnsafeMutablePointer<Double>)
@frozen public struct Font: Hashable, Sendable {
    @usableFromInline var provider: AnyFontBox
    init(_ s: Double, _ b: Bool = false, _ m: Bool = false, _ i: Bool = false) { provider = AnyFontBox(s, b, m, i) }
    public static func == (a: Font, b: Font) -> Bool { a.provider.size == b.provider.size && a.provider.flags == b.provider.flags }
    public func hash(into h: inout Hasher) { h.combine(provider.size) }
    public init(_ font: CTFont) {
        var o = [13.0, 0.0, 0.0]
        wm_font_ns(Unmanaged.passUnretained(font).toOpaque(), &o)
        self.init(o[0], o[1] != 0, o[2] != 0)
    }
    public enum TextStyle: CaseIterable, Sendable {
        case largeTitle, title, title2, title3, headline, subheadline, body, callout, footnote, caption, caption2
        var font: Font {
            switch self {
            case .largeTitle: return .largeTitle; case .title: return .title; case .title2: return .title2; case .title3: return .title3; case .headline: return .headline; case .subheadline: return .subheadline
            case .body: return .body; case .callout: return .callout; case .footnote: return .footnote; case .caption: return .caption; case .caption2: return .caption2
            }
        }
    }
    public static let largeTitle = Font(26), title = Font(22), title2 = Font(17), title3 = Font(15), headline = Font(13, true), subheadline = Font(11)
    public static let body = Font(13), callout = Font(12), footnote = Font(10), caption = Font(10), caption2 = Font(10)
    public enum Design: Hashable, Sendable { case `default`, serif, rounded, monospaced }
    public enum Leading: Hashable, Sendable { case standard, tight, loose }
    public struct Width: Hashable, Sendable { public var value: CGFloat; public init(_ value: CGFloat) { self.value = value }; public static let compressed = Width(-0.2), condensed = Width(-0.1), standard = Width(0), expanded = Width(0.2) }
    @frozen public struct Weight: Hashable, Sendable {
        var value: CGFloat
        public static let ultraLight = Weight(value: -0.8), thin = Weight(value: -0.6), light = Weight(value: -0.4)
        public static let regular = Weight(value: 0), medium = Weight(value: 0.23), semibold = Weight(value: 0.3)
        public static let bold = Weight(value: 0.4), heavy = Weight(value: 0.56), black = Weight(value: 0.62)
        var isBold: Bool { value.native >= 0.3 }
    }
    public static func system(size: CGFloat, weight: Weight = .regular, design: Design = .default) -> Font { Font(size.native, weight.isBold, design == .monospaced) }
    @_disfavoredOverload public static func system(size: CGFloat, weight: Weight? = nil, design: Design? = nil) -> Font { Font(size.native, weight?.isBold ?? false, design == .monospaced) }
    public static func system(_ style: TextStyle, design: Design = .default) -> Font { system(style, design: design, weight: nil) }
    @_disfavoredOverload public static func system(_ style: TextStyle, design: Design? = nil, weight: Weight? = nil) -> Font { let f = style.font.provider; return Font(f.size, weight?.isBold ?? f.bold, design == .monospaced) }
    public static func custom(_ name: String, size: CGFloat) -> Font { Font(size.native, name.hasSuffix("Bold"), name.hasPrefix("Menlo") || name.hasPrefix("Courier") || name.hasPrefix("SFMono")) }
    public static func custom(_ name: String, fixedSize: CGFloat) -> Font { custom(name, size: fixedSize) }
    public static func custom(_ name: String, size: CGFloat, relativeTo textStyle: TextStyle) -> Font { custom(name, size: size) }
    func with(bold: Bool? = nil, mono: Bool? = nil, italic: Bool? = nil) -> Font { let p = provider; return Font(p.size, bold ?? p.bold, mono ?? p.mono, italic ?? p.italic) }
    public func weight(_ w: Weight) -> Font { with(bold: w.isBold) }
    public func bold() -> Font { with(bold: true) }
    public func italic() -> Font { with(italic: true) }
    public func monospaced() -> Font { with(mono: true) }
    public func monospacedDigit() -> Font { self }
    public func smallCaps() -> Font { self }
    public func leading(_ leading: Leading) -> Font { self }
    public func width(_ width: Width) -> Font { self }
}

// MARK: more enumerations

public enum ControlSize: CaseIterable, Sendable { case mini, small, regular, large, extraLarge }
public enum LayoutDirection: Hashable, CaseIterable, Sendable { case leftToRight, rightToLeft }
public enum ControlActiveState: Equatable, CaseIterable, Sendable { case key, active, inactive }
public enum ScenePhase: Comparable, Sendable { case background, inactive, active }
public enum SidebarRowSize: Sendable { case small, medium, large }
public enum ColorSchemeContrast: CaseIterable, Sendable { case standard, increased }
public struct SymbolRenderingMode: Sendable { var n = 0; public static let monochrome = Self(), multicolor = Self(n: 1), hierarchical = Self(n: 2), palette = Self(n: 3) }
public struct SymbolColorRenderingMode: Equatable, Sendable { var n = 0; public static let flat = Self(), gradient = Self(n: 1) }
public struct SymbolVariants: Hashable, Sendable { var n = ""; public static let none = Self(), circle = Self(n: ".circle"), square = Self(n: ".square"), rectangle = Self(n: ".rectangle"), fill = Self(n: ".fill"), slash = Self(n: ".slash") }
