// The Objective-C interfaces Machdock compiles against speak NSString; the rest of this module speaks String.
import Foundation
import ObjectiveC

func ns(_ s: String) -> NSString { s as NSString }
extension NSString { var s: String { self as String } }
extension NSMenu { convenience init(_ title: String) { self.init(title: title as NSString) } }
extension NSMenuItem {
    convenience init(_ title: String, _ action: ObjectiveC.Selector?, _ key: String = "") { self.init(title: title as NSString, action: action, keyEquivalent: key as NSString) }
}
extension Formatter {
    func shown(_ v: Any) -> String? { wmString(v as AnyObject).map { $0 as String } }
    func read(_ s: String) -> AnyObject? { var o: AnyObject?; return wmObject(&o, s as NSString, nil) ? o : nil }
}
extension NSOpenPanel { var all: [URL] { (0..<urls.count).compactMap { (urls.object(at: $0) as? NSURL).map { $0 as URL } } } }
extension NSSavePanel {
    var chosen: URL? { url.map { $0 as URL } }
    func start(_ u: URL) { directoryURL = u as NSURL }
    func only(_ t: [String]) { let a = NSMutableArray(); for x in t { a.add(x as NSString) }; allowedFileTypes = a }
}
/// `Selector` is the name of a helper for selections in this module.
func SwiftSelector(_ s: String) -> ObjectiveC.Selector { unsafeBitCast(sel_registerName(s), to: ObjectiveC.Selector.self) }
@_silgen_name("sel_registerName") func sel_registerName(_ s: UnsafePointer<CChar>) -> OpaquePointer
extension String { func has(_ p: String) -> Bool { indices.contains { self[$0...].hasPrefix(p) } } }
