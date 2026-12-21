// Modifiers that move, fade, size or mark views; preferences, traits, geometry, animation values.
import Foundation
import _Concurrency
import Observation
import Symbols

// MARK: nodes

/// Draws its child moved, scaled, turned or faded.
final class MoveNode: Wrapper {
    let aff: (R) -> Aff, alpha: Double
    init(_ n: Node, alpha: Double = 1, _ a: @escaping (R) -> Aff = { _ in Aff() }) { aff = a; self.alpha = alpha; super.init(n) }
    override func place(_ r: R, _ h: Host) {
        wm_push(h.view, aff(r).list, alpha)
        child.place(r, h)
        wm_pop(h.view)
    }
}
final class AspectNode: Wrapper {
    let ratio: Double?, fill: Bool
    init(_ n: Node, _ r: Double?, _ f: Bool) { ratio = r; fill = f; super.init(n) }
    func fit(_ p: Prop) -> Sz {
        var q = ratio ?? 0
        if q <= 0 { let n = child.natural; q = n.h > 0 ? n.w / n.h : 1 }
        switch (p.w, p.h) {
        case (let w?, let h?):
            if w.isInfinite || h.isInfinite { return Sz(w: w, h: h) }
            return (w / q <= h) != fill ? Sz(w: w, h: w / q) : Sz(w: h * q, h: h)
        case (let w?, nil): return Sz(w: w, h: w / q)
        case (nil, let h?): return Sz(w: h * q, h: h)
        default: return child.natural
        }
    }
    override func measured(_ p: Prop) -> Sz { let f = fit(p); return child.size(Prop(w: f.w, h: f.h)) }
}
final class FixedNode: Wrapper {
    let w: Bool, hh: Bool
    init(_ n: Node, _ w: Bool, _ h: Bool) { self.w = w; hh = h; super.init(n) }
    override func measured(_ p: Prop) -> Sz { child.size(Prop(w: w ? nil : p.w, h: hh ? nil : p.h)) }
}
final class PositionNode: Wrapper {
    let x: Double, y: Double
    init(_ n: Node, _ x: Double, _ y: Double) { self.x = x; self.y = y; super.init(n) }
    override func measured(_ p: Prop) -> Sz { let s = child.size(p); return Sz(w: p.w ?? s.w, h: p.h ?? s.h) }
    override func place(_ r: R, _ h: Host) { let s = child.size(Prop(w: r.w, h: r.h)); child.place(R(x: r.x + x - s.w / 2, y: r.y + y - s.h / 2, w: s.w, h: s.h), h) }
}
/// Runs something when the place of the child is known.
final class PlacedNode: Wrapper {
    let before: (R, Host) -> Void, after: (R, Host) -> Void
    init(_ n: Node, before: @escaping (R, Host) -> Void = { _, _ in }, after: @escaping (R, Host) -> Void = { _, _ in }) { self.before = before; self.after = after; super.init(n) }
    override func place(_ r: R, _ h: Host) { before(r, h); child.place(r, h); after(r, h) }
}
final class TraitNode: Wrapper {
    let own: [ObjectIdentifier: Any]
    init(_ n: Node, _ t: [ObjectIdentifier: Any]) { own = t; super.init(n) }
    override var traits: [ObjectIdentifier: Any] { child.traits.merging(own) { $1 } }
}
extension Node {
    /// Size without any limit.
    var natural: Sz { size(Prop()) }
    func trait<K: _ViewTraitKey>(_: K.Type) -> K.Value { traits[ObjectIdentifier(K.self)] as? K.Value ?? K.defaultValue }
    func has<K: _ViewTraitKey>(_: K.Type) -> Bool { traits[ObjectIdentifier(K.self)] != nil }
    func with<K: _ViewTraitKey>(_: K.Type, _ v: K.Value) -> Node { TraitNode(self, [ObjectIdentifier(K.self): v]) }
}

// MARK: traits

public protocol _ViewTraitKey { associatedtype Value; static var defaultValue: Value { get } }
@frozen public struct _TraitWritingModifier<Trait: _ViewTraitKey>: ViewModifier, PrimitiveModifier {
    public let value: Trait.Value
    @inlinable public init(value: Trait.Value) { self.value = value }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(Trait.self, value) } }
}
@frozen public struct TagValueTraitKey<V: Hashable>: _ViewTraitKey {
    @frozen public enum Value { case untagged, tagged(V) }
    @inlinable public static var defaultValue: Value { .untagged }
}
/// The tag itself, whatever its type.
struct AnyTagKey: _ViewTraitKey { static var defaultValue: AnyHashable? { nil } }
protocol TagLike { var any: AnyHashable? { get } }
extension TagValueTraitKey.Value: TagLike { var any: AnyHashable? { if case .tagged(let v) = self { return AnyHashable(v) }; return nil } }
@frozen public struct _TagTraitWritingModifier<V: Hashable>: ViewModifier, PrimitiveModifier {
    public var value: V
    public var includeOptional: Bool
    @inlinable public init(value: V, includeOptional: Bool = true) { self.value = value; self.includeOptional = includeOptional }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(AnyTagKey.self, AnyHashable(value)) } }
}
extension Node {
    var tag: AnyHashable? {
        if let t = trait(AnyTagKey.self) { return t }
        for v in traits.values { if let t = v as? TagLike, let a = t.any { return a } }
        return trait(IDKey.self)
    }
}
struct IDKey: _ViewTraitKey { static var defaultValue: AnyHashable? { nil } }
@frozen public struct ZIndexTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: Double { 0 } }
@frozen public struct LayoutPriorityTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: Double { 0 } }
@frozen public struct TransitionTraitKey: _ViewTraitKey { public static let defaultValue: AnyTransition = .opacity }
@frozen public struct ListRowInsetsTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: EdgeInsets? { nil } }
@frozen public struct ListRowBackgroundTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: AnyView? { nil } }
@frozen public struct OnMoveTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: ((IndexSet, Int) -> Void)? { nil } }
@frozen public struct OnDeleteTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: ((IndexSet) -> Void)? { nil } }
@frozen public struct IsSelectionEnabledTraitKey: _ViewTraitKey { @inlinable public static var defaultValue: Bool { true } }
struct SeparatorKey: _ViewTraitKey { static var defaultValue: Bool { true } }
struct TabItemKey: _ViewTraitKey { static var defaultValue: [Node] { [] } }
struct SectionKey: _ViewTraitKey { static var defaultValue: SectionParts? { nil } }
struct BadgeKey: _ViewTraitKey { static var defaultValue: String? { nil } }
extension View {
    @inlinable public func tag<V: Hashable>(_ tag: V, includeOptional: Bool = true) -> some View { modifier(_TagTraitWritingModifier(value: tag, includeOptional: includeOptional)) }
    @inlinable public func _trait<K: _ViewTraitKey>(_ key: K.Type, _ value: K.Value) -> some View { modifier(_TraitWritingModifier<K>(value: value)) }
    @inlinable public func zIndex(_ value: Double) -> some View { _trait(ZIndexTraitKey.self, value) }
    @inlinable public func layoutPriority(_ value: Double) -> some View { _trait(LayoutPriorityTraitKey.self, value) }
    public func transition(_ t: AnyTransition) -> some View { _trait(TransitionTraitKey.self, t) }
    public func listRowInsets(_ insets: EdgeInsets?) -> some View { _trait(ListRowInsetsTraitKey.self, insets) }
    public func listRowBackground<V: View>(_ view: V?) -> some View { _trait(ListRowBackgroundTraitKey.self, view.map { AnyView($0) }) }
    public func listRowSeparator(_ visibility: Visibility, edges: VerticalEdge.Set = .all) -> some View { _trait(SeparatorKey.self, visibility != .hidden) }
    public func selectionDisabled(_ isDisabled: Bool = true) -> some View { _trait(IsSelectionEnabledTraitKey.self, !isDisabled) }
    public func tabItem<V: View>(@ViewBuilder _ label: () -> V) -> some View { let l = label(); return modifier(LocalModifier(wrapper: { n, c in n.map { $0.with(TabItemKey.self, build(l, c.child("tab"))) } })) }
    public func badge(_ count: Int) -> some View { _trait(BadgeKey.self, count > 0 ? String(count) : nil) }
    public func badge(_ label: Text?) -> some View { _trait(BadgeKey.self, label?.string) }
}
public protocol DynamicViewContent: View { associatedtype Data: Collection; var data: Data { get } }
extension DynamicViewContent {
    public func onMove(perform action: ((IndexSet, Int) -> Void)?) -> some DynamicViewContent { modifier(_TraitWritingModifier<OnMoveTraitKey>(value: action)) }
    public func onDelete(perform action: ((IndexSet) -> Void)?) -> some DynamicViewContent { modifier(_TraitWritingModifier<OnDeleteTraitKey>(value: action)) }
}
extension ModifiedContent: DynamicViewContent where Content: DynamicViewContent, Modifier: ViewModifier { public var data: Content.Data { content.data } }

