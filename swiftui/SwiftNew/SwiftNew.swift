// Entry points newer Swift compilers call (Swift 6): the same functions with an extra "isolation" argument.
// Machdock runs them on the older concurrency library; the argument only names the actor the caller is on.
import Swift
import _Concurrency

@_silgen_name("$ss23withCheckedContinuation9isolation8function_xScA_pSgYi_SSyScCyxs5NeverOGXEtYalF")
public func checked<T>(isolation: (any Actor)?, function: String, _ body: (CheckedContinuation<T, Never>) -> Void) async -> T { await withCheckedContinuation(function: function, body) }
@_silgen_name("$ss31withCheckedThrowingContinuation9isolation8function_xScA_pSgYi_SSyScCyxs5Error_pGXEtYaKlF")
public func checkedThrowing<T>(isolation: (any Actor)?, function: String, _ body: (CheckedContinuation<T, Error>) -> Void) async throws -> T { try await withCheckedThrowingContinuation(function: function, body) }
@_silgen_name("$ss13withTaskGroup2of9returning9isolation4bodyq_xm_q_mScA_pSgYiq_ScGyxGzYaXEtYas8SendableRzr0_lF")
public func group<C: Sendable, R>(of: C.Type, returning: R.Type, isolation: (any Actor)?, body: (inout TaskGroup<C>) async -> R) async -> R { await withTaskGroup(of: of, returning: returning, body: body) }
@_silgen_name("$ss21withThrowingTaskGroup2of9returning9isolation4bodyq_xm_q_mScA_pSgYiq_Scgyxs5Error_pGzYaKXEtYaKs8SendableRzr0_lF")
public func groupThrowing<C: Sendable, R>(of: C.Type, returning: R.Type, isolation: (any Actor)?, body: (inout ThrowingTaskGroup<C, Error>) async throws -> R) async throws -> R { try await withThrowingTaskGroup(of: of, returning: returning, body: body) }
@_silgen_name("$ss31withThrowingDiscardingTaskGroup9returning9isolation4bodyxxm_ScA_pSgYixs0bcdE0Vys5Error_pGzYaKXEtYaKlF")
public func groupDiscarding<R>(returning: R.Type, isolation: (any Actor)?, body: (inout ThrowingDiscardingTaskGroup<Error>) async throws -> R) async throws -> R { try await withThrowingDiscardingTaskGroup(returning: returning, body: body) }
@_silgen_name("$ss27withTaskCancellationHandler9operation8onCancel9isolationxxyYaKXE_yyYbXEScA_pSgYitYaKlF")
public func cancellation<T>(operation: () async throws -> T, onCancel: @Sendable () -> Void, isolation: (any Actor)?) async throws -> T { try await withTaskCancellationHandler(operation: operation, onCancel: onCancel) }

extension TaskGroup {
    @_silgen_name("$sScG4next9isolationxSgScA_pSgYi_tYaF")
    public mutating func wmNext(isolation: (any Actor)?) async -> ChildTaskResult? { await next() }
}
extension ThrowingTaskGroup {
    @_silgen_name("$sScg4next9isolationxSgScA_pSgYi_tYaKF")
    public mutating func wmNext(isolation: (any Actor)?) async throws -> ChildTaskResult? { try await next() }
}
extension AsyncStream.Iterator {
    @_silgen_name("$sScS8IteratorV4next9isolationxSgScA_pSgYi_tYaF")
    public mutating func wmNext(isolation: (any Actor)?) async -> Element? { await next() }
}
extension ThrowingTaskGroup.Iterator {
    @_silgen_name("$sScg8IteratorV4next9isolationxSgScA_pSgYi_tYaq_YKF")
    public mutating func wmNext(isolation: (any Actor)?) async throws -> ChildTaskResult? { try await next() }
}
extension AsyncThrowingStream.Iterator {
    @_silgen_name("$sScs8IteratorV4next9isolationxSgScA_pSgYi_tYaq_YKF")
    public mutating func wmNext(isolation: (any Actor)?) async throws -> Element? { try await next() }
}
extension AsyncIteratorProtocol {
    /// The newer requirement. `failure` is where the caller expects the error.
    @_silgen_name("$sScI4next9isolation7ElementQzSgScA_pSgYi_tYa7FailureQzYKFTj")
    public mutating func wmNext(isolation: (any Actor)?, failure: UnsafeMutableRawPointer) async throws -> Element? {
        do { return try await next() } catch { failure.initializeMemory(as: Error.self, to: error); throw error }
    }
}
extension EnumeratedSequence: Collection where Base: Collection {
    public struct Index { let base: Base.Index; let offset: Int }
    public var startIndex: Index { Index(base: wmBase.startIndex, offset: 0) }
    public var endIndex: Index { Index(base: wmBase.endIndex, offset: wmBase.count) }
    public subscript(i: Index) -> (offset: Int, element: Base.Element) { (i.offset, wmBase[i.base]) }
    public func index(after i: Index) -> Index { Index(base: wmBase.index(after: i.base), offset: i.offset + 1) }
    public var count: Int { wmBase.count }
    /// `_base` is the only stored value.
    var wmBase: Base { withUnsafePointer(to: self) { UnsafeRawPointer($0).assumingMemoryBound(to: Base.self).pointee } }
}
extension EnumeratedSequence.Index: Comparable {
    public static func == (a: Self, b: Self) -> Bool { a.base == b.base }
    public static func < (a: Self, b: Self) -> Bool { a.base < b.base }
}
extension EnumeratedSequence: BidirectionalCollection where Base: BidirectionalCollection & RandomAccessCollection { public func index(before i: Index) -> Index { Index(base: wmBase.index(before: i.base), offset: (i.offset == Int.max ? wmBase.count : i.offset) - 1) } }
extension EnumeratedSequence: RandomAccessCollection where Base: RandomAccessCollection {}
extension TaskLocal {
    @_silgen_name("$ss9TaskLocalC9withValue_9operation9isolation4file4lineqd__x_qd__yYaKXEScA_pSgYiSSSutYaKlF")
    public func wmWithValue<R>(_ value: Value, operation: () async throws -> R, isolation: (any Actor)?, file: String, line: UInt) async throws -> R { try await withValue(value, operation: operation, file: file, line: line) }
    @_silgen_name("$ss9TaskLocalC13withValueImpl_9operation9isolation4file4lineqd__xn_qd__yYaKXEScA_pSgYiSSSutYaKlF")
    public func wmWithValueImpl<R>(_ value: __owned Value, operation: () async throws -> R, isolation: (any Actor)?, file: String, line: UInt) async throws -> R { try await withValue(value, operation: operation, file: file, line: line) }
}
