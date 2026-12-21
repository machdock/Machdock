// Machdock's own Combine, written from scratch against the public API: protocols, subscribers,
// subjects, schedulers and @Published. The operators are in Operators.swift and Many.swift.

@_silgen_name("os_unfair_lock_lock") func lockRaw(_ p: UnsafeMutablePointer<UInt32>)
@_silgen_name("os_unfair_lock_unlock") func unlockRaw(_ p: UnsafeMutablePointer<UInt32>)

/// Short critical sections only; nothing foreign is called while it is held.
final class Lock {
    private let p: UnsafeMutablePointer<UInt32>
    init() {
        p = .allocate(capacity: 1)
        p.initialize(to: 0)
    }
    deinit { p.deallocate() }
    @inline(__always) func with<T>(_ f: () -> T) -> T {
        lockRaw(p)
        defer { unlockRaw(p) }
        return f()
    }
}

// MARK: identity, cancelling

public struct CombineIdentifier: Hashable, CustomStringConvertible {
    let value: UInt
    static let lock = Lock()
    static var last: UInt = 0
    public init() {
        value = CombineIdentifier.lock.with {
            CombineIdentifier.last += 1
            return CombineIdentifier.last
        }
    }
    public init(_ obj: AnyObject) { value = UInt(bitPattern: ObjectIdentifier(obj).hashValue) }
    public var description: String { "0x" + String(value, radix: 16) }
}

public protocol CustomCombineIdentifierConvertible {
    var combineIdentifier: CombineIdentifier { get }
}
extension CustomCombineIdentifierConvertible where Self: AnyObject {
    public var combineIdentifier: CombineIdentifier { CombineIdentifier(self) }
}

public protocol Cancellable {
    func cancel()
}
extension Cancellable {
    public func store<C: RangeReplaceableCollection>(in collection: inout C) where C.Element == AnyCancellable {
        AnyCancellable(self).store(in: &collection)
    }
    public func store(in set: inout Set<AnyCancellable>) { AnyCancellable(self).store(in: &set) }
}

final public class AnyCancellable: Cancellable, Hashable {
    private var action: (() -> Void)?
    private let lock = Lock()
    public init(_ cancel: @escaping () -> Void) { action = cancel }
    public init<C: Cancellable>(_ canceller: C) { action = { canceller.cancel() } }
    deinit { action?() }
    final public func cancel() {
        let f = lock.with { () -> (() -> Void)? in
            let f = action
            action = nil
            return f
        }
        f?()
    }
    final public func hash(into hasher: inout Hasher) { hasher.combine(ObjectIdentifier(self)) }
    public static func == (lhs: AnyCancellable, rhs: AnyCancellable) -> Bool { lhs === rhs }
    final public func store<C: RangeReplaceableCollection>(in collection: inout C) where C.Element == AnyCancellable {
        collection.append(self)
    }
    final public func store(in set: inout Set<AnyCancellable>) { set.insert(self) }
}

// MARK: subscriptions, subscribers

public protocol Subscription: Cancellable, CustomCombineIdentifierConvertible {
    func request(_ demand: Subscribers.Demand)
}

public enum Subscriptions {}
final class EmptySubscription: Subscription {
    static let shared = EmptySubscription()
    func request(_ demand: Subscribers.Demand) {}
    func cancel() {}
}
extension Subscriptions {
    public static var empty: Subscription { EmptySubscription.shared }
}

public enum Subscribers {}
extension Subscribers {
    @frozen public struct Demand: Equatable, Comparable, Hashable, Codable, CustomStringConvertible {
        @usableFromInline internal let rawValue: UInt
        @inline(__always) init(raw: UInt) { rawValue = min(raw, UInt(Int.max) + 1) }
        public static var unlimited: Demand { Demand(raw: UInt(Int.max) + 1) }
        public static var none: Demand { Demand(raw: 0) }
        public static func max(_ value: Int) -> Demand {
            precondition(value >= 0, "demand must not be negative")
            return Demand(raw: UInt(value))
        }
        public var max: Int? { rawValue > UInt(Int.max) ? nil : Int(rawValue) }
        public var description: String { max.map { "max(\($0))" } ?? "unlimited" }

