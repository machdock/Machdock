// Real views inside SwiftUI, SwiftUI inside real views, and the property wrappers with objects behind them.
import Foundation
import _Concurrency
import FoundationNew
import Observation

// MARK: NSViewRepresentable

public struct _IdentifiedViewProxy { public var identifier: AnyHashable }
public enum _IdentifiedViewTree { case empty, proxy(_IdentifiedViewProxy), array([_IdentifiedViewTree]) }
public struct _LayoutTraits { public var width = 0.0, height = 0.0 }
public struct _PlatformViewRepresentableLayoutOptions: OptionSet {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }
    public static let propagatesSafeArea = Self(rawValue: 1), disallowsWidthFlexibility = Self(rawValue: 2)
}
public struct NSViewRepresentableContext<View: NSViewRepresentable> {
    public let coordinator: View.Coordinator
    public internal(set) var transaction: Transaction
    public let environment: EnvironmentValues
    public func animate(changes: () -> Void, completion: (() -> Void)? = nil) { changes(); completion?() }
}
public protocol NSViewRepresentable: View where Body == Never {
    associatedtype NSViewType: NSView
    @MainActor func makeNSView(context: Context) -> NSViewType
    @MainActor func updateNSView(_ nsView: NSViewType, context: Context)
    @MainActor static func dismantleNSView(_ nsView: NSViewType, coordinator: Coordinator)
    associatedtype Coordinator = Void
    @MainActor func makeCoordinator() -> Coordinator
    func _identifiedViewTree(in nsView: NSViewType) -> _IdentifiedViewTree
    @MainActor func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSViewType, context: Context) -> CGSize?
    @MainActor func _overrideSizeThatFits(_ size: inout CGSize, in proposedSize: _ProposedSize, nsView: NSViewType)
    @MainActor func _overrideLayoutTraits(_ layoutTraits: inout _LayoutTraits, for nsView: NSViewType)
    @MainActor static func _modifyBridgedViewInputs(_ inputs: inout _ViewInputs)
    static var _invalidatesSizeOnConstraintChanges: Bool { get }
    @MainActor static func _layoutOptions(_ provider: NSViewType) -> _PlatformViewRepresentableLayoutOptions
    typealias Context = NSViewRepresentableContext<Self>
}
extension NSViewRepresentable where Coordinator == () { @MainActor public func makeCoordinator() {} }
extension NSViewRepresentable {
    @MainActor public static func dismantleNSView(_ nsView: NSViewType, coordinator: Coordinator) {}
    public func _identifiedViewTree(in nsView: NSViewType) -> _IdentifiedViewTree { .empty }
    @MainActor public func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSViewType, context: Context) -> CGSize? { nil }
    @MainActor public func _overrideSizeThatFits(_ size: inout CGSize, in proposedSize: _ProposedSize, nsView: NSViewType) {}
    @MainActor public func _overrideLayoutTraits(_ layoutTraits: inout _LayoutTraits, for nsView: NSViewType) {}
    @MainActor public static func _modifyBridgedViewInputs(_ inputs: inout _ViewInputs) {}
    public static var _invalidatesSizeOnConstraintChanges: Bool { true }
    @MainActor public static func _layoutOptions(_ provider: NSViewType) -> _PlatformViewRepresentableLayoutOptions { [] }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs { _ViewListOutputs() }
    public var body: Never { fatalError() }
}
public struct NSViewControllerRepresentableContext<ViewController: NSViewControllerRepresentable> {
    public let coordinator: ViewController.Coordinator
    public internal(set) var transaction: Transaction
    public let environment: EnvironmentValues
}
public protocol NSViewControllerRepresentable: View where Body == Never {
    associatedtype NSViewControllerType: NSViewController
    @MainActor func makeNSViewController(context: Context) -> NSViewControllerType
    @MainActor func updateNSViewController(_ nsViewController: NSViewControllerType, context: Context)
    @MainActor static func dismantleNSViewController(_ nsViewController: NSViewControllerType, coordinator: Coordinator)
    associatedtype Coordinator = Void
    @MainActor func makeCoordinator() -> Coordinator
    func _identifiedViewTree(in nsViewController: NSViewControllerType) -> _IdentifiedViewTree
    @MainActor func sizeThatFits(_ proposal: ProposedViewSize, nsViewController: NSViewControllerType, context: Context) -> CGSize?
    static var _invalidatesSizeOnConstraintChanges: Bool { get }
    @MainActor static func _layoutOptions(_ provider: NSViewControllerType) -> _PlatformViewRepresentableLayoutOptions
    typealias Context = NSViewControllerRepresentableContext<Self>
}
extension NSViewControllerRepresentable where Coordinator == () { @MainActor public func makeCoordinator() {} }
extension NSViewControllerRepresentable {
    @MainActor public static func dismantleNSViewController(_ nsViewController: NSViewControllerType, coordinator: Coordinator) {}
    public func _identifiedViewTree(in nsViewController: NSViewControllerType) -> _IdentifiedViewTree { .empty }
    @MainActor public func sizeThatFits(_ proposal: ProposedViewSize, nsViewController: NSViewControllerType, context: Context) -> CGSize? { nil }
    public static var _invalidatesSizeOnConstraintChanges: Bool { true }
    @MainActor public static func _layoutOptions(_ provider: NSViewControllerType) -> _PlatformViewRepresentableLayoutOptions { [] }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs { _ViewListOutputs() }
    public var body: Never { fatalError() }
}

