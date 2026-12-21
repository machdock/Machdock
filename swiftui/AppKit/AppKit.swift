// Machdock's own version of the small Swift layer over AppKit.
@_exported import AppKit
import FoundationNew
import DeveloperToolsSupport

extension NSEvent {
    public struct SpecialKey: RawRepresentable, Equatable, Hashable {
        public let rawValue: Int
        public init(rawValue: Int) { self.rawValue = rawValue }
        public var unicodeScalar: Unicode.Scalar { Unicode.Scalar(UInt32(rawValue)) ?? "?" }
        public static var `upArrow`: SpecialKey { SpecialKey(rawValue: 0xf700) }
        public static var `downArrow`: SpecialKey { SpecialKey(rawValue: 0xf701) }
        public static var `leftArrow`: SpecialKey { SpecialKey(rawValue: 0xf702) }
        public static var `rightArrow`: SpecialKey { SpecialKey(rawValue: 0xf703) }
        public static var `insert`: SpecialKey { SpecialKey(rawValue: 0xf727) }
        public static var `deleteForward`: SpecialKey { SpecialKey(rawValue: 0xf728) }
        public static var `home`: SpecialKey { SpecialKey(rawValue: 0xf729) }
        public static var `begin`: SpecialKey { SpecialKey(rawValue: 0xf72a) }
        public static var `end`: SpecialKey { SpecialKey(rawValue: 0xf72b) }
        public static var `pageUp`: SpecialKey { SpecialKey(rawValue: 0xf72c) }
        public static var `pageDown`: SpecialKey { SpecialKey(rawValue: 0xf72d) }
        public static var `printScreen`: SpecialKey { SpecialKey(rawValue: 0xf72e) }
        public static var `scrollLock`: SpecialKey { SpecialKey(rawValue: 0xf72f) }
        public static var `pause`: SpecialKey { SpecialKey(rawValue: 0xf730) }
        public static var `sysReq`: SpecialKey { SpecialKey(rawValue: 0xf731) }
        public static var `break`: SpecialKey { SpecialKey(rawValue: 0xf732) }
        public static var `reset`: SpecialKey { SpecialKey(rawValue: 0xf733) }
        public static var `stop`: SpecialKey { SpecialKey(rawValue: 0xf734) }
        public static var `menu`: SpecialKey { SpecialKey(rawValue: 0xf735) }
        public static var `user`: SpecialKey { SpecialKey(rawValue: 0xf736) }
        public static var `system`: SpecialKey { SpecialKey(rawValue: 0xf737) }
        public static var `print`: SpecialKey { SpecialKey(rawValue: 0xf738) }
        public static var `clearLine`: SpecialKey { SpecialKey(rawValue: 0xf739) }
        public static var `clearDisplay`: SpecialKey { SpecialKey(rawValue: 0xf73a) }
        public static var `insertLine`: SpecialKey { SpecialKey(rawValue: 0xf73b) }
        public static var `deleteLine`: SpecialKey { SpecialKey(rawValue: 0xf73c) }
        public static var `insertCharacter`: SpecialKey { SpecialKey(rawValue: 0xf73d) }
        public static var `deleteCharacter`: SpecialKey { SpecialKey(rawValue: 0xf73e) }
        public static var `prev`: SpecialKey { SpecialKey(rawValue: 0xf73f) }
        public static var `next`: SpecialKey { SpecialKey(rawValue: 0xf740) }
        public static var `select`: SpecialKey { SpecialKey(rawValue: 0xf741) }
        public static var `execute`: SpecialKey { SpecialKey(rawValue: 0xf742) }
        public static var `undo`: SpecialKey { SpecialKey(rawValue: 0xf743) }
        public static var `redo`: SpecialKey { SpecialKey(rawValue: 0xf744) }
        public static var `find`: SpecialKey { SpecialKey(rawValue: 0xf745) }
        public static var `help`: SpecialKey { SpecialKey(rawValue: 0xf746) }
        public static var `modeSwitch`: SpecialKey { SpecialKey(rawValue: 0xf747) }
        public static var `enter`: SpecialKey { SpecialKey(rawValue: 0x3) }
        public static var `backspace`: SpecialKey { SpecialKey(rawValue: 0x8) }
        public static var `tab`: SpecialKey { SpecialKey(rawValue: 0x9) }
        public static var `newline`: SpecialKey { SpecialKey(rawValue: 0xa) }
        public static var `formFeed`: SpecialKey { SpecialKey(rawValue: 0xc) }
        public static var `carriageReturn`: SpecialKey { SpecialKey(rawValue: 0xd) }
        public static var `backTab`: SpecialKey { SpecialKey(rawValue: 0x19) }
        public static var `delete`: SpecialKey { SpecialKey(rawValue: 0x7f) }
        public static var `lineSeparator`: SpecialKey { SpecialKey(rawValue: 0x2028) }
        public static var `paragraphSeparator`: SpecialKey { SpecialKey(rawValue: 0x2029) }
        public static var `f1`: SpecialKey { SpecialKey(rawValue: 0xf704) }
        public static var `f2`: SpecialKey { SpecialKey(rawValue: 0xf705) }
        public static var `f3`: SpecialKey { SpecialKey(rawValue: 0xf706) }
        public static var `f4`: SpecialKey { SpecialKey(rawValue: 0xf707) }
        public static var `f5`: SpecialKey { SpecialKey(rawValue: 0xf708) }
        public static var `f6`: SpecialKey { SpecialKey(rawValue: 0xf709) }
        public static var `f7`: SpecialKey { SpecialKey(rawValue: 0xf70a) }
        public static var `f8`: SpecialKey { SpecialKey(rawValue: 0xf70b) }
        public static var `f9`: SpecialKey { SpecialKey(rawValue: 0xf70c) }
        public static var `f10`: SpecialKey { SpecialKey(rawValue: 0xf70d) }
        public static var `f11`: SpecialKey { SpecialKey(rawValue: 0xf70e) }
        public static var `f12`: SpecialKey { SpecialKey(rawValue: 0xf70f) }
        public static var `f13`: SpecialKey { SpecialKey(rawValue: 0xf710) }
        public static var `f14`: SpecialKey { SpecialKey(rawValue: 0xf711) }
        public static var `f15`: SpecialKey { SpecialKey(rawValue: 0xf712) }
        public static var `f16`: SpecialKey { SpecialKey(rawValue: 0xf713) }
        public static var `f17`: SpecialKey { SpecialKey(rawValue: 0xf714) }
        public static var `f18`: SpecialKey { SpecialKey(rawValue: 0xf715) }
        public static var `f19`: SpecialKey { SpecialKey(rawValue: 0xf716) }
        public static var `f20`: SpecialKey { SpecialKey(rawValue: 0xf717) }
        public static var `f21`: SpecialKey { SpecialKey(rawValue: 0xf718) }
        public static var `f22`: SpecialKey { SpecialKey(rawValue: 0xf719) }
        public static var `f23`: SpecialKey { SpecialKey(rawValue: 0xf71a) }
        public static var `f24`: SpecialKey { SpecialKey(rawValue: 0xf71b) }
        public static var `f25`: SpecialKey { SpecialKey(rawValue: 0xf71c) }
        public static var `f26`: SpecialKey { SpecialKey(rawValue: 0xf71d) }
        public static var `f27`: SpecialKey { SpecialKey(rawValue: 0xf71e) }
        public static var `f28`: SpecialKey { SpecialKey(rawValue: 0xf71f) }
        public static var `f29`: SpecialKey { SpecialKey(rawValue: 0xf720) }
        public static var `f30`: SpecialKey { SpecialKey(rawValue: 0xf721) }
        public static var `f31`: SpecialKey { SpecialKey(rawValue: 0xf722) }
        public static var `f32`: SpecialKey { SpecialKey(rawValue: 0xf723) }
        public static var `f33`: SpecialKey { SpecialKey(rawValue: 0xf724) }
        public static var `f34`: SpecialKey { SpecialKey(rawValue: 0xf725) }
        public static var `f35`: SpecialKey { SpecialKey(rawValue: 0xf726) }
    }
    public var specialKey: SpecialKey? {
        guard let s = charactersIgnoringModifiers, s.length == 1 else { return nil }
        let c = Int(s.character(at: 0))
        return all.contains(c) ? SpecialKey(rawValue: c) : nil
    }
}
private let all: Set<Int> = [0x3, 0x8, 0x9, 0xa, 0xc, 0xd, 0x19, 0x7f, 0x2028, 0x2029, 0xf700, 0xf701, 0xf702, 0xf703, 0xf704, 0xf705, 0xf706, 0xf707, 0xf708, 0xf709, 0xf70a, 0xf70b, 0xf70c, 0xf70d, 0xf70e, 0xf70f, 0xf710, 0xf711, 0xf712, 0xf713, 0xf714, 0xf715, 0xf716, 0xf717, 0xf718, 0xf719, 0xf71a, 0xf71b, 0xf71c, 0xf71d, 0xf71e, 0xf71f, 0xf720, 0xf721, 0xf722, 0xf723, 0xf724, 0xf725, 0xf726, 0xf727, 0xf728, 0xf729, 0xf72a, 0xf72b, 0xf72c, 0xf72d, 0xf72e, 0xf72f, 0xf730, 0xf731, 0xf732, 0xf733, 0xf734, 0xf735, 0xf736, 0xf737, 0xf738, 0xf739, 0xf73a, 0xf73b, 0xf73c, 0xf73d, 0xf73e, 0xf73f, 0xf740, 0xf741, 0xf742, 0xf743, 0xf744, 0xf745, 0xf746, 0xf747]

