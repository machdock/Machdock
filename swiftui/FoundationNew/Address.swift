import Foundation
import Swift
import _Concurrency

func wait<T>(_ f: (CheckedContinuation<T, Error>) -> Void) async throws -> T { try await withCheckedThrowingContinuation(f) }

@F extension URL {
    public enum DirectoryHint: Hashable { case isDirectory, notDirectory, checkFileSystem, inferFromPath }
    static func isFolder(_ path: String, _ hint: DirectoryHint) -> Bool {
        switch hint {
        case .isDirectory: return true
        case .notDirectory: return false
        case .inferFromPath: return path.hasSuffix("/")
        case .checkFileSystem: var d: Int8 = 0; return FileManager.default.fileExists(atPath: path as NSString, isDirectory: &d) && d != 0
        }
    }
    static func expand(_ p: String) -> String { p == "~" || p.hasPrefix("~/") ? (NSHomeDirectory() as String) + p.dropFirst() : p }
    public init(filePath path: String, directoryHint: DirectoryHint = .inferFromPath, relativeTo base: URL? = nil) {
        let p = URL.expand(path)
        self.init(fileURLWithPath: p, isDirectory: URL.isFolder(p, directoryHint), relativeTo: base)
    }
    public init(string: String, encodingInvalidCharacters: Bool) throws { guard let u = URL(string: string) else { throw ParseError(text: string) }; self = u }
    public init(for directory: FileManager.SearchPathDirectory, in domain: FileManager.SearchPathDomainMask, appropriateFor url: URL? = nil, create shouldCreate: Bool = false) throws {
        self = try FileManager.default.url(for: directory, in: domain, appropriateFor: url.map { $0 as NSURL }, create: shouldCreate) as URL
    }
    public func appending<S>(path: S, directoryHint: DirectoryHint = .inferFromPath) -> URL where S: StringProtocol {
        let p = String(path), clean = p.hasPrefix("/") ? String(p.dropFirst()) : p
        if directoryHint == .checkFileSystem { let u = appendingPathComponent(clean, isDirectory: false); return URL.isFolder(u.path, .checkFileSystem) ? appendingPathComponent(clean, isDirectory: true) : u }
        return clean.isEmpty ? self : appendingPathComponent(clean, isDirectory: URL.isFolder(p, directoryHint))
    }
    public func appending<S>(component: S, directoryHint: DirectoryHint = .inferFromPath) -> URL where S: StringProtocol {
        appending(path: String(component).split(separator: "/", omittingEmptySubsequences: false).joined(separator: "%2F"), directoryHint: directoryHint)
    }
    public func appending<S>(components: S..., directoryHint: DirectoryHint = .inferFromPath) -> URL where S: StringProtocol {
        var u = self
        for (i, c) in components.enumerated() { u = u.appending(path: c, directoryHint: i == components.count - 1 ? directoryHint : .isDirectory) }
        return u
    }
    public mutating func append<S>(path: S, directoryHint: DirectoryHint = .inferFromPath) where S: StringProtocol { self = appending(path: path, directoryHint: directoryHint) }
    public mutating func append<S>(component: S, directoryHint: DirectoryHint = .inferFromPath) where S: StringProtocol { self = appending(component: component, directoryHint: directoryHint) }
    public mutating func append<S>(components: S..., directoryHint: DirectoryHint = .inferFromPath) where S: StringProtocol {
        for (i, c) in components.enumerated() { append(path: c, directoryHint: i == components.count - 1 ? directoryHint : .isDirectory) }
    }
    public func path(percentEncoded: Bool = true) -> String {
        let p = path + (hasDirectoryPath && !path.hasSuffix("/") ? "/" : "")
        guard percentEncoded else { return p }
        var s = absoluteString
        if let r = scheme, s.hasPrefix(r + "://") { s.removeFirst(r.count + 3); s = String(s.drop { $0 != "/" }) }
        return String(s.prefix { $0 != "?" && $0 != "#" })
    }
    public func host(percentEncoded: Bool = true) -> String? { host }
    public func query(percentEncoded: Bool = true) -> String? { query }
    static func known(_ d: FileManager.SearchPathDirectory, _ m: FileManager.SearchPathDomainMask = .userDomainMask) -> URL {
        (try? FileManager.default.url(for: d, in: m, appropriateFor: nil, create: false) as URL) ?? homeDirectory
    }
    public static var homeDirectory: URL { URL(fileURLWithPath: NSHomeDirectory() as String, isDirectory: true) }
    public static var temporaryDirectory: URL { URL(fileURLWithPath: NSTemporaryDirectory() as String, isDirectory: true) }
    public static var applicationDirectory: URL { known(.applicationDirectory, .localDomainMask) }
    public static var applicationSupportDirectory: URL { known(.applicationSupportDirectory) }
    public static var cachesDirectory: URL { known(.cachesDirectory) }
    public static var documentsDirectory: URL { known(.documentDirectory) }
    public static var desktopDirectory: URL { known(.desktopDirectory) }
    public static var downloadsDirectory: URL { known(.downloadsDirectory) }
    public static var libraryDirectory: URL { known(.libraryDirectory) }