// MARK: layout

@frozen public enum ContentMode: Hashable, CaseIterable, Sendable { case fit, fill }
@frozen public struct _AspectRatioLayout: ViewModifier, PrimitiveModifier {
    public var aspectRatio: CGFloat?
    public var contentMode: ContentMode
    @inlinable public init(aspectRatio: CGFloat? = nil, contentMode: ContentMode) { self.aspectRatio = aspectRatio; self.contentMode = contentMode }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { AspectNode($0, aspectRatio?.native, contentMode == .fill) } }
}
@frozen public struct _FixedSizeLayout: ViewModifier, PrimitiveModifier {
    @usableFromInline var horizontal: Bool
    @usableFromInline var vertical: Bool
    @inlinable public init(horizontal: Bool = true, vertical: Bool = true) { self.horizontal = horizontal; self.vertical = vertical }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { FixedNode($0, horizontal, vertical) } }
}
@frozen public struct _PositionLayout: ViewModifier, PrimitiveModifier {
    public var position: CGPoint
    @inlinable public init(position: CGPoint) { self.position = position }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { PositionNode($0, position.x.native, position.y.native) } }
}
@frozen public struct SafeAreaRegions: OptionSet, Sendable {
    public let rawValue: UInt
    @inlinable public init(rawValue: UInt) { self.rawValue = rawValue }
    public static let container = SafeAreaRegions(rawValue: 1), keyboard = SafeAreaRegions(rawValue: 2), all = SafeAreaRegions(rawValue: UInt.max)
}
@frozen public struct _SafeAreaIgnoringLayout: ViewModifier, PrimitiveModifier {
    public var edges: Edge.Set
    @inlinable init(edges: Edge.Set = .all) { self.edges = edges }
    public typealias Body = Never
}
@frozen public struct _SafeAreaRegionsIgnoringLayout: ViewModifier, PrimitiveModifier {
    public var regions: SafeAreaRegions
    public var edges: Edge.Set
    @inlinable init(regions: SafeAreaRegions, edges: Edge.Set) { self.regions = regions; self.edges = edges }
    public typealias Body = Never
}
@frozen public struct _InsetViewModifier<Content: View>: ViewModifier, PrimitiveModifier {
    @usableFromInline var content: Content
    @usableFromInline var properties: (regions: SafeAreaRegions, spacing: CGFloat?, edge: Edge, alignmentKey: AlignmentKey)
    @usableFromInline init(content: Content, regions: SafeAreaRegions, spacing: CGFloat?, edge: Edge, alignmentKey: AlignmentKey) { self.content = content; properties = (regions, spacing, edge, alignmentKey) }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] {
        let extra = LayerNode(build(content, c.child("in")), .center), gap = properties.spacing?.native ?? 0, e = properties.edge, main = LayerNode(n, .center)
        let first = e == .top || e == .leading
        return [StackNode(first ? [extra, main] : [main, extra], e == .top || e == .bottom, 0.5, gap)]
    }
}
extension View {
    @inlinable public func aspectRatio(_ aspectRatio: CGFloat? = nil, contentMode: ContentMode) -> some View { modifier(_AspectRatioLayout(aspectRatio: aspectRatio, contentMode: contentMode)) }
    @inlinable public func aspectRatio(_ aspectRatio: CGSize, contentMode: ContentMode) -> some View { self.aspectRatio(CGFloat(aspectRatio.width.native / aspectRatio.height.native), contentMode: contentMode) }
    @inlinable public func scaledToFit() -> some View { aspectRatio(contentMode: .fit) }
    @inlinable public func scaledToFill() -> some View { aspectRatio(contentMode: .fill) }
    @inlinable public func fixedSize(horizontal: Bool, vertical: Bool) -> some View { modifier(_FixedSizeLayout(horizontal: horizontal, vertical: vertical)) }
    @inlinable public func fixedSize() -> some View { fixedSize(horizontal: true, vertical: true) }
    @inlinable public func position(_ position: CGPoint) -> some View { modifier(_PositionLayout(position: position)) }
    @inlinable public func position(x: CGFloat = 0, y: CGFloat = 0) -> some View { var p = CGPoint(); p.x = x; p.y = y; return position(p) }
    @inlinable public func edgesIgnoringSafeArea(_ edges: Edge.Set) -> some View { modifier(_SafeAreaIgnoringLayout(edges: edges)) }
    @inlinable public func ignoresSafeArea(_ regions: SafeAreaRegions = .all, edges: Edge.Set = .all) -> some View { modifier(_SafeAreaRegionsIgnoringLayout(regions: regions, edges: edges)) }
    @inlinable public func safeAreaInset<V: View>(edge: VerticalEdge, alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> V) -> some View {
        modifier(_InsetViewModifier(content: content(), regions: .container, spacing: spacing, edge: edge == .top ? .top : .bottom, alignmentKey: alignment.key))
    }
    @inlinable public func safeAreaInset<V: View>(edge: HorizontalEdge, alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> V) -> some View {
        modifier(_InsetViewModifier(content: content(), regions: .container, spacing: spacing, edge: edge == .leading ? .leading : .trailing, alignmentKey: alignment.key))
    }
    @inlinable public func coordinateSpace<T: Hashable>(name: T) -> some View { modifier(_CoordinateSpaceModifier(name: name)) }
    public func coordinateSpace(_ name: NamedCoordinateSpace) -> some View { modifier(_CoordinateSpaceModifier(name: name.name)) }
    @inlinable public func allowsHitTesting(_ enabled: Bool) -> some View { modifier(_AllowsHitTestingModifier(allowsHitTesting: enabled)) }
    @inlinable public func contentShape<S: Shape>(_ shape: S, eoFill: Bool = false) -> some View { modifier(_ContentShapeModifier(shape: shape, eoFill: eoFill)) }
    public func hidden() -> some View { modifier(_OpacityEffect(opacity: 0)).modifier(_AllowsHitTestingModifier(allowsHitTesting: false)) }
}
@frozen public enum VerticalEdge: Int8, CaseIterable, Codable, Sendable {
    case top, bottom
    @frozen public struct Set: OptionSet, Sendable {
        public let rawValue: Int8
        public init(rawValue: Int8) { self.rawValue = rawValue }
        public init(_ e: VerticalEdge) { self.init(rawValue: 1 << e.rawValue) }
        public static let top = Set(rawValue: 1), bottom = Set(rawValue: 2), all = Set(rawValue: 3)
    }
}
@frozen public enum HorizontalEdge: Int8, CaseIterable, Codable, Sendable {
    case leading, trailing
    @frozen public struct Set: OptionSet, Sendable {
        public let rawValue: Int8
        public init(rawValue: Int8) { self.rawValue = rawValue }
        public init(_ e: HorizontalEdge) { self.init(rawValue: 1 << e.rawValue) }
        public static let leading = Set(rawValue: 1), trailing = Set(rawValue: 2), all = Set(rawValue: 3)
    }
}
@frozen public enum Visibility: Hashable, CaseIterable, Sendable { case automatic, visible, hidden }
@frozen public struct _ContentShapeModifier<ContentShape: Shape>: ViewModifier, PrimitiveModifier {
    public var shape: ContentShape
    public var eoFill: Bool
    @inlinable public init(shape: ContentShape, eoFill: Bool = false) { self.shape = shape; self.eoFill = eoFill }
    public typealias Body = Never
}
@frozen public struct _AllowsHitTestingModifier: ViewModifier, PrimitiveModifier {
    public var allowsHitTesting: Bool
    @inlinable public init(allowsHitTesting: Bool) { self.allowsHitTesting = allowsHitTesting }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { allowsHitTesting ? n : n.map { PlacedNode($0, before: { $1.deaf += 1 }, after: { $1.deaf -= 1 }) } }
}

// MARK: alignment guides

