// Padding, frames, backgrounds and the other everyday modifiers.
import Foundation

// MARK: layout modifiers

@frozen public struct _PaddingLayout: ViewModifier, PrimitiveModifier {
    public var edges: Edge.Set
    public var insets: EdgeInsets?
    @inlinable public init(edges: Edge.Set = .all, insets: EdgeInsets?) { self.edges = edges; self.insets = insets }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] {
        let i = insets ?? EdgeInsets(_all: 16)
        func on(_ e: Edge.Set, _ v: CGFloat) -> Double { edges.contains(e) ? v.native : 0 }
        return n.map { PadNode($0, on(.top, i.top), on(.leading, i.leading), on(.bottom, i.bottom), on(.trailing, i.trailing)) }
    }
}
@frozen public struct _FrameLayout: ViewModifier, PrimitiveModifier {
    let width: CGFloat?, height: CGFloat?, alignment: Alignment
    @usableFromInline init(width: CGFloat?, height: CGFloat?, alignment: Alignment) { self.width = width; self.height = height; self.alignment = alignment }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { FrameNode($0, width?.native, height?.native, alignment) } }
}
@frozen public struct _FlexFrameLayout: ViewModifier, PrimitiveModifier {
    let minWidth: CGFloat?, idealWidth: CGFloat?, maxWidth: CGFloat?, minHeight: CGFloat?, idealHeight: CGFloat?, maxHeight: CGFloat?, alignment: Alignment
    @usableFromInline init(minWidth: CGFloat? = nil, idealWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, idealHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment) {
        self.minWidth = minWidth; self.idealWidth = idealWidth; self.maxWidth = maxWidth; self.minHeight = minHeight; self.idealHeight = idealHeight; self.maxHeight = maxHeight; self.alignment = alignment
    }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] {
        n.map { FlexNode($0, (minWidth?.native, idealWidth?.native, maxWidth?.native), (minHeight?.native, idealHeight?.native, maxHeight?.native), alignment) }
    }
}
@frozen public struct _BackgroundModifier<Background: View>: ViewModifier, PrimitiveModifier {
    public var background: Background
    public var alignment: Alignment
    @inlinable public init(background: Background, alignment: Alignment = .center) { self.background = background; self.alignment = alignment }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { DecorNode($0, build(background, c.child("bg")), alignment, true) } }
}
@frozen public struct _OverlayModifier<Overlay: View>: ViewModifier, PrimitiveModifier {
    public var overlay: Overlay
    public var alignment: Alignment
    @inlinable public init(overlay: Overlay, alignment: Alignment = .center) { self.overlay = overlay; self.alignment = alignment }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { DecorNode($0, build(overlay, c.child("ov")), alignment, false) } }
}
@frozen public struct _AppearanceActionModifier: ViewModifier, PrimitiveModifier {
    public var appear: (() -> Void)?
    public var disappear: (() -> Void)?
    @inlinable public init(appear: (() -> Void)? = nil, disappear: (() -> Void)? = nil) { self.appear = appear; self.disappear = disappear }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { c.host.alive(c.path, appear, disappear); return n }
}
@frozen public struct _HoverRegionModifier: ViewModifier, PrimitiveModifier {
    public let callback: (Bool) -> Void
    @inlinable public init(_ callback: @escaping (Bool) -> Void) { self.callback = callback }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { HoverNode($0, c.path + "h", "", callback) } }
}
@frozen public struct _ValueActionModifier<Value: Equatable>: ViewModifier, PrimitiveModifier {
    public var value: Value
    public var action: (Value) -> Void
    @inlinable public init(value: Value, action: @escaping (Value) -> Void) { self.value = value; self.action = action }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { c.host.changed(c.path, value, action); return n }
}
extension View {
    @inlinable public func padding(_ insets: EdgeInsets) -> some View { modifier(_PaddingLayout(insets: insets)) }
    @inlinable public func padding(_ edges: Edge.Set = .all, _ length: CGFloat? = nil) -> some View { modifier(_PaddingLayout(edges: edges, insets: length.map { EdgeInsets(_all: $0) })) }
    @inlinable public func padding(_ length: CGFloat) -> some View { padding(.all, length) }
    @inlinable public func frame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> some View { modifier(_FrameLayout(width: width, height: height, alignment: alignment)) }
    @inlinable public func frame(minWidth: CGFloat? = nil, idealWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, idealHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> some View {
        modifier(_FlexFrameLayout(minWidth: minWidth, idealWidth: idealWidth, maxWidth: maxWidth, minHeight: minHeight, idealHeight: idealHeight, maxHeight: maxHeight, alignment: alignment))
    }
    @inlinable public func background<B: View>(_ background: B, alignment: Alignment = .center) -> some View { modifier(_BackgroundModifier(background: background, alignment: alignment)) }
    @inlinable public func overlay<O: View>(_ overlay: O, alignment: Alignment = .center) -> some View { modifier(_OverlayModifier(overlay: overlay, alignment: alignment)) }
    @inlinable public func onAppear(perform action: (() -> Void)? = nil) -> some View { modifier(_AppearanceActionModifier(appear: action)) }
    @inlinable public func onDisappear(perform action: (() -> Void)? = nil) -> some View { modifier(_AppearanceActionModifier(disappear: action)) }
    @inlinable public func onHover(perform action: @escaping (Bool) -> Void) -> some View { modifier(_HoverRegionModifier(action)) }
    @inlinable public func onChange<V: Equatable>(of value: V, perform action: @escaping (V) -> Void) -> some View { modifier(_ValueActionModifier(value: value, action: action)) }
}
