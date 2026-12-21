// Stacks, grids, lists, forms, scroll views, tabs, navigation, layouts written by the app.
import Foundation
import FoundationNew

// MARK: variadic views

/// Every requirement on a generic parameter counts: apps find the field offsets behind the witness tables.
public protocol _VariadicView_Root { static var _viewListOptions: Int { get } }
extension _VariadicView_Root { public static var _viewListOptions: Int { 0 } }
public protocol _VariadicView_ViewRoot: _VariadicView_Root {
    static func _makeView(root: _GraphValue<Self>, inputs: _ViewInputs, body: (_Graph, _ViewInputs) -> _ViewListOutputs) -> _ViewOutputs
    static func _makeViewList(root: _GraphValue<Self>, inputs: _ViewListInputs, body: @escaping (_Graph, _ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs
    static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int?
    associatedtype Body: View
    @ViewBuilder func body(children: _VariadicView.Children) -> Body
}
extension _VariadicView_ViewRoot {
    public static func _makeView(root: _GraphValue<Self>, inputs: _ViewInputs, body: (_Graph, _ViewInputs) -> _ViewListOutputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(root: _GraphValue<Self>, inputs: _ViewListInputs, body: @escaping (_Graph, _ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs { _ViewListOutputs() }
    public static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int? { nil }
}
extension _VariadicView_ViewRoot where Body == Never { public func body(children: _VariadicView.Children) -> Never { fatalError() } }
public protocol _VariadicView_UnaryViewRoot: _VariadicView_ViewRoot {}
extension _VariadicView_UnaryViewRoot {
    public static func _makeViewList(root: _GraphValue<Self>, inputs: _ViewListInputs, body: @escaping (_Graph, _ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs { _ViewListOutputs() }
    public static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int? { 1 }
}
public protocol _VariadicView_MultiViewRoot: _VariadicView_ViewRoot {}
extension _VariadicView_MultiViewRoot {
    public static func _makeView(root: _GraphValue<Self>, inputs: _ViewInputs, body: (_Graph, _ViewInputs) -> _ViewListOutputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int? { nil }
}
@frozen public enum _VariadicView {
    public typealias Root = _VariadicView_Root
    public typealias ViewRoot = _VariadicView_ViewRoot
    public typealias Children = _VariadicView_Children
    public typealias UnaryViewRoot = _VariadicView_UnaryViewRoot
    public typealias MultiViewRoot = _VariadicView_MultiViewRoot
    @frozen public struct Tree<Root: _VariadicView_Root, Content> {
        public var root: Root
        public var content: Content
        @inlinable init(root: Root, content: Content) { self.root = root; self.content = content }
        @inlinable public init(_ root: Root, @ViewBuilder content: () -> Content) { self.root = root; self.content = content() }
    }
}
extension _VariadicView.Tree: View where Root: _VariadicView_ViewRoot, Content: View { public typealias Body = Never }
/// Roots Machdock lays out itself.
protocol OwnRoot { func nodes(_ kids: [Node], _ c: Ctx) -> [Node] }
extension _VariadicView.Tree: Primitive where Root: _VariadicView_ViewRoot, Content: View {
    func nodes(_ c: Ctx) -> [Node] {
        let kids = build(content, c.child("T"))
        if let o = root as? OwnRoot { return o.nodes(kids, c) }
        var r = root
        installProperties(&r, c.child("root"))
        return build(r.body(children: _VariadicView_Children(kids)), c.child("R"))
    }
}
public struct _VariadicView_Children: View, Primitive, RandomAccessCollection {
    var kids: [Element]
    init(_ n: [Node]) { kids = flat(n).enumerated().map { Element(node: $1, at: $0) } }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { kids.map { $0.node } }
    public struct Element: View, Primitive, Identifiable {
        var node: Node
        let at: Int
        public var id: AnyHashable { node.trait(IDKey.self) ?? node.trait(ElementKey.self) ?? AnyHashable(at) }
        public func id<ID: Hashable>(as _: ID.Type = ID.self) -> ID? { (node.trait(IDKey.self)?.base as? ID) ?? (node.trait(ElementKey.self)?.base as? ID) }
        public subscript<Trait: _ViewTraitKey>(key: Trait.Type) -> Trait.Value {
            get { node.trait(key) }
            set { node = node.with(key, newValue) }
        }
        public typealias Body = Never
        func nodes(_ c: Ctx) -> [Node] { [node] }
    }
    public var startIndex: Int { 0 }
    public var endIndex: Int { kids.count }
    public subscript(index: Int) -> Element { kids[index] }
}
/// What ForEach says about its elements.
struct ElementKey: _ViewTraitKey { static var defaultValue: AnyHashable? { nil } }
struct ElementIndexKey: _ViewTraitKey { static var defaultValue: Int? { nil } }

// MARK: stacks

@frozen public struct _HStackLayout: _VariadicView_Root {
    public var alignment: VerticalAlignment
    public var spacing: CGFloat?
    @inlinable public init(alignment: VerticalAlignment = .center, spacing: CGFloat? = nil) { self.alignment = alignment; self.spacing = spacing }
}
@frozen public struct _VStackLayout: _VariadicView_Root {
    public var alignment: HorizontalAlignment
    public var spacing: CGFloat?
    @inlinable public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil) { self.alignment = alignment; self.spacing = spacing }
}
@frozen public struct _ZStackLayout: _VariadicView_Root {
    public var alignment: Alignment
    @inlinable public init(alignment: Alignment = .center) { self.alignment = alignment }
}
@frozen public struct HStack<Content: View>: View, Primitive {
    @usableFromInline var _tree: _VariadicView.Tree<_HStackLayout, Content>
    @inlinable public init(alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> Content) {
        _tree = .init(root: _HStackLayout(alignment: alignment, spacing: spacing), content: content())
    }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [StackNode(flat(build(_tree.content, c.child("H"))), false, _tree.root.alignment.key, _tree.root.spacing?.native)] }
}
@frozen public struct VStack<Content: View>: View, Primitive {
    @usableFromInline var _tree: _VariadicView.Tree<_VStackLayout, Content>
    @inlinable public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> Content) {
        _tree = .init(root: _VStackLayout(alignment: alignment, spacing: spacing), content: content())
    }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [StackNode(flat(build(_tree.content, c.child("V"))), true, _tree.root.alignment.key, _tree.root.spacing?.native)] }
}
@frozen public struct ZStack<Content: View>: View, Primitive {
    @usableFromInline var _tree: _VariadicView.Tree<_ZStackLayout, Content>
    @inlinable public init(alignment: Alignment = .center, @ViewBuilder content: () -> Content) { _tree = .init(root: _ZStackLayout(alignment: alignment), content: content()) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [LayerNode(build(_tree.content, c.child("Z")), _tree.root.alignment)] }
}
@frozen public struct Spacer: View, Primitive {
    public var minLength: CGFloat?
    @inlinable public init(minLength: CGFloat? = nil) { self.minLength = minLength }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [SpacerNode(minLength?.native ?? 8)] }
}
public struct Divider: View, Primitive {
    public init() {}
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [DividerNode()] }
}
public struct PinnedScrollableViews: OptionSet, Sendable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }
    public static let sectionHeaders = PinnedScrollableViews(rawValue: 1), sectionFooters = PinnedScrollableViews(rawValue: 2)
}
public struct LazyVStack<Content: View>: View, Primitive {
    var alignment: HorizontalAlignment, spacing: CGFloat?, content: Content
    public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, pinnedViews: PinnedScrollableViews = .init(), @ViewBuilder content: () -> Content) { self.alignment = alignment; self.spacing = spacing; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [WideNode(StackNode(flat(build(content, c.child("V"))), true, alignment.key, spacing?.native), true, false, Alignment(horizontal: alignment, vertical: .top))] }
}
public struct LazyHStack<Content: View>: View, Primitive {
    var alignment: VerticalAlignment, spacing: CGFloat?, content: Content
    public init(alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, pinnedViews: PinnedScrollableViews = .init(), @ViewBuilder content: () -> Content) { self.alignment = alignment; self.spacing = spacing; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [WideNode(StackNode(flat(build(content, c.child("H"))), false, alignment.key, spacing?.native), false, true, Alignment(horizontal: .leading, vertical: alignment))] }
}
/// Takes all the room it is offered in one direction.
final class WideNode: Wrapper {
    let w: Bool, hh: Bool, a: Alignment
    init(_ n: Node, _ w: Bool, _ h: Bool, _ a: Alignment = .center) { self.w = w; hh = h; self.a = a; super.init(n) }
    override func measured(_ p: Prop) -> Sz {
        let s = child.size(p)
        func one(_ on: Bool, _ o: Double?, _ v: Double) -> Double { if on, let o = o, o.isFinite { return max(o, v) }; return v }
        return Sz(w: one(w, p.w, s.w), h: one(hh, p.h, s.h))
    }
    override func place(_ r: R, _ h: Host) { child.place(aligned(child.size(Prop(w: r.w, h: r.h)), r, a), h) }
}

// MARK: ForEach

public struct ForEach<Data: RandomAccessCollection, ID: Hashable, Content> {
    public var data: Data
    public var content: (Data.Element) -> Content
    var id: (Data.Element) -> ID
    init(_ d: Data, _ i: @escaping (Data.Element) -> ID, _ c: @escaping (Data.Element) -> Content) { data = d; id = i; content = c }
    @_silgen_name("$s7SwiftUI7ForEachVAAE6create_2id7contentACyxq_q0_Gx_s7KeyPathCy7ElementQzq_Gq0_AKctFZ")
    public static func create(_ data: Data, id: KeyPath<Data.Element, ID>, @ViewBuilder content: @escaping (Data.Element) -> Content) -> ForEach<Data, ID, Content> { .init(data, { $0[keyPath: id] }, content) }
}
extension ForEach: View where Content: View { public typealias Body = Never }
extension ForEach: DynamicViewContent where Content: View {}
extension ForEach: Primitive where Content: View {
    func nodes(_ c: Ctx) -> [Node] {
        var n = -1
        return data.flatMap { e -> [Node] in
            n += 1
            let i = id(e), key = AnyHashable(i)
            return build(content(e), c.child("#\(i)")).map { TraitNode($0, [ObjectIdentifier(ElementKey.self): key, ObjectIdentifier(ElementIndexKey.self): n]) }
        }
    }
}
extension ForEach where ID == Data.Element.ID, Data.Element: Identifiable {
    public static func create(_ data: Data, @ViewBuilder content: @escaping (Data.Element) -> Content) -> ForEach<Data, ID, Content> { .init(data, { $0.id }, content) }
}
extension ForEach where ID == Data.Element.ID, Content: View, Data.Element: Identifiable {
    public init(_ data: Data, @ViewBuilder content: @escaping (Data.Element) -> Content) { self.init(data, { $0.id }, content) }
}
extension ForEach where Content: View {
    public init(_ data: Data, id: KeyPath<Data.Element, ID>, @ViewBuilder content: @escaping (Data.Element) -> Content) { self.init(data, { $0[keyPath: id] }, content) }
}
extension ForEach where Data == Range<Int>, ID == Int {
    public static func create(_ data: Range<Int>, @ViewBuilder content: @escaping (Int) -> Content) -> ForEach<Range<Int>, Int, Content> { .init(data, { $0 }, content) }
}
extension ForEach where Data == Range<Int>, ID == Int, Content: View {
    public init(_ data: Range<Int>, @ViewBuilder content: @escaping (Int) -> Content) { self.init(data, { $0 }, content) }
}
extension Binding: Sequence where Value: MutableCollection {
    public typealias Element = Binding<Value.Element>
    public typealias Iterator = IndexingIterator<Binding<Value>>
    public typealias SubSequence = Slice<Binding<Value>>
}
extension Binding: Collection where Value: MutableCollection {
    public typealias Index = Value.Index
    public typealias Indices = Value.Indices
    public var startIndex: Value.Index { wrappedValue.startIndex }
    public var endIndex: Value.Index { wrappedValue.endIndex }
    public var indices: Value.Indices { wrappedValue.indices }
    public func index(after i: Value.Index) -> Value.Index { wrappedValue.index(after: i) }
    public func formIndex(after i: inout Value.Index) { wrappedValue.formIndex(after: &i) }
    public subscript(position: Value.Index) -> Binding<Value.Element> {
        let l = location, now = l.get()[position]
        // rows that are being removed may still ask for their element
        return Binding<Value.Element>(get: { let v = l.get(); return position < v.endIndex ? v[position] : now }, set: { var v = l.get(); if position < v.endIndex { v[position] = $0; l.set(v) } })
    }
}
extension Binding: BidirectionalCollection where Value: BidirectionalCollection & MutableCollection {
    public func index(before i: Value.Index) -> Value.Index { wrappedValue.index(before: i) }
    public func formIndex(before i: inout Value.Index) { wrappedValue.formIndex(before: &i) }
}
extension Binding: RandomAccessCollection where Value: MutableCollection & RandomAccessCollection {}
extension Binding: Identifiable where Value: Identifiable { public var id: Value.ID { wrappedValue.id } }
extension MutableCollection {
    public mutating func move(fromOffsets source: IndexSet, toOffset destination: Int) {
        var all = Array(self)
        let picked = all.indices.filter { source.contains($0) }, moving = picked.map { all[$0] }
        for i in picked.reversed() { all.remove(at: i) }
        all.insert(contentsOf: moving, at: destination - picked.filter { $0 < destination }.count)
        var i = startIndex
        for e in all { self[i] = e; formIndex(after: &i) }
    }
}
extension RangeReplaceableCollection where Self: MutableCollection {
    public mutating func remove(atOffsets offsets: IndexSet) { self = Self(enumerated().filter { !offsets.contains($0.offset) }.map { $0.element }) }
}

