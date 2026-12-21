// Publishers with one upstream, and the simple sources. Part of Machdock's own Combine.

public enum Publishers {}

/// One step between an upstream and a subscriber: closures say what happens to values and the end.
final class Stage<Input, Failure: Error, D: Subscriber>: Subscriber, Subscription {
    let down: D
    private let lock = Lock()
    private var up: Subscription?
    private var done = false
    private var value: ((Stage, Input) -> Subscribers.Demand)?
    private var end: ((Stage, Subscribers.Completion<Failure>) -> Void)?
    var firstDemand: ((Stage, Subscribers.Demand) -> Subscribers.Demand)?

    init(_ down: D, value: @escaping (Stage, Input) -> Subscribers.Demand, end: @escaping (Stage, Subscribers.Completion<Failure>) -> Void) {
        (self.down, self.value, self.end) = (down, value, end)
    }
    func receive(subscription: Subscription) {
        let ok = lock.with { () -> Bool in
            if up != nil || done { return false }
            up = subscription
            return true
        }
        if ok { down.receive(subscription: self) } else { subscription.cancel() }
    }
    func receive(_ input: Input) -> Subscribers.Demand {
        guard let f = lock.with({ done ? nil : value }) else { return .none }
        return f(self, input)
    }
    private func close() -> (Subscription?, ((Stage, Subscribers.Completion<Failure>) -> Void)?) {
        var keep: Any? // released after the lock
        let r = lock.with { () -> (Subscription?, ((Stage, Subscribers.Completion<Failure>) -> Void)?) in
            let r = (up, done ? nil : end)
            keep = (value, end) as Any
            (done, up, value, end) = (true, nil, nil, nil)
            return r
        }
        _ = keep
        keep = nil
        return r
    }
    func receive(completion: Subscribers.Completion<Failure>) { close().1?(self, completion) }
    func request(_ demand: Subscribers.Demand) {
        let u = lock.with { up }
        if let f = firstDemand {
            firstDemand = nil
            u?.request(f(self, demand))
        } else {
            u?.request(demand)
        }
    }
    func cancel() { close().0?.cancel() }
    /// Ends early, before the upstream does.
    func stop(_ c: Subscribers.Completion<D.Failure>) -> Subscribers.Demand {
        cancel()
        down.receive(completion: c)
        return .none
    }
}

/// Values sent on as they come in, with demand kept: for everything that answers later, on another
/// scheduler or from several upstreams.
final class Gate<D: Subscriber>: Subscription {
    let down: D
    let lock = Lock()
    private var queue: [D.Input] = []
    private var head = 0
    private var demand = Subscribers.Demand.none
    private var busy = false
    private var end: Subscribers.Completion<D.Failure>?
    private(set) var dead = false
    private var ups: [Int: Subscription] = [:]
    private var key = 0

    init(_ d: D) { down = d }
    /// Keeps `s` for cancelling. The result is its key for `drop`.
    func hold(_ s: Subscription) -> Int? {
        let k = lock.with { () -> Int? in
            if dead { return nil }
            key += 1
            ups[key] = s
            return key
        }
        if k == nil { s.cancel() }
        return k
    }
    func drop(_ k: Int, cancel: Bool = false) {
        let s = lock.with { ups.removeValue(forKey: k) }
        if cancel { s?.cancel() }
    }
    func push(_ v: D.Input) {
        lock.with { if !dead && end == nil { queue.append(v) } }
        drain()
    }
    func finish(_ c: Subscribers.Completion<D.Failure>) {
        lock.with { if end == nil { end = c } }
        drain()
    }
    func request(_ d: Subscribers.Demand) {
        lock.with { demand += d }
        drain()
    }
    func cancel() {
        let l = lock.with { () -> [Subscription] in
            dead = true
            let l = Array(ups.values)
            ups = [:]
            return l
        }
        l.forEach { $0.cancel() }
        _ = lock.with { () -> [D.Input] in // the values are freed after the lock
            let q = queue
            (queue, head) = ([], 0)
            return q
        }
    }
    private enum Next { case value(D.Input), end(Subscribers.Completion<D.Failure>), rest }
    private func drain() {
        if lock.with({ () -> Bool in
            if busy { return true }
            busy = true
            return false
        }) { return }
        while true {
            let n = lock.with { () -> Next in
                if !dead && head < queue.count && demand > .none {
                    let v = queue[head]
                    head += 1
                    if head == queue.count { (queue, head) = ([], 0) }
                    demand -= 1
                    return .value(v)
                }
                if !dead && head >= queue.count, let e = end {
                    dead = true
                    return .end(e)
                }
                busy = false
                return .rest
            }
            switch n {
            case .value(let v):
                let more = down.receive(v)
                lock.with { demand += more }
            case .end(let e):
                let l = lock.with { () -> [Subscription] in
                    let l = Array(ups.values)
                    ups = [:]
                    busy = false
                    return l
                }
                l.forEach { $0.cancel() }
                down.receive(completion: e)
                return
            case .rest: return
            }
        }
    }
}

/// Upstream side of a `Gate`.
final class Feed<Input, Failure: Error>: Subscriber {
    private let begin: (Subscription) -> Void
    private let value: (Input) -> Subscribers.Demand
    private let end: (Subscribers.Completion<Failure>) -> Void
    init(_ b: @escaping (Subscription) -> Void, _ v: @escaping (Input) -> Subscribers.Demand, _ e: @escaping (Subscribers.Completion<Failure>) -> Void) {
        (begin, value, end) = (b, v, e)
    }
    func receive(subscription: Subscription) { begin(subscription) }
    func receive(_ input: Input) -> Subscribers.Demand { value(input) }
    func receive(completion: Subscribers.Completion<Failure>) { end(completion) }
}
extension Publisher {
    /// Subscribes `gate` to this publisher with unlimited demand.
    func feed<D: Subscriber>(_ gate: Gate<D>, _ v: @escaping (Output) -> Void, _ e: @escaping (Subscribers.Completion<Failure>) -> Void) {
        var key: Int?
        receive(subscriber: Feed<Output, Failure>({ s in
            key = gate.hold(s)
            if key != nil { s.request(.unlimited) }
        }, {
            if !gate.dead { v($0) }
            return .none
        }, { c in
            if let k = key { gate.drop(k) }
            if !gate.dead { e(c) }
        }))
    }
    func stage<D: Subscriber>(_ d: D, _ v: @escaping (Stage<Output, Failure, D>, Output) -> Subscribers.Demand) where D.Failure == Failure {
        receive(subscriber: Stage<Output, Failure, D>(d, value: v, end: { $0.down.receive(completion: $1) }))
    }
    func stage<D: Subscriber>(_ d: D, _ v: @escaping (Stage<Output, Failure, D>, Output) -> Subscribers.Demand, _ e: @escaping (Stage<Output, Failure, D>, Subscribers.Completion<Failure>) -> Void) {
        receive(subscriber: Stage<Output, Failure, D>(d, value: v, end: e))
    }
    /// Like `stage` for closures that may throw; the result is sent as an error.
    func tryStage<D: Subscriber>(_ d: D, _ v: @escaping (Stage<Output, Failure, D>, Output) throws -> Subscribers.Demand) where D.Failure == Error {
        stage(d, { s, x in
            do { return try v(s, x) } catch { return s.stop(.failure(error)) }
        }, { s, c in s.down.receive(completion: c.mapError { $0 }) })
    }
    /// Takes everything in, answers once at the end.
    func summary<D: Subscriber>(_ d: D, _ v: @escaping (Output) throws -> Bool, _ result: @escaping () -> D.Input?, _ fail: @escaping (Error) -> D.Failure) {
        let g = Gate(d)
        d.receive(subscription: g)
        feed(g, { x in
            do {
                if try !v(x) {
                    if let r = result() { g.push(r) }
                    g.finish(.finished)
                }
            } catch { g.finish(.failure(fail(error))) }
        }, { c in
            if case .failure(let e) = c { g.finish(.failure(fail(e))) } else {
                if let r = result() { g.push(r) }
                g.finish(.finished)
            }
        })
    }
}