        public static func + (lhs: Demand, rhs: Demand) -> Demand {
            lhs == .unlimited || rhs == .unlimited ? .unlimited : Demand(raw: lhs.rawValue + rhs.rawValue)
        }
        public static func += (lhs: inout Demand, rhs: Demand) { lhs = lhs + rhs }
        public static func + (lhs: Demand, rhs: Int) -> Demand {
            lhs == .unlimited ? lhs : Demand(raw: UInt(Swift.max(0, Int(lhs.rawValue) + rhs)))
        }
        public static func += (lhs: inout Demand, rhs: Int) { lhs = lhs + rhs }
        public static func * (lhs: Demand, rhs: Int) -> Demand {
            if lhs == .unlimited { return lhs }
            let (v, o) = lhs.rawValue.multipliedReportingOverflow(by: UInt(rhs))
            return o ? .unlimited : Demand(raw: v)
        }
        public static func *= (lhs: inout Demand, rhs: Int) { lhs = lhs * rhs }
        public static func - (lhs: Demand, rhs: Demand) -> Demand {
            if lhs == .unlimited { return lhs }
            return rhs.rawValue >= lhs.rawValue ? .none : Demand(raw: lhs.rawValue - rhs.rawValue)
        }
        public static func -= (lhs: inout Demand, rhs: Demand) { lhs = lhs - rhs }
        public static func - (lhs: Demand, rhs: Int) -> Demand {
            lhs == .unlimited ? lhs : Demand(raw: UInt(Swift.max(0, Int(lhs.rawValue) - rhs)))
        }
        public static func -= (lhs: inout Demand, rhs: Int) { lhs = lhs - rhs }

        public static func == (a: Demand, b: Demand) -> Bool { a.rawValue == b.rawValue }
        public static func < (lhs: Demand, rhs: Demand) -> Bool { lhs.rawValue < rhs.rawValue }
        public static func <= (lhs: Demand, rhs: Demand) -> Bool { lhs.rawValue <= rhs.rawValue }
        public static func >= (lhs: Demand, rhs: Demand) -> Bool { lhs.rawValue >= rhs.rawValue }
        public static func > (lhs: Demand, rhs: Demand) -> Bool { lhs.rawValue > rhs.rawValue }
        static func big(_ i: Int) -> UInt { i < 0 ? 0 : UInt(i) }
        public static func > (lhs: Demand, rhs: Int) -> Bool { rhs < 0 || lhs.rawValue > big(rhs) }
        public static func >= (lhs: Demand, rhs: Int) -> Bool { rhs < 0 || lhs.rawValue >= big(rhs) }
        public static func > (lhs: Int, rhs: Demand) -> Bool { lhs >= 0 && big(lhs) > rhs.rawValue }
        public static func >= (lhs: Int, rhs: Demand) -> Bool { lhs >= 0 && big(lhs) >= rhs.rawValue }
        public static func < (lhs: Demand, rhs: Int) -> Bool { rhs > lhs }
        public static func < (lhs: Int, rhs: Demand) -> Bool { rhs > lhs }
        public static func <= (lhs: Demand, rhs: Int) -> Bool { rhs >= lhs }
        public static func <= (lhs: Int, rhs: Demand) -> Bool { rhs >= lhs }
        public static func == (lhs: Demand, rhs: Int) -> Bool { rhs >= 0 && lhs.rawValue == big(rhs) }
        public static func != (lhs: Demand, rhs: Int) -> Bool { !(lhs == rhs) }
        public static func == (lhs: Int, rhs: Demand) -> Bool { rhs == lhs }
        public static func != (lhs: Int, rhs: Demand) -> Bool { !(rhs == lhs) }
    }

    @frozen public enum Completion<Failure: Error> {
        case finished
        case failure(Failure)
    }

