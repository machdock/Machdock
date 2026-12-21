// Geometry, paths, shapes and the styles they are filled with.
import Foundation

// MARK: small geometry

@frozen public struct Angle: Hashable, Comparable, Sendable {
    public var radians: Double
    @inlinable public var degrees: Double { get { radians * (180.0 / .pi) } set { radians = newValue * (.pi / 180.0) } }
    @inlinable public init() { self.init(radians: 0.0) }
    @inlinable public init(radians: Double) { self.radians = radians }
    @inlinable public init(degrees: Double) { self.init(radians: degrees * (.pi / 180.0)) }
    @inlinable public static func radians(_ radians: Double) -> Angle { Angle(radians: radians) }
    @inlinable public static func degrees(_ degrees: Double) -> Angle { Angle(degrees: degrees) }
    @inlinable public static func < (a: Angle, b: Angle) -> Bool { a.radians < b.radians }
    public static func == (a: Angle, b: Angle) -> Bool { a.radians == b.radians }
}
extension Angle: Animatable {
    public var animatableData: Double { get { radians * 128 } set { radians = newValue / 128 } }
    public static var zero: Angle { Angle() }
}
@frozen public struct UnitPoint: Hashable, Sendable {
    public var x: CGFloat, y: CGFloat
    @inlinable public init() { self.init(x: 0, y: 0) }
    @inlinable public init(x: CGFloat, y: CGFloat) { self.x = x; self.y = y }
    public static let zero = UnitPoint(), center = UnitPoint(x: 0.5, y: 0.5)
    public static let leading = UnitPoint(x: 0, y: 0.5), trailing = UnitPoint(x: 1, y: 0.5)
    public static let top = UnitPoint(x: 0.5, y: 0), bottom = UnitPoint(x: 0.5, y: 1)
    public static let topLeading = UnitPoint(x: 0, y: 0), topTrailing = UnitPoint(x: 1, y: 0)
    public static let bottomLeading = UnitPoint(x: 0, y: 1), bottomTrailing = UnitPoint(x: 1, y: 1)
    var alignment: Alignment {
        func h(_ v: CGFloat) -> UInt { v.native < 0.25 ? 0 : v.native > 0.75 ? 2 : 1 }
        return Alignment(horizontal: HorizontalAlignment(key: AlignmentKey(h(x))), vertical: VerticalAlignment(key: AlignmentKey(h(y))))
    }
}
@frozen public struct ProjectionTransform: Equatable {
    public var m11: CGFloat = 1, m12: CGFloat = 0, m13: CGFloat = 0
    public var m21: CGFloat = 0, m22: CGFloat = 1, m23: CGFloat = 0
    public var m31: CGFloat = 0, m32: CGFloat = 0, m33: CGFloat = 1
    @inlinable public init() {}
    @inlinable public init(_ m: CGAffineTransform) { m11 = m.a; m12 = m.b; m21 = m.c; m22 = m.d; m31 = m.tx; m32 = m.ty }
    public var isIdentity: Bool { self == ProjectionTransform() }
    var aff: Aff { Aff(m11.native, m12.native, m21.native, m22.native, m31.native, m32.native) }
}
extension CGAffineTransform {
    static var same: CGAffineTransform { var t = CGAffineTransform(); t.a = 1; t.d = 1; return t }
    /// What the default arguments above look like from outside.
    @usableFromInline static var _identity: CGAffineTransform { same }
}
/// Affine map in plain doubles, like CGAffineTransform.
struct Aff {
    var a = 1.0, b = 0.0, c = 0.0, d = 1.0, x = 0.0, y = 0.0
    init() {}
    init(_ a: Double, _ b: Double, _ c: Double, _ d: Double, _ x: Double, _ y: Double) { self.a = a; self.b = b; self.c = c; self.d = d; self.x = x; self.y = y }
    init(_ t: CGAffineTransform) { self.init(t.a.native, t.b.native, t.c.native, t.d.native, t.tx.native, t.ty.native) }
    static func move(_ x: Double, _ y: Double) -> Aff { Aff(1, 0, 0, 1, x, y) }
    static func scale(_ x: Double, _ y: Double) -> Aff { Aff(x, 0, 0, y, 0, 0) }
    static func turn(_ r: Double) -> Aff { let (s, c) = (wm_sin(r), wm_cos(r)); return Aff(c, s, -s, c, 0, 0) }
    func then(_ o: Aff) -> Aff { Aff(a * o.a + b * o.c, a * o.b + b * o.d, c * o.a + d * o.c, c * o.b + d * o.d, x * o.a + y * o.c + o.x, x * o.b + y * o.d + o.y) }
    func pt(_ p: (Double, Double)) -> (Double, Double) { (a * p.0 + c * p.1 + x, b * p.0 + d * p.1 + y) }
    /// Apply around the point (px, py).
    func around(_ px: Double, _ py: Double) -> Aff { Aff.move(-px, -py).then(self).then(.move(px, py)) }
    var list: [Double] { [a, b, c, d, x, y] }
}
@_silgen_name("sin") func wm_sin(_ x: Double) -> Double
@_silgen_name("cos") func wm_cos(_ x: Double) -> Double
@_silgen_name("tan") func wm_tan(_ x: Double) -> Double

extension CGRect {
    init(_ r: R) { self.init(); origin.x = CGFloat(r.x); origin.y = CGFloat(r.y); size.width = CGFloat(r.w); size.height = CGFloat(r.h) }
    var r: R { R(x: origin.x.native, y: origin.y.native, w: size.width.native, h: size.height.native) }
}
extension CGSize { init(_ s: Sz) { self.init(); width = CGFloat(s.w); height = CGFloat(s.h) } }
extension CGPoint {
    init(_ x: Double, _ y: Double) { self.init(); self.x = CGFloat(x); self.y = CGFloat(y) }
}

@frozen public struct ProposedViewSize: Equatable, Sendable {
    public var width: CGFloat?, height: CGFloat?
    public static let zero = ProposedViewSize(width: 0, height: 0)
    public static let unspecified = ProposedViewSize(width: nil, height: nil)
    public static let infinity = ProposedViewSize(width: CGFloat(Double.infinity), height: CGFloat(Double.infinity))
    @inlinable public init(width: CGFloat?, height: CGFloat?) { self.width = width; self.height = height }
    @inlinable public init(_ size: CGSize) { self.init(width: size.width, height: size.height) }
    public func replacingUnspecifiedDimensions(by size: CGSize = CGSize(width: 10, height: 10)) -> CGSize { var s = size; if let w = width { s.width = w }; if let h = height { s.height = h }; return s }
    init(_ p: Prop) { self.init(width: p.w.map { CGFloat($0) }, height: p.h.map { CGFloat($0) }) }
    var prop: Prop { Prop(w: width?.native, h: height?.native) }
}
public struct _ProposedSize { var p = Prop() }

// MARK: animatable data