// MARK: sources

public struct Just<Output>: Publisher {
    public typealias Failure = Never
    public let output: Output
    public init(_ output: Output) { self.output = output }
    public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, S.Failure == Never {
        let g = Gate(subscriber)
        g.push(output)
        g.finish(.finished)
        subscriber.receive(subscription: g)
    }
}
extension Just: Equatable where Output: Equatable {}

public struct Empty<Output, Failure: Error>: Publisher, Equatable {
    public let completeImmediately: Bool
    public init(completeImmediately: Bool = true) { self.completeImmediately = completeImmediately }
    public init(completeImmediately: Bool = true, outputType: Output.Type, failureType: Failure.Type) { self.completeImmediately = completeImmediately }
    public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        subscriber.receive(subscription: Subscriptions.empty)
        if completeImmediately { subscriber.receive(completion: .finished) }
    }
    public static func == (lhs: Empty, rhs: Empty) -> Bool { lhs.completeImmediately == rhs.completeImmediately }
}

public struct Fail<Output, Failure: Error>: Publisher {
    public let error: Failure
    public init(error: Failure) { self.error = error }
    public init(outputType: Output.Type, failure: Failure) { error = failure }
    public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        subscriber.receive(subscription: Subscriptions.empty)
        subscriber.receive(completion: .failure(error))
    }
}
extension Fail: Equatable where Failure: Equatable {}

final public class Future<Output, Failure: Error>: Publisher {
    public typealias Promise = (Result<Output, Failure>) -> Void
    private let lock = Lock()
    private var result: Result<Output, Failure>?
    private var waiting: [(Result<Output, Failure>) -> Void] = []
    public init(_ attemptToFulfill: @escaping (@escaping Promise) -> Void) {
        attemptToFulfill { r in
            let l = self.lock.with { () -> [(Result<Output, Failure>) -> Void] in
                if self.result != nil { return [] }
                self.result = r
                let l = self.waiting
                self.waiting = []
                return l
            }
            l.forEach { $0(r) }
        }
    }
    final public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        let g = Gate(subscriber)
        subscriber.receive(subscription: g)
        let f: (Result<Output, Failure>) -> Void = { r in
            switch r {
            case .success(let v):
                g.push(v)
                g.finish(.finished)
            case .failure(let e): g.finish(.failure(e))
            }
        }
        let r = lock.with { () -> Result<Output, Failure>? in
            if result == nil { waiting.append(f) }
            return result
        }
        if let r = r { f(r) }
    }
}

public struct Deferred<DeferredPublisher: Publisher>: Publisher {
    public typealias Output = DeferredPublisher.Output
    public typealias Failure = DeferredPublisher.Failure
    public let createPublisher: () -> DeferredPublisher
    public init(createPublisher: @escaping () -> DeferredPublisher) { self.createPublisher = createPublisher }
    public func receive<S: Subscriber>(subscriber: S) where DeferredPublisher.Failure == S.Failure, DeferredPublisher.Output == S.Input {
        createPublisher().receive(subscriber: subscriber)
    }
}

public struct Record<Output, Failure: Error>: Publisher {
    public let recording: Recording
    public struct Recording {
        public private(set) var output: [Output] = []
        public private(set) var completion: Subscribers.Completion<Failure> = .finished
        public init() {}
        public init(output: [Output], completion: Subscribers.Completion<Failure> = .finished) { (self.output, self.completion) = (output, completion) }
        public mutating func receive(_ input: Output) { output.append(input) }
        public mutating func receive(completion: Subscribers.Completion<Failure>) { self.completion = completion }
    }
    public init(record: (inout Recording) -> Void) {
        var r = Recording()
        record(&r)
        recording = r
    }
    public init(recording: Recording) { self.recording = recording }
    public init(output: [Output], completion: Subscribers.Completion<Failure>) { recording = Recording(output: output, completion: completion) }
    public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Failure == S.Failure {
        let g = Gate(subscriber)
        recording.output.forEach { g.push($0) }
        subscriber.receive(subscription: g)
        g.finish(recording.completion)
    }
}

extension Optional {
    public struct Publisher: Combine.Publisher {
        public typealias Output = Wrapped
        public typealias Failure = Never
        public let output: Wrapped?
        public init(_ output: Wrapped?) { self.output = output }
        public func receive<S: Subscriber>(subscriber: S) where Wrapped == S.Input, S.Failure == Never {
            let g = Gate(subscriber)
            if let o = output { g.push(o) }
            subscriber.receive(subscription: g)
            g.finish(.finished)
        }
    }
    public var publisher: Publisher { Publisher(self) }
}
extension Result {
    public struct Publisher: Combine.Publisher {
        public typealias Output = Success
        public let result: Result
        public init(_ result: Result) { self.result = result }
        public init(_ output: Success) { result = .success(output) }
        public init(_ failure: Failure) { result = .failure(failure) }
        public func receive<S: Subscriber>(subscriber: S) where Success == S.Input, Failure == S.Failure {
            let g = Gate(subscriber)
            subscriber.receive(subscription: g)
            switch result {
            case .success(let v):
                g.push(v)
                g.finish(.finished)
            case .failure(let e): g.finish(.failure(e))
            }
        }
    }
    public var publisher: Publisher { Publisher(self) }
}
extension Sequence {
    public var publisher: Publishers.Sequence<Self, Never> { Publishers.Sequence(sequence: self) }
}

