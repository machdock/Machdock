import Foundation
import Swift

@F @frozen public enum SortOrder: Hashable, Codable {
    case forward, reverse
    public static func == (a: SortOrder, b: SortOrder) -> Bool {
        switch (a, b) { case (.forward, .forward), (.reverse, .reverse): return true; default: return false }
    }
    public func hash(into h: inout Hasher) { switch self { case .forward: h.combine(0); case .reverse: h.combine(1) } }
    public init(from d: Decoder) throws { self = try d.singleValueContainer().decode(Bool.self) ? .forward : .reverse }
    public func encode(to e: Encoder) throws { var c = e.singleValueContainer(); try c.encode(self == .forward) }
}
extension ComparisonResult {
    func ordered(_ o: SortOrder) -> ComparisonResult {
        if o == .forward { return self }
        switch self { case .orderedAscending: return .orderedDescending; case .orderedDescending: return .orderedAscending; default: return .orderedSame }
    }
}
@F public protocol SortComparator<Compared>: Hashable {
    associatedtype Compared
    var order: SortOrder { get set }
    func compare(_ lhs: Compared, _ rhs: Compared) -> ComparisonResult
}
@F public struct ComparableComparator<Compared>: SortComparator where Compared: Comparable {
    public var order: SortOrder
    public init(order: SortOrder = .forward) { self.order = order }
    public func compare(_ a: Compared, _ b: Compared) -> ComparisonResult { compareValues(a, b).ordered(order) }
}
func compareValues<T: Comparable>(_ a: T, _ b: T) -> ComparisonResult { a < b ? .orderedAscending : a > b ? .orderedDescending : .orderedSame }

@F public struct KeyPathComparator<Compared>: SortComparator {
    public let keyPath: PartialKeyPath<Compared>
    public var order: SortOrder
    let run: (Compared, Compared) -> ComparisonResult
    public init<Value>(_ keyPath: KeyPath<Compared, Value>, order: SortOrder = .forward) where Value: Comparable {
        self.keyPath = keyPath; self.order = order
        run = { compareValues($0[keyPath: keyPath], $1[keyPath: keyPath]) }
    }
    public init<Value>(_ keyPath: KeyPath<Compared, Value?>, order: SortOrder = .forward) where Value: Comparable {
        self.keyPath = keyPath; self.order = order
        run = { l, r in
            switch (l[keyPath: keyPath], r[keyPath: keyPath]) {
            case (nil, nil): return .orderedSame
            case (nil, _): return .orderedAscending
            case (_, nil): return .orderedDescending
            case (let a?, let b?): return compareValues(a, b)
            }
        }
    }
    public init<Value, Comparator>(_ keyPath: KeyPath<Compared, Value>, comparator: Comparator) where Value == Comparator.Compared, Comparator: SortComparator {
        self.keyPath = keyPath; order = comparator.order
        var c = comparator; c.order = .forward
        run = { [c] in c.compare($0[keyPath: keyPath], $1[keyPath: keyPath]) }
    }
    public init<Value, Comparator>(_ keyPath: KeyPath<Compared, Value>, comparator: Comparator, order: SortOrder) where Value == Comparator.Compared, Comparator: SortComparator {
        self.init(keyPath, comparator: comparator); self.order = order
    }
    public static func == (a: KeyPathComparator, b: KeyPathComparator) -> Bool { a.keyPath == b.keyPath && a.order == b.order }
    public func hash(into h: inout Hasher) { h.combine(keyPath); h.combine(order) }
    public func compare(_ a: Compared, _ b: Compared) -> ComparisonResult { run(a, b).ordered(order) }
}
@F extension String {
    public struct StandardComparator: SortComparator, Codable {
        var kind: Int
        public var order: SortOrder
        public static var localizedStandard: StandardComparator { StandardComparator(kind: 0, order: .forward) }
        public static var localized: StandardComparator { StandardComparator(kind: 1, order: .forward) }
        public static var lexical: StandardComparator { StandardComparator(kind: 2, order: .forward) }
        public func compare(_ a: String, _ b: String) -> ComparisonResult { String.order(a, b, kind).ordered(order) }
        public typealias Compared = String
    }
    public struct Comparator: SortComparator, Codable {
        var kind: Int
        public var order: SortOrder
        public init(_ c: StandardComparator) { kind = c.kind; order = c.order }
        public func compare(_ a: String, _ b: String) -> ComparisonResult { String.order(a, b, kind).ordered(order) }
        public typealias Compared = String
    }
    static func order(_ a: String, _ b: String, _ kind: Int) -> ComparisonResult {
        switch kind {
        case 0: return a._bridgeToObjectiveC().localizedStandardCompare(b as NSString)
        case 1: return a._bridgeToObjectiveC().localizedCaseInsensitiveCompare(b as NSString)
        default: return compareValues(a, b)
        }
    }
}
@F extension SortComparator where Self == String.Comparator {
    public static var localizedStandard: String.Comparator { String.Comparator(.localizedStandard) }
    public static var localized: String.Comparator { String.Comparator(.localized) }
}
@F extension Sequence {
    public func sorted<Comparator>(using comparator: Comparator) -> [Element] where Comparator: SortComparator, Element == Comparator.Compared {
        sorted { comparator.compare($0, $1) == .orderedAscending }
    }
    public func sorted<S, Comparator>(using comparators: S) -> [Element] where S: Sequence, Comparator == S.Element, Element == Comparator.Compared, Comparator: SortComparator {
        let all = Array(comparators)
        return sorted { a, b in
            for c in all { let r = c.compare(a, b); if r != .orderedSame { return r == .orderedAscending } }
            return false
        }
    }
}
@F extension Sequence {
    public func compare<Comparator>(_ a: Comparator.Compared, _ b: Comparator.Compared) -> ComparisonResult where Comparator: SortComparator, Comparator == Element {
        for c in self { let r = c.compare(a, b); if r != .orderedSame { return r } }
        return .orderedSame
    }
}
@F extension MutableCollection where Self: RandomAccessCollection {
    public mutating func sort<Comparator>(using comparator: Comparator) where Comparator: SortComparator, Element == Comparator.Compared {
        sort { comparator.compare($0, $1) == .orderedAscending }
    }
    public mutating func sort<S, Comparator>(using comparators: S) where S: Sequence, Comparator == S.Element, Element == Comparator.Compared, Comparator: SortComparator {
        let all = Array(comparators)
        sort { a, b in
            for c in all { let r = c.compare(a, b); if r != .orderedSame { return r == .orderedAscending } }
            return false
        }
    }
}
@available(macOS 11, *) extension Never: SortComparator {
    public typealias Compared = Never
    public var order: SortOrder { get { fatalError() } set {} }
    public func compare(_ a: Never, _ b: Never) -> ComparisonResult { .orderedSame }
}