// MARK: sections

struct SectionParts { var header: [Node], content: [Node], footer: [Node] }
final class SectionNode: Node {
    let s: SectionParts, all: StackNode
    init(_ s: SectionParts) { self.s = s; all = StackNode(s.header + s.content + s.footer, true, 0, 8) }
    override var parts: [Node] { s.header + s.content + s.footer }
    override var traits: [ObjectIdentifier: Any] { [ObjectIdentifier(SectionKey.self): s] }
    override func measured(_ p: Prop) -> Sz { all.size(p) }
    override func place(_ r: R, _ h: Host) { all.place(r, h) }
}
/// Sections only matter to lists, forms and pickers; everywhere else their views count one by one.
func flat(_ n: [Node]) -> [Node] { n.contains { $0 is SectionNode } ? n.flatMap { n -> [Node] in if let s = n as? SectionNode { return flat(s.parts) }; return [n] } : n }
public struct Section<Parent, Content, Footer> {
    var header: Parent, content: Content, footer: Footer, open: Binding<Bool>?
    public static func create(isExpanded: Binding<Bool>?, content: Content, header: Parent, footer: Footer) -> Section<Parent, Content, Footer> { Section(header: header, content: content, footer: footer, open: isExpanded) }
    init(header: Parent, content: Content, footer: Footer, open: Binding<Bool>? = nil) { self.header = header; self.content = content; self.footer = footer; self.open = open }
}
extension Section: View where Parent: View, Content: View, Footer: View {
    public typealias Body = Never
    public init(header: Parent, footer: Footer, @ViewBuilder content: () -> Content) { self.init(header: header, content: content(), footer: footer) }
    @_alwaysEmitIntoClient public init(@ViewBuilder content: () -> Content, @ViewBuilder header: () -> Parent, @ViewBuilder footer: () -> Footer) { self.init(header: header(), footer: footer(), content: content) }
    public func collapsible(_ collapsible: Bool) -> some View { self }
}
extension Section: Primitive where Parent: View, Content: View, Footer: View {
    func nodes(_ c: Ctx) -> [Node] {
        var h = c.child("h"), f = c.child("f")
        if h.env.font == nil { h.env.font = Font.headline }
        f.env.foreground = f.env.foreground.faded(0.5)
        if f.env.font == nil { f.env.font = Font.subheadline }
        return [SectionNode(SectionParts(header: build(header, h), content: open?.wrappedValue == false ? [] : build(content, c.child("c")), footer: build(footer, f)))]
    }
}
extension Section where Parent: View, Content: View, Footer == EmptyView {
    public init(header: Parent, @ViewBuilder content: () -> Content) { self.init(header: header, content: content(), footer: EmptyView()) }
    @_alwaysEmitIntoClient public init(@ViewBuilder content: () -> Content, @ViewBuilder header: () -> Parent) { self.init(header: header(), content: content) }
    public init(isExpanded: Binding<Bool>, @ViewBuilder content: () -> Content, @ViewBuilder header: () -> Parent) { self.init(header: header(), content: content(), footer: EmptyView(), open: isExpanded) }
}
extension Section where Parent == EmptyView, Content: View, Footer: View {
    public init(footer: Footer, @ViewBuilder content: () -> Content) { self.init(header: EmptyView(), content: content(), footer: footer) }
}
extension Section where Parent == EmptyView, Content: View, Footer == EmptyView {
    public init(@ViewBuilder content: () -> Content) { self.init(header: EmptyView(), content: content(), footer: EmptyView()) }
}
extension Section where Parent == Text, Content: View, Footer == EmptyView {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: () -> Content) { self.init(header: Text(titleKey), content: content(), footer: EmptyView()) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: () -> Content) { self.init(header: Text(title), content: content(), footer: EmptyView()) }
    public init(_ titleKey: LocalizedStringKey, isExpanded: Binding<Bool>, @ViewBuilder content: () -> Content) { self.init(header: Text(titleKey), content: content(), footer: EmptyView(), open: isExpanded) }
}

// MARK: scroll views

public struct ScrollView<Content: View>: View, Primitive {
    public var content: Content
    public var axes: Axis.Set
    public var showsIndicators: Bool
    public init(_ axes: Axis.Set = .vertical, showsIndicators: Bool = true, @ViewBuilder content: () -> Content) { self.content = content(); self.axes = axes; self.showsIndicators = showsIndicators }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let down = axes.contains(.vertical), e = c.env
        var inner = c.child("S")
        for k in [ObjectIdentifier(EK.margins.self), ObjectIdentifier(EK.anchor.self), ObjectIdentifier(ScrollWatchKey.self)] { inner.env.values[k] = nil }
        let w = e[ScrollWatchKey.self]
        return [ScrollNode(c.path, StackNode(flat(build(content, inner)), down || !axes.contains(.horizontal), 0.5, nil), down: down, side: axes.contains(.horizontal), bars: showsIndicators && e[EK.bars.self], insets: e[EK.margins.self], start: e[EK.anchor.self], watch: w.isEmpty ? nil : { r, s, o in for f in w { f(ScrollGeometry(r, s, o)) } })]
    }
}
struct ScrollWatchKey: EnvironmentKey { static var defaultValue: [(ScrollGeometry) -> Void] { [] } }
public struct ScrollGeometry: Equatable, Sendable {
    public var contentOffset: CGPoint, contentSize: CGSize, contentInsets: EdgeInsets, containerSize: CGSize
    public var visibleRect: CGRect, bounds: CGRect
    init(_ r: R, _ s: Sz, _ o: Sz) {
        contentOffset = CGPoint(o.w, o.h); contentSize = CGSize(s); contentInsets = EdgeInsets(); containerSize = CGSize(Sz(w: r.w, h: r.h))
        visibleRect = CGRect(R(x: o.w, y: o.h, w: r.w, h: r.h)); bounds = visibleRect
    }
    public static func == (a: ScrollGeometry, b: ScrollGeometry) -> Bool { a.contentOffset == b.contentOffset && a.contentSize == b.contentSize && a.containerSize == b.containerSize }
}
public struct ScrollViewProxy {
    weak var host: Host?
    public func scrollTo<ID: Hashable>(_ id: ID, anchor: UnitPoint? = nil) {
        guard let h = host else { return }
        let go = { [weak h] in h?.scroll(to: AnyHashable(id), anchor); return () }
        // the view may only appear with the change that is being made right now
        if h.rendering || h.dirty { onMain(go) } else { go() }
    }
}
@frozen public struct ScrollViewReader<Content: View>: View, Primitive {
    public var content: (ScrollViewProxy) -> Content
    public init(@ViewBuilder content: @escaping (ScrollViewProxy) -> Content) { self.content = content }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { build(content(ScrollViewProxy(host: c.host)), c.child("r")) }
}
public struct ScrollBounceBehavior: Sendable { var n = 0; public static var automatic: Self { .init() }; public static var always: Self { .init(n: 1) }; public static var basedOnSize: Self { .init(n: 2) } }
public struct ScrollIndicatorVisibility: Equatable, Sendable { var n = 0; public static var automatic: Self { .init() }; public static var visible: Self { .init(n: 1) }; public static var hidden: Self { .init(n: 2) }; public static var never: Self { .init(n: 3) } }
public struct ContentMarginPlacement: Sendable { var n = 0; public static var automatic: Self { .init() }; public static var scrollContent: Self { .init(n: 1) }; public static var scrollIndicators: Self { .init(n: 2) } }
public struct ScrollPosition: Equatable, Sendable {
    var id: AnyScrollID?, edge: Edge?
    struct AnyScrollID: @unchecked Sendable, Equatable { let v: AnyHashable }
    public init(idType: (some Hashable & Sendable).Type) {}
    public init(edge: Edge) { self.edge = edge }
    public init<T: Hashable & Sendable>(id: T, anchor: UnitPoint? = nil) { self.id = .init(v: AnyHashable(id)) }
    public mutating func scrollTo<T: Hashable & Sendable>(id: T, anchor: UnitPoint? = nil) { self.id = .init(v: AnyHashable(id)); edge = nil }
    public mutating func scrollTo(edge: Edge) { self.edge = edge; id = nil }
    public func viewID<T: Hashable & Sendable>(type: T.Type) -> T? { id?.v.base as? T }
}
public protocol ScrollTargetBehavior {}
public struct PagingScrollTargetBehavior: ScrollTargetBehavior { public init() {} }
public struct ViewAlignedScrollTargetBehavior: ScrollTargetBehavior {
    public struct LimitBehavior: Sendable { var n = 0; public static var automatic: Self { .init() }; public static var always: Self { .init(n: 1) }; public static var never: Self { .init(n: 2) }; public static var alwaysByFew: Self { .init(n: 3) }; public static var alwaysByOne: Self { .init(n: 4) } }
    public init(limitBehavior: LimitBehavior = .automatic) {}
}
extension ScrollTargetBehavior where Self == PagingScrollTargetBehavior { public static var paging: PagingScrollTargetBehavior { .init() } }
extension ScrollTargetBehavior where Self == ViewAlignedScrollTargetBehavior { public static var viewAligned: ViewAlignedScrollTargetBehavior { .init() } }
public struct ScrollEdgeEffectStyle: Hashable, Sendable { var n = 0; public static var automatic: Self { .init() }; public static var hard: Self { .init(n: 1) }; public static var soft: Self { .init(n: 2) } }
extension View {
    public func scrollBounceBehavior(_ behavior: ScrollBounceBehavior, axes: Axis.Set = [.vertical]) -> some View { modifier(LocalModifier()) }
    public func scrollIndicators(_ visibility: ScrollIndicatorVisibility, axes: Axis.Set = [.vertical, .horizontal]) -> some View { modifier(LocalModifier(change: { $0[EK.bars.self] = visibility.n < 2 })) }
    public func scrollIndicatorsFlash(onAppear: Bool) -> some View { modifier(LocalModifier()) }
    public func scrollIndicatorsFlash<T: Equatable>(trigger value: T) -> some View { modifier(LocalModifier()) }
    public func scrollContentBackground(_ visibility: Visibility) -> some View { modifier(LocalModifier(change: { $0[EK.scrollFill.self] = visibility != .hidden })) }
    public func scrollTargetLayout(isEnabled: Bool = true) -> some View { modifier(LocalModifier()) }
    public func scrollTargetBehavior<B: ScrollTargetBehavior>(_ behavior: B) -> some View { modifier(LocalModifier()) }
    public func scrollClipDisabled(_ disabled: Bool = true) -> some View { modifier(LocalModifier()) }
    public func defaultScrollAnchor(_ anchor: UnitPoint?) -> some View { modifier(LocalModifier(change: { $0[EK.anchor.self] = anchor })) }
    public func scrollEdgeEffectStyle(_ style: ScrollEdgeEffectStyle?, for edges: Edge.Set) -> some View { modifier(LocalModifier()) }
    public func contentMargins(_ edges: Edge.Set = .all, _ insets: EdgeInsets, for placement: ContentMarginPlacement = .automatic) -> some View {
        modifier(LocalModifier(change: { e in
            if placement.n == 2 { return }
            var m = e[EK.margins.self]
            if edges.contains(.top) { m.top = insets.top }; if edges.contains(.bottom) { m.bottom = insets.bottom }
            if edges.contains(.leading) { m.leading = insets.leading }; if edges.contains(.trailing) { m.trailing = insets.trailing }
            e[EK.margins.self] = m
        }))
    }
    public func contentMargins(_ edges: Edge.Set = .all, _ length: CGFloat?, for placement: ContentMarginPlacement = .automatic) -> some View { contentMargins(edges, EdgeInsets(_all: length ?? 16), for: placement) }
    public func contentMargins(_ length: CGFloat, for placement: ContentMarginPlacement = .automatic) -> some View { contentMargins(.all, length, for: placement) }
    public func onScrollGeometryChange<T: Equatable>(for type: T.Type, of transform: @escaping (ScrollGeometry) -> T, action: @escaping (T, T) -> Void) -> some View {
        modifier(ContextModifier { c in
            let h = c.host, key = c.path + "/scrollgeo"
            c.env[ScrollWatchKey.self].append { [unowned h] g in h.changed(key, transform(g), true, action) }
        })
    }
    public func scrollPosition(_ position: Binding<ScrollPosition>, anchor: UnitPoint? = nil) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            let h = c.host
            c.host.changed(c.path + "/pos", position.wrappedValue, false) { [unowned h] _, p in if let i = p.id { ScrollViewProxy(host: h).scrollTo(i.v, anchor: anchor) } }
            return n
        }))
    }
    public func scrollPosition<ID: Hashable>(id: Binding<ID?>, anchor: UnitPoint? = nil) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            let h = c.host
            c.host.changed(c.path + "/pos", id.wrappedValue, true) { [unowned h] _, p in if let i = p { ScrollViewProxy(host: h).scrollTo(i, anchor: anchor) } }
            return n
        }))
    }
}
/// Like LocalModifier, for changes that need the place in the tree.
struct ContextModifier: ViewModifier, PrimitiveModifier {
    typealias Body = Never
    let f: (inout Ctx) -> Void
    init(_ f: @escaping (inout Ctx) -> Void) { self.f = f }
    func context(_ c: inout Ctx) { f(&c) }
}

