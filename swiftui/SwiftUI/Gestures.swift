// Mouse gestures, keys, keyboard focus.
import Foundation

// MARK: gestures

public struct _GestureInputs { var dummy = 0 }
public struct _GestureOutputs<Value> { var dummy = 0 }
public protocol Gesture<Value> {
    associatedtype Value
    static func _makeGesture(gesture: _GraphValue<Self>, inputs: _GestureInputs) -> _GestureOutputs<Value>
    associatedtype Body: Gesture
    var body: Body { get }
}
extension Never: Gesture { public typealias Value = Never }
extension Gesture { public static func _makeGesture(gesture: _GraphValue<Self>, inputs: _GestureInputs) -> _GestureOutputs<Value> { _GestureOutputs() } }
extension Gesture where Body == Never { public var body: Never { fatalError() } }

/// A pointer event, in canvas coordinates.
struct Point { var start: (Double, Double), at: (Double, Double), clicks: Int, time: Double }
/// What a gesture does with the pointer. `up` tells whether the event was used.
struct Sink {
    var down: (Point, R, Host) -> Void = { _, _, _ in }
    var drag: (Point, R, Host) -> Void = { _, _, _ in }
    var up: (Point, R, Host) -> Bool = { _, _, _ in false }
    func and(_ o: Sink) -> Sink {
        Sink(down: { down($0, $1, $2); o.down($0, $1, $2) }, drag: { drag($0, $1, $2); o.drag($0, $1, $2) }, up: { let a = up($0, $1, $2), b = o.up($0, $1, $2); return a || b })
    }
}
protocol Sinking { func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink }
func sink<G: Gesture>(_ g: G, _ c: Ctx, _ changed: @escaping (Any) -> Void = { _ in }, _ ended: @escaping (Any) -> Void = { _ in }) -> Sink {
    if let s = g as? Sinking { return s.sink(c, changed, ended) }
    if G.Body.self == Never.self { log("SwiftUI: Geste \(G.self) wird noch übergangen"); return Sink() }
    var copy = g
    installProperties(&copy, c)
    return sink(copy.body, c.child("g"), changed, ended)
}

