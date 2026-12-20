// Conditions written with #Predicate: a tree of small expressions that is simply evaluated.
import Foundation
import Swift

@F public struct PredicateBindings {
    var values: [PredicateExpressions.VariableID: Any] = [:]
    public init<each T>(_ value: repeat (PredicateExpressions.Variable<each T>, each T)) { func put<V>(_ p: (PredicateExpressions.Variable<V>, V)) { values[p.0.key] = p.1 }; repeat put(each value) }
    public subscript<T>(_ variable: PredicateExpressions.Variable<T>) -> T? { get { values[variable.key] as? T } set { values[variable.key] = newValue } }
}
@F public struct PredicateError: Error, Hashable {
    let n: Int
    public static let undefinedVariable = PredicateError(n: 0), forceUnwrapFailure = PredicateError(n: 1), forceCastFailure = PredicateError(n: 2), invalidInput = PredicateError(n: 3)
}
@F public protocol PredicateExpression<Output> { associatedtype Output; func evaluate(_ bindings: PredicateBindings) throws -> Output }
@F public protocol StandardPredicateExpression<Output>: PredicateExpression {}

@F public struct Predicate<each Input>: @unchecked Sendable {
    public let variable: (repeat PredicateExpressions.Variable<each Input>)
    let test: (PredicateBindings) throws -> Bool
    public init(_ builder: (repeat PredicateExpressions.Variable<each Input>) -> any StandardPredicateExpression<Bool>) {
        let v = (repeat PredicateExpressions.Variable<each Input>())
        variable = v
        let e = builder(repeat each v)
        test = { try e.evaluate($0) }
    }
    public func evaluate(_ input: repeat each Input) throws -> Bool { try test(PredicateBindings(repeat (each variable, each input))) }
}