public struct ViewDimensions: Equatable {
    var w = 0.0, h = 0.0
    public var width: CGFloat { CGFloat(w) }
    public var height: CGFloat { CGFloat(h) }
    public subscript(guide: HorizontalAlignment) -> CGFloat { guide.key.value(self, true) }
    public subscript(guide: VerticalAlignment) -> CGFloat { guide.key.value(self, false) }
    public subscript(explicit guide: HorizontalAlignment) -> CGFloat? { nil }
    public subscript(explicit guide: VerticalAlignment) -> CGFloat? { nil }
}
public protocol AlignmentID {
    static func defaultValue(in context: ViewDimensions) -> CGFloat
    static func _combineExplicit(childValue: CGFloat, _ n: Int, into parentValue: inout CGFloat?)
}
extension AlignmentID { public static func _combineExplicit(childValue: CGFloat, _ n: Int, into parentValue: inout CGFloat?) { parentValue = childValue } }
/// 0, 1, 2 = start, middle, end; larger numbers are the types apps bring along.
var alignmentIDs: [any AlignmentID.Type] = []
extension AlignmentKey {
    init(type: any AlignmentID.Type) {
        if let i = alignmentIDs.firstIndex(where: { $0 == type }) { self.init(UInt(i + 8)) } else { alignmentIDs.append(type); self.init(UInt(alignmentIDs.count + 7)) }
    }
    func value(_ d: ViewDimensions, _ horizontal: Bool) -> CGFloat {
        if bits >= 8, Int(bits) - 8 < alignmentIDs.count { return alignmentIDs[Int(bits) - 8].defaultValue(in: d) }
        return CGFloat((horizontal ? d.w : d.h) * Double(min(bits, 2)) / 2)
    }
}
extension HorizontalAlignment { public init(_ id: AlignmentID.Type) { self.init(key: AlignmentKey(type: id)) } }
extension VerticalAlignment { public init(_ id: AlignmentID.Type) { self.init(key: AlignmentKey(type: id)) } }
struct GuideKey: _ViewTraitKey { static var defaultValue: [UInt: (ViewDimensions) -> CGFloat] { [:] } }
@frozen public struct _AlignmentWritingModifier: ViewModifier, PrimitiveModifier {
    @usableFromInline let key: AlignmentKey
    @usableFromInline let computeValue: (ViewDimensions) -> CGFloat
    @inlinable init(key: AlignmentKey, computeValue: @escaping (ViewDimensions) -> CGFloat) { self.key = key; self.computeValue = computeValue }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(GuideKey.self, $0.trait(GuideKey.self).merging([key.bits: computeValue]) { $1 }) } }
}
extension View {
    @inlinable public func alignmentGuide(_ g: HorizontalAlignment, computeValue: @escaping (ViewDimensions) -> CGFloat) -> some View { modifier(_AlignmentWritingModifier(key: g.key, computeValue: computeValue)) }
    @inlinable public func alignmentGuide(_ g: VerticalAlignment, computeValue: @escaping (ViewDimensions) -> CGFloat) -> some View { modifier(_AlignmentWritingModifier(key: g.key, computeValue: computeValue)) }
}
extension Node {
    /// Where this node of size `s` has the guide `k`.
    func guide(_ k: AlignmentKey, _ s: Sz, _ horizontal: Bool) -> Double {
        let d = ViewDimensions(w: s.w, h: s.h)
        return (trait(GuideKey.self)[k.bits]?(d) ?? k.value(d, horizontal)).native
    }
}

// MARK: effects

@frozen public struct _OffsetEffect: GeometryEffect, PrimitiveModifier {
    public var offset: CGSize
    @inlinable public init(offset: CGSize) { self.offset = offset }
    public func effectValue(size: CGSize) -> ProjectionTransform { var p = ProjectionTransform(); p.m31 = offset.width; p.m32 = offset.height; return p }
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let (x, y) = (offset.width.native, offset.height.native); return n.map { OffsetNode($0, x, y) } }
}
final class OffsetNode: Wrapper {
    let x: Double, y: Double
    init(_ n: Node, _ x: Double, _ y: Double) { self.x = x; self.y = y; super.init(n) }
    override func place(_ r: R, _ h: Host) { child.place(R(x: r.x + x, y: r.y + y, w: r.w, h: r.h), h) }
}
public protocol GeometryEffect: Animatable, ViewModifier where Body == Never {
    func effectValue(size: CGSize) -> ProjectionTransform
    static var _affectsLayout: Bool { get }
}
extension GeometryEffect {
    public static var _affectsLayout: Bool { true }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs, body: @escaping (_Graph, _ViewInputs) -> _ViewOutputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs, body: @escaping (_Graph, _ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs { _ViewListOutputs() }
    public static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int? { nil }
}
func around(_ a: Aff, _ p: UnitPoint) -> (R) -> Aff { { a.around($0.x + $0.w * p.x.native, $0.y + $0.h * p.y.native) } }
@frozen public struct _ScaleEffect: GeometryEffect, PrimitiveModifier {
    public var scale: CGSize
    public var anchor: UnitPoint
    @inlinable public init(scale: CGSize, anchor: UnitPoint = .center) { self.scale = scale; self.anchor = anchor }
    public func effectValue(size: CGSize) -> ProjectionTransform { var p = ProjectionTransform(); p.m11 = scale.width; p.m22 = scale.height; return p }
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { scale.width.native == 1 && scale.height.native == 1 ? n : n.map { MoveNode($0, around(.scale(scale.width.native, scale.height.native), anchor)) } }
}
@frozen public struct _RotationEffect: GeometryEffect, PrimitiveModifier {
    public var angle: Angle
    public var anchor: UnitPoint
    @inlinable public init(angle: Angle, anchor: UnitPoint = .center) { self.angle = angle; self.anchor = anchor }
    public func effectValue(size: CGSize) -> ProjectionTransform { ProjectionTransform() }
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { angle.radians == 0 ? n : n.map { MoveNode($0, around(.turn(angle.radians), anchor)) } }
}
@frozen public struct _Rotation3DEffect: GeometryEffect, PrimitiveModifier {
    public var angle: Angle
    public var axis: (x: CGFloat, y: CGFloat, z: CGFloat)
    public var anchor: UnitPoint
    public var anchorZ: CGFloat
    public var perspective: CGFloat
    @inlinable public init(angle: Angle, axis: (x: CGFloat, y: CGFloat, z: CGFloat), anchor: UnitPoint = .center, anchorZ: CGFloat = 0, perspective: CGFloat = 1) { self.angle = angle; self.axis = axis; self.anchor = anchor; self.anchorZ = anchorZ; self.perspective = perspective }
    public func effectValue(size: CGSize) -> ProjectionTransform { ProjectionTransform() }
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] {
        let k = wm_cos(angle.radians)
        let a = axis.z.native != 0 ? Aff.turn(angle.radians) : Aff.scale(axis.y.native != 0 ? k : 1, axis.x.native != 0 ? k : 1)
        return angle.radians == 0 ? n : n.map { MoveNode($0, around(a, anchor)) }
    }
}
@frozen public struct _OpacityEffect: ViewModifier, PrimitiveModifier {
    public var opacity: Double
    @inlinable public init(opacity: Double) { self.opacity = opacity }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { opacity >= 1 ? n : n.map { MoveNode($0, alpha: max(opacity, 0)) } }
}
@frozen public struct _ShadowEffect: ViewModifier, PrimitiveModifier {
    public var color: Color
    public var radius: CGFloat
    public var offset: CGSize
    @inlinable public init(color: Color, radius: CGFloat, offset: CGSize) { self.color = color; self.radius = radius; self.offset = offset }
    public typealias Body = Never
}
@frozen public struct _BlurEffect: ViewModifier, PrimitiveModifier {
    public var radius: CGFloat
    public var isOpaque: Bool
    @inlinable public init(radius: CGFloat, isOpaque: Bool) { self.radius = radius; self.isOpaque = isOpaque }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { radius.native < 4 ? n : n.map { MoveNode($0, alpha: 0.35) } }
}
@frozen public struct _BrightnessEffect: ViewModifier, PrimitiveModifier { public var amount: Double; @inlinable public init(amount: Double) { self.amount = amount }; public typealias Body = Never }
@frozen public struct _ContrastEffect: ViewModifier, PrimitiveModifier { public var amount: Double; @inlinable public init(amount: Double) { self.amount = amount }; public typealias Body = Never }
@frozen public struct _SaturationEffect: ViewModifier, PrimitiveModifier { public var amount: Double; @inlinable public init(amount: Double) { self.amount = amount }; public typealias Body = Never }
@frozen public struct _GrayscaleEffect: ViewModifier, PrimitiveModifier { public var amount: Double; @inlinable public init(amount: Double) { self.amount = amount }; public typealias Body = Never }
@frozen public struct _HueRotationEffect: ViewModifier, PrimitiveModifier { public var angle: Angle; @inlinable public init(angle: Angle) { self.angle = angle }; public typealias Body = Never }
@frozen public struct _ColorInvertEffect: ViewModifier, PrimitiveModifier { @inlinable public init() {}; public typealias Body = Never }
@frozen public struct _ColorMultiplyEffect: ViewModifier, PrimitiveModifier { public var color: Color; @inlinable public init(color: Color) { self.color = color }; public typealias Body = Never }
@frozen public struct _CompositingGroupEffect: ViewModifier, PrimitiveModifier { @inlinable public init() {}; public typealias Body = Never }
public enum BlendMode: Sendable { case normal, multiply, screen, overlay, darken, lighten, colorDodge, colorBurn, softLight, hardLight, difference, exclusion, hue, saturation, color, luminosity, sourceAtop, destinationOver, destinationOut, plusDarker, plusLighter }
@frozen public struct _BlendModeEffect: ViewModifier, PrimitiveModifier { public var blendMode: BlendMode; @inlinable public init(blendMode: BlendMode) { self.blendMode = blendMode }; public typealias Body = Never }
@frozen public struct _MaskEffect<Mask: View>: ViewModifier, PrimitiveModifier {
    public var mask: Mask
    @inlinable public init(mask: Mask) { self.mask = mask }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { masked(n, build(mask, c.child("mask"))) }
}
@frozen public struct _MaskAlignmentEffect<Mask: View>: ViewModifier, PrimitiveModifier {
    public var alignment: Alignment
    public var mask: Mask
    @inlinable public init(alignment: Alignment, mask: Mask) { self.alignment = alignment; self.mask = mask }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { masked(n, build(mask, c.child("mask"))) }
}
/// Only masks that are a single shape cut something off.
func masked(_ n: [Node], _ m: [Node]) -> [Node] {
    var s = m.count == 1 ? m[0] : nil
    while let w = s as? Wrapper, !(w is PadNode) { s = w.child }
    guard let p = s as? PathNode, p.line == nil else { return n }
    return n.map { ClipNode($0, p.make) }
}
extension View {
    @inlinable public func opacity(_ opacity: Double) -> some View { modifier(_OpacityEffect(opacity: opacity)) }
    @inlinable public func offset(_ offset: CGSize) -> some View { modifier(_OffsetEffect(offset: offset)) }
    @inlinable public func offset(x: CGFloat = 0, y: CGFloat = 0) -> some View { var s = CGSize(); s.width = x; s.height = y; return offset(s) }
    @inlinable public func scaleEffect(_ scale: CGSize, anchor: UnitPoint = .center) -> some View { modifier(_ScaleEffect(scale: scale, anchor: anchor)) }
    @inlinable public func scaleEffect(_ s: CGFloat, anchor: UnitPoint = .center) -> some View { scaleEffect(x: s, y: s, anchor: anchor) }
    @inlinable public func scaleEffect(x: CGFloat = 1, y: CGFloat = 1, anchor: UnitPoint = .center) -> some View { var s = CGSize(); s.width = x; s.height = y; return scaleEffect(s, anchor: anchor) }
    @inlinable public func rotationEffect(_ angle: Angle, anchor: UnitPoint = .center) -> some View { modifier(_RotationEffect(angle: angle, anchor: anchor)) }
    @inlinable public func rotation3DEffect(_ angle: Angle, axis: (x: CGFloat, y: CGFloat, z: CGFloat), anchor: UnitPoint = .center, anchorZ: CGFloat = 0, perspective: CGFloat = 1) -> some View { modifier(_Rotation3DEffect(angle: angle, axis: axis, anchor: anchor, anchorZ: anchorZ, perspective: perspective)) }
    @inlinable public func shadow(color: Color = Color(.sRGBLinear, white: 0, opacity: 0.33), radius: CGFloat, x: CGFloat = 0, y: CGFloat = 0) -> some View { var s = CGSize(); s.width = x; s.height = y; return modifier(_ShadowEffect(color: color, radius: radius, offset: s)) }
    @inlinable public func blur(radius: CGFloat, opaque: Bool = false) -> some View { modifier(_BlurEffect(radius: radius, isOpaque: opaque)) }
    @inlinable public func brightness(_ amount: Double) -> some View { modifier(_BrightnessEffect(amount: amount)) }
    @inlinable public func contrast(_ amount: Double) -> some View { modifier(_ContrastEffect(amount: amount)) }
    @inlinable public func saturation(_ amount: Double) -> some View { modifier(_SaturationEffect(amount: amount)) }
    @inlinable public func grayscale(_ amount: Double) -> some View { modifier(_GrayscaleEffect(amount: amount)) }
    @inlinable public func blendMode(_ blendMode: BlendMode) -> some View { modifier(_BlendModeEffect(blendMode: blendMode)) }
    @inlinable public func compositingGroup() -> some View { modifier(_CompositingGroupEffect()) }
    @inlinable public func mask<M: View>(_ mask: M) -> some View { modifier(_MaskEffect(mask: mask)) }
    @inlinable public func mask<M: View>(alignment: Alignment = .center, @ViewBuilder _ mask: () -> M) -> some View { modifier(_MaskAlignmentEffect(alignment: alignment, mask: mask())) }
    public func drawingGroup(opaque: Bool = false, colorMode: ColorRenderingMode = .nonLinear) -> some View { modifier(LocalModifier()) }
}
public enum ColorRenderingMode: Sendable { case nonLinear, linear, extendedLinear }

