// Machdock's own version of the types Xcode generates for pictures and colours of an app.
import Foundation

public struct ImageResource: Hashable {
    public let _wmName: String
    public let _wmBundle: Bundle
    public init(name: String, bundle: Bundle) { _wmName = name; _wmBundle = bundle }
    public static func == (a: ImageResource, b: ImageResource) -> Bool { a._wmName == b._wmName && a._wmBundle === b._wmBundle }
    public func hash(into h: inout Hasher) { h.combine(_wmName) }
}
public struct ColorResource: Hashable {
    public let _wmName: String
    public let _wmBundle: Bundle
    public init(name: String, bundle: Bundle) { _wmName = name; _wmBundle = bundle }
    public static func == (a: ColorResource, b: ColorResource) -> Bool { a._wmName == b._wmName && a._wmBundle === b._wmBundle }
    public func hash(into h: inout Hasher) { h.combine(_wmName) }
}