@F public enum PredicateExpressions {
    public struct VariableID: Hashable { let n: ObjectIdentifier; let keep: Token; public static func == (a: Self, b: Self) -> Bool { a.n == b.n }; public func hash(into h: inout Hasher) { h.combine(n) } }
    final class Token {}
    public struct Variable<Output>: StandardPredicateExpression {
        public let key: VariableID
        public init() { let t = Token(); key = VariableID(n: ObjectIdentifier(t), keep: t) }
        public func evaluate(_ b: PredicateBindings) throws -> Output { guard let v = b.values[key] else { throw PredicateError.undefinedVariable }; return v as! Output }
    }
    public struct KeyPath<Root: PredicateExpression, Output>: PredicateExpression {
        public let root: Root, keyPath: Swift.KeyPath<Root.Output, Output>
        public func evaluate(_ b: PredicateBindings) throws -> Output { try root.evaluate(b)[keyPath: keyPath] }
    }
    public struct Value<Output>: StandardPredicateExpression { public let value: Output; public init(_ value: Output) { self.value = value }; public func evaluate(_ b: PredicateBindings) -> Output { value } }
    public struct NilLiteral<Wrapped>: StandardPredicateExpression { public init() {}; public func evaluate(_ b: PredicateBindings) -> Wrapped? { nil } }
    public struct Equal<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output == RHS.Output, LHS.Output: Equatable {
        public let lhs: LHS, rhs: RHS
        public func evaluate(_ b: PredicateBindings) throws -> Bool { try lhs.evaluate(b) == rhs.evaluate(b) }
    }
    public struct NotEqual<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output == RHS.Output, LHS.Output: Equatable {
        public let lhs: LHS, rhs: RHS
        public func evaluate(_ b: PredicateBindings) throws -> Bool { try lhs.evaluate(b) != rhs.evaluate(b) }
    }
    public struct Comparison<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output == RHS.Output, LHS.Output: Comparable {
        public enum Operator: Sendable { case lessThan, lessThanOrEqual, greaterThan, greaterThanOrEqual }
        public let op: Operator, lhs: LHS, rhs: RHS
        public func evaluate(_ b: PredicateBindings) throws -> Bool {
            let l = try lhs.evaluate(b), r = try rhs.evaluate(b)
            switch op { case .lessThan: return l < r; case .lessThanOrEqual: return l <= r; case .greaterThan: return l > r; case .greaterThanOrEqual: return l >= r }
        }
    }
    public struct Conjunction<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output == Bool, RHS.Output == Bool { public let lhs: LHS, rhs: RHS; public func evaluate(_ b: PredicateBindings) throws -> Bool { try lhs.evaluate(b) && rhs.evaluate(b) } }
    public struct Disjunction<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output == Bool, RHS.Output == Bool { public let lhs: LHS, rhs: RHS; public func evaluate(_ b: PredicateBindings) throws -> Bool { try lhs.evaluate(b) || rhs.evaluate(b) } }
    public struct Negation<Wrapped: PredicateExpression>: PredicateExpression where Wrapped.Output == Bool { public let wrapped: Wrapped; public func evaluate(_ b: PredicateBindings) throws -> Bool { try !wrapped.evaluate(b) } }
    public struct SequenceContains<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output: Sequence, LHS.Output.Element: Equatable, RHS.Output == LHS.Output.Element { public let sequence: LHS, element: RHS; public func evaluate(_ b: PredicateBindings) throws -> Bool { let e = try element.evaluate(b); return try sequence.evaluate(b).contains { $0 == e } } }
    public struct NilCoalesce<LHS: PredicateExpression, RHS: PredicateExpression>: PredicateExpression where LHS.Output == RHS.Output? { public let lhs: LHS, rhs: RHS; public func evaluate(_ b: PredicateBindings) throws -> RHS.Output { try lhs.evaluate(b) ?? rhs.evaluate(b) } }
    public struct ForcedUnwrap<Inner: PredicateExpression, Wrapped>: PredicateExpression where Inner.Output == Wrapped? { public let inner: Inner; public func evaluate(_ b: PredicateBindings) throws -> Wrapped { guard let v = try inner.evaluate(b) else { throw PredicateError.forceUnwrapFailure }; return v } }
    public struct OptionalFlatMap<LHS: PredicateExpression, Wrapped, RHS: PredicateExpression, Result>: PredicateExpression where LHS.Output == Wrapped? {
        public typealias Output = Result?
        public let wrapped: LHS, transform: RHS, variable: Variable<Wrapped>
        let last: (RHS.Output) -> Result?
        public func evaluate(_ b: PredicateBindings) throws -> Result? {
            guard let v = try wrapped.evaluate(b) else { return nil }
            var inner = b
            inner.values[variable.key] = v
            return last(try transform.evaluate(inner))
        }
    }
    public static func build_Arg<T>(_ arg: T) -> Value<T> { Value(arg) }
    public static func build_Arg<T: PredicateExpression>(_ arg: T) -> T { arg }
    public static func build_NilLiteral<Wrapped>() -> NilLiteral<Wrapped> { .init() }
    public static func build_KeyPath<Root: PredicateExpression, Value>(root: Root, keyPath: Swift.KeyPath<Root.Output, Value>) -> KeyPath<Root, Value> { .init(root: root, keyPath: keyPath) }
    public static func build_Equal<LHS, RHS>(lhs: LHS, rhs: RHS) -> Equal<LHS, RHS> { .init(lhs: lhs, rhs: rhs) }
    public static func build_NotEqual<LHS, RHS>(lhs: LHS, rhs: RHS) -> NotEqual<LHS, RHS> { .init(lhs: lhs, rhs: rhs) }
    public static func build_Comparison<LHS, RHS>(lhs: LHS, rhs: RHS, op: Comparison<LHS, RHS>.Operator) -> Comparison<LHS, RHS> { .init(op: op, lhs: lhs, rhs: rhs) }
    public static func build_Conjunction<LHS, RHS>(lhs: LHS, rhs: RHS) -> Conjunction<LHS, RHS> { .init(lhs: lhs, rhs: rhs) }
    public static func build_Disjunction<LHS, RHS>(lhs: LHS, rhs: RHS) -> Disjunction<LHS, RHS> { .init(lhs: lhs, rhs: rhs) }
    public static func build_Negation<T>(_ wrapped: T) -> Negation<T> { .init(wrapped: wrapped) }
    public static func build_contains<LHS, RHS>(_ lhs: LHS, _ rhs: RHS) -> SequenceContains<LHS, RHS> { .init(sequence: lhs, element: rhs) }
    public static func build_NilCoalesce<LHS, RHS>(lhs: LHS, rhs: RHS) -> NilCoalesce<LHS, RHS> { .init(lhs: lhs, rhs: rhs) }
    public static func build_ForcedUnwrap<Inner, Wrapped>(_ inner: Inner) -> ForcedUnwrap<Inner, Wrapped> { .init(inner: inner) }
    public static func build_flatMap<LHS, RHS, Wrapped, Result>(_ wrapped: LHS, _ builder: (Variable<Wrapped>) -> RHS) -> OptionalFlatMap<LHS, Wrapped, RHS, Result> where LHS.Output == Wrapped?, RHS.Output == Result? {
        let v = Variable<Wrapped>()
        return .init(wrapped: wrapped, transform: builder(v), variable: v, last: { $0 })
    }
    public static func build_flatMap<LHS, RHS, Wrapped, Result>(_ wrapped: LHS, _ builder: (Variable<Wrapped>) -> RHS) -> OptionalFlatMap<LHS, Wrapped, RHS, Result> where LHS.Output == Wrapped?, RHS.Output == Result {
        let v = Variable<Wrapped>()
        return .init(wrapped: wrapped, transform: builder(v), variable: v, last: { $0 })
    }
}
@F extension PredicateExpressions.KeyPath: StandardPredicateExpression where Root: StandardPredicateExpression {}
@F extension PredicateExpressions.Equal: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.NotEqual: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.Comparison: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.Conjunction: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.Disjunction: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.Negation: StandardPredicateExpression where Wrapped: StandardPredicateExpression {}
@F extension PredicateExpressions.SequenceContains: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.NilCoalesce: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
@F extension PredicateExpressions.ForcedUnwrap: StandardPredicateExpression where Inner: StandardPredicateExpression {}
@F extension PredicateExpressions.OptionalFlatMap: StandardPredicateExpression where LHS: StandardPredicateExpression, RHS: StandardPredicateExpression {}