public protocol VectorArithmetic: AdditiveArithmetic {
    mutating func scale(by rhs: Double)
    var magnitudeSquared: Double { get }
}
extension Double: VectorArithmetic { public mutating func scale(by rhs: Double) { self *= rhs }; public var magnitudeSquared: Double { self * self } }
extension Float: VectorArithmetic { public mutating func scale(by rhs: Double) { self *= Float(rhs) }; public var magnitudeSquared: Double { Double(self * self) } }
extension CGFloat: VectorArithmetic { public mutating func scale(by rhs: Double) { native *= rhs }; public var magnitudeSquared: Double { native * native } }
@frozen public struct EmptyAnimatableData: VectorArithmetic, Sendable {
    @inlinable public init() {}
    @inlinable public static var zero: EmptyAnimatableData { .init() }
    @inlinable public static func += (a: inout EmptyAnimatableData, b: EmptyAnimatableData) {}
    @inlinable public static func -= (a: inout EmptyAnimatableData, b: EmptyAnimatableData) {}
    @inlinable public static func + (a: EmptyAnimatableData, b: EmptyAnimatableData) -> EmptyAnimatableData { .zero }
    @inlinable public static func - (a: EmptyAnimatableData, b: EmptyAnimatableData) -> EmptyAnimatableData { .zero }
    @inlinable public mutating func scale(by rhs: Double) {}
    @inlinable public var magnitudeSquared: Double { 0 }
    public static func == (a: EmptyAnimatableData, b: EmptyAnimatableData) -> Bool { true }
}
@frozen public struct AnimatablePair<First: VectorArithmetic, Second: VectorArithmetic>: VectorArithmetic {
    public var first: First, second: Second
    @inlinable public init(_ first: First, _ second: Second) { self.first = first; self.second = second }
    public static var zero: AnimatablePair { .init(.zero, .zero) }
    public static func += (a: inout AnimatablePair, b: AnimatablePair) { a.first += b.first; a.second += b.second }
    public static func -= (a: inout AnimatablePair, b: AnimatablePair) { a.first -= b.first; a.second -= b.second }
    public static func + (a: AnimatablePair, b: AnimatablePair) -> AnimatablePair { .init(a.first + b.first, a.second + b.second) }
    public static func - (a: AnimatablePair, b: AnimatablePair) -> AnimatablePair { .init(a.first - b.first, a.second - b.second) }
    public mutating func scale(by rhs: Double) { first.scale(by: rhs); second.scale(by: rhs) }
    public var magnitudeSquared: Double { first.magnitudeSquared + second.magnitudeSquared }
    public static func == (a: AnimatablePair, b: AnimatablePair) -> Bool { a.first == b.first && a.second == b.second }
}
public protocol Animatable {
    associatedtype AnimatableData: VectorArithmetic
    var animatableData: AnimatableData { get set }
    static func _makeAnimatable(value: inout _GraphValue<Self>, inputs: _GraphInputs)
}
extension Animatable { public static func _makeAnimatable(value: inout _GraphValue<Self>, inputs: _GraphInputs) {} }
extension Animatable where AnimatableData == EmptyAnimatableData {
    public var animatableData: EmptyAnimatableData { @inlinable get { EmptyAnimatableData() } @inlinable set {} }
    public static func _makeAnimatable(value: inout _GraphValue<Self>, inputs: _GraphInputs) {}
}

// MARK: path

/// Path pieces as numbers: 0 x y | 1 x y | 2 ax ay bx by x y | 3 (close), already flattened for Machdock.
@frozen public struct Path: Equatable, @unchecked Sendable {
    @usableFromInline final class PathBox: Equatable {
        var v: [Double]
        init(_ v: [Double]) { self.v = v }
        @usableFromInline static func == (a: PathBox, b: PathBox) -> Bool { a.v == b.v }
    }
    @usableFromInline @frozen enum Storage: Equatable {
        case empty
        case rect(CGRect)
        case ellipse(CGRect)
        case path(PathBox)
        @usableFromInline static func == (a: Storage, b: Storage) -> Bool { Path(a).nums == Path(b).nums }
    }
    @usableFromInline var storage: Storage
    init(_ s: Storage) { storage = s }
    init(nums v: [Double]) { storage = v.isEmpty ? .empty : .path(PathBox(v)) }
    public init() { storage = .empty }
    public init(_ rect: CGRect) { storage = .rect(rect) }
    public init(ellipseIn rect: CGRect) { storage = .ellipse(rect) }
    public init(roundedRect rect: CGRect, cornerSize: CGSize, style: RoundedCornerStyle = .continuous) { self.init(nums: Path.round(rect.r, [cornerSize.width.native, cornerSize.width.native, cornerSize.width.native, cornerSize.width.native])) }
    public init(roundedRect rect: CGRect, cornerRadius: CGFloat, style: RoundedCornerStyle = .continuous) { self.init(roundedRect: rect, cornerSize: CGSize(Sz(w: cornerRadius.native, h: cornerRadius.native)), style: style) }
    public init(roundedRect rect: CGRect, cornerRadii: RectangleCornerRadii, style: RoundedCornerStyle = .continuous) { self.init(nums: Path.round(rect.r, cornerRadii.list)) }
    public init(_ path: CGPath) { self.init(nums: pathNumbers(path)) }
    public init(_ callback: (inout Path) -> Void) { self.init(); callback(&self) }
    public var cgPath: CGPath { nums.withUnsafeBufferPointer { Unmanaged<CGPath>.fromOpaque(wm_path_make($0.baseAddress!, Int32($0.count))).takeRetainedValue() } }
    public static func == (a: Path, b: Path) -> Bool { a.storage == b.storage }
    public var isEmpty: Bool { nums.isEmpty }