    final public class Sink<Input, Failure: Error>: Subscriber, Cancellable, CustomStringConvertible {
        final public let receiveValue: (Input) -> Void
        final public let receiveCompletion: (Subscribers.Completion<Failure>) -> Void
        private let lock = Lock()
        private var link: Subscription?
        private var over = false
        public init(receiveCompletion: @escaping (Subscribers.Completion<Failure>) -> Void, receiveValue: @escaping (Input) -> Void) {
            self.receiveCompletion = receiveCompletion
            self.receiveValue = receiveValue
        }
        final public var description: String { "Sink" }
        final public func receive(subscription: Subscription) {
            let ok = lock.with { () -> Bool in
                if link != nil || over { return false }
                link = subscription
                return true
            }
            if ok { subscription.request(.unlimited) } else { subscription.cancel() }
        }
        final public func receive(_ value: Input) -> Subscribers.Demand {
            if !over { receiveValue(value) }
            return .none
        }
        private func take() -> (Subscription?, Bool) {
            lock.with {
                let r = (link, over)
                link = nil
                over = true
                return r
            }
        }
        final public func receive(completion: Subscribers.Completion<Failure>) {
            if !take().1 { receiveCompletion(completion) }
        }
        final public func cancel() { take().0?.cancel() }
    }

    final public class Assign<Root, Input>: Subscriber, Cancellable, CustomStringConvertible {
        public typealias Failure = Never
        final public private(set) var object: Root?
        final public let keyPath: ReferenceWritableKeyPath<Root, Input>
        private let lock = Lock()
        private var link: Subscription?
        public init(object: Root, keyPath: ReferenceWritableKeyPath<Root, Input>) {
            self.object = object
            self.keyPath = keyPath
        }
        final public var description: String { "Assign" }
        final public func receive(subscription: Subscription) {
            let ok = lock.with { () -> Bool in
                if link != nil || object == nil { return false }
                link = subscription
                return true
            }
            if ok { subscription.request(.unlimited) } else { subscription.cancel() }
        }
        final public func receive(_ value: Input) -> Subscribers.Demand {
            object?[keyPath: keyPath] = value
            return .none
        }
        final public func receive(completion: Subscribers.Completion<Never>) {
            lock.with { link = nil }
            object = nil
        }
        final public func cancel() {
            let l = lock.with { () -> Subscription? in
                let l = link
                link = nil
                return l
            }
            object = nil
            l?.cancel()
        }
    }
}
extension Subscribers.Completion: Equatable where Failure: Equatable {}
extension Subscribers.Completion: Hashable where Failure: Hashable {}
extension Subscribers.Completion {
    func mapError<F: Error>(_ f: (Failure) -> F) -> Subscribers.Completion<F> {
        switch self {
        case .finished: return .finished
        case .failure(let e): return .failure(f(e))
        }
    }
}

public protocol Subscriber<Input, Failure>: CustomCombineIdentifierConvertible {
    associatedtype Input
    associatedtype Failure: Error
    func receive(subscription: Subscription)
    func receive(_ input: Input) -> Subscribers.Demand
    func receive(completion: Subscribers.Completion<Failure>)
}
extension Subscriber where Input == Void {
    public func receive() -> Subscribers.Demand { receive(()) }
}

@usableFromInline class AnySubscriberBase<Input, Failure: Error>: Subscriber {
    @usableFromInline init() {}
    @usableFromInline func receive(subscription: Subscription) { fatalError() }
    @usableFromInline func receive(_ input: Input) -> Subscribers.Demand { fatalError() }
    @usableFromInline func receive(completion: Subscribers.Completion<Failure>) { fatalError() }
}
@usableFromInline final class AnySubscriberBox<Base: Subscriber>: AnySubscriberBase<Base.Input, Base.Failure> {
    @usableFromInline let base: Base
    @usableFromInline init(_ base: Base) { self.base = base }
    @usableFromInline override func receive(subscription: Subscription) { base.receive(subscription: subscription) }
    @usableFromInline override func receive(_ input: Base.Input) -> Subscribers.Demand { base.receive(input) }
    @usableFromInline override func receive(completion: Subscribers.Completion<Base.Failure>) { base.receive(completion: completion) }
}
final class ClosureSubscriber<Input, Failure: Error>: Subscriber {
    let s: ((Subscription) -> Void)?, v: ((Input) -> Subscribers.Demand)?, c: ((Subscribers.Completion<Failure>) -> Void)?
    init(_ s: ((Subscription) -> Void)?, _ v: ((Input) -> Subscribers.Demand)?, _ c: ((Subscribers.Completion<Failure>) -> Void)?) {
        (self.s, self.v, self.c) = (s, v, c)
    }
    func receive(subscription: Subscription) { s?(subscription) }
    func receive(_ input: Input) -> Subscribers.Demand { v?(input) ?? .none }
    func receive(completion: Subscribers.Completion<Failure>) { c?(completion) }
}
/// Hands what a subscriber gets to a subject.
final class SubjectSubscriber<S: Subject>: Subscriber {
    let subject: S
    init(_ s: S) { subject = s }
    func receive(subscription: Subscription) { subject.send(subscription: subscription) }
    func receive(_ input: S.Output) -> Subscribers.Demand {
        subject.send(input)
        return .none
    }
    func receive(completion: Subscribers.Completion<S.Failure>) { subject.send(completion: completion) }
}

