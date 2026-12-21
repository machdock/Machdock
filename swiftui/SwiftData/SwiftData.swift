// Machdock's own SwiftData: models are kept in memory and written to one file next to where Apple's store would be.
import Foundation
import FoundationNew
import Observation
import _Concurrency

public struct PersistentIdentifier: Hashable, Identifiable, Codable, Sendable, Comparable {
    let entity: String, key: String
    public var id: PersistentIdentifier { self }
    public var entityName: String { entity }
    public var storeIdentifier: String? { nil }
    public static func < (a: Self, b: Self) -> Bool { a.key < b.key }
    public static func == (a: Self, b: Self) -> Bool { a.key == b.key }
    public func hash(into h: inout Hasher) { h.combine(key) }
}

// MARK: what models look like

public protocol SchemaProperty: Hashable, Codable, Sendable {}
public class Schema: @unchecked Sendable {
    public struct Version: Hashable, Codable, Sendable { let a: Int, b: Int, c: Int; public init(_ major: Int, _ minor: Int, _ patch: Int) { a = major; b = minor; c = patch } }
    public struct PropertyMetadata {
        let name: String, keypath: AnyKeyPath, defaultValue: Any?, metadata: (any SchemaProperty)?
        public init(name: String, keypath: AnyKeyPath, defaultValue: Any? = nil, metadata: (any SchemaProperty)? = nil) { self.name = name; self.keypath = keypath; self.defaultValue = defaultValue; self.metadata = metadata }
    }
    public class Attribute: SchemaProperty, @unchecked Sendable {
        public struct Option: Hashable, Codable, Sendable { var n = 0; public static var unique: Option { .init() }; public static var externalStorage: Option { .init(n: 1) }; public static var spotlight: Option { .init(n: 2) }; public static var preserveValueOnDeletion: Option { .init(n: 3) }; public static var ephemeral: Option { .init(n: 4) }; public static var allowsCloudEncryption: Option { .init(n: 5) } }
        let options: [Option]
        public init(_ options: Option..., originalName: String? = nil, hashModifier: String? = nil) { self.options = options }
        public required init(from d: Decoder) throws { options = [] }
        public func encode(to e: Encoder) throws {}
        public static func == (a: Attribute, b: Attribute) -> Bool { a === b }
        public func hash(into h: inout Hasher) { h.combine(ObjectIdentifier(self)) }
    }
    public class Relationship: SchemaProperty, @unchecked Sendable {
        public struct Option: Hashable, Codable, Sendable { var n = 0; public static var unique: Option { .init() } }
        public enum DeleteRule: String, Hashable, Codable, Sendable { case noAction, nullify, cascade, deny }
        let rule: DeleteRule, inverse: AnyKeyPath?
        public init(_ options: Option..., deleteRule: DeleteRule = .nullify, minimumModelCount: Int? = 0, maximumModelCount: Int? = 0, originalName: String? = nil, inverse: AnyKeyPath? = nil, hashModifier: String? = nil) { rule = deleteRule; self.inverse = inverse }
        public required init(from d: Decoder) throws { rule = .nullify; inverse = nil }
        public func encode(to e: Encoder) throws {}
        public static func == (a: Relationship, b: Relationship) -> Bool { a === b }
        public func hash(into h: inout Hasher) { h.combine(ObjectIdentifier(self)) }
    }
    let types: [any PersistentModel.Type]
    public init(_ types: [any PersistentModel.Type], version: Version = Version(1, 0, 0)) { self.types = types }
    public convenience init() { self.init([]) }
}
public protocol VersionedSchema { static var models: [any PersistentModel.Type] { get }; static var versionIdentifier: Schema.Version { get } }
public enum MigrationStage { case lightweight(fromVersion: any VersionedSchema.Type, toVersion: any VersionedSchema.Type), custom(fromVersion: any VersionedSchema.Type, toVersion: any VersionedSchema.Type, willMigrate: ((ModelContext) throws -> Void)?, didMigrate: ((ModelContext) throws -> Void)?) }
public protocol SchemaMigrationPlan { static var schemas: [any VersionedSchema.Type] { get }; static var stages: [MigrationStage] { get } }