extension Publishers {
    public struct Sequence<Elements: Swift.Sequence, Failure: Error>: Publisher {
        public typealias Output = Elements.Element
        public let sequence: Elements
        public init(sequence: Elements) { self.sequence = sequence }
        final class Walk<S: Subscriber>: Subscription where S.Input == Elements.Element, S.Failure == Failure {
            var down: S?
            var it: Elements.Iterator
            var next: Elements.Element?
            var demand = Subscribers.Demand.none
            var busy = false
            let lock = Lock()
            init(_ e: Elements, _ s: S) {
                it = e.makeIterator()
                down = s
                next = it.next()
            }
            func request(_ d: Subscribers.Demand) {
                if lock.with({ () -> Bool in
                    demand += d
                    if busy { return true }
                    busy = true
                    return false
                }) { return }
                while let s = down, let v = next {
                    if lock.with({ () -> Bool in
                        if demand == .none {
                            busy = false
                            return true
                        }
                        demand -= 1
                        return false
                    }) { return }
                    next = it.next()
                    let more = s.receive(v)
                    lock.with { demand += more }
                }
                if let s = down {
                    down = nil
                    s.receive(completion: .finished)
                }
            }
            func cancel() { down = nil }
        }
        public func receive<S: Subscriber>(subscriber: S) where Failure == S.Failure, Elements.Element == S.Input {
            let w = Walk(sequence, subscriber)
            subscriber.receive(subscription: w)
            if w.next == nil { w.request(.none) }
        }
    }
}
extension Publishers.Sequence: Equatable where Elements: Equatable {
    public static func == (lhs: Publishers.Sequence<Elements, Failure>, rhs: Publishers.Sequence<Elements, Failure>) -> Bool { lhs.sequence == rhs.sequence }
}

// MARK: one upstream, value by value