extension NSSound { public static func beep() { NSBeep() } }
extension CGRect {
    public func fill(using operation: NSCompositingOperation = NSCompositingOperation(rawValue: 2)!) { NSRectFillUsingOperation(self, operation) }
}
extension NSScreen {
    public var auxiliaryTopLeftArea: CGRect? { nil }
    public var auxiliaryTopRightArea: CGRect? { nil }
}
public protocol _AppKitKitNumericRawRepresentable: RawRepresentable, Comparable where RawValue: Comparable & Numeric {}
extension _AppKitKitNumericRawRepresentable {
    public static func < (lhs: Self, rhs: Self) -> Bool { lhs.rawValue < rhs.rawValue }
    public static func + (lhs: Self, rhs: RawValue) -> Self { Self(rawValue: lhs.rawValue + rhs)! }
    public static func - (lhs: Self, rhs: RawValue) -> Self { Self(rawValue: lhs.rawValue - rhs)! }
    public static func - (lhs: Self, rhs: Self) -> RawValue { lhs.rawValue - rhs.rawValue }
    public static func += (lhs: inout Self, rhs: RawValue) { lhs = lhs + rhs }
    public static func -= (lhs: inout Self, rhs: RawValue) { lhs = lhs - rhs }
}
extension NSLayoutPriority: _AppKitKitNumericRawRepresentable {}
extension NSColor: _ExpressibleByColorLiteral {
    @nonobjc public required convenience init(_colorLiteralRed red: Float, green: Float, blue: Float, alpha: Float) {
        self.init(srgbRed: CGFloat(Double(red)), green: CGFloat(Double(green)), blue: CGFloat(Double(blue)), alpha: CGFloat(Double(alpha)))
    }
}
extension NSWindow.Level: _AppKitKitNumericRawRepresentable {}
extension NSImage: _ExpressibleByImageLiteral {
    @nonobjc public required convenience init(imageLiteralResourceName name: String) {
        self.init(copying: name.withCString { wm_image_object($0) })
    }
}
extension CGRect {
    public func clip() { NSRectClip(self) }
    public func frame(withWidth width: CGFloat = 1.0, using operation: NSCompositingOperation = NSCompositingOperation(rawValue: 2)!) { NSFrameRectWithWidthUsingOperation(self, width, operation) }
}
@_silgen_name("wm_image_object") func wm_image_object(_ name: UnsafePointer<CChar>) -> NSImage
@_silgen_name("NSApplicationMain") func applicationMain(_ argc: Int32, _ argv: UnsafeMutablePointer<UnsafeMutablePointer<Int8>?>) -> Int32
public func NSApplicationMain(_ argc: Int32, _ argv: UnsafeMutablePointer<UnsafeMutablePointer<Int8>?>) -> Int32 { applicationMain(argc, argv) }