// MARK: styles as modifiers

@frozen public struct _ForegroundStyleModifier<Style: ShapeStyle>: ViewModifier, PrimitiveModifier {
    public var style: Style
    @inlinable public init(style: Style) { self.style = style }
    public typealias Body = Never
    func context(_ c: inout Ctx) { c.env.foreground = paint(of: style, c.env) }
}
@frozen public struct _ForegroundStyleModifier2<S1: ShapeStyle, S2: ShapeStyle>: ViewModifier, PrimitiveModifier {
    public var primary: S1, secondary: S2
    @inlinable public init(primary: S1, secondary: S2) { self.primary = primary; self.secondary = secondary }
    public typealias Body = Never
    func context(_ c: inout Ctx) { c.env.foreground = paint(of: primary, c.env) }
}
@frozen public struct _BackgroundStyleModifier<Style: ShapeStyle>: ViewModifier, PrimitiveModifier {
    public var style: Style
    public var ignoresSafeAreaEdges: Edge.Set
    @inlinable public init(style: Style, ignoresSafeAreaEdges: Edge.Set) { self.style = style; self.ignoresSafeAreaEdges = ignoresSafeAreaEdges }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let p = paint(of: style, c.env); return n.map { DecorNode($0, [FillNode(p)], .center, true) } }
}
@frozen public struct _OverlayStyleModifier<Style: ShapeStyle>: ViewModifier, PrimitiveModifier {
    public var style: Style
    public var ignoresSafeAreaEdges: Edge.Set
    @inlinable public init(style: Style, ignoresSafeAreaEdges: Edge.Set) { self.style = style; self.ignoresSafeAreaEdges = ignoresSafeAreaEdges }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let p = paint(of: style, c.env); return n.map { DecorNode($0, [FillNode(p)], .center, false) } }
}
@frozen public struct _BackgroundShapeModifier<Style: ShapeStyle, Bounds: Shape>: ViewModifier, PrimitiveModifier {
    public var style: Style, shape: Bounds, fillStyle: FillStyle
    @inlinable public init(style: Style, shape: Bounds, fillStyle: FillStyle) { self.style = style; self.shape = shape; self.fillStyle = fillStyle }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let p = paint(of: style, c.env); return n.map { DecorNode($0, [shapeNode(shape, p, fillStyle)], .center, true) } }
}
@frozen public struct _InsettableBackgroundShapeModifier<Style: ShapeStyle, Bounds: InsettableShape>: ViewModifier, PrimitiveModifier {
    public var style: Style, shape: Bounds, fillStyle: FillStyle
    @inlinable public init(style: Style, shape: Bounds, fillStyle: FillStyle) { self.style = style; self.shape = shape; self.fillStyle = fillStyle }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let p = paint(of: style, c.env); return n.map { DecorNode($0, [shapeNode(shape, p, fillStyle)], .center, true) } }
}
@frozen public struct _OverlayShapeModifier<Style: ShapeStyle, Bounds: Shape>: ViewModifier, PrimitiveModifier {
    public var style: Style, shape: Bounds, fillStyle: FillStyle
    @inlinable public init(style: Style, shape: Bounds, fillStyle: FillStyle) { self.style = style; self.shape = shape; self.fillStyle = fillStyle }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let p = paint(of: style, c.env); return n.map { DecorNode($0, [shapeNode(shape, p, fillStyle)], .center, false) } }
}
extension View {
    @inlinable public func foregroundStyle<S: ShapeStyle>(_ style: S) -> some View { modifier(_ForegroundStyleModifier(style: style)) }
    @inlinable public func foregroundStyle<S1: ShapeStyle, S2: ShapeStyle>(_ primary: S1, _ secondary: S2) -> some View { modifier(_ForegroundStyleModifier2(primary: primary, secondary: secondary)) }
    @inlinable public func background<V: View>(alignment: Alignment = .center, @ViewBuilder content: () -> V) -> some View { modifier(_BackgroundModifier(background: content(), alignment: alignment)) }
    @inlinable public func background<S: ShapeStyle>(_ style: S, ignoresSafeAreaEdges edges: Edge.Set = .all) -> some View { modifier(_BackgroundStyleModifier(style: style, ignoresSafeAreaEdges: edges)) }
    @inlinable public func background(ignoresSafeAreaEdges edges: Edge.Set = .all) -> some View { modifier(_BackgroundStyleModifier(style: BackgroundStyle(), ignoresSafeAreaEdges: edges)) }
    @inlinable public func background<S: ShapeStyle, T: Shape>(_ style: S, in shape: T, fillStyle: FillStyle = FillStyle()) -> some View { modifier(_BackgroundShapeModifier(style: style, shape: shape, fillStyle: fillStyle)) }
    @inlinable public func background<S: ShapeStyle, T: InsettableShape>(_ style: S, in shape: T, fillStyle: FillStyle = FillStyle()) -> some View { modifier(_InsettableBackgroundShapeModifier(style: style, shape: shape, fillStyle: fillStyle)) }
    @inlinable public func overlay<V: View>(alignment: Alignment = .center, @ViewBuilder content: () -> V) -> some View { modifier(_OverlayModifier(overlay: content(), alignment: alignment)) }
    @inlinable public func overlay<S: ShapeStyle>(_ style: S, ignoresSafeAreaEdges edges: Edge.Set = .all) -> some View { modifier(_OverlayStyleModifier(style: style, ignoresSafeAreaEdges: edges)) }
    @inlinable public func overlay<S: ShapeStyle, T: Shape>(_ style: S, in shape: T, fillStyle: FillStyle = FillStyle()) -> some View { modifier(_OverlayShapeModifier(style: style, shape: shape, fillStyle: fillStyle)) }
    @inlinable public func border<S: ShapeStyle>(_ content: S, width: CGFloat = 1) -> some View { overlay(Rectangle().strokeBorder(content, lineWidth: width)) }
    public func backgroundStyle<S: ShapeStyle>(_ style: S) -> some View { modifier(LocalModifier()) }
    public func glassEffect<S: Shape>(_ glass: Glass = .regular, in shape: S = DefaultGlassEffectShape()) -> some View {
        modifier(LocalModifier(wrapper: { n, c in n.map { DecorNode($0, [shapeNode(shape, glass.paint), shapeNode(shape, .color(RGBA(a: 0.12)), line: StrokeStyle(lineWidth: 0.8))], .center, true) } }))
    }
    public func tint<S: ShapeStyle>(_ tint: S?) -> some View { environment(\.tint, tint.map { AnyShapeStyle($0) }) }
    public func tint(_ tint: Color?) -> some View { environment(\.tint, tint.map { AnyShapeStyle($0) }) }
    public func accentColor(_ accentColor: Color?) -> some View { environment(\.accentColor, accentColor) }
    public func containerBackground<V: View>(for container: ContainerBackgroundPlacement, alignment: Alignment = .center, @ViewBuilder content: () -> V) -> some View { background(content(), alignment: alignment) }
    public func containerBackground<S: ShapeStyle>(_ style: S, for container: ContainerBackgroundPlacement) -> some View { background(style) }
}
public struct ContainerBackgroundPlacement: Hashable, Sendable { var n = 0; public static let window = Self(), widget = Self(n: 1), navigation = Self(n: 2) }