public struct TapGesture: Gesture, Sinking {
    public var count: Int
    public init(count: Int = 1) { self.count = count }
    public typealias Value = Void
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let n = count
        return Sink(up: { p, _, _ in
            guard p.clicks >= n, p.clicks % n == 0, abs(p.at.0 - p.start.0) < 6, abs(p.at.1 - p.start.1) < 6 else { return false }
            ended(())
            return true
        })
    }
}
public struct SpatialTapGesture: Gesture, Sinking {
    public struct Value: Equatable { public var location: CGPoint }
    public var count: Int, coordinateSpace: CoordinateSpace
    public init(count: Int = 1, coordinateSpace: CoordinateSpace = .local) { self.count = count; self.coordinateSpace = coordinateSpace }
    public init(count: Int = 1, coordinateSpace: some CoordinateSpaceProtocol = .local) { self.init(count: count, coordinateSpace: coordinateSpace.coordinateSpace) }
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let n = count, s = coordinateSpace
        return Sink(up: { p, r, h in
            guard p.clicks >= n, p.clicks % n == 0 else { return false }
            let q = h.seen(R(x: p.at.0, y: p.at.1), s, r)
            ended(Value(location: CGPoint(q.x, q.y)))
            return true
        })
    }
}
public struct LongPressGesture: Gesture, Sinking {
    public var minimumDuration: Double, maximumDistance: CGFloat
    public init(minimumDuration: Double = 0.5, maximumDistance: CGFloat = 10) { self.minimumDuration = minimumDuration; self.maximumDistance = maximumDistance }
    public typealias Value = Bool
    public typealias Body = Never
    final class Wait { var n = 0; var fired = false }
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let w = c.host.holder(c.path + "/press") { Wait() }, after = minimumDuration, far = maximumDistance.native
        return Sink(down: { _, _, _ in
            w.n += 1; w.fired = false
            let n = w.n
            changed(true)
            onMain(after: after) { if w.n == n { w.fired = true; ended(true) } }
        }, drag: { p, _, _ in if abs(p.at.0 - p.start.0) > far || abs(p.at.1 - p.start.1) > far { w.n += 1 } }, up: { _, _, _ in w.n += 1; return w.fired })
    }
}
public struct DragGesture: Gesture, Sinking {
    public struct Value: Equatable, Sendable {
        public var time: Date, location: CGPoint, startLocation: CGPoint
        public var translation: CGSize { CGSize(Sz(w: location.x.native - startLocation.x.native, h: location.y.native - startLocation.y.native)) }
        public var predictedEndLocation: CGPoint { location }
        public var predictedEndTranslation: CGSize { translation }
        public var velocity: CGSize { CGSize() }
        public static func == (a: Value, b: Value) -> Bool { a.location == b.location && a.startLocation == b.startLocation }
    }
    public var minimumDistance: CGFloat, coordinateSpace: CoordinateSpace
    public init(minimumDistance: CGFloat = 10, coordinateSpace: CoordinateSpace = .local) { self.minimumDistance = minimumDistance; self.coordinateSpace = coordinateSpace }
    public init<S: CoordinateSpaceProtocol>(minimumDistance: CGFloat = 10, coordinateSpace: S) { self.init(minimumDistance: minimumDistance, coordinateSpace: coordinateSpace.coordinateSpace) }
    public typealias Body = Never
    final class On { var on = false }
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let o = c.host.holder(c.path + "/drag") { On() }, least = minimumDistance.native, s = coordinateSpace
        func value(_ p: Point, _ r: R, _ h: Host) -> Value {
            let a = h.seen(R(x: p.at.0, y: p.at.1), s, r), b = h.seen(R(x: p.start.0, y: p.start.1), s, r)
            return Value(time: Date(), location: CGPoint(a.x, a.y), startLocation: CGPoint(b.x, b.y))
        }
        func go(_ p: Point, _ r: R, _ h: Host) {
            let dx = p.at.0 - p.start.0, dy = p.at.1 - p.start.1
            if !o.on, dx * dx + dy * dy < least * least { return }
            o.on = true
            changed(value(p, r, h))
        }
        return Sink(down: { p, r, h in o.on = false; if least <= 0 { go(p, r, h) } }, drag: go, up: { p, r, h in
            guard o.on else { return false }
            o.on = false
            ended(value(p, r, h))
            return true
        })
    }
}
public struct MagnificationGesture: Gesture, Sinking {
    public var minimumScaleDelta: CGFloat
    public init(minimumScaleDelta: CGFloat = 0.01) { self.minimumScaleDelta = minimumScaleDelta }
    public typealias Value = CGFloat
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink { Sink() }
}
public struct MagnifyGesture: Gesture, Sinking {
    public struct Value: Equatable, Sendable { public var time: Date, magnification: CGFloat, velocity: CGFloat, startAnchor: UnitPoint, startLocation: CGPoint }
    public var minimumScaleDelta: CGFloat
    public init(minimumScaleDelta: CGFloat = 0.01) { self.minimumScaleDelta = minimumScaleDelta }
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink { Sink() }
}
public struct AnyGesture<Value>: Gesture, Sinking {
    let make: (Ctx, @escaping (Any) -> Void, @escaping (Any) -> Void) -> Sink
    public init<T: Gesture>(_ gesture: T) where T.Value == Value { make = { SwiftUI.sink(gesture, $0, $1, $2) } }
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink { make(c, changed, ended) }
}
public struct _EndedGesture<Content: Gesture>: Gesture, Sinking {
    var content: Content, action: (Content.Value) -> Void
    public typealias Value = Content.Value
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let a = action
        return SwiftUI.sink(content, c.child("e"), changed) { if let v = $0 as? Content.Value { a(v) }; ended($0) }
    }
}
public struct _ChangedGesture<Content: Gesture>: Gesture, Sinking where Content.Value: Equatable {
    var content: Content, action: (Content.Value) -> Void
    public typealias Value = Content.Value
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let a = action
        return SwiftUI.sink(content, c.child("c"), { if let v = $0 as? Content.Value { a(v) }; changed($0) }, ended)
    }
}
@frozen public struct _MapGesture<Content: Gesture, Value>: Gesture, Sinking {
    var content: Content, body_: (Content.Value) -> Value
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let f = body_
        return SwiftUI.sink(content, c.child("m"), { if let v = $0 as? Content.Value { changed(f(v)) } }, { if let v = $0 as? Content.Value { ended(f(v)) } })
    }
}
@frozen public struct _ModifiersGesture<Content: Gesture>: Gesture, Sinking {
    @usableFromInline var _content: Content
    @usableFromInline var _modifiers: EventModifiers
    public typealias Value = Content.Value
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let s = SwiftUI.sink(_content, c.child("k"), changed, ended), m = _modifiers
        func on() -> Bool { EventModifiers(flags: Int(NSEvent.wmModifiers)).isSuperset(of: m) }
        return Sink(down: { if on() { s.down($0, $1, $2) } }, drag: { if on() { s.drag($0, $1, $2) } }, up: { on() && s.up($0, $1, $2) })
    }
}
@frozen public struct SimultaneousGesture<First: Gesture, Second: Gesture>: Gesture, Sinking {
    @frozen public struct Value { public var first: First.Value?, second: Second.Value? }
    public var first: First, second: Second
    @inlinable public init(_ first: First, _ second: Second) { self.first = first; self.second = second }
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        func pair(_ f: @escaping (Any) -> Void, _ one: Bool) -> (Any) -> Void { { f(Value(first: one ? $0 as? First.Value : nil, second: one ? nil : $0 as? Second.Value)) } }
        return SwiftUI.sink(first, c.child("1"), pair(changed, true), pair(ended, true)).and(SwiftUI.sink(second, c.child("2"), pair(changed, false), pair(ended, false)))
    }
}
@frozen public struct ExclusiveGesture<First: Gesture, Second: Gesture>: Gesture, Sinking {
    @frozen public enum Value { case first(First.Value), second(Second.Value) }
    public var first: First, second: Second
    @inlinable public init(_ first: First, _ second: Second) { self.first = first; self.second = second }
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let a = SwiftUI.sink(first, c.child("1"), { if let v = $0 as? First.Value { changed(Value.first(v)) } }, { if let v = $0 as? First.Value { ended(Value.first(v)) } })
        let b = SwiftUI.sink(second, c.child("2"), { if let v = $0 as? Second.Value { changed(Value.second(v)) } }, { if let v = $0 as? Second.Value { ended(Value.second(v)) } })
        return Sink(down: { a.down($0, $1, $2); b.down($0, $1, $2) }, drag: { a.drag($0, $1, $2); b.drag($0, $1, $2) }, up: { a.up($0, $1, $2) || b.up($0, $1, $2) })
    }
}
@frozen public struct SequenceGesture<First: Gesture, Second: Gesture>: Gesture, Sinking {
    @frozen public enum Value { case first(First.Value), second(First.Value, Second.Value?) }
    public var first: First, second: Second
    @inlinable public init(_ first: First, _ second: Second) { self.first = first; self.second = second }
    public typealias Body = Never
    final class Done { var v: First.Value? }
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let d = c.host.holder(c.path + "/seq") { Done() }
        let a = SwiftUI.sink(first, c.child("1"), { if let v = $0 as? First.Value { changed(Value.first(v)) } }, { if let v = $0 as? First.Value { d.v = v; changed(Value.second(v, nil)) } })
        let b = SwiftUI.sink(second, c.child("2"), { if let f = d.v { changed(Value.second(f, $0 as? Second.Value)) } }, { if let f = d.v { ended(Value.second(f, $0 as? Second.Value)) } })
        return Sink(down: { d.v = nil; a.down($0, $1, $2); b.down($0, $1, $2) }, drag: { a.drag($0, $1, $2); b.drag($0, $1, $2) }, up: { let x = a.up($0, $1, $2), y = b.up($0, $1, $2); return x || y })
    }
}
public struct GestureStateGesture<Base: Gesture, State>: Gesture, Sinking {
    public typealias Value = Base.Value
    public var base: Base, state: GestureState<State>, body_: (Value, inout State, inout Transaction) -> Void
    public init(base: Base, state: GestureState<State>, body: @escaping (Value, inout State, inout Transaction) -> Void) { self.base = base; self.state = state; body_ = body }
    public typealias Body = Never
    func sink(_ c: Ctx, _ changed: @escaping (Any) -> Void, _ ended: @escaping (Any) -> Void) -> Sink {
        let s = state, f = body_
        func reset() { s.state._location?.set(s.state._value) }
        let inner = SwiftUI.sink(base, c.child("s"), { if let v = $0 as? Value, let l = s.state._location { var x = l.get(), t = Transaction(); f(v, &x, &t); l.set(x) }; changed($0) }, { ended($0) })
        return Sink(down: inner.down, drag: inner.drag, up: { let r = inner.up($0, $1, $2); reset(); return r })
    }
}
@frozen @propertyWrapper public struct GestureState<Value>: DynamicProperty, InstalledProperty {
    var state: State<Value>
    let reset: (Binding<Value>) -> Void
    public init(wrappedValue: Value) { state = State(wrappedValue: wrappedValue); reset = { _ in } }
    public init(initialValue: Value) { self.init(wrappedValue: initialValue) }
    public init(wrappedValue: Value, resetTransaction: Transaction) { self.init(wrappedValue: wrappedValue) }
    public init(wrappedValue: Value, reset: @escaping (Value, inout Transaction) -> Void) { self.init(wrappedValue: wrappedValue) }
    public var wrappedValue: Value { state.wrappedValue }
    public var projectedValue: GestureState<Value> { self }
    mutating func install(_ c: Ctx) { state.install(c) }
}
extension GestureState where Value: ExpressibleByNilLiteral { public init() { self.init(wrappedValue: nil) } }
extension Gesture {
    public func onEnded(_ action: @escaping (Value) -> Void) -> _EndedGesture<Self> { _EndedGesture(content: self, action: action) }
    public func map<T>(_ body: @escaping (Value) -> T) -> _MapGesture<Self, T> { _MapGesture(content: self, body_: body) }
    public func modifiers(_ modifiers: EventModifiers) -> _ModifiersGesture<Self> { _ModifiersGesture(_content: self, _modifiers: modifiers) }
    public func updating<State>(_ state: GestureState<State>, body: @escaping (Value, inout State, inout Transaction) -> Void) -> GestureStateGesture<Self, State> { GestureStateGesture(base: self, state: state, body: body) }
    @inlinable public func simultaneously<Other: Gesture>(with other: Other) -> SimultaneousGesture<Self, Other> { SimultaneousGesture(self, other) }
    @inlinable public func exclusively<Other: Gesture>(before other: Other) -> ExclusiveGesture<Self, Other> { ExclusiveGesture(self, other) }
    @inlinable public func sequenced<Other: Gesture>(before other: Other) -> SequenceGesture<Self, Other> { SequenceGesture(self, other) }
}
extension Gesture where Value: Equatable { public func onChanged(_ action: @escaping (Value) -> Void) -> _ChangedGesture<Self> { _ChangedGesture(content: self, action: action) } }
@frozen public struct GestureMask: OptionSet, Sendable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }
    public static let none = GestureMask(rawValue: 0), gesture = GestureMask(rawValue: 1), subviews = GestureMask(rawValue: 2), all = GestureMask(rawValue: 3)
}

