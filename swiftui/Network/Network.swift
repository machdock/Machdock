// Machdock's own Network: endpoints, the state of the connection, and channels that report they are offline.
import Foundation
import _Concurrency
import Darwin

public protocol IPAddress: Hashable, CustomDebugStringConvertible, Sendable { var rawValue: Data { get }; init?(_ rawValue: Data, _ interface: NWInterface?); init?(_ string: String) }
public struct IPv4Address: IPAddress {
    let b: [UInt8]
    init(_ b: [UInt8]) { self.b = b }
    public init?(_ rawValue: Data, _ interface: NWInterface? = nil) { guard rawValue.count == 4 else { return nil }; b = (0..<rawValue.count).map { rawValue[rawValue.startIndex + $0] } }
    public init?(_ string: String) { let p = string.split(separator: ".").compactMap { UInt8($0) }; guard p.count == 4 else { return nil }; b = p }
    public var rawValue: Data { Data(b) }
    public var debugDescription: String { b.map { String($0) }.joined(separator: ".") }
    public static var any: IPv4Address { .init([0, 0, 0, 0]) }
    public static var loopback: IPv4Address { .init([127, 0, 0, 1]) }
    public static var broadcast: IPv4Address { .init([255, 255, 255, 255]) }
}
public struct IPv6Address: IPAddress {
    let b: [UInt8]
    init(_ b: [UInt8]) { self.b = b }
    public init?(_ rawValue: Data, _ interface: NWInterface? = nil) { guard rawValue.count == 16 else { return nil }; b = (0..<rawValue.count).map { rawValue[rawValue.startIndex + $0] } }
    public init?(_ string: String) {
        var out: [UInt8] = []
        var halves: [[UInt8]] = []
        var rest = Substring(string), cuts = 0
        func words(_ s: Substring) -> [UInt8]? {
            var o: [UInt8] = []
            for w in s.split(separator: ":") { guard let v = UInt16(w, radix: 16) else { return nil }; o += [UInt8(v >> 8), UInt8(v & 255)] }
            return o
        }
        var i = rest.startIndex
        while i < rest.endIndex {
            let n = rest.index(after: i)
            if rest[i] == ":", n < rest.endIndex, rest[n] == ":" { guard let w = words(rest[..<i]) else { return nil }; halves.append(w); rest = rest[rest.index(after: n)...]; i = rest.startIndex; cuts += 1 } else { i = n }
        }
        guard cuts < 2, let last = words(rest) else { return nil }
        halves.append(last)
        if cuts == 0 { out = last } else { out = halves[0] + [UInt8](repeating: 0, count: max(16 - halves[0].count - last.count, 0)) + last }
        guard out.count == 16 else { return nil }
        b = out
    }
    public var rawValue: Data { Data(b) }
    public var debugDescription: String { stride(from: 0, to: 16, by: 2).map { String(UInt16(b[$0]) << 8 | UInt16(b[$0 + 1]), radix: 16) }.joined(separator: ":") }
    public static var any: IPv6Address { .init([UInt8](repeating: 0, count: 16)) }
    public static var loopback: IPv6Address { .init([UInt8](repeating: 0, count: 15) + [1]) }
}