@frozen public struct AnySubscriber<Input, Failure: Error>: Subscriber, CustomStringConvertible, CustomReflectable, CustomPlaygroundDisplayConvertible {
    @usableFromInline internal let box: AnySubscriberBase<Input, Failure>
    @usableFromInline internal let descriptionThunk: () -> String
    @usableFromInline internal let customMirrorThunk: () -> Mirror
    @usableFromInline internal let playgroundDescriptionThunk: () -> Any
    public let combineIdentifier: CombineIdentifier
    public var description: String { descriptionThunk() }
    public var customMirror: Mirror { customMirrorThunk() }
    public var playgroundDescription: Any { playgroundDescriptionThunk() }

    public init<S: Subscriber>(_ s: S) where Input == S.Input, Failure == S.Failure {
        box = AnySubscriberBox(s)
        descriptionThunk = { String(describing: s) }
        customMirrorThunk = { Mirror(reflecting: s) }
        playgroundDescriptionThunk = { s }
        combineIdentifier = s.combineIdentifier
    }
    public init<S: Subject>(_ s: S) where Input == S.Output, Failure == S.Failure {
        self.init(SubjectSubscriber(s))
    }
    public init(receiveSubscription: ((Subscription) -> Void)? = nil, receiveValue: ((Input) -> Subscribers.Demand)? = nil, receiveCompletion: ((Subscribers.Completion<Failure>) -> Void)? = nil) {
        self.init(ClosureSubscriber(receiveSubscription, receiveValue, receiveCompletion))
    }
    public func receive(subscription: Subscription) { box.receive(subscription: subscription) }
    public func receive(_ value: Input) -> Subscribers.Demand { box.receive(value) }
    public func receive(completion: Subscribers.Completion<Failure>) { box.receive(completion: completion) }
}

// MARK: publishers

public protocol Publisher<Output, Failure> {
    associatedtype Output
    associatedtype Failure: Error
    func receive<S: Subscriber>(subscriber: S) where Self.Failure == S.Failure, Self.Output == S.Input
}
extension Publisher {
    public func subscribe<S: Subscriber>(_ subscriber: S) where Failure == S.Failure, Output == S.Input {
        receive(subscriber: subscriber)
    }
    public func subscribe<S: Subject>(_ subject: S) -> AnyCancellable where Failure == S.Failure, Output == S.Output {
        let k = Subscribers.Sink<Output, Failure>(receiveCompletion: { subject.send(completion: $0) }, receiveValue: { subject.send($0) })
        receive(subscriber: k)
        return AnyCancellable(k)
    }
    public func eraseToAnyPublisher() -> AnyPublisher<Output, Failure> { AnyPublisher(self) }
    public func sink(receiveCompletion: @escaping (Subscribers.Completion<Failure>) -> Void, receiveValue: @escaping (Output) -> Void) -> AnyCancellable {
        let k = Subscribers.Sink<Output, Failure>(receiveCompletion: receiveCompletion, receiveValue: receiveValue)
        receive(subscriber: k)
        return AnyCancellable(k)
    }
}
extension Publisher where Failure == Never {
    public func sink(receiveValue: @escaping (Output) -> Void) -> AnyCancellable {
        sink(receiveCompletion: { _ in }, receiveValue: receiveValue)
    }
    public func assign<Root>(to keyPath: ReferenceWritableKeyPath<Root, Output>, on object: Root) -> AnyCancellable {
        let k = Subscribers.Assign(object: object, keyPath: keyPath)
        receive(subscriber: k)
        return AnyCancellable(k)
    }
    public func assign(to published: inout Published<Output>.Publisher) {
        let box = published.box
        // the property keeps the subscription; it ends with it
        box.feeds.append(sink { [weak box] v in box?.set(v) })
    }
}

