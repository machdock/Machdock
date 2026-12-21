// Typed notifications, decimals as money and the newer ways to read values.
import Foundation
import Swift
import _Concurrency
import Observation

@F extension NotificationCenter {
    public protocol AsyncMessage: Sendable {
        associatedtype Subject
        static var name: Notification.Name { get }
        static func makeMessage(_ notification: Notification) -> Self?
        static func makeNotification(_ message: Self) -> Notification
    }
    public protocol MainActorMessage {
        associatedtype Subject
        static var name: Notification.Name { get }
        @MainActor static func makeMessage(_ notification: Notification) -> Self?
        @MainActor static func makeNotification(_ message: Self) -> Notification
    }
    public protocol MessageIdentifier { associatedtype MessageType }
    public struct BaseMessageIdentifier<MessageType>: MessageIdentifier, Sendable {
        var dummy = 0
        public init() where MessageType: AsyncMessage {}
        public init() where MessageType: MainActorMessage {}
    }
    public struct ObservationToken: Hashable, @unchecked Sendable {
        let o: AnyObject
        public static func == (a: Self, b: Self) -> Bool { a.o === b.o }
        public func hash(into h: inout Hasher) { h.combine(ObjectIdentifier(o)) }
    }
}
@F extension NotificationCenter.AsyncMessage {
    public static var name: Notification.Name { typeName(Self.self) }
    public static func makeMessage(_ notification: Notification) -> Self? { notification.userInfo?["message"] as? Self }
    public static func makeNotification(_ message: Self) -> Notification { Notification(name: name, userInfo: ["message": message]) }
}
@F extension NotificationCenter.MainActorMessage {
    public static var name: Notification.Name { typeName(Self.self) }
    @MainActor public static func makeMessage(_ notification: Notification) -> Self? { notification.userInfo?["message"] as? Self }
    @MainActor public static func makeNotification(_ message: Self) -> Notification { Notification(name: name, userInfo: ["message": message]) }
}
func typeName(_ t: Any.Type) -> Notification.Name { Notification.Name(String(reflecting: t)._bridgeToObjectiveC()) }
@F extension NotificationCenter {
    func watch(_ name: Notification.Name, _ subject: AnyObject?, _ f: @escaping (Notification) -> Void) -> ObservationToken {
        ObservationToken(o: addObserver(forName: name, object: subject, queue: nil) { f(Notification._unconditionallyBridgeFromObjectiveC($0)) } as AnyObject)
    }
    func main<M: MainActorMessage>(_ subject: AnyObject?, _ f: @escaping @MainActor (M) -> Void) -> ObservationToken {
        watch(M.name, subject) { n in
            let run = unsafeBitCast({ @MainActor () -> Void in if let m = M.makeMessage(n) { f(m) } } as @MainActor () -> Void, to: (() -> Void).self)
            if NSThread.wmIsMain() { run() } else { Task { @MainActor in run() } }
        }
    }
    public func addObserver<I: MessageIdentifier, M: MainActorMessage>(of subject: M.Subject, for identifier: I, using observer: @escaping @MainActor (M) -> Void) -> ObservationToken where I.MessageType == M, M.Subject: AnyObject { main(subject, observer) }
    public func addObserver<I: MessageIdentifier, M: MainActorMessage>(of subject: M.Subject.Type, for identifier: I, using observer: @escaping @MainActor (M) -> Void) -> ObservationToken where I.MessageType == M { main(nil, observer) }
    public func addObserver<M: MainActorMessage>(of subject: M.Subject? = nil, for messageType: M.Type, using observer: @escaping @MainActor (M) -> Void) -> ObservationToken where M.Subject: AnyObject { main(subject, observer) }
    public func addObserver<I: MessageIdentifier, M: AsyncMessage>(of subject: M.Subject, for identifier: I, using observer: @escaping @Sendable (M) async -> Void) -> ObservationToken where I.MessageType == M, M.Subject: AnyObject {
        watch(M.name, subject) { n in if let m = M.makeMessage(n) { Task { await observer(m) } } }
    }
    public func removeObserver(_ token: ObservationToken) { removeObserver(token.o as Any) }
    @MainActor public func post<M: MainActorMessage>(_ message: M, subject: M.Subject) where M.Subject: AnyObject {
        var n = M.makeNotification(message)
        n.object = subject
        wmPost(n._bridgeToObjectiveC())
    }
}
@F extension FileManager {
    public struct UbiquityIdentityDidChangeMessage: NotificationCenter.MainActorMessage {
        public typealias Subject = FileManager
        public init() {}
        public static var name: Notification.Name { Notification.Name("NSUbiquityIdentityDidChangeNotification"._bridgeToObjectiveC()) }
        @MainActor public static func makeMessage(_ notification: Notification) -> Self? { .init() }
        @MainActor public static func makeNotification(_ message: Self) -> Notification { Notification(name: name) }
    }
}
@F extension UserDefaults {
    public struct DidChangeMessage: NotificationCenter.AsyncMessage {
        public typealias Subject = UserDefaults
        public init() {}
        public static var name: Notification.Name { Notification.Name("NSUserDefaultsDidChangeNotification"._bridgeToObjectiveC()) }
        public static func makeMessage(_ notification: Notification) -> Self? { .init() }
        public static func makeNotification(_ message: Self) -> Notification { Notification(name: name) }
    }
}
@F extension NSMetadataQuery {
    public struct DidFinishGatheringMessage: NotificationCenter.AsyncMessage {
        public typealias Subject = NSMetadataQuery
        public init() {}
        public static var name: Notification.Name { Notification.Name("NSMetadataQueryDidFinishGatheringNotification"._bridgeToObjectiveC()) }
        public static func makeMessage(_ notification: Notification) -> Self? { .init() }
        public static func makeNotification(_ message: Self) -> Notification { Notification(name: name) }
    }
}

