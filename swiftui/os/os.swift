// Machdock's own version of the Swift layer over os_log. Log text goes nowhere, as on a Mac without a log reader.
import os_c

public func os_log(_ type: os_log_type_t, dso: UnsafeRawPointer = #dsohandle, log: OS_os_log = .default, _ message: StaticString, _ args: CVarArg...) {}
public func os_log(_ message: StaticString, dso: UnsafeRawPointer? = #dsohandle, log: OS_os_log = .default, type: os_log_type_t = .default, _ args: CVarArg...) {}

extension os_log_type_t {
    public static var `default`: os_log_type_t { os_log_type_t(rawValue: 0x00) }
    public static var info: os_log_type_t { os_log_type_t(rawValue: 0x01) }
    public static var debug: os_log_type_t { os_log_type_t(rawValue: 0x02) }
    public static var error: os_log_type_t { os_log_type_t(rawValue: 0x10) }
    public static var fault: os_log_type_t { os_log_type_t(rawValue: 0x11) }
}
private let shared = OS_os_log()
extension OS_os_log {
    public static var `default`: OS_os_log { shared }
    public static var disabled: OS_os_log { shared }
    public convenience init(subsystem: String, category: String) { self.init() }
}
public struct Logger {
    public let logObject: OS_os_log
    public init(subsystem: String, category: String) { logObject = shared }
    public init() { logObject = shared }
    public init(_ logObj: OS_os_log) { logObject = logObj }
}
@_silgen_name("os_unfair_lock_lock") func lockIt(_ l: UnsafeMutablePointer<UInt32>)
@_silgen_name("os_unfair_lock_unlock") func unlockIt(_ l: UnsafeMutablePointer<UInt32>)
@_silgen_name("os_unfair_lock_trylock") func tryIt(_ l: UnsafeMutablePointer<UInt32>) -> Bool
@frozen public struct OSAllocatedUnfairLock<State>: @unchecked Sendable {
    @usableFromInline let __lock: ManagedBuffer<State, UInt32>
    public init(uncheckedState initialState: State) {
        __lock = ManagedBuffer<State, UInt32>.create(minimumCapacity: 1) { b in b.withUnsafeMutablePointerToElements { $0.initialize(to: 0) }; return initialState }
    }
    public func withLockUnchecked<R>(_ body: (inout State) throws -> R) rethrows -> R {
        try __lock.withUnsafeMutablePointers { s, l in lockIt(l); defer { unlockIt(l) }; return try body(&s.pointee) }
    }
    public func withLock<R>(_ body: @Sendable (inout State) throws -> R) rethrows -> R where R: Sendable { try withLockUnchecked(body) }
    public func withLockIfAvailable<R>(_ body: @Sendable (inout State) throws -> R) rethrows -> R? where R: Sendable {
        try __lock.withUnsafeMutablePointers { s, l in guard tryIt(l) else { return nil }; defer { unlockIt(l) }; return try body(&s.pointee) }
    }
}
extension OSAllocatedUnfairLock where State: Sendable { public init(initialState: State) { self.init(uncheckedState: initialState) } }
extension OSAllocatedUnfairLock where State == () {
    public init() { self.init(uncheckedState: ()) }
    public func lock() { __lock.withUnsafeMutablePointerToElements { lockIt($0) } }
    public func unlock() { __lock.withUnsafeMutablePointerToElements { unlockIt($0) } }
    public func lockIfAvailable() -> Bool { __lock.withUnsafeMutablePointerToElements { tryIt($0) } }
}