    static let K = 0.5522847498
    static func oval(_ r: R) -> [Double] {
        let (cx, cy, rx, ry) = (r.x + r.w / 2, r.y + r.h / 2, r.w / 2, r.h / 2), k = K
        var v = [0, cx + rx, cy]
        v += [2, cx + rx, cy + ry * k, cx + rx * k, cy + ry, cx, cy + ry]
        v += [2, cx - rx * k, cy + ry, cx - rx, cy + ry * k, cx - rx, cy]
        v += [2, cx - rx, cy - ry * k, cx - rx * k, cy - ry, cx, cy - ry]
        v += [2, cx + rx * k, cy - ry, cx + rx, cy - ry * k, cx + rx, cy, 3]
        return v
    }
    /// Corner radii: top left, top right, bottom right, bottom left.
    static func round(_ r: R, _ rad: [Double]) -> [Double] {
        let m = max(min(r.w, r.h) / 2, 0), c = rad.map { min(max($0, 0), m) }, k = 1 - K
        let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h)
        var v = [0, x0 + c[0], y0, 1, x1 - c[1], y0]
        v += [2, x1 - c[1] * k, y0, x1, y0 + c[1] * k, x1, y0 + c[1], 1, x1, y1 - c[2]]
        v += [2, x1, y1 - c[2] * k, x1 - c[2] * k, y1, x1 - c[2], y1, 1, x0 + c[3], y1]
        v += [2, x0 + c[3] * k, y1, x0, y1 - c[3] * k, x0, y1 - c[3], 1, x0, y0 + c[0]]
        v += [2, x0, y0 + c[0] * k, x0 + c[0] * k, y0, x0 + c[0], y0, 3]
        return v
    }
    static func box(_ r: R) -> [Double] { [0, r.x, r.y, 1, r.x + r.w, r.y, 1, r.x + r.w, r.y + r.h, 1, r.x, r.y + r.h, 3] }
    var nums: [Double] {
        switch storage {
        case .empty: return []
        case .rect(let r): return Path.box(r.r)
        case .ellipse(let r): return Path.oval(r.r)
        case .path(let b): return b.v
        }
    }
    private mutating func add(_ v: [Double]) {
        if case .path(let b) = storage {
            var w = b.v
            if isKnownUniquelyReferenced(&storage.box) { b.v = []; w += v; b.v = w } else { storage = .path(PathBox(w + v)) }
        } else { storage = .path(PathBox(nums + v)) }
    }
    static func walk(_ v: [Double], _ f: (Int, ArraySlice<Double>) -> Void) {
        var i = 0
        while i < v.count { let k = Int(v[i]), n = k == 2 ? 6 : k == 3 ? 0 : 2; f(k, v[(i + 1)..<(i + 1 + n)]); i += 1 + n }
    }
    static func map(_ v: [Double], _ t: Aff) -> [Double] {
        var out: [Double] = []
        walk(v) { k, a in
            out.append(Double(k))
            var i = a.startIndex
            while i < a.endIndex { let p = t.pt((a[i], a[i + 1])); out.append(p.0); out.append(p.1); i += 2 }
        }
        return out
    }
    var end: (Double, Double)? {
        var start = (0.0, 0.0), cur: (Double, Double)?
        Path.walk(nums) { k, a in
            if k == 3 { cur = start } else { cur = (a[a.endIndex - 2], a[a.endIndex - 1]); if k == 0 { start = cur! } }
        }
        return cur
    }
    public var currentPoint: CGPoint? { end.map { CGPoint($0.0, $0.1) } }
    public var boundingRect: CGRect {
        var x0 = Double.infinity, y0 = Double.infinity, x1 = -Double.infinity, y1 = -Double.infinity
        Path.walk(nums) { _, a in
            var i = a.startIndex
            while i < a.endIndex { x0 = min(x0, a[i]); x1 = max(x1, a[i]); y0 = min(y0, a[i + 1]); y1 = max(y1, a[i + 1]); i += 2 }
        }
        return x0 > x1 ? CGRect() : CGRect(R(x: x0, y: y0, w: x1 - x0, h: y1 - y0))
    }
    public func contains(_ p: CGPoint, eoFill: Bool = false) -> Bool { let b = boundingRect.r; return p.x.native >= b.x && p.y.native >= b.y && p.x.native < b.x + b.w && p.y.native < b.y + b.h }
    public mutating func move(to p: CGPoint) { add([0, p.x.native, p.y.native]) }
    public mutating func addLine(to p: CGPoint) { add([1, p.x.native, p.y.native]) }
    public mutating func addQuadCurve(to p: CGPoint, control c: CGPoint) {
        let s = end ?? (c.x.native, c.y.native), (cx, cy, x, y) = (c.x.native, c.y.native, p.x.native, p.y.native)
        add([2, s.0 + (cx - s.0) * 2 / 3, s.1 + (cy - s.1) * 2 / 3, x + (cx - x) * 2 / 3, y + (cy - y) * 2 / 3, x, y])
    }
    public mutating func addCurve(to p: CGPoint, control1 a: CGPoint, control2 b: CGPoint) { add([2, a.x.native, a.y.native, b.x.native, b.y.native, p.x.native, p.y.native]) }
    public mutating func closeSubpath() { add([3]) }
    public mutating func addRect(_ rect: CGRect, transform: CGAffineTransform = ._identity) { add(Path.map(Path.box(rect.r), Aff(transform))) }
    public mutating func addRects(_ rects: [CGRect], transform: CGAffineTransform = ._identity) { for r in rects { addRect(r, transform: transform) } }
    public mutating func addRoundedRect(in rect: CGRect, cornerSize: CGSize, style: RoundedCornerStyle = .continuous, transform: CGAffineTransform = ._identity) { let w = cornerSize.width.native; add(Path.map(Path.round(rect.r, [w, w, w, w]), Aff(transform))) }
    public mutating func addEllipse(in rect: CGRect, transform: CGAffineTransform = ._identity) { add(Path.map(Path.oval(rect.r), Aff(transform))) }
    public mutating func addLines(_ lines: [CGPoint]) { for (i, p) in lines.enumerated() { if i == 0 { move(to: p) } else { addLine(to: p) } } }
    public mutating func addPath(_ path: Path, transform: CGAffineTransform = ._identity) { add(Path.map(path.nums, Aff(transform))) }
    public mutating func addRelativeArc(center: CGPoint, radius: CGFloat, startAngle: Angle, delta: Angle, transform: CGAffineTransform = ._identity) { arc(center, radius, startAngle.radians, delta.radians, Aff(transform)) }
    public mutating func addArc(center: CGPoint, radius: CGFloat, startAngle: Angle, endAngle: Angle, clockwise: Bool, transform: CGAffineTransform = ._identity) {
        let tau = 2 * Double.pi, d = endAngle.radians - startAngle.radians
        var s = d.truncatingRemainder(dividingBy: tau)
        if clockwise { if s > 0 { s -= tau }; if abs(d) >= tau { s = -tau } } else { if s < 0 { s += tau }; if abs(d) >= tau { s = tau } }
        arc(center, radius, startAngle.radians, s, Aff(transform))
    }
    private mutating func arc(_ c: CGPoint, _ radius: CGFloat, _ from: Double, _ sweep: Double, _ t: Aff) {
        let r = radius.native, n = max((abs(sweep) / (Double.pi / 2)).rounded(.up), 1), step = sweep / n, k = 4.0 / 3 * wm_tan(step / 4) * r
        func at(_ a: Double) -> (Double, Double) { (c.x.native + r * wm_cos(a), c.y.native + r * wm_sin(a)) }
        let s = at(from)
        var v = [end == nil ? 0 : 1, s.0, s.1]
        for i in 0..<Int(n) {
            let a = from + step * Double(i), b = a + step, p = at(a), q = at(b)
            v += [2, p.0 - k * wm_sin(a), p.1 + k * wm_cos(a), q.0 + k * wm_sin(b), q.1 - k * wm_cos(b), q.0, q.1]
        }
        add(Path.map(v, t))
    }
    public mutating func addArc(tangent1End p1: CGPoint, tangent2End p2: CGPoint, radius: CGFloat, transform: CGAffineTransform = ._identity) { addQuadCurve(to: p2, control: p1) }
    public func applying(_ transform: CGAffineTransform) -> Path { Path(nums: Path.map(nums, Aff(transform))) }
    public func offsetBy(dx: CGFloat, dy: CGFloat) -> Path { Path(nums: Path.map(nums, .move(dx.native, dy.native))) }
    public func union(_ other: Path, eoFill: Bool = false) -> Path { Path(nums: nums + other.nums) }
    public func strokedPath(_ style: StrokeStyle) -> Path { self }
    /// The part between two fractions of the length.
    public func trimmedPath(from: CGFloat, to: CGFloat) -> Path {
        let (a, b) = (max(from.native, 0), min(to.native, 1))
        if a <= 0, b >= 1 { return self }
        if b <= a { return Path() }
        var lines: [[(Double, Double)]] = [], start = (0.0, 0.0)
        Path.walk(nums) { k, v in
            let i = v.startIndex
            switch k {
            case 0: start = (v[i], v[i + 1]); lines.append([start])
            case 1: if lines.isEmpty { lines.append([]) }; lines[lines.count - 1].append((v[i], v[i + 1]))
            case 2:
                guard let p = lines.last?.last else { return }
                for j in 1...16 {
                    let t = Double(j) / 16, u = 1 - t
                    let x = u * u * u * p.0 + 3 * u * u * t * v[i] + 3 * u * t * t * v[i + 2] + t * t * t * v[i + 4]
                    let y = u * u * u * p.1 + 3 * u * u * t * v[i + 1] + 3 * u * t * t * v[i + 3] + t * t * t * v[i + 5]
                    lines[lines.count - 1].append((x, y))
                }
            default: if !lines.isEmpty { lines[lines.count - 1].append(start) }
            }
        }
        func dist(_ p: (Double, Double), _ q: (Double, Double)) -> Double { ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)).squareRoot() }
        var total = 0.0
        for l in lines { for i in 1..<max(l.count, 1) { total += dist(l[i - 1], l[i]) } }
        var at = 0.0, out: [Double] = []
        let lo = a * total, hi = b * total
        for l in lines {
            var open = false
            for i in 1..<max(l.count, 1) {
                let p = l[i - 1], q = l[i], d = dist(p, q)
                let s = max(lo - at, 0), e = min(hi - at, d)
                if d > 0, e > s {
                    func mix(_ t: Double) -> [Double] { [p.0 + (q.0 - p.0) * t / d, p.1 + (q.1 - p.1) * t / d] }
                    if !open { out += [0] + mix(s); open = true }
                    out += [1] + mix(e)
                }
                at += d
            }
        }
        return Path(nums: out)
    }
}
extension Path.Storage {
    fileprivate var box: Path.PathBox {
        get { if case .path(let b) = self { return b }; return Path.PathBox([]) }
        set { self = .path(newValue) }
    }
}
func pathNumbers(_ p: CGPath) -> [Double] {
    let o = Unmanaged.passUnretained(p).toOpaque(), n = Int(wm_path_read(o, nil, 0))
    var v = [Double](repeating: 0, count: n)
    if n > 0 { _ = wm_path_read(o, &v, Int32(n)) }
    return v
}

// MARK: styles

