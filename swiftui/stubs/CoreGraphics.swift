// Interface of the CoreGraphics overlay (open source, Swift 5.x); the code comes from libswiftCoreGraphics at run time.
@_exported import CoreGraphics
@frozen public struct CGFloat {
    public typealias NativeType = Double
    public var native: Double
    @_transparent public init(_ v: Double) { native = v }
    @_transparent public init(_ v: Int) { native = Double(v) }
}
extension CGFloat: Equatable { @_transparent public static func == (a: CGFloat, b: CGFloat) -> Bool { a.native.isEqual(to: b.native) } }
extension CGFloat: Hashable { public func hash(into h: inout Hasher) { h.combine(native) } }
extension CGFloat: ExpressibleByIntegerLiteral { @_transparent public init(integerLiteral v: Int) { native = Double(v) } }
extension CGFloat: ExpressibleByFloatLiteral { @_transparent public init(floatLiteral v: Double) { native = v } }
extension CGFloat: Comparable {
    @_transparent public static func < (a: CGFloat, b: CGFloat) -> Bool { a.native.isLess(than: b.native) }
    @_transparent public static func <= (a: CGFloat, b: CGFloat) -> Bool { a.native.isLessThanOrEqualTo(b.native) }
}
extension CGFloat: AdditiveArithmetic {
    @_transparent public static var zero: CGFloat { CGFloat(0) }
    @_transparent public static func + (a: CGFloat, b: CGFloat) -> CGFloat { CGFloat(a.native + b.native) }
    @_transparent public static func - (a: CGFloat, b: CGFloat) -> CGFloat { CGFloat(a.native - b.native) }
    @_transparent public static func += (a: inout CGFloat, b: CGFloat) { a.native += b.native }
    @_transparent public static func -= (a: inout CGFloat, b: CGFloat) { a.native -= b.native }
    @_transparent public static func * (a: CGFloat, b: CGFloat) -> CGFloat { CGFloat(a.native * b.native) }
    @_transparent public static func / (a: CGFloat, b: CGFloat) -> CGFloat { CGFloat(a.native / b.native) }
}
extension CGPoint: Equatable { public static func == (a: CGPoint, b: CGPoint) -> Bool { a.x.native == b.x.native && a.y.native == b.y.native } }
extension CGSize: Equatable { public static func == (a: CGSize, b: CGSize) -> Bool { a.width.native == b.width.native && a.height.native == b.height.native } }
extension CGRect: Equatable { public static func == (a: CGRect, b: CGRect) -> Bool { a.origin == b.origin && a.size == b.size } }
extension CGAffineTransform: Equatable { public static func == (a: CGAffineTransform, b: CGAffineTransform) -> Bool { a.a.native == b.a.native && a.b.native == b.b.native && a.c.native == b.c.native && a.d.native == b.d.native && a.tx.native == b.tx.native && a.ty.native == b.ty.native } }