// MARK: lists

struct Selector { var has: (AnyHashable) -> Bool, pick: (AnyHashable, Bool) -> Void }
public protocol ListStyle { var _look: Int { get } }
extension ListStyle { public var _look: Int { 0 } }
public struct DefaultListStyle: ListStyle { public init() {} }
public struct PlainListStyle: ListStyle { public init() {}; public var _look: Int { 1 } }
public struct InsetListStyle: ListStyle { public init() {}; public init(alternatesRowBackgrounds: Bool) {}; public var _look: Int { 2 } }
public struct BorderedListStyle: ListStyle { public init() {}; public init(alternatesRowBackgrounds: Bool) {}; public var _look: Int { 3 } }
public struct SidebarListStyle: ListStyle { public init() {}; public var _look: Int { 4 } }
public struct GroupedListStyle: ListStyle { public init() {} }
extension ListStyle where Self == DefaultListStyle { public static var automatic: DefaultListStyle { .init() } }
extension ListStyle where Self == PlainListStyle { public static var plain: PlainListStyle { .init() } }
extension ListStyle where Self == InsetListStyle { public static var inset: InsetListStyle { .init() }; public static func inset(alternatesRowBackgrounds: Bool) -> InsetListStyle { .init() } }
extension ListStyle where Self == BorderedListStyle { public static var bordered: BorderedListStyle { .init() }; public static func bordered(alternatesRowBackgrounds: Bool) -> BorderedListStyle { .init() } }
extension ListStyle where Self == SidebarListStyle { public static var sidebar: SidebarListStyle { .init() } }
struct ListLookKey: EnvironmentKey { static var defaultValue: Int { 0 } }
extension View { public func listStyle<S: ListStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[ListLookKey.self] = style._look })) } }
public struct AlternatingRowBackgroundBehavior: Sendable { var n = 0; public static let automatic = Self(), enabled = Self(n: 1), disabled = Self(n: 2) }
extension View { public func alternatingRowBackgrounds(_ behavior: AlternatingRowBackgroundBehavior = .enabled) -> some View { modifier(LocalModifier()) } }

public struct List<SelectionValue: Hashable, Content: View>: View, Primitive {
    var content: Content, selector: Selector?
    init(_ c: Content, _ s: Selector? = nil) { content = c; selector = s }
    static func many(_ b: Binding<Set<SelectionValue>>?) -> Selector? {
        b.map { b in Selector(has: { ($0.base as? SelectionValue).map { b.wrappedValue.contains($0) } ?? false }, pick: { v, add in
            guard let v = v.base as? SelectionValue else { return }
            if add { if b.wrappedValue.contains(v) { b.wrappedValue.remove(v) } else { b.wrappedValue.insert(v) } } else { b.wrappedValue = [v] }
        }) }
    }
    static func one(_ b: Binding<SelectionValue?>?) -> Selector? { b.map { b in Selector(has: { $0.base as? SelectionValue == b.wrappedValue && b.wrappedValue != nil }, pick: { v, _ in if let v = v.base as? SelectionValue { b.wrappedValue = v } }) } }
    public init(selection: Binding<Set<SelectionValue>>?, @ViewBuilder content: () -> Content) { self.init(content(), List.many(selection)) }
    public init(selection: Binding<SelectionValue?>?, @ViewBuilder content: () -> Content) { self.init(content(), List.one(selection)) }
    @_disfavoredOverload public init(selection: Binding<SelectionValue>, @ViewBuilder content: () -> Content) { self.init(content(), List.one(Binding<SelectionValue?>(selection))) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let look = c.env[ListLookKey.self], side = look == 4 || c.env[SidebarKey.self], s = selector, h = c.host
        var inner = c.child("L")
        inner.env[ListLookKey.self] = 0
        var rows: [Node] = [], order: [AnyHashable] = []
        var at = 0
        func add(_ n: Node) {
            at += 1
            let tag = n.trait(AnyTagKey.self) ?? n.trait(ElementKey.self), id = c.path + "/row\(at)"
            let on = tag.map { s?.has($0) ?? false } ?? false
            if let t = tag { order.append(t) }
            let can = s != nil && tag != nil && n.trait(IsSelectionEnabledTraitKey.self)
            rows.append(ListRow(n, id, on, side, c.env.accent.rgba, line: look != 4 && !side && n.trait(SeparatorKey.self), pick: can ? { add in s?.pick(tag!, add) } : nil))
        }
        func walk(_ l: [Node]) {
            for n in l {
                if let p = n.trait(SectionKey.self) {
                    for q in p.header { rows.append(PadNode(q, rows.isEmpty ? 2 : 12, side ? 10 : 8, 3, 8)) }
                    walk(p.content)
                    for q in p.footer { rows.append(PadNode(q, 3, 8, 3, 8)) }
                } else { add(n) }
            }
        }
        walk(build(content, inner))
        if let s = s {
            h.keys.append { k in
                let d = k.key == .upArrow ? -1 : k.key == .downArrow ? 1 : 0
                guard d != 0, !order.isEmpty, k.modifiers.isEmpty else { return false }
                let now = order.firstIndex { s.has($0) }
                s.pick(order[min(max((now ?? (d > 0 ? -1 : order.count)) + d, 0), order.count - 1)], false)
                return true
            }
        }
        let body = PadNode(StackNode(rows, true, 0, 0), look == 1 ? 0 : 5, look == 1 ? 0 : side ? 10 : 8, look == 1 ? 0 : 5, look == 1 ? 0 : side ? 10 : 8)
        let sc = ScrollNode(c.path, WideNode(body, true, false, .topLeading), bars: c.env[EK.bars.self], insets: c.env[EK.margins.self])
        let filled = c.env[EK.scrollFill.self] && !side
        return [TallNode(filled ? DecorNode(sc, [FillNode(.color(RGBA(r: 1, g: 1, b: 1)))], .center, true) : sc)]
    }
}
struct SidebarKey: EnvironmentKey { static var defaultValue: Bool { false } }
/// Lists and editors take the whole room.
final class TallNode: Wrapper {
    override func inStack(vertical: Bool) {}
    override func measured(_ p: Prop) -> Sz { Sz(w: p.w ?? max(child.size(p).w, 100), h: p.h ?? min(child.size(p).h, 300)) }
}
final class ListRow: Wrapper {
    let id: String, on: Bool, side: Bool, accent: RGBA, line: Bool, pick: ((Bool) -> Void)?, insets: EdgeInsets, back: AnyView?
    init(_ n: Node, _ id: String, _ on: Bool, _ side: Bool, _ accent: RGBA, line: Bool, pick: ((Bool) -> Void)?) {
        self.id = id; self.on = on; self.side = side; self.accent = accent; self.line = line; self.pick = pick; back = n.trait(ListRowBackgroundTraitKey.self)
        insets = n.trait(ListRowInsetsTraitKey.self) ?? EdgeInsets(top: 4, leading: 8, bottom: 4, trailing: 8)
        super.init(n)
        n.inStack(vertical: true)
    }
    override func inStack(vertical: Bool) {}
    var sides: Double { insets.leading.native + insets.trailing.native }
    var ends: Double { insets.top.native + insets.bottom.native }
    override func measured(_ p: Prop) -> Sz { let s = child.size(Prop(w: p.w.map { max($0 - sides, 0) }, h: nil)); return Sz(w: p.w ?? s.w + sides, h: max(s.h + ends, 24)) }
    override func place(_ r: R, _ h: Host) {
        if let s = h.scrollStack.last, let v = h.scrolls[s]?.r, r.y > v.y + v.h || r.y + r.h < v.y { return } // not in sight
        if let p = pick {
            h.clicks[id] = { _ in let m = EventModifiers(flags: Int(NSEvent.wmModifiers)); p(m.contains(.command) || m.contains(.control)) }
            h.hit(r, id, 1)
        }
        if on { wm_fill(h.view, r.list, 5, accent.list, 0) }
        let w = r.w - sides, s = child.size(Prop(w: w, h: r.h - ends)), old = h.onAccent
        h.onAccent = on || old
        child.place(R(x: r.x + insets.leading.native, y: r.y + insets.top.native + max(r.h - ends - s.h, 0) / 2, w: s.w, h: s.h), h)
        h.onAccent = old
        if line, !on { wm_fill(h.view, [r.x + insets.leading.native, r.y + r.h - 1, max(w, 0), 1], 0, [0, 0, 0, 0.06], 0) }
    }
}
extension List where SelectionValue == Never {
    public init(@ViewBuilder content: () -> Content) { self.init(content()) }
    public init<Data: RandomAccessCollection, RowContent: View>(_ data: Data, @ViewBuilder rowContent: @escaping (Data.Element) -> RowContent) where Content == ForEach<Data, Data.Element.ID, RowContent>, Data.Element: Identifiable { self.init(ForEach(data, content: rowContent)) }
    public init<Data: RandomAccessCollection, ID: Hashable, RowContent: View>(_ data: Data, id: KeyPath<Data.Element, ID>, @ViewBuilder rowContent: @escaping (Data.Element) -> RowContent) where Content == ForEach<Data, ID, RowContent> { self.init(ForEach(data, id: id, content: rowContent)) }
}
extension List {
    public init<Data: RandomAccessCollection, RowContent: View>(_ data: Data, selection: Binding<Set<SelectionValue>>?, @ViewBuilder rowContent: @escaping (Data.Element) -> RowContent) where Content == ForEach<Data, Data.Element.ID, RowContent>, Data.Element: Identifiable { self.init(ForEach(data, content: rowContent), List.many(selection)) }
    public init<Data: RandomAccessCollection, RowContent: View>(_ data: Data, selection: Binding<SelectionValue?>?, @ViewBuilder rowContent: @escaping (Data.Element) -> RowContent) where Content == ForEach<Data, Data.Element.ID, RowContent>, Data.Element: Identifiable { self.init(ForEach(data, content: rowContent), List.one(selection)) }
    public init<Data: RandomAccessCollection, ID: Hashable, RowContent: View>(_ data: Data, id: KeyPath<Data.Element, ID>, selection: Binding<Set<SelectionValue>>?, @ViewBuilder rowContent: @escaping (Data.Element) -> RowContent) where Content == ForEach<Data, ID, RowContent> { self.init(ForEach(data, id: id, content: rowContent), List.many(selection)) }
    public init<Data: RandomAccessCollection, ID: Hashable, RowContent: View>(_ data: Data, id: KeyPath<Data.Element, ID>, selection: Binding<SelectionValue?>?, @ViewBuilder rowContent: @escaping (Data.Element) -> RowContent) where Content == ForEach<Data, ID, RowContent> { self.init(ForEach(data, id: id, content: rowContent), List.one(selection)) }
}