public protocol PersistentModel: AnyObject, Observable, Hashable, Identifiable {
    init(backingData: any BackingData<Self>)
    static var schemaMetadata: [Schema.PropertyMetadata] { get }
    var persistentBackingData: any BackingData<Self> { get set }
}
public protocol RelationshipCollection {
    associatedtype PersistentElement: PersistentModel
    init(wmItems: [PersistentElement])
    var wmItems: [PersistentElement] { get }
}
extension Array: RelationshipCollection where Element: PersistentModel {
    public typealias PersistentElement = Element
    public init(wmItems: [Element]) { self = wmItems }
    public var wmItems: [Element] { self }
}
extension Optional: RelationshipCollection where Wrapped: RelationshipCollection {
    public typealias PersistentElement = Wrapped.PersistentElement
    public init(wmItems: [Wrapped.PersistentElement]) { self = .some(Wrapped(wmItems: wmItems)) }
    public var wmItems: [Wrapped.PersistentElement] { self?.wmItems ?? [] }
}
public protocol BackingData<Model> {
    associatedtype Model: PersistentModel
    var persistentModelID: PersistentIdentifier? { get set }
    init(for modelType: Model.Type)
    func getValue<Value: Decodable>(forKey key: KeyPath<Model, Value>) -> Value
    func getValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value>) -> Value
    func getValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value?>) -> Value?
    func getValue<Value: RelationshipCollection, OtherModel>(forKey key: KeyPath<Model, Value>) -> Value where OtherModel == Value.PersistentElement
    func setValue<Value: Encodable>(forKey key: KeyPath<Model, Value>, to newValue: Value)
    func setValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value>, to newValue: Value)
    func setValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value?>, to newValue: Value?)
    func setValue<Value: RelationshipCollection, OtherModel>(forKey key: KeyPath<Model, Value>, to newValue: Value) where OtherModel == Value.PersistentElement
}

// MARK: one record

final class Entity {
    var names: [AnyKeyPath: String] = [:], props: [String: Schema.PropertyMetadata] = [:]
    static var all: [ObjectIdentifier: Entity] = [:], byName: [String: Entity] = [:]
    static func of(_ t: any PersistentModel.Type) -> Entity {
        if let e = all[ObjectIdentifier(t)] { return e }
        let e = Entity()
        all[ObjectIdentifier(t)] = e
        byName["\(t)"] = e
        for p in t.schemaMetadata { e.names[p.keypath] = p.name; e.props[p.name] = p }
        return e
    }
    func relation(_ n: String) -> Schema.Relationship? { props[n]?.metadata as? Schema.Relationship }
    /// The property on the other side of a relationship, whichever side names it.
    func inverse(of n: String, in other: Entity) -> String? {
        if let k = relation(n)?.inverse { return other.names[k] }
        guard let mine = props[n]?.keypath else { return nil }
        return other.props.values.first { ($0.metadata as? Schema.Relationship)?.inverse == mine }?.name
    }
}
enum Slot {
    case value(Any, () -> (UInt8, [UInt8])?)
    case stored(UInt8, [UInt8])
    case one(Row?), many([Row])
}
final class Row {
    let id: PersistentIdentifier
    var slots: [String: Slot] = [:]
    weak var owner: AnyObject?
    var kept: AnyObject?
    weak var store: Store?
    init(_ id: PersistentIdentifier) { self.id = id }
    var entity: Entity? { Entity.byName[id.entity] }
    func model<M: PersistentModel>(_ t: M.Type) -> M {
        if let m = owner as? M { return m }
        _ = Entity.of(t)
        let m = M(backingData: Box<M>(self))
        owner = m
        if store != nil { kept = m }
        return m
    }
    /// Points a relationship at other records and keeps the other side in step.
    func link(_ name: String, to new: [Row], many: Bool, _ other: Entity) {
        let old = linked(name), back = entity?.inverse(of: name, in: other)
        slots[name] = many ? .many(new) : .one(new.first)
        if let b = back {
            for r in old where !new.contains(where: { $0 === r }) { r.unlink(b, self) }
            for r in new {
                if case .many(let l)? = r.slots[b] { if !l.contains(where: { $0 === self }) { r.slots[b] = .many(l + [self]) } } else {
                    if case .one(let was?)? = r.slots[b], was !== self { was.unlink(name, r) }
                    r.slots[b] = .one(self)
                }
            }
        }
        if let s = store { for r in new { s.adopt(r) } }
    }
    func linked(_ name: String) -> [Row] { switch slots[name] { case .one(let r?)?: return [r]; case .many(let l)?: return l; default: return [] } }
    func unlink(_ name: String, _ r: Row) { switch slots[name] { case .one(let x?)? where x === r: slots[name] = .one(nil); case .many(let l)?: slots[name] = .many(l.filter { $0 !== r }); default: break } }
}
protocol RowHolder { var row: Row { get } }
func rowOf<M: PersistentModel>(_ m: M) -> Row? {
    let r = (m.persistentBackingData as? RowHolder)?.row
    if let r = r, r.owner == nil { r.owner = m }
    return r
}
var counter: UInt64 = 0
func newKey() -> String { counter += 1; var g = SystemRandomNumberGenerator(); return String(g.next(), radix: 16) + "-" + String(counter, radix: 16) }