final class GestureNode: Wrapper {
    let id: String, sink: Sink, above: Bool
    init(_ n: Node, _ id: String, _ s: Sink, above: Bool = false) { self.id = id; sink = s; self.above = above; super.init(n) }
    override func place(_ r: R, _ h: Host) {
        let s = sink
        // the node's own frame belongs to the gesture: events come in canvas coordinates
        h.gestures[id] = (Sink(down: { p, _, h in s.down(p, r, h) }, drag: { p, _, h in s.drag(p, r, h) }, up: { p, _, h in s.up(p, r, h) }), h.gestureStack.last)
        if !above { h.hit(r, id, 4) }
        h.gestureStack.append(id)
        child.place(r, h)
        h.gestureStack.removeLast()
        if above { h.hit(r, id, 4) }
    }
}
extension Host {
    /// 20 down, 21 dragged, 22 up; text = "start x,start y,x,y,clicks".
    func pointer(_ kind: Int32, _ id: String, _ text: String) {
        let p = text.split(separator: ",").map { Double($0) ?? 0 }
        guard p.count >= 5 else { return }
        let q = Point(start: (p[0], p[1]), at: (p[2], p[3]), clicks: Int(p[4]), time: 0)
        var at: String? = id
        while let k = at, let (s, outer) = gestures[k] {
            switch kind {
            case 20: s.down(q, R(), self)
            case 21: s.drag(q, R(), self)
            default: if s.up(q, R(), self) { return }
            }
            at = outer
        }
    }
}
func gestured<G: Gesture>(_ n: [Node], _ c: Ctx, _ g: G, above: Bool = false) -> [Node] {
    let at = c.child("gesture")
    return n.enumerated().map { GestureNode($1, at.path + String($0), sink(g, at), above: above) }
}
extension View {
    public func gesture<T: Gesture>(_ gesture: T, including mask: GestureMask = .all) -> some View { modifier(LocalModifier(wrapper: { mask.contains(.gesture) ? gestured($0, $1, gesture) : $0 })) }
    public func highPriorityGesture<T: Gesture>(_ gesture: T, including mask: GestureMask = .all) -> some View { modifier(LocalModifier(wrapper: { mask.contains(.gesture) ? gestured($0, $1, gesture, above: true) : $0 })) }
    public func simultaneousGesture<T: Gesture>(_ gesture: T, including mask: GestureMask = .all) -> some View { self.gesture(gesture, including: mask) }
    public func onTapGesture(count: Int = 1, perform action: @escaping () -> Void) -> some View { gesture(TapGesture(count: count).onEnded { action() }) }
    public func onTapGesture(count: Int = 1, coordinateSpace: CoordinateSpace = .local, perform action: @escaping (CGPoint) -> Void) -> some View { gesture(SpatialTapGesture(count: count, coordinateSpace: coordinateSpace).onEnded { action($0.location) }) }
    public func onLongPressGesture(minimumDuration: Double = 0.5, maximumDistance: CGFloat = 10, pressing: ((Bool) -> Void)? = nil, perform action: @escaping () -> Void) -> some View { gesture(LongPressGesture(minimumDuration: minimumDuration, maximumDistance: maximumDistance).onEnded { _ in action() }) }
    public func onLongPressGesture(minimumDuration: Double = 0.5, maximumDistance: CGFloat = 10, perform action: @escaping () -> Void, onPressingChanged: ((Bool) -> Void)? = nil) -> some View { gesture(LongPressGesture(minimumDuration: minimumDuration, maximumDistance: maximumDistance).onEnded { _ in action() }) }
    public func onContinuousHover<S: CoordinateSpaceProtocol>(coordinateSpace: S = .local, perform action: @escaping (HoverPhase) -> Void) -> some View {
        modifier(LocalModifier(wrapper: { n, c in n.map { HoverNode($0, c.path + "ch", "") { action($0 ? .active(CGPoint()) : .ended) } } }))
    }
    public func pointerStyle(_ style: PointerStyle?) -> some View { modifier(LocalModifier()) }
}
@frozen public enum HoverPhase: Equatable, Sendable { case active(CGPoint), ended }
public struct PointerStyle: Equatable, Sendable { var n = 0; public static let `default` = Self(), link = Self(n: 1), grabIdle = Self(n: 2), grabActive = Self(n: 3), horizontalText = Self(n: 4), zoomIn = Self(n: 5), zoomOut = Self(n: 6), rectSelection = Self(n: 7), columnResize = Self(n: 8), rowResize = Self(n: 9) }