// MARK: reading

@F public protocol DecodableWithConfiguration {
    associatedtype DecodingConfiguration
    init(from decoder: Decoder, configuration: DecodingConfiguration) throws
}
@F public protocol EncodableWithConfiguration {
    associatedtype EncodingConfiguration
    func encode(to encoder: Encoder, configuration: EncodingConfiguration) throws
}
extension JSONDecoder {
    @_silgen_name("$s10Foundation11JSONDecoderC11allowsJSON5SbvsTj") public func wmAllowsJSON5(_ on: Bool) {}
}
@F extension String {
    public func data(using encoding: String.Encoding, allowLossyConversion: Bool = false) -> Data? {
        _bridgeToObjectiveC().wmData(Int(encoding.rawValue), lossy: allowLossyConversion).map { Data._unconditionallyBridgeFromObjectiveC($0) }
    }
}
@F extension NSCoder {
    public func decodeArrayOfObjects<T>(ofClass cls: T.Type, forKey key: String) -> [T]? where T: NSObject, T: NSSecureCoding { wmDecode(key._bridgeToObjectiveC()) as? [T] }
}

// MARK: decimals

extension Decimal {
    var number: Double {
        var v = 0.0
        let w = wmMantissa, m = [w.0, w.1, w.2, w.3, w.4, w.5, w.6, w.7]
        let exponent = Int(Int8(truncatingIfNeeded: wmBits)), length = Int(wmBits >> 8 & 15)
        for x in m.prefix(length).reversed() { v = v * 65536 + Double(x) }
        for _ in 0..<abs(exponent) { v = exponent < 0 ? v / 10 : v * 10 }
        return wmBits >> 12 & 1 != 0 ? -v : v
    }
}
@F extension Decimal {
    public struct FormatStyle: Codable, Hashable {
        var shape: NumberShape
        public init(locale: Locale = .autoupdatingCurrent) { shape = NumberShape(locale: locale) }
        public struct Currency: Codable, Hashable {
            var shape: NumberShape
            public let currencyCode: String
            public init(code: String, locale: Locale = .autoupdatingCurrent) { currencyCode = code; shape = NumberShape(unit: .currency(code, 0), locale: locale) }
        }
    }
}
@F extension Decimal.FormatStyle: FormatStyle {
    public func format(_ value: Decimal) -> String { shape.text(value.number, whole: false) }
    public func locale(_ locale: Locale) -> Self { var s = self; s.shape.locale = locale; return s }
}
@F extension Decimal.FormatStyle.Currency: FormatStyle {
    public func format(_ value: Decimal) -> String { shape.text(value.number, whole: false) }
    public func locale(_ locale: Locale) -> Self { var s = self; s.shape.locale = locale; return s }
}

// MARK: values that follow observable objects

@available(macOS 11, *) @_originallyDefinedIn(module: "Observation", macOS 11.1)
public struct Observations<Element: Sendable, Failure: Error>: AsyncSequence, @unchecked Sendable {
    let emit: () throws -> Element
    /// `emit` belongs to some actor; Machdock takes the main one.
    public init(_ emit: @escaping () throws -> Element) { self.emit = emit }
    public struct Iterator: AsyncIteratorProtocol {
        let emit: () throws -> Element
        var changes: AsyncStream<Void>.Iterator?
        public mutating func next() async throws -> Element? {
            if var c = changes { guard await c.next() != nil else { return nil }; changes = c }
            let f = emit
            let (v, s) = try await MainActor.run { () throws -> (Element, AsyncStream<Void>) in
                var signal: AsyncStream<Void>.Continuation!
                let s = AsyncStream<Void> { signal = $0 }
                let to = signal!
                let v = try withObservationTracking({ Result { try f() } }, onChange: { to.yield(()) }).get()
                return (v, s)
            }
            changes = s.makeAsyncIterator()
            return v
        }
        @_silgen_name("$s11Observation12ObservationsV8IteratorV4next9isolationxSgScA_pSgYi_tYaq_YKF")
        public mutating func wmNext(isolation: (any Actor)?) async throws -> Element? { try await next() }
    }
    public func makeAsyncIterator() -> Iterator { Iterator(emit: emit) }
}

extension CGRect: Hashable { public func hash(into h: inout Hasher) { h.combine(origin.x); h.combine(origin.y); h.combine(size.width); h.combine(size.height) } }