// MARK: forms

/// A control and its label; forms put the labels in a column of their own.
final class PairNode: Node {
    enum Mode { case inline, columns(Double), spread }
    let label: Node?, value: Node
    var mode = Mode.inline
    init(_ l: [Node], _ v: Node) { label = l.isEmpty ? nil : row(l); value = v; super.init(); label?.inStack(vertical: false); v.inStack(vertical: false) }
    override var parts: [Node] { (label.map { [$0] } ?? []) + [value] }
    override var traits: [ObjectIdentifier: Any] { value.traits.merging([ObjectIdentifier(PairKey.self): self]) { $1 } }
    let gap = 8.0
    func sizes(_ p: Prop) -> (Sz, Sz) {
        guard let l = label else { return (Sz(), value.size(p)) }
        if case .columns(let w) = mode { return (l.size(Prop(w: w, h: p.h)), value.size(Prop(w: p.w.map { max($0 - w - gap, 0) }, h: p.h))) }
        // the control first gets what the label leaves
        let want = l.size(Prop()).w, v = value.size(Prop(w: p.w.map { max($0 - min(want, $0 * 0.7) - gap, 0) }, h: p.h))
        return (l.size(Prop(w: p.w.map { max($0 - v.w - gap, 0) }, h: p.h)), v)
    }
    override func measured(_ p: Prop) -> Sz {
        let (l, v) = sizes(p)
        if case .columns(let w) = mode { return Sz(w: w + gap + v.w, h: max(l.h, v.h)) }
        let n = label == nil ? v.w : l.w + gap + v.w
        if case .spread = mode { return Sz(w: p.w ?? n, h: max(l.h, v.h)) }
        return Sz(w: n, h: max(l.h, v.h))
    }
    override func place(_ r: R, _ h: Host) {
        let (l, v) = sizes(Prop(w: r.w, h: r.h))
        var x = r.x, vx = label == nil ? r.x : r.x + l.w + gap
        switch mode {
        case .columns(let w): x = r.x + w - l.w; vx = r.x + w + gap
        case .spread: vx = r.x + r.w - v.w
        default: break
        }
        label?.place(R(x: x, y: r.y + (r.h - l.h) / 2, w: l.w, h: l.h), h)
        value.place(R(x: vx, y: r.y + (r.h - v.h) / 2, w: v.w, h: v.h), h)
    }
}
struct PairKey: _ViewTraitKey { static var defaultValue: PairNode? { nil } }

public struct FormStyleConfiguration {
    public struct Content: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("form")) } }
    public let content: Content
}
public protocol FormStyle {
    associatedtype Body: View
    @ViewBuilder func makeBody(configuration: Configuration) -> Body
    typealias Configuration = FormStyleConfiguration
}
public struct AutomaticFormStyle: FormStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { columnForm(build(configuration.content, $0)) } } }
public struct ColumnsFormStyle: FormStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { columnForm(build(configuration.content, $0)) } } }
public struct GroupedFormStyle: FormStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { c in var i = c; i.env[SpreadKey.self] = true; return groupedForm(build(configuration.content, i), c) } } }
extension FormStyle where Self == AutomaticFormStyle { public static var automatic: AutomaticFormStyle { .init() } }
extension FormStyle where Self == ColumnsFormStyle { public static var columns: ColumnsFormStyle { .init() } }
extension FormStyle where Self == GroupedFormStyle { public static var grouped: GroupedFormStyle { .init() } }
struct FormStyleKey: EnvironmentKey { static var defaultValue: (any FormStyle)? { nil } }
/// In grouped forms switches replace check boxes and controls sit on the right.
struct SpreadKey: EnvironmentKey { static var defaultValue: Bool { false } }
struct FormKey: EnvironmentKey { static var defaultValue: Bool { false } }
func columnForm(_ n: [Node]) -> [Node] {
    let rows = flat(n), pairs = rows.compactMap { $0.trait(PairKey.self) }
    let w = pairs.reduce(0.0) { max($0, $1.label?.natural.w ?? 0) }
    for p in pairs { p.mode = .columns(w) }
    return [StackNode(rows.map { w > 0 && $0.trait(PairKey.self) == nil && !($0 is DividerNode) ? PadNode($0, 0, w + 8, 0, 0) : $0 }, true, 0, 8)]
}
func groupedForm(_ n: [Node], _ c: Ctx) -> [Node] {
    var out: [Node] = [], open: [Node] = []
    func box(_ rows: [Node]) -> Node {
        var all: [Node] = []
        for (i, r) in rows.enumerated() {
            r.trait(PairKey.self)?.mode = .spread
            if i > 0 { all.append(PadNode(DividerNode(), 0, 10, 0, 10)) }
            all.append(WideNode(PadNode(FlexNode(r, (nil, nil, nil), (20, nil, nil), .leading), 7, 10, 7, 10), true, false, .leading))
        }
        let r = RoundedRectangle(cornerRadius: 10)
        return DecorNode(StackNode(all, true, 0, 0), [shapeNode(r, .color(RGBA(a: 0.035))), shapeNode(r, .color(RGBA(a: 0.07)), line: StrokeStyle(lineWidth: 1))], .center, true)
    }
    func close() { if !open.isEmpty { out.append(box(open)); open = [] } }
    for x in n {
        guard let s = x.trait(SectionKey.self) else { open.append(x); continue }
        close()
        out += s.header.map { PadNode($0, 8, 10, 0, 10) }
        if !s.content.isEmpty { out.append(box(s.content)) }
        out += s.footer.map { PadNode($0, 0, 10, 4, 10) }
    }
    close()
    let body = PadNode(WideNode(StackNode(out, true, 0, 10), true, false, .topLeading), 20, 20, 20, 20)
    return [ScrollNode(c.path + "/form", body, insets: c.env[EK.margins.self])]
}
public struct Form<Content: View>: View, Primitive {
    var content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        var i = c.child("F")
        i.env[FormStyleKey.self] = nil
        i.env[FormKey.self] = true
        func go<S: FormStyle>(_ s: S) -> [Node] { build(s.makeBody(configuration: FormStyleConfiguration(content: .init(s: Slot(content)))), i) }
        if let s = c.env[FormStyleKey.self] { return go(s) }
        return go(ColumnsFormStyle())
    }
}
extension Form where Content == FormStyleConfiguration.Content { public init(_ configuration: FormStyleConfiguration) { content = configuration.content } }
extension View { public func formStyle<S: FormStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[FormStyleKey.self] = style })) } }

public struct LabeledContentStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public struct Content: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("content")) } }
    public let label: Label, content: Content
}
public protocol LabeledContentStyle { associatedtype Body: View; @ViewBuilder func makeBody(configuration: Configuration) -> Body; typealias Configuration = LabeledContentStyleConfiguration }
public struct AutomaticLabeledContentStyle: LabeledContentStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { c in pair(build(configuration.label, c), build(configuration.content, c), c) } } }
extension LabeledContentStyle where Self == AutomaticLabeledContentStyle { public static var automatic: AutomaticLabeledContentStyle { .init() } }
struct LabeledStyleKey: EnvironmentKey { static var defaultValue: (any LabeledContentStyle)? { nil } }
extension View { public func labeledContentStyle<S: LabeledContentStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[LabeledStyleKey.self] = style })) } }
func pair(_ l: [Node], _ v: [Node], _ c: Ctx) -> [Node] { c.env.labelsHidden ? v : [PairNode(l, row(v))] }
public struct LabeledContent<Label, Content> { var label: Label, content: Content }
extension LabeledContent: View where Label: View, Content: View {
    public typealias Body = Never
    public init(@ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label) { self.label = label(); self.content = content() }
}
extension LabeledContent: Primitive where Label: View, Content: View {
    func nodes(_ c: Ctx) -> [Node] {
        var i = c
        i.env[LabeledStyleKey.self] = nil
        func go<S: LabeledContentStyle>(_ s: S) -> [Node] { build(s.makeBody(configuration: .init(label: .init(s: Slot(label)), content: .init(s: Slot(content)))), i) }
        if let s = c.env[LabeledStyleKey.self] { return go(s) }
        return go(AutomaticLabeledContentStyle())
    }
}
extension LabeledContent where Label == Text, Content: View {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: () -> Content) { label = Text(titleKey); self.content = content() }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: () -> Content) { label = Text(title); self.content = content() }
}
extension LabeledContent where Label == Text, Content == Text {
    public init<S: StringProtocol>(_ titleKey: LocalizedStringKey, value: S) { label = Text(titleKey); content = Text(value) }
    @_disfavoredOverload public init<S1: StringProtocol, S2: StringProtocol>(_ title: S1, value: S2) { label = Text(title); content = Text(value) }
    public init<F: FormatStyle>(_ titleKey: LocalizedStringKey, value: F.FormatInput, format: F) where F.FormatInput: Equatable, F.FormatOutput == String { label = Text(titleKey); content = Text(value, format: format) }
}

/// Surroundings for the body of a style: the same control inside it looks the default way.
func plain<K: EnvironmentKey, T>(_ k: K.Type, _ c: Ctx) -> Ctx where K.Value == T? { var i = c; i.env[k] = nil; return i }
/// Content handed to a style: controls inside it keep that style.
func styled<K: EnvironmentKey>(_ k: K.Type, _ c: Ctx, _ f: @escaping (Ctx) -> [Node]) -> Slot { let v = c.env[k]; return Slot { var i = $0; i.env[k] = v; return f(i) } }
public struct GroupBoxStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public struct Content: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("content")) } }
    public let label: Label, content: Content
}
public protocol GroupBoxStyle { associatedtype Body: View; @ViewBuilder func makeBody(configuration: Configuration) -> Body; typealias Configuration = GroupBoxStyleConfiguration }
public struct DefaultGroupBoxStyle: GroupBoxStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            configuration.label.font(.headline)
            configuration.content.padding(8).background(RoundedRectangle(cornerRadius: 6).fill(Color(RGBA(a: 0.04))))
        }
    }
}
extension GroupBoxStyle where Self == DefaultGroupBoxStyle { public static var automatic: DefaultGroupBoxStyle { .init() } }
struct GroupBoxKey: EnvironmentKey { static var defaultValue: (any GroupBoxStyle)? { nil } }
extension View { public func groupBoxStyle<S: GroupBoxStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[GroupBoxKey.self] = style })) } }
public struct GroupBox<Label: View, Content: View>: View, Primitive {
    var label: Label, content: Content
    public init(@ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label) { self.label = label(); self.content = content() }
    public init(label: Label, @ViewBuilder content: () -> Content) { self.label = label; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let body = content
        func go<S: GroupBoxStyle>(_ s: S) -> [Node] { build(s.makeBody(configuration: .init(label: .init(s: Slot(label)), content: .init(s: styled(GroupBoxKey.self, c) { build(body, $0) }))), plain(GroupBoxKey.self, c)) }
        if let s = c.env[GroupBoxKey.self] { return go(s) }
        return go(DefaultGroupBoxStyle())
    }
}
extension GroupBox where Label == EmptyView { public init(@ViewBuilder content: () -> Content) { label = EmptyView(); self.content = content() } }
extension GroupBox where Label == Text {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: () -> Content) { label = Text(titleKey); self.content = content() }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: () -> Content) { label = Text(title); self.content = content() }
}

