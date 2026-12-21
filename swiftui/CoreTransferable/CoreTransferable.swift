// Machdock's own CoreTransferable: how values describe themselves for copying, sharing and exporting.
import Foundation
import Combine
import UniformTypeIdentifiers

extension JSONEncoder: TopLevelEncoder {}
extension JSONDecoder: TopLevelDecoder {}
func text(_ d: Data) -> String { String(decoding: (0..<d.count).map { d[d.startIndex + $0] }, as: UTF8.self) }

public protocol Transferable {
    associatedtype Representation: TransferRepresentation
    @TransferRepresentationBuilder<Self> static var transferRepresentation: Representation { get }
}
public protocol TransferRepresentation: Sendable {
    associatedtype Item: Transferable
    associatedtype Body: TransferRepresentation
    @TransferRepresentationBuilder<Item> var body: Body { get }
}
extension Never: TransferRepresentation { public typealias Item = Never; public typealias Body = Never }
extension TransferRepresentation where Body == Never { public var body: Never { fatalError() } }
extension Never: Transferable { public static var transferRepresentation: Never { fatalError() } }

/// What an item can be written as: its type and a way to get the bytes or a file.
public struct _MachdockExport {
    public var type: UTType, name: String? = nil
    public var run: (Any) async throws -> (Data?, URL?)
}
protocol Exports { func exports() -> [_MachdockExport] }
func exports<R: TransferRepresentation>(of r: R) -> [_MachdockExport] {
    if let e = r as? Exports { return e.exports() }
    if R.Body.self == Never.self { return [] }
    return exports(of: r.body)
}
public func _machdockExports<T: Transferable>(_ t: T.Type) -> [_MachdockExport] { T.self == Never.self ? [] : exports(of: T.transferRepresentation) }

public struct SentTransferredFile: Sendable {
    public let file: URL, allowAccessingOriginalFile: Bool
    public init(_ file: URL, allowAccessingOriginalFile: Bool = false) { self.file = file; self.allowAccessingOriginalFile = allowAccessingOriginalFile }
}
public struct ReceivedTransferredFile: Sendable { public let file: URL, isOriginalFile: Bool }

