// Publishers with several upstreams. Part of Machdock's own Combine.

/// Newest values of several upstreams.
final class Slots<D: Subscriber> {
    let gate: Gate<D>
    private var open: Int
    init(_ d: D, _ n: Int) {
        gate = Gate(d)
        open = n
        d.receive(subscription: gate)
    }
    /// One upstream ended. With `zip` an ended upstream ends all once it ran dry.
    func ended(_ c: Subscribers.Completion<D.Failure>, all: Bool = false) {
        if case .failure = c { return gate.finish(c) }
        if gate.lock.with({ () -> Bool in
            open -= 1
            return open <= 0 || all
        }) { gate.finish(.finished) }
    }
}

extension Publishers {
    public struct MergeMany<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let publishers: [Upstream]
        public init(_ upstream: Upstream...) { publishers = upstream }
        public init<S: Swift.Sequence>(_ upstream: S) where Upstream == S.Element { publishers = Array(upstream) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let s = Slots(subscriber, publishers.count)
            if publishers.isEmpty { s.gate.finish(.finished) }
            for p in publishers { p.feed(s.gate, { s.gate.push($0) }, { s.ended($0) }) }
        }
        public func merge(with other: Upstream) -> MergeMany<Upstream> { MergeMany(publishers + [other]) }
    }
    public struct Merge<A: Publisher, B: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public init(_ a: A, _ b: B) { (self.a, self.b) = (a, b) }
        public func receive<S: Subscriber>(subscriber: S) where B.Failure == S.Failure, B.Output == S.Input {
            let s = Slots(subscriber, 2)
            a.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            b.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
        public func merge<P: Publisher>(with other: P) -> Merge3<A, B, P> where B.Failure == P.Failure, B.Output == P.Output { .init(a, b, other) }
        public func merge<Z: Publisher, Y: Publisher>(with z: Z, _ y: Y) -> Merge4<A, B, Z, Y> where B.Failure == Z.Failure, B.Output == Z.Output, Z.Failure == Y.Failure, Z.Output == Y.Output { .init(a, b, z, y) }
    }
    public struct Merge3<A: Publisher, B: Publisher, C: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output, B.Failure == C.Failure, B.Output == C.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public init(_ a: A, _ b: B, _ c: C) { (self.a, self.b, self.c) = (a, b, c) }
        public func receive<S: Subscriber>(subscriber: S) where C.Failure == S.Failure, C.Output == S.Input {
            let s = Slots(subscriber, 3)
            a.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            b.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            c.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
        public func merge<P: Publisher>(with other: P) -> Merge4<A, B, C, P> where C.Failure == P.Failure, C.Output == P.Output { .init(a, b, c, other) }
    }
    public struct Merge4<A: Publisher, B: Publisher, C: Publisher, D: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output, B.Failure == C.Failure, B.Output == C.Output, C.Failure == D.Failure, C.Output == D.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public init(_ a: A, _ b: B, _ c: C, _ d: D) { (self.a, self.b, self.c, self.d) = (a, b, c, d) }
        public func receive<S: Subscriber>(subscriber: S) where D.Failure == S.Failure, D.Output == S.Input {
            let s = Slots(subscriber, 4)
            a.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            b.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            c.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            d.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
        public func merge<P: Publisher>(with other: P) -> Merge5<A, B, C, D, P> where D.Failure == P.Failure, D.Output == P.Output { .init(a, b, c, d, other) }
    }
    public struct Merge5<A: Publisher, B: Publisher, C: Publisher, D: Publisher, E: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output, B.Failure == C.Failure, B.Output == C.Output, C.Failure == D.Failure, C.Output == D.Output, D.Failure == E.Failure, D.Output == E.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public let e: E
        public init(_ a: A, _ b: B, _ c: C, _ d: D, _ e: E) { (self.a, self.b, self.c, self.d, self.e) = (a, b, c, d, e) }
        public func receive<S: Subscriber>(subscriber: S) where E.Failure == S.Failure, E.Output == S.Input {
            let s = Slots(subscriber, 2)
            Merge4(a, b, c, d).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            e.feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
        public func merge<P: Publisher>(with other: P) -> Merge6<A, B, C, D, E, P> where E.Failure == P.Failure, E.Output == P.Output { .init(a, b, c, d, e, other) }
    }
    public struct Merge6<A: Publisher, B: Publisher, C: Publisher, D: Publisher, E: Publisher, F: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output, B.Failure == C.Failure, B.Output == C.Output, C.Failure == D.Failure, C.Output == D.Output, D.Failure == E.Failure, D.Output == E.Output, E.Failure == F.Failure, E.Output == F.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public let e: E
        public let f: F
        public init(_ a: A, _ b: B, _ c: C, _ d: D, _ e: E, _ f: F) { (self.a, self.b, self.c, self.d, self.e, self.f) = (a, b, c, d, e, f) }
        public func receive<S: Subscriber>(subscriber: S) where F.Failure == S.Failure, F.Output == S.Input {
            let s = Slots(subscriber, 2)
            Merge4(a, b, c, d).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            Merge(e, f).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
        public func merge<P: Publisher>(with other: P) -> Merge7<A, B, C, D, E, F, P> where F.Failure == P.Failure, F.Output == P.Output { .init(a, b, c, d, e, f, other) }
    }
    public struct Merge7<A: Publisher, B: Publisher, C: Publisher, D: Publisher, E: Publisher, F: Publisher, G: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output, B.Failure == C.Failure, B.Output == C.Output, C.Failure == D.Failure, C.Output == D.Output, D.Failure == E.Failure, D.Output == E.Output, E.Failure == F.Failure, E.Output == F.Output, F.Failure == G.Failure, F.Output == G.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public let e: E
        public let f: F
        public let g: G
        public init(_ a: A, _ b: B, _ c: C, _ d: D, _ e: E, _ f: F, _ g: G) { (self.a, self.b, self.c, self.d, self.e, self.f, self.g) = (a, b, c, d, e, f, g) }
        public func receive<S: Subscriber>(subscriber: S) where G.Failure == S.Failure, G.Output == S.Input {
            let s = Slots(subscriber, 2)
            Merge4(a, b, c, d).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            Merge3(e, f, g).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
        public func merge<P: Publisher>(with other: P) -> Merge8<A, B, C, D, E, F, G, P> where G.Failure == P.Failure, G.Output == P.Output { .init(a, b, c, d, e, f, g, other) }
    }
    public struct Merge8<A: Publisher, B: Publisher, C: Publisher, D: Publisher, E: Publisher, F: Publisher, G: Publisher, H: Publisher>: Publisher where A.Failure == B.Failure, A.Output == B.Output, B.Failure == C.Failure, B.Output == C.Output, C.Failure == D.Failure, C.Output == D.Output, D.Failure == E.Failure, D.Output == E.Output, E.Failure == F.Failure, E.Output == F.Output, F.Failure == G.Failure, F.Output == G.Output, G.Failure == H.Failure, G.Output == H.Output {
        public typealias Output = A.Output
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public let e: E
        public let f: F
        public let g: G
        public let h: H
        public init(_ a: A, _ b: B, _ c: C, _ d: D, _ e: E, _ f: F, _ g: G, _ h: H) { (self.a, self.b, self.c, self.d, self.e, self.f, self.g, self.h) = (a, b, c, d, e, f, g, h) }
        public func receive<S: Subscriber>(subscriber: S) where H.Failure == S.Failure, H.Output == S.Input {
            let s = Slots(subscriber, 2)
            Merge4(a, b, c, d).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
            Merge4(e, f, g, h).feed(s.gate, { s.gate.push($0) }, { s.ended($0) })
        }
    }

    public struct CombineLatest<A: Publisher, B: Publisher>: Publisher where A.Failure == B.Failure {
        public typealias Output = (A.Output, B.Output)
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public init(_ a: A, _ b: B) { (self.a, self.b) = (a, b) }
        public func receive<S: Subscriber>(subscriber: S) where B.Failure == S.Failure, S.Input == (A.Output, B.Output) {
            let s = Slots(subscriber, 2)
            let g = s.gate
            var x: A.Output?, y: B.Output?
            let go = { (set: () -> Void) in
                if let t = g.lock.with({ () -> (A.Output, B.Output)? in
                    set()
                    if let x = x, let y = y { return (x, y) }
                    return nil
                }) { g.push(t) }
            }
            a.feed(g, { v in go { x = v } }, { s.ended($0) })
            b.feed(g, { v in go { y = v } }, { s.ended($0) })
        }
    }
    public struct CombineLatest3<A: Publisher, B: Publisher, C: Publisher>: Publisher where A.Failure == B.Failure, B.Failure == C.Failure {
        public typealias Output = (A.Output, B.Output, C.Output)
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public init(_ a: A, _ b: B, _ c: C) { (self.a, self.b, self.c) = (a, b, c) }
        public func receive<S: Subscriber>(subscriber: S) where C.Failure == S.Failure, S.Input == (A.Output, B.Output, C.Output) {
            Map(upstream: CombineLatest<CombineLatest<A, B>, C>(CombineLatest<A, B>(a, b), c)) { ($0.0.0, $0.0.1, $0.1) }.receive(subscriber: subscriber)
        }
    }
    public struct CombineLatest4<A: Publisher, B: Publisher, C: Publisher, D: Publisher>: Publisher where A.Failure == B.Failure, B.Failure == C.Failure, C.Failure == D.Failure {
        public typealias Output = (A.Output, B.Output, C.Output, D.Output)
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public init(_ a: A, _ b: B, _ c: C, _ d: D) { (self.a, self.b, self.c, self.d) = (a, b, c, d) }
        public func receive<S: Subscriber>(subscriber: S) where D.Failure == S.Failure, S.Input == (A.Output, B.Output, C.Output, D.Output) {
            Map(upstream: CombineLatest<CombineLatest<A, B>, CombineLatest<C, D>>(CombineLatest<A, B>(a, b), CombineLatest<C, D>(c, d))) { ($0.0.0, $0.0.1, $0.1.0, $0.1.1) }.receive(subscriber: subscriber)
        }
    }

    public struct Zip<A: Publisher, B: Publisher>: Publisher where A.Failure == B.Failure {
        public typealias Output = (A.Output, B.Output)
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public init(_ a: A, _ b: B) { (self.a, self.b) = (a, b) }
        public func receive<S: Subscriber>(subscriber: S) where B.Failure == S.Failure, S.Input == (A.Output, B.Output) {
            let s = Slots(subscriber, 2)
            let g = s.gate
            var x: [A.Output] = [], y: [B.Output] = []
            var (endX, endY) = (false, false)
            let go = { (set: () -> Void) in
                let (t, over) = g.lock.with { () -> ((A.Output, B.Output)?, Bool) in
                    set()
                    let t = x.isEmpty || y.isEmpty ? nil : (x.removeFirst(), y.removeFirst())
                    return (t, endX && x.isEmpty || endY && y.isEmpty)
                }
                if let t = t { g.push(t) }
                if over { g.finish(.finished) }
            }
            a.feed(g, { v in go { x.append(v) } }, { c in
                if case .failure = c { g.finish(c) } else { go { endX = true } }
            })
            b.feed(g, { v in go { y.append(v) } }, { c in
                if case .failure = c { g.finish(c) } else { go { endY = true } }
            })
        }
    }
    public struct Zip3<A: Publisher, B: Publisher, C: Publisher>: Publisher where A.Failure == B.Failure, B.Failure == C.Failure {
        public typealias Output = (A.Output, B.Output, C.Output)
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public init(_ a: A, _ b: B, _ c: C) { (self.a, self.b, self.c) = (a, b, c) }
        public func receive<S: Subscriber>(subscriber: S) where C.Failure == S.Failure, S.Input == (A.Output, B.Output, C.Output) {
            Map(upstream: Zip<Zip<A, B>, C>(Zip<A, B>(a, b), c)) { ($0.0.0, $0.0.1, $0.1) }.receive(subscriber: subscriber)
        }
    }
    public struct Zip4<A: Publisher, B: Publisher, C: Publisher, D: Publisher>: Publisher where A.Failure == B.Failure, B.Failure == C.Failure, C.Failure == D.Failure {
        public typealias Output = (A.Output, B.Output, C.Output, D.Output)
        public typealias Failure = A.Failure
        public let a: A
        public let b: B
        public let c: C
        public let d: D
        public init(_ a: A, _ b: B, _ c: C, _ d: D) { (self.a, self.b, self.c, self.d) = (a, b, c, d) }
        public func receive<S: Subscriber>(subscriber: S) where D.Failure == S.Failure, S.Input == (A.Output, B.Output, C.Output, D.Output) {
            Map(upstream: Zip<Zip<A, B>, Zip<C, D>>(Zip<A, B>(a, b), Zip<C, D>(c, d))) { ($0.0.0, $0.0.1, $0.1.0, $0.1.1) }.receive(subscriber: subscriber)
        }
    }

    public struct Concatenate<Prefix: Publisher, Suffix: Publisher>: Publisher where Prefix.Failure == Suffix.Failure, Prefix.Output == Suffix.Output {
        public typealias Output = Suffix.Output
        public typealias Failure = Suffix.Failure
        public let prefix: Prefix
        public let suffix: Suffix
        public init(prefix: Prefix, suffix: Suffix) { (self.prefix, self.suffix) = (prefix, suffix) }
        public func receive<S: Subscriber>(subscriber: S) where Suffix.Failure == S.Failure, Suffix.Output == S.Input {
            let g = Gate(subscriber)
            let next = suffix
            subscriber.receive(subscription: g)
            prefix.feed(g, { g.push($0) }, { c in
                if case .failure = c { g.finish(c) } else { next.feed(g, { g.push($0) }, { g.finish($0) }) }
            })
        }
    }

    public struct FlatMap<NewPublisher: Publisher, Upstream: Publisher>: Publisher where NewPublisher.Failure == Upstream.Failure {
        public typealias Output = NewPublisher.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let maxPublishers: Subscribers.Demand
        public let transform: (Upstream.Output) -> NewPublisher
        public init(upstream: Upstream, maxPublishers: Subscribers.Demand, transform: @escaping (Upstream.Output) -> NewPublisher) { (self.upstream, self.maxPublishers, self.transform) = (upstream, maxPublishers, transform) }
        public func receive<S: Subscriber>(subscriber: S) where NewPublisher.Output == S.Input, Upstream.Failure == S.Failure {
            let s = Slots(subscriber, 1)
            let g = s.gate
            let f = transform
            var (open, room) = (1, maxPublishers), waiting: [Upstream.Output] = []
            func end(_ c: Subscribers.Completion<Upstream.Failure>) {
                if case .failure = c { return g.finish(c) }
                if g.lock.with({ () -> Bool in
                    open -= 1
                    return open == 0
                }) { g.finish(.finished) }
            }
            func start(_ v: Upstream.Output) {
                f(v).feed(g, { g.push($0) }, { c in
                    let next = g.lock.with { () -> Upstream.Output? in
                        if !waiting.isEmpty { return waiting.removeFirst() }
                        room += 1
                        return nil
                    }
                    if let n = next { start(n) }
                    end(c)
                })
            }
            upstream.feed(g, { v in
                if g.lock.with({ () -> Bool in
                    open += 1
                    if room == .none {
                        waiting.append(v)
                        return false
                    }
                    room -= 1
                    return true
                }) { start(v) }
            }, end)
        }
    }
    public struct SwitchToLatest<P: Publisher, Upstream: Publisher>: Publisher where P == Upstream.Output, P.Failure == Upstream.Failure {
        public typealias Output = P.Output
        public typealias Failure = P.Failure
        public let upstream: Upstream
        public init(upstream: Upstream) { self.upstream = upstream }
        public func receive<S: Subscriber>(subscriber: S) where P.Output == S.Input, Upstream.Failure == S.Failure {
            let g = Gate(subscriber)
            var (turn, inner, outer) = (0, false, true), last: Int?
            subscriber.receive(subscription: g)
            upstream.feed(g, { p in
                let (t, old) = g.lock.with { () -> (Int, Int?) in
                    turn += 1
                    inner = true
                    let o = last
                    last = nil
                    return (turn, o)
                }
                if let o = old { g.drop(o, cancel: true) }
                p.receive(subscriber: Feed<P.Output, P.Failure>({ s in
                    guard let k = g.hold(s) else { return }
                    if g.lock.with({ () -> Bool in
                        if t != turn { return false }
                        last = k
                        return true
                    }) { s.request(.unlimited) } else { g.drop(k, cancel: true) }
                }, { v in
                    if g.lock.with({ t == turn }) { g.push(v) }
                    return .none
                }, { c in
                    if case .failure = c { return g.finish(c) }
                    if g.lock.with({ () -> Bool in
                        if t != turn { return false }
                        inner = false
                        return !outer
                    }) { g.finish(.finished) }
                }))
            }, { c in
                if case .failure = c { return g.finish(c) }
                if g.lock.with({ () -> Bool in
                    outer = false
                    return !inner
                }) { g.finish(.finished) }
            })
        }
    }
    public struct Catch<Upstream: Publisher, NewPublisher: Publisher>: Publisher where Upstream.Output == NewPublisher.Output {
        public typealias Output = Upstream.Output
        public typealias Failure = NewPublisher.Failure
        public let upstream: Upstream
        public let handler: (Upstream.Failure) -> NewPublisher
        public init(upstream: Upstream, handler: @escaping (Upstream.Failure) -> NewPublisher) { (self.upstream, self.handler) = (upstream, handler) }
        public func receive<S: Subscriber>(subscriber: S) where NewPublisher.Failure == S.Failure, NewPublisher.Output == S.Input {
            let g = Gate(subscriber)
            let f = handler
            subscriber.receive(subscription: g)
            upstream.feed(g, { g.push($0) }, { c in
                if case .failure(let e) = c { f(e).feed(g, { g.push($0) }, { g.finish($0) }) } else { g.finish(.finished) }
            })
        }
    }
    public struct TryCatch<Upstream: Publisher, NewPublisher: Publisher>: Publisher where Upstream.Output == NewPublisher.Output {
        public typealias Output = Upstream.Output
        public typealias Failure = Error
        public let upstream: Upstream
        public let handler: (Upstream.Failure) throws -> NewPublisher
        public init(upstream: Upstream, handler: @escaping (Upstream.Failure) throws -> NewPublisher) { (self.upstream, self.handler) = (upstream, handler) }
        public func receive<S: Subscriber>(subscriber: S) where NewPublisher.Output == S.Input, S.Failure == Error {
            let g = Gate(subscriber)
            let f = handler
            subscriber.receive(subscription: g)
            upstream.feed(g, { g.push($0) }, { c in
                guard case .failure(let e) = c else { return g.finish(.finished) }
                do { try f(e).feed(g, { g.push($0) }, { g.finish($0.mapError { $0 }) }) } catch { g.finish(.failure(error)) }
            })
        }
    }
    public struct Retry<Upstream: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let retries: Int?
        public init(upstream: Upstream, retries: Int?) { (self.upstream, self.retries) = (upstream, retries) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            let u = upstream
            var left = retries ?? .max
            subscriber.receive(subscription: g)
            func go() {
                u.feed(g, { g.push($0) }, { c in
                    if case .failure = c, left > 0 {
                        left -= 1
                        go()
                    } else { g.finish(c) }
                })
            }
            go()
        }
    }
    public struct DropUntilOutput<Upstream: Publisher, Other: Publisher>: Publisher where Upstream.Failure == Other.Failure {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let other: Other
        public init(upstream: Upstream, other: Other) { (self.upstream, self.other) = (upstream, other) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Output == S.Input, Other.Failure == S.Failure {
            let g = Gate(subscriber)
            var on = false
            subscriber.receive(subscription: g)
            other.feed(g, { _ in on = true }, { if case .failure = $0 { g.finish($0) } })
            upstream.feed(g, { if on { g.push($0) } }, { g.finish($0) })
        }
    }
    public struct PrefixUntilOutput<Upstream: Publisher, Other: Publisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        public let upstream: Upstream
        public let other: Other
        public init(upstream: Upstream, other: Other) { (self.upstream, self.other) = (upstream, other) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            let g = Gate(subscriber)
            subscriber.receive(subscription: g)
            other.feed(g, { _ in g.finish(.finished) }, { _ in })
            upstream.feed(g, { g.push($0) }, { g.finish($0) })
        }
    }

    // MARK: sharing

    final public class Multicast<Upstream: Publisher, SubjectType: Subject>: ConnectablePublisher where Upstream.Failure == SubjectType.Failure, Upstream.Output == SubjectType.Output {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        final public let upstream: Upstream
        final public let createSubject: () -> SubjectType
        private var subject: SubjectType?
        private let lock = Lock()
        public init(upstream: Upstream, createSubject: @escaping () -> SubjectType) { (self.upstream, self.createSubject) = (upstream, createSubject) }
        private func shared() -> SubjectType {
            if let s = lock.with({ subject }) { return s }
            let s = createSubject()
            return lock.with {
                if subject == nil { subject = s }
                return subject!
            }
        }
        final public func receive<S: Subscriber>(subscriber: S) where SubjectType.Failure == S.Failure, SubjectType.Output == S.Input {
            shared().receive(subscriber: subscriber)
        }
        final public func connect() -> Cancellable { upstream.subscribe(shared()) }
    }
    final public class Autoconnect<Upstream: ConnectablePublisher>: Publisher {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        final public let upstream: Upstream
        private let lock = Lock()
        private var (users, link): (Int, Cancellable?) = (0, nil)
        public init(upstream: Upstream) { self.upstream = upstream }
        private func leave() {
            let l = lock.with { () -> Cancellable? in
                users -= 1
                if users > 0 { return nil }
                let l = link
                link = nil
                return l
            }
            l?.cancel()
        }
        final public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input {
            HandleEvents(upstream: upstream, receiveCompletion: { _ in self.leave() }, receiveCancel: { self.leave() }, receiveRequest: nil).receive(subscriber: subscriber)
            if lock.with({ () -> Bool in
                users += 1
                return users == 1
            }) {
                let c = upstream.connect()
                let keep = lock.with { () -> Bool in
                    if users > 0 { link = c }
                    return users > 0
                }
                if !keep { c.cancel() }
            }
        }
    }
    final public class Share<Upstream: Publisher>: Publisher, Equatable {
        public typealias Output = Upstream.Output
        public typealias Failure = Upstream.Failure
        final public let upstream: Upstream
        private let inner: Autoconnect<Multicast<Upstream, PassthroughSubject<Upstream.Output, Upstream.Failure>>>
        public init(upstream: Upstream) {
            self.upstream = upstream
            inner = Autoconnect(upstream: Multicast(upstream: upstream, createSubject: { PassthroughSubject() }))
        }
        final public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input { inner.receive(subscriber: subscriber) }
        public static func == (lhs: Share<Upstream>, rhs: Share<Upstream>) -> Bool { lhs === rhs }
    }
    public struct MakeConnectable<Upstream: Publisher>: ConnectablePublisher where Upstream.Failure == Never {
        public typealias Output = Upstream.Output
        public typealias Failure = Never
        let inner: Multicast<Upstream, PassthroughSubject<Upstream.Output, Never>>
        public init(upstream: Upstream) { inner = Multicast(upstream: upstream, createSubject: { PassthroughSubject() }) }
        public func receive<S: Subscriber>(subscriber: S) where Upstream.Failure == S.Failure, Upstream.Output == S.Input { inner.receive(subscriber: subscriber) }
        public func connect() -> Cancellable { inner.connect() }
    }
}