public enum NWError: Error, Equatable, CustomDebugStringConvertible {
    case posix(POSIXErrorCode), dns(Int32), tls(Int32), wifiAware(Int32)
    public var debugDescription: String { "Netzwerk nicht erreichbar" }
}
public struct NWInterface: Hashable, Sendable, CustomDebugStringConvertible {
    public enum InterfaceType: Sendable { case other, wifi, cellular, wiredEthernet, loopback }
    public let type: InterfaceType, name: String, index: Int
    public var debugDescription: String { name }
}
public enum NWEndpoint: Hashable, Sendable, CustomDebugStringConvertible {
    public enum Host: Hashable, Sendable, CustomDebugStringConvertible, ExpressibleByStringLiteral {
        case name(String, NWInterface?), ipv4(IPv4Address), ipv6(IPv6Address)
        public init(_ string: String) { if let a = IPv4Address(string) { self = .ipv4(a) } else if let a = IPv6Address(string) { self = .ipv6(a) } else { self = .name(string, nil) } }
        public init(stringLiteral value: String) { self.init(value) }
        public var debugDescription: String { switch self { case .name(let n, _): return n; case .ipv4(let a): return a.debugDescription; case .ipv6(let a): return a.debugDescription } }
        public var interface: NWInterface? { nil }
    }
    public struct Port: Hashable, Sendable, CustomDebugStringConvertible, ExpressibleByIntegerLiteral, RawRepresentable {
        public let rawValue: UInt16
        public init?(rawValue: UInt16) { self.rawValue = rawValue }
        public init?(_ string: String) { guard let v = UInt16(string) else { return nil }; rawValue = v }
        public init(integerLiteral value: UInt16) { rawValue = value }
        public var debugDescription: String { String(rawValue) }
        public static let any: Port = 0, http: Port = 80, https: Port = 443, ssh: Port = 22, smtp: Port = 25
    }
    case hostPort(host: Host, port: Port), service(name: String, type: String, domain: String, interface: NWInterface?), unix(path: String), url(URL), opaque(String)
    public var interface: NWInterface? { nil }
    public var debugDescription: String { switch self { case .hostPort(let h, let p): return "\(h):\(p)"; case .service(let n, let t, let d, _): return n + t + d; case .unix(let p): return p; case .url(let u): return u.absoluteString; case .opaque(let s): return s } }
}

// MARK: state of the connection

public struct NWPath: Equatable, Sendable, CustomDebugStringConvertible {
    public enum Status: Sendable { case satisfied, unsatisfied, requiresConnection }
    public enum UnsatisfiedReason: Sendable { case notAvailable, cellularDenied, wifiDenied, localNetworkDenied, vpnInactive }
    public var status: Status { .satisfied }
    public var unsatisfiedReason: UnsatisfiedReason { .notAvailable }
    public var availableInterfaces: [NWInterface] { [NWInterface(type: .wiredEthernet, name: "en0", index: 1)] }
    public var isExpensive: Bool { false }
    public var isConstrained: Bool { false }
    public var supportsIPv4: Bool { true }
    public var supportsIPv6: Bool { true }
    public var supportsDNS: Bool { true }
    public func usesInterfaceType(_ type: NWInterface.InterfaceType) -> Bool { type == .wiredEthernet }
    public var localEndpoint: NWEndpoint? { nil }
    public var remoteEndpoint: NWEndpoint? { nil }
    public var gateways: [NWEndpoint] { [] }
    public var debugDescription: String { "satisfied" }
    var dummy = 0
}
public final class NWPathMonitor: @unchecked Sendable {
    public var currentPath: NWPath { NWPath() }
    public var pathUpdateHandler: ((NWPath) -> Void)? { didSet { if let q = queue { tell(q) } } }
    public private(set) var queue: DispatchQueue?
    public init() {}
    public init(requiredInterfaceType: NWInterface.InterfaceType) {}
    public init(prohibitedInterfaceTypes: [NWInterface.InterfaceType]) {}
    func tell(_ q: DispatchQueue) { guard let f = pathUpdateHandler else { return }; dispatch_async(q) { f(NWPath()) } }
    public func start(queue: DispatchQueue) { self.queue = queue; tell(queue) }
    public func cancel() { queue = nil }
}

// MARK: connections

