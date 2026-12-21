// Interface of the Foundation overlay (open source, Swift 5.x) as far as Machdock's own modules use it;
// the code comes from libswiftFoundation at run time.
@_exported import Foundation
@_exported import CoreGraphics

public struct URL: Hashable, Codable {
    var d: Int
    public init(fileURLWithPath path: __shared String, isDirectory: Bool) { d = 0 }
    public init(fileURLWithPath path: __shared String, isDirectory: Bool, relativeTo base: __shared URL?) { d = 0 }
    public init(fileURLWithPath path: __shared String) { d = 0 }
    public init?(string: __shared String) { return nil }
    public var path: String { "" }
    public var absoluteString: String { "" }
    public var scheme: String? { nil }
    public var host: String? { nil }
    public var query: String? { nil }
    public var isFileURL: Bool { false }
    public var lastPathComponent: String { "" }
    public var hasDirectoryPath: Bool { false }
    public func appendingPathComponent(_ c: String) -> URL { self }
    public func appendingPathComponent(_ c: String, isDirectory: Bool) -> URL { self }
    public func appendingPathExtension(_ c: String) -> URL { self }
    public static func == (a: URL, b: URL) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    public init(from d: Decoder) throws { fatalError() }
    public func encode(to e: Encoder) throws {}
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSURL { fatalError() }
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSURL?) -> URL { fatalError() }
}
public struct Date: Hashable, Comparable, Codable {
    var d: Int
    public init() { d = 0 }
    public init(timeIntervalSinceReferenceDate: Double) { d = 0 }
    public var timeIntervalSinceReferenceDate: Double { 0 }
    public var timeIntervalSince1970: Double { 0 }
    public var timeIntervalSinceNow: Double { 0 }
    public func timeIntervalSince(_ date: Date) -> Double { 0 }
    public func addingTimeInterval(_ timeInterval: Double) -> Date { self }
    public static func == (a: Date, b: Date) -> Bool { false }
    public static func < (a: Date, b: Date) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    public init(from d: Decoder) throws { fatalError() }
    public func encode(to e: Encoder) throws {}
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSDate { fatalError() }
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSDate?) -> Date { fatalError() }
}
public struct Locale: Hashable, Codable {
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSLocale?) -> Locale { fatalError() }
    var d: Int
    public init(identifier: String) { d = 0 }
    public static var current: Locale { fatalError() }
    public static var autoupdatingCurrent: Locale { fatalError() }
    public var identifier: String { "" }
    public var languageCode: String? { nil }
    public var regionCode: String? { nil }
    public var scriptCode: String? { nil }
    public var decimalSeparator: String? { nil }
    public var groupingSeparator: String? { nil }
    public typealias LanguageDirection = NSLocale.LanguageDirection
    public func localizedString(forLanguageCode c: String) -> String? { nil }
    public static func == (a: Locale, b: Locale) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    public init(from d: Decoder) throws { fatalError() }
    public func encode(to e: Encoder) throws {}
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSLocale { fatalError() }
}
public struct TimeZone: Hashable, Codable {
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSTimeZone?) -> TimeZone { fatalError() }
    var d: Int
    public init?(secondsFromGMT: Int) { return nil }
    public func secondsFromGMT(for date: Date = Date()) -> Int { 0 }
    public static var autoupdatingCurrent: TimeZone { fatalError() }
    public static var current: TimeZone { fatalError() }
    public static func == (a: TimeZone, b: TimeZone) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    public init(from d: Decoder) throws { fatalError() }
    public func encode(to e: Encoder) throws {}
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSTimeZone { fatalError() }
}
public struct Calendar: Hashable, Codable {
    var d: Int
    public static var current: Calendar { fatalError() }
    public static var autoupdatingCurrent: Calendar { fatalError() }
    public static func == (a: Calendar, b: Calendar) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    public init(from d: Decoder) throws { fatalError() }
    public func encode(to e: Encoder) throws {}
}
public class __DataStorage {}
@frozen public struct Data: Hashable {
    @usableFromInline class RangeReference {}
    @usableFromInline @frozen struct InlineData {
        @usableFromInline var bytes: (UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8)
        @usableFromInline var length: UInt8
    }
    @usableFromInline @frozen struct InlineSlice { @usableFromInline var start: Int32, end: Int32, storage: __DataStorage }
    @usableFromInline @frozen struct LargeSlice { @usableFromInline var slice: RangeReference, storage: __DataStorage }
    @usableFromInline @frozen enum _Representation { case empty, inline(InlineData), slice(InlineSlice), large(LargeSlice) }
    @usableFromInline var _representation: _Representation
    public init() { _representation = .empty }
    public init<S: Sequence>(_ elements: S) where S.Element == UInt8 { _representation = .empty }
    public var count: Int { 0 }
    public subscript(i: Int) -> UInt8 { 0 }
    public var startIndex: Int { 0 }
    public static func == (a: Data, b: Data) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSData?) -> Data { fatalError() }
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSData { fatalError() }
}
public protocol DataProtocol {}
public struct URLError: Error, Hashable { var d: Int }
extension String { public struct Encoding: RawRepresentable { public var rawValue: UInt; public init(rawValue: UInt) { self.rawValue = rawValue } } }
open class JSONEncoder { public init() {}; open func encode<T: Encodable>(_ value: T) throws -> Data { fatalError() } }
open class JSONDecoder { public init() {}; open func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T { fatalError() } }
public struct Notification {
    public init(name: Name, object: Any? = nil, userInfo: [AnyHashable: Any]? = nil) { d = 0 }
    public var name: Name { get { fatalError() } set {} }
    public var object: Any? { get { nil } set {} }
    public var userInfo: [AnyHashable: Any]? { get { nil } set {} }
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSNotification { fatalError() }
    public typealias Name = NSNotification.Name
    var d: Int
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSNotification?) -> Notification { fatalError() }
}
public struct URLRequest: Hashable {
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSURLRequest?) -> URLRequest { fatalError() }
    var d: Int
    public init(url: URL, cachePolicy: NSURLRequest.CachePolicy = .useProtocolCachePolicy, timeoutInterval: Double = 60) { d = 0 }
    public static func == (a: URLRequest, b: URLRequest) -> Bool { false }
    public func hash(into h: inout Hasher) {}
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSURLRequest { fatalError() }
}
public struct URLResourceValues { var d: Int; public var typeIdentifier: String? { nil } }
public struct IndexSet: Hashable {
    var d: Int
    public init() { d = 0 }
    public init(integer: Int) { d = 0 }
    public mutating func insert(_ i: Int) -> (inserted: Bool, memberAfterInsert: Int) { (false, 0) }
    public func contains(_ i: Int) -> Bool { false }
    public var count: Int { 0 }
    public static func == (a: IndexSet, b: IndexSet) -> Bool { false }
    public func hash(into h: inout Hasher) {}
}
public struct UUID: Hashable { var d: Int; public init() { d = 0 }
    public var uuidString: String { "" }
    public static func == (a: UUID, b: UUID) -> Bool { false }
    public func hash(into h: inout Hasher) {} }