extension Publisher {
    public func merge(with other: Self) -> Publishers.MergeMany<Self> { .init([self, other]) }
    public func merge<P: Publisher>(with other: P) -> Publishers.Merge<Self, P> where Failure == P.Failure, Output == P.Output { .init(self, other) }
    public func merge<B: Publisher, C: Publisher>(with b: B, _ c: C) -> Publishers.Merge3<Self, B, C> where Failure == B.Failure, Output == B.Output, B.Failure == C.Failure, B.Output == C.Output { .init(self, b, c) }
    public func merge<B: Publisher, C: Publisher, D: Publisher>(with b: B, _ c: C, _ d: D) -> Publishers.Merge4<Self, B, C, D> where Failure == B.Failure, Output == B.Output, B.Failure == C.Failure, B.Output == C.Output, C.Failure == D.Failure, C.Output == D.Output { .init(self, b, c, d) }
    public func combineLatest<P: Publisher>(_ other: P) -> Publishers.CombineLatest<Self, P> where Failure == P.Failure { .init(self, other) }
    public func combineLatest<P: Publisher, T>(_ other: P, _ transform: @escaping (Output, P.Output) -> T) -> Publishers.Map<Publishers.CombineLatest<Self, P>, T> where Failure == P.Failure {
        Publishers.CombineLatest(self, other).map { transform($0.0, $0.1) }
    }
    public func combineLatest<P: Publisher, Q: Publisher>(_ publisher1: P, _ publisher2: Q) -> Publishers.CombineLatest3<Self, P, Q> where Failure == P.Failure, P.Failure == Q.Failure { .init(self, publisher1, publisher2) }
    public func combineLatest<P: Publisher, Q: Publisher, R: Publisher>(_ publisher1: P, _ publisher2: Q, _ publisher3: R) -> Publishers.CombineLatest4<Self, P, Q, R> where Failure == P.Failure, P.Failure == Q.Failure, Q.Failure == R.Failure { .init(self, publisher1, publisher2, publisher3) }
    public func zip<P: Publisher>(_ other: P) -> Publishers.Zip<Self, P> where Failure == P.Failure { .init(self, other) }
    public func zip<P: Publisher, T>(_ other: P, _ transform: @escaping (Output, P.Output) -> T) -> Publishers.Map<Publishers.Zip<Self, P>, T> where Failure == P.Failure {
        Publishers.Zip(self, other).map { transform($0.0, $0.1) }
    }
    public func zip<P: Publisher, Q: Publisher>(_ publisher1: P, _ publisher2: Q) -> Publishers.Zip3<Self, P, Q> where Failure == P.Failure, P.Failure == Q.Failure { .init(self, publisher1, publisher2) }
    public func prepend(_ elements: Output...) -> Publishers.Concatenate<Publishers.Sequence<[Output], Failure>, Self> { prepend(elements) }
    public func prepend<S: Sequence>(_ elements: S) -> Publishers.Concatenate<Publishers.Sequence<S, Failure>, Self> where Output == S.Element { .init(prefix: .init(sequence: elements), suffix: self) }
    public func prepend<P: Publisher>(_ publisher: P) -> Publishers.Concatenate<P, Self> where Failure == P.Failure, Output == P.Output { .init(prefix: publisher, suffix: self) }
    public func append(_ elements: Output...) -> Publishers.Concatenate<Self, Publishers.Sequence<[Output], Failure>> { append(elements) }
    public func append<S: Sequence>(_ elements: S) -> Publishers.Concatenate<Self, Publishers.Sequence<S, Failure>> where Output == S.Element { .init(prefix: self, suffix: .init(sequence: elements)) }
    public func append<P: Publisher>(_ publisher: P) -> Publishers.Concatenate<Self, P> where Failure == P.Failure, Output == P.Output { .init(prefix: self, suffix: publisher) }
    public func flatMap<T, P: Publisher>(maxPublishers: Subscribers.Demand = .unlimited, _ transform: @escaping (Output) -> P) -> Publishers.FlatMap<P, Self> where T == P.Output, Failure == P.Failure { .init(upstream: self, maxPublishers: maxPublishers, transform: transform) }
    public func `catch`<P: Publisher>(_ handler: @escaping (Failure) -> P) -> Publishers.Catch<Self, P> where Output == P.Output { .init(upstream: self, handler: handler) }
    public func tryCatch<P: Publisher>(_ handler: @escaping (Failure) throws -> P) -> Publishers.TryCatch<Self, P> where Output == P.Output { .init(upstream: self, handler: handler) }
    public func retry(_ retries: Int) -> Publishers.Retry<Self> { .init(upstream: self, retries: retries) }
    public func drop<P: Publisher>(untilOutputFrom publisher: P) -> Publishers.DropUntilOutput<Self, P> where Failure == P.Failure { .init(upstream: self, other: publisher) }
    public func prefix<P: Publisher>(untilOutputFrom publisher: P) -> Publishers.PrefixUntilOutput<Self, P> { .init(upstream: self, other: publisher) }
    public func share() -> Publishers.Share<Self> { .init(upstream: self) }
    public func multicast<S: Subject>(_ createSubject: @escaping () -> S) -> Publishers.Multicast<Self, S> where Failure == S.Failure, Output == S.Output { .init(upstream: self, createSubject: createSubject) }
    public func multicast<S: Subject>(subject: S) -> Publishers.Multicast<Self, S> where Failure == S.Failure, Output == S.Output { .init(upstream: self, createSubject: { subject }) }
}
extension Publisher where Failure == Never {
    public func flatMap<P: Publisher>(maxPublishers: Subscribers.Demand = .unlimited, _ transform: @escaping (Output) -> P) -> Publishers.FlatMap<P, Self> where P.Failure == Never { .init(upstream: self, maxPublishers: maxPublishers, transform: transform) }
    public func flatMap<P: Publisher>(maxPublishers: Subscribers.Demand = .unlimited, _ transform: @escaping (Output) -> P) -> Publishers.FlatMap<P, Publishers.SetFailureType<Self, P.Failure>> { .init(upstream: setFailureType(to: P.Failure.self), maxPublishers: maxPublishers, transform: transform) }
    public func makeConnectable() -> Publishers.MakeConnectable<Self> { .init(upstream: self) }
}
extension Publisher where Output: Publisher, Output.Failure == Failure {
    public func switchToLatest() -> Publishers.SwitchToLatest<Output, Self> { .init(upstream: self) }
}
extension ConnectablePublisher {
    public func autoconnect() -> Publishers.Autoconnect<Self> { .init(upstream: self) }
}