extension Publishers {
    public struct Map<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let transform: (Upstream.Output) -> Output
        public init(upstream: Upstream, transform: @escaping (Upstream.Output) -> Output) { (self.upstream, self.transform) = (upstream, transform) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Upstream.Failure == S.Failure {
            let f = transform
            upstream.stage(subscriber) { $0.down.receive(f($1)) }
        }
    }
    public struct TryMap<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Error
        public let upstream: Upstream
        public let transform: (Upstream.Output) throws -> Output
        public init(upstream: Upstream, transform: @escaping (Upstream.Output) throws -> Output) { (self.upstream, self.transform) = (upstream, transform) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, S.Failure == Error {
            let f = transform
            upstream.tryStage(subscriber) { $0.down.receive(try f($1)) }
        }
    }
    public struct MapKeyPath<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let keyPath: KeyPath<Upstream.Output, Output>
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Upstream.Failure == S.Failure {
            let k = keyPath
            upstream.stage(subscriber) { $0.down.receive($1[keyPath: k]) }
        }
    }
    public struct MapKeyPath2<Upstream: Publisher, Output0, Output1>: Publisher {
        public typealias Output = (Output0, Output1)
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let keyPath0: KeyPath<Upstream.Output, Output0>
        public let keyPath1: KeyPath<Upstream.Output, Output1>
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == (Output0, Output1) {
            let (a, b) = (keyPath0, keyPath1)
            upstream.stage(subscriber) { $0.down.receive(($1[keyPath: a], $1[keyPath: b])) }
        }
    }
    public struct MapError<Upstream: Publisher, Failure: Error>: Publisher {
        public typealias Output = Upstream.Output
        public let upstream: Upstream
        public let transform: (Upstream.Failure) -> Failure
        public init(upstream: Upstream, _ map: @escaping (Upstream.Failure) -> Failure) { (self.upstream, transform) = (upstream, map) }
        public func receive<S: Subscriber>(subscriber: S) where Failure == S.Failure, Upstream.Output == S.Input {
            let f = transform
            upstream.stage(subscriber, { $0.down.receive($1) }, { $0.down.receive(completion: $1.mapError(f)) })
        }
    }
    public struct SetFailureType<Upstream: Publisher, Failure: Error>: Publisher where Upstream.Failure == Never {
        public typealias Output = Upstream.Output
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where Failure == S.Failure, Upstream.Output == S.Input {
            upstream.stage(subscriber, { $0.down.receive($1) }, { s, _ in s.down.receive(completion: .finished) })
        }
    }
    public struct AssertNoFailure<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Never
        public let upstream: Upstream
        public let prefix: String
        public let file: StaticString
        public let line: UInt
        public init(upstream: Upstream, prefix: String, file: StaticString, line: UInt) { (self.upstream, self.prefix, self.file, self.line) = (upstream, prefix, file, line) }
        public func receive<S: Subscriber>(subscriber: S) where S.Failure == Never, Upstream.Output == S.Input {
            let (p, f, l) = (prefix, file, line)
            upstream.stage(subscriber, { $0.down.receive($1) }, { s, c in
                if case .failure(let e) = c { fatalError("\(p): \(e)", file: f, line: l) }
                s.down.receive(completion: .finished)
            })
        }
    }
    public struct Filter<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let isIncluded: (Upstream.Output) -> Bool
        public init(upstream: Upstream, isIncluded: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.isIncluded) = (upstream, isIncluded) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let f = isIncluded
            upstream.stage(subscriber) { f($1) ? $0.down.receive($1) : .max(1) }
        }
    }
    public struct TryFilter<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Error
        public let upstream: Upstream
        public let isIncluded: (Upstream.Output) throws -> Bool
        public init(upstream: Upstream, isIncluded: @escaping (Upstream.Output) throws -> Bool) { (self.upstream, self.isIncluded) = (upstream, isIncluded) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Output == S.Input, S.Failure == Error {
            let f = isIncluded
            upstream.tryStage(subscriber) { try f($1) ? $0.down.receive($1) : .max(1) }
        }
    }
    public struct CompactMap<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let transform: (Upstream.Output) -> Output?
        public init(upstream: Upstream, transform: @escaping (Upstream.Output) -> Output?) { (self.upstream, self.transform) = (upstream, transform) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Upstream.Failure == S.Failure {
            let f = transform
            upstream.stage(subscriber) { s, v in f(v).map { s.down.receive($0) } ?? .max(1) }
        }
    }
    public struct TryCompactMap<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Error
        public let upstream: Upstream
        public let transform: (Upstream.Output) throws -> Output?
        public init(upstream: Upstream, transform: @escaping (Upstream.Output) throws -> Output?) { (self.upstream, self.transform) = (upstream, transform) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, S.Failure == Error {
            let f = transform
            upstream.tryStage(subscriber) { s, v in try f(v).map { s.down.receive($0) } ?? .max(1) }
        }
    }
    public struct RemoveDuplicates<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output, Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output, Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let f = predicate
            var last: Upstream.Output?
            upstream.stage(subscriber) { s, v in
                if let l = last, f(l, v) { return .max(1) }
                last = v
                return s.down.receive(v)
            }
        }
    }
    public struct Scan<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let initialResult: Output
        public let nextPartialResult: (Output, Upstream.Output) -> Output
        public init(upstream: Upstream, initialResult: Output, nextPartialResult: @escaping (Output, Upstream.Output) -> Output) { (self.upstream, self.initialResult, self.nextPartialResult) = (upstream, initialResult, nextPartialResult) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Upstream.Failure == S.Failure {
            let f = nextPartialResult
            var acc = initialResult
            upstream.stage(subscriber) { s, v in
                acc = f(acc, v)
                return s.down.receive(acc)
            }
        }
    }
    public struct TryScan<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Error
        public let upstream: Upstream
        public let initialResult: Output
        public let nextPartialResult: (Output, Upstream.Output) throws -> Output
        public init(upstream: Upstream, initialResult: Output, nextPartialResult: @escaping (Output, Upstream.Output) throws -> Output) { (self.upstream, self.initialResult, self.nextPartialResult) = (upstream, initialResult, nextPartialResult) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, S.Failure == Error {
            let f = nextPartialResult
            var acc = initialResult
            upstream.tryStage(subscriber) { s, v in
                acc = try f(acc, v)
                return s.down.receive(acc)
            }
        }
    }
    public struct Drop<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let count: Int
        public init(upstream: Upstream, count: Int) { (self.upstream, self.count) = (upstream, count) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            var n = count
            upstream.stage(subscriber) { s, v in
                if n > 0 {
                    n -= 1
                    return .max(1)
                }
                return s.down.receive(v)
            }
        }
    }
    public struct DropWhile<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let f = predicate
            var on = false
            upstream.stage(subscriber) { s, v in
                if !on && f(v) { return .max(1) }
                on = true
                return s.down.receive(v)
            }
        }
    }
    public struct PrefixWhile<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let f = predicate
            upstream.stage(subscriber) { f($1) ? $0.down.receive($1) : $0.stop(.finished) }
        }
    }
    public struct Output<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let range: CountableRange<Int>
        public init(upstream: Upstream, range: CountableRange<Int>) { (self.upstream, self.range) = (upstream, range) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let r = range
            var n = 0
            if r.isEmpty {
                subscriber.receive(subscription: Subscriptions.empty)
                subscriber.receive(completion: .finished)
                return
            }
            upstream.stage(subscriber) { s, v in
                defer { n += 1 }
                if n < r.lowerBound { return .max(1) }
                let d = s.down.receive(v)
                return n + 1 >= r.upperBound ? s.stop(.finished) : d
            }
        }
    }
    public struct First<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            upstream.stage(subscriber) { s, v in
                _ = s.down.receive(v)
                return s.stop(.finished)
            }
        }
    }
    public struct FirstWhere<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let f = predicate
            upstream.stage(subscriber) { s, v in
                if !f(v) { return .max(1) }
                _ = s.down.receive(v)
                return s.stop(.finished)
            }
        }
    }
    public struct ReplaceError<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Never
        public let upstream: Upstream
        public let output: Upstream.Output
        public init(upstream: Upstream, output: Upstream.Output) { (self.upstream, self.output) = (upstream, output) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Output == S.Input, S.Failure == Never {
            let g = Gate(subscriber)
            let o = output
            subscriber.receive(subscription: g)
            upstream.feed(g, { g.push($0) }, { c in
                if case .failure = c { g.push(o) }
                g.finish(.finished)
            })
        }
    }
    public struct ReplaceEmpty<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let output: Upstream.Output
        public init(upstream: Upstream, output: Upstream.Output) { (self.upstream, self.output) = (upstream, output) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let o = output
            var any = false
            subscriber.receive(subscription: g)
            upstream.feed(g, {
                any = true
                g.push($0)
            }, { c in
                if case .finished = c, !any { g.push(o) }
                g.finish(c)
            })
        }
    }
    public struct HandleEvents<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public var receiveSubscription: ((Subscription) -> Void)?
        public var receiveOutput: ((Upstream.Output) -> Void)?
        public var receiveCompletion: ((Subscribers.Completion<Upstream.Failure>) -> Void)?
        public var receiveCancel: (() -> Void)?
        public var receiveRequest: ((Subscribers.Demand) -> Void)?
        public init(upstream: Upstream, receiveSubscription: ((Subscription) -> Void)? = nil, receiveOutput: ((Upstream.Output) -> Void)? = nil, receiveCompletion: ((Subscribers.Completion<Upstream.Failure>) -> Void)? = nil, receiveCancel: (() -> Void)? = nil, receiveRequest: ((Subscribers.Demand) -> Void)?) {
            self.upstream = upstream
            (self.receiveSubscription, self.receiveOutput, self.receiveCompletion) = (receiveSubscription, receiveOutput, receiveCompletion)
            (self.receiveCancel, self.receiveRequest) = (receiveCancel, receiveRequest)
        }
        final class Spy<S: Subscriber>: Subscriber, Subscription where S.Input == Upstream.Output, S.Failure == Upstream.Failure {
            let h: HandleEvents, down: S
            var up: Subscription?
            init(_ h: HandleEvents, _ d: S) { (self.h, down) = (h, d) }
            func receive(subscription: Subscription) {
                up = subscription
                h.receiveSubscription?(subscription)
                down.receive(subscription: self)
            }
            func receive(_ v: Upstream.Output) -> Subscribers.Demand {
                h.receiveOutput?(v)
                let d = down.receive(v)
                if d != .none { h.receiveRequest?(d) }
                return d
            }
            func receive(completion: Subscribers.Completion<Upstream.Failure>) {
                h.receiveCompletion?(completion)
                up = nil
                down.receive(completion: completion)
            }
            func request(_ d: Subscribers.Demand) {
                h.receiveRequest?(d)
                up?.request(d)
            }
            func cancel() {
                h.receiveCancel?()
                let u = up
                up = nil
                u?.cancel()
            }
        }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            upstream.receive(subscriber: Spy(self, subscriber))
        }
    }
    public struct Print<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let prefix: String
        public let upstream: Upstream
        public let stream: TextOutputStream?
        public init(upstream: Upstream, prefix: String, to stream: TextOutputStream? = nil) { (self.upstream, self.prefix, self.stream) = (upstream, prefix, stream) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let p = prefix.isEmpty ? "" : prefix + ": "
            var out = stream
            let say: (String) -> Void = { t in
                if out != nil { out!.write(p + t + "\n") } else { Swift.print(p + t) }
            }
            HandleEvents(upstream: upstream, receiveSubscription: { say("receive subscription: (\($0))") }, receiveOutput: { say("receive value: (\($0))") }, receiveCompletion: {
                if case .failure(let e) = $0 { say("receive error: (\(e))") } else { say("receive finished") }
            }, receiveCancel: { say("receive cancel") }, receiveRequest: { say("request \($0)") }).receive(subscriber: subscriber)
        }
    }
    public struct Breakpoint<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input { upstream.receive(subscriber: subscriber) }
    }
    public struct Encode<Upstream: Publisher, Coder: TopLevelEncoder>: Publisher where Upstream.Output: Encodable {
        public typealias Failure = Error
        public typealias Output = Coder.Output
        public let upstream: Upstream
        let encoder: Coder
        public init(upstream: Upstream, encoder: Coder) { (self.upstream, self.encoder) = (upstream, encoder) }
        public func receive<S: Subscriber>(subscriber: S) where S.Failure == Error, Coder.Output == S.Input {
            let c = encoder
            upstream.tryStage(subscriber) { $0.down.receive(try c.encode($1)) }
        }
    }
    public struct Decode<Upstream: Publisher, Output: Decodable, Coder: TopLevelDecoder>: Publisher where Upstream.Output == Coder.Input {
        public typealias Failure = Error
        public let upstream: Upstream
        let decoder: Coder
        public init(upstream: Upstream, decoder: Coder) { (self.upstream, self.decoder) = (upstream, decoder) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, S.Failure == Error {
            let c = decoder
            upstream.tryStage(subscriber) { $0.down.receive(try c.decode(Output.self, from: $1)) }
        }
    }
    public struct Buffer<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let size: Int
        public let prefetch: PrefetchStrategy
        public let whenFull: BufferingStrategy<Upstream.Failure>
        public init(upstream: Upstream, size: Int, prefetch: PrefetchStrategy, whenFull: BufferingStrategy<Failure>) { (self.upstream, self.size, self.prefetch, self.whenFull) = (upstream, size, prefetch, whenFull) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            subscriber.receive(subscription: g)
            upstream.feed(g, { g.push($0) }, { g.finish($0) })
        }
    }
    public enum PrefetchStrategy: Hashable { case keepFull, byRequest }
    public enum BufferingStrategy<Failure: Error> { case dropNewest, dropOldest, customError(() -> Failure) }
}

