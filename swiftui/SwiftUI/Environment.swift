// What views can ask their surroundings for.
import Foundation

protocol Keyed: EnvironmentKey {}
enum EK {
    struct color: EnvironmentKey { static var defaultValue: Color? { nil } }
    struct paint: EnvironmentKey { static var defaultValue: Paint? { nil } }
    struct font: EnvironmentKey { static var defaultValue: Font? { nil } }
    struct lines: EnvironmentKey { static var defaultValue: Int? { nil } }
    struct enabled: EnvironmentKey { static var defaultValue: Bool { true } }
    struct scheme: EnvironmentKey { static var defaultValue: ColorScheme { .light } }
    struct contrast: EnvironmentKey { static var defaultValue: ColorSchemeContrast { .standard } }
    struct size: EnvironmentKey { static var defaultValue: ControlSize { .regular } }
    struct align: EnvironmentKey { static var defaultValue: TextAlignment { .leading } }
    struct trunc: EnvironmentKey { static var defaultValue: Text.TruncationMode { .tail } }
    struct textCase: EnvironmentKey { static var defaultValue: Text.Case? { nil } }
    struct spacing: EnvironmentKey { static var defaultValue: CGFloat { 0 } }
    struct scaleFactor: EnvironmentKey { static var defaultValue: CGFloat { 1 } }
    struct direction: EnvironmentKey { static var defaultValue: LayoutDirection { .leftToRight } }
    struct transition: EnvironmentKey { static var defaultValue: ContentTransition { .identity } }
    struct dismiss: EnvironmentKey { static var defaultValue: DismissAction { DismissAction {} } }
    struct openURL: EnvironmentKey { static var defaultValue: OpenURLAction { OpenURLAction(handler: { _ in .systemAction }) } }
    struct active: EnvironmentKey { static var defaultValue: Bool { true } }
    struct sidebar: EnvironmentKey { static var defaultValue: SidebarRowSize { .medium } }
    struct accent: EnvironmentKey { static var defaultValue: Color? { nil } }
    struct tint: EnvironmentKey { static var defaultValue: AnyShapeStyle? { nil } }
    struct phase: EnvironmentKey { static var defaultValue: ScenePhase { .active } }
    struct scrolls: EnvironmentKey { static var defaultValue: Bool { true } }
    struct control: EnvironmentKey { static var defaultValue: ControlActiveState { .key } }
    struct image: EnvironmentKey { static var defaultValue: Image.Scale { .medium } }
    struct indicator: EnvironmentKey { static var defaultValue: Visibility { .automatic } }
    struct labels: EnvironmentKey { static var defaultValue: Bool { false } }
    struct display: EnvironmentKey { static var defaultValue: CGFloat { 1 } }
    struct reduce: EnvironmentKey { static var defaultValue: Bool { false } }
    struct locale: EnvironmentKey { static var defaultValue: Locale { .autoupdatingCurrent } }
    struct zone: EnvironmentKey { static var defaultValue: TimeZone { .autoupdatingCurrent } }
    struct calendar: EnvironmentKey { static var defaultValue: Calendar { .autoupdatingCurrent } }
    struct bold: EnvironmentKey { static var defaultValue: Bool? { nil } }
    struct mono: EnvironmentKey { static var defaultValue: Bool? { nil } }
    struct italic: EnvironmentKey { static var defaultValue: Bool { false } }
    struct under: EnvironmentKey { static var defaultValue: Bool { false } }
    struct strike: EnvironmentKey { static var defaultValue: Bool { false } }
    struct submit: EnvironmentKey { static var defaultValue: [() -> Void] { [] } }
    struct selected: EnvironmentKey { static var defaultValue: Bool { false } }
    struct bars: EnvironmentKey { static var defaultValue: Bool { true } }
    struct margins: EnvironmentKey { static var defaultValue: EdgeInsets { EdgeInsets() } }
    struct anchor: EnvironmentKey { static var defaultValue: UnitPoint? { nil } }
    struct scrollFill: EnvironmentKey { static var defaultValue: Bool { true } }
    struct reset: EnvironmentKey { static var defaultValue: Int { 0 } }
}
extension EnvironmentValues {
    public var foregroundColor: Color? { get { self[EK.color.self] } set { self[EK.color.self] = newValue; if let c = newValue { self[EK.paint.self] = .color(c.isAccent ? accent.rgba : c.rgba) } else { self[EK.paint.self] = nil } } }
    /// What text, symbols and shapes without a style of their own are painted with.
    var foreground: Paint { get { self[EK.paint.self] ?? .color(Color.primary.rgba) } set { self[EK.paint.self] = newValue } }
    public var font: Font? { get { self[EK.font.self] } set { self[EK.font.self] = newValue } }
    public var lineLimit: Int? { get { self[EK.lines.self] } set { self[EK.lines.self] = newValue } }
    public var isEnabled: Bool { get { self[EK.enabled.self] } set { self[EK.enabled.self] = newValue } }
    public var colorScheme: ColorScheme { get { self[EK.scheme.self] } set { self[EK.scheme.self] = newValue } }
    public var colorSchemeContrast: ColorSchemeContrast { self[EK.contrast.self] }
    public var controlSize: ControlSize { get { self[EK.size.self] } set { self[EK.size.self] = newValue } }
    public var multilineTextAlignment: TextAlignment { get { self[EK.align.self] } set { self[EK.align.self] = newValue } }
    public var truncationMode: Text.TruncationMode { get { self[EK.trunc.self] } set { self[EK.trunc.self] = newValue } }
    public var textCase: Text.Case? { get { self[EK.textCase.self] } set { self[EK.textCase.self] = newValue } }
    public var lineSpacing: CGFloat { get { self[EK.spacing.self] } set { self[EK.spacing.self] = newValue } }
    public var minimumScaleFactor: CGFloat { get { self[EK.scaleFactor.self] } set { self[EK.scaleFactor.self] = newValue } }
    public var layoutDirection: LayoutDirection { get { self[EK.direction.self] } set { self[EK.direction.self] = newValue } }
    public var contentTransition: ContentTransition { get { self[EK.transition.self] } set { self[EK.transition.self] = newValue } }
    public internal(set) var dismiss: DismissAction { get { self[EK.dismiss.self] } set { self[EK.dismiss.self] = newValue } }
    public var openURL: OpenURLAction { get { self[EK.openURL.self] } set { self[EK.openURL.self] = newValue } }
    public var openWindow: OpenWindowAction { OpenWindowAction() }
    public var openSettings: OpenSettingsAction { OpenSettingsAction() }
    public var dismissWindow: DismissWindowAction { DismissWindowAction() }
    public var appearsActive: Bool { get { self[EK.active.self] } set { self[EK.active.self] = newValue } }
    public var sidebarRowSize: SidebarRowSize { get { self[EK.sidebar.self] } set { self[EK.sidebar.self] = newValue } }
    public var accentColor: Color? { get { self[EK.accent.self] } set { self[EK.accent.self] = newValue } }
    public var tint: AnyShapeStyle? { get { self[EK.tint.self] } set { self[EK.tint.self] = newValue } }
    public var scenePhase: ScenePhase { get { self[EK.phase.self] } set { self[EK.phase.self] = newValue } }
    public var isScrollEnabled: Bool { get { self[EK.scrolls.self] } set { self[EK.scrolls.self] = newValue } }
    public var controlActiveState: ControlActiveState { get { self[EK.control.self] } set { self[EK.control.self] = newValue } }
    public var imageScale: Image.Scale { get { self[EK.image.self] } set { self[EK.image.self] = newValue } }
    public var menuIndicatorVisibility: Visibility { get { self[EK.indicator.self] } set { self[EK.indicator.self] = newValue } }
    public var labelsHidden: Bool { get { self[EK.labels.self] } set { self[EK.labels.self] = newValue } }
    public var displayScale: CGFloat { get { self[EK.display.self] } set { self[EK.display.self] = newValue } }
    public var pixelLength: CGFloat { CGFloat(1 / displayScale.native) }
    public var accessibilityReduceMotion: Bool { self[EK.reduce.self] }
    public var accessibilityReduceTransparency: Bool { self[EK.reduce.self] }
    public var accessibilityDifferentiateWithoutColor: Bool { self[EK.reduce.self] }
    public var accessibilityVoiceOverEnabled: Bool { self[EK.reduce.self] }
    public var accessibilityEnabled: Bool { get { self[EK.reduce.self] } set {} }
    public var locale: Locale { get { self[EK.locale.self] } set { self[EK.locale.self] = newValue } }
    public var timeZone: TimeZone { get { self[EK.zone.self] } set { self[EK.zone.self] = newValue } }
    public var calendar: Calendar { get { self[EK.calendar.self] } set { self[EK.calendar.self] = newValue } }
    public var isFocused: Bool { false }
    public var isSearching: Bool { false }
    /// Colour of switches, prominent buttons and selections.
    var accent: Color {
        if let c = self[EK.accent.self], !c.isAccent { return c }
        return Color.accentColor
    }
    var tintPaint: Paint { if let t = self[EK.tint.self] { return t.paint(self.without(EK.tint.self)) }; return .color(accent.rgba) }
    func without<K: EnvironmentKey>(_ k: K.Type) -> EnvironmentValues { var e = self; e.values[ObjectIdentifier(k)] = nil; return e }
    var textFont: Font {
        var f = font ?? (controlSize == .small ? .subheadline : controlSize == .mini ? Font(9) : .body)
        if let b = self[EK.bold.self] { f = f.with(bold: b) }
        if let m = self[EK.mono.self] { f = f.with(mono: m) }
        if self[EK.italic.self] { f = f.italic() }
        return f
    }
    /// The foreground, paler where things are switched off.
    var ink: Paint { isEnabled ? foreground : foreground.faded(0.4) }
}
func wm_fill_environment(_ e: inout EnvironmentValues, _ h: Host) {}

