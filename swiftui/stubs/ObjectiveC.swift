// Interface of Apple's ObjectiveC overlay (open source, Swift 5.x); the code comes from libswiftObjectiveC at run time.
@_exported import ObjectiveC
@frozen public struct ObjCBool { var _value: Int8; public init(_ v: Bool) { _value = v ? 1 : 0 } }
@frozen public struct Selector { var ptr: OpaquePointer }
extension NSObject: CVarArg { public var _cVarArgEncoding: [Int] { [] } }
public func _convertBoolToObjCBool(_ x: Bool) -> ObjCBool { ObjCBool(x) }
public func _convertObjCBoolToBool(_ x: ObjCBool) -> Bool { false }
extension NSObject: Equatable, Hashable {
    public static func == (lhs: NSObject, rhs: NSObject) -> Bool { false }
    @nonobjc public var hashValue: Int { 0 }
    public func hash(into hasher: inout Hasher) {}
}