// MARK: pictures and colours of the app, attributes of text, property wrappers
extension NSImage {
    public convenience init(resource: ImageResource) { self.init(copying: NSImage.wmImage(in: resource._wmBundle, name: resource._wmName as NSString)) }
}
extension NSColor {
    public convenience init(resource: ColorResource) {
        let c = NSColor.wmNamed(resource._wmName as NSString, resource._wmBundle)?.usingSRGB() ?? NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)
        self.init(srgbRed: c.redComponent, green: c.greenComponent, blue: c.blueComponent, alpha: c.alphaComponent)
    }
}
extension AttributeScopes {
    public struct AppKitAttributes: AttributeScope {
        public let font: FontAttribute
        public let foregroundColor: ForegroundColorAttribute
        public let backgroundColor: BackgroundColorAttribute
        public let underlineColor: UnderlineColorAttribute
        public let kern: KernAttribute
        public let toolTip: ToolTipAttribute
        @frozen public enum FontAttribute: AttributedStringKey { public typealias Value = NSFont; public static var name: String { "NSFont" } }
        @frozen public enum ForegroundColorAttribute: AttributedStringKey { public typealias Value = NSColor; public static var name: String { "NSColor" } }
        @frozen public enum BackgroundColorAttribute: AttributedStringKey { public typealias Value = NSColor; public static var name: String { "NSBackgroundColor" } }
        @frozen public enum UnderlineColorAttribute: AttributedStringKey { public typealias Value = NSColor; public static var name: String { "NSUnderlineColor" } }
        @frozen public enum KernAttribute: AttributedStringKey { public typealias Value = CGFloat; public static var name: String { "NSKern" } }
        @frozen public enum ToolTipAttribute: AttributedStringKey { public typealias Value = String; public static var name: String { "NSToolTip" } }
    }
    public var appKit: AppKitAttributes.Type { AppKitAttributes.self }
}
extension AttributeDynamicLookup {
    public subscript<T>(dynamicMember keyPath: KeyPath<AttributeScopes.AppKitAttributes, T>) -> T where T: AttributedStringKey { get { self[T.self] } }
}
extension NSMenuItem { public static func sectionHeader(title: String) -> NSMenuItem { NSMenuItem.wmHeader(title as NSString) } }
extension NSStoryboard {
    public func instantiateInitialController<C>(creator: ((NSCoder) -> C?)? = nil) -> C? where C: NSViewController { wmInitial() as? C }
}
extension NSViewController {
    @propertyWrapper public struct ViewLoading<Value> {
        var value: Value?
        public init() {}
        public init(wrappedValue: Value) { value = wrappedValue }
        public static subscript<E>(_enclosingInstance o: E, wrapped _: ReferenceWritableKeyPath<E, Value>, storage storage: ReferenceWritableKeyPath<E, ViewLoading<Value>>) -> Value where E: NSViewController {
            get { if o[keyPath: storage].value == nil { _ = o.view }; return o[keyPath: storage].value! }
            set { o[keyPath: storage].value = newValue }
        }
        @available(*, unavailable) public var wrappedValue: Value { get { fatalError() } set { fatalError() } }
    }
}
public protocol NSViewInvalidating { func invalidate(view: NSView) }
extension NSView {
    public enum Invalidations {
        public struct Display: NSViewInvalidating { public init() {}; public func invalidate(view: NSView) { view.needsDisplay = true } }
        public struct Layout: NSViewInvalidating { public init() {}; public func invalidate(view: NSView) { view.needsLayout = true } }
        public struct Constraints: NSViewInvalidating { public init() {}; public func invalidate(view: NSView) { view.needsUpdateConstraints = true } }
        public struct IntrinsicContentSize: NSViewInvalidating { public init() {}; public func invalidate(view: NSView) { view.invalidateIntrinsicContentSize() } }
        public struct RestorableState: NSViewInvalidating { public init() {}; public func invalidate(view: NSView) {} }
        public struct Tuple<A, B>: NSViewInvalidating where A: NSViewInvalidating, B: NSViewInvalidating {
            var a: A, b: B
            public init(_ a: A, _ b: B) { self.a = a; self.b = b }
            public func invalidate(view: NSView) { a.invalidate(view: view); b.invalidate(view: view) }
        }
    }
    @propertyWrapper public struct Invalidating<Value, InvalidationType> where Value: Equatable, InvalidationType: NSViewInvalidating {
        var value: Value, how: InvalidationType
        public init(wrappedValue: Value, _ invalidation: InvalidationType) { value = wrappedValue; how = invalidation }
        public static subscript<E>(_enclosingInstance o: E, wrapped _: ReferenceWritableKeyPath<E, Value>, storage storage: ReferenceWritableKeyPath<E, Invalidating<Value, InvalidationType>>) -> Value where E: NSView {
            get { o[keyPath: storage].value }
            set {
                let w = o[keyPath: storage]
                if w.value != newValue { o[keyPath: storage].value = newValue; w.how.invalidate(view: o) }
            }
        }
        @available(*, unavailable) public var wrappedValue: Value { get { fatalError() } set { fatalError() } }
    }
}
extension NSView {
    /// Parts of a view that stay clear of rounded window corners; windows on Windows need no extra room.
    public struct LayoutRegion {
        public enum AdaptivityAxis { case horizontal, vertical }
        let margin: CGFloat
        public static func margins(cornerAdaptation: AdaptivityAxis? = nil) -> LayoutRegion { .init(margin: 20) }
        public static func safeArea(cornerAdaptation: AdaptivityAxis? = nil) -> LayoutRegion { .init(margin: 0) }
    }
    public func edgeInsets(for region: LayoutRegion) -> NSEdgeInsets { NSEdgeInsets(top: region.margin, left: region.margin, bottom: region.margin, right: region.margin) }
}