public struct DisclosureGroupStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public struct Content: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("content")) } }
    public let label: Label, content: Content
    @Binding public var isExpanded: Bool
}
public protocol DisclosureGroupStyle { associatedtype Body: View; @ViewBuilder func makeBody(configuration: Configuration) -> Body; typealias Configuration = DisclosureGroupStyleConfiguration }
public struct AutomaticDisclosureGroupStyle: DisclosureGroupStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        let open = configuration.$isExpanded
        return VStack(alignment: .leading, spacing: 6) {
            Button(action: { open.wrappedValue.toggle() }) { HStack(spacing: 5) { Image(systemName: open.wrappedValue ? "chevron.down" : "chevron.right").font(.system(size: 9, weight: .bold)); configuration.label } }.buttonStyle(PlainButtonStyle())
            if open.wrappedValue { configuration.content.padding(.leading, 14) }
        }
    }
}
extension DisclosureGroupStyle where Self == AutomaticDisclosureGroupStyle { public static var automatic: AutomaticDisclosureGroupStyle { .init() } }
struct DisclosureKey: EnvironmentKey { static var defaultValue: (any DisclosureGroupStyle)? { nil } }
extension View { public func disclosureGroupStyle<S: DisclosureGroupStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[DisclosureKey.self] = style })) } }
public struct DisclosureGroup<Label: View, Content: View>: View, Primitive {
    var label: Label, content: () -> Content, open: Binding<Bool>?
    public init(@ViewBuilder content: @escaping () -> Content, @ViewBuilder label: () -> Label) { self.label = label(); self.content = content }
    public init(isExpanded: Binding<Bool>, @ViewBuilder content: @escaping () -> Content, @ViewBuilder label: () -> Label) { self.label = label(); self.content = content; open = isExpanded }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let own = c.host.state(c.path + "/open") { Stored(false, c.host) }, f = content
        func go<S: DisclosureGroupStyle>(_ s: S) -> [Node] { build(s.makeBody(configuration: .init(label: .init(s: Slot(label)), content: .init(s: styled(DisclosureKey.self, c) { build(f(), $0) }), isExpanded: open ?? Binding(location: own, value: own.get()))), plain(DisclosureKey.self, c)) }
        if let s = c.env[DisclosureKey.self] { return go(s) }
        return go(AutomaticDisclosureGroupStyle())
    }
}
extension DisclosureGroup where Label == Text {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: @escaping () -> Content) { label = Text(titleKey); self.content = content }
    public init(_ titleKey: LocalizedStringKey, isExpanded: Binding<Bool>, @ViewBuilder content: @escaping () -> Content) { label = Text(titleKey); self.content = content; open = isExpanded }
    @_disfavoredOverload public init<S: StringProtocol>(_ label: S, @ViewBuilder content: @escaping () -> Content) { self.label = Text(label); self.content = content }
    @_disfavoredOverload public init<S: StringProtocol>(_ label: S, isExpanded: Binding<Bool>, @ViewBuilder content: @escaping () -> Content) { self.label = Text(label); self.content = content; open = isExpanded }
}

// MARK: grids

public struct GridItem: Sendable {
    public enum Size: Sendable { case fixed(CGFloat), flexible(minimum: CGFloat = 10, maximum: CGFloat = .infinity), adaptive(minimum: CGFloat, maximum: CGFloat = .infinity) }
    public var size: Size, spacing: CGFloat?, alignment: Alignment?
    public init(_ size: Size = .flexible(), spacing: CGFloat? = nil, alignment: Alignment? = nil) { self.size = size; self.spacing = spacing; self.alignment = alignment }
}
extension CGFloat { @usableFromInline static var infinity: CGFloat { CGFloat(Double.infinity) } }
final class CellsNode: Node {
    let kids: [Node], items: [GridItem], down: Bool, gap: Double, align: Double
    init(_ k: [Node], _ i: [GridItem], _ d: Bool, _ g: Double, _ a: Double) { kids = k; items = i; down = d; gap = g; align = a }
    override var parts: [Node] { kids }
    /// Start and width of every column for the room `w`.
    func tracks(_ w: Double) -> [(Double, Double, Alignment)] {
        var lens: [(Double, Alignment, Double)] = []
        let gaps = items.dropLast().reduce(0.0) { $0 + ($1.spacing?.native ?? 8) }
        var left = w - gaps, flexible = 0
        for i in items { if case .fixed(let f) = i.size { left -= f.native } else { flexible += 1 } }
        for i in items {
            let a = i.alignment ?? .center, g = i.spacing?.native ?? 8
            switch i.size {
            case .fixed(let f): lens.append((f.native, a, g))
            case .flexible(let lo, let hi): let s = max(min(left / Double(flexible), hi.native), lo.native); left -= s; flexible -= 1; lens.append((s, a, g))
            case .adaptive(let lo, let hi):
                let room = left / Double(flexible), n = max(((room + g) / (max(lo.native, 1) + g)).rounded(.down), 1), s = max(min((room - g * (n - 1)) / n, hi.native), min(lo.native, room))
                left -= room; flexible -= 1
                for _ in 0..<Int(n) { lens.append((s, a, g)) }
            }
        }
        let total = lens.reduce(0) { $0 + $1.0 } + lens.dropLast().reduce(0) { $0 + $1.2 }
        var x = max(w - total, 0) * align
        return lens.map { l in let s = x; x += l.0 + l.2; return (s, l.0, l.1) }
    }
    func rows(_ w: Double) -> ([(Double, Double, Alignment)], [Double]) {
        let t = tracks(w)
        var hs: [Double] = []
        for i in stride(from: 0, to: kids.count, by: max(t.count, 1)) {
            hs.append(kids[i..<min(i + t.count, kids.count)].enumerated().map { let s = $1.size(down ? Prop(w: t[$0].1, h: nil) : Prop(w: nil, h: t[$0].1)); return down ? s.h : s.w }.max() ?? 0)
        }
        return (t, hs)
    }
    override func measured(_ p: Prop) -> Sz {
        let side = down ? p.w : p.h
        let w = side.flatMap { $0.isFinite ? $0 : nil } ?? items.reduce(0.0) { s, i in switch i.size { case .fixed(let f): return s + f.native + 8; case .flexible(let lo, _), .adaptive(let lo, _): return s + max(lo.native, 60) + 8 } }
        let (_, hs) = rows(w), long = hs.reduce(0, +) + gap * Double(max(hs.count - 1, 0))
        return down ? Sz(w: w, h: long) : Sz(w: long, h: w)
    }
    override func place(_ r: R, _ h: Host) {
        let (t, hs) = rows(down ? r.w : r.h)
        var at = 0.0, i = 0
        for hh in hs {
            for (x, w, a) in t where i < kids.count {
                let cell = down ? R(x: r.x + x, y: r.y + at, w: w, h: hh) : R(x: r.x + at, y: r.y + x, w: hh, h: w)
                let k = kids[i]
                k.place(aligned(k.size(Prop(w: cell.w, h: cell.h)), cell, a), h)
                i += 1
            }
            at += hh + gap
        }
    }
}
public struct LazyVGrid<Content: View>: View, Primitive {
    var columns: [GridItem], alignment: HorizontalAlignment, spacing: CGFloat?, content: Content
    public init(columns: [GridItem], alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, pinnedViews: PinnedScrollableViews = .init(), @ViewBuilder content: () -> Content) { self.columns = columns; self.alignment = alignment; self.spacing = spacing; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [CellsNode(flat(build(content, c.child("G"))), columns, true, spacing?.native ?? 8, alignment == .leading ? 0 : alignment == .trailing ? 1 : 0.5)] }
}
public struct LazyHGrid<Content: View>: View, Primitive {
    var rows: [GridItem], alignment: VerticalAlignment, spacing: CGFloat?, content: Content
    public init(rows: [GridItem], alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, pinnedViews: PinnedScrollableViews = .init(), @ViewBuilder content: () -> Content) { self.rows = rows; self.alignment = alignment; self.spacing = spacing; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [CellsNode(flat(build(content, c.child("G"))), rows, false, spacing?.native ?? 8, alignment == .top ? 0 : alignment == .bottom ? 1 : 0.5)] }
}