struct Box<Model: PersistentModel>: BackingData, RowHolder {
    let row: Row
    init(_ r: Row) { row = r }
    init(for modelType: Model.Type) { row = Row(PersistentIdentifier(entity: "\(Model.self)", key: newKey())) }
    var persistentModelID: PersistentIdentifier? { get { row.id } set {} }
    func name(_ k: AnyKeyPath) -> String { Entity.of(Model.self).names[k] ?? "?\(k)" }
    func getValue<Value: Decodable>(forKey key: KeyPath<Model, Value>) -> Value {
        let n = name(key)
        switch row.slots[n] {
        case .value(let v, _)?: return v as! Value
        case .stored(let tag, let bytes)?:
            if tag == 1, let v = Data(bytes) as? Value { row.slots[n] = .value(v, { (1, bytes) }); return v }
            if let v = try? JSONDecoder().decode([Value].self, from: Data(bytes)).first { row.slots[n] = .value(v, { (0, bytes) }); return v }
        default: break
        }
        if let d = Entity.of(Model.self).props[n]?.defaultValue as? Value { return d }
        if let t = Value.self as? any ExpressibleByNilLiteral.Type { return t.init(nilLiteral: ()) as! Value }
        fatalError("SwiftData: \(Model.self).\(n) has no value")
    }
    func getValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value>) -> Value { row.linked(name(key)).first!.model(Value.self) }
    func getValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value?>) -> Value? { row.linked(name(key)).first?.model(Value.self) }
    func getValue<Value: RelationshipCollection, OtherModel>(forKey key: KeyPath<Model, Value>) -> Value where OtherModel == Value.PersistentElement { Value(wmItems: row.linked(name(key)).map { $0.model(OtherModel.self) }) }
    func setValue<Value: Encodable>(forKey key: KeyPath<Model, Value>, to newValue: Value) {
        row.slots[name(key)] = .value(newValue, {
            if let d = newValue as? Data { return (1, bytes(d as NSData)) }
            return (try? JSONEncoder().encode([newValue])).map { (0, bytes($0 as NSData)) }
        })
    }
    func setValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value>, to newValue: Value) { row.link(name(key), to: [rowOf(newValue)].compactMap { $0 }, many: false, Entity.of(Value.self)) }
    func setValue<Value: PersistentModel>(forKey key: KeyPath<Model, Value?>, to newValue: Value?) { row.link(name(key), to: [newValue.flatMap { rowOf($0) }].compactMap { $0 }, many: false, Entity.of(Value.self)) }
    func setValue<Value: RelationshipCollection, OtherModel>(forKey key: KeyPath<Model, Value>, to newValue: Value) where OtherModel == Value.PersistentElement { row.link(name(key), to: newValue.wmItems.compactMap { rowOf($0) }, many: true, Entity.of(OtherModel.self)) }
}