public struct _ShapeStyle_Shape { var dummy = 0 }
public struct _ShapeStyle_ShapeType { var dummy = 0 }
public protocol ShapeStyle: Sendable {
    associatedtype Resolved: ShapeStyle = Never
    func resolve(in environment: EnvironmentValues) -> Resolved
    func _apply(to shape: inout _ShapeStyle_Shape)
    static func _apply(to type: inout _ShapeStyle_ShapeType)
}
extension ShapeStyle { public func _apply(to shape: inout _ShapeStyle_Shape) {}; public static func _apply(to type: inout _ShapeStyle_ShapeType) {} }
extension ShapeStyle where Resolved == Never { public func resolve(in environment: EnvironmentValues) -> Never { fatalError() } }
extension Never: ShapeStyle { public typealias Resolved = Never }
/// What Machdock paints with.
enum Paint {
    case color(RGBA)
    case linear([(Double, RGBA)], UnitPoint, UnitPoint)
    case radial([(Double, RGBA)], UnitPoint, Double, Double)
    func faded(_ o: Double) -> Paint {
        func f(_ c: RGBA) -> RGBA { var c = c; c.a *= o; return c }
        switch self {
        case .color(let c): return .color(f(c))
        case .linear(let s, let a, let b): return .linear(s.map { ($0.0, f($0.1)) }, a, b)
        case .radial(let s, let a, let r, let q): return .radial(s.map { ($0.0, f($0.1)) }, a, r, q)
        }
    }
    /// One colour for things that only know one (text, symbols).
    var flat: RGBA {
        switch self {
        case .color(let c): return c
        case .linear(let s, _, _), .radial(let s, _, _, _): return s.isEmpty ? RGBA() : s[s.count / 2].1
        }
    }
    func numbers(_ r: R) -> [Double] {
        func st(_ s: [(Double, RGBA)]) -> [Double] { [Double(s.count)] + s.flatMap { [$0.0, $0.1.r, $0.1.g, $0.1.b, $0.1.a] } }
        func at(_ p: UnitPoint) -> [Double] { [r.x + r.w * p.x.native, r.y + r.h * p.y.native] }
        switch self {
        case .color(let c): return [0, c.r, c.g, c.b, c.a]
        case .linear(let s, let a, let b): return [1] + at(a) + at(b) + st(s)
        case .radial(let s, let c, let a, let b): return [2] + at(c) + [a, b] + st(s)
        }
    }
}
protocol Paintable { func paint(_ e: EnvironmentValues) -> Paint }
func paint<S: ShapeStyle>(of s: S, _ e: EnvironmentValues) -> Paint {
    if let p = s as? Paintable { return p.paint(e) }
    if S.Resolved.self == Never.self { log("SwiftUI: Füllung \(S.self) wird noch nicht dargestellt"); return .color(RGBA(a: 0.3)) }
    return paint(of: s.resolve(in: e), e)
}

extension Color: ShapeStyle, Paintable { func paint(_ e: EnvironmentValues) -> Paint { .color(isAccent ? e.accent.rgba : rgba) } }
@frozen public struct ForegroundStyle: ShapeStyle, Paintable { @inlinable public init() {}; func paint(_ e: EnvironmentValues) -> Paint { e.foreground } }
@frozen public struct BackgroundStyle: ShapeStyle, Paintable { @inlinable public init() {}; func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(r: 0.96, g: 0.96, b: 0.96)) } }
@frozen public struct _ImplicitShapeStyle: ShapeStyle, Paintable { @inlinable init() {}; func paint(_ e: EnvironmentValues) -> Paint { e.foreground } }
@frozen public struct FillShapeStyle: ShapeStyle, Paintable { @inlinable public init() {}; func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(a: 0.1)) } }
@frozen public struct WindowBackgroundShapeStyle: ShapeStyle, Paintable { public init() {}; func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(r: 0.93, g: 0.93, b: 0.93)) } }
@frozen public struct PlaceholderTextShapeStyle: ShapeStyle, Paintable { public init() {}; func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(a: 0.25)) } }
public struct SeparatorShapeStyle: ShapeStyle, Paintable { public init() {}; func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(a: 0.13)) } }
public struct TintShapeStyle: ShapeStyle, Paintable { public init() {}; func paint(_ e: EnvironmentValues) -> Paint { e.tintPaint } }
public struct LinkShapeStyle: ShapeStyle, Paintable { public init() {}; func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(r: 0, g: 0.41, b: 0.85)) } }
public struct SelectionShapeStyle: ShapeStyle, Paintable { public init() {}; func paint(_ e: EnvironmentValues) -> Paint { e.tintPaint } }
@frozen public struct HierarchicalShapeStyle: ShapeStyle, Paintable {
    @usableFromInline var id: UInt32
    @inlinable init(id: UInt32) { self.id = id }
    public static let primary = HierarchicalShapeStyle(id: 0), secondary = HierarchicalShapeStyle(id: 1), tertiary = HierarchicalShapeStyle(id: 2)
    public static let quaternary = HierarchicalShapeStyle(id: 3), quinary = HierarchicalShapeStyle(id: 4)
    static func part(_ n: Int) -> Double { [1, 0.59, 0.3, 0.18, 0.09][min(max(n, 0), 4)] }
    func paint(_ e: EnvironmentValues) -> Paint { e.foreground.faded(HierarchicalShapeStyle.part(Int(id))) }
}
@frozen public struct HierarchicalShapeStyleModifier<Base: ShapeStyle>: ShapeStyle, Paintable {
    @usableFromInline var base: Base
    @usableFromInline var level: Int
    @inlinable init(base: Base, level: Int) { self.base = base; self.level = level }
    func paint(_ e: EnvironmentValues) -> Paint { SwiftUI.paint(of: base, e).faded(HierarchicalShapeStyle.part(level)) }
}
@frozen public struct _OpacityShapeStyle<Style: ShapeStyle>: ShapeStyle, Paintable {
    public var style: Style
    public var opacity: Float
    @inlinable public init(style: Style, opacity: Float) { self.style = style; self.opacity = opacity }
    func paint(_ e: EnvironmentValues) -> Paint { SwiftUI.paint(of: style, e).faded(Double(opacity)) }
}
@frozen public struct _BlendModeShapeStyle<Style: ShapeStyle>: ShapeStyle, Paintable {
    public var style: Style
    public var blendMode: BlendMode
    @inlinable public init(style: Style, blendMode: BlendMode) { self.style = style; self.blendMode = blendMode }
    func paint(_ e: EnvironmentValues) -> Paint { SwiftUI.paint(of: style, e) }
}
public struct ShadowStyle: Equatable, Sendable {
    var color: Color, radius: CGFloat, x: CGFloat, y: CGFloat, inner: Bool
    public static func drop(color: Color = Color(.sRGBLinear, white: 0, opacity: 0.33), radius: CGFloat, x: CGFloat = 0, y: CGFloat = 0) -> ShadowStyle { .init(color: color, radius: radius, x: x, y: y, inner: false) }
    public static func inner(color: Color = Color(.sRGBLinear, white: 0, opacity: 0.55), radius: CGFloat, x: CGFloat = 0, y: CGFloat = 0) -> ShadowStyle { .init(color: color, radius: radius, x: x, y: y, inner: true) }
}
@frozen public struct _ShadowShapeStyle<Style: ShapeStyle>: ShapeStyle, Paintable {
    public var style: Style
    public var shadowStyle: ShadowStyle
    @inlinable public init(style: Style, shadowStyle: ShadowStyle) { self.style = style; self.shadowStyle = shadowStyle }
    func paint(_ e: EnvironmentValues) -> Paint { SwiftUI.paint(of: style, e) }
}
@usableFromInline class AnyShapeStyleBox: @unchecked Sendable { func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA()) } }
final class ShapeStyleBox<S: ShapeStyle>: AnyShapeStyleBox, @unchecked Sendable { let s: S; init(_ s: S) { self.s = s }; override func paint(_ e: EnvironmentValues) -> Paint { SwiftUI.paint(of: s, e) } }
@frozen public struct AnyShapeStyle: ShapeStyle, Paintable {
    @usableFromInline @frozen struct Storage { @usableFromInline var box: AnyShapeStyleBox }
    @usableFromInline var storage: Storage
    public init<S: ShapeStyle>(_ style: S) { storage = Storage(box: ShapeStyleBox(style)) }
    func paint(_ e: EnvironmentValues) -> Paint { storage.box.paint(e) }
}
extension AnyShapeStyle.Storage: @unchecked Sendable {}
/// Machdock has no blur behind windows: materials are light, slightly translucent surfaces.
public struct Material: ShapeStyle, Paintable {
    var alpha: Double
    public static let regular = Material(alpha: 0.72), thick = Material(alpha: 0.8), thin = Material(alpha: 0.6), ultraThin = Material(alpha: 0.45), ultraThick = Material(alpha: 0.9), bar = Material(alpha: 0.75)
    func paint(_ e: EnvironmentValues) -> Paint { .color(RGBA(r: 0.965, g: 0.965, b: 0.97, a: alpha)) }
}
extension Material { public func materialActiveAppearance(_ a: MaterialActiveAppearance) -> Material { self } }
public struct MaterialActiveAppearance: Equatable, Sendable { var n = 0; public static let automatic = Self(), active = Self(n: 1), inactive = Self(n: 2), matchWindow = Self(n: 3) }
public struct Glass: Equatable, Sendable {
    var color: Color?, see = 0.6
    public static var regular: Glass { Glass() }
    public static var clear: Glass { Glass(see: 0.3) }
    public static var identity: Glass { Glass(see: 0) }
    public func tint(_ color: Color?) -> Glass { var g = self; g.color = color; return g }
    public func interactive(_ isEnabled: Bool = true) -> Glass { self }
    var paint: Paint { .color(color.map { var c = $0.rgba; c.a *= 0.8; return c } ?? RGBA(r: 1, g: 1, b: 1, a: see)) }
}
public struct DefaultGlassEffectShape: Shape { public init() {}; public func path(in rect: CGRect) -> Path { Capsule().path(in: rect) } }