// MARK: identity, equality, subscriptions, environment

@frozen public struct IDView<Content: View, ID: Hashable>: View, Primitive {
    @usableFromInline var content: Content
    @usableFromInline var id: ID
    @inlinable public init(_ content: Content, id: ID) { self.content = content; self.id = id }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { let i = AnyHashable(id); return build(content, c.child("=\(id)")).map { PlacedNode($0.with(IDKey.self, i), before: { $1.places[i] = ($0, $1.scrollStack) }) } }
}
@frozen public struct EquatableView<Content: Equatable & View>: View, Primitive {
    public var content: Content
    @inlinable public init(content: Content) { self.content = content }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { build(content, c) }
}
@frozen public struct _UnaryViewAdaptor<Content: View>: View, Primitive {
    var content: Content
    public init(_ content: Content) { self.content = content }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [LayerNode(build(content, c), .center)] }
}
@frozen public struct SubscriptionView<PublisherType: Publisher, Content: View>: View, Primitive where PublisherType.Failure == Never {
    public var content: Content
    public var publisher: PublisherType
    public var action: (PublisherType.Output) -> Void
    @inlinable public init(content: Content, publisher: PublisherType, action: @escaping (PublisherType.Output) -> Void) { self.content = content; self.publisher = publisher; self.action = action }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let box: Holder<Receiver<PublisherType.Output>> = c.host.holder(c.path + "/sub") { Holder(Receiver()) }
        box.value.action = action
        if box.value.link == nil { let r = box.value; r.link = publisher.sink { [weak r] v in r?.action?(v) } }
        return build(content, c.child("s"))
    }
}
final class Receiver<T> { var action: ((T) -> Void)?; var link: AnyCancellable? }
final class Holder<T> { var value: T, gone: (() -> Void)?; init(_ v: T) { value = v }; deinit { gone?() } }
@frozen public struct _EnvironmentKeyTransformModifier<Value>: ViewModifier, PrimitiveModifier {
    public var keyPath: WritableKeyPath<EnvironmentValues, Value>
    public var transform: (inout Value) -> Void
    @inlinable public init(keyPath: WritableKeyPath<EnvironmentValues, Value>, transform: @escaping (inout Value) -> Void) { self.keyPath = keyPath; self.transform = transform }
    public typealias Body = Never
    func context(_ c: inout Ctx) { transform(&c.env[keyPath: keyPath]) }
}
extension View {
    @inlinable public func id<ID: Hashable>(_ id: ID) -> some View { IDView(self, id: id) }
    @inlinable public func onReceive<P: Publisher>(_ publisher: P, perform action: @escaping (P.Output) -> Void) -> some View where P.Failure == Never { SubscriptionView(content: self, publisher: publisher, action: action) }
    @inlinable public func transformEnvironment<V>(_ keyPath: WritableKeyPath<EnvironmentValues, V>, transform: @escaping (inout V) -> Void) -> some View { modifier(_EnvironmentKeyTransformModifier(keyPath: keyPath, transform: transform)) }
}
extension View where Self: Equatable { @inlinable public func equatable() -> EquatableView<Self> { EquatableView(content: self) } }

// MARK: preferences

public protocol PreferenceKey {
    associatedtype Value
    static var defaultValue: Value { get }
    static func reduce(value: inout Value, nextValue: () -> Value)
    static var _includesRemovedValues: Bool { get }
    static var _isReadableByHost: Bool { get }
    static func _preferenceValuesEqual(_ a: Value, _ b: Value) -> Bool
}
extension PreferenceKey {
    public static var _includesRemovedValues: Bool { false }
    public static var _isReadableByHost: Bool { false }
    public static func _preferenceValuesEqual(_ a: Value, _ b: Value) -> Bool { false }
}
extension PreferenceKey where Value: Equatable { public static func _preferenceValuesEqual(_ a: Value, _ b: Value) -> Bool { a == b } }
extension PreferenceKey where Value: ExpressibleByNilLiteral { public static var defaultValue: Value { nil } }
/// Preference values met while the views below are being placed.
final class Prefs {
    var all: [ObjectIdentifier: [Any]] = [:]
    func value<K: PreferenceKey>(_: K.Type) -> K.Value {
        let l = all[ObjectIdentifier(K.self)] ?? []
        guard var v = l.first as? K.Value else { return K.defaultValue }
        for n in l.dropFirst() { if let n = n as? K.Value { K.reduce(value: &v, nextValue: { n }) } }
        return v
    }
    func absorb(_ p: Prefs) { for (k, v) in p.all { all[k, default: []] += v } }
}
extension Host {
    func gather(_ f: () -> Void) -> Prefs { let old = prefs, p = Prefs(); prefs = p; f(); prefs = old; return p }
}
final class PrefNode: Wrapper {
    let change: (Prefs, R, Host) -> Void
    init(_ n: Node, _ f: @escaping (Prefs, R, Host) -> Void) { change = f; super.init(n) }
    override func place(_ r: R, _ h: Host) { let p = h.gather { child.place(r, h) }; change(p, r, h); h.prefs.absorb(p) }
}
@frozen public struct _PreferenceWritingModifier<Key: PreferenceKey>: ViewModifier, PrimitiveModifier {
    public var value: Key.Value
    @inlinable public init(key: Key.Type = Key.self, value: Key.Value) { self.value = value }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { PrefNode($0) { p, _, _ in p.all[ObjectIdentifier(Key.self)] = [value] } } }
}
@frozen public struct _PreferenceTransformModifier<Key: PreferenceKey>: ViewModifier, PrimitiveModifier {
    public var transform: (inout Key.Value) -> Void
    @inlinable public init(key: Key.Type = Key.self, transform: @escaping (inout Key.Value) -> Void) { self.transform = transform }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { PrefNode($0) { p, _, _ in var v = p.value(Key.self); transform(&v); p.all[ObjectIdentifier(Key.self)] = [v] } } }
}
@frozen public struct _PreferenceActionModifier<Key: PreferenceKey>: ViewModifier, PrimitiveModifier where Key.Value: Equatable {
    public var action: (Key.Value) -> Void
    @inlinable public init(action: @escaping (Key.Value) -> Void) { self.action = action }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] {
        let path = c.path + "/pref"
        return [PrefNode(n.count == 1 ? n[0] : LayerNode(n, .center)) { p, _, h in
            let v = p.value(Key.self)
            if h.values[path] as? Key.Value != v { h.values[path] = v; h.after.append { action(v) } }
            h.usedValues.insert(path)
        }]
    }
}
extension View {
    @inlinable public func preference<K: PreferenceKey>(key: K.Type = K.self, value: K.Value) -> some View { modifier(_PreferenceWritingModifier<K>(value: value)) }
    @inlinable public func transformPreference<K: PreferenceKey>(_ key: K.Type = K.self, _ callback: @escaping (inout K.Value) -> Void) -> some View { modifier(_PreferenceTransformModifier<K>(transform: callback)) }
    @inlinable public func onPreferenceChange<K: PreferenceKey>(_ key: K.Type = K.self, perform action: @escaping (K.Value) -> Void) -> some View where K.Value: Equatable { modifier(_PreferenceActionModifier<K>(action: action)) }
    public func anchorPreference<A, K: PreferenceKey>(key _: K.Type = K.self, value: Anchor<A>.Source, transform: @escaping (Anchor<A>) -> K.Value) -> some View {
        modifier(LocalModifier(wrapper: { n, _ in n.map { PrefNode($0) { p, r, _ in p.all[ObjectIdentifier(K.self)] = [transform(Anchor(value.box.at(r)))] } } }))
    }
    public func transformAnchorPreference<A, K: PreferenceKey>(key _: K.Type = K.self, value: Anchor<A>.Source, transform: @escaping (inout K.Value, Anchor<A>) -> Void) -> some View {
        modifier(LocalModifier(wrapper: { n, _ in n.map { PrefNode($0) { p, r, _ in var v = p.value(K.self); transform(&v, Anchor(value.box.at(r))); p.all[ObjectIdentifier(K.self)] = [v] } } }))
    }
    public func overlayPreferenceValue<K: PreferenceKey, T: View>(_ key: K.Type = K.self, alignment: Alignment = .center, @ViewBuilder _ transform: @escaping (K.Value) -> T) -> some View {
        modifier(LocalModifier(wrapper: { n, c in n.map { PrefNode($0) { p, r, h in for e in build(transform(p.value(K.self)), c.child("op")) { e.place(aligned(e.size(Prop(w: r.w, h: r.h)), r, alignment), h) } } } }))
    }
    public func backgroundPreferenceValue<K: PreferenceKey, T: View>(_ key: K.Type = K.self, alignment: Alignment = .center, @ViewBuilder _ transform: @escaping (K.Value) -> T) -> some View { overlayPreferenceValue(key, alignment: alignment, transform) }
    public func preferredColorScheme(_ colorScheme: ColorScheme?) -> some View { preference(key: PreferredColorSchemeKey.self, value: colorScheme) }
}
public struct PreferredColorSchemeKey: PreferenceKey {
    public static func reduce(value: inout ColorScheme?, nextValue: () -> ColorScheme?) { if value == nil { value = nextValue() } }
    public typealias Value = ColorScheme?
}