// MARK: one upstream, one answer at the end

extension Publishers {
    public struct Collect<Upstream: Publisher>: Publisher {
        public typealias Output = [Upstream.Output]
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == [Upstream.Output] {
            var l: [Upstream.Output] = []
            upstream.summary(subscriber, {
                l.append($0)
                return true
            }, { l }, { $0 as! Upstream.Failure })
        }
    }
    public struct CollectByCount<Upstream: Publisher>: Publisher {
        public typealias Output = [Upstream.Output]
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let count: Int
        public init(upstream: Upstream, count: Int) { (self.upstream, self.count) = (upstream, count) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == [Upstream.Output] {
            let g = Gate(subscriber)
            let n = count
            var l: [Upstream.Output] = []
            subscriber.receive(subscription: g)
            upstream.feed(g, {
                l.append($0)
                if l.count >= n {
                    g.push(l)
                    l = []
                }
            }, {
                if case .finished = $0, !l.isEmpty { g.push(l) }
                g.finish($0)
            })
        }
    }
    public struct Reduce<Upstream: Publisher, Output>: Publisher {
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let initial: Output
        public let nextPartialResult: (Output, Upstream.Output) -> Output
        public init(upstream: Upstream, initial: Output, nextPartialResult: @escaping (Output, Upstream.Output) -> Output) { (self.upstream, self.initial, self.nextPartialResult) = (upstream, initial, nextPartialResult) }
        public func receive<S: Subscriber>(subscriber: S) where Output == S.Input, Upstream.Failure == S.Failure {
            var acc = initial
            let f = nextPartialResult
            upstream.summary(subscriber, {
                acc = f(acc, $0)
                return true
            }, { acc }, { $0 as! Upstream.Failure })
        }
    }
    public struct Count<Upstream: Publisher>: Publisher {
        public typealias Output = Int
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == Int {
            var n = 0
            upstream.summary(subscriber, { _ in
                n += 1
                return true
            }, { n }, { $0 as! Upstream.Failure })
        }
    }
    public struct Last<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            var l: Upstream.Output?
            upstream.summary(subscriber, {
                l = $0
                return true
            }, { l }, { $0 as! Upstream.Failure })
        }
    }
    public struct LastWhere<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            var l: Upstream.Output?
            let f = predicate
            upstream.summary(subscriber, {
                if f($0) { l = $0 }
                return true
            }, { l }, { $0 as! Upstream.Failure })
        }
    }
    public struct IgnoreOutput<Upstream: Publisher>: Publisher {
        public typealias Output = Never
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == Never {
            upstream.summary(subscriber, { _ in true }, { nil }, { $0 as! Upstream.Failure })
        }
    }
    public struct Contains<Upstream: Publisher>: Publisher where Upstream.Output: Equatable {
        public typealias Output = Bool
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let output: Upstream.Output
        public init(upstream: Upstream, output: Upstream.Output) { (self.upstream, self.output) = (upstream, output) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == Bool {
            let o = output
            ContainsWhere(upstream: upstream, predicate: { $0 == o }).receive(subscriber: subscriber)
        }
    }
    public struct ContainsWhere<Upstream: Publisher>: Publisher {
        public typealias Output = Bool
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == Bool {
            let f = predicate
            var hit = false
            upstream.summary(subscriber, {
                hit = f($0)
                return !hit
            }, { hit }, { $0 as! Upstream.Failure })
        }
    }
    public struct AllSatisfy<Upstream: Publisher>: Publisher {
        public typealias Output = Bool
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let predicate: (Upstream.Output) -> Bool
        public init(upstream: Upstream, predicate: @escaping (Upstream.Output) -> Bool) { (self.upstream, self.predicate) = (upstream, predicate) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == Bool {
            let f = predicate
            var ok = true
            upstream.summary(subscriber, {
                ok = f($0)
                return ok
            }, { ok }, { $0 as! Upstream.Failure })
        }
    }
    public struct Comparison<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let areInIncreasingOrder: (Upstream.Output, Upstream.Output) -> Bool
        public init(upstream: Upstream, areInIncreasingOrder: @escaping (Upstream.Output, Upstream.Output) -> Bool) { (self.upstream, self.areInIncreasingOrder) = (upstream, areInIncreasingOrder) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let f = areInIncreasingOrder
            var m: Upstream.Output?
            upstream.summary(subscriber, { v in
                m = m.map { f($0, v) ? v : $0 } ?? v
                return true
            }, { m }, { $0 as! Upstream.Failure })
        }
    }
}