@frozen public struct Gradient: Equatable, Sendable {
    @frozen public struct Stop: Equatable, Sendable {
        public var color: Color, location: CGFloat
        public init(color: Color, location: CGFloat) { self.color = color; self.location = location }
    }
    public struct ColorSpace: Hashable, Sendable { var n = 0; public static let device = ColorSpace(), perceptual = ColorSpace(n: 1) }
    public var stops: [Stop]
    public init(stops: [Stop]) { self.stops = stops }
    public init(colors: [Color]) { stops = colors.enumerated().map { Stop(color: $1, location: CGFloat(colors.count < 2 ? 0 : Double($0) / Double(colors.count - 1))) } }
    public func colorSpace(_ space: ColorSpace) -> AnyGradient { AnyGradient(self) }
    var list: [(Double, RGBA)] { stops.map { ($0.location.native, $0.color.rgba) } }
}
@usableFromInline class AnyGradientBox: @unchecked Sendable { let g: Gradient; init(_ g: Gradient) { self.g = g } }
@frozen public struct AnyGradient: Hashable, ShapeStyle, Paintable {
    var provider: AnyGradientBox
    public init(_ gradient: Gradient) { provider = AnyGradientBox(gradient) }
    public static func == (a: AnyGradient, b: AnyGradient) -> Bool { a.provider.g == b.provider.g }
    public func hash(into h: inout Hasher) { h.combine(provider.g.stops.count) }
    public func colorSpace(_ space: Gradient.ColorSpace) -> AnyGradient { self }
    func paint(_ e: EnvironmentValues) -> Paint { .linear(provider.g.list, .top, .bottom) }
}
extension Color {
    public var gradient: AnyGradient { let c = self; return AnyGradient(Gradient(colors: [Color { var x = c.rgba; x.r = x.r * 0.85 + 0.15; x.g = x.g * 0.85 + 0.15; x.b = x.b * 0.85 + 0.15; return x }, c])) }
    public func mix(with rhs: Color, by fraction: Double, in colorSpace: Gradient.ColorSpace = .perceptual) -> Color {
        let a = self, t = min(max(fraction, 0), 1)
        return Color { let x = a.rgba, y = rhs.rgba; return RGBA(r: x.r + (y.r - x.r) * t, g: x.g + (y.g - x.g) * t, b: x.b + (y.b - x.b) * t, a: x.a + (y.a - x.a) * t) }
    }
}
@frozen public struct LinearGradient: ShapeStyle, View, Primitive, Paintable {
    var gradient: Gradient, startPoint: UnitPoint, endPoint: UnitPoint
    public init(gradient: Gradient, startPoint: UnitPoint, endPoint: UnitPoint) { self.gradient = gradient; self.startPoint = startPoint; self.endPoint = endPoint }
    public init(colors: [Color], startPoint: UnitPoint, endPoint: UnitPoint) { self.init(gradient: Gradient(colors: colors), startPoint: startPoint, endPoint: endPoint) }
    public init(stops: [Gradient.Stop], startPoint: UnitPoint, endPoint: UnitPoint) { self.init(gradient: Gradient(stops: stops), startPoint: startPoint, endPoint: endPoint) }
    public typealias Body = Never
    func paint(_ e: EnvironmentValues) -> Paint { .linear(gradient.list, startPoint, endPoint) }
    func nodes(_ c: Ctx) -> [Node] { [FillNode(paint(c.env))] }
}
@frozen public struct RadialGradient: ShapeStyle, View, Primitive, Paintable {
    var gradient: Gradient, center: UnitPoint, startRadius: CGFloat, endRadius: CGFloat
    public init(gradient: Gradient, center: UnitPoint, startRadius: CGFloat, endRadius: CGFloat) { self.gradient = gradient; self.center = center; self.startRadius = startRadius; self.endRadius = endRadius }
    public init(colors: [Color], center: UnitPoint, startRadius: CGFloat, endRadius: CGFloat) { self.init(gradient: Gradient(colors: colors), center: center, startRadius: startRadius, endRadius: endRadius) }
    public typealias Body = Never
    func paint(_ e: EnvironmentValues) -> Paint { .radial(gradient.list, center, startRadius.native, endRadius.native) }
    func nodes(_ c: Ctx) -> [Node] { [FillNode(paint(c.env))] }
}
@frozen public struct AngularGradient: ShapeStyle, View, Primitive, Paintable {
    var gradient: Gradient, center: UnitPoint, startAngle: Angle, endAngle: Angle
    public init(gradient: Gradient, center: UnitPoint, startAngle: Angle = .zero, endAngle: Angle = .zero) { self.gradient = gradient; self.center = center; self.startAngle = startAngle; self.endAngle = endAngle }
    public init(gradient: Gradient, center: UnitPoint, angle: Angle = .zero) { self.init(gradient: gradient, center: center, startAngle: angle, endAngle: angle) }
    public typealias Body = Never
    func paint(_ e: EnvironmentValues) -> Paint { .linear(gradient.list, .leading, .trailing) }
    func nodes(_ c: Ctx) -> [Node] { [FillNode(paint(c.env))] }
}
extension ShapeStyle {
    @inlinable public func opacity(_ opacity: Double) -> some ShapeStyle { _OpacityShapeStyle(style: self, opacity: Float(opacity)) }
    @inlinable public func shadow(_ style: ShadowStyle) -> some ShapeStyle { _ShadowShapeStyle(style: self, shadowStyle: style) }
    @inlinable public func blendMode(_ mode: BlendMode) -> some ShapeStyle { _BlendModeShapeStyle(style: self, blendMode: mode) }
    public var secondary: some ShapeStyle { HierarchicalShapeStyleModifier(base: self, level: 1) }
    public var tertiary: some ShapeStyle { HierarchicalShapeStyleModifier(base: self, level: 2) }
    public var quaternary: some ShapeStyle { HierarchicalShapeStyleModifier(base: self, level: 3) }
}