// MARK: geometry

public enum CoordinateSpace: Hashable { case global, local, named(AnyHashable); public var isGlobal: Bool { self == .global }; public var isLocal: Bool { self == .local } }
public protocol CoordinateSpaceProtocol { var coordinateSpace: CoordinateSpace { get } }
public struct LocalCoordinateSpace: CoordinateSpaceProtocol, Sendable { public init() {}; public var coordinateSpace: CoordinateSpace { .local } }
public struct GlobalCoordinateSpace: CoordinateSpaceProtocol, Sendable { public init() {}; public var coordinateSpace: CoordinateSpace { .global } }
public struct NamedCoordinateSpace: CoordinateSpaceProtocol, Equatable { var name: AnyHashable; public var coordinateSpace: CoordinateSpace { .named(name) } }
extension CoordinateSpaceProtocol where Self == LocalCoordinateSpace { public static var local: LocalCoordinateSpace { .init() } }
extension CoordinateSpaceProtocol where Self == GlobalCoordinateSpace { public static var global: GlobalCoordinateSpace { .init() } }
extension CoordinateSpaceProtocol where Self == NamedCoordinateSpace {
    public static func named<N: Hashable>(_ name: N) -> NamedCoordinateSpace { .init(name: AnyHashable(name)) }
    public static var scrollView: NamedCoordinateSpace { .init(name: AnyHashable("_scroll")) }
}
@frozen public struct _CoordinateSpaceModifier<Name: Hashable>: ViewModifier, PrimitiveModifier {
    public var name: Name
    @inlinable public init(name: Name) { self.name = name }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { let k = AnyHashable(name); return n.map { PlacedNode($0, before: { $1.spaces[k] = $0 }) } }
}
extension Host {
    /// `r` (in the canvas) as seen from a coordinate space; `own` is the view that asks.
    func seen(_ r: R, _ s: CoordinateSpace, _ own: R) -> R {
        switch s {
        case .global: return r
        case .local: return R(x: r.x - own.x, y: r.y - own.y, w: r.w, h: r.h)
        case .named(let n): let o = spaces[n] ?? R(); return R(x: r.x - o.x, y: r.y - o.y, w: r.w, h: r.h)
        }
    }
}
public struct GeometryProxy {
    var r: R
    weak var host: Host?
    public var size: CGSize { CGSize(Sz(w: r.w, h: r.h)) }
    public var safeAreaInsets: EdgeInsets { EdgeInsets() }
    public func frame(in space: CoordinateSpace) -> CGRect { CGRect(host?.seen(r, space, r) ?? r) }
    public func frame<S: CoordinateSpaceProtocol>(in space: S) -> CGRect { frame(in: space.coordinateSpace) }
    public func bounds(of space: NamedCoordinateSpace) -> CGRect? { host?.spaces[space.name].map { CGRect(R(x: $0.x - r.x, y: $0.y - r.y, w: $0.w, h: $0.h)) } }
    public subscript<T>(anchor: Anchor<T>) -> T { anchor.box.seen(r) }
}
/// A place that other views can ask for.
@frozen public struct Anchor<Value> {
    @usableFromInline var box: AnchorBox<Value>
    init(_ b: AnchorBox<Value>) { box = b }
    @frozen public struct Source { var box: AnchorBox<Value> }
}
@usableFromInline class AnchorBox<Value> {
    let get: (R, R) -> Value, own: R
    init(_ own: R, _ g: @escaping (R, R) -> Value) { self.own = own; get = g }
    func at(_ r: R) -> AnchorBox { AnchorBox(r, get) }
    func seen(_ from: R) -> Value { get(own, from) }
}
extension Anchor.Source where Value == CGRect {
    public static var bounds: Anchor<CGRect>.Source { .init(box: AnchorBox(R()) { o, f in CGRect(R(x: o.x - f.x, y: o.y - f.y, w: o.w, h: o.h)) }) }
    public static func rect(_ r: CGRect) -> Anchor<CGRect>.Source { let q = r.r; return .init(box: AnchorBox(R()) { o, f in CGRect(R(x: o.x - f.x + q.x, y: o.y - f.y + q.y, w: q.w, h: q.h)) }) }
}
extension Anchor.Source where Value == CGPoint {
    static func unit(_ u: UnitPoint) -> Anchor<CGPoint>.Source { .init(box: AnchorBox(R()) { o, f in CGPoint(o.x - f.x + o.w * u.x.native, o.y - f.y + o.h * u.y.native) }) }
    public static func point(_ p: CGPoint) -> Anchor<CGPoint>.Source { .init(box: AnchorBox(R()) { o, f in CGPoint(o.x - f.x + p.x.native, o.y - f.y + p.y.native) }) }
    public static func unitPoint(_ p: UnitPoint) -> Anchor<CGPoint>.Source { unit(p) }
    public static var center: Anchor<CGPoint>.Source { unit(.center) }
    public static var top: Anchor<CGPoint>.Source { unit(.top) }
    public static var bottom: Anchor<CGPoint>.Source { unit(.bottom) }
    public static var leading: Anchor<CGPoint>.Source { unit(.leading) }
    public static var trailing: Anchor<CGPoint>.Source { unit(.trailing) }
    public static var topLeading: Anchor<CGPoint>.Source { unit(.topLeading) }
    public static var bottomTrailing: Anchor<CGPoint>.Source { unit(.bottomTrailing) }
}
@frozen public struct GeometryReader<Content: View>: View, Primitive {
    public var content: (GeometryProxy) -> Content
    @inlinable public init(@ViewBuilder content: @escaping (GeometryProxy) -> Content) { self.content = content }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { let f = content; return [LateNode { r, h in build(f(GeometryProxy(r: r, host: h)), c.child("G")) }] }
}
/// Views that are only known once their room is: placed at the top left of it.
final class LateNode: Node {
    let make: (R, Host) -> [Node], align: Alignment
    init(_ a: Alignment = .topLeading, _ m: @escaping (R, Host) -> [Node]) { align = a; make = m }
    override func measured(_ p: Prop) -> Sz { Sz(w: p.w ?? 10, h: p.h ?? 10) }
    override func place(_ r: R, _ h: Host) { for n in make(r, h) { n.place(aligned(n.size(Prop(w: r.w, h: r.h)), r, align), h) } }
}
@frozen public struct _GeometryActionModifier<Value: Equatable>: ViewModifier, PrimitiveModifier {
    public var value: (GeometryProxy) -> Value
    public var action: (Value) -> Void
    public init(value: @escaping (GeometryProxy) -> Value, action: @escaping (Value) -> Void) { self.value = value; self.action = action }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { geometryChange(n, c, value) { _, v in action(v) } }
}
func geometryChange<T: Equatable>(_ n: [Node], _ c: Ctx, _ value: @escaping (GeometryProxy) -> T, _ action: @escaping (T, T) -> Void) -> [Node] {
    let path = c.path + "/geo"
    return n.enumerated().map { i, n in PlacedNode(n, after: { r, h in
        let v = value(GeometryProxy(r: r, host: h)), k = path + String(i), old = h.values[k] as? T
        h.usedValues.insert(k)
        if old != v { h.values[k] = v; h.after.append { action(old ?? v, v) } }
    }) }
}
extension View {
    public func onGeometryChange<T: Equatable>(for type: T.Type, of transform: @escaping (GeometryProxy) -> T, action: @escaping (T, T) -> Void) -> some View { modifier(LocalModifier(wrapper: { geometryChange($0, $1, transform, action) })) }
    @_disfavoredOverload public func onGeometryChange<T: Equatable>(for type: T.Type, of transform: @escaping (GeometryProxy) -> T, action: @escaping (T) -> Void) -> some View { modifier(_GeometryActionModifier(value: transform, action: action)) }
}