@frozen public struct GridLayout: Layout, _VariadicView_UnaryViewRoot, OwnRoot {
    public var alignment: Alignment, horizontalSpacing: CGFloat?, verticalSpacing: CGFloat?
    @inlinable public init(alignment: Alignment = .center, horizontalSpacing: CGFloat? = nil, verticalSpacing: CGFloat? = nil) { self.alignment = alignment; self.horizontalSpacing = horizontalSpacing; self.verticalSpacing = verticalSpacing }
    public typealias Body = Never
    public typealias Cache = ()
    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { CGSize(GridNode(subviews.map { $0.node }, self).size(proposal.prop)) }
    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.r.y
        for s in subviews { let z = s.sizeThatFits(proposal); s.place(at: CGPoint(bounds.r.x, y), proposal: proposal); y += z.height.native + 8 }
    }
    func nodes(_ kids: [Node], _ c: Ctx) -> [Node] { [GridNode(kids, self)] }
}
@frozen public struct Grid<Content: View>: View, Primitive {
    @usableFromInline var _tree: _VariadicView.Tree<GridLayout, Content>
    @inlinable public init(alignment: Alignment = .center, horizontalSpacing: CGFloat? = nil, verticalSpacing: CGFloat? = nil, @ViewBuilder content: () -> Content) {
        _tree = .init(root: GridLayout(alignment: alignment, horizontalSpacing: horizontalSpacing, verticalSpacing: verticalSpacing), content: content())
    }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [GridNode(flat(build(_tree.content, c.child("G"))), _tree.root)] }
}
@frozen public struct GridRow<Content: View>: View, Primitive {
    @usableFromInline var alignment: VerticalAlignment?
    @usableFromInline var content: Content
    @inlinable public init(alignment: VerticalAlignment? = nil, @ViewBuilder content: () -> Content) { self.alignment = alignment; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [RowNode(build(content, c.child("r")), alignment)] }
}
final class RowNode: Node {
    let cells: [Node], align: VerticalAlignment?, alone: StackNode
    init(_ c: [Node], _ a: VerticalAlignment?) { cells = c; align = a; alone = StackNode(c, false, 0.5, nil) }
    override var parts: [Node] { cells }
    override var traits: [ObjectIdentifier: Any] { [ObjectIdentifier(RowKey.self): self] }
    override func measured(_ p: Prop) -> Sz { alone.size(p) }
    override func place(_ r: R, _ h: Host) { alone.place(r, h) }
}
struct RowKey: _ViewTraitKey { static var defaultValue: RowNode? { nil } }
struct SpanKey: _ViewTraitKey { static var defaultValue: Int { 1 } }
struct CellAnchorKey: _ViewTraitKey { static var defaultValue: UnitPoint? { nil } }
struct CellColumnKey: _ViewTraitKey { static var defaultValue: HorizontalAlignment? { nil } }
struct CellFreeKey: _ViewTraitKey { static var defaultValue: Axis.Set { [] } }
final class GridNode: Node {
    let rows: [Node], look: GridLayout, hgap: Double, vgap: Double
    init(_ r: [Node], _ l: GridLayout) { rows = r; look = l; hgap = l.horizontalSpacing?.native ?? 8; vgap = l.verticalSpacing?.native ?? 8; super.init(); for r in rows { r.inStack(vertical: true) } }
    override var parts: [Node] { rows }
    private var memo: (Prop, [Double], [Double])?
    func tracks(_ p: Prop) -> ([Double], [Double]) {
        if let m = memo, m.0.w == p.w, m.0.h == p.h { return (m.1, m.2) }
        let table = rows.map { $0.trait(RowKey.self)?.cells }
        let n = table.map { $0?.reduce(0) { $0 + $1.trait(SpanKey.self) } ?? 0 }.max() ?? 0
        var least = [Double](repeating: 0, count: n), want = least, most = least
        for r in table { var i = 0; for c in r ?? [] {
            let s = c.trait(SpanKey.self)
            if s == 1, !c.trait(CellFreeKey.self).contains(.horizontal) { want[i] = max(want[i], c.size(Prop()).w); least[i] = max(least[i], c.size(Prop(w: 0, h: nil)).w); most[i] = max(most[i], c.size(Prop(w: 100_000, h: nil)).w) }
            i += s
        } }
        // wide cells may need more than the columns under them have
        for r in table { var i = 0; for c in r ?? [] {
            let s = min(c.trait(SpanKey.self), n - i)
            if s > 1 { let has = want[i..<(i + s)].reduce(0, +) + hgap * Double(s - 1), need = c.size(Prop()).w; if need > has, p.w == nil || need <= p.w! { want[i + s - 1] += need - has } }
            i += max(s, 0)
        } }
        var ws = want
        if let w = p.w, w.isFinite, n > 0 {
            let room = w - hgap * Double(n - 1), sum = want.reduce(0, +)
            if room > sum { // columns that can grow share the rest
                let grow = ws.indices.filter { most[$0] > want[$0] + 0.5 }
                for i in grow { ws[i] = min(want[i] + (room - sum) / Double(grow.count), most[i]) }
            } else if room < sum {
                let give = zip(want, least).reduce(0) { $0 + $1.0 - $1.1 }
                if give > 0 { let k = min((sum - room) / give, 1); for i in ws.indices { ws[i] -= (want[i] - least[i]) * k } }
            }
        }
        let total = ws.reduce(0, +) + hgap * Double(max(n - 1, 0))
        var hs: [Double] = []
        for (j, r) in table.enumerated() {
            guard let r = r else { hs.append(rows[j].size(Prop(w: p.w ?? (total > 0 ? total : nil), h: nil)).h); continue }
            var i = 0, hh = 0.0
            for c in r { let s = min(c.trait(SpanKey.self), n - i), w = span(ws, i, s); if !c.trait(CellFreeKey.self).contains(.vertical) { hh = max(hh, c.size(Prop(w: w, h: nil)).h) }; i += s }
            hs.append(hh)
        }
        memo = (p, ws, hs)
        return (ws, hs)
    }
    func span(_ w: [Double], _ i: Int, _ s: Int) -> Double { s <= 0 ? 0 : w[i..<(i + s)].reduce(0, +) + hgap * Double(s - 1) }
    override func measured(_ p: Prop) -> Sz {
        let (ws, hs) = tracks(p)
        let free = rows.reduce(0.0) { $1.trait(RowKey.self) == nil ? max($0, $1.size(Prop(w: p.w, h: nil)).w) : $0 }
        return Sz(w: max(ws.reduce(0, +) + hgap * Double(max(ws.count - 1, 0)), min(free, p.w ?? free)), h: hs.reduce(0, +) + vgap * Double(max(hs.count - 1, 0)))
    }
    override func place(_ r: R, _ h: Host) {
        let (ws, hs) = tracks(Prop(w: r.w, h: r.h))
        var col: [Int: HorizontalAlignment] = [:]
        for q in rows { var i = 0; for c in q.trait(RowKey.self)?.cells ?? [] { if let a = c.trait(CellColumnKey.self) { col[i] = a }; i += c.trait(SpanKey.self) } }
        var y = r.y
        for (j, q) in rows.enumerated() {
            if let cells = q.trait(RowKey.self) {
                var i = 0, x = r.x
                for c in cells.cells {
                    let s = min(c.trait(SpanKey.self), ws.count - i), w = span(ws, i, s), box = R(x: x, y: y, w: w, h: hs[j]), z = c.size(Prop(w: w, h: hs[j]))
                    if let u = c.trait(CellAnchorKey.self) { c.place(R(x: box.x + (w - z.w) * u.x.native, y: y + (hs[j] - z.h) * u.y.native, w: z.w, h: z.h), h) }
                    else { c.place(aligned(z, box, Alignment(horizontal: col[i] ?? look.alignment.horizontal, vertical: cells.align ?? look.alignment.vertical)), h) }
                    x += w + hgap; i += s
                }
            } else { let z = q.size(Prop(w: r.w, h: hs[j])); q.place(aligned(z, R(x: r.x, y: y, w: r.w, h: hs[j]), look.alignment), h) }
            y += hs[j] + vgap
        }
    }
}
@frozen public struct _GridCellSizeModifier: ViewModifier, PrimitiveModifier {
    public var width: Int
    @inlinable public init(width: Int) { self.width = width }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(SpanKey.self, max(width, 1)) } }
}
@frozen public struct _GridAnchorModifier: ViewModifier, PrimitiveModifier {
    public var anchor: UnitPoint
    @inlinable public init(anchor: UnitPoint) { self.anchor = anchor }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(CellAnchorKey.self, anchor) } }
}
@frozen public struct _GridAlignmentModifier: ViewModifier, PrimitiveModifier {
    public var alignment: HorizontalAlignment
    @inlinable public init(alignment: HorizontalAlignment) { self.alignment = alignment }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(CellColumnKey.self, alignment) } }
}
@frozen public struct _GridUnsizedAxesModifier: ViewModifier, PrimitiveModifier {
    public var axes: Axis.Set
    @inlinable public init(axes: Axis.Set) { self.axes = axes }
    public typealias Body = Never
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n.map { $0.with(CellFreeKey.self, axes) } }
}
extension View {
    @inlinable public func gridCellColumns(_ count: Int) -> some View { modifier(_GridCellSizeModifier(width: count)) }
    @inlinable public func gridCellAnchor(_ anchor: UnitPoint) -> some View { modifier(_GridAnchorModifier(anchor: anchor)) }
    @inlinable public func gridColumnAlignment(_ guide: HorizontalAlignment) -> some View { modifier(_GridAlignmentModifier(alignment: guide)) }
    @inlinable public func gridCellUnsizedAxes(_ axes: Axis.Set) -> some View { modifier(_GridUnsizedAxesModifier(axes: axes)) }
}

// MARK: layouts of the app

public struct LayoutProperties: Sendable { public init() {}; public var stackOrientation: Axis? }
public struct ViewSpacing: Sendable {
    public static let zero = ViewSpacing()
    public init() {}
    public mutating func formUnion(_ other: ViewSpacing, edges: Edge.Set = .all) {}
    public func union(_ other: ViewSpacing, edges: Edge.Set = .all) -> ViewSpacing { self }
    public func distance(to next: ViewSpacing, along axis: Axis) -> CGFloat { 8 }
}
public protocol LayoutValueKey { associatedtype Value; static var defaultValue: Value { get } }
struct LayoutValue<K: LayoutValueKey>: _ViewTraitKey { static var defaultValue: K.Value { K.defaultValue } }
final class Placer { var at: [Int: R] = [:] }
public struct LayoutSubview: Equatable {
    let node: Node, index: Int, placer: Placer
    public static func == (a: LayoutSubview, b: LayoutSubview) -> Bool { a.node === b.node }
    public subscript<K: LayoutValueKey>(key: K.Type) -> K.Value { node.trait(LayoutValue<K>.self) }
    public var priority: Double { node.trait(LayoutPriorityTraitKey.self) }
    public var spacing: ViewSpacing { ViewSpacing() }
    public func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize { CGSize(node.size(proposal.prop)) }
    public func dimensions(in proposal: ProposedViewSize) -> ViewDimensions { let s = node.size(proposal.prop); return ViewDimensions(w: s.w, h: s.h) }
    public func place(at position: CGPoint, anchor: UnitPoint = .topLeading, proposal: ProposedViewSize) {
        let s = node.size(proposal.prop)
        placer.at[index] = R(x: position.x.native - s.w * anchor.x.native, y: position.y.native - s.h * anchor.y.native, w: s.w, h: s.h)
    }
}
public struct LayoutSubviews: Equatable, RandomAccessCollection {
    public typealias SubSequence = LayoutSubviews
    public typealias Element = LayoutSubview
    public typealias Index = Int
    var all: [LayoutSubview], low: Int, high: Int
    public var layoutDirection: LayoutDirection = .leftToRight
    init(_ n: [Node], _ p: Placer) { all = n.enumerated().map { LayoutSubview(node: $1, index: $0, placer: p) }; low = 0; high = n.count }
    public var startIndex: Int { low }
    public var endIndex: Int { high }
    public subscript(index: Int) -> LayoutSubview { all[index] }
    public subscript(bounds: Range<Int>) -> LayoutSubviews { var s = self; s.low = bounds.lowerBound; s.high = bounds.upperBound; return s }
    public subscript<S: Sequence>(indices: S) -> LayoutSubviews where S.Element == Int { var s = self; s.all = indices.map { all[$0] }; s.low = 0; s.high = s.all.count; return s }
}
public protocol Layout: Animatable {
    static var layoutProperties: LayoutProperties { get }
    associatedtype Cache = Void
    typealias Subviews = LayoutSubviews
    func makeCache(subviews: Subviews) -> Cache
    func updateCache(_ cache: inout Cache, subviews: Subviews)
    func spacing(subviews: Subviews, cache: inout Cache) -> ViewSpacing
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGSize
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache)
    func explicitAlignment(of guide: HorizontalAlignment, in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGFloat?
    func explicitAlignment(of guide: VerticalAlignment, in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGFloat?
    static func _makeLayoutView(root: _GraphValue<Self>, inputs: _ViewInputs, body: (_Graph, _ViewInputs) -> _ViewListOutputs) -> _ViewOutputs
}
extension Layout {
    public static var layoutProperties: LayoutProperties { LayoutProperties() }
    public func updateCache(_ cache: inout Cache, subviews: Subviews) { cache = makeCache(subviews: subviews) }
    public func spacing(subviews: Subviews, cache: inout Cache) -> ViewSpacing { ViewSpacing() }
    public func explicitAlignment(of guide: HorizontalAlignment, in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGFloat? { nil }
    public func explicitAlignment(of guide: VerticalAlignment, in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGFloat? { nil }
    public static func _makeLayoutView(root: _GraphValue<Self>, inputs: _ViewInputs, body: (_Graph, _ViewInputs) -> _ViewListOutputs) -> _ViewOutputs { _ViewOutputs() }
    @_alwaysEmitIntoClient public func callAsFunction<V: View>(@ViewBuilder _ content: () -> V) -> some View { _VariadicView.Tree(_LayoutRoot(self)) { content() } }
}
extension Layout where Cache == () { public func makeCache(subviews: Subviews) {} }
@frozen public struct _LayoutRoot<L: Layout>: _VariadicView_UnaryViewRoot, OwnRoot {
    @usableFromInline var layout: L
    @inlinable public init(_ layout: L) { self.layout = layout }
    public typealias Body = Never
    func nodes(_ kids: [Node], _ c: Ctx) -> [Node] { [LayoutNode(layout, flat(kids))] }
}
final class LayoutNode<L: Layout>: Node {
    let layout: L, kids: [Node], placer = Placer(), subs: LayoutSubviews
    lazy var cache: L.Cache = layout.makeCache(subviews: subs)
    init(_ l: L, _ k: [Node]) { layout = l; kids = k; subs = LayoutSubviews(k, placer) }
    override var parts: [Node] { kids }
    override func measured(_ p: Prop) -> Sz { let s = layout.sizeThatFits(proposal: ProposedViewSize(p), subviews: subs, cache: &cache); return Sz(w: s.width.native, h: s.height.native) }
    override func place(_ r: R, _ h: Host) {
        placer.at = [:]
        layout.placeSubviews(in: CGRect(r), proposal: ProposedViewSize(Prop(w: r.w, h: r.h)), subviews: subs, cache: &cache)
        for (i, k) in kids.enumerated() { k.place(placer.at[i] ?? aligned(k.size(Prop(w: r.w, h: r.h)), r, .center), h) }
    }
}
@frozen public struct HStackLayout: Layout {
    public var alignment: VerticalAlignment, spacing: CGFloat?
    @inlinable public init(alignment: VerticalAlignment = .center, spacing: CGFloat? = nil) { self.alignment = alignment; self.spacing = spacing }
    func stack(_ s: Subviews) -> StackNode { StackNode(s.map { $0.node }, false, alignment.key, spacing?.native) }
    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { CGSize(stack(subviews).size(proposal.prop)) }
    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) { placeAll(stack(subviews), bounds, subviews) }
}
@frozen public struct VStackLayout: Layout {
    public var alignment: HorizontalAlignment, spacing: CGFloat?
    @inlinable public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil) { self.alignment = alignment; self.spacing = spacing }
    func stack(_ s: Subviews) -> StackNode { StackNode(s.map { $0.node }, true, alignment.key, spacing?.native) }
    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { CGSize(stack(subviews).size(proposal.prop)) }
    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) { placeAll(stack(subviews), bounds, subviews) }
}
private func placeAll(_ n: StackNode, _ b: CGRect, _ s: LayoutSubviews) { for (i, r) in n.frames(b.r).enumerated() { s[s.startIndex + i].placer.at[s[s.startIndex + i].index] = r } }
@frozen public struct ZStackLayout: Layout {
    public var alignment: Alignment
    @inlinable public init(alignment: Alignment = .center) { self.alignment = alignment }
    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { CGSize(LayerNode(subviews.map { $0.node }, alignment).size(proposal.prop)) }
    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) { for s in subviews { s.placer.at[s.index] = aligned(s.node.size(Prop(w: bounds.r.w, h: bounds.r.h)), bounds.r, alignment) } }
}
@frozen public struct AnyLayout: Layout {
    @usableFromInline var storage: AnyLayoutBox
    public init<L: Layout>(_ layout: L) { storage = LayoutBox(layout) }
    public struct Cache { var v: Any }
    public func makeCache(subviews: Subviews) -> Cache { Cache(v: storage.cache(subviews)) }
    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGSize { storage.size(proposal, subviews, &cache.v) }
    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) { storage.place(bounds, proposal, subviews, &cache.v) }
}
@usableFromInline class AnyLayoutBox {
    func cache(_ s: LayoutSubviews) -> Any { () }
    func size(_ p: ProposedViewSize, _ s: LayoutSubviews, _ c: inout Any) -> CGSize { CGSize() }
    func place(_ b: CGRect, _ p: ProposedViewSize, _ s: LayoutSubviews, _ c: inout Any) {}
}
final class LayoutBox<L: Layout>: AnyLayoutBox {
    let l: L
    init(_ l: L) { self.l = l }
    override func cache(_ s: LayoutSubviews) -> Any { l.makeCache(subviews: s) }
    private func with<T>(_ s: LayoutSubviews, _ c: inout Any, _ f: (inout L.Cache) -> T) -> T { var v = c as? L.Cache ?? l.makeCache(subviews: s); let r = f(&v); c = v; return r }
    override func size(_ p: ProposedViewSize, _ s: LayoutSubviews, _ c: inout Any) -> CGSize { with(s, &c) { l.sizeThatFits(proposal: p, subviews: s, cache: &$0) } }
    override func place(_ b: CGRect, _ p: ProposedViewSize, _ s: LayoutSubviews, _ c: inout Any) { with(s, &c) { l.placeSubviews(in: b, proposal: p, subviews: s, cache: &$0) } }
}
extension View { public func layoutValue<K: LayoutValueKey>(key: K.Type, value: K.Value) -> some View { modifier(LocalModifier(wrapper: { n, _ in n.map { $0.with(LayoutValue<K>.self, value) } })) } }
@frozen public struct ViewThatFits<Content: View>: View, Primitive {
    @usableFromInline var axes: Axis.Set
    @usableFromInline var content: Content
    @inlinable public init(in axes: Axis.Set = [.horizontal, .vertical], @ViewBuilder content: () -> Content) { self.axes = axes; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [FitNode(build(content, c.child("fit")), axes)] }
}
final class FitNode: Node {
    let kids: [Node], axes: Axis.Set
    init(_ k: [Node], _ a: Axis.Set) { kids = k; axes = a }
    func pick(_ p: Prop) -> Node? { kids.first { let n = $0.natural; return (!axes.contains(.horizontal) || n.w <= (p.w ?? .infinity) + 0.5) && (!axes.contains(.vertical) || n.h <= (p.h ?? .infinity) + 0.5) } ?? kids.last }
    override func measured(_ p: Prop) -> Sz { pick(p)?.size(p) ?? Sz() }
    override func place(_ r: R, _ h: Host) { pick(Prop(w: r.w, h: r.h))?.place(r, h) }
}