// MARK: keys

@frozen public struct EventModifiers: OptionSet, Sendable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }
    public static let capsLock = EventModifiers(rawValue: 1), shift = EventModifiers(rawValue: 2), control = EventModifiers(rawValue: 4), option = EventModifiers(rawValue: 8)
    public static let command = EventModifiers(rawValue: 16), numericPad = EventModifiers(rawValue: 32), function = EventModifiers(rawValue: 64), all = EventModifiers(rawValue: 127)
    /// From and to NSEvent.modifierFlags.
    init(flags: Int) { self.init(rawValue: flags >> 16 & 127) }
    var flags: UInt { UInt(rawValue) << 16 }
}
public struct KeyEquivalent: Hashable, Sendable, ExpressibleByExtendedGraphemeClusterLiteral {
    public var character: Character
    public init(_ character: Character) { self.character = character }
    public init(extendedGraphemeClusterLiteral: Character) { character = extendedGraphemeClusterLiteral }
    public typealias ExtendedGraphemeClusterLiteralType = Character
    public typealias UnicodeScalarLiteralType = Character
    public static func == (a: KeyEquivalent, b: KeyEquivalent) -> Bool { a.character == b.character }
    public static let upArrow = Self("\u{f700}"), downArrow = Self("\u{f701}"), leftArrow = Self("\u{f702}"), rightArrow = Self("\u{f703}"), escape = Self("\u{1b}"), delete = Self("\u{8}"), deleteForward = Self("\u{f728}")
    public static let home = Self("\u{f729}"), end = Self("\u{f72b}"), pageUp = Self("\u{f72c}"), pageDown = Self("\u{f72d}"), clear = Self("\u{f739}"), tab = Self("\t"), space = Self(" "), `return` = Self("\r")
}
public struct KeyboardShortcut: Hashable, Sendable {
    public struct Localization: Hashable, Sendable { var n = 0; public static let automatic = Self(), withoutMirroring = Self(n: 1), custom = Self(n: 2) }
    public var key: KeyEquivalent, modifiers: EventModifiers, localization: Localization
    public init(_ key: KeyEquivalent, modifiers: EventModifiers = .command) { self.init(key, modifiers: modifiers, localization: .automatic) }
    public init(_ key: KeyEquivalent, modifiers: EventModifiers = .command, localization: Localization) { self.key = key; self.modifiers = modifiers; self.localization = localization }
    public static let defaultAction = KeyboardShortcut(.return, modifiers: []), cancelAction = KeyboardShortcut(.escape, modifiers: [])
    public static func == (a: KeyboardShortcut, b: KeyboardShortcut) -> Bool { a.key == b.key && a.modifiers == b.modifiers }
    public func hash(into h: inout Hasher) { h.combine(key); h.combine(modifiers.rawValue) }
}
public struct KeyPress: Sendable {
    public struct Phases: OptionSet, Hashable, Sendable {
        public let rawValue: Int
        public init(rawValue: Int) { self.rawValue = rawValue }
        public static let down = Phases(rawValue: 1), `repeat` = Phases(rawValue: 2), up = Phases(rawValue: 4), all = Phases(rawValue: 7)
    }
    public enum Result: Sendable { case handled, ignored }
    public let phase: Phases, key: KeyEquivalent, characters: String, modifiers: EventModifiers
}
struct ShortcutKey: EnvironmentKey { static var defaultValue: KeyboardShortcut? { nil } }
extension EnvironmentValues {
    public internal(set) var keyboardShortcut: KeyboardShortcut? { get { self[ShortcutKey.self] } set { self[ShortcutKey.self] = newValue } }
}
extension Host {
    /// A key no field wanted: `id` = character without modifiers, `text` = "modifier flags,repeated".
    func key(_ id: String, _ text: String) {
        let p = text.split(separator: ",").map { Int($0) ?? 0 }
        guard let ch = id.first, p.count >= 2 else { return }
        let k = KeyPress(phase: p[1] != 0 ? .repeat : .down, key: KeyEquivalent(ch == "\u{7f}" ? "\u{8}" : ch), characters: id, modifiers: EventModifiers(flags: p[0]).subtracting([.numericPad, .function, .capsLock]))
        for f in keys.reversed() where f(k) { wm_key_used(); return }
        for (s, f) in shortcuts.reversed() where s.key.character.lowercased() == ch.lowercased() && s.modifiers.subtracting([.numericPad, .function, .capsLock]) == k.modifiers { wm_key_used(); f(); return }
    }
}
func onKeys(_ f: @escaping (KeyPress) -> Bool) -> LocalModifier { LocalModifier(wrapper: { n, c in c.host.keys.append(f); return n }) }
extension View {
    public func keyboardShortcut(_ key: KeyEquivalent, modifiers: EventModifiers = .command) -> some View { environment(\.keyboardShortcut, KeyboardShortcut(key, modifiers: modifiers)) }
    public func keyboardShortcut(_ key: KeyEquivalent, modifiers: EventModifiers = .command, localization: KeyboardShortcut.Localization) -> some View { environment(\.keyboardShortcut, KeyboardShortcut(key, modifiers: modifiers, localization: localization)) }
    public func keyboardShortcut(_ shortcut: KeyboardShortcut) -> some View { environment(\.keyboardShortcut, shortcut) }
    public func keyboardShortcut(_ shortcut: KeyboardShortcut?) -> some View { environment(\.keyboardShortcut, shortcut) }
    public func onKeyPress(_ key: KeyEquivalent, action: @escaping () -> KeyPress.Result) -> some View { modifier(onKeys { $0.key == key && action() == .handled }) }
    public func onKeyPress(_ key: KeyEquivalent, phases: KeyPress.Phases, action: @escaping (KeyPress) -> KeyPress.Result) -> some View { modifier(onKeys { $0.key == key && phases.contains($0.phase) && action($0) == .handled }) }
    public func onKeyPress(keys: Set<KeyEquivalent>, phases: KeyPress.Phases = [.down, .repeat], action: @escaping (KeyPress) -> KeyPress.Result) -> some View { modifier(onKeys { keys.contains($0.key) && phases.contains($0.phase) && action($0) == .handled }) }
    public func onKeyPress(phases: KeyPress.Phases = [.down, .repeat], action: @escaping (KeyPress) -> KeyPress.Result) -> some View { modifier(onKeys { phases.contains($0.phase) && action($0) == .handled }) }
    public func onExitCommand(perform action: (() -> Void)?) -> some View { modifier(onKeys { if $0.key == .escape, let a = action { a(); return true }; return false }) }
    public func onDeleteCommand(perform action: (() -> Void)?) -> some View { modifier(onKeys { if $0.key == .delete || $0.key == .deleteForward, let a = action { a(); return true }; return false }) }
    public func onMoveCommand(perform action: ((MoveCommandDirection) -> Void)?) -> some View {
        modifier(onKeys {
            let d: MoveCommandDirection
            switch $0.key { case .upArrow: d = .up; case .downArrow: d = .down; case .leftArrow: d = .left; case .rightArrow: d = .right; default: return false }
            guard let a = action else { return false }
            a(d)
            return true
        })
    }
}
public enum MoveCommandDirection: Sendable { case up, down, left, right }