// MARK: animation (Machdock goes to the final state at once)

@usableFromInline class AnimationBoxBase: @unchecked Sendable { let seconds: Double; init(_ s: Double) { seconds = s } }
@frozen public struct Animation: Equatable, Hashable, Sendable {
    @usableFromInline var box: AnimationBoxBase
    init(_ s: Double) { box = AnimationBoxBase(s) }
    public static func == (a: Animation, b: Animation) -> Bool { a.box.seconds == b.box.seconds }
    public func hash(into h: inout Hasher) { h.combine(box.seconds) }
    public static let `default` = Animation(0.35)
    public static func easeInOut(duration: Double) -> Animation { Animation(duration) }
    public static func easeIn(duration: Double) -> Animation { Animation(duration) }
    public static func easeOut(duration: Double) -> Animation { Animation(duration) }
    public static func linear(duration: Double) -> Animation { Animation(duration) }
    public static var easeInOut: Animation { Animation(0.35) }
    public static var easeIn: Animation { Animation(0.35) }
    public static var easeOut: Animation { Animation(0.35) }
    public static var linear: Animation { Animation(0.35) }
    public static func timingCurve(_ a: Double, _ b: Double, _ c: Double, _ d: Double, duration: Double = 0.35) -> Animation { Animation(duration) }
    public static func spring(response: Double = 0.5, dampingFraction: Double = 0.825, blendDuration: Double = 0) -> Animation { Animation(response) }
    public static func spring(duration: Double = 0.5, bounce: Double = 0, blendDuration: Double = 0) -> Animation { Animation(duration) }
    public static func interactiveSpring(response: Double = 0.15, dampingFraction: Double = 0.86, blendDuration: Double = 0.25) -> Animation { Animation(response) }
    public static func interpolatingSpring(mass: Double = 1, stiffness: Double, damping: Double, initialVelocity: Double = 0) -> Animation { Animation(0.5) }
    public static var spring: Animation { Animation(0.5) }
    public static var smooth: Animation { Animation(0.5) }
    public static var snappy: Animation { Animation(0.5) }
    public static var bouncy: Animation { Animation(0.5) }
    public static func smooth(duration: Double = 0.5, extraBounce: Double = 0) -> Animation { Animation(duration) }
    public static func snappy(duration: Double = 0.5, extraBounce: Double = 0) -> Animation { Animation(duration) }
    public static func bouncy(duration: Double = 0.5, extraBounce: Double = 0) -> Animation { Animation(duration) }
    public func delay(_ delay: Double) -> Animation { Animation(box.seconds + delay) }
    public func speed(_ speed: Double) -> Animation { Animation(box.seconds / max(speed, 0.001)) }
    public func repeatCount(_ repeatCount: Int, autoreverses: Bool = true) -> Animation { self }
    public func repeatForever(autoreverses: Bool = true) -> Animation { self }
}
public struct AnimationCompletionCriteria: Hashable, Sendable { var n = 0; public static let logicallyComplete = Self(), removed = Self(n: 1) }
public func withAnimation<R>(_ animation: Animation? = .default, _ body: () throws -> R) rethrows -> R { try body() }
public func withAnimation<R>(_ animation: Animation? = .default, completionCriteria: AnimationCompletionCriteria = .logicallyComplete, _ body: () throws -> R, completion: @escaping () -> Void) rethrows -> R {
    let r = try body()
    onMain(after: animation?.box.seconds ?? 0, completion)
    return r
}
public func withTransaction<R>(_ transaction: Transaction, _ body: () throws -> R) rethrows -> R { try body() }
@frozen public struct _AnimationModifier<Value: Equatable>: ViewModifier, PrimitiveModifier {
    public var animation: Animation?
    public var value: Value
    @inlinable public init(animation: Animation?, value: Value) { self.animation = animation; self.value = value }
    public typealias Body = Never
}
@frozen public struct _TransactionModifier: ViewModifier, PrimitiveModifier {
    public var transform: (inout Transaction) -> Void
    @inlinable public init(transform: @escaping (inout Transaction) -> Void) { self.transform = transform }
    public typealias Body = Never
}
extension View {
    @inlinable public func animation<V: Equatable>(_ animation: Animation?, value: V) -> some View { modifier(_AnimationModifier(animation: animation, value: value)) }
    @inlinable public func animation(_ animation: Animation?) -> some View { modifier(_TransactionModifier { t in if !t.disablesAnimations { t.animation = animation } }) }
    @inlinable public func transaction(_ transform: @escaping (inout Transaction) -> Void) -> some View { modifier(_TransactionModifier(transform: transform)) }
    public func contentTransition(_ transition: ContentTransition) -> some View { modifier(LocalModifier()) }
}
public struct ContentTransition: Equatable, Sendable {
    var n = 0
    public static let identity = Self(), opacity = Self(n: 1), interpolate = Self(n: 2)
    public static func numericText(countsDown: Bool = false) -> ContentTransition { Self(n: 3) }
    public static func numericText(value: Double) -> ContentTransition { Self(n: 3) }
    public static func symbolEffect<T: ContentTransitionSymbolEffect & SymbolEffect>(_ effect: T, options: SymbolEffectOptions = .default) -> ContentTransition { Self(n: 4) }
    public static var symbolEffect: ContentTransition { Self(n: 4) }
}
@usableFromInline class AnyTransitionBox: @unchecked Sendable { init() {} }
@frozen public struct AnyTransition: @unchecked Sendable {
    @usableFromInline var box: AnyTransitionBox
    init() { box = AnyTransitionBox() }
    public init<T: Transition>(_ transition: T) { self.init() }
    public static let opacity = AnyTransition(), identity = AnyTransition()
    public static var slide: AnyTransition { .init() }
    public static var scale: AnyTransition { .init() }
    public static func scale(scale: CGFloat, anchor: UnitPoint = .center) -> AnyTransition { .init() }
    public static func move(edge: Edge) -> AnyTransition { .init() }
    public static func push(from edge: Edge) -> AnyTransition { .init() }
    public static func offset(_ offset: CGSize) -> AnyTransition { .init() }
    public static func offset(x: CGFloat = 0, y: CGFloat = 0) -> AnyTransition { .init() }
    public static func asymmetric(insertion: AnyTransition, removal: AnyTransition) -> AnyTransition { insertion }
    public static func modifier<E: ViewModifier>(active: E, identity: E) -> AnyTransition { .init() }
    public func combined(with other: AnyTransition) -> AnyTransition { self }
    public func animation(_ animation: Animation?) -> AnyTransition { self }
}
@frozen public enum TransitionPhase: Sendable { case willAppear, identity, didDisappear; public var isIdentity: Bool { self == .identity }; public var value: Double { self == .willAppear ? -1 : self == .identity ? 0 : 1 } }
public struct TransitionProperties: Sendable { var m = true; public init(hasMotion: Bool = true) { m = hasMotion }; public var hasMotion: Bool { m } }
public protocol Transition {
    associatedtype Body: View
    @ViewBuilder func body(content: Content, phase: TransitionPhase) -> Body
    static var properties: TransitionProperties { get }
    typealias Content = PlaceholderContentView<Self>
}
extension Transition {
    public static var properties: TransitionProperties { TransitionProperties() }
    public func combined<T: Transition>(with other: T) -> some Transition { self }
    public func animation(_ animation: Animation?) -> some Transition { self }
}
public struct PlaceholderContentView<Value>: View { public typealias Body = Never }
public struct OpacityTransition: Transition { public init() {}; public func body(content: Content, phase: TransitionPhase) -> some View { content }; public static let properties = TransitionProperties(hasMotion: false) }
public struct IdentityTransition: Transition { public init() {}; public func body(content: Content, phase: TransitionPhase) -> some View { content } }
public struct SlideTransition: Transition { public init() {}; public func body(content: Content, phase: TransitionPhase) -> some View { content } }
public struct MoveTransition: Transition { public var edge: Edge; public init(edge: Edge) { self.edge = edge }; public func body(content: Content, phase: TransitionPhase) -> some View { content } }
public struct ScaleTransition: Transition { public var scale: Double, anchor: UnitPoint; public init(_ scale: Double, anchor: UnitPoint = .center) { self.scale = scale; self.anchor = anchor }; public func body(content: Content, phase: TransitionPhase) -> some View { content } }
extension Transition where Self == OpacityTransition { public static var opacity: OpacityTransition { .init() } }
extension Transition where Self == IdentityTransition { public static var identity: IdentityTransition { .init() } }
extension Transition where Self == SlideTransition { public static var slide: SlideTransition { .init() } }
extension Transition where Self == MoveTransition { public static func move(edge: Edge) -> Self { .init(edge: edge) } }
extension Transition where Self == ScaleTransition { public static var scale: ScaleTransition { .init(0) }; public static func scale(_ scale: Double, anchor: UnitPoint = .center) -> Self { .init(scale, anchor: anchor) } }