@frozen public struct FillStyle: Equatable, Sendable {
    public var isEOFilled: Bool
    public var isAntialiased: Bool
    @inlinable public init(eoFill: Bool = false, antialiased: Bool = true) { isEOFilled = eoFill; isAntialiased = antialiased }
}
@frozen public struct StrokeStyle: Equatable, @unchecked Sendable {
    public var lineWidth: CGFloat
    public var lineCap: CGLineCap
    public var lineJoin: CGLineJoin
    public var miterLimit: CGFloat
    public var dash: [CGFloat]
    public var dashPhase: CGFloat
    public init(lineWidth: CGFloat = 1, lineCap: CGLineCap = .butt, lineJoin: CGLineJoin = .miter, miterLimit: CGFloat = 10, dash: [CGFloat] = [], dashPhase: CGFloat = 0) {
        self.lineWidth = lineWidth; self.lineCap = lineCap; self.lineJoin = lineJoin; self.miterLimit = miterLimit; self.dash = dash; self.dashPhase = dashPhase
    }
    var numbers: [Double] { [lineWidth.native, Double(lineCap.rawValue), Double(lineJoin.rawValue), miterLimit.native, dashPhase.native] + dash.map { $0.native } }
}
public enum RoundedCornerStyle: Sendable { case circular, continuous }
@frozen public struct RectangleCornerRadii: Equatable, Sendable {
    public var topLeading: CGFloat, bottomLeading: CGFloat, bottomTrailing: CGFloat, topTrailing: CGFloat
    public init(topLeading: CGFloat = 0, bottomLeading: CGFloat = 0, bottomTrailing: CGFloat = 0, topTrailing: CGFloat = 0) { self.topLeading = topLeading; self.bottomLeading = bottomLeading; self.bottomTrailing = bottomTrailing; self.topTrailing = topTrailing }
    @usableFromInline init(topLeft: CGFloat, topRight: CGFloat, bottomRight: CGFloat, bottomLeft: CGFloat) { self.init(topLeading: topLeft, bottomLeading: bottomLeft, bottomTrailing: bottomRight, topTrailing: topRight) }
    public static func == (a: RectangleCornerRadii, b: RectangleCornerRadii) -> Bool { a.list == b.list }
    var list: [Double] { [topLeading.native, topTrailing.native, bottomTrailing.native, bottomLeading.native] }
}

// MARK: shapes

public enum ShapeRole: Sendable { case fill, stroke, separator }
public enum LayoutDirectionBehavior: Hashable, Sendable { case fixed, mirrors(in: LayoutDirection); public static var mirrors: LayoutDirectionBehavior { .mirrors(in: .rightToLeft) } }
public protocol Shape: Sendable, Animatable, View {
    func path(in rect: CGRect) -> Path
    static var role: ShapeRole { get }
    var layoutDirectionBehavior: LayoutDirectionBehavior { get }
    func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize
}
public protocol InsettableShape: Shape {
    associatedtype InsetShape: InsettableShape
    func inset(by amount: CGFloat) -> InsetShape
}
extension Shape {
    public var body: _ShapeView<Self, ForegroundStyle> { _ShapeView(shape: self, style: ForegroundStyle()) }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs { _ViewListOutputs() }
    public static var role: ShapeRole { .fill }
    public var layoutDirectionBehavior: LayoutDirectionBehavior { .mirrors }
    public func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize { proposal.replacingUnspecifiedDimensions() }
    @inlinable public func fill<S: ShapeStyle>(_ content: S, style: FillStyle = FillStyle()) -> some View { _ShapeView(shape: self, style: content, fillStyle: style) }
    @inlinable public func fill(style: FillStyle = FillStyle()) -> some View { _ShapeView(shape: self, style: ForegroundStyle(), fillStyle: style) }
    @inlinable public func stroke<S: ShapeStyle>(_ content: S, style: StrokeStyle) -> some View { _ShapeView(shape: _StrokedShape(shape: self, style: style), style: content) }
    @inlinable public func stroke<S: ShapeStyle>(_ content: S, lineWidth: CGFloat = 1) -> some View { stroke(content, style: StrokeStyle(lineWidth: lineWidth)) }
    @inlinable public func stroke(style: StrokeStyle) -> some Shape { _StrokedShape(shape: self, style: style) }
    @inlinable public func stroke(lineWidth: CGFloat = 1) -> some Shape { stroke(style: StrokeStyle(lineWidth: lineWidth)) }
    @inlinable public func trim(from: CGFloat = 0, to: CGFloat = 1) -> some Shape { _TrimmedShape(shape: self, startFraction: from, endFraction: to) }
    @inlinable public func rotation(_ angle: Angle, anchor: UnitPoint = .center) -> _RotatedShape<Self> { _RotatedShape(shape: self, angle: angle, anchor: anchor) }
    @inlinable public func scale(x: CGFloat = 1, y: CGFloat = 1, anchor: UnitPoint = .center) -> _ScaledShape<Self> { var s = CGSize(); s.width = x; s.height = y; return _ScaledShape(shape: self, scale: s, anchor: anchor) }
    @inlinable public func offset(_ offset: CGSize) -> _OffsetShape<Self> { _OffsetShape(shape: self, offset: offset) }
}
extension InsettableShape {
    @inlinable public func strokeBorder<S: ShapeStyle>(_ content: S, style: StrokeStyle, antialiased: Bool = true) -> some View {
        inset(by: CGFloat(style.lineWidth.native * 0.5)).stroke(style: style).fill(content, style: FillStyle(antialiased: antialiased))
    }
    public func strokeBorder<S: ShapeStyle>(_ content: S, lineWidth: CGFloat = 1, antialiased: Bool = true) -> some View { strokeBorder(content, style: StrokeStyle(lineWidth: lineWidth), antialiased: antialiased) }
    public func strokeBorder(lineWidth: CGFloat = 1, antialiased: Bool = true) -> some View { strokeBorder(ForegroundStyle(), style: StrokeStyle(lineWidth: lineWidth), antialiased: antialiased) }
}
extension Path: Shape { public typealias Body = _ShapeView<Path, ForegroundStyle>; public func path(in rect: CGRect) -> Path { Path(nums: Path.map(nums, .move(rect.origin.x.native, rect.origin.y.native))) } }
func inset(_ r: CGRect, _ a: CGFloat) -> CGRect { let q = r.r, d = a.native; return CGRect(R(x: q.x + d, y: q.y + d, w: max(q.w - 2 * d, 0), h: max(q.h - 2 * d, 0))) }