public class NWProtocolOptions {}
public class NWProtocolMetadata {}
public class NWParameters: CustomDebugStringConvertible {
    public var requiredInterfaceType = NWInterface.InterfaceType.other, requiredLocalEndpoint: NWEndpoint?, allowLocalEndpointReuse = false, includePeerToPeer = false, acceptLocalOnly = false
    public init() {}
    public static var tcp: NWParameters { NWParameters() }
    public static var udp: NWParameters { NWParameters() }
    public static var tls: NWParameters { NWParameters() }
    public var debugDescription: String { "NWParameters" }
}
public protocol NetworkProtocolOptions { associatedtype Metadata }
public protocol OneToOneProtocol: NetworkProtocolOptions {}
public protocol StreamProtocol: NetworkProtocolOptions {}
public struct TCP: OneToOneProtocol, StreamProtocol {
    public struct Metadata { public var endOfStream: Bool { true } }
    public init() {}
    var dummy = 0
    public func persistTimeout(_ value: UInt32) -> TCP { self }
    public func retransmitConnectionDropTime(_ value: UInt32) -> TCP { self }
    public func keepalive(idleTimeInSeconds: UInt32, count: UInt32, intervalInSeconds: UInt32) -> TCP { self }
    public func noDelay(_ value: Bool) -> TCP { self }
}
public protocol NWParametersProvider { var parameters: NWParameters { get } }
extension NWParametersProvider {
    public func localEndpoint(_ endpoint: NWEndpoint?) -> Self { parameters.requiredLocalEndpoint = endpoint; return self }
    public func requiredInterfaceType(_ type: NWInterface.InterfaceType) -> Self { parameters.requiredInterfaceType = type; return self }
}
public struct NWParametersBuilder<ApplicationProtocol: NetworkProtocolOptions, each BelowProtocols: NetworkProtocolOptions>: NWParametersProvider {
    public let parameters: NWParameters
    public init(_ builder: () -> (ApplicationProtocol, repeat each BelowProtocols)) { parameters = NWParameters() }
}
@resultBuilder public struct ProtocolStackBuilder<ApplicationProtocol: NetworkProtocolOptions, each BelowProtocols: NetworkProtocolOptions> {
    public static func buildBlock(_ a: ApplicationProtocol, _ b: repeat each BelowProtocols) -> (ApplicationProtocol, repeat each BelowProtocols) { (a, repeat each b) }
}
public protocol ListenerProvider {}

public class NetworkChannel<ApplicationProtocol: NetworkProtocolOptions> {}
extension NetworkChannel where ApplicationProtocol: StreamProtocol {
    public func send<D: DataProtocol>(_ content: D, endOfStream: Bool = false, metadata: () -> [NWProtocolMetadata] = { [] }) async throws { throw NWError.posix(.ENOTCONN) }
    public func receive(atLeast: Int = 1, atMost: Int) async throws -> (content: Data, metadata: ApplicationProtocol.Metadata) { throw NWError.posix(.ENOTCONN) }
}
public final class NetworkConnection<ApplicationProtocol: NetworkProtocolOptions>: NetworkChannel<ApplicationProtocol> {}
/// Programs may listen; nobody ever connects.
public final class NetworkListener<ApplicationProtocol: NetworkProtocolOptions>: @unchecked Sendable {
    public enum State { case setup, waiting(NWError), ready, failed(NWError), cancelled }
    var parameters: NWParameters
    public init(for provider: ListenerProvider?, using builder: NWParametersBuilder<ApplicationProtocol>) throws { parameters = builder.parameters }
    @_silgen_name("$s7Network0A8ListenerC13onStateUpdateyACyxGXDyAE_AC0D0Oyx_GtYbYAcF")
    public func wmOnState(_ f: @escaping @Sendable (NetworkListener<ApplicationProtocol>, State) -> Void) -> Self { self }
}
extension NetworkListener where ApplicationProtocol: OneToOneProtocol {
    @_silgen_name("$s7Network0A8ListenerCA2A05OneToC8ProtocolRzrlE3runyyyAA0A10ConnectionCyxGYaYbKYAcYaKF")
    public func wmRun(_ f: @escaping @Sendable (NetworkConnection<ApplicationProtocol>) async throws -> Void) async throws { while true { try await Task.sleep(nanoseconds: 3_600_000_000_000) } }
}
