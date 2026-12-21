// Machdock's own SwiftUI: the public names and frozen layouts Mac apps were compiled against,
// with an implementation written from scratch that shows the views through Machdock's AppKit part.
@_exported import Combine
@_exported import CoreGraphics
@_exported import AppKit
@_exported import os_c
import Foundation
import Observation

// MARK: graph types (apps only pass them through their conformances)

public struct _GraphValue<Value> { var dummy: Int = 0; public subscript<U>(keyPath: KeyPath<Value, U>) -> _GraphValue<U> { _GraphValue<U>() } }
public struct _GraphInputs { var dummy: Int = 0 }
public struct _DynamicPropertyBuffer { var dummy: Int = 0 }
public struct _ViewInputs { var dummy: Int = 0 }
public struct _ViewOutputs { var dummy: Int = 0 }
public struct _ViewListInputs { var dummy: Int = 0 }
public struct _ViewListOutputs { var dummy: Int = 0 }
public struct _ViewListCountInputs { var dummy: Int = 0 }

// MARK: View

public protocol View {
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int?
    associatedtype Body: View
    @ViewBuilder var body: Self.Body { get }
}
extension View {
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs { _ViewListOutputs() }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { nil }
}
extension Never: View {
    public typealias Body = Never
    public var body: Never { fatalError() }
}
/// Views shown by Machdock itself have no body.
public protocol _MachdockLeaf {}
extension View where Body == Never {
    public var body: Never { fatalError("body of a built-in view") }
}