// MARK: focus

@frozen @propertyWrapper public struct FocusState<Value: Hashable>: DynamicProperty, InstalledProperty {
    @frozen @propertyWrapper public struct Binding {
        @usableFromInline var binding: SwiftUI.Binding<Value>
        public var wrappedValue: Value { get { binding.wrappedValue } nonmutating set { binding.wrappedValue = newValue } }
        public var projectedValue: FocusState<Value>.Binding { self }
    }
    @usableFromInline var value: Value
    @usableFromInline var location: AnyLocation<Value>?
    @usableFromInline var resetValue: Value
    public var wrappedValue: Value { get { location?.get() ?? value } nonmutating set { if let l = location, l.get() != newValue { l.set(newValue) } } }
    public var projectedValue: FocusState<Value>.Binding { Binding(binding: location.map { SwiftUI.Binding(location: $0, value: $0.get()) } ?? .constant(value)) }
    public init() where Value == Bool { value = false; resetValue = false }
    public init<T: Hashable>() where Value == T? { value = nil; resetValue = nil }
    mutating func install(_ c: Ctx) { let v = value; location = c.host.state(c.path) { Stored(v, c.host) } }
}
@frozen @propertyWrapper public struct AccessibilityFocusState<Value: Hashable>: DynamicProperty, InstalledProperty {
    @frozen @propertyWrapper public struct Binding {
        var binding: SwiftUI.Binding<Value>
        public var wrappedValue: Value { get { binding.wrappedValue } nonmutating set { binding.wrappedValue = newValue } }
        public var projectedValue: AccessibilityFocusState<Value>.Binding { self }
    }
    @usableFromInline var technologies: AccessibilityTechnologies?
    @usableFromInline var value: Value
    @usableFromInline var location: AnyLocation<Value>?
    @usableFromInline var resetValue: Value
    public var wrappedValue: Value { get { location?.get() ?? value } nonmutating set { if let l = location, l.get() != newValue { l.set(newValue) } } }
    public var projectedValue: AccessibilityFocusState<Value>.Binding { Binding(binding: location.map { SwiftUI.Binding(location: $0, value: $0.get()) } ?? .constant(value)) }
    public init() where Value == Bool { value = false; resetValue = false }
    public init(for technologies: AccessibilityTechnologies) where Value == Bool { self.technologies = technologies; value = false; resetValue = false }
    public init<T: Hashable>() where Value == T? { value = nil; resetValue = nil }
    public init<T: Hashable>(for technologies: AccessibilityTechnologies) where Value == T? { self.technologies = technologies; value = nil; resetValue = nil }
    mutating func install(_ c: Ctx) { let v = value; location = c.host.state(c.path) { Stored(v, c.host) } }
}
public struct AccessibilityTechnologies: SetAlgebra, Sendable {
    var bits: Int
    init(bits: Int) { self.bits = bits }
    public init() { bits = 0 }
    public static var voiceOver: Self { .init(bits: 1) }
    public static var switchControl: Self { .init(bits: 2) }
    public func union(_ o: Self) -> Self { .init(bits: bits | o.bits) }
    public mutating func formUnion(_ o: Self) { bits |= o.bits }
    public func intersection(_ o: Self) -> Self { .init(bits: bits & o.bits) }
    public mutating func formIntersection(_ o: Self) { bits &= o.bits }
    public func symmetricDifference(_ o: Self) -> Self { .init(bits: bits ^ o.bits) }
    public mutating func formSymmetricDifference(_ o: Self) { bits ^= o.bits }
    public func contains(_ m: Self) -> Bool { bits & m.bits == m.bits }
    @discardableResult public mutating func insert(_ m: Self) -> (inserted: Bool, memberAfterInsert: Self) { let had = contains(m); bits |= m.bits; return (!had, m) }
    @discardableResult public mutating func remove(_ m: Self) -> Self? { let had = intersection(m); bits &= ~m.bits; return had.bits == 0 ? nil : had }
    @discardableResult public mutating func update(with m: Self) -> Self? { let had = contains(m); bits |= m.bits; return had ? m : nil }
}
struct LinkKey: EnvironmentKey { static var defaultValue: FocusLink? { nil } }
extension View {
    func linked(_ l: FocusLink) -> some View { modifier(LocalModifier(change: { $0[LinkKey.self] = l })) }
    public func focused<Value: Hashable>(_ binding: FocusState<Value>.Binding, equals value: Value) -> some View {
        linked(FocusLink(get: { binding.wrappedValue == value }, set: { on in if on { binding.wrappedValue = value } else if binding.wrappedValue == value, let none = (Value.self as? any ExpressibleByNilLiteral.Type)?.init(nilLiteral: ()) as? Value { binding.wrappedValue = none } }))
    }
    public func focused(_ condition: FocusState<Bool>.Binding) -> some View { linked(FocusLink(get: { condition.wrappedValue }, set: { condition.wrappedValue = $0 })) }
    public func focusable(_ isFocusable: Bool = true) -> some View { modifier(LocalModifier()) }
    public func focusable(_ isFocusable: Bool = true, onFocusChange: @escaping (Bool) -> Void) -> some View { modifier(LocalModifier()) }
    public func focusEffectDisabled(_ disabled: Bool = true) -> some View { modifier(LocalModifier()) }
    public func defaultFocus<V: Hashable>(_ binding: FocusState<V>.Binding, _ value: V, priority: DefaultFocusEvaluationPriority = .automatic) -> some View { onAppear { binding.wrappedValue = value } }
    public func accessibilityFocused<Value: Hashable>(_ binding: AccessibilityFocusState<Value>.Binding, equals value: Value) -> some View { modifier(LocalModifier()) }
    public func accessibilityFocused(_ condition: AccessibilityFocusState<Bool>.Binding) -> some View { modifier(LocalModifier()) }
}
public struct DefaultFocusEvaluationPriority: Sendable { var n = 0; public static let automatic = Self(), userInitiated = Self(n: 1) }