    public struct FormatStyle: Codable, Hashable {
        public struct ComponentDisplayOption: Codable, Hashable { var shown: Bool; public static var always: Self { .init(shown: true) }; public static var never: Self { .init(shown: false) } }
        var scheme = true, host = true, path = true, query = false
        public init() {}
        func with(_ f: (inout Self) -> Void) -> Self { var s = self; f(&s); return s }
        public func scheme(_ o: ComponentDisplayOption) -> Self { with { $0.scheme = o.shown } }
        public func host(_ o: ComponentDisplayOption) -> Self { with { $0.host = o.shown } }
        public func path(_ o: ComponentDisplayOption) -> Self { with { $0.path = o.shown } }
        public func query(_ o: ComponentDisplayOption) -> Self { with { $0.query = o.shown } }
    }
    public func formatted() -> String { FormatStyle().format(self) }
    public func formatted<F>(_ style: F) -> F.FormatOutput where F: FoundationNew.FormatStyle, F.FormatInput == URL { style.format(self) }
}
@F extension URL.FormatStyle: FormatStyle {
    public func format(_ u: URL) -> String {
        var s = ""
        if scheme, let v = u.scheme { s += v + "://" }
        if host, let v = u.host { s += v }
        if path { s += u.path }
        if query, let v = u.query { s += "?" + v }
        return s
    }
}
@F extension FormatStyle where Self == URL.FormatStyle { public static var url: Self { Self() } }

@F extension URLSession {
    final class Running: @unchecked Sendable { var task: URLSessionTask? }
    public func data(for request: URLRequest, delegate: URLSessionTaskDelegate? = nil) async throws -> (Data, URLResponse) {
        let box = Running()
        return try await withTaskCancellationHandler(operation: {
            try await wait { c in
                let t = dataTask(with: request._bridgeToObjectiveC()) { d, r, e in
                    if let e = e { c.resume(throwing: unsafeBitCast(e, to: Error.self)) } else { c.resume(returning: (Data._unconditionallyBridgeFromObjectiveC(d), r!)) }
                }
                box.task = t; t.resume()
            }
        }, onCancel: { box.task?.cancel() })
    }
    public func data(from url: URL, delegate: URLSessionTaskDelegate? = nil) async throws -> (Data, URLResponse) { try await data(for: URLRequest(url: url), delegate: delegate) }
}
@F extension URLSession {
    /// The answer arrives whole and is then handed out byte by byte.
    public struct AsyncBytes: AsyncSequence {
        public typealias Element = UInt8
        let data: [UInt8]
        public let task: URLSessionDataTask
        public struct AsyncIterator: AsyncIteratorProtocol {
            var base: IndexingIterator<[UInt8]>
            public mutating func next() async throws -> UInt8? { base.next() }
        }
        public func makeAsyncIterator() -> AsyncIterator { AsyncIterator(base: data.makeIterator()) }
    }
    public func bytes(for request: URLRequest, delegate: URLSessionTaskDelegate? = nil) async throws -> (AsyncBytes, URLResponse) {
        let (d, r) = try await data(for: request, delegate: delegate)
        return (AsyncBytes(data: (0..<d.count).map { d[d.startIndex + $0] }, task: dataTask(with: request._bridgeToObjectiveC())), r)
    }
    public func bytes(from url: URL, delegate: URLSessionTaskDelegate? = nil) async throws -> (AsyncBytes, URLResponse) { try await bytes(for: URLRequest(url: url), delegate: delegate) }
}
@F extension FileHandle {
    public func read(upToCount count: Int) throws -> Data? {
        let d = Data._unconditionallyBridgeFromObjectiveC(readData(ofLength: count))
        return d.count == 0 ? nil : d
    }
}
@F extension NotificationCenter {
    public final class Notifications: AsyncSequence, @unchecked Sendable {
        public typealias Element = Notification
        let center: NotificationCenter, name: Notification.Name, object: AnyObject?
        init(center: NotificationCenter, name: Notification.Name, object: AnyObject?) { self.center = center; self.name = name; self.object = object }
        final class Token: @unchecked Sendable { let center: NotificationCenter, token: Any; init(_ c: NotificationCenter, _ t: Any) { center = c; token = t }; deinit { center.removeObserver(token) } }
        public struct Iterator: AsyncIteratorProtocol {
            var base: AsyncStream<Notification>.Iterator
            let token: Token
            public mutating func next() async -> Notification? { await base.next() }
        }
        public func makeAsyncIterator() -> Iterator {
            var token: Token!
            let s = AsyncStream<Notification> { c in
                token = Token(center, center.addObserver(forName: name, object: object, queue: nil) { c.yield(Notification._unconditionallyBridgeFromObjectiveC($0)) })
            }
            return Iterator(base: s.makeAsyncIterator(), token: token)
        }
    }
    public func notifications(named name: Notification.Name, object: AnyObject? = nil) -> Notifications { Notifications(center: self, name: name, object: object) }
}