public protocol ConnectablePublisher<Output, Failure>: Publisher {
    func connect() -> Cancellable
}

@usableFromInline class PublisherBoxBase<Output, Failure: Error>: Publisher {
    @usableFromInline init() {}
    @usableFromInline func receive<S: Subscriber>(subscriber: S) where Failure == S.Failure, Output == S.Input { fatalError() }
}
@usableFromInline final class PublisherBox<PublisherType: Publisher>: PublisherBoxBase<PublisherType.Output, PublisherType.Failure> {
    @usableFromInline let base: PublisherType
    @usableFromInline init(_ base: PublisherType) { self.base = base }
    @usableFromInline override func receive<S: Subscriber>(subscriber: S) where PublisherType.Failure == S.Failure, PublisherType.Output == S.Input {
        base.receive(subscriber: subscriber)
    }
}
@frozen public struct AnyPublisher<Output, Failure: Error>: CustomStringConvertible, CustomPlaygroundDisplayConvertible {
    @usableFromInline internal let box: PublisherBoxBase<Output, Failure>
    public init<P: Publisher>(_ publisher: P) where Output == P.Output, Failure == P.Failure {
        if let p = publisher as? AnyPublisher<Output, Failure> { box = p.box } else { box = PublisherBox(publisher) }
    }
    public var description: String { "AnyPublisher" }
    public var playgroundDescription: Any { description }
}
extension AnyPublisher: Publisher {
    public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        box.receive(subscriber: subscriber)
    }
}

// MARK: subjects

public protocol Subject<Output, Failure>: AnyObject, Publisher {
    func send(_ value: Output)
    func send(completion: Subscribers.Completion<Failure>)
    func send(subscription: Subscription)
}
extension Subject where Output == Void {
    public func send() { send(()) }
}

/// The subscribers of a subject, in the order they came.
final class Hub<Output, Failure: Error> {
    final class Conduit: Subscription {
        let deliver: (Output) -> Subscribers.Demand
        let finish: (Subscribers.Completion<Failure>) -> Void
        weak var hub: Hub?
        let owner: AnyObject?
        var demand = Subscribers.Demand.none
        /// Newest value that found no demand yet; only kept for subjects with a current value.
        var waiting: Output?
        var over = false
        init(_ hub: Hub, _ owner: AnyObject?, _ d: @escaping (Output) -> Subscribers.Demand, _ f: @escaping (Subscribers.Completion<Failure>) -> Void) {
            (self.hub, self.owner, deliver, finish) = (hub, owner, d, f)
        }
        func request(_ d: Subscribers.Demand) {
            guard let h = hub else { return }
            let v = h.lock.with { () -> Output? in
                demand += d
                if over || waiting == nil || demand == .none { return nil }
                let v = waiting
                waiting = nil
                demand -= 1
                return v
            }
            if let v = v {
                let more = deliver(v)
                h.lock.with { demand += more }
            }
        }
        func offer(_ v: Output, keep: Bool, _ h: Hub) {
            let go = h.lock.with { () -> Bool in
                if over { return false }
                if demand == .none {
                    if keep { waiting = v }
                    return false
                }
                waiting = nil
                demand -= 1
                return true
            }
            if go {
                let more = deliver(v)
                h.lock.with { demand += more }
            }
        }
        func cancel() {
            guard let h = hub else { return }
            h.lock.with {
                over = true
                h.all.removeAll { $0 === self }
            }
        }
    }
    let lock = Lock()
    var all: [Conduit] = []
    var ups: [Subscription] = []
    var end: Subscribers.Completion<Failure>?