@F public struct SortDescriptor<Compared>: SortComparator {
    public let keyPath: PartialKeyPath<Compared>?
    public var order: SortOrder
    let run: (Compared, Compared) -> ComparisonResult
    init(_ k: PartialKeyPath<Compared>, _ o: SortOrder, _ r: @escaping (Compared, Compared) -> ComparisonResult) { keyPath = k; order = o; run = r }
    public init<Value>(_ keyPath: KeyPath<Compared, Value>, order: SortOrder = .forward) where Value: Comparable { self.init(keyPath, order) { compareValues($0[keyPath: keyPath], $1[keyPath: keyPath]) } }
    public init<Value>(_ keyPath: KeyPath<Compared, Value?>, order: SortOrder = .forward) where Value: Comparable {
        let k = KeyPathComparator(keyPath)
        self.init(keyPath, order) { k.compare($0, $1) }
    }
    public init(_ keyPath: KeyPath<Compared, String>, comparator: String.StandardComparator = .localizedStandard) {
        var c = comparator
        let o = c.order
        c.order = .forward
        self.init(keyPath, o) { [c] in c.compare($0[keyPath: keyPath], $1[keyPath: keyPath]) }
    }
    public init(_ keyPath: KeyPath<Compared, String>, comparator: String.StandardComparator = .localizedStandard, order: SortOrder) { self.init(keyPath, comparator: comparator); self.order = order }
    public static func == (a: SortDescriptor, b: SortDescriptor) -> Bool { a.keyPath == b.keyPath && a.order == b.order }
    public func hash(into h: inout Hasher) { h.combine(keyPath); h.combine(order) }
    public func compare(_ a: Compared, _ b: Compared) -> ComparisonResult { run(a, b).ordered(order) }
}