extension PersistentModel {
    public static func createBackingData<P: PersistentModel>() -> some BackingData<P> { Box<P>(for: P.self) }
    public var persistentModelID: PersistentIdentifier { persistentBackingData.persistentModelID! }
    public var id: PersistentIdentifier { persistentBackingData.persistentModelID! }
    public var modelContext: ModelContext? { rowOf(self)?.store?.main }
    public var isDeleted: Bool { rowOf(self)?.store == nil }
    public var hasChanges: Bool { rowOf(self)?.store?.dirty ?? false }
    public static func == (a: Self, b: Self) -> Bool { a === b || a.id == b.id }
    public func hash(into h: inout Hasher) { h.combine(id) }
    func touched() { rowOf(self)?.store?.change() }
    public func getValue<Value: Decodable>(forKey key: KeyPath<Self, Value>) -> Value { persistentBackingData.getValue(forKey: key) }
    public func getValue<Value: PersistentModel>(forKey key: KeyPath<Self, Value>) -> Value { persistentBackingData.getValue(forKey: key) }
    public func getValue<Value: PersistentModel>(forKey key: KeyPath<Self, Value?>) -> Value? { persistentBackingData.getValue(forKey: key) }
    public func getValue<Value: RelationshipCollection, OtherModel>(forKey key: KeyPath<Self, Value>) -> Value where OtherModel == Value.PersistentElement { persistentBackingData.getValue(forKey: key) }
    public func setValue<Value: Encodable>(forKey key: KeyPath<Self, Value>, to newValue: Value) { persistentBackingData.setValue(forKey: key, to: newValue); touched() }
    public func setValue<Value: PersistentModel>(forKey key: KeyPath<Self, Value>, to newValue: Value) { persistentBackingData.setValue(forKey: key, to: newValue); touched() }
    public func setValue<Value: PersistentModel>(forKey key: KeyPath<Self, Value?>, to newValue: Value?) { persistentBackingData.setValue(forKey: key, to: newValue); touched() }
    public func setValue<Value: RelationshipCollection, OtherModel>(forKey key: KeyPath<Self, Value>, to newValue: Value) where OtherModel == Value.PersistentElement { persistentBackingData.setValue(forKey: key, to: newValue); touched() }
}

// MARK: the file

func bytes(_ d: NSData) -> [UInt8] {
    let n = Int(d.length)
    return [UInt8](unsafeUninitializedCapacity: n) { b, c in if n > 0 { d.wmCopy(b.baseAddress!, length: n) }; c = n }
}
final class Store {
    var rows: [Row] = [], byID: [String: Row] = [:], dirty = false, waiting = false
    let url: URL?
    weak var main: ModelContext?
    static let mark = Array("MachdockSwiftData1".utf8)
    init(_ u: URL?) { url = u; load() }
    func adopt(_ r: Row) {
        if r.store === self { return }
        r.store = self
        r.kept = r.owner
        rows.append(r)
        byID[r.id.key] = r
        for s in r.slots.values { switch s { case .one(let x?): adopt(x); case .many(let l): l.forEach(adopt); default: break } }
    }
    func remove(_ r: Row) {
        guard r.store === self else { return }
        r.store = nil
        byID[r.id.key] = nil
        for (n, _) in r.slots {
            let l = r.linked(n)
            if l.isEmpty { continue }
            if r.entity?.relation(n)?.rule == .cascade { l.forEach(remove) } else {
                for x in l { if let e = r.entity, let o = x.entity, let b = e.inverse(of: n, in: o) { x.unlink(b, r) } }
            }
        }
        r.kept = nil
        rows.removeAll { $0 === r }
    }
    /// Changes are written a moment later, as Apple's main context does.
    func change() {
        dirty = true
        if waiting || url == nil { return }
        waiting = true
        Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 2_000_000_000)
            guard let s = self else { return }
            s.waiting = false
            if s.dirty, s.main?.autosaveEnabled ?? true { s.save() }
        }
    }
    func save() {
        dirty = false
        guard let u = url else { return }
        var o = Store.mark
        func num(_ n: Int) { var v = UInt32(n); for _ in 0..<4 { o.append(UInt8(v & 255)); v >>= 8 } }
        func put(_ b: [UInt8]) { num(b.count); o += b }
        num(rows.count)
        for r in rows {
            put(Array(r.id.entity.utf8)); put(Array(r.id.key.utf8))
            var parts: [(String, UInt8, [UInt8])] = []
            for (n, s) in r.slots {
                switch s {
                case .value(_, let f): if let (t, b) = f() { parts.append((n, t, b)) }
                case .stored(let t, let b): parts.append((n, t, b))
                case .one(let x): parts.append((n, 2, Array((x?.id.key ?? "").utf8)))
                case .many(let l): parts.append((n, 3, Array(l.map { $0.id.key }.joined(separator: " ").utf8)))
                }
            }
            num(parts.count)
            for (n, t, b) in parts { put(Array(n.utf8)); o.append(t); put(b) }
        }
        _ = NSData.wmMake(o, length: o.count).write(to: u as NSURL, atomically: true)
    }
    func load() {
        guard let u = url, let d = NSData.wmRead(u as NSURL) else { return }
        let b = bytes(d)
        var at = Store.mark.count
        guard b.count >= at + 4, Array(b[0..<at]) == Store.mark else { return }
        func num() -> Int? { guard at + 4 <= b.count else { return nil }; let v = (0..<4).reduce(0) { $0 | Int(b[at + $1]) << (8 * $1) }; at += 4; return v }
        func take() -> [UInt8]? { guard let n = num(), at + n <= b.count else { return nil }; at += n; return Array(b[at - n..<at]) }
        func text() -> String? { take().map { String(decoding: $0, as: UTF8.self) } }
        var links: [(Row, String, UInt8, String)] = []
        for _ in 0..<(num() ?? 0) {
            guard let e = text(), let k = text(), let n = num() else { break }
            let r = Row(PersistentIdentifier(entity: e, key: k))
            for _ in 0..<n {
                guard let name = text(), at < b.count else { break }
                let tag = b[at]
                at += 1
                guard let v = take() else { break }
                if tag < 2 { r.slots[name] = .stored(tag, v) } else { links.append((r, name, tag, String(decoding: v, as: UTF8.self))) }
            }
            r.store = self
            rows.append(r)
            byID[k] = r
        }
        for (r, n, t, v) in links {
            let l = v.split(separator: " ").compactMap { byID[String($0)] }
            r.slots[n] = t == 2 ? .one(l.first) : .many(l)
        }
    }
}