// MARK: tabs and navigation

public protocol TabViewStyle {}
public struct DefaultTabViewStyle: TabViewStyle { public init() {} }
public struct SidebarAdaptableTabViewStyle: TabViewStyle { public init() {} }
public struct TabBarOnlyTabViewStyle: TabViewStyle { public init() {} }
public struct GroupedTabViewStyle: TabViewStyle { public init() {} }
extension TabViewStyle where Self == DefaultTabViewStyle { public static var automatic: DefaultTabViewStyle { .init() } }
extension TabViewStyle where Self == SidebarAdaptableTabViewStyle { public static var sidebarAdaptable: SidebarAdaptableTabViewStyle { .init() } }
extension TabViewStyle where Self == TabBarOnlyTabViewStyle { public static var tabBarOnly: TabBarOnlyTabViewStyle { .init() } }
extension TabViewStyle where Self == GroupedTabViewStyle { public static var grouped: GroupedTabViewStyle { .init() } }
extension View { public func tabViewStyle<S: TabViewStyle>(_ style: S) -> some View { modifier(LocalModifier()) } }
/// In settings windows the tabs are the toolbar of the window.
struct SettingsKey: EnvironmentKey { static var defaultValue: Bool { false } }
public struct TabView<SelectionValue: Hashable, Content: View>: View, Primitive {
    var selection: Binding<SelectionValue>?, content: Content
    public init(selection: Binding<SelectionValue>?, @ViewBuilder content: () -> Content) { self.selection = selection; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        var i = c.child("tabs")
        i.env[SettingsKey.self] = false
        let pages = flat(build(content, i)), own = c.host.state(c.path + "/tab") { Stored(0, c.host) }, s = selection
        func tag(_ n: Int) -> AnyHashable? { pages[n].trait(AnyTagKey.self) ?? pages[n].trait(ElementKey.self) }
        let now = (s.flatMap { b in pages.indices.first { tag($0)?.base as? SelectionValue == b.wrappedValue } }) ?? own.get()
        return [TabNode(c.path, pages, min(max(now, 0), max(pages.count - 1, 0)), c.env[SettingsKey.self], c.env.accent.rgba) { n in own.set(n); if let b = s, let v = tag(n)?.base as? SelectionValue { b.wrappedValue = v } }]
    }
}
extension TabView where SelectionValue == Int { public init(@ViewBuilder content: () -> Content) { selection = nil; self.content = content() } }
final class TabNode: Node {
    let id: String, pages: [Node], now: Int, big: Bool, accent: RGBA, pick: (Int) -> Void
    init(_ id: String, _ p: [Node], _ n: Int, _ big: Bool, _ a: RGBA, _ f: @escaping (Int) -> Void) { self.id = id; pages = p; now = n; self.big = big; accent = a; pick = f }
    var bar: Double { pages.count < 2 && !big ? 0 : big ? 58 : 34 }
    var page: Node? { pages.isEmpty ? nil : pages[now] }
    override func measured(_ p: Prop) -> Sz { let s = page?.size(Prop(w: p.w, h: p.h.map { max($0 - bar, 0) })) ?? Sz(); return Sz(w: max(s.w, min(width, p.w ?? width)), h: s.h + bar) }
    func item(_ i: Int) -> (Node?, Node) {
        var text: [Node] = [], icon: Node?
        func walk(_ n: Node) { if n is ImageNode { icon = icon ?? n } else if n is TextNode { text.append(n) } else { for p in n.parts { walk(p) } } }
        for n in pages[i].trait(TabItemKey.self) { walk(n) }
        return (icon, text.first ?? TextNode([Run(text: "\(i + 1)", font: Font.body.provider, color: Color.primary.rgba)], TextLook(lines: 1)))
    }
    var widths: [Double] { pages.indices.map { max(item($0).1.natural.w + (big ? 16 : 20), big ? 56 : 30) } }
    var width: Double { widths.reduce(16, +) }
    override func place(_ r: R, _ h: Host) {
        if bar > 0 {
            let ws = widths
            var x = r.x + max((r.w - ws.reduce(0, +)) / 2, 0)
            if big { wm_fill(h.view, [r.x, r.y + bar - 1, r.w, 1], 0, [0, 0, 0, 0.1], 0) } else { wm_fill(h.view, [x, r.y + 5, ws.reduce(0, +), 22], 6, [0, 0, 0, 0.07], 0) }
            for i in pages.indices {
                let box = big ? R(x: x + 2, y: r.y + 4, w: ws[i] - 4, h: bar - 9) : R(x: x + 1, y: r.y + 6, w: ws[i] - 2, h: 20), (icon, text) = item(i)
                if i == now { wm_fill(h.view, box.list, big ? 6 : 5, big ? [0, 0, 0, 0.08] : accent.list, 0) }
                let s = text.size(Prop(w: box.w, h: nil)), old = h.onAccent
                h.onAccent = i == now && !big
                if big {
                    if let n = icon as? ImageNode { let k = ImageNode(n.image, 20, i == now ? accent : RGBA(a: 0.6)), z = k.natural; k.place(R(x: box.x + (box.w - z.w) / 2, y: box.y + 4 + (24 - z.h) / 2, w: z.w, h: z.h), h) }
                    text.place(R(x: box.x + (box.w - s.w) / 2, y: box.y + box.h - s.h - 2, w: s.w, h: s.h), h)
                } else { text.place(R(x: box.x + (box.w - s.w) / 2, y: box.y + (box.h - s.h) / 2, w: s.w, h: s.h), h) }
                h.onAccent = old
                let k = id + "/tab\(i)", f = pick
                h.clicks[k] = { _ in f(i) }
                h.hit(box, k, 1)
                x += ws[i]
            }
        }
        let room = R(x: r.x, y: r.y + bar, w: r.w, h: r.h - bar)
        if let p = page { p.place(aligned(p.size(Prop(w: room.w, h: room.h)), room, .center), h) }
    }
}