public struct DismissAction { let f: () -> Void; init(_ f: @escaping () -> Void) { self.f = f }; public func callAsFunction() { f() } }
public struct OpenURLAction {
    public struct Result { var url: URL?, done: Bool; public static let handled = Result(url: nil, done: true), discarded = Result(url: nil, done: true), systemAction = Result(url: nil, done: false); public static func systemAction(_ url: URL) -> Result { Result(url: url, done: false) } }
    let f: (URL) -> Result
    public init(handler: @escaping (URL) -> Result) { f = handler }
    public func callAsFunction(_ url: URL) { callAsFunction(url) { _ in } }
    public func callAsFunction(_ url: URL, completion: @escaping (Bool) -> Void) {
        let r = f(url)
        completion(r.done || NSWorkspace.wmShared().open((r.url ?? url) as NSURL))
    }
}
extension View {
    public func controlSize(_ controlSize: ControlSize) -> some View { environment(\.controlSize, controlSize) }
    public func labelsHidden() -> some View { environment(\.labelsHidden, true) }
    public func disabled(_ disabled: Bool) -> some View { modifier(LocalModifier(change: { if disabled { $0.isEnabled = false } })) }
    public func lineLimit(_ n: Int?) -> some View { environment(\.lineLimit, n) }
    public func lineLimit(_ limit: Int, reservesSpace: Bool) -> some View { environment(\.lineLimit, limit) }
    public func lineLimit(_ limit: PartialRangeFrom<Int>) -> some View { environment(\.lineLimit, nil) }
    public func lineLimit(_ limit: PartialRangeThrough<Int>) -> some View { environment(\.lineLimit, limit.upperBound) }
    public func lineLimit(_ limit: ClosedRange<Int>) -> some View { environment(\.lineLimit, limit.upperBound) }
    public func multilineTextAlignment(_ alignment: TextAlignment) -> some View { environment(\.multilineTextAlignment, alignment) }
    public func truncationMode(_ mode: Text.TruncationMode) -> some View { environment(\.truncationMode, mode) }
    public func minimumScaleFactor(_ factor: CGFloat) -> some View { environment(\.minimumScaleFactor, factor) }
    public func lineSpacing(_ lineSpacing: CGFloat) -> some View { environment(\.lineSpacing, lineSpacing) }
    public func textCase(_ textCase: Text.Case?) -> some View { environment(\.textCase, textCase) }
    public func menuIndicator(_ visibility: Visibility) -> some View { environment(\.menuIndicatorVisibility, visibility) }
    public func imageScale(_ scale: Image.Scale) -> some View { environment(\.imageScale, scale) }
    public func fontWeight(_ weight: Font.Weight?) -> some View { modifier(LocalModifier(change: { $0[EK.bold.self] = weight?.isBold })) }
    public func bold(_ isActive: Bool = true) -> some View { modifier(LocalModifier(change: { if isActive { $0[EK.bold.self] = true } })) }
    public func italic(_ isActive: Bool = true) -> some View { modifier(LocalModifier(change: { $0[EK.italic.self] = isActive })) }
    public func underline(_ isActive: Bool = true, pattern: Text.LineStyle.Pattern = .solid, color: Color? = nil) -> some View { modifier(LocalModifier(change: { $0[EK.under.self] = isActive })) }
    public func strikethrough(_ isActive: Bool = true, pattern: Text.LineStyle.Pattern = .solid, color: Color? = nil) -> some View { modifier(LocalModifier(change: { $0[EK.strike.self] = isActive })) }
    public func monospaced(_ isActive: Bool = true) -> some View { modifier(LocalModifier(change: { $0[EK.mono.self] = isActive ? true : nil })) }
    public func fontDesign(_ design: Font.Design?) -> some View { modifier(LocalModifier(change: { $0[EK.mono.self] = design == .monospaced ? true : nil })) }
    public func fontWidth(_ width: Font.Width?) -> some View { modifier(LocalModifier()) }
    public func monospacedDigit() -> some View { modifier(LocalModifier()) }
    public func tracking(_ tracking: CGFloat) -> some View { modifier(LocalModifier()) }
    public func kerning(_ kerning: CGFloat) -> some View { modifier(LocalModifier()) }
    public func baselineOffset(_ baselineOffset: CGFloat) -> some View { modifier(LocalModifier()) }
    public func symbolRenderingMode(_ mode: SymbolRenderingMode?) -> some View { modifier(LocalModifier()) }
    public func symbolVariant(_ variant: SymbolVariants) -> some View { modifier(LocalModifier()) }
    public func allowsTightening(_ flag: Bool) -> some View { modifier(LocalModifier()) }
    public func dynamicTypeSize(_ size: DynamicTypeSize) -> some View { modifier(LocalModifier()) }
    public func textSelection<S: TextSelectability>(_ selectability: S) -> some View { modifier(LocalModifier()) }
    public func scrollDisabled(_ disabled: Bool) -> some View { environment(\.isScrollEnabled, !disabled) }
    public func onSubmit(of triggers: SubmitTriggers = .text, _ action: @escaping () -> Void) -> some View { modifier(LocalModifier(change: { $0[EK.submit.self].append(action) })) }
    public func submitLabel(_ submitLabel: SubmitLabel) -> some View { modifier(LocalModifier()) }
    public func submitScope(_ isBlocking: Bool = true) -> some View { modifier(LocalModifier(change: { if isBlocking { $0[EK.submit.self] = [] } })) }
}
public struct SubmitLabel: Sendable { var n = 0; public static var done: Self { .init() }; public static var go: Self { .init(n: 1) }; public static var send: Self { .init(n: 2) }; public static var search: Self { .init(n: 3) }; public static var `return`: Self { .init(n: 4) }; public static var next: Self { .init(n: 5) }; public static var `continue`: Self { .init(n: 6) } }
public struct SubmitTriggers: OptionSet, Sendable { public let rawValue: UInt; public init(rawValue: UInt) { self.rawValue = rawValue }; public static let text = SubmitTriggers(rawValue: 1), search = SubmitTriggers(rawValue: 2) }
public enum DynamicTypeSize: Hashable, Comparable, CaseIterable, Sendable { case xSmall, small, medium, large, xLarge, xxLarge, xxxLarge, accessibility1, accessibility2, accessibility3, accessibility4, accessibility5 }
public protocol TextSelectability { static var allowsSelection: Bool { get } }
public struct EnabledTextSelectability: TextSelectability { public init() {}; public static let allowsSelection = true }
public struct DisabledTextSelectability: TextSelectability { public init() {}; public static let allowsSelection = false }
extension TextSelectability where Self == EnabledTextSelectability { public static var enabled: EnabledTextSelectability { .init() } }
extension TextSelectability where Self == DisabledTextSelectability { public static var disabled: DisabledTextSelectability { .init() } }