    func add<S: Subscriber>(_ s: S, owner: AnyObject?, current: Output?) where S.Input == Output, S.Failure == Failure {
        let c = Conduit(self, owner, { s.receive($0) }, { s.receive(completion: $0) })
        c.waiting = current
        let done = lock.with { () -> Subscribers.Completion<Failure>? in
            if end == nil { all.append(c) }
            return end
        }
        if let e = done {
            s.receive(subscription: Subscriptions.empty)
            s.receive(completion: e)
        } else {
            s.receive(subscription: c)
        }
    }
    func send(_ v: Output, keep: Bool) {
        let l = lock.with { end == nil ? all : [] }
        for c in l { c.offer(v, keep: keep, self) }
    }
    func finish(_ e: Subscribers.Completion<Failure>) {
        let l = lock.with { () -> [Conduit] in
            if end != nil { return [] }
            end = e
            let l = all
            all = []
            ups = []
            return l
        }
        for c in l where !c.over {
            c.over = true
            c.finish(e)
        }
    }
    func up(_ s: Subscription) {
        lock.with { ups.append(s) }
        s.request(.unlimited)
    }
    deinit { ups.forEach { $0.cancel() } }
}

final public class PassthroughSubject<Output, Failure: Error>: Subject {
    private let hub = Hub<Output, Failure>()
    public init() {}
    final public func send(subscription: Subscription) { hub.up(subscription) }
    final public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        hub.add(subscriber, owner: self, current: nil)
    }
    final public func send(_ input: Output) { hub.send(input, keep: false) }
    final public func send(completion: Subscribers.Completion<Failure>) { hub.finish(completion) }
}

final public class CurrentValueSubject<Output, Failure: Error>: Subject {
    private let hub = Hub<Output, Failure>()
    private var now: Output
    public init(_ value: Output) { now = value }
    final public var value: Output {
        get { hub.lock.with { now } }
        set { send(newValue) }
    }
    final public func send(subscription: Subscription) { hub.up(subscription) }
    final public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        hub.add(subscriber, owner: self, current: value)
    }
    final public func send(_ input: Output) {
        hub.lock.with { if hub.end == nil { now = input } }
        hub.send(input, keep: true)
    }
    final public func send(completion: Subscribers.Completion<Failure>) { hub.finish(completion) }
}

// MARK: observable objects

public protocol ObservableObject: AnyObject {
    associatedtype ObjectWillChangePublisher: Publisher = ObservableObjectPublisher where ObjectWillChangePublisher.Failure == Never
    var objectWillChange: ObjectWillChangePublisher { get }
}

final public class ObservableObjectPublisher: Publisher {
    public typealias Output = Void
    public typealias Failure = Never
    private let hub = Hub<Void, Never>()
    private var listeners: [Int: () -> Void] = [:]
    public init() {}
    final public func receive<S: Subscriber>(subscriber: S) where S.Failure == Never, S.Input == Void {
        hub.add(subscriber, owner: self, current: nil)
    }
    final public func send() {
        let l = hub.lock.with { Array(listeners.values) }
        for f in l { f() }
        hub.send((), keep: false)
    }
    final public func _machdockListen(_ key: Int, _ f: @escaping () -> Void) { hub.lock.with { listeners[key] = f } }
    final public func _machdockForget(_ key: Int) { _ = hub.lock.with { listeners.removeValue(forKey: key) } }
}

/// One publisher per object. Entries hold the object weakly and are swept when they pile up.
final class Entry {
    weak var object: AnyObject?
    let publisher = ObservableObjectPublisher()
    init(_ o: AnyObject) { object = o }
}
let entriesLock = Lock()
var entries: [ObjectIdentifier: Entry] = [:]
var sweepAt = 256