final class Represented<C, V: AnyObject>: Removable {
    let coordinator: C, object: V, gone: (V, C) -> Void, view: NSView
    init(_ c: C, _ o: V, _ v: NSView, _ g: @escaping (V, C) -> Void) { coordinator = c; object = o; view = v; gone = g }
    func removed() { gone(object, coordinator); view.removeFromSuperview() }
}
/// Holds the place of a real view.
final class RealNode: Node {
    let view: NSView, fits: ((ProposedViewSize) -> CGSize?)?
    init(_ v: NSView, _ f: ((ProposedViewSize) -> CGSize?)?) { view = v; fits = f }
    override func measured(_ p: Prop) -> Sz {
        if let s = fits?(ProposedViewSize(p)) { return Sz(w: s.width.native, h: s.height.native) }
        var o = [-1.0, -1.0]
        wm_natural(Unmanaged.passUnretained(view).toOpaque(), &o)
        func one(_ n: Double, _ p: Double?) -> Double { n >= 0 ? n : p.map { $0.isFinite ? $0 : 10_000 } ?? 10 }
        return Sz(w: one(o[0], p.w), h: one(o[1], p.h))
    }
    override func place(_ r: R, _ h: Host) { wm_host(h.view, Unmanaged.passUnretained(view).toOpaque(), r.list) }
}
/// Views are only ever built on the main thread.
func onMainActor<T>(_ f: @MainActor () -> T) -> T { withoutActuallyEscaping(f) { unsafeBitCast($0, to: (() -> T).self)() } }

func representedNodes<T: NSViewRepresentable>(_ v: T, _ c: Ctx) -> [Node] {
    var v = v
    installProperties(&v, c)
    typealias Rep = Represented<T.Coordinator, T.NSViewType>
    let h = c.host.holder(c.path + "/ns") { () -> Rep in
        let co = onMainActor { v.makeCoordinator() }, ctx = T.Context(coordinator: co, transaction: Transaction(), environment: c.env)
        let n = onMainActor { v.makeNSView(context: ctx) }
        return Rep(co, n, n) { o, c in onMainActor { T.dismantleNSView(o, coordinator: c) } }
    }
    let ctx = T.Context(coordinator: h.coordinator, transaction: Transaction(), environment: c.env), o = h.object
    onMainActor { v.updateNSView(o, context: ctx) }
    return [RealNode(o) { p in onMainActor { v.sizeThatFits(p, nsView: o, context: ctx) } }]
}
func representedNodes<T: NSViewControllerRepresentable>(_ v: T, _ c: Ctx) -> [Node] {
    var v = v
    installProperties(&v, c)
    typealias Rep = Represented<T.Coordinator, T.NSViewControllerType>
    let h = c.host.holder(c.path + "/ns") { () -> Rep in
        let co = onMainActor { v.makeCoordinator() }, ctx = T.Context(coordinator: co, transaction: Transaction(), environment: c.env)
        let n = onMainActor { v.makeNSViewController(context: ctx) }
        return Rep(co, n, n.view) { o, c in onMainActor { T.dismantleNSViewController(o, coordinator: c) } }
    }
    let ctx = T.Context(coordinator: h.coordinator, transaction: Transaction(), environment: c.env), o = h.object
    onMainActor { v.updateNSViewController(o, context: ctx) }
    return [RealNode(h.view) { p in onMainActor { v.sizeThatFits(p, nsViewController: o, context: ctx) } }]
}