@resultBuilder public struct ViewBuilder {
    @_alwaysEmitIntoClient public static func buildBlock() -> EmptyView { EmptyView() }
    @_alwaysEmitIntoClient public static func buildBlock<Content: View>(_ content: Content) -> Content { content }
    @_alwaysEmitIntoClient public static func buildIf<Content: View>(_ content: Content?) -> Content? { content }
    @_alwaysEmitIntoClient public static func buildEither<T: View, F: View>(first: T) -> _ConditionalContent<T, F> { .init(storage: .trueContent(first)) }
    @_alwaysEmitIntoClient public static func buildEither<T: View, F: View>(second: F) -> _ConditionalContent<T, F> { .init(storage: .falseContent(second)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: View, C1: View>(_ c0: C0, _ c1: C1) -> TupleView<(C0, C1)> { .init((c0, c1)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: View, C1: View, C2: View>(_ c0: C0, _ c1: C1, _ c2: C2) -> TupleView<(C0, C1, C2)> { .init((c0, c1, c2)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: View, C1: View, C2: View, C3: View>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3) -> TupleView<(C0, C1, C2, C3)> { .init((c0, c1, c2, c3)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: View, C1: View, C2: View, C3: View, C4: View>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3, _ c4: C4) -> TupleView<(C0, C1, C2, C3, C4)> { .init((c0, c1, c2, c3, c4)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: View, C1: View, C2: View, C3: View, C4: View, C5: View>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3, _ c4: C4, _ c5: C5) -> TupleView<(C0, C1, C2, C3, C4, C5)> { .init((c0, c1, c2, c3, c4, c5)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: View, C1: View, C2: View, C3: View, C4: View, C5: View, C6: View>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3, _ c4: C4, _ c5: C5, _ c6: C6) -> TupleView<(C0, C1, C2, C3, C4, C5, C6)> { .init((c0, c1, c2, c3, c4, c5, c6)) }
}

@frozen public struct _ConditionalContent<TrueContent, FalseContent> {
    @frozen public enum Storage { case trueContent(TrueContent), falseContent(FalseContent) }
    @usableFromInline let storage: Storage
    init(raw: Storage) { storage = raw }
}
extension _ConditionalContent where TrueContent: View, FalseContent: View { @usableFromInline init(storage: Storage) { self.storage = storage } }
extension _ConditionalContent: View where TrueContent: View, FalseContent: View { public typealias Body = Never }
extension _ConditionalContent: Primitive where TrueContent: View, FalseContent: View {
    func nodes(_ c: Ctx) -> [Node] {
        switch storage {
        case .trueContent(let v): return build(v, c.child("T"))
        case .falseContent(let v): return build(v, c.child("F"))
        }
    }
}
extension Optional: View where Wrapped: View { public typealias Body = Never }
extension Optional: Primitive where Wrapped: View {
    func nodes(_ c: Ctx) -> [Node] { self.map { build($0, c.child("?")) } ?? [] }
}

@frozen public struct EmptyView: View, Primitive {
    @inlinable public init() {}
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [] }
}
@frozen public struct TupleView<T>: View, Primitive {
    public var value: T
    @inlinable public init(_ value: T) { self.value = value }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        var out: [Node] = [], i = 0
        for ch in Mirror(reflecting: value).children {
            if let v = ch.value as? any View { out += build(v, c.child(String(i))) }
            i += 1
        }
        return out
    }
}
@frozen public struct Group<Content> {
    @usableFromInline var content: Content
}
extension Group: View where Content: View {
    public typealias Body = Never
    @inlinable public init(@ViewBuilder content: () -> Content) { self.content = content() }
}
extension Group: Primitive where Content: View {
    func nodes(_ c: Ctx) -> [Node] { build(content, c) }
}
@frozen public struct AnyView: View, Primitive {
    var storage: AnyViewStorageBase
    public init<V: View>(_ view: V) { storage = AnyViewStorage(view) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { storage.nodes(c) }
}
@usableFromInline class AnyViewStorageBase { func nodes(_ c: Ctx) -> [Node] { [] } }
final class AnyViewStorage<V: View>: AnyViewStorageBase {
    let view: V
    init(_ v: V) { view = v }
    override func nodes(_ c: Ctx) -> [Node] { build(view, c.child("A\(V.self)")) }
}

// MARK: building

protocol Primitive { func nodes(_ c: Ctx) -> [Node] }

/// Place in the view tree plus the environment there.
struct Ctx {
    var path: String
    var env: EnvironmentValues
    unowned let host: Host
    func child(_ s: String) -> Ctx { Ctx(path: path + "/" + s, env: env, host: host) }
}

func build<V: View>(_ v: V, _ c: Ctx) -> [Node] {
    if let p = v as? Primitive { return p.nodes(c) }
    if let r = v as? any NSViewRepresentable { return representedNodes(r, c) }
    if let r = v as? any NSViewControllerRepresentable { return representedNodes(r, c) }
    if V.Body.self == Never.self { log("SwiftUI: \(V.self) wird noch nicht dargestellt"); return [] }
    var copy = v
    installProperties(&copy, c)
    return build(copy.body, c.child("b"))
}

// Field access of the Swift runtime (libswiftCore), the same entry points Mirror uses.
@_silgen_name("swift_reflectionMirror_recursiveCount")
func _fieldCount(_: Any.Type) -> Int
@_silgen_name("swift_reflectionMirror_recursiveChildOffset")
func _fieldOffset(_: Any.Type, index: Int) -> Int
typealias NameFree = @convention(c) (UnsafePointer<CChar>?) -> Void
struct FieldMeta {
    var name: UnsafePointer<CChar>? = nil
    var freeFunc: NameFree? = nil
    var isStrong = false
    var isVar = false
}
@_silgen_name("swift_reflectionMirror_recursiveChildMetadata")
func _fieldType(_: Any.Type, index: Int, fieldMetadata: UnsafeMutablePointer<FieldMeta>) -> Any.Type

protocol InstalledProperty { mutating func install(_ c: Ctx) }
func installAt<P: InstalledProperty>(_: P.Type, _ p: UnsafeMutableRawPointer, _ c: Ctx) {
    p.assumingMemoryBound(to: P.self).pointee.install(c)
}
func installNested<T>(_: T.Type, _ p: UnsafeMutableRawPointer, _ c: Ctx) {
    installFields(T.self, p, c)
    func go<P: DynamicProperty>(_: P.Type) { p.assumingMemoryBound(to: P.self).pointee.update() }
    if let d = T.self as? any DynamicProperty.Type { go(d) }
}

func installProperties<V>(_ v: inout V, _ c: Ctx) {
    withUnsafeMutableBytes(of: &v) { b in
        if let p = b.baseAddress { installFields(V.self, p, c) }
    }
}
func installFields(_ t: Any.Type, _ base: UnsafeMutableRawPointer, _ c: Ctx) {
    if t is AnyClass { return }
    for i in 0..<_fieldCount(t) {
        var m = FieldMeta()
        let ft = _fieldType(t, index: i, fieldMetadata: &m)
        m.freeFunc?(m.name)
        let at = base + _fieldOffset(t, index: i)
        if let p = ft as? any InstalledProperty.Type { installAt(p, at, c.child(".\(i)")) }
        else if ft is any DynamicProperty.Type { func go<T>(_ x: T.Type) { installNested(x, at, c.child(".\(i)")) }; _openExistential(ft, do: go) }
    }
}

public protocol DynamicProperty {
    static func _makeProperty<V>(in buffer: inout _DynamicPropertyBuffer, container: _GraphValue<V>, fieldOffset: Int, inputs: inout _GraphInputs)
    static var _propertyBehaviors: UInt32 { get }
    static var _propertyStorageSize: Int? { get }
    mutating func update()
}
extension DynamicProperty {
    public static func _makeProperty<V>(in buffer: inout _DynamicPropertyBuffer, container: _GraphValue<V>, fieldOffset: Int, inputs: inout _GraphInputs) {}
    public static var _propertyBehaviors: UInt32 { 0 }
    public static var _propertyStorageSize: Int? { nil }
    public mutating func update() {}
}

// MARK: state

@usableFromInline class AnyTransactionElement {}
@frozen public struct Transaction {
    @usableFromInline var plist: PropertyList
    @inlinable public init() { plist = PropertyList() }
    public init(animation: Animation?) { plist = PropertyList(); self.animation = animation }
    private var info: Info { plist.elements as? Info ?? Info(nil, false) }
    public var animation: Animation? { get { info.animation } set { plist.elements = Info(newValue, info.disables) } }
    public var disablesAnimations: Bool { get { info.disables } set { plist.elements = Info(info.animation, newValue) } }
    public var isContinuous: Bool { get { false } set {} }
    private final class Info: PropertyList.Element {
        let animation: Animation?, disables: Bool
        init(_ a: Animation?, _ d: Bool) { animation = a; disables = d; super.init() }
    }
}
@usableFromInline @frozen struct PropertyList {
    @usableFromInline class Element { init() {} }
    @usableFromInline var elements: Element?
    @inlinable init() { elements = nil }
}

@usableFromInline class AnyLocationBase { init() {} }
@usableFromInline class AnyLocation<Value>: AnyLocationBase {
    func get() -> Value { fatalError() }
    func set(_ v: Value) { fatalError() }
}
final class Stored<Value>: AnyLocation<Value> {
    var value: Value
    weak var host: Host?
    init(_ v: Value, _ h: Host) { value = v; host = h; super.init() }
    override func get() -> Value { value }
    override func set(_ v: Value) { value = v; host?.invalidate() }
}
final class Computed<Value>: AnyLocation<Value> {
    let g: () -> Value, s: (Value) -> Void
    init(_ g: @escaping () -> Value, _ s: @escaping (Value) -> Void) { self.g = g; self.s = s; super.init() }
    override func get() -> Value { g() }
    override func set(_ v: Value) { s(v) }
}

@frozen @propertyWrapper public struct State<Value>: DynamicProperty, InstalledProperty {
    @usableFromInline var _value: Value
    @usableFromInline var _location: AnyLocation<Value>?
    public init(wrappedValue value: Value) { _value = value; _location = nil }
    public init(initialValue value: Value) { _value = value; _location = nil }
    public var wrappedValue: Value {
        get { _location?.get() ?? _value }
        nonmutating set { _location?.set(newValue) }
    }
    public var projectedValue: Binding<Value> {
        guard let l = _location else { return .constant(_value) }
        return Binding(location: l, value: l.get())
    }
    mutating func install(_ c: Ctx) {
        let initial = _value
        _location = c.host.state(c.path) { Stored(initial, c.host) }
    }
}
extension State where Value: ExpressibleByNilLiteral { @inlinable public init() { self.init(wrappedValue: nil) } }

@frozen @propertyWrapper @dynamicMemberLookup public struct Binding<Value>: DynamicProperty {
    public var transaction: Transaction
    @usableFromInline var location: AnyLocation<Value>
    @usableFromInline var _value: Value
    init(location: AnyLocation<Value>, value: Value) { transaction = Transaction(); self.location = location; _value = value }
    public init(get: @escaping () -> Value, set: @escaping (Value) -> Void) { self.init(location: Computed(get, set), value: get()) }
    public static func constant(_ value: Value) -> Binding<Value> { Binding(get: { value }, set: { _ in }) }
    public var wrappedValue: Value {
        get { location.get() }
        nonmutating set { location.set(newValue) }
    }
    public var projectedValue: Binding<Value> { self }
    public init(projectedValue: Binding<Value>) { self = projectedValue }
    public init<V>(_ base: Binding<V>) where Value == V? { self.init(get: { base.wrappedValue }, set: { if let v = $0 { base.wrappedValue = v } }) }
    public init?(_ base: Binding<Value?>) {
        guard let first = base.wrappedValue else { return nil }
        self.init(get: { base.wrappedValue ?? first }, set: { base.wrappedValue = $0 })
    }
    public init<V: Hashable>(_ base: Binding<V>) where Value == AnyHashable { self.init(get: { AnyHashable(base.wrappedValue) }, set: { if let v = $0.base as? V { base.wrappedValue = v } }) }
    public init(get: @escaping () -> Value, set: @escaping (Value, Transaction) -> Void) { self.init(get: get, set: { set($0, Transaction()) }) }
    public func transaction(_ transaction: Transaction) -> Binding<Value> { var b = self; b.transaction = transaction; return b }
    public func animation(_ animation: Animation? = .default) -> Binding<Value> { var b = self; b.transaction.animation = animation; return b }
    public subscript<S>(dynamicMember keyPath: WritableKeyPath<Value, S>) -> Binding<S> {
        let l = location
        return Binding<S>(get: { l.get()[keyPath: keyPath] }, set: { var v = l.get(); v[keyPath: keyPath] = $0; l.set(v) })
    }
}

// MARK: environment

public protocol EnvironmentKey {
    associatedtype Value
    static var defaultValue: Value { get }
    static func _valuesEqual(_ lhs: Value, _ rhs: Value) -> Bool
}
extension EnvironmentKey { public static func _valuesEqual(_ lhs: Value, _ rhs: Value) -> Bool { false } }
extension EnvironmentKey where Value: Equatable { public static func _valuesEqual(_ lhs: Value, _ rhs: Value) -> Bool { lhs == rhs } }

public struct EnvironmentValues: CustomStringConvertible {
    public var description: String { "EnvironmentValues" }
    var values: [ObjectIdentifier: Any] = [:]
    public init() {}
    public subscript<K: EnvironmentKey>(key: K.Type) -> K.Value {
        get { values[ObjectIdentifier(key)] as? K.Value ?? K.defaultValue }
        set { values[ObjectIdentifier(key)] = newValue }
    }
    subscript<T: AnyObject>(object key: TypeKey<T>) -> T? {
        get { values[ObjectIdentifier(T.self)] as? T }
        set { values[ObjectIdentifier(T.self)] = newValue }
    }
}
struct TypeKey<T>: Hashable {}
extension EnvironmentValues {
    subscript<T: AnyObject>(needed key: TypeKey<T>) -> T {
        guard let o = values[ObjectIdentifier(T.self)] as? T else { fatalError("No Observable object of type \(T.self) found. A View.environmentObject(_:) for \(T.self) may be missing.") }
        return o
    }
}
@frozen @propertyWrapper public struct Environment<Value>: DynamicProperty, InstalledProperty {
    @usableFromInline @frozen enum Content { case keyPath(KeyPath<EnvironmentValues, Value>), value(Value) }
    @usableFromInline var content: Content
    @inlinable public init(_ keyPath: KeyPath<EnvironmentValues, Value>) { content = .keyPath(keyPath) }
    public init(_ objectType: Value.Type) where Value: AnyObject, Value: Observable { content = .keyPath(\EnvironmentValues[needed: TypeKey<Value>()]) }
    public init<T: AnyObject & Observable>(_ objectType: T.Type) where Value == T? { content = .keyPath(\EnvironmentValues[object: TypeKey<T>()]) }
    public var wrappedValue: Value {
        switch content {
        case .value(let v): return v
        case .keyPath(let k): return EnvironmentValues()[keyPath: k]
        }
    }
    mutating func install(_ c: Ctx) { if case .keyPath(let k) = content { content = .value(c.env[keyPath: k]) } }
}

extension ObservableObject {
    public static var environmentStore: WritableKeyPath<EnvironmentValues, Self?> { \EnvironmentValues[object: TypeKey<Self>()] }
}
func watch<O: ObservableObject>(_ o: O, _ h: Host) {
    let p = (o.objectWillChange as? ObservableObjectPublisher) ?? _machdockPublisher(of: o)
    h.watch(p)
}

@frozen @propertyWrapper public struct EnvironmentObject<ObjectType: ObservableObject>: DynamicProperty, InstalledProperty {
    @dynamicMemberLookup @frozen public struct Wrapper {
        let root: ObjectType
        public subscript<S>(dynamicMember keyPath: ReferenceWritableKeyPath<ObjectType, S>) -> Binding<S> {
            let r = root
            return Binding(get: { r[keyPath: keyPath] }, set: { r[keyPath: keyPath] = $0 })
        }
    }
    @usableFromInline var _store: ObjectType?
    @usableFromInline var _seed: Int = 0
    public init() { _store = nil }
    public var wrappedValue: ObjectType { @inlinable get { if let s = _store { return s }; error() } }
    public var projectedValue: Wrapper { Wrapper(root: wrappedValue) }
    @usableFromInline func error() -> Never {
        fatalError("No ObservableObject of type \(ObjectType.self) found. A View.environmentObject(_:) for \(ObjectType.self) may be missing.")
    }
    mutating func install(_ c: Ctx) {
        _store = c.env[object: TypeKey<ObjectType>()]
        if let s = _store { SwiftUI.watch(s, c.host) }
    }
}
@frozen @propertyWrapper public struct ObservedObject<ObjectType: ObservableObject>: DynamicProperty, InstalledProperty {
    @dynamicMemberLookup @frozen public struct Wrapper {
        let root: ObjectType
        public subscript<S>(dynamicMember keyPath: ReferenceWritableKeyPath<ObjectType, S>) -> Binding<S> {
            let r = root
            return Binding(get: { r[keyPath: keyPath] }, set: { r[keyPath: keyPath] = $0 })
        }
    }
    @usableFromInline var _seed = 0
    public var wrappedValue: ObjectType
    @inlinable public init(initialValue: ObjectType) { wrappedValue = initialValue }
    @inlinable public init(wrappedValue: ObjectType) { self.wrappedValue = wrappedValue }
    public var projectedValue: Wrapper { Wrapper(root: wrappedValue) }
    mutating func install(_ c: Ctx) { SwiftUI.watch(wrappedValue, c.host) }
}

// MARK: modifiers

public struct _ViewModifier_Content<Modifier> { var content: (Ctx) -> [Node] }
extension _ViewModifier_Content: View, Primitive { public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { content(c) } }
public protocol ViewModifier {
    static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs, body: @escaping (_Graph, _ViewInputs) -> _ViewOutputs) -> _ViewOutputs
    static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs, body: @escaping (_Graph, _ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs
    static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int?
    associatedtype Body: View
    @ViewBuilder func body(content: Self.Content) -> Self.Body
    typealias Content = _ViewModifier_Content<Self>
}
public struct _Graph { var dummy = 0 }
extension ViewModifier {
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs, body: @escaping (_Graph, _ViewInputs) -> _ViewOutputs) -> _ViewOutputs { _ViewOutputs() }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs, body: @escaping (_Graph, _ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs { _ViewListOutputs() }
    public static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int? { nil }
}
extension ViewModifier where Body == Never {
    public func body(content: Content) -> Never { fatalError() }
}
/// Built-in modifiers: change the context, then wrap the nodes of the content.
protocol PrimitiveModifier {
    func context(_ c: inout Ctx)
    func wrap(_ n: [Node], _ c: Ctx) -> [Node]
}
extension PrimitiveModifier {
    func context(_ c: inout Ctx) {}
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { n }
}
@frozen public struct ModifiedContent<Content, Modifier> {
    public var content: Content
    public var modifier: Modifier
    @inlinable public init(content: Content, modifier: Modifier) { self.content = content; self.modifier = modifier }
}
extension ModifiedContent: View where Content: View, Modifier: ViewModifier { public typealias Body = Never }
extension ModifiedContent: Primitive where Content: View, Modifier: ViewModifier {
    func nodes(_ c: Ctx) -> [Node] {
        if let m = modifier as? PrimitiveModifier {
            var inner = c.child("m")
            m.context(&inner)
            return m.wrap(build(content, inner), c)
        }
        if Modifier.Body.self == Never.self { log("SwiftUI: \(Modifier.self) wird noch übergangen"); return build(content, c.child("m")) }
        var m = modifier
        installProperties(&m, c)
        let inner = content
        return build(m.body(content: _ViewModifier_Content(content: { build(inner, $0.child("c")) })), c.child("M"))
    }
}
extension View {
    @inlinable public func modifier<T>(_ modifier: T) -> ModifiedContent<Self, T> { .init(content: self, modifier: modifier) }
}
@frozen public struct _EnvironmentKeyWritingModifier<Value>: ViewModifier, PrimitiveModifier {
    public var keyPath: WritableKeyPath<EnvironmentValues, Value>
    public var value: Value
    @inlinable public init(keyPath: WritableKeyPath<EnvironmentValues, Value>, value: Value) { self.keyPath = keyPath; self.value = value }
    public typealias Body = Never
    func context(_ c: inout Ctx) { c.env[keyPath: keyPath] = value }
}
extension View {
    @inlinable public func environment<V>(_ keyPath: WritableKeyPath<EnvironmentValues, V>, _ value: V) -> some View { modifier(_EnvironmentKeyWritingModifier<V>(keyPath: keyPath, value: value)) }
    @inlinable public func environmentObject<T: ObservableObject>(_ object: T) -> some View { modifier(_EnvironmentKeyWritingModifier<T?>(keyPath: T.environmentStore, value: object)) }
    public func environment<T: AnyObject & Observable>(_ object: T?) -> some View { modifier(_EnvironmentKeyWritingModifier<T?>(keyPath: \EnvironmentValues[object: TypeKey<T>()], value: object)) }
    @inlinable public func foregroundColor(_ color: Color?) -> some View { modifier(_EnvironmentKeyWritingModifier<Color?>(keyPath: \.foregroundColor, value: color)) }
    @inlinable public func font(_ font: Font?) -> some View { modifier(_EnvironmentKeyWritingModifier<Font?>(keyPath: \.font, value: font)) }
}
/// Modifier behind the opaque results (buttonStyle, menuStyle, help …) that apps never name.
struct LocalModifier: ViewModifier, PrimitiveModifier {
    typealias Body = Never
    var change: ((inout EnvironmentValues) -> Void)?
    var wrapper: (([Node], Ctx) -> [Node])?
    func context(_ c: inout Ctx) { change?(&c.env) }
    func wrap(_ n: [Node], _ c: Ctx) -> [Node] { wrapper?(n, c) ?? n }
}