extension String {
    public init(format: __shared String, arguments: __shared [CVarArg]) { self = "" }
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSString?) -> String { fatalError() }
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSString { fatalError() }
}
extension Array {
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSArray { fatalError() }
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSArray?) -> [Element] { fatalError() }
}
extension Dictionary {
    @_semantics("convertToObjectiveC") public func _bridgeToObjectiveC() -> NSDictionary { fatalError() }
    public static func _unconditionallyBridgeFromObjectiveC(_ s: NSDictionary?) -> [Key: Value] { fatalError() }
}
public protocol LocalizedError: Error {
    var errorDescription: String? { get }
    var failureReason: String? { get }
    var recoverySuggestion: String? { get }
    var helpAnchor: String? { get }
}
extension URL: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSURL, result: inout URL?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSURL, result: inout URL?) -> Bool { false }
    public typealias _ObjectiveCType = NSURL
}
extension Date: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSDate, result: inout Date?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSDate, result: inout Date?) -> Bool { false }
    public typealias _ObjectiveCType = NSDate
}
extension Data: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSData, result: inout Data?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSData, result: inout Data?) -> Bool { false }
    public typealias _ObjectiveCType = NSData
}
extension String: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSString, result: inout String?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSString, result: inout String?) -> Bool { false }
    public typealias _ObjectiveCType = NSString
}
extension Locale: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSLocale, result: inout Locale?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSLocale, result: inout Locale?) -> Bool { false }
    public typealias _ObjectiveCType = NSLocale
}
extension TimeZone: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSTimeZone, result: inout TimeZone?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSTimeZone, result: inout TimeZone?) -> Bool { false }
    public typealias _ObjectiveCType = NSTimeZone
}
extension Notification: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSNotification, result: inout Notification?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSNotification, result: inout Notification?) -> Bool { false }
    public typealias _ObjectiveCType = NSNotification
}
extension URLRequest: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSURLRequest, result: inout URLRequest?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSURLRequest, result: inout URLRequest?) -> Bool { false }
    public typealias _ObjectiveCType = NSURLRequest
}
extension Array: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSArray, result: inout Self?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSArray, result: inout Self?) -> Bool { false }
    public typealias _ObjectiveCType = NSArray
}
extension Dictionary: _ObjectiveCBridgeable {
    public static func _forceBridgeFromObjectiveC(_ x: NSDictionary, result: inout Self?) {}
    public static func _conditionallyBridgeFromObjectiveC(_ x: NSDictionary, result: inout Self?) -> Bool { false }
    public typealias _ObjectiveCType = NSDictionary
}
extension NSError: Error {}
public func _convertNSErrorToError(_ error: NSError?) -> Error { fatalError() }
public func _convertErrorToNSError(_ error: Error) -> NSError { fatalError() }