// MARK: hosting

extension Host {
    var nsView: NSView { Unmanaged<NSView>.fromOpaque(view).takeUnretainedValue() }
    var window: NSWindow? { nsView.window }
    func titled(_ t: String) { after.append { [weak self] in if let w = self?.window, w.title.s != t { w.title = ns(t) } } }
}
public struct NSHostingSizingOptions: OptionSet, Sendable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }
    public static let minSize = NSHostingSizingOptions(rawValue: 1), intrinsicContentSize = NSHostingSizingOptions(rawValue: 2), maxSize = NSHostingSizingOptions(rawValue: 4)
    public static let preferredContentSize = NSHostingSizingOptions(rawValue: 8), standardBounds: NSHostingSizingOptions = [.minSize, .intrinsicContentSize, .maxSize]
}
/// Asks Auto Layout again when the content wants another size.
final class SizeWatch { var last: Sz?; func changed(_ s: Sz) -> Bool { let l = last; last = s; return l.map { abs($0.w - s.w) > 0.5 || abs($0.h - s.h) > 0.5 } ?? true } }

open class NSHostingView<Content: View>: NSView {
    var host: Host!
    let watch = SizeWatch()
    public var rootView: Content { didSet { host?.invalidate() } }
    open var sizingOptions: NSHostingSizingOptions = .standardBounds { didSet { invalidateIntrinsicContentSize() } }
    public var safeAreaRegions: SafeAreaRegions = .all
    public required init(rootView: Content) {
        self.rootView = rootView
        super.init(frame: CGRect())
        attach()
    }
    public init?(coder: NSCoder, rootView: Content) {
        self.rootView = rootView
        super.init(coder: coder)
        attach()
    }
    public required dynamic override init?(coder: NSCoder) { fatalError("init(coder:) must be implemented in a subclass and call super.init(coder:, rootView:)") }
    private func attach() {
        host = Host { [unowned self] c in build(self.rootView, c) }
        host.onRender = { [weak self] in
            guard let s = self, s.sizingOptions.contains(.intrinsicContentSize), s.watch.changed(s.host.ideal()) else { return }
            s.invalidateIntrinsicContentSize()
        }
        let v = host.nsView
        v.wmResizing = 18
        v.frame = bounds
        addSubview(v)
        // like on a Mac the view starts with the size of its content
        let i = host.ideal()
        if frame.size.width.native == 0, frame.size.height.native == 0 { frame = CGRect(R(w: i.w, h: i.h)); v.frame = bounds }
    }
    open override var intrinsicContentSize: CGSize {
        guard let h = host, sizingOptions.contains(.intrinsicContentSize) else { return CGSize(Sz(w: -1, h: -1)) }
        return CGSize(h.ideal())
    }
    open override var fittingSize: CGSize { CGSize(host?.ideal() ?? Sz()) }
}
open class NSHostingController<Content: View>: NSViewController {
    var host: Host!
    let watch = SizeWatch()
    public var rootView: Content { didSet { host?.invalidate() } }
    open var sizingOptions: NSHostingSizingOptions = [.preferredContentSize, .minSize, .maxSize]
    public var safeAreaRegions: SafeAreaRegions = .all
    public init(rootView: Content) {
        self.rootView = rootView
        super.init(nibName: nil, bundle: nil)
    }
    public init?(coder: NSCoder, rootView: Content) {
        self.rootView = rootView
        super.init(coder: coder)
    }
    public required dynamic override init?(coder: NSCoder) { fatalError("init(coder:) must be implemented in a subclass and call super.init(coder:, rootView:)") }
    open override func loadView() {
        host = Host { [unowned self] c in build(self.rootView, c) }
        let i = host.ideal()
        host.nsView.frame = CGRect(R(w: i.w, h: i.h))
        self.view = host.nsView
        preferredContentSize = CGSize(i)
        _ = watch.changed(i)
        host.onRender = { [weak self] in
            guard let s = self, s.sizingOptions.contains(.preferredContentSize) else { return }
            let i = s.host.ideal()
            if s.watch.changed(i) { s.preferredContentSize = CGSize(i) }
        }
    }
    open func sizeThatFits(in size: CGSize) -> CGSize {
        _ = view
        return CGSize(host.ideal(Prop(w: size.width.native, h: size.height.native)))
    }
}