/// Where navigation links lead.
final class Navigator {
    weak var host: Host?
    var pushed: [(AnyHashable?, Slot)] = [], kinds: [ObjectIdentifier: (Any) -> Slot] = [:], detail: Slot?, splits = false, path: (() -> Void)?
    init(_ h: Host) { host = h }
    func go(_ id: AnyHashable?, _ s: Slot) { if splits { detail = s } else { pushed.append((id, s)) }; host?.invalidate() }
    func back() { if pushed.isEmpty { path?() } else { pushed.removeLast() }; host?.invalidate() }
}
struct NavigatorKey: EnvironmentKey { static var defaultValue: Navigator? { nil } }
public enum NavigationSplitViewColumn: Sendable { case sidebar, content, detail }
public struct NavigationSplitViewVisibility: Equatable, Codable, Sendable { var n = 0; public static var automatic: Self { .init() }; public static var all: Self { .init(n: 1) }; public static var doubleColumn: Self { .init(n: 2) }; public static var detailOnly: Self { .init(n: 3) } }
func splitNodes(_ cols: [(Ctx) -> [Node]], _ c: Ctx) -> [Node] {
    let nav = c.host.holder(c.path + "/nav") { Navigator(c.host) }
    nav.splits = true
    var out: [Node] = []
    for (i, f) in cols.enumerated() {
        var e = c.child("col\(i)")
        e.env[NavigatorKey.self] = nav
        let last = i == cols.count - 1
        if i == 0 { e.env[SidebarKey.self] = true }
        let n = last && nav.detail != nil ? nav.detail!.f(e.child("detail")) : f(e)
        let body = LayerNode(n, last ? .center : .topLeading), w = n.first?.trait(ColumnWidthKey.self)
        out.append(last ? FlexNode(body, (nil, nil, .infinity), (nil, nil, .infinity), .center)
            : DecorNode(FrameNode(FlexNode(body, (nil, nil, .infinity), (nil, nil, .infinity), .topLeading), w ?? (i == 0 ? 200 : 260), nil, .topLeading), [FillNode(.color(i == 0 ? RGBA(a: 0.035) : RGBA(a: 0)))], .center, true))
        if !last { out.append(DividerNode()) }
    }
    return [WideNode(StackNode(out, false, 0.5, 0), true, true)]
}
struct ColumnWidthKey: _ViewTraitKey { static var defaultValue: Double? { nil } }
public struct NavigationSplitView<Sidebar: View, Content: View, Detail: View>: View, Primitive {
    var sidebar: Sidebar, content: Content?, detail: Detail
    public init(@ViewBuilder sidebar: () -> Sidebar, @ViewBuilder content: () -> Content, @ViewBuilder detail: () -> Detail) { self.sidebar = sidebar(); self.content = content(); self.detail = detail() }
    public init(columnVisibility: Binding<NavigationSplitViewVisibility>, @ViewBuilder sidebar: () -> Sidebar, @ViewBuilder content: () -> Content, @ViewBuilder detail: () -> Detail) { self.init(sidebar: sidebar, content: content, detail: detail) }
    public init(@ViewBuilder sidebar: () -> Sidebar, @ViewBuilder detail: () -> Detail) where Content == EmptyView { self.sidebar = sidebar(); self.detail = detail() }
    public init(columnVisibility: Binding<NavigationSplitViewVisibility>, @ViewBuilder sidebar: () -> Sidebar, @ViewBuilder detail: () -> Detail) where Content == EmptyView { self.init(sidebar: sidebar, detail: detail) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { splitNodes([{ build(sidebar, $0) }] + (content.map { m in [{ build(m, $0) }] } ?? []) + [{ build(detail, $0) }], c) }
}
public struct NavigationView<Content: View>: View, Primitive {
    var content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let n = build(content, c.child("probe"))
        if n.count < 2 { return stackNodes({ build(content, $0) }, c) }
        // one column for every view of the content
        return splitNodes(n.indices.map { i in { var e = $0; e.path = c.path + "/probe"; let l = build(content, e); return i < l.count ? [l[i]] : [] } }, c)
    }
}
func stackNodes(_ root: @escaping (Ctx) -> [Node], _ c: Ctx, _ path: Binding<[AnyHashable]>? = nil) -> [Node] {
    let nav = c.host.holder(c.path + "/nav") { Navigator(c.host) }
    var e = c.child("root")
    e.env[NavigatorKey.self] = nav
    nav.path = path.map { p in { if !p.wrappedValue.isEmpty { p.wrappedValue.removeLast() } } }
    e.env.dismiss = DismissAction { [weak nav] in nav?.back() }
    let first = root(e)
    var top = nav.pushed.last?.1
    if top == nil, let p = path?.wrappedValue.last { top = nav.kinds[ObjectIdentifier(type(of: p.base))]?(p.base) }
    guard let t = top else { return [LayerNode(first, .center)] }
    let back = ButtonNode(PadNode(row([ImageNode(Image(systemName: "chevron.left"), 12, Color.primary.rgba)]), 6, 10, 6, 10), .plain, true, c.path + "/back") { [weak nav] in nav?.back() }
    return [WideNode(StackNode([back, FlexNode(LayerNode(t.f(e.child("top\(nav.pushed.count)")), .center), (nil, nil, .infinity), (nil, nil, .infinity), .center)], true, 0, 0), true, true, .topLeading)]
}
public struct NavigationPath: Equatable {
    var all: [AnyHashable] = []
    public init() {}
    public init<S: Sequence>(_ elements: S) where S.Element: Hashable { all = elements.map { AnyHashable($0) } }
    public var count: Int { all.count }
    public var isEmpty: Bool { all.isEmpty }
    public mutating func append<V: Hashable>(_ value: V) { all.append(AnyHashable(value)) }
    public mutating func removeLast(_ k: Int = 1) { all.removeLast(k) }
}
public struct NavigationStack<Data, Root: View>: View, Primitive {
    var root: Root, path: Binding<[AnyHashable]>?
    public init(@ViewBuilder root: () -> Root) where Data == NavigationPath { self.root = root() }
    public init(path: Binding<NavigationPath>, @ViewBuilder root: () -> Root) where Data == NavigationPath { self.root = root(); self.path = Binding(get: { path.wrappedValue.all }, set: { path.wrappedValue.all = $0 }) }
    public init(path: Binding<Data>, @ViewBuilder root: () -> Root) where Data: MutableCollection, Data: RandomAccessCollection, Data: RangeReplaceableCollection, Data.Element: Hashable { self.root = root(); self.path = Binding(get: { path.wrappedValue.map { AnyHashable($0) } }, set: { path.wrappedValue = Data($0.compactMap { $0.base as? Data.Element }) }) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { stackNodes({ build(root, $0) }, c, path) }
}
public struct NavigationLink<Label: View, Destination: View>: View, Primitive {
    var label: Label, to: (Navigator) -> Void
    public init(@ViewBuilder destination: () -> Destination, @ViewBuilder label: () -> Label) { let d = destination(); self.label = label(); to = { $0.go(nil, Slot(d)) } }
    public init(destination: Destination, @ViewBuilder label: () -> Label) { self.label = label(); to = { $0.go(nil, Slot(destination)) } }
    public init<P: Hashable>(value: P?, @ViewBuilder label: () -> Label) where Destination == Never { self.label = label(); to = { n in if let v = value, let f = n.kinds[ObjectIdentifier(P.self)] { n.go(AnyHashable(v), f(v)) } } }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let nav = c.env[NavigatorKey.self], f = to
        return [ButtonNode(row(build(label, c.child("l"))), .plain, c.env.isEnabled, c.path) { if let n = nav { f(n) } }]
    }
}
extension NavigationLink where Label == Text {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder destination: () -> Destination) { self.init(destination: destination) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder destination: () -> Destination) { self.init(destination: destination) { Text(title) } }
    public init(_ titleKey: LocalizedStringKey, destination: Destination) { self.init(destination: destination) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, destination: Destination) { self.init(destination: destination) { Text(title) } }
    public init<P: Hashable>(_ titleKey: LocalizedStringKey, value: P?) where Destination == Never { self.init(value: value) { Text(titleKey) } }
}
extension View {
    public func navigationDestination<D: Hashable, C: View>(for data: D.Type, @ViewBuilder destination: @escaping (D) -> C) -> some View {
        modifier(LocalModifier(wrapper: { n, c in c.env[NavigatorKey.self]?.kinds[ObjectIdentifier(D.self)] = { v in Slot { c in (v as? D).map { build(destination($0), c) } ?? [] } }; return n }))
    }
    public func navigationSplitViewColumnWidth(_ width: CGFloat) -> some View { modifier(LocalModifier(wrapper: { n, _ in n.map { $0.with(ColumnWidthKey.self, width.native) } })) }
    public func navigationSplitViewColumnWidth(min: CGFloat? = nil, ideal: CGFloat, max: CGFloat? = nil) -> some View { navigationSplitViewColumnWidth(ideal) }
    public func navigationSplitViewStyle<S: NavigationSplitViewStyle>(_ style: S) -> some View { modifier(LocalModifier()) }
    public func navigationViewStyle<S: NavigationViewStyle>(_ style: S) -> some View { modifier(LocalModifier()) }
    public func navigationTitle(_ title: Text) -> some View { modifier(LocalModifier(wrapper: { n, c in let t = title.string; n.first.map { _ in c.host.titled(t) }; return n })) }
    public func navigationTitle(_ titleKey: LocalizedStringKey) -> some View { navigationTitle(Text(titleKey)) }
    @_disfavoredOverload public func navigationTitle<S: StringProtocol>(_ title: S) -> some View { navigationTitle(Text(title)) }
    public func navigationTitle(_ title: Binding<String>) -> some View { navigationTitle(Text(title.wrappedValue)) }
    public func navigationSubtitle(_ subtitleKey: LocalizedStringKey) -> some View { modifier(LocalModifier()) }
    @_disfavoredOverload public func navigationSubtitle<S: StringProtocol>(_ subtitle: S) -> some View { modifier(LocalModifier()) }
}
public protocol NavigationSplitViewStyle {}
public struct AutomaticNavigationSplitViewStyle: NavigationSplitViewStyle { public init() {} }
public struct BalancedNavigationSplitViewStyle: NavigationSplitViewStyle { public init() {} }
public struct ProminentDetailNavigationSplitViewStyle: NavigationSplitViewStyle { public init() {} }
extension NavigationSplitViewStyle where Self == AutomaticNavigationSplitViewStyle { public static var automatic: Self { .init() } }
extension NavigationSplitViewStyle where Self == BalancedNavigationSplitViewStyle { public static var balanced: Self { .init() } }
extension NavigationSplitViewStyle where Self == ProminentDetailNavigationSplitViewStyle { public static var prominentDetail: Self { .init() } }
public protocol NavigationViewStyle {}
public struct DefaultNavigationViewStyle: NavigationViewStyle { public init() {} }
public struct DoubleColumnNavigationViewStyle: NavigationViewStyle { public init() {} }
extension NavigationViewStyle where Self == DefaultNavigationViewStyle { public static var automatic: Self { .init() } }

public struct HSplitView<Content: View>: View, Primitive {
    var content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [StackNode(split(flat(build(content, c.child("H")))), false, 0.5, 0)] }
}
public struct VSplitView<Content: View>: View, Primitive {
    var content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [StackNode(split(flat(build(content, c.child("V")))), true, 0.5, 0)] }
}
func split(_ n: [Node]) -> [Node] { var o: [Node] = []; for x in n { if !o.isEmpty { o.append(DividerNode()) }; o.append(x) }; return o }

// MARK: subviews of a view

public struct SubviewsCollection: RandomAccessCollection, View, Primitive {
    var all: _VariadicView_Children
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { all.nodes(c) }
    public var startIndex: Int { 0 }
    public var endIndex: Int { all.count }
    public subscript(index: Int) -> _VariadicView_Children.Element { all[index] }
}
public struct SectionConfiguration: Identifiable {
    public struct ID: Hashable { var n: AnyHashable }
    public let id: ID
    public let header: SubviewsCollection, footer: SubviewsCollection, content: SubviewsCollection
}
public struct ForEachSectionCollection<Content: View>: RandomAccessCollection {
    var all: [SectionConfiguration]
    public var startIndex: Int { 0 }
    public var endIndex: Int { all.count }
    public subscript(index: Int) -> SectionConfiguration { all[index] }
}

// MARK: time

public enum TimelineScheduleMode: Sendable { case normal, lowFrequency }
public protocol TimelineSchedule { typealias Mode = TimelineScheduleMode; associatedtype Entries: Sequence where Entries.Element == Date; func entries(from startDate: Date, mode: Mode) -> Entries }
public struct PeriodicTimelineSchedule: TimelineSchedule, Sendable {
    public struct Entries: Sequence, IteratorProtocol, Sendable { var at: Date, by: Double; public mutating func next() -> Date? { let d = at; at = at.addingTimeInterval(by); return d } }
    var start: Date, by: Double
    public init(from startDate: Date, by interval: Double) { start = startDate; by = interval }
    public func entries(from startDate: Date, mode: Mode) -> Entries { let n = max((startDate.timeIntervalSince(start) / max(by, 0.01)).rounded(.up), 0); return Entries(at: start.addingTimeInterval(n * max(by, 0.01)), by: max(by, 0.01)) }
}
public struct EveryMinuteTimelineSchedule: TimelineSchedule, Sendable {
    public init() {}
    public func entries(from startDate: Date, mode: Mode) -> PeriodicTimelineSchedule.Entries { PeriodicTimelineSchedule(from: Date(timeIntervalSinceReferenceDate: 0), by: 60).entries(from: startDate, mode: mode) }
}
public struct AnimationTimelineSchedule: TimelineSchedule, Sendable {
    var by: Double
    public init(minimumInterval: Double? = nil, paused: Bool = false) { by = paused ? 1e9 : max(minimumInterval ?? 0.033, 0.033) }
    public func entries(from startDate: Date, mode: Mode) -> PeriodicTimelineSchedule.Entries { .init(at: startDate.addingTimeInterval(by), by: by) }
}
extension TimelineSchedule where Self == PeriodicTimelineSchedule { public static func periodic(from startDate: Date, by interval: Double) -> Self { .init(from: startDate, by: interval) } }
extension TimelineSchedule where Self == EveryMinuteTimelineSchedule { public static var everyMinute: Self { .init() } }
extension TimelineSchedule where Self == AnimationTimelineSchedule { public static var animation: Self { .init() }; public static func animation(minimumInterval: Double? = nil, paused: Bool = false) -> Self { .init(minimumInterval: minimumInterval, paused: paused) } }
final class Tick { var due = false }
public struct TimelineView<Schedule: TimelineSchedule, Content> {
    var schedule: Schedule, content: (Context) -> Content
    public struct Context { public enum Cadence: Comparable, Sendable { case live, seconds, minutes }; public let date: Date, cadence: Cadence }
}
extension TimelineView: View where Content: View {
    public typealias Body = Never
    public init(_ schedule: Schedule, @ViewBuilder content: @escaping (Context) -> Content) { self.schedule = schedule; self.content = content }
}
extension TimelineView: Primitive where Content: View {
    func nodes(_ c: Ctx) -> [Node] {
        let now = Date(), t = c.host.holder(c.path + "/tick") { Tick() }
        if !t.due {
            var next: Date?
            for d in schedule.entries(from: now, mode: .normal) { if d > now { next = d; break } }
            if let n = next { t.due = true; let h = c.host; onMain(after: max(n.timeIntervalSince(now), 0.02)) { [weak t, weak h] in t?.due = false; if t != nil { h?.invalidate() } } }
        }
        return build(content(Context(date: now, cadence: .live)), c.child("t"))
    }
}