public func _machdockPublisher(of o: AnyObject) -> ObservableObjectPublisher {
    let id = ObjectIdentifier(o)
    var old: [ObjectIdentifier: Entry] = [:] // freed after the lock
    let r: (ObservableObjectPublisher, Bool) = entriesLock.with {
        if let e = entries[id], e.object === o { return (e.publisher, false) }
        old = entries
        if entries.count > sweepAt {
            entries = entries.filter { $0.value.object != nil }
            sweepAt = max(256, entries.count * 2)
        }
        let e = Entry(o)
        entries[id] = e
        return (e.publisher, true)
    }
    old = [:]
    if r.1 { // tell the @Published properties whom to notify
        var m: Mirror? = Mirror(reflecting: o)
        while let x = m {
            for c in x.children { (c.value as? AnyPublished)?.attach(r.0) }
            m = x.superclassMirror
        }
    }
    return r.0
}

extension ObservableObject where ObjectWillChangePublisher == ObservableObjectPublisher {
    public var objectWillChange: ObservableObjectPublisher { _machdockPublisher(of: self) }
}

protocol AnyPublished { func attach(_ p: ObservableObjectPublisher) }

final class PublishedBox<Value> {
    var value: Value
    let hub = Hub<Value, Never>()
    weak var change: ObservableObjectPublisher?
    var feeds: [AnyCancellable] = []
    init(_ v: Value) { value = v }
    func set(_ v: Value) {
        change?.send()
        hub.send(v, keep: true)
        value = v
    }
}

@propertyWrapper public struct Published<Value>: AnyPublished {
    let box: PublishedBox<Value>
    public init(initialValue: Value) { box = PublishedBox(initialValue) }
    public init(wrappedValue: Value) { box = PublishedBox(wrappedValue) }
    func attach(_ p: ObservableObjectPublisher) { if box.change == nil { box.change = p } }

    public struct Publisher: Combine.Publisher {
        public typealias Output = Value
        public typealias Failure = Never
        let box: PublishedBox<Value>
        public func receive<S: Subscriber>(subscriber: S) where Value == S.Input, S.Failure == Never {
            box.hub.add(subscriber, owner: box, current: box.value)
        }
    }
    public var projectedValue: Publisher {
        mutating get { Publisher(box: box) }
        set {
            // `x.$a = other.$b`: take over the other property's values
            let (mine, theirs) = (box, newValue.box)
            if mine !== theirs { mine.feeds.append(newValue.sink { [weak mine] v in mine?.set(v) }) }
        }
    }
    @available(*, unavailable, message: "@Published is only available on properties of classes")
    public var wrappedValue: Value { get { fatalError() } set { fatalError() } }
    public static subscript<EnclosingSelf: AnyObject>(
        _enclosingInstance object: EnclosingSelf,
        wrapped wrappedKeyPath: ReferenceWritableKeyPath<EnclosingSelf, Value>,
        storage storageKeyPath: ReferenceWritableKeyPath<EnclosingSelf, Published<Value>>
    ) -> Value {
        get { object[keyPath: storageKeyPath].box.value }
        set {
            let b = object[keyPath: storageKeyPath].box
            if b.change == nil { b.change = _machdockPublisher(of: object) }
            b.set(newValue)
        }
    }
}

// MARK: schedulers

public protocol SchedulerTimeIntervalConvertible {
    static func seconds(_ s: Int) -> Self
    static func seconds(_ s: Double) -> Self
    static func milliseconds(_ ms: Int) -> Self
    static func microseconds(_ us: Int) -> Self
    static func nanoseconds(_ ns: Int) -> Self
}