// MARK: time and schedulers

extension Publishers {
    public struct ReceiveOn<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let scheduler: Context
        public let options: Context.SchedulerOptions?
        public init(upstream: Upstream, scheduler: Context, options: Context.SchedulerOptions?) { (self.upstream, self.scheduler, self.options) = (upstream, scheduler, options) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let (c, o) = (scheduler, options)
            subscriber.receive(subscription: g)
            upstream.feed(g, { v in c.schedule(options: o) { g.push(v) } }, { e in c.schedule(options: o) { g.finish(e) } })
        }
    }
    public struct SubscribeOn<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let scheduler: Context
        public let options: Context.SchedulerOptions?
        public init(upstream: Upstream, scheduler: Context, options: Context.SchedulerOptions?) { (self.upstream, self.scheduler, self.options) = (upstream, scheduler, options) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let u = upstream
            scheduler.schedule(options: options) { u.receive(subscriber: subscriber) }
        }
    }
    public struct Delay<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let interval: Context.SchedulerTimeType.Stride
        public let tolerance: Context.SchedulerTimeType.Stride
        public let scheduler: Context
        public let options: Context.SchedulerOptions?
        public init(upstream: Upstream, interval: Context.SchedulerTimeType.Stride, tolerance: Context.SchedulerTimeType.Stride, scheduler: Context, options: Context.SchedulerOptions? = nil) {
            (self.upstream, self.interval, self.tolerance, self.scheduler, self.options) = (upstream, interval, tolerance, scheduler, options)
        }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let (c, o, i, t) = (scheduler, options, interval, tolerance)
            subscriber.receive(subscription: g)
            upstream.feed(g, { v in c.schedule(after: c.now.advanced(by: i), tolerance: t, options: o) { g.push(v) } }, { e in
                if case .failure = e { c.schedule(options: o) { g.finish(e) } } else {
                    c.schedule(after: c.now.advanced(by: i), tolerance: t, options: o) { g.finish(e) }
                }
            })
        }
    }
    public struct Debounce<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let dueTime: Context.SchedulerTimeType.Stride
        public let scheduler: Context
        public let options: Context.SchedulerOptions?
        public init(upstream: Upstream, dueTime: Context.SchedulerTimeType.Stride, scheduler: Context, options: Context.SchedulerOptions?) {
            (self.upstream, self.dueTime, self.scheduler, self.options) = (upstream, dueTime, scheduler, options)
        }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let (c, o, due) = (scheduler, options, dueTime)
            var turn = 0
            var last: Upstream.Output?
            subscriber.receive(subscription: g)
            upstream.feed(g, { v in
                let t = g.lock.with { () -> Int in
                    turn += 1
                    last = v
                    return turn
                }
                c.schedule(after: c.now.advanced(by: due), tolerance: c.minimumTolerance, options: o) {
                    let v = g.lock.with { () -> Upstream.Output? in
                        if t != turn { return nil }
                        let v = last
                        last = nil
                        return v
                    }
                    if let v = v { g.push(v) }
                }
            }, { e in
                let v = g.lock.with { () -> Upstream.Output? in
                    turn += 1
                    return last
                }
                c.schedule(options: o) {
                    if case .finished = e, let v = v { g.push(v) }
                    g.finish(e)
                }
            })
        }
    }
    public struct Throttle<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let interval: Context.SchedulerTimeType.Stride
        public let scheduler: Context
        public let latest: Bool
        public init(upstream: Upstream, interval: Context.SchedulerTimeType.Stride, scheduler: Context, latest: Bool) {
            (self.upstream, self.interval, self.scheduler, self.latest) = (upstream, interval, scheduler, latest)
        }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let (c, i, newest) = (scheduler, interval, latest)
            var free: Context.SchedulerTimeType?
            var waiting: Upstream.Output?
            subscriber.receive(subscription: g)
            upstream.feed(g, { v in
                let now = c.now
                let at = g.lock.with { () -> Context.SchedulerTimeType? in
                    if waiting != nil {
                        if newest { waiting = v }
                        return nil
                    }
                    waiting = v
                    return free.map { $0 > now ? $0 : now } ?? now
                }
                guard let t = at else { return }
                let fire = {
                    let v = g.lock.with { () -> Upstream.Output? in
                        let v = waiting
                        waiting = nil
                        free = c.now.advanced(by: i)
                        return v
                    }
                    if let v = v { g.push(v) }
                }
                if t > now { c.schedule(after: t, fire) } else { c.schedule(fire) }
            }, { e in c.schedule { g.finish(e) } })
        }
    }
    public struct Timeout<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let interval: Context.SchedulerTimeType.Stride
        public let scheduler: Context
        public let options: Context.SchedulerOptions?
        public let customError: (() -> Upstream.Failure)?
        public init(upstream: Upstream, interval: Context.SchedulerTimeType.Stride, scheduler: Context, options: Context.SchedulerOptions?, customError: (() -> Publishers.Timeout<Upstream, Context>.Failure)?) {
            (self.upstream, self.interval, self.scheduler, self.options, self.customError) = (upstream, interval, scheduler, options, customError)
        }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let (c, i, o, f) = (scheduler, interval, options, customError)
            var turn = 0
            subscriber.receive(subscription: g)
            let watch = {
                let t = g.lock.with { () -> Int in
                    turn += 1
                    return turn
                }
                c.schedule(after: c.now.advanced(by: i), tolerance: c.minimumTolerance, options: o) {
                    if g.lock.with({ t == turn }) { g.finish(f.map { .failure($0()) } ?? .finished) }
                }
            }
            watch()
            upstream.feed(g, { v in
                watch()
                c.schedule(options: o) { g.push(v) }
            }, { e in
                g.lock.with { turn += 1 }
                c.schedule(options: o) { g.finish(e) }
            })
        }
    }
    public struct MeasureInterval<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = Context.SchedulerTimeType.Stride
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let scheduler: Context
        public init(upstream: Upstream, scheduler: Context) { (self.upstream, self.scheduler) = (upstream, scheduler) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == Context.SchedulerTimeType.Stride {
            let c = scheduler
            var t = c.now
            upstream.stage(subscriber) { s, _ in
                let now = c.now
                defer { t = now }
                return s.down.receive(t.distance(to: now))
            }
        }
    }
    public enum TimeGroupingStrategy<Context: Scheduler> {
        case byTime(Context, Context.SchedulerTimeType.Stride)
        case byTimeOrCount(Context, Context.SchedulerTimeType.Stride, Int)
    }
    public struct CollectByTime<Upstream: Publisher, Context: Scheduler>: Publisher {
        public typealias Output = [Upstream.Output]
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let strategy: TimeGroupingStrategy<Context>
        public let options: Context.SchedulerOptions?
        public init(upstream: Upstream, strategy: TimeGroupingStrategy<Context>, options: Context.SchedulerOptions?) { (self.upstream, self.strategy, self.options) = (upstream, strategy, options) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, S.Input == [Upstream.Output] {
            let g = Gate(subscriber)
            let c: Context, i: Context.SchedulerTimeType.Stride, n: Int
            switch strategy {
            case .byTime(let a, let b): (c, i, n) = (a, b, Int.max)
            case .byTimeOrCount(let a, let b, let m): (c, i, n) = (a, b, m)
            }
            var l: [Upstream.Output] = []
            let flush = {
                let x = g.lock.with { () -> [Upstream.Output] in
                    let x = l
                    l = []
                    return x
                }
                if !x.isEmpty { g.push(x) }
            }
            subscriber.receive(subscription: g)
            _ = g.hold(Ticker(c.schedule(after: c.now.advanced(by: i), interval: i, tolerance: c.minimumTolerance, options: options, flush)))
            upstream.feed(g, { v in
                if g.lock.with({ () -> Bool in
                    l.append(v)
                    return l.count >= n
                }) { flush() }
            }, {
                if case .finished = $0 { flush() }
                g.finish($0)
            })
        }
    }
    final class Ticker: Subscription {
        let c: Cancellable
        init(_ c: Cancellable) { self.c = c }
        func request(_ demand: Subscribers.Demand) {}
        func cancel() { c.cancel() }
    }
}