@frozen @propertyWrapper public struct Namespace: DynamicProperty, InstalledProperty, Sendable {
    @usableFromInline var id: Int
    @inlinable public init() { id = 0 }
    public var wrappedValue: Namespace.ID { Namespace.ID(id: id) }
    @frozen public struct ID: Hashable, Sendable { var id: Int }
    mutating func install(_ c: Ctx) { id = c.path.hashValue }
}
@frozen public struct MatchedGeometryProperties: OptionSet, Sendable {
    public let rawValue: UInt32
    @inlinable public init(rawValue: UInt32) { self.rawValue = rawValue }
    public static let position = Self(rawValue: 1), size = Self(rawValue: 2), frame = Self(rawValue: 3)
}
@frozen public struct _MatchedGeometryEffect<ID: Hashable>: ViewModifier, PrimitiveModifier {
    public var id: ID, namespace: Namespace.ID, properties: MatchedGeometryProperties, anchor: UnitPoint, isSource: Bool
    @inlinable public init(id: ID, namespace: Namespace.ID, properties: MatchedGeometryProperties, anchor: UnitPoint, isSource: Bool) { self.id = id; self.namespace = namespace; self.properties = properties; self.anchor = anchor; self.isSource = isSource }
    public typealias Body = Never
}
public struct _SymbolEffect { var dummy = 0 }
@frozen public struct _DiscreteSymbolEffectModifier<Value: Equatable>: ViewModifier, PrimitiveModifier {
    @usableFromInline var effect: SymbolEffectConfiguration
    @usableFromInline var options: SymbolEffectOptions
    @usableFromInline var value: Value
    public typealias Body = Never
}
@frozen public struct _IndefiniteSymbolEffectModifier: ViewModifier, PrimitiveModifier {
    @usableFromInline var effect: SymbolEffectConfiguration
    @usableFromInline var options: SymbolEffectOptions
    @usableFromInline var isActive: Bool
    public typealias Body = Never
}
extension View {
    @inlinable public func matchedGeometryEffect<ID: Hashable>(id: ID, in namespace: Namespace.ID, properties: MatchedGeometryProperties = .frame, anchor: UnitPoint = .center, isSource: Bool = true) -> some View { modifier(_MatchedGeometryEffect(id: id, namespace: namespace, properties: properties, anchor: anchor, isSource: isSource)) }
    public func symbolEffect<T: IndefiniteSymbolEffect & SymbolEffect>(_ effect: T, options: SymbolEffectOptions = .default, isActive: Bool = true) -> some View { modifier(_IndefiniteSymbolEffectModifier(effect: effect.configuration, options: options, isActive: isActive)) }
    public func symbolEffect<T: DiscreteSymbolEffect & SymbolEffect, U: Equatable>(_ effect: T, options: SymbolEffectOptions = .default, value: U) -> some View { modifier(_DiscreteSymbolEffectModifier(effect: effect.configuration, options: options, value: value)) }
    public func symbolEffectsRemoved(_ isEnabled: Bool = true) -> some View { modifier(LocalModifier()) }
}

// MARK: tasks

@frozen public struct _TaskModifier: ViewModifier, PrimitiveModifier {
    public var action: @Sendable () async -> Void
    public var priority: TaskPriority
    @inlinable public init(priority: TaskPriority, action: @escaping @Sendable () async -> Void) { self.priority = priority; self.action = action }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { runTask(n, c, "", priority, action) }
}
@frozen public struct _TaskValueModifier<Value: Equatable>: ViewModifier, PrimitiveModifier {
    public var action: @Sendable () async -> Void
    public var priority: TaskPriority
    public var value: Value
    @inlinable public init(value: Value, priority: TaskPriority, action: @escaping @Sendable () async -> Void) { self.value = value; self.priority = priority; self.action = action }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { runTask(n, c, value, priority, action) }
}
/// Executor preference and isolation of newer Swift versions only travel through here.
public protocol _WMTaskExecutor: AnyObject {}
@frozen public struct _TaskModifier2: ViewModifier, PrimitiveModifier {
    var name: String?, priority: TaskPriority, action: () async -> Void
    @_silgen_name("$s7SwiftUI14_TaskModifier2V4name18executorPreference8priority6actionACSS_Sch_pSgScPyyYaYAcntcfC")
    public static func make(name: __owned String, executorPreference: __owned (any _WMTaskExecutor)?, priority: __owned TaskPriority, action: __owned @escaping () async -> Void) -> Self { _TaskModifier2(n: name, p: priority, a: action) }
    init(n: String, p: TaskPriority, a: @escaping () async -> Void) { name = n; priority = p; action = a }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { runTask(n, c, "", priority, action) }
}
@frozen public struct _TaskValueModifier2<Value: Equatable>: ViewModifier, PrimitiveModifier {
    var value: Value, name: String?, priority: TaskPriority, action: () async -> Void
    @_silgen_name("$s7SwiftUI19_TaskValueModifier2V2id4name18executorPreference8priority6actionACyxGx_SSSch_pSgScPyyYaYAcntcfC")
    public static func make(id: __owned Value, name: __owned String, executorPreference: __owned (any _WMTaskExecutor)?, priority: __owned TaskPriority, action: __owned @escaping () async -> Void) -> Self { _TaskValueModifier2(v: id, n: name, p: priority, a: action) }
    init(v: Value, n: String, p: TaskPriority, a: @escaping () async -> Void) { value = v; name = n; priority = p; action = a }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { runTask(n, c, value, priority, action) }
}
final class Running<V> { var value: V?, task: Task<Void, Never>?; deinit { task?.cancel() } }
func runTask<V: Equatable>(_ n: [Node], _ c: Ctx, _ v: V, _ p: TaskPriority, _ f: @escaping () async -> Void) -> [Node] {
    let r: Running<V> = c.host.holder(c.path + "/task") { Running() }
    if r.value != v {
        r.value = v
        c.host.after.append { r.task?.cancel(); r.task = startTask(p, f) }
    }
    return n
}
func startTask(_ p: TaskPriority, _ f: @escaping () async -> Void) -> Task<Void, Never> { Task(priority: p) { @MainActor in await f() } }
extension View {
    @inlinable public func task(priority: TaskPriority = .userInitiated, _ action: @escaping @Sendable () async -> Void) -> some View { modifier(_TaskModifier(priority: priority, action: action)) }
    public func task<T: Equatable>(id value: T, priority: TaskPriority = .userInitiated, _ action: @escaping @Sendable () async -> Void) -> some View { modifier(_TaskValueModifier(value: value, priority: priority, action: action)) }
    public func onChange<V: Equatable>(of value: V, initial: Bool = false, _ action: @escaping (V, V) -> Void) -> some View { modifier(LocalModifier(wrapper: { n, c in c.host.changed(c.path, value, initial, action); return n })) }
    public func onChange<V: Equatable>(of value: V, initial: Bool = false, _ action: @escaping () -> Void) -> some View { modifier(LocalModifier(wrapper: { n, c in c.host.changed(c.path, value, initial) { _, _ in action() }; return n })) }
}