public protocol Scheduler<SchedulerTimeType> {
    associatedtype SchedulerTimeType: Strideable where SchedulerTimeType.Stride: SchedulerTimeIntervalConvertible
    associatedtype SchedulerOptions
    var now: SchedulerTimeType { get }
    var minimumTolerance: SchedulerTimeType.Stride { get }
    func schedule(options: SchedulerOptions?, _ action: @escaping () -> Void)
    func schedule(after date: SchedulerTimeType, tolerance: SchedulerTimeType.Stride, options: SchedulerOptions?, _ action: @escaping () -> Void)
    func schedule(after date: SchedulerTimeType, interval: SchedulerTimeType.Stride, tolerance: SchedulerTimeType.Stride, options: SchedulerOptions?, _ action: @escaping () -> Void) -> Cancellable
}
extension Scheduler {
    public func schedule(after date: SchedulerTimeType, interval: SchedulerTimeType.Stride, _ action: @escaping () -> Void) -> Cancellable {
        schedule(after: date, interval: interval, tolerance: minimumTolerance, options: nil, action)
    }
    public func schedule(after date: SchedulerTimeType, interval: SchedulerTimeType.Stride, tolerance: SchedulerTimeType.Stride, _ action: @escaping () -> Void) -> Cancellable {
        schedule(after: date, interval: interval, tolerance: tolerance, options: nil, action)
    }
    public func schedule(after date: SchedulerTimeType, _ action: @escaping () -> Void) {
        schedule(after: date, tolerance: minimumTolerance, options: nil, action)
    }
    public func schedule(after date: SchedulerTimeType, tolerance: SchedulerTimeType.Stride, _ action: @escaping () -> Void) {
        schedule(after: date, tolerance: tolerance, options: nil, action)
    }
    public func schedule(_ action: @escaping () -> Void) { schedule(options: nil, action) }
}

public struct ImmediateScheduler: Scheduler {
    public struct SchedulerTimeType: Strideable {
        let t: Int
        public func distance(to other: SchedulerTimeType) -> Stride { Stride(other.t - t) }
        public func advanced(by n: Stride) -> SchedulerTimeType { SchedulerTimeType(t: t + n.magnitude) }
        public struct Stride: ExpressibleByFloatLiteral, Comparable, SignedNumeric, Codable, SchedulerTimeIntervalConvertible {
            public var magnitude: Int
            public init(_ value: Int) { magnitude = value }
            public init(integerLiteral value: Int) { magnitude = value }
            public init(floatLiteral value: Double) { magnitude = Int(value) }
            public init?<T: BinaryInteger>(exactly source: T) {
                guard let v = Int(exactly: source) else { return nil }
                magnitude = v
            }
            public static func < (lhs: Stride, rhs: Stride) -> Bool { lhs.magnitude < rhs.magnitude }
            public static func * (lhs: Stride, rhs: Stride) -> Stride { Stride(lhs.magnitude * rhs.magnitude) }
            public static func + (lhs: Stride, rhs: Stride) -> Stride { Stride(lhs.magnitude + rhs.magnitude) }
            public static func - (lhs: Stride, rhs: Stride) -> Stride { Stride(lhs.magnitude - rhs.magnitude) }
            public static func -= (lhs: inout Stride, rhs: Stride) { lhs = lhs - rhs }
            public static func *= (lhs: inout Stride, rhs: Stride) { lhs = lhs * rhs }
            public static func += (lhs: inout Stride, rhs: Stride) { lhs = lhs + rhs }
            public static func seconds(_ s: Int) -> Stride { 0 }
            public static func seconds(_ s: Double) -> Stride { 0 }
            public static func milliseconds(_ ms: Int) -> Stride { 0 }
            public static func microseconds(_ us: Int) -> Stride { 0 }
            public static func nanoseconds(_ ns: Int) -> Stride { 0 }
        }
    }
    public typealias SchedulerOptions = Never
    public static let shared = ImmediateScheduler()
    public var now: SchedulerTimeType { SchedulerTimeType(t: 0) }
    public var minimumTolerance: SchedulerTimeType.Stride { 0 }
    public func schedule(options: Never?, _ action: @escaping () -> Void) { action() }
    public func schedule(after date: SchedulerTimeType, tolerance: SchedulerTimeType.Stride, options: Never?, _ action: @escaping () -> Void) { action() }
    public func schedule(after date: SchedulerTimeType, interval: SchedulerTimeType.Stride, tolerance: SchedulerTimeType.Stride, options: Never?, _ action: @escaping () -> Void) -> Cancellable {
        action()
        return AnyCancellable {}
    }
}

// MARK: coding

public protocol TopLevelDecoder<Input> {
    associatedtype Input
    func decode<T: Decodable>(_ type: T.Type, from: Input) throws -> T
}
public protocol TopLevelEncoder<Output> {
    associatedtype Output
    func encode<T: Encodable>(_ value: T) throws -> Output
}