/// Pictures of views.
public final class ImageRenderer<Content: View>: ObservableObject {
    public var content: Content { didSet { objectWillChange.send() } }
    public var proposedSize: ProposedViewSize = .unspecified
    public var scale: CGFloat = 1
    public var isOpaque = false
    public var colorMode: ColorRenderingMode = .nonLinear
    public let objectWillChange = PassthroughSubject<Void, Never>()
    public init(content: Content) { self.content = content }
    public var nsImage: NSImage? {
        let h = Host { [content] c in build(content, c) }, p = proposedSize.prop, s = h.ideal(p), k = max(scale.native, 1)
        guard s.w > 0, s.h > 0, s.w < 10_000, s.h < 10_000 else { return nil }
        h.visible = true
        defer { h.hide() }
        return wm_render_image(h.view, s.w, s.h, k).map { Unmanaged<NSImage>.fromOpaque($0).takeRetainedValue() }
    }
    public var cgImage: CGImage? { nsImage.flatMap { wm_image_cg(Unmanaged.passUnretained($0).toOpaque()) }.map { Unmanaged<CGImage>.fromOpaque($0).takeRetainedValue() } }
}
@_silgen_name("wm_image_cg") func wm_image_cg(_ image: UnsafeRawPointer) -> UnsafeMutableRawPointer?

// MARK: property wrappers

@frozen @propertyWrapper public struct StateObject<ObjectType: ObservableObject>: DynamicProperty, InstalledProperty {
    @usableFromInline @frozen enum Storage { case initially(() -> ObjectType), object(ObservedObject<ObjectType>) }
    @usableFromInline var storage: Storage
    public init(wrappedValue thunk: @autoclosure @escaping () -> ObjectType) { storage = .initially(thunk) }
    public var wrappedValue: ObjectType {
        switch storage { case .initially(let f): return f(); case .object(let o): return o.wrappedValue }
    }
    public var projectedValue: ObservedObject<ObjectType>.Wrapper { ObservedObject.Wrapper(root: wrappedValue) }
    mutating func install(_ c: Ctx) {
        let s = storage
        let h = c.host.holder(c.path) { () -> Holder<ObjectType> in
            switch s { case .initially(let f): return Holder(f()); case .object(let o): return Holder(o.wrappedValue) }
        }
        storage = .object(ObservedObject(wrappedValue: h.value))
        SwiftUI.watch(h.value, c.host)
    }
}
@propertyWrapper @dynamicMemberLookup public struct Bindable<Value> {
    public var wrappedValue: Value
    @available(*, unavailable, message: "The wrapped value must be an object that conforms to Observable") public init(wrappedValue: Value) { fatalError() }
    public var projectedValue: Bindable<Value> { self }
}
extension Bindable where Value: AnyObject {
    public subscript<S>(dynamicMember keyPath: ReferenceWritableKeyPath<Value, S>) -> Binding<S> {
        let o = wrappedValue
        return Binding(get: { o[keyPath: keyPath] }, set: { o[keyPath: keyPath] = $0 })
    }
}
extension Bindable where Value: AnyObject, Value: Observable {
    public init(wrappedValue: Value) { self.wrappedValue = wrappedValue }
    public init(_ wrappedValue: Value) { self.wrappedValue = wrappedValue }
    public init(projectedValue: Bindable<Value>) { self = projectedValue }
}
extension Bindable: Sendable where Value: Sendable {}
extension Bindable: Identifiable where Value: Identifiable { public var id: Value.ID { wrappedValue.id } }