@frozen public struct Rectangle: InsettableShape {
    @inlinable public init() {}
    public func path(in rect: CGRect) -> Path { Path(rect) }
    @inlinable public func inset(by amount: CGFloat) -> some InsettableShape { _Inset(amount: amount) }
    @usableFromInline @frozen struct _Inset: InsettableShape {
        @usableFromInline var amount: CGFloat
        @inlinable init(amount: CGFloat) { self.amount = amount }
        @usableFromInline func path(in rect: CGRect) -> Path { Path(SwiftUI.inset(rect, amount)) }
        @inlinable func inset(by amount: CGFloat) -> Rectangle._Inset { var c = self; c.amount = c.amount + amount; return c }
    }
}
@frozen public struct RoundedRectangle: InsettableShape {
    public var cornerSize: CGSize
    public var style: RoundedCornerStyle
    @inlinable public init(cornerSize: CGSize, style: RoundedCornerStyle = .continuous) { self.cornerSize = cornerSize; self.style = style }
    @inlinable public init(cornerRadius: CGFloat, style: RoundedCornerStyle = .continuous) { var s = CGSize(); s.width = cornerRadius; s.height = cornerRadius; self.init(cornerSize: s, style: style) }
    public func path(in rect: CGRect) -> Path { Path(roundedRect: rect, cornerSize: cornerSize, style: style) }
    public var animatableData: AnimatablePair<CGFloat, CGFloat> { get { .init(cornerSize.width, cornerSize.height) } set { cornerSize.width = newValue.first; cornerSize.height = newValue.second } }
    @inlinable public func inset(by amount: CGFloat) -> some InsettableShape { _Inset(base: self, amount: amount) }
    @usableFromInline @frozen struct _Inset: InsettableShape {
        @usableFromInline var base: RoundedRectangle
        @usableFromInline var amount: CGFloat
        @inlinable init(base: RoundedRectangle, amount: CGFloat) { self.base = base; self.amount = amount }
        @usableFromInline func path(in rect: CGRect) -> Path { Path(roundedRect: SwiftUI.inset(rect, amount), cornerRadius: CGFloat(max(base.cornerSize.width.native - amount.native, 0)), style: base.style) }
        @usableFromInline var animatableData: EmptyAnimatableData { get { .init() } set {} }
        @inlinable func inset(by amount: CGFloat) -> RoundedRectangle._Inset { var c = self; c.amount = c.amount + amount; return c }
    }
}
@frozen public struct UnevenRoundedRectangle: InsettableShape {
    public var cornerRadii: RectangleCornerRadii
    public var style: RoundedCornerStyle
    @inlinable public init(cornerRadii: RectangleCornerRadii, style: RoundedCornerStyle = .continuous) { self.cornerRadii = cornerRadii; self.style = style }
    public init(topLeadingRadius: CGFloat = 0, bottomLeadingRadius: CGFloat = 0, bottomTrailingRadius: CGFloat = 0, topTrailingRadius: CGFloat = 0, style: RoundedCornerStyle = .continuous) { self.init(cornerRadii: .init(topLeading: topLeadingRadius, bottomLeading: bottomLeadingRadius, bottomTrailing: bottomTrailingRadius, topTrailing: topTrailingRadius), style: style) }
    public func path(in rect: CGRect) -> Path { Path(roundedRect: rect, cornerRadii: cornerRadii, style: style) }
    @inlinable public func inset(by amount: CGFloat) -> some InsettableShape { _Inset(base: self, amount: amount) }
    @usableFromInline @frozen struct _Inset: InsettableShape {
        @usableFromInline var base: UnevenRoundedRectangle
        @usableFromInline var amount: CGFloat
        @inlinable init(base: UnevenRoundedRectangle, amount: CGFloat) { self.base = base; self.amount = amount }
        @usableFromInline func path(in rect: CGRect) -> Path { Path(nums: Path.round(SwiftUI.inset(rect, amount).r, base.cornerRadii.list.map { max($0 - amount.native, 0) })) }
        @inlinable func inset(by amount: CGFloat) -> UnevenRoundedRectangle._Inset { var c = self; c.amount = c.amount + amount; return c }
    }
}
@frozen public struct Capsule: InsettableShape {
    public var style: RoundedCornerStyle
    @inlinable public init(style: RoundedCornerStyle = .continuous) { self.style = style }
    static func p(_ r: R) -> Path { let d = min(r.w, r.h) / 2; return Path(nums: Path.round(r, [d, d, d, d])) }
    public func path(in rect: CGRect) -> Path { Capsule.p(rect.r) }
    @inlinable public func inset(by amount: CGFloat) -> some InsettableShape { _Inset(amount: amount, style: style) }
    @usableFromInline @frozen struct _Inset: InsettableShape {
        @usableFromInline var amount: CGFloat
        @usableFromInline var style: RoundedCornerStyle
        @inlinable init(amount: CGFloat, style: RoundedCornerStyle) { self.amount = amount; self.style = style }
        @usableFromInline func path(in rect: CGRect) -> Path { Capsule.p(SwiftUI.inset(rect, amount).r) }
        @inlinable func inset(by amount: CGFloat) -> Capsule._Inset { var c = self; c.amount = c.amount + amount; return c }
    }
}
@frozen public struct Circle: InsettableShape {
    @inlinable public init() {}
    static func p(_ r: R) -> Path { let d = min(r.w, r.h); return Path(ellipseIn: CGRect(R(x: r.x + (r.w - d) / 2, y: r.y + (r.h - d) / 2, w: d, h: d))) }
    public func path(in rect: CGRect) -> Path { Circle.p(rect.r) }
    public func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize { let s = proposal.replacingUnspecifiedDimensions(), d = min(s.width.native, s.height.native); return CGSize(Sz(w: d, h: d)) }
    @inlinable public func inset(by amount: CGFloat) -> some InsettableShape { _Inset(amount: amount) }
    @usableFromInline @frozen struct _Inset: InsettableShape {
        @usableFromInline var amount: CGFloat
        @inlinable init(amount: CGFloat) { self.amount = amount }
        @usableFromInline func path(in rect: CGRect) -> Path { Circle.p(SwiftUI.inset(rect, amount).r) }
        @inlinable func inset(by amount: CGFloat) -> Circle._Inset { var c = self; c.amount = c.amount + amount; return c }
    }
}
@frozen public struct Ellipse: InsettableShape {
    @inlinable public init() {}
    public func path(in rect: CGRect) -> Path { Path(ellipseIn: rect) }
    @inlinable public func inset(by amount: CGFloat) -> some InsettableShape { _Inset(amount: amount) }
    @usableFromInline @frozen struct _Inset: InsettableShape {
        @usableFromInline var amount: CGFloat
        @inlinable init(amount: CGFloat) { self.amount = amount }
        @usableFromInline func path(in rect: CGRect) -> Path { Path(ellipseIn: SwiftUI.inset(rect, amount)) }
        @inlinable func inset(by amount: CGFloat) -> Ellipse._Inset { var c = self; c.amount = c.amount + amount; return c }
    }
}
@frozen public struct AnyShape: Shape, @unchecked Sendable {
    var storage: AnyShapeBox
    public init<S: Shape>(_ shape: S) { storage = AnyShapeBox { shape.path(in: $0) } }
    public func path(in rect: CGRect) -> Path { storage.f(rect) }
}
@usableFromInline final class AnyShapeBox { let f: (CGRect) -> Path; init(_ f: @escaping (CGRect) -> Path) { self.f = f } }
public struct ButtonBorderShape: InsettableShape {
    var kind: Int = 0, radius: CGFloat = 6
    init(_ k: Int, _ r: CGFloat = 6) { kind = k; radius = r }
    public static let automatic = ButtonBorderShape(0), capsule = ButtonBorderShape(1), roundedRectangle = ButtonBorderShape(2), circle = ButtonBorderShape(3)
    public static func roundedRectangle(radius: CGFloat) -> ButtonBorderShape { ButtonBorderShape(2, radius) }
    public func path(in rect: CGRect) -> Path { kind == 1 ? Capsule.p(rect.r) : kind == 3 ? Circle.p(rect.r) : Path(roundedRect: rect, cornerRadius: radius) }
    public func inset(by amount: CGFloat) -> some InsettableShape { RoundedRectangle(cornerRadius: radius).inset(by: amount) }
}
@frozen public struct _StrokedShape<S: Shape>: Shape {
    public var shape: S
    public var style: StrokeStyle
    @inlinable public init(shape: S, style: StrokeStyle) { self.shape = shape; self.style = style }
    public func path(in rect: CGRect) -> Path { shape.path(in: rect) }
    public static var role: ShapeRole { .stroke }
}
@frozen public struct _TrimmedShape<S: Shape>: Shape {
    public var shape: S
    public var startFraction: CGFloat, endFraction: CGFloat
    @inlinable public init(shape: S, startFraction: CGFloat = 0, endFraction: CGFloat = 1) { self.shape = shape; self.startFraction = startFraction; self.endFraction = endFraction }
    public func path(in rect: CGRect) -> Path { shape.path(in: rect).trimmedPath(from: startFraction, to: endFraction) }
}
@frozen public struct _OffsetShape<Content: Shape>: Shape {
    public var shape: Content
    public var offset: CGSize
    @inlinable public init(shape: Content, offset: CGSize) { self.shape = shape; self.offset = offset }
    public func path(in rect: CGRect) -> Path { shape.path(in: rect).offsetBy(dx: offset.width, dy: offset.height) }
}
@frozen public struct _RotatedShape<Content: Shape>: Shape {
    public var shape: Content
    public var angle: Angle
    public var anchor: UnitPoint
    @inlinable public init(shape: Content, angle: Angle, anchor: UnitPoint = .center) { self.shape = shape; self.angle = angle; self.anchor = anchor }
    public func path(in rect: CGRect) -> Path { let r = rect.r; return Path(nums: Path.map(shape.path(in: rect).nums, Aff.turn(angle.radians).around(r.x + r.w * anchor.x.native, r.y + r.h * anchor.y.native))) }
}
@frozen public struct _ScaledShape<Content: Shape>: Shape {
    public var shape: Content
    public var scale: CGSize
    public var anchor: UnitPoint
    @inlinable public init(shape: Content, scale: CGSize, anchor: UnitPoint = .center) { self.shape = shape; self.scale = scale; self.anchor = anchor }
    public func path(in rect: CGRect) -> Path { let r = rect.r; return Path(nums: Path.map(shape.path(in: rect).nums, Aff.scale(scale.width.native, scale.height.native).around(r.x + r.w * anchor.x.native, r.y + r.h * anchor.y.native))) }
}
/// Shapes whose outline is drawn instead of filled; the wrappers above keep the line of the shape inside.
protocol Stroked { var line: StrokeStyle? { get } }
extension _StrokedShape: Stroked { var line: StrokeStyle? { style } }
extension _TrimmedShape: Stroked { var line: StrokeStyle? { (shape as? Stroked)?.line } }
extension _OffsetShape: Stroked { var line: StrokeStyle? { (shape as? Stroked)?.line } }
extension _RotatedShape: Stroked { var line: StrokeStyle? { (shape as? Stroked)?.line } }
extension _ScaledShape: Stroked { var line: StrokeStyle? { (shape as? Stroked)?.line } }