// MARK: containers and contexts

public struct ModelConfiguration: Identifiable, Hashable {
    public struct CloudKitDatabase: Equatable, Sendable { var n = 0; public static var automatic: Self { .init() }; public static var none: Self { .init(n: 1) }; public static func `private`(_ name: String) -> Self { .init(n: 2) } }
    public struct GroupContainer: Equatable, Sendable { var n = 0; public static var automatic: Self { .init() }; public static var none: Self { .init(n: 1) }; public static func identifier(_ name: String) -> Self { .init(n: 2) } }
    public let name: String
    public var schema: Schema?
    public let url: URL, isStoredInMemoryOnly: Bool, allowsSave: Bool
    public var id: URL { url }
    public static func == (a: Self, b: Self) -> Bool { a.url == b.url && a.isStoredInMemoryOnly == b.isStoredInMemoryOnly }
    public func hash(into h: inout Hasher) { h.combine(url) }
    static func place(_ n: String) -> URL {
        let d = (try? FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)) ?? NSURL.wmFile("/tmp".wmNS)
        return d.wmAdding((n + ".store").wmNS) as URL
    }
    public init(_ name: String? = nil, schema: Schema? = nil, isStoredInMemoryOnly: Bool = false, allowsSave: Bool = true, groupContainer: GroupContainer = .automatic, cloudKitDatabase: CloudKitDatabase = .automatic) {
        self.name = name ?? "default"; self.schema = schema; url = Self.place(name ?? "default"); self.isStoredInMemoryOnly = isStoredInMemoryOnly; self.allowsSave = allowsSave
    }
    public init(_ name: String? = nil, schema: Schema? = nil, url: URL, allowsSave: Bool = true, cloudKitDatabase: CloudKitDatabase = .automatic) {
        self.name = name ?? "default"; self.schema = schema; self.url = url; isStoredInMemoryOnly = false; self.allowsSave = allowsSave
    }
    public init(isStoredInMemoryOnly: Bool) { self.init(nil, isStoredInMemoryOnly: isStoredInMemoryOnly) }
}
extension String { var wmNS: NSString { _bridgeToObjectiveC() } }