public struct FileRepresentation<Item: Transferable>: TransferRepresentation, @unchecked Sendable {
    public typealias Body = Never
    let type: UTType, exporting: (@Sendable (Item) async throws -> SentTransferredFile)?, importing: (@Sendable (ReceivedTransferredFile) async throws -> Item)?
    public init(contentType: UTType, shouldAttemptToOpenInPlace: Bool = false, exporting: @escaping @Sendable (Item) async throws -> SentTransferredFile, importing: @escaping @Sendable (ReceivedTransferredFile) async throws -> Item) { type = contentType; self.exporting = exporting; self.importing = importing }
    public init(exportedContentType: UTType, shouldAllowToOpenInPlace: Bool = false, exporting: @escaping @Sendable (Item) async throws -> SentTransferredFile) { type = exportedContentType; self.exporting = exporting; importing = nil }
    public init(importedContentType: UTType, shouldAttemptToOpenInPlace: Bool = false, importing: @escaping @Sendable (ReceivedTransferredFile) async throws -> Item) { type = importedContentType; exporting = nil; self.importing = importing }
}
extension FileRepresentation: Exports {
    func exports() -> [_MachdockExport] { exporting.map { e in [_MachdockExport(type: type, run: { (nil, try await e($0 as! Item).file) })] } ?? [] }
}
public struct DataRepresentation<Item: Transferable>: TransferRepresentation, @unchecked Sendable {
    public typealias Body = Never
    let type: UTType, exporting: (@Sendable (Item) async throws -> Data)?, importing: (@Sendable (Data) async throws -> Item)?
    public init(contentType: UTType, exporting: @escaping @Sendable (Item) async throws -> Data, importing: @escaping @Sendable (Data) async throws -> Item) { type = contentType; self.exporting = exporting; self.importing = importing }
    public init(exportedContentType: UTType, exporting: @escaping @Sendable (Item) async throws -> Data) { type = exportedContentType; self.exporting = exporting; importing = nil }
    public init(importedContentType: UTType, importing: @escaping @Sendable (Data) async throws -> Item) { type = importedContentType; exporting = nil; self.importing = importing }
}
extension DataRepresentation: Exports {
    func exports() -> [_MachdockExport] { exporting.map { e in [_MachdockExport(type: type, run: { (try await e($0 as! Item), nil) })] } ?? [] }
}
public struct ProxyRepresentation<Item: Transferable, ProxyRepresentation: Transferable>: TransferRepresentation, @unchecked Sendable {
    public typealias Body = Never
    let exporting: (@Sendable (Item) async throws -> ProxyRepresentation)?
    public init(exporting: @escaping @Sendable (Item) throws -> ProxyRepresentation) { self.exporting = { try exporting($0) } }
    @_disfavoredOverload public init(exporting: @escaping @Sendable (Item) async throws -> ProxyRepresentation) { self.exporting = exporting }
    public init(exporting: @escaping @Sendable (Item) throws -> ProxyRepresentation, importing: @escaping @Sendable (ProxyRepresentation) throws -> Item) { self.exporting = { try exporting($0) } }
    public init(importing: @escaping @Sendable (ProxyRepresentation) throws -> Item) { exporting = nil }
}
extension ProxyRepresentation: Exports {
    func exports() -> [_MachdockExport] {
        guard let e = exporting else { return [] }
        return _machdockExports(ProxyRepresentation.self).map { x in _MachdockExport(type: x.type, name: x.name, run: { try await x.run(try await e($0 as! Item)) }) }
    }
}
public struct CodableRepresentation<Item, Encoder, Decoder>: TransferRepresentation, @unchecked Sendable where Item: Transferable, Item: Decodable, Item: Encodable, Encoder: TopLevelEncoder, Decoder: TopLevelDecoder, Encoder.Output == Data, Decoder.Input == Data {
    public typealias Body = Never
    let type: UTType, encoder: Encoder, decoder: Decoder
    public init(for itemType: Item.Type = Item.self, contentType: UTType, encoder: Encoder, decoder: Decoder) { type = contentType; self.encoder = encoder; self.decoder = decoder }
}
extension CodableRepresentation {
    public init(for itemType: Item.Type = Item.self, contentType: UTType) where Encoder == JSONEncoder, Decoder == JSONDecoder { self.init(for: itemType, contentType: contentType, encoder: JSONEncoder(), decoder: JSONDecoder()) }
}
extension CodableRepresentation: Exports {
    func exports() -> [_MachdockExport] { let e = encoder; return [_MachdockExport(type: type, run: { (try e.encode($0 as! Item), nil) })] }
}
public struct TupleTransferRepresentation<Item: Transferable, Value>: TransferRepresentation, @unchecked Sendable {
    public typealias Body = Never
    var value: Value
    public init(_ value: Value) { self.value = value }
}
extension TupleTransferRepresentation: Exports {
    func exports() -> [_MachdockExport] {
        Mirror(reflecting: value).children.flatMap { c -> [_MachdockExport] in
            func go<R: TransferRepresentation>(_ r: R) -> [_MachdockExport] { CoreTransferable.exports(of: r) }
            if let r = c.value as? any TransferRepresentation { return go(r) }
            return []
        }
    }
}
struct NamedRepresentation<Base: TransferRepresentation>: TransferRepresentation, Exports, @unchecked Sendable {
    typealias Item = Base.Item
    typealias Body = Never
    let base: Base, name: String?
    func exports() -> [_MachdockExport] { CoreTransferable.exports(of: base).map { var e = $0; e.name = name ?? e.name; return e } }
}
extension TransferRepresentation {
    public func suggestedFileName(_ fileName: String) -> some TransferRepresentation { NamedRepresentation(base: self, name: fileName) }
    public func suggestedFileName(_ fileName: @escaping @Sendable (Item) -> String?) -> some TransferRepresentation { NamedRepresentation(base: self, name: nil) }
    public func visibility(_ visibility: TransferRepresentationVisibility) -> some TransferRepresentation { NamedRepresentation(base: self, name: nil) }
    public func exportingCondition(_ condition: @escaping @Sendable (Item) -> Bool) -> some TransferRepresentation { NamedRepresentation(base: self, name: nil) }
}
public struct TransferRepresentationVisibility: Equatable, Sendable { var n = 0; public static let all = Self(), team = Self(n: 1), group = Self(n: 2), ownProcess = Self(n: 3) }

@resultBuilder public struct TransferRepresentationBuilder<Item: Transferable> {
    public static func buildExpression<Encoder, Decoder>(_ content: CodableRepresentation<Item, Encoder, Decoder>) -> CodableRepresentation<Item, Encoder, Decoder> where Item: Decodable, Item: Encodable, Encoder: TopLevelEncoder, Decoder: TopLevelDecoder, Encoder.Output == Data, Decoder.Input == Data { content }
    @_alwaysEmitIntoClient public static func buildExpression<Content: TransferRepresentation>(_ content: Content) -> Content where Content.Item == Item { content }
    @_alwaysEmitIntoClient public static func buildBlock<Content: TransferRepresentation>(_ content: Content) -> Content where Content.Item == Item { content }
    @_alwaysEmitIntoClient public static func buildBlock<C1: TransferRepresentation, C2: TransferRepresentation>(_ c1: C1, _ c2: C2) -> TupleTransferRepresentation<Item, (C1, C2)> { .init((c1, c2)) }
}

// MARK: values that can already be transferred

extension String: Transferable { public static var transferRepresentation: some TransferRepresentation { DataRepresentation<String>(contentType: .utf8PlainText, exporting: { Data($0.utf8) }, importing: { text($0) }) } }
extension Data: Transferable { public static var transferRepresentation: some TransferRepresentation { DataRepresentation<Data>(contentType: .data, exporting: { $0 }, importing: { $0 }) } }
extension URL: Transferable { public static var transferRepresentation: some TransferRepresentation { DataRepresentation<URL>(contentType: .url, exporting: { Data($0.absoluteString.utf8) }, importing: { URL(string: text($0)) ?? URL(fileURLWithPath: "/") }) } }