func shapeNode<S: Shape>(_ s: S, _ p: Paint, _ f: FillStyle = FillStyle(), line: StrokeStyle? = nil) -> PathNode {
    PathNode({ s.path(in: $0) }, { s.sizeThatFits($0) }, p, f.isEOFilled, line ?? (s as? Stroked)?.line)
}
@frozen public struct _ShapeView<Content: Shape, Style: ShapeStyle>: View, Primitive {
    public var shape: Content
    public var style: Style
    public var fillStyle: FillStyle
    @inlinable public init(shape: Content, style: Style, fillStyle: FillStyle = FillStyle()) { self.shape = shape; self.style = style; self.fillStyle = fillStyle }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [shapeNode(shape, paint(of: style, c.env), fillStyle)] }
}
// The compiled apps fill these three themselves: the shape and the finished view behind it.
@frozen public struct FillShapeView<Content: Shape, Style: ShapeStyle, Background: View>: View, Primitive {
    @usableFromInline var view: ModifiedContent<_ShapeView<Content, Style>, _BackgroundModifier<Background>>
    @inlinable init(shape: Content, style: Style, fillStyle: FillStyle, background: Background) { view = ModifiedContent(content: _ShapeView(shape: shape, style: style, fillStyle: fillStyle), modifier: _BackgroundModifier(background: background)) }
    public typealias Body = Never
    public var shape: Content { view.content.shape }
    public var style: Style { view.content.style }
    public var fillStyle: FillStyle { view.content.fillStyle }
    public var background: Background { view.modifier.background }
    func nodes(_ c: Ctx) -> [Node] { [LayerNode(build(background, c.child("bg")) + [shapeNode(shape, paint(of: style, c.env), fillStyle)], .center)] }
}
@frozen public struct StrokeShapeView<Content: Shape, Style: ShapeStyle, Background: View>: View, Primitive {
    @usableFromInline var view: ModifiedContent<_ShapeView<_StrokedShape<Content>, Style>, _BackgroundModifier<Background>>
    @inlinable init(shape: Content, style: Style, strokeStyle: StrokeStyle, isAntialiased: Bool, background: Background) { view = ModifiedContent(content: _ShapeView(shape: _StrokedShape(shape: shape, style: strokeStyle), style: style, fillStyle: FillStyle(eoFill: false, antialiased: isAntialiased)), modifier: _BackgroundModifier(background: background)) }
    public typealias Body = Never
    public var shape: Content { view.content.shape.shape }
    public var style: Style { view.content.style }
    public var strokeStyle: StrokeStyle { view.content.shape.style }
    public var isAntialiased: Bool { view.content.fillStyle.isAntialiased }
    public var background: Background { view.modifier.background }
    func nodes(_ c: Ctx) -> [Node] { [LayerNode(build(background, c.child("bg")) + [shapeNode(shape, paint(of: style, c.env), line: strokeStyle)], .center)] }
}
@frozen public struct StrokeBorderShapeView<Content: InsettableShape, Style: ShapeStyle, Background: View>: View, Primitive {
    public var shape: Content
    @usableFromInline var view: ModifiedContent<_ShapeView<_StrokedShape<Content.InsetShape>, Style>, _BackgroundModifier<Background>>
    @inlinable init(shape: Content, style: Style, strokeStyle: StrokeStyle, isAntialiased: Bool, background: Background) { self.shape = shape; view = ModifiedContent(content: _ShapeView(shape: _StrokedShape(shape: shape.inset(by: strokeStyle.lineWidth / 2), style: strokeStyle), style: style, fillStyle: FillStyle(eoFill: false, antialiased: isAntialiased)), modifier: _BackgroundModifier(background: background)) }
    public typealias Body = Never
    public var style: Style { view.content.style }
    public var strokeStyle: StrokeStyle { view.content.shape.style }
    public var isAntialiased: Bool { view.content.fillStyle.isAntialiased }
    public var background: Background { view.modifier.background }
    func nodes(_ c: Ctx) -> [Node] { [LayerNode(build(background, c.child("bg")) + [shapeNode(shape.inset(by: CGFloat(strokeStyle.lineWidth.native / 2)), paint(of: style, c.env), line: strokeStyle)], .center)] }
}
extension Color: View, Primitive {
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [FillNode(paint(c.env))] }
}

/// A shape (or colour, gradient) that takes the room it is offered.
final class PathNode: Node {
    let make: (CGRect) -> Path, fits: (ProposedViewSize) -> CGSize, paint: Paint, even: Bool, line: StrokeStyle?
    init(_ m: @escaping (CGRect) -> Path, _ f: @escaping (ProposedViewSize) -> CGSize, _ p: Paint, _ e: Bool, _ l: StrokeStyle?) { make = m; fits = f; paint = p; even = e; line = l }
    override func measured(_ p: Prop) -> Sz { let s = fits(ProposedViewSize(p)); return Sz(w: s.width.native, h: s.height.native) }
    override func place(_ r: R, _ h: Host) { h.draw(make(CGRect(r)).nums, paint, r, even, line) }
}
final class FillNode: Node {
    let paint: Paint
    init(_ p: Paint) { paint = p }
    override func measured(_ p: Prop) -> Sz { Sz(w: p.w ?? 10, h: p.h ?? 10) }
    override func place(_ r: R, _ h: Host) {
        if case .color(let c) = paint { if c.a > 0 { wm_fill(h.view, r.list, 0, c.list, 0) } } else { h.draw(Path.box(r), paint, r, false, nil) }
    }
}
@frozen public struct _ClipEffect<ClipShape: Shape>: ViewModifier, PrimitiveModifier {
    public var shape: ClipShape
    public var style: FillStyle
    @inlinable public init(shape: ClipShape, style: FillStyle = FillStyle()) { self.shape = shape; self.style = style }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let s = shape; return n.map { ClipNode($0) { s.path(in: $0) } } }
}
final class ClipNode: Wrapper {
    let make: (CGRect) -> Path
    init(_ n: Node, _ m: @escaping (CGRect) -> Path) { make = m; super.init(n) }
    override func place(_ r: R, _ h: Host) {
        let v = make(CGRect(r)).nums
        wm_clip_path(h.view, v, Int32(v.count))
        child.place(r, h)
        wm_pop(h.view)
    }
}
extension View {
    @inlinable public func clipShape<S: Shape>(_ shape: S, style: FillStyle = FillStyle()) -> some View { modifier(_ClipEffect(shape: shape, style: style)) }
    @inlinable public func cornerRadius(_ radius: CGFloat, antialiased: Bool = true) -> some View { clipShape(RoundedRectangle(cornerRadius: radius), style: FillStyle(antialiased: antialiased)) }
    public func clipped(antialiased: Bool = false) -> some View { clipShape(Rectangle(), style: FillStyle(antialiased: antialiased)) }
}