@propertyWrapper public struct LazyState<Value>: DynamicProperty, InstalledProperty {
    public enum Storage { case value(Value), thunk(() -> Value) }
    var storage: Storage, location: AnyLocation<Value>?
    public init(wrappedValue thunk: @autoclosure @escaping () -> Value) { storage = .thunk(thunk) }
    var first: Value { switch storage { case .value(let v): return v; case .thunk(let f): return f() } }
    public var wrappedValue: Value { get { location?.get() ?? first } nonmutating set { location?.set(newValue) } }
    public var projectedValue: Binding<Value> { location.map { Binding(location: $0, value: $0.get()) } ?? .constant(first) }
    mutating func install(_ c: Ctx) { let s = self; location = c.host.state(c.path) { Stored(s.first, c.host) } }
}

// MARK: settings

/// Everyone who shows values of UserDefaults.
enum Defaults {
    final class Weak { weak var host: Host?; init(_ h: Host) { host = h } }
    static var hosts: [Int: Weak] = [:]
    static var listening = false
    static func add(_ h: Host) {
        if hosts[h.key]?.host == nil { hosts[h.key] = Weak(h) }
        if !listening {
            listening = true
            _ = NotificationCenter.default.addObserver(forName: Notification.Name(ns("NSUserDefaultsDidChangeNotification")), object: nil, queue: nil) { _ in onMain { changed() } }
        }
    }
    static func changed() { hosts = hosts.filter { $0.value.host != nil }; for h in hosts.values { h.host?.invalidate() } }
}
@usableFromInline final class UserDefaultLocation<Value>: AnyLocation<Value> {
    let key: String, store: UserDefaults?, first: Value, read: (Any) -> Value?, write: (Value) -> Any?
    init(_ k: String, _ s: UserDefaults?, _ f: Value, _ r: @escaping (Any) -> Value?, _ w: @escaping (Value) -> Any?) { key = k; store = s; first = f; read = r; write = w; super.init() }
    var defaults: UserDefaults { store ?? DefaultStore.current ?? .standard }
    override func get() -> Value { defaults.object(forKey: ns(key)).map { $0 as Any }.flatMap(read) ?? first }
    override func set(_ v: Value) { if let o = write(v) { defaults.setObject(o as AnyObject, forKey: ns(key)) } else { defaults.removeObject(forKey: ns(key)) }; Defaults.changed() }
}
enum DefaultStore { static var current: UserDefaults? }
@frozen @propertyWrapper public struct AppStorage<Value>: DynamicProperty, InstalledProperty {
    @usableFromInline var location: UserDefaultLocation<Value>
    init(_ k: String, _ s: UserDefaults?, _ f: Value, _ r: @escaping (Any) -> Value?, _ w: @escaping (Value) -> Any?) { location = UserDefaultLocation(k, s, f, r, w) }
    public var wrappedValue: Value { get { location.get() } nonmutating set { location.set(newValue) } }
    public var projectedValue: Binding<Value> { Binding(location: location, value: location.get()) }
    mutating func install(_ c: Ctx) { Defaults.add(c.host) }
}
private func number(_ a: Any) -> Double? { (a as? Double) ?? (a as? Int).map { Double($0) } ?? (a as? String).flatMap { Double($0) } }
private func truth(_ a: Any) -> Bool? { (a as? Bool) ?? number(a).map { $0 != 0 } ?? (a as? String).map { ["YES", "true", "1", "yes"].contains($0) } }
extension AppStorage {
    public init(wrappedValue: Bool, _ key: String, store: UserDefaults? = nil) where Value == Bool { self.init(key, store, wrappedValue, truth, { $0 }) }
    public init(wrappedValue: Int, _ key: String, store: UserDefaults? = nil) where Value == Int { self.init(key, store, wrappedValue, { number($0).map { Int($0) } }, { $0 }) }
    public init(wrappedValue: Double, _ key: String, store: UserDefaults? = nil) where Value == Double { self.init(key, store, wrappedValue, number, { $0 }) }
    public init(wrappedValue: String, _ key: String, store: UserDefaults? = nil) where Value == String { self.init(key, store, wrappedValue, { $0 as? String }, { $0 }) }
    public init(wrappedValue: URL, _ key: String, store: UserDefaults? = nil) where Value == URL { self.init(key, store, wrappedValue, { ($0 as? String).flatMap { URL(string: $0) } }, { $0.absoluteString }) }
    public init(wrappedValue: Date, _ key: String, store: UserDefaults? = nil) where Value == Date { self.init(key, store, wrappedValue, { $0 as? Date }, { $0 }) }
    public init(wrappedValue: Data, _ key: String, store: UserDefaults? = nil) where Value == Data { self.init(key, store, wrappedValue, { $0 as? Data }, { $0 }) }
    public init(wrappedValue: Value, _ key: String, store: UserDefaults? = nil) where Value: RawRepresentable, Value.RawValue == Int { self.init(key, store, wrappedValue, { number($0).flatMap { Value(rawValue: Int($0)) } }, { $0.rawValue }) }
    public init(wrappedValue: Value, _ key: String, store: UserDefaults? = nil) where Value: RawRepresentable, Value.RawValue == String { self.init(key, store, wrappedValue, { ($0 as? String).flatMap { Value(rawValue: $0) } }, { $0.rawValue }) }
}
extension AppStorage where Value: ExpressibleByNilLiteral {
    public init(_ key: String, store: UserDefaults? = nil) where Value == Bool? { self.init(key, store, nil, { .some(truth($0)) }, { $0 }) }
    public init(_ key: String, store: UserDefaults? = nil) where Value == Int? { self.init(key, store, nil, { .some(number($0).map { Int($0) }) }, { $0 }) }
    public init(_ key: String, store: UserDefaults? = nil) where Value == Double? { self.init(key, store, nil, { .some(number($0)) }, { $0 }) }
    public init(_ key: String, store: UserDefaults? = nil) where Value == String? { self.init(key, store, nil, { .some($0 as? String) }, { $0 }) }
    public init(_ key: String, store: UserDefaults? = nil) where Value == Data? { self.init(key, store, nil, { .some($0 as? Data) }, { $0 }) }
    public init(_ key: String, store: UserDefaults? = nil) where Value == Date? { self.init(key, store, nil, { .some($0 as? Date) }, { $0 }) }
    public init<T: RawRepresentable>(_ key: String, store: UserDefaults? = nil) where Value == T?, T.RawValue == String { self.init(key, store, nil, { .some(($0 as? String).flatMap { T(rawValue: $0) }) }, { $0?.rawValue }) }
    public init<T: RawRepresentable>(_ key: String, store: UserDefaults? = nil) where Value == T?, T.RawValue == Int { self.init(key, store, nil, { .some(number($0).flatMap { T(rawValue: Int($0)) }) }, { $0?.rawValue }) }
}
/// State that a Mac keeps between launches of a scene; here it lives as long as the window.
@frozen @propertyWrapper public struct SceneStorage<Value>: DynamicProperty, InstalledProperty {
    @usableFromInline var first: Value
    @usableFromInline var location: AnyLocation<Value>?
    public init(wrappedValue: Value, _ key: String) { first = wrappedValue }
    public var wrappedValue: Value { get { location?.get() ?? first } nonmutating set { location?.set(newValue) } }
    public var projectedValue: Binding<Value> { location.map { Binding(location: $0, value: $0.get()) } ?? .constant(first) }
    mutating func install(_ c: Ctx) { let f = first; location = c.host.state(c.path) { Stored(f, c.host) } }
}
extension View { public func defaultAppStorage(_ store: UserDefaults) -> some View { DefaultStore.current = store; return modifier(LocalModifier()) } }