public class ModelContainer: Equatable, @unchecked Sendable {
    public let schema: Schema, migrationPlan: (any SchemaMigrationPlan.Type)?
    public var configurations: Set<ModelConfiguration>
    let store: Store
    var first: ModelContext?
    @MainActor public var mainContext: ModelContext { if let c = first { return c }; let c = ModelContext(self); first = c; store.main = c; return c }
    public init(for schema: Schema, migrationPlan: (any SchemaMigrationPlan.Type)? = nil, configurations: [ModelConfiguration]) throws {
        self.schema = schema; self.migrationPlan = migrationPlan; self.configurations = Set(configurations)
        for t in schema.types { _ = Entity.of(t) }
        let c = configurations.first ?? ModelConfiguration()
        store = Store(c.isStoredInMemoryOnly ? nil : c.url)
    }
    public convenience init(for schema: Schema, migrationPlan: (any SchemaMigrationPlan.Type)? = nil, configurations: ModelConfiguration...) throws { try self.init(for: schema, migrationPlan: migrationPlan, configurations: configurations) }
    public convenience init(for forTypes: any PersistentModel.Type..., migrationPlan: (any SchemaMigrationPlan.Type)? = nil, configurations: ModelConfiguration...) throws { try self.init(for: Schema(forTypes), migrationPlan: migrationPlan, configurations: configurations) }
    public static func == (a: ModelContainer, b: ModelContainer) -> Bool { a === b }
    public func deleteAllData() { store.rows.forEach { $0.store = nil; $0.kept = nil }; store.rows = []; store.byID = [:]; store.change() }
}
public struct FetchDescriptor<T: PersistentModel> {
    public var predicate: Predicate<T>?, sortBy: [SortDescriptor<T>], fetchLimit: Int?, fetchOffset: Int?, includePendingChanges = true, propertiesToFetch: [PartialKeyPath<T>] = [], relationshipKeyPathsForPrefetching: [PartialKeyPath<T>] = []
    public init(predicate: Predicate<T>? = nil, sortBy: [SortDescriptor<T>] = []) { self.predicate = predicate; self.sortBy = sortBy }
}
public class ModelContext: Equatable {
    public let container: ModelContainer
    public var autosaveEnabled = true, undoManager: AnyObject?, author: String?
    public init(_ container: ModelContainer) { self.container = container }
    var store: Store { container.store }
    public var hasChanges: Bool { store.dirty }
    public static func == (a: ModelContext, b: ModelContext) -> Bool { a === b }
    public func insert<T: PersistentModel>(_ model: T) { if let r = rowOf(model) { store.adopt(r); store.change() } }
    public func delete<T: PersistentModel>(_ model: T) { if let r = rowOf(model) { store.remove(r); store.change() } }
    public func delete<T: PersistentModel>(model: T.Type, where predicate: Predicate<T>? = nil, includeSubclasses: Bool = true) throws {
        for m in try fetch(FetchDescriptor<T>(predicate: predicate)) { if let r = rowOf(m) { store.remove(r) } }
        store.change()
    }
    public func fetch<T: PersistentModel>(_ descriptor: FetchDescriptor<T>) throws -> [T] {
        let name = "\(T.self)"
        _ = Entity.of(T.self)
        var l = store.rows.filter { $0.id.entity == name }.map { $0.model(T.self) }
        if let p = descriptor.predicate { l = try l.filter { try p.evaluate($0) } }
        if !descriptor.sortBy.isEmpty {
            l.sort { a, b in for s in descriptor.sortBy { let o = s.compare(a, b); if o != .orderedSame { return o == .orderedAscending } }; return false }
        }
        if let o = descriptor.fetchOffset { l = Array(l.dropFirst(o)) }
        if let n = descriptor.fetchLimit, n > 0 { l = Array(l.prefix(n)) }
        return l
    }
    public func fetchCount<T: PersistentModel>(_ descriptor: FetchDescriptor<T>) throws -> Int { try fetch(descriptor).count }
    public func fetchIdentifiers<T: PersistentModel>(_ descriptor: FetchDescriptor<T>) throws -> [PersistentIdentifier] { try fetch(descriptor).map { $0.id } }
    public func model(for id: PersistentIdentifier) -> any PersistentModel { fatalError("SwiftData: model(for:)") }
    public func registeredModel<T: PersistentModel>(for id: PersistentIdentifier) -> T? { store.byID[id.key]?.model(T.self) }
    public func save() throws { store.save() }
    public func rollback() {}
    public func processPendingChanges() {}
    public func transaction(block: () throws -> Void) throws { try block(); store.save() }
}