// MARK: operator methods

extension Publisher {
    public func map<T>(_ transform: @escaping (Output) -> T) -> Publishers.Map<Self, T> { .init(upstream: self, transform: transform) }
    public func tryMap<T>(_ transform: @escaping (Output) throws -> T) -> Publishers.TryMap<Self, T> { .init(upstream: self, transform: transform) }
    public func map<T>(_ keyPath: KeyPath<Output, T>) -> Publishers.MapKeyPath<Self, T> { .init(upstream: self, keyPath: keyPath) }
    public func map<T0, T1>(_ keyPath0: KeyPath<Output, T0>, _ keyPath1: KeyPath<Output, T1>) -> Publishers.MapKeyPath2<Self, T0, T1> { .init(upstream: self, keyPath0: keyPath0, keyPath1: keyPath1) }
    public func mapError<E: Error>(_ transform: @escaping (Failure) -> E) -> Publishers.MapError<Self, E> { .init(upstream: self, transform) }
    public func replaceNil<T>(with output: T) -> Publishers.Map<Self, T> where Output == T? { .init(upstream: self) { $0 ?? output } }
    public func filter(_ isIncluded: @escaping (Output) -> Bool) -> Publishers.Filter<Self> { .init(upstream: self, isIncluded: isIncluded) }
    public func tryFilter(_ isIncluded: @escaping (Output) throws -> Bool) -> Publishers.TryFilter<Self> { .init(upstream: self, isIncluded: isIncluded) }
    public func compactMap<T>(_ transform: @escaping (Output) -> T?) -> Publishers.CompactMap<Self, T> { .init(upstream: self, transform: transform) }
    public func tryCompactMap<T>(_ transform: @escaping (Output) throws -> T?) -> Publishers.TryCompactMap<Self, T> { .init(upstream: self, transform: transform) }
    public func removeDuplicates(by predicate: @escaping (Output, Output) -> Bool) -> Publishers.RemoveDuplicates<Self> { .init(upstream: self, predicate: predicate) }
    public func scan<T>(_ initialResult: T, _ nextPartialResult: @escaping (T, Output) -> T) -> Publishers.Scan<Self, T> { .init(upstream: self, initialResult: initialResult, nextPartialResult: nextPartialResult) }
    public func tryScan<T>(_ initialResult: T, _ nextPartialResult: @escaping (T, Output) throws -> T) -> Publishers.TryScan<Self, T> { .init(upstream: self, initialResult: initialResult, nextPartialResult: nextPartialResult) }
    public func reduce<T>(_ initialResult: T, _ nextPartialResult: @escaping (T, Output) -> T) -> Publishers.Reduce<Self, T> { .init(upstream: self, initial: initialResult, nextPartialResult: nextPartialResult) }
    public func dropFirst(_ count: Int = 1) -> Publishers.Drop<Self> { .init(upstream: self, count: count) }
    public func drop(while predicate: @escaping (Output) -> Bool) -> Publishers.DropWhile<Self> { .init(upstream: self, predicate: predicate) }
    public func prefix(while predicate: @escaping (Output) -> Bool) -> Publishers.PrefixWhile<Self> { .init(upstream: self, predicate: predicate) }
    public func prefix(_ maxLength: Int) -> Publishers.Output<Self> { output(in: ..<maxLength) }
    public func output(at index: Int) -> Publishers.Output<Self> { output(in: index...index) }
    public func output<R: RangeExpression>(in range: R) -> Publishers.Output<Self> where R.Bound == Int { .init(upstream: self, range: range.relative(to: 0..<Int.max)) }
    public func first() -> Publishers.First<Self> { .init(upstream: self) }
    public func first(where predicate: @escaping (Output) -> Bool) -> Publishers.FirstWhere<Self> { .init(upstream: self, predicate: predicate) }
    public func last() -> Publishers.Last<Self> { .init(upstream: self) }
    public func last(where predicate: @escaping (Output) -> Bool) -> Publishers.LastWhere<Self> { .init(upstream: self, predicate: predicate) }
    public func collect() -> Publishers.Collect<Self> { .init(upstream: self) }
    public func collect(_ count: Int) -> Publishers.CollectByCount<Self> { .init(upstream: self, count: count) }
    public func collect<S: Scheduler>(_ strategy: Publishers.TimeGroupingStrategy<S>, options: S.SchedulerOptions? = nil) -> Publishers.CollectByTime<Self, S> { .init(upstream: self, strategy: strategy, options: options) }
    public func count() -> Publishers.Count<Self> { .init(upstream: self) }
    public func ignoreOutput() -> Publishers.IgnoreOutput<Self> { .init(upstream: self) }
    public func contains(where predicate: @escaping (Output) -> Bool) -> Publishers.ContainsWhere<Self> { .init(upstream: self, predicate: predicate) }
    public func allSatisfy(_ predicate: @escaping (Output) -> Bool) -> Publishers.AllSatisfy<Self> { .init(upstream: self, predicate: predicate) }
    public func min(by areInIncreasingOrder: @escaping (Output, Output) -> Bool) -> Publishers.Comparison<Self> { .init(upstream: self) { areInIncreasingOrder($1, $0) } }
    public func max(by areInIncreasingOrder: @escaping (Output, Output) -> Bool) -> Publishers.Comparison<Self> { .init(upstream: self, areInIncreasingOrder: areInIncreasingOrder) }
    public func replaceError(with output: Output) -> Publishers.ReplaceError<Self> { .init(upstream: self, output: output) }
    public func replaceEmpty(with output: Output) -> Publishers.ReplaceEmpty<Self> { .init(upstream: self, output: output) }
    public func assertNoFailure(_ prefix: String = "", file: StaticString = #file, line: UInt = #line) -> Publishers.AssertNoFailure<Self> { .init(upstream: self, prefix: prefix, file: file, line: line) }
    public func handleEvents(receiveSubscription: ((Subscription) -> Void)? = nil, receiveOutput: ((Output) -> Void)? = nil, receiveCompletion: ((Subscribers.Completion<Failure>) -> Void)? = nil, receiveCancel: (() -> Void)? = nil, receiveRequest: ((Subscribers.Demand) -> Void)? = nil) -> Publishers.HandleEvents<Self> {
        .init(upstream: self, receiveSubscription: receiveSubscription, receiveOutput: receiveOutput, receiveCompletion: receiveCompletion, receiveCancel: receiveCancel, receiveRequest: receiveRequest)
    }
    public func print(_ prefix: String = "", to stream: TextOutputStream? = nil) -> Publishers.Print<Self> { .init(upstream: self, prefix: prefix, to: stream) }
    public func breakpoint(receiveSubscription: ((Subscription) -> Bool)? = nil, receiveOutput: ((Output) -> Bool)? = nil, receiveCompletion: ((Subscribers.Completion<Failure>) -> Bool)? = nil) -> Publishers.Breakpoint<Self> { .init(upstream: self) }
    public func breakpointOnError() -> Publishers.Breakpoint<Self> { .init(upstream: self) }
    public func decode<Item: Decodable, Coder: TopLevelDecoder>(type: Item.Type, decoder: Coder) -> Publishers.Decode<Self, Item, Coder> where Output == Coder.Input { .init(upstream: self, decoder: decoder) }
    public func buffer(size: Int, prefetch: Publishers.PrefetchStrategy, whenFull: Publishers.BufferingStrategy<Failure>) -> Publishers.Buffer<Self> { .init(upstream: self, size: size, prefetch: prefetch, whenFull: whenFull) }

    public func receive<S: Scheduler>(on scheduler: S, options: S.SchedulerOptions? = nil) -> Publishers.ReceiveOn<Self, S> { .init(upstream: self, scheduler: scheduler, options: options) }
    public func subscribe<S: Scheduler>(on scheduler: S, options: S.SchedulerOptions? = nil) -> Publishers.SubscribeOn<Self, S> { .init(upstream: self, scheduler: scheduler, options: options) }
    public func delay<S: Scheduler>(for interval: S.SchedulerTimeType.Stride, tolerance: S.SchedulerTimeType.Stride? = nil, scheduler: S, options: S.SchedulerOptions? = nil) -> Publishers.Delay<Self, S> {
        .init(upstream: self, interval: interval, tolerance: tolerance ?? scheduler.minimumTolerance, scheduler: scheduler, options: options)
    }
    public func debounce<S: Scheduler>(for dueTime: S.SchedulerTimeType.Stride, scheduler: S, options: S.SchedulerOptions? = nil) -> Publishers.Debounce<Self, S> { .init(upstream: self, dueTime: dueTime, scheduler: scheduler, options: options) }
    public func throttle<S: Scheduler>(for interval: S.SchedulerTimeType.Stride, scheduler: S, latest: Bool) -> Publishers.Throttle<Self, S> { .init(upstream: self, interval: interval, scheduler: scheduler, latest: latest) }
    public func timeout<S: Scheduler>(_ interval: S.SchedulerTimeType.Stride, scheduler: S, options: S.SchedulerOptions? = nil, customError: (() -> Failure)? = nil) -> Publishers.Timeout<Self, S> { .init(upstream: self, interval: interval, scheduler: scheduler, options: options, customError: customError) }
    public func measureInterval<S: Scheduler>(using scheduler: S, options: S.SchedulerOptions? = nil) -> Publishers.MeasureInterval<Self, S> { .init(upstream: self, scheduler: scheduler) }
}
extension Publisher where Output: Equatable {
    public func removeDuplicates() -> Publishers.RemoveDuplicates<Self> { .init(upstream: self, predicate: ==) }
    public func contains(_ output: Output) -> Publishers.Contains<Self> { .init(upstream: self, output: output) }
}
extension Publisher where Output: Comparable {
    public func min() -> Publishers.Comparison<Self> { min(by: <) }
    public func max() -> Publishers.Comparison<Self> { max(by: <) }
}
extension Publisher where Output: Encodable {
    public func encode<Coder: TopLevelEncoder>(encoder: Coder) -> Publishers.Encode<Self, Coder> { .init(upstream: self, encoder: encoder) }
}
extension Publisher where Failure == Never {
    public func setFailureType<E: Error>(to failureType: E.Type) -> Publishers.SetFailureType<Self, E> { .init(upstream: self) }
}

// Chained steps collapse into one.
extension Publishers.Filter {
    public func filter(_ isIncluded: @escaping (Upstream.Output) -> Bool) -> Publishers.Filter<Upstream> {
        let f = self.isIncluded
        return .init(upstream: upstream) { f($0) && isIncluded($0) }
    }
    public func tryFilter(_ isIncluded: @escaping (Upstream.Output) throws -> Bool) -> Publishers.TryFilter<Upstream> {
        let f = self.isIncluded
        return .init(upstream: upstream) { try f($0) && isIncluded($0) }
    }
}
extension Publishers.Map {
    public func map<T>(_ transform: @escaping (Output) -> T) -> Publishers.Map<Upstream, T> {
        let f = self.transform
        return .init(upstream: upstream) { transform(f($0)) }
    }
    public func tryMap<T>(_ transform: @escaping (Output) throws -> T) -> Publishers.TryMap<Upstream, T> {
        let f = self.transform
        return .init(upstream: upstream) { try transform(f($0)) }
    }
}
extension Publishers.CompactMap {
    public func map<T>(_ transform: @escaping (Output) -> T) -> Publishers.CompactMap<Upstream, T> {
        let f = self.transform
        return .init(upstream: upstream) { f($0).map(transform) }
    }
    public func compactMap<T>(_ transform: @escaping (Output) -> T?) -> Publishers.CompactMap<Upstream, T> {
        let f = self.transform
        return .init(upstream: upstream) { f($0).flatMap(transform) }
    }
}
