// Buttons, switches, pickers, sliders, fields, menus and their styles.
import Foundation
import FoundationNew
import DeveloperToolsSupport

public enum ColorScheme: CaseIterable, Sendable { case light, dark }
enum ButtonLook: Equatable { case bordered, borderless, plain, link, prominent }
struct ButtonKey: EnvironmentKey { static var defaultValue: ButtonLook { .bordered } }
struct MenuKey: EnvironmentKey { static var defaultValue: ButtonLook { .bordered } }
struct FieldKey: EnvironmentKey { static var defaultValue: Bool { false } }
/// A button style written by the app; `nil` = the look in `ButtonKey`.
struct ButtonStyleKey: EnvironmentKey { static var defaultValue: ((ButtonParts, Ctx) -> [Node])? { nil } }
struct BorderKey: EnvironmentKey { static var defaultValue: Double? { nil } }
/// True inside menus: styles of the app do not apply there.
struct InMenuKey: EnvironmentKey { static var defaultValue: Bool { false } }

// MARK: buttons

public struct ButtonRole: Equatable, Sendable {
    var n: Int
    public static let destructive = ButtonRole(n: 1), cancel = ButtonRole(n: 2), confirm = ButtonRole(n: 3), close = ButtonRole(n: 4)
    public static func == (a: ButtonRole, b: ButtonRole) -> Bool { a.n == b.n }
}
struct ButtonParts { let role: ButtonRole?, label: Slot, action: () -> Void }
public struct ButtonStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public let role: ButtonRole?
    public let label: Label
    public let isPressed: Bool
}
public struct PrimitiveButtonStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public let role: ButtonRole?
    public let label: Label
    let action: () -> Void
    public func trigger() { action() }
}
public protocol ButtonStyle {
    associatedtype Body: View
    @ViewBuilder func makeBody(configuration: Configuration) -> Body
    typealias Configuration = ButtonStyleConfiguration
}
public protocol PrimitiveButtonStyle {
    associatedtype Body: View
    @ViewBuilder func makeBody(configuration: Configuration) -> Body
    typealias Configuration = PrimitiveButtonStyleConfiguration
}
protocol BuiltinButton { var look: ButtonLook { get } }
func plainBody(_ c: PrimitiveButtonStyleConfiguration, _ l: ButtonLook) -> some View { Raw { x in buttonNodes(ButtonParts(role: c.role, label: c.label.s, action: c.action), x, l) } }
public struct DefaultButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .bordered }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct BorderedButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .bordered }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct BorderedProminentButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .prominent }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct BorderlessButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .borderless }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct PlainButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .plain }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct LinkButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .link }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct AccessoryBarButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .borderless }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct AccessoryBarActionButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .bordered }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct CardButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .plain }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct GlassButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .bordered }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
public struct GlassProminentButtonStyle: PrimitiveButtonStyle, BuiltinButton { public init() {}; var look: ButtonLook { .prominent }; public func makeBody(configuration: Configuration) -> some View { plainBody(configuration, look) } }
extension PrimitiveButtonStyle where Self == DefaultButtonStyle { public static var automatic: DefaultButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == BorderedButtonStyle { public static var bordered: BorderedButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == BorderedProminentButtonStyle { public static var borderedProminent: BorderedProminentButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == BorderlessButtonStyle { public static var borderless: BorderlessButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == PlainButtonStyle { public static var plain: PlainButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == LinkButtonStyle { public static var link: LinkButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == AccessoryBarButtonStyle { public static var accessoryBar: AccessoryBarButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == AccessoryBarActionButtonStyle { public static var accessoryBarAction: AccessoryBarActionButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == GlassButtonStyle { public static var glass: GlassButtonStyle { .init() } }
extension PrimitiveButtonStyle where Self == GlassProminentButtonStyle { public static var glassProminent: GlassProminentButtonStyle { .init() } }

/// The shortcut of a view works while the view is there.
final class ShortcutNode: Wrapper {
    let s: KeyboardShortcut, f: () -> Void
    init(_ n: Node, _ s: KeyboardShortcut, _ f: @escaping () -> Void) { self.s = s; self.f = f; super.init(n) }
    override func place(_ r: R, _ h: Host) { h.shortcuts.append((s, f)); child.place(r, h) }
}
func shortcut(_ n: Node, _ c: Ctx, _ f: @escaping () -> Void) -> Node { c.env.isEnabled ? c.env.keyboardShortcut.map { ShortcutNode(n, $0, f) } ?? n : n }
func buttonNodes(_ p: ButtonParts, _ c: Ctx, _ look: ButtonLook) -> [Node] {
    var i = c
    i.env[ButtonStyleKey.self] = nil
    i.env.keyboardShortcut = nil
    let tint = c.env.tintPaint.flat
    switch look {
    case .prominent: i.env.foregroundColor = Color.white
    case .link: i.env.foregroundColor = Color(RGBA(r: 0, g: 0.41, b: 0.85))
    case .borderless: if i.env.foregroundColor == nil, c.env[EK.tint.self] != nil { i.env.foreground = .color(tint) }
    default: break
    }
    if p.role == .destructive, look != .plain, look != .prominent { i.env.foregroundColor = Color.red }
    if let r = p.role { c.host.alertRoles[c.path] = r.n }
    let n = ButtonNode(row(p.label.f(i), 4), look, c.env.isEnabled, c.path, size: c.env.controlSize, tint: p.role == .destructive ? Color.red.rgba : tint, round: c.env[BorderKey.self], p.action)
    return [shortcut(n, c, p.action)]
}
public struct Button<Label: View>: View, Primitive {
    var role: ButtonRole?
    var action: () -> Void
    var label: Label
    public init(action: @escaping () -> Void, @ViewBuilder label: () -> Label) { self.action = action; self.label = label() }
    public init(role: ButtonRole?, action: @escaping () -> Void, @ViewBuilder label: () -> Label) { self.role = role; self.action = action; self.label = label() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let l = label, p = ButtonParts(role: role, label: Slot { build(l, $0.child("B")) }, action: action)
        if !c.env[InMenuKey.self], let f = c.env[ButtonStyleKey.self] { return f(p, c) }
        let k = c.env.keyboardShortcut
        return buttonNodes(p, c, k?.key == .return && c.env[ButtonKey.self] == .bordered ? .prominent : c.env[ButtonKey.self])
    }
}
extension Button where Label == Text {
    public init(_ titleKey: LocalizedStringKey, action: @escaping () -> Void) { self.init(action: action) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, action: @escaping () -> Void) { self.init(action: action) { Text(title) } }
    public init(_ titleKey: LocalizedStringKey, role: ButtonRole?, action: @escaping () -> Void) { self.init(role: role, action: action) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, role: ButtonRole?, action: @escaping () -> Void) { self.init(role: role, action: action) { Text(title) } }
    public init(_ titleResource: LocalizedStringResource, action: @escaping () -> Void) { self.init(action: action) { Text(titleResource) } }
}
extension Button where Label == SwiftUI.Label<Text, Image> {
    public init(_ titleKey: LocalizedStringKey, systemImage: String, action: @escaping () -> Void) { self.init(action: action) { SwiftUI.Label(titleKey, systemImage: systemImage) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, action: @escaping () -> Void) { self.init(action: action) { SwiftUI.Label(title, systemImage: systemImage) } }
    public init(_ titleKey: LocalizedStringKey, systemImage: String, role: ButtonRole?, action: @escaping () -> Void) { self.init(role: role, action: action) { SwiftUI.Label(titleKey, systemImage: systemImage) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, role: ButtonRole?, action: @escaping () -> Void) { self.init(role: role, action: action) { SwiftUI.Label(title, systemImage: systemImage) } }
    public init(_ titleKey: LocalizedStringKey, image: ImageResource, action: @escaping () -> Void) { self.init(action: action) { SwiftUI.Label(titleKey, image: image) } }
}
extension Button where Label == PrimitiveButtonStyleConfiguration.Label {
    public init(_ configuration: PrimitiveButtonStyleConfiguration) { role = configuration.role; action = configuration.action; label = configuration.label }
}
extension View {
    public func buttonStyle<S: PrimitiveButtonStyle>(_ style: S) -> some View {
        modifier(LocalModifier(change: { e in
            if let b = style as? BuiltinButton { e[ButtonKey.self] = b.look; e[ButtonStyleKey.self] = nil; return }
            e[ButtonStyleKey.self] = { p, c in
                var s = style, i = c
                i.env[ButtonStyleKey.self] = nil
                installProperties(&s, c.child("style"))
                return build(s.makeBody(configuration: PrimitiveButtonStyleConfiguration(role: p.role, label: .init(s: p.label), action: p.action)), i).map { shortcut($0, c, p.action) }
            }
        }))
    }
    public func buttonStyle<S: ButtonStyle>(_ style: S) -> some View {
        modifier(LocalModifier(change: { e in
            e[ButtonStyleKey.self] = { p, c in
                var s = style, i = c
                i.env[ButtonStyleKey.self] = nil
                i.env.keyboardShortcut = nil
                installProperties(&s, c.child("style"))
                let n = row(build(s.makeBody(configuration: ButtonStyleConfiguration(role: p.role, label: .init(s: p.label), isPressed: c.host.pressed == c.path)), i))
                return [shortcut(ButtonNode(n, .plain, c.env.isEnabled, c.path, pressable: true, p.action), c, p.action)]
            }
        }))
    }
    public func buttonBorderShape(_ shape: ButtonBorderShape) -> some View { modifier(LocalModifier(change: { $0[BorderKey.self] = shape.kind == 0 ? nil : shape.kind == 2 ? shape.radius.native : 1000 })) }
    public func buttonRepeatBehavior(_ behavior: ButtonRepeatBehavior) -> some View { modifier(LocalModifier()) }
}
public struct ButtonRepeatBehavior: Hashable, Sendable { var n = 0; public static let automatic = Self(), enabled = Self(n: 1), disabled = Self(n: 2) }
public struct Link<Label: View>: View, Primitive {
    var label: Label, url: URL
    public init(destination: URL, @ViewBuilder label: () -> Label) { self.label = label(); url = destination }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let o = c.env.openURL, u = url, l = label
        return buttonNodes(ButtonParts(role: nil, label: Slot { build(l, $0.child("L")) }, action: { o(u) }), c, .link)
    }
}
extension Link where Label == Text {
    public init(_ titleKey: LocalizedStringKey, destination: URL) { label = Text(titleKey); url = destination }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, destination: URL) { label = Text(title); url = destination }
}
public struct HelpLink: View, Primitive {
    var action: () -> Void
    public init(action: @escaping () -> Void) { self.action = action }
    public init(destination: URL) { action = { _ = NSWorkspace.wmShared().open(destination as NSURL) } }
    public init(anchor: String) { action = {} }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let t = TextNode([Run(text: "?", font: Font.headline.provider, color: Color.primary.rgba)], TextLook(lines: 1))
        let b = DecorNode(FrameNode(t, 20, 20, .center), [shapeNode(Circle(), .color(RGBA(r: 1, g: 1, b: 1))), shapeNode(Circle(), .color(RGBA(a: 0.2)), line: StrokeStyle(lineWidth: 0.8))], .center, true)
        return [ButtonNode(b, .plain, c.env.isEnabled, c.path, action)]
    }
}

// MARK: switches

public struct ToggleStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public let label: Label
    @Binding public var isOn: Bool
    public var isMixed: Bool = false
}
public protocol ToggleStyle {
    associatedtype Body: View
    @ViewBuilder func makeBody(configuration: Configuration) -> Body
    typealias Configuration = ToggleStyleConfiguration
}
public struct DefaultToggleStyle: ToggleStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { $0.env[SpreadKey.self] ? switchNodes(configuration, $0) : checkNodes(configuration, $0) } } }
public struct CheckboxToggleStyle: ToggleStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { checkNodes(configuration, $0) } } }
public struct SwitchToggleStyle: ToggleStyle {
    var tint: Color?
    public init() {}
    public init(tint: Color) { self.tint = tint }
    public func makeBody(configuration: Configuration) -> some View { Raw { c in var c = c; if let t = tint { c.env.tint = AnyShapeStyle(t) }; return switchNodes(configuration, c) } }
}
public struct ButtonToggleStyle: ToggleStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View { Raw { c in let b = configuration.$isOn; return buttonNodes(ButtonParts(role: nil, label: configuration.label.s, action: { b.wrappedValue.toggle() }), c, b.wrappedValue ? .prominent : .bordered) } }
}
extension ToggleStyle where Self == DefaultToggleStyle { public static var automatic: DefaultToggleStyle { .init() } }
extension ToggleStyle where Self == CheckboxToggleStyle { public static var checkbox: CheckboxToggleStyle { .init() } }
extension ToggleStyle where Self == SwitchToggleStyle { public static var `switch`: SwitchToggleStyle { .init() } }
extension ToggleStyle where Self == ButtonToggleStyle { public static var button: ButtonToggleStyle { .init() } }
func checkNodes(_ t: ToggleStyleConfiguration, _ c: Ctx) -> [Node] {
    let b = t.$isOn
    return [ButtonNode(row([CheckNode(b.wrappedValue)] + (c.env.labelsHidden ? [] : build(t.label, c)), 5), .plain, c.env.isEnabled, c.path) { b.wrappedValue.toggle() }]
}
func switchNodes(_ t: ToggleStyleConfiguration, _ c: Ctx) -> [Node] {
    let b = t.$isOn
    return pair(build(t.label, c), [ButtonNode(SwitchNode(b.wrappedValue, c.env.tintPaint.flat, c.env.controlSize, c.env.isEnabled), .plain, c.env.isEnabled, c.path) { b.wrappedValue.toggle() }], c)
}
final class SwitchNode: Node {
    let on: Bool, tint: RGBA, k: Double, enabled: Bool
    init(_ o: Bool, _ t: RGBA, _ s: ControlSize, _ e: Bool) { on = o; tint = t; enabled = e; k = s == .mini ? 0.7 : s == .small ? 0.82 : 1 }
    override func measured(_ p: Prop) -> Sz { Sz(w: 36 * k, h: 20 * k) }
    override func place(_ r: R, _ h: Host) {
        var c = on ? tint : RGBA(a: 0.16)
        if !enabled { c.a *= 0.5 }
        wm_fill(h.view, r.list, r.h / 2, c.list, 0)
        let d = r.h - 4
        wm_fill(h.view, [on ? r.x + r.w - d - 2 : r.x + 2, r.y + 2, d, d], d / 2, [1, 1, 1, 1], 0)
    }
}
struct ToggleStyleKey: EnvironmentKey { static var defaultValue: (any ToggleStyle)? { nil } }
public struct Toggle<Label: View>: View, Primitive {
    var isOn: Binding<Bool>
    var label: Label
    public init(isOn: Binding<Bool>, @ViewBuilder label: () -> Label) { self.isOn = isOn; self.label = label() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let l = label, b = isOn
        if c.env[InMenuKey.self] { return [ButtonNode(row([CheckNode(b.wrappedValue)] + build(l, c.child("T"))), .plain, c.env.isEnabled, c.path) { b.wrappedValue.toggle() }] }
        func go<S: ToggleStyle>(_ s: S) -> [Node] {
            var s = s, i = c
            i.env[ToggleStyleKey.self] = nil
            installProperties(&s, c.child("style"))
            return build(s.makeBody(configuration: ToggleStyleConfiguration(label: .init(s: Slot(l)), isOn: b)), i)
        }
        if let s = c.env[ToggleStyleKey.self] { return go(s) }
        return go(DefaultToggleStyle())
    }
}
extension Toggle where Label == Text {
    public init(_ titleKey: LocalizedStringKey, isOn: Binding<Bool>) { self.init(isOn: isOn) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, isOn: Binding<Bool>) { self.init(isOn: isOn) { Text(title) } }
}
extension Toggle where Label == SwiftUI.Label<Text, Image> {
    public init(_ titleKey: LocalizedStringKey, systemImage: String, isOn: Binding<Bool>) { self.init(isOn: isOn) { SwiftUI.Label(titleKey, systemImage: systemImage) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, isOn: Binding<Bool>) { self.init(isOn: isOn) { SwiftUI.Label(title, systemImage: systemImage) } }
}
extension Toggle where Label == ToggleStyleConfiguration.Label { public init(_ configuration: ToggleStyleConfiguration) { isOn = configuration.$isOn; label = configuration.label } }
extension View { public func toggleStyle<S: ToggleStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[ToggleStyleKey.self] = style })) } }

// MARK: pickers

public protocol PickerStyle { var _look: Int { get } }
extension PickerStyle { public var _look: Int { 0 } }
public struct DefaultPickerStyle: PickerStyle { public init() {} }
public struct MenuPickerStyle: PickerStyle { public init() {} }
public struct PopUpButtonPickerStyle: PickerStyle { public init() {} }
public struct SegmentedPickerStyle: PickerStyle { public init() {}; public var _look: Int { 1 } }
public struct RadioGroupPickerStyle: PickerStyle { public init() {}; public var _look: Int { 2 } }
public struct InlinePickerStyle: PickerStyle { public init() {}; public var _look: Int { 3 } }
public struct PalettePickerStyle: PickerStyle { public init() {}; public var _look: Int { 1 } }
public struct TabsPickerStyle: PickerStyle { public init() {}; public var _look: Int { 1 } }
extension PickerStyle where Self == DefaultPickerStyle { public static var automatic: DefaultPickerStyle { .init() } }
extension PickerStyle where Self == MenuPickerStyle { public static var menu: MenuPickerStyle { .init() } }
extension PickerStyle where Self == SegmentedPickerStyle { public static var segmented: SegmentedPickerStyle { .init() } }
extension PickerStyle where Self == RadioGroupPickerStyle { public static var radioGroup: RadioGroupPickerStyle { .init() } }
extension PickerStyle where Self == InlinePickerStyle { public static var inline: InlinePickerStyle { .init() } }
extension PickerStyle where Self == PalettePickerStyle { public static var palette: PalettePickerStyle { .init() } }
extension PickerStyle where Self == TabsPickerStyle { public static var tabs: TabsPickerStyle { .init() } }
struct PickerKey: EnvironmentKey { static var defaultValue: Int { 0 } }
struct RadioKey: EnvironmentKey { static var defaultValue: Bool { false } }
extension View {
    public func pickerStyle<S: PickerStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[PickerKey.self] = style._look })) }
    public func horizontalRadioGroupLayout() -> some View { modifier(LocalModifier(change: { $0[RadioKey.self] = true })) }
}
final class SegmentNode: Node {
    let id: String, kids: [Node], now: Int?, tint: RGBA, enabled: Bool, pick: (Int) -> Void
    init(_ id: String, _ k: [Node], _ n: Int?, _ t: RGBA, _ e: Bool, _ p: @escaping (Int) -> Void) { self.id = id; kids = k; now = n; tint = t; enabled = e; pick = p }
    override var parts: [Node] { kids }
    lazy var widths: [Double] = kids.map { max($0.natural.w + 20, 28) }
    var total: Double { widths.reduce(0, +) }
    override func measured(_ p: Prop) -> Sz { Sz(w: min(total, p.w ?? total), h: max(kids.map { $0.natural.h }.max() ?? 0, 16) + 6) }
    override func place(_ r: R, _ h: Host) {
        wm_fill(h.view, r.list, 6, [0, 0, 0, 0.07], 0)
        let k = total > 0 ? r.w / total : 1
        var x = r.x
        for (i, n) in kids.enumerated() {
            let w = widths[i] * k, box = R(x: x + 1, y: r.y + 1, w: w - 2, h: r.h - 2)
            if i == now { var c = tint; if !enabled { c.a *= 0.4 }; wm_fill(h.view, box.list, 5, c.list, 0) }
            let old = h.onAccent
            h.onAccent = i == now
            n.place(aligned(n.size(Prop(w: max(w - 8, 0), h: r.h)), box, .center), h)
            h.onAccent = old
            if enabled { let key = id + "/seg\(i)", f = pick; h.clicks[key] = { _ in f(i) }; h.hit(box, key, 1) }
            x += w
        }
    }
}
/// Pop-up button; in menus its options become entries.
final class ChoiceNode: Node {
    let id: String, title: String, options: [Node], now: Int?, enabled: Bool, pick: (Int) -> Void, small: Bool, flat: Bool, under: Bool
    init(_ id: String, _ t: String, _ o: [Node], _ n: Int?, _ e: Bool, small: Bool, flat: Bool = false, under: Bool = true, _ p: @escaping (Int) -> Void) { self.id = id; title = t; options = o; now = n; enabled = e; self.small = small; self.flat = flat; self.under = under; pick = p }
    lazy var width: Double = (options.map { $0.natural.w }.max() ?? 40) + 34
    override func measured(_ p: Prop) -> Sz { Sz(w: p.w.map { min(width, max($0, 40)) } ?? width, h: small ? 18 : 22) }
    override func place(_ r: R, _ h: Host) {
        if !flat { wm_fill(h.view, r.list, 5, [1, 1, 1, enabled ? 1 : 0.5], 0); wm_fill(h.view, r.list, 5, [0, 0, 0, 0.2], 0.8) }
        if let n = now, n < options.count { let o = options[n], s = o.size(Prop(w: r.w - 32, h: r.h)); o.place(R(x: r.x + 9, y: r.y + (r.h - s.h) / 2, w: min(s.w, r.w - 32), h: s.h), h) }
        wm_image(h.view, [r.x + r.w - 18, r.y + (r.h - 11) / 2, 11, 11], "chevron.up.chevron.down", 1, [0, 0, 0, enabled ? 0.7 : 0.3])
        guard enabled else { return }
        h.clicks[id] = { [self] h in
            var actions: [() -> Void] = []
            wm_menu_begin()
            entries(&actions)
            let n = Int(wm_menu_run(h.view, r.x, r.y + r.h + 2))
            if n > 0, n <= actions.count { actions[n - 1]() }
        }
        h.hit(r, id, 1)
    }
    func entries(_ a: inout [() -> Void]) {
        for (i, o) in options.enumerated() {
            if o is DividerNode { wm_menu_item("", 0, 16); continue }
            a.append { [pick] in pick(i) }
            wm_menu_item(SwiftUI.title(o).0, Int32(a.count), (i == now ? 1 : 0) | (enabled ? 0 : 2))
        }
    }
    func menu(_ a: inout [() -> Void]) {
        if under, !title.isEmpty { wm_menu_item(title, 0, 4); entries(&a); wm_menu_item("", 0, 8) } else { entries(&a) }
    }
}
public struct Picker<Label: View, SelectionValue: Hashable, Content: View>: View, Primitive {
    var selection: Binding<SelectionValue>, label: Label, content: Content
    public init(selection: Binding<SelectionValue>, label: Label, @ViewBuilder content: () -> Content) { self.selection = selection; self.label = label; self.content = content() }
    public init(selection: Binding<SelectionValue>, @ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label) { self.selection = selection; self.label = label(); self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        var i = c.child("P")
        i.env[PickerKey.self] = 0
        i.env.labelsHidden = false
        let raw = flat(build(content, i)), b = selection
        // ids of ForEach count as tags where they have the right type
        let opts = raw
        func tag(_ n: Node) -> SelectionValue? {
            for t in [n.trait(AnyTagKey.self), n.trait(ElementKey.self)] { if let v = t?.base { if let s = v as? SelectionValue { return s }; if let w = _wrap(v) { return w } } }
            return nil
        }
        func _wrap(_ v: Any) -> SelectionValue? { guard let t = SelectionValue.self as? AnyOptional.Type else { return nil }; return t.wrap(v) as? SelectionValue }
        let cur = b.wrappedValue, now = opts.firstIndex { tag($0) == cur }
        let pick: (Int) -> Void = { n in if n < opts.count, let t = tag(opts[n]) { b.wrappedValue = t } }
        let l = build(label, c.child("L")), look = c.env[PickerKey.self], on = c.env.isEnabled, title = l.map { SwiftUI.title($0).0 }.joined()
        if c.env[InMenuKey.self] { return [ChoiceNode(c.path, title, opts, now, on, small: false, under: look != 3, pick)] }
        let tint = c.env.accent.rgba
        switch look {
        case 1: return pair(l, [SegmentNode(c.path, opts, now, tint, on, pick)], c)
        case 2, 3:
            let rows = opts.enumerated().map { n, o -> Node in o is DividerNode ? o : ButtonNode(row([RadioNode(n == now, tint), o], 6), .plain, on, c.path + "/r\(n)") { pick(n) } }
            return pair(l, [StackNode(rows, !c.env[RadioKey.self], 0, c.env[RadioKey.self] ? 14 : 6)], c)
        default: return pair(l, [ChoiceNode(c.path, title, opts, now, on, small: c.env.controlSize == .small || c.env.controlSize == .mini, pick)], c)
        }
    }
}
protocol AnyOptional { static func wrap(_ v: Any) -> Any? }
extension Optional: AnyOptional { static func wrap(_ v: Any) -> Any? { (v as? Wrapped).map { Optional.some($0) as Any } } }
final class RadioNode: Node {
    let on: Bool, tint: RGBA
    init(_ o: Bool, _ t: RGBA) { on = o; tint = t }
    override func measured(_ p: Prop) -> Sz { Sz(w: 14, h: 14) }
    override func place(_ r: R, _ h: Host) {
        wm_fill(h.view, r.list, 7, on ? tint.list : [1, 1, 1, 1], 0)
        if on { wm_fill(h.view, [r.x + 4.5, r.y + 4.5, 5, 5], 2.5, [1, 1, 1, 1], 0) } else { wm_fill(h.view, r.list, 7, [0, 0, 0, 0.25], 0.8) }
    }
}
extension Picker where Label == Text {
    public init(_ titleKey: LocalizedStringKey, selection: Binding<SelectionValue>, @ViewBuilder content: () -> Content) { self.init(selection: selection, label: Text(titleKey), content: content) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, selection: Binding<SelectionValue>, @ViewBuilder content: () -> Content) { self.init(selection: selection, label: Text(title), content: content) }
}
extension Picker where Label == SwiftUI.Label<Text, Image> {
    public init(_ titleKey: LocalizedStringKey, systemImage: String, selection: Binding<SelectionValue>, @ViewBuilder content: () -> Content) { self.init(selection: selection, label: SwiftUI.Label(titleKey, systemImage: systemImage), content: content) }
}

// MARK: sliders

final class SliderNode: Node {
    let at: Double, tint: RGBA, ticks: Int, enabled: Bool
    var marks: [Double] = []
    init(_ a: Double, _ t: RGBA, _ n: Int, _ e: Bool) { at = min(max(a, 0), 1); tint = t; ticks = n; enabled = e }
    override func measured(_ p: Prop) -> Sz { Sz(w: max(p.w ?? 120, 30), h: 20) }
    override func place(_ r: R, _ h: Host) {
        let d = 16.0, y = r.y + r.h / 2, x = r.x + d / 2 + (r.w - d) * at
        wm_fill(h.view, [r.x, y - 2, r.w, 4], 2, [0, 0, 0, 0.12], 0)
        var c = tint
        if !enabled { c.a *= 0.4 }
        wm_fill(h.view, [r.x, y - 2, max(x - r.x, 0), 4], 2, c.list, 0)
        if ticks > 1, ticks <= 40 { for i in 0..<ticks { wm_fill(h.view, [r.x + d / 2 + (r.w - d) * Double(i) / Double(ticks - 1) - 0.5, y + 5, 1, 4], 0, [0, 0, 0, 0.2], 0) } }
        for m in marks { wm_fill(h.view, [r.x + d / 2 + (r.w - d) * m - 0.5, y + 5, 1, 4], 0, [0, 0, 0, 0.35], 0) }
        let k = [x - d / 2, y - d / 2, d, d]
        wm_fill(h.view, k, d / 2, [1, 1, 1, 1], 0)
        wm_fill(h.view, k, d / 2, [0, 0, 0, 0.2], 0.8)
    }
}
public struct Slider<Label: View, ValueLabel: View>: View, Primitive {
    var value: Binding<Double>, low: Double, high: Double, step: Double?, label: Label, least: ValueLabel?, most: ValueLabel?, editing: (Bool) -> Void
    var marks: [Double] = []
    init<V: BinaryFloatingPoint>(_ v: Binding<V>, _ r: ClosedRange<V>, _ s: Double?, _ l: Label, _ a: ValueLabel?, _ b: ValueLabel?, _ e: @escaping (Bool) -> Void) {
        value = Binding(get: { Double(v.wrappedValue) }, set: { v.wrappedValue = V($0) })
        low = Double(r.lowerBound); high = Double(r.upperBound); step = s; label = l; least = a; most = b; editing = e
    }
    public init<V: BinaryFloatingPoint>(value: Binding<V>, in bounds: ClosedRange<V> = 0...1, @ViewBuilder label: () -> Label, @ViewBuilder minimumValueLabel: () -> ValueLabel, @ViewBuilder maximumValueLabel: () -> ValueLabel, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint { self.init(value, bounds, nil, label(), minimumValueLabel(), maximumValueLabel(), onEditingChanged) }
    public init<V: BinaryFloatingPoint>(value: Binding<V>, in bounds: ClosedRange<V>, step: V.Stride = 1, @ViewBuilder label: () -> Label, @ViewBuilder minimumValueLabel: () -> ValueLabel, @ViewBuilder maximumValueLabel: () -> ValueLabel, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint { self.init(value, bounds, Double(step), label(), minimumValueLabel(), maximumValueLabel(), onEditingChanged) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let v = value, (a, b, s, e) = (low, high, step, editing), span = b - a
        let n = SliderNode(span > 0 ? (v.wrappedValue - a) / span : 0, c.env.tintPaint.flat, s.map { $0 > 0 ? Int((span / $0).rounded()) + 1 : 0 } ?? 0, c.env.isEnabled)
        if span > 0 { n.marks = marks.map { ($0 - a) / span }.filter { $0 >= 0 && $0 <= 1 } }
        func move(_ p: Point, _ r: R) {
            var x = a + span * min(max((p.at.0 - r.x - 8) / max(r.w - 16, 1), 0), 1)
            if let s = s, s > 0 { x = min(a + ((x - a) / s).rounded() * s, b) }
            if x != v.wrappedValue { v.wrappedValue = x }
        }
        let g: Node = c.env.isEnabled ? GestureNode(n, c.path, Sink(down: { p, r, _ in e(true); move(p, r) }, drag: { p, r, _ in move(p, r) }, up: { p, r, _ in move(p, r); e(false); return true }), above: true) : n
        let body = (least.map { build($0, c.child("min")) } ?? []) + [g] + (most.map { build($0, c.child("max")) } ?? [])
        return pair(build(label, c.child("l")), body, c)
    }
}
extension Slider where ValueLabel == EmptyView {
    public init<V: BinaryFloatingPoint>(value: Binding<V>, in bounds: ClosedRange<V> = 0...1, @ViewBuilder label: () -> Label, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint { self.init(value, bounds, nil, label(), nil, nil, onEditingChanged) }
    public init<V: BinaryFloatingPoint>(value: Binding<V>, in bounds: ClosedRange<V>, step: V.Stride = 1, @ViewBuilder label: () -> Label, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint { self.init(value, bounds, Double(step), label(), nil, nil, onEditingChanged) }
}
extension Slider where Label == EmptyView, ValueLabel == EmptyView {
    public init<V: BinaryFloatingPoint>(value: Binding<V>, in bounds: ClosedRange<V> = 0...1, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint { self.init(value, bounds, nil, EmptyView(), nil, nil, onEditingChanged) }
    public init<V: BinaryFloatingPoint>(value: Binding<V>, in bounds: ClosedRange<V>, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint { self.init(value, bounds, Double(step), EmptyView(), nil, nil, onEditingChanged) }
}
public struct Stepper<Label: View>: View, Primitive {
    var label: Label, up: (() -> Void)?, down: (() -> Void)?, editing: (Bool) -> Void
    var shown: (() -> String)?
    public init(onIncrement: (() -> Void)?, onDecrement: (() -> Void)?, onEditingChanged: @escaping (Bool) -> Void = { _ in }, @ViewBuilder label: () -> Label) { self.label = label(); up = onIncrement; down = onDecrement; editing = onEditingChanged }
    public init(@ViewBuilder label: () -> Label, onIncrement: (() -> Void)?, onDecrement: (() -> Void)?, onEditingChanged: @escaping (Bool) -> Void = { _ in }) { self.label = label(); up = onIncrement; down = onDecrement; editing = onEditingChanged }
    public init<V: Strideable>(value: Binding<V>, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }, @ViewBuilder label: () -> Label) { self.init(onIncrement: { value.wrappedValue = value.wrappedValue.advanced(by: step) }, onDecrement: { value.wrappedValue = value.wrappedValue.advanced(by: 0 - step) }, onEditingChanged: onEditingChanged, label: label) }
    public init<V: Strideable>(value: Binding<V>, in bounds: ClosedRange<V>, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }, @ViewBuilder label: () -> Label) {
        let now = value.wrappedValue
        self.init(onIncrement: now < bounds.upperBound ? { value.wrappedValue = min(value.wrappedValue.advanced(by: step), bounds.upperBound) } : nil, onDecrement: now > bounds.lowerBound ? { value.wrappedValue = max(value.wrappedValue.advanced(by: 0 - step), bounds.lowerBound) } : nil, onEditingChanged: onEditingChanged, label: label)
    }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let e = editing, on = c.env.isEnabled
        func half(_ s: String, _ f: (() -> Void)?, _ id: String) -> Node {
            let i = FrameNode(ImageNode(Image(systemName: s), 8, RGBA(a: on && f != nil ? 0.8 : 0.3)), 16, 11, .center)
            return ButtonNode(i, .plain, on && f != nil, c.path + id) { e(true); f?(); e(false) }
        }
        let r = RoundedRectangle(cornerRadius: 5)
        let both = DecorNode(StackNode([half("chevron.up", up, "/up"), half("chevron.down", down, "/down")], true, 0.5, 0), [shapeNode(r, .color(RGBA(r: 1, g: 1, b: 1))), shapeNode(r, .color(RGBA(a: 0.2)), line: StrokeStyle(lineWidth: 0.8))], .center, true)
        return pair(build(label, c.child("l")), (shown.map { build(Text(verbatim: $0()), c.child("v")) } ?? []) + [both], c)
    }
}
extension Stepper where Label == Text {
    public init(_ titleKey: LocalizedStringKey, onIncrement: (() -> Void)?, onDecrement: (() -> Void)?, onEditingChanged: @escaping (Bool) -> Void = { _ in }) { self.init(onIncrement: onIncrement, onDecrement: onDecrement, onEditingChanged: onEditingChanged) { Text(titleKey) } }
    public init<V: Strideable>(_ titleKey: LocalizedStringKey, value: Binding<V>, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }) { self.init(value: value, step: step, onEditingChanged: onEditingChanged) { Text(titleKey) } }
    public init<V: Strideable>(_ titleKey: LocalizedStringKey, value: Binding<V>, in bounds: ClosedRange<V>, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }) { self.init(value: value, in: bounds, step: step, onEditingChanged: onEditingChanged) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol, V: Strideable>(_ title: S, value: Binding<V>, in bounds: ClosedRange<V>, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }) { self.init(value: value, in: bounds, step: step, onEditingChanged: onEditingChanged) { Text(title) } }
}

// MARK: progress

public struct ProgressViewStyleConfiguration {
    public struct Label: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("label")) } }
    public struct CurrentValueLabel: View, Primitive { let s: Slot; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { s.f(c.child("value")) } }
    public let fractionCompleted: Double?
    public var label: Label?, currentValueLabel: CurrentValueLabel?
}
public protocol ProgressViewStyle { associatedtype Body: View; @ViewBuilder func makeBody(configuration: Configuration) -> Body; typealias Configuration = ProgressViewStyleConfiguration }
public struct DefaultProgressViewStyle: ProgressViewStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { Raw { progressNodes(configuration, $0, configuration.fractionCompleted == nil) } } }
public struct LinearProgressViewStyle: ProgressViewStyle { public init() {}; public init(tint: Color) {}; public func makeBody(configuration: Configuration) -> some View { Raw { progressNodes(configuration, $0, false) } } }
public struct CircularProgressViewStyle: ProgressViewStyle { public init() {}; public init(tint: Color) {}; public func makeBody(configuration: Configuration) -> some View { Raw { progressNodes(configuration, $0, true) } } }
extension ProgressViewStyle where Self == DefaultProgressViewStyle { public static var automatic: DefaultProgressViewStyle { .init() } }
extension ProgressViewStyle where Self == LinearProgressViewStyle { public static var linear: LinearProgressViewStyle { .init() } }
extension ProgressViewStyle where Self == CircularProgressViewStyle { public static var circular: CircularProgressViewStyle { .init() } }
struct ProgressKey: EnvironmentKey { static var defaultValue: (any ProgressViewStyle)? { nil } }
extension View { public func progressViewStyle<S: ProgressViewStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[ProgressKey.self] = style })) } }
func progressNodes(_ p: ProgressViewStyleConfiguration, _ c: Ctx, _ round: Bool) -> [Node] {
    let l = p.label.map { build($0, c) } ?? [], v = p.currentValueLabel.map { build($0, c) } ?? [], t = c.host.holder(c.path + "/spin") { Tick() }
    let n = ProgressNode(p.fractionCompleted, round, c.env.tintPaint.flat, c.env.controlSize, t)
    return l.isEmpty && v.isEmpty ? [n] : [StackNode(round ? [n] + l + v : l + [n] + v, true, round ? 0.5 : 0, 5)]
}
final class ProgressNode: Node {
    let part: Double?, round: Bool, tint: RGBA, d: Double, tick: Tick
    init(_ p: Double?, _ r: Bool, _ t: RGBA, _ s: ControlSize, _ k: Tick) { part = p; round = r; tint = t; d = s == .mini ? 10 : s == .small ? 16 : 32; tick = k }
    override func measured(_ p: Prop) -> Sz { round ? Sz(w: d, h: d) : Sz(w: max(p.w ?? 120, 20), h: 8) }
    override func place(_ r: R, _ h: Host) {
        let now = Date().timeIntervalSinceReferenceDate
        if !round {
            wm_fill(h.view, [r.x, r.y + 1, r.w, 6], 3, [0, 0, 0, 0.1], 0)
            if let p = part { wm_fill(h.view, [r.x, r.y + 1, r.w * min(max(p, 0), 1), 6], 3, tint.list, 0) }
            else { let w = r.w * 0.3, q = (now / 1.6).truncatingRemainder(dividingBy: 1), k = q < 0.5 ? q * 2 : 2 - q * 2; wm_fill(h.view, [r.x + (r.w - w) * k, r.y + 1, w, 6], 3, tint.list, 0) }
        } else if let p = part {
            h.draw(Circle().path(in: CGRect(R(x: r.x + 2, y: r.y + 2, w: r.w - 4, h: r.h - 4))).nums, .color(RGBA(a: 0.12)), r, false, StrokeStyle(lineWidth: 3))
            let q = Path { $0.addArc(center: CGPoint(r.x + r.w / 2, r.y + r.h / 2), radius: CGFloat(r.w / 2 - 2), startAngle: .degrees(-90), endAngle: .degrees(-90 + 360 * min(max(p, 0), 1)), clockwise: false) }
            h.draw(q.nums, .color(tint), r, false, StrokeStyle(lineWidth: 3))
        } else {
            let step = Int(now * 10) % 8, c = (r.x + r.w / 2, r.y + r.h / 2)
            for i in 0..<8 {
                let a = Double(i) * .pi / 4, (x, y) = (wm_sin(a), -wm_cos(a)), p = [0, c.0 + x * d * 0.24, c.1 + y * d * 0.24, 1, c.0 + x * d * 0.44, c.1 + y * d * 0.44]
                h.draw(p, .color(RGBA(a: 0.12 + 0.55 * Double((i - step - 1 + 16) % 8) / 7)), r, false, StrokeStyle(lineWidth: CGFloat(d * 0.1), lineCap: .round))
            }
        }
        if part == nil, !tick.due { tick.due = true; onMain(after: round ? 0.1 : 0.04) { [weak tick, weak h] in if let t = tick { t.due = false; h?.invalidate() } } }
    }
}
public struct ProgressView<Label: View, CurrentValueLabel: View>: View, Primitive {
    var part: Double?, label: Label?, value: CurrentValueLabel?
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let p = ProgressViewStyleConfiguration(fractionCompleted: part, label: label.map { .init(s: Slot($0)) }, currentValueLabel: value.map { .init(s: Slot($0)) })
        func go<S: ProgressViewStyle>(_ s: S) -> [Node] { var i = c; i.env[ProgressKey.self] = nil; return build(s.makeBody(configuration: p), i) }
        if let s = c.env[ProgressKey.self] { return go(s) }
        return go(DefaultProgressViewStyle())
    }
}
extension ProgressView where CurrentValueLabel == EmptyView {
    public init() where Label == EmptyView {}
    public init(@ViewBuilder label: () -> Label) { self.label = label() }
    public init(_ titleKey: LocalizedStringKey) where Label == Text { label = Text(titleKey) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S) where Label == Text { label = Text(title) }
    public init<V: BinaryFloatingPoint>(value: V?, total: V = 1.0, @ViewBuilder label: () -> Label) { part = value.map { Double($0 / total) }; self.label = label() }
    public init<V: BinaryFloatingPoint>(_ titleKey: LocalizedStringKey, value: V?, total: V = 1.0) where Label == Text { part = value.map { Double($0 / total) }; label = Text(titleKey) }
    @_disfavoredOverload public init<S: StringProtocol, V: BinaryFloatingPoint>(_ title: S, value: V?, total: V = 1.0) where Label == Text { part = value.map { Double($0 / total) }; label = Text(title) }
}
extension ProgressView {
    public init<V: BinaryFloatingPoint>(value: V?, total: V = 1.0) where Label == EmptyView, CurrentValueLabel == EmptyView { part = value.map { Double($0 / total) } }
    public init<V: BinaryFloatingPoint>(value: V?, total: V = 1.0, @ViewBuilder label: () -> Label, @ViewBuilder currentValueLabel: () -> CurrentValueLabel) { part = value.map { Double($0 / total) }; self.label = label(); self.value = currentValueLabel() }
    public init(_ progress: Progress) where Label == EmptyView, CurrentValueLabel == EmptyView { part = progress.fractionCompleted }
}

// MARK: fields

public protocol TextFieldStyle {}
public struct PlainTextFieldStyle: TextFieldStyle { public init() {} }
public struct DefaultTextFieldStyle: TextFieldStyle { public init() {} }
public struct RoundedBorderTextFieldStyle: TextFieldStyle { public init() {} }
public struct SquareBorderTextFieldStyle: TextFieldStyle { public init() {} }
extension TextFieldStyle where Self == PlainTextFieldStyle { public static var plain: PlainTextFieldStyle { .init() } }
extension TextFieldStyle where Self == DefaultTextFieldStyle { public static var automatic: DefaultTextFieldStyle { .init() } }
extension TextFieldStyle where Self == RoundedBorderTextFieldStyle { public static var roundedBorder: RoundedBorderTextFieldStyle { .init() } }
extension TextFieldStyle where Self == SquareBorderTextFieldStyle { public static var squareBorder: SquareBorderTextFieldStyle { .init() } }
extension View {
    public func textFieldStyle<S: TextFieldStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[FieldKey.self] = style is PlainTextFieldStyle })) }
    public func disableAutocorrection(_ disable: Bool?) -> some View { modifier(LocalModifier()) }
    public func autocorrectionDisabled(_ disable: Bool = true) -> some View { modifier(LocalModifier()) }
}
/// Keeps what is typed until it can be read (numbers, dates).
final class Draft { var text: String?; var parsed: ((String) -> Void)? }
func fieldNodes(_ c: Ctx, _ label: [Node], _ text: Binding<String>, _ prompt: String?, _ kind: FieldNode.Kind = .line, _ ed: @escaping (Bool) -> Void = { _ in }, _ ok: @escaping () -> Void = {}) -> [Node] {
    let title = label.map { SwiftUI.title($0).0 }.joined(), e = c.env, submit = e[EK.submit.self]
    let a = e.multilineTextAlignment == .center ? 0.5 : e.multilineTextAlignment == .trailing ? 1 : 0.0
    let f = FieldNode(c.path, text.wrappedValue, prompt ?? (e[FormKey.self] ? "" : title), e.textFont.provider, e[FieldKey.self], e.isEnabled, kind, a, e[LinkKey.self], { text.wrappedValue = $0 }, ed) { ok(); for s in submit { s() } }
    // in forms the title stands in front of the field
    return e[FormKey.self] && !title.isEmpty ? pair(label, [f], c) : [f]
}
public struct TextField<Label: View>: View, Primitive {
    var text: (Ctx) -> Binding<String>
    var label: Label
    var prompt: Text?
    var editing: (Bool) -> Void = { _ in }
    var commit: () -> Void = {}
    var lines = false
    init(_ t: @escaping (Ctx) -> Binding<String>, _ l: Label, _ p: Text?, _ e: @escaping (Bool) -> Void = { _ in }, _ c: @escaping () -> Void = {}) { text = t; label = l; prompt = p; editing = e; commit = c }
    public init(text: Binding<String>, prompt: Text? = nil, @ViewBuilder label: () -> Label) { self.init({ _ in text }, label(), prompt) }
    public init(text: Binding<String>, prompt: Text? = nil, axis: Axis, @ViewBuilder label: () -> Label) { self.init({ _ in text }, label(), prompt) }
    public init<F: ParseableFormatStyle>(value: Binding<F.FormatInput>, format: F, prompt: Text? = nil, @ViewBuilder label: () -> Label) where F.FormatOutput == String { self.init(TextField.drafted({ format.format(value.wrappedValue) }) { if let v = try? format.parseStrategy.parse($0) { value.wrappedValue = v } }, label(), prompt) }
    public init<F: ParseableFormatStyle>(value: Binding<F.FormatInput?>, format: F, prompt: Text? = nil, @ViewBuilder label: () -> Label) where F.FormatOutput == String { self.init(TextField.drafted({ value.wrappedValue.map { format.format($0) } ?? "" }) { if $0.isEmpty { value.wrappedValue = nil } else if let v = try? format.parseStrategy.parse($0) { value.wrappedValue = v } }, label(), prompt) }
    public init<V>(value: Binding<V>, formatter: Formatter, prompt: Text? = nil, @ViewBuilder label: () -> Label) { self.init(TextField.formatted(value, formatter), label(), prompt) }
    static func formatted<V>(_ value: Binding<V>, _ f: Formatter) -> (Ctx) -> Binding<String> {
        drafted({ f.shown(value.wrappedValue) ?? "" }) { if let o = f.read($0) { if let v = o as? V { value.wrappedValue = v } } }
    }
    /// What is typed stays as it is while the field is being edited.
    static func drafted(_ show: @escaping () -> String, _ read: @escaping (String) -> Void) -> (Ctx) -> Binding<String> {
        { c in
            let d = c.host.holder(c.path + "/draft") { Draft() }
            if c.host.values[c.path + "/focus"] as? Bool != true { d.text = nil }
            return Binding(get: { d.text ?? show() }, set: { d.text = $0; read($0) })
        }
    }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { fieldNodes(c, build(label, c.child("l")), text(c), prompt?.string, .line, editing, commit) }
}
extension TextField where Label == Text {
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>, onEditingChanged: @escaping (Bool) -> Void = { _ in }, onCommit: @escaping () -> Void = {}) { self.init({ _ in text }, Text(titleKey), nil, onEditingChanged, onCommit) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, text: Binding<String>, onEditingChanged: @escaping (Bool) -> Void = { _ in }, onCommit: @escaping () -> Void = {}) { self.init({ _ in text }, Text(title), nil, onEditingChanged, onCommit) }
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>) { self.init({ _ in text }, Text(titleKey), nil) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, text: Binding<String>) { self.init({ _ in text }, Text(title), nil) }
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>, prompt: Text?) { self.init({ _ in text }, Text(titleKey), prompt) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, text: Binding<String>, prompt: Text?) { self.init({ _ in text }, Text(title), prompt) }
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>, axis: Axis) { self.init({ _ in text }, Text(titleKey), nil) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, text: Binding<String>, axis: Axis) { self.init({ _ in text }, Text(title), nil) }
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>, onEditingChanged: @escaping (Bool) -> Void) { self.init({ _ in text }, Text(titleKey), nil, onEditingChanged) }
    public init<V>(_ titleKey: LocalizedStringKey, value: Binding<V>, formatter: Formatter, onEditingChanged: @escaping (Bool) -> Void = { _ in }, onCommit: @escaping () -> Void = {}) { self.init(TextField.formatted(value, formatter), Text(titleKey), nil, onEditingChanged, onCommit) }
    @_disfavoredOverload public init<S: StringProtocol, V>(_ title: S, value: Binding<V>, formatter: Formatter, onEditingChanged: @escaping (Bool) -> Void = { _ in }, onCommit: @escaping () -> Void = {}) { self.init(TextField.formatted(value, formatter), Text(title), nil, onEditingChanged, onCommit) }
    public init<V>(_ titleKey: LocalizedStringKey, value: Binding<V>, formatter: Formatter) { self.init(TextField.formatted(value, formatter), Text(titleKey), nil) }
    public init<F: ParseableFormatStyle>(_ titleKey: LocalizedStringKey, value: Binding<F.FormatInput>, format: F, prompt: Text? = nil) where F.FormatOutput == String { self.init(value: value, format: format, prompt: prompt) { Text(titleKey) } }
    public init<F: ParseableFormatStyle>(_ titleKey: LocalizedStringKey, value: Binding<F.FormatInput?>, format: F, prompt: Text? = nil) where F.FormatOutput == String { self.init(value: value, format: format, prompt: prompt) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol, F: ParseableFormatStyle>(_ title: S, value: Binding<F.FormatInput>, format: F, prompt: Text? = nil) where F.FormatOutput == String { self.init(value: value, format: format, prompt: prompt) { Text(title) } }
}
public struct SecureField<Label: View>: View, Primitive {
    var text: Binding<String>, label: Label, prompt: Text?, commit: () -> Void = {}
    public init(text: Binding<String>, prompt: Text? = nil, @ViewBuilder label: () -> Label) { self.text = text; self.prompt = prompt; self.label = label() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { fieldNodes(c, build(label, c.child("l")), text, prompt?.string, .secret, { _ in }, commit) }
}
extension SecureField where Label == Text {
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>) { self.text = text; label = Text(titleKey) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, text: Binding<String>) { self.text = text; label = Text(title) }
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>, prompt: Text?) { self.text = text; label = Text(titleKey); self.prompt = prompt }
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>, onCommit: @escaping () -> Void) { self.text = text; label = Text(titleKey); commit = onCommit }
}
public struct TextSelection: Equatable, Hashable {
    public enum Indices: Equatable, Hashable { case selection(Range<String.Index>), multiSelection([Range<String.Index>]) }
    public var indices: Indices, affinity = 0
    public init(range: Range<String.Index>) { indices = .selection(range) }
    public init(insertionPoint: String.Index) { indices = .selection(insertionPoint..<insertionPoint) }
    public var isInsertion: Bool { if case .selection(let r) = indices { return r.isEmpty }; return false }
}
public protocol TextEditorStyle { associatedtype Body: View; @ViewBuilder func makeBody(configuration: Configuration) -> Body; typealias Configuration = TextEditorStyleConfiguration }
public struct TextEditorStyleConfiguration {}
public struct AutomaticTextEditorStyle: TextEditorStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { EmptyView() } }
public struct PlainTextEditorStyle: TextEditorStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { EmptyView() } }
extension TextEditorStyle where Self == AutomaticTextEditorStyle { public static var automatic: AutomaticTextEditorStyle { .init() } }
extension TextEditorStyle where Self == PlainTextEditorStyle { public static var plain: PlainTextEditorStyle { .init() } }
struct EditorKey: EnvironmentKey { static var defaultValue: Bool { false } }
extension View { public func textEditorStyle<S: TextEditorStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[EditorKey.self] = style is PlainTextEditorStyle })) } }
public struct TextEditor: View, Primitive {
    var text: Binding<String>
    public init(text: Binding<String>) { self.text = text }
    public init(text: Binding<String>, selection: Binding<TextSelection?>) { self.text = text }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let t = text, e = c.env
        return [FieldNode(c.path, t.wrappedValue, "", e.textFont.provider, e[EditorKey.self] || !e[EK.scrollFill.self], e.isEnabled, .lines, 0, e[LinkKey.self], { t.wrappedValue = $0 }, { _ in }, {})]
    }
}

// MARK: menus

public protocol MenuStyle {}
public struct DefaultMenuStyle: MenuStyle { public init() {} }
public struct BorderlessButtonMenuStyle: MenuStyle { public init() {}; public init(showsMenuIndicator: Bool) { shows = showsMenuIndicator }; var shows = true }
public struct BorderedButtonMenuStyle: MenuStyle { public init() {} }
public struct ButtonMenuStyle: MenuStyle { public init() {} }
extension MenuStyle where Self == DefaultMenuStyle { public static var automatic: DefaultMenuStyle { .init() } }
extension MenuStyle where Self == BorderlessButtonMenuStyle { public static var borderlessButton: BorderlessButtonMenuStyle { .init() } }
extension MenuStyle where Self == BorderedButtonMenuStyle { public static var borderedButton: BorderedButtonMenuStyle { .init() } }
extension MenuStyle where Self == ButtonMenuStyle { public static var button: ButtonMenuStyle { .init() } }
public protocol MenuButtonStyle {}
public struct BorderlessButtonMenuButtonStyle: MenuButtonStyle { public init() {} }
public struct DefaultMenuButtonStyle: MenuButtonStyle { public init() {} }
public struct MenuOrder: Equatable, Hashable, Sendable { var n = 0; public static let automatic = Self(), priority = Self(n: 1), fixed = Self(n: 2) }
public struct MenuActionDismissBehavior: Equatable, Sendable { var n = 0; public static let automatic = Self(), enabled = Self(n: 1), disabled = Self(n: 2) }
extension View {
    public func menuStyle<S: MenuStyle>(_ style: S) -> some View {
        modifier(LocalModifier(change: {
            if style is ButtonMenuStyle { $0[MenuKey.self] = $0[ButtonKey.self] } else { $0[MenuKey.self] = style is BorderlessButtonMenuStyle ? .borderless : .bordered }
            if let b = style as? BorderlessButtonMenuStyle, !b.shows { $0.menuIndicatorVisibility = .hidden }
        }))
    }
    public func menuButtonStyle<S: MenuButtonStyle>(_ style: S) -> some View { modifier(LocalModifier(change: { $0[MenuKey.self] = style is BorderlessButtonMenuButtonStyle ? .borderless : .bordered })) }
    public func menuOrder(_ order: MenuOrder) -> some View { modifier(LocalModifier()) }
    public func menuActionDismissBehavior(_ behavior: MenuActionDismissBehavior) -> some View { modifier(LocalModifier()) }
    public func contextMenu<MenuItems: View>(@ViewBuilder menuItems: () -> MenuItems) -> some View {
        let m = menuItems()
        return modifier(LocalModifier(wrapper: { n, c in
            let i = menuContext(c.child("context"))
            return n.enumerated().map { k, n in PlacedNode(n, after: { r, h in h.contexts[c.path + "/ctx\(k)"] = { build(m, i) }; h.hit(r, c.path + "/ctx\(k)", 8) }) }
        }))
    }
    public func contextMenu<I: Hashable, M: View>(forSelectionType itemType: I.Type = I.self, @ViewBuilder menu: @escaping (Set<I>) -> M, primaryAction: ((Set<I>) -> Void)? = nil) -> some View { contextMenu { menu([]) } }
}
func menuContext(_ c: Ctx) -> Ctx {
    var i = c
    i.env[InMenuKey.self] = true
    i.env[ButtonStyleKey.self] = nil
    i.env[FormKey.self] = false
    i.env.labelsHidden = false
    return i
}
func menuNodes(_ label: [Node], _ c: Ctx, _ items: @escaping (Ctx) -> [Node], _ primary: (() -> Void)? = nil) -> [Node] {
    let look = c.env[MenuKey.self], at = menuContext(c.child("items"))
    let m = MenuNode(row(label, 4), look == .bordered || look == .prominent, c.env.isEnabled, c.path, arrow: c.env.menuIndicatorVisibility != .hidden) { items(at) }
    return [m]
}
public struct Menu<Label: View, Content: View>: View, Primitive {
    var content: Content
    var label: Label
    public init(@ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label) { self.content = content(); self.label = label() }
    public init(@ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label, primaryAction: @escaping () -> Void) { self.content = content(); self.label = label() }
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: () -> Content) where Label == Text { self.content = content(); label = Text(titleKey) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: () -> Content) where Label == Text { self.content = content(); label = Text(title) }
    public init(_ titleKey: LocalizedStringKey, systemImage: String, @ViewBuilder content: () -> Content) where Label == SwiftUI.Label<Text, Image> { self.content = content(); label = SwiftUI.Label(titleKey, systemImage: systemImage) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { let inner = content; return menuNodes(build(label, c.child("L")), c, { build(inner, $0) }) }
}
public struct MenuButton<Label: View, Content: View>: View, Primitive {
    var label: Label
    var content: Content
    public init(label: Label, @ViewBuilder content: () -> Content) { self.label = label; self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { let inner = content; return menuNodes(build(label, c.child("L")), c, { build(inner, $0) }) }
}
public struct ControlGroup<Content: View>: View, Primitive {
    var content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { [StackNode(flat(build(content, c.child("CG"))), false, 0.5, 2)] }
}

// MARK: colour and date

public struct ColorPicker<Label: View>: View, Primitive {
    var label: Label, selection: Binding<Color>
    public init(selection: Binding<Color>, supportsOpacity: Bool = true, @ViewBuilder label: () -> Label) { self.selection = selection; self.label = label() }
    public init(selection: Binding<CGColor>, supportsOpacity: Bool = true, @ViewBuilder label: () -> Label) { self.selection = Binding(get: { Color(cgColor: selection.wrappedValue) }, set: { if let c = $0.cgColor { selection.wrappedValue = c } }); self.label = label() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let s = selection, r = RoundedRectangle(cornerRadius: 4)
        let w = DecorNode(FrameNode(PadNode(FillNode(.color(s.wrappedValue.rgba)), 3, 3, 3, 3), 44, 22, .center), [shapeNode(r, .color(RGBA(r: 1, g: 1, b: 1))), shapeNode(r, .color(RGBA(a: 0.2)), line: StrokeStyle(lineWidth: 0.8))], .center, true)
        return pair(build(label, c.child("l")), [ButtonNode(w, .plain, c.env.isEnabled, c.path) {
            var v = s.wrappedValue.rgba.list
            if wm_pick_color(&v) != 0 { s.wrappedValue = Color(RGBA(r: v[0], g: v[1], b: v[2], a: v[3])) }
        }], c)
    }
}
@_silgen_name("wm_pick_color") func wm_pick_color(_ c: UnsafeMutablePointer<Double>) -> Int32
extension ColorPicker where Label == Text {
    public init(_ titleKey: LocalizedStringKey, selection: Binding<Color>, supportsOpacity: Bool = true) { self.init(selection: selection) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, selection: Binding<Color>, supportsOpacity: Bool = true) { self.init(selection: selection) { Text(title) } }
}
public struct DatePickerComponents: OptionSet, Sendable { public let rawValue: UInt; public init(rawValue: UInt) { self.rawValue = rawValue }; public static let hourAndMinute = Self(rawValue: 1), date = Self(rawValue: 2) }
public struct DatePicker<Label: View>: View, Primitive {
    public typealias Components = DatePickerComponents
    var label: Label, selection: Binding<Date>, parts: Components
    public init(selection: Binding<Date>, displayedComponents: Components = [.hourAndMinute, .date], @ViewBuilder label: () -> Label) { self.selection = selection; parts = displayedComponents; self.label = label() }
    public init(selection: Binding<Date>, in range: ClosedRange<Date>, displayedComponents: Components = [.hourAndMinute, .date], @ViewBuilder label: () -> Label) { self.init(selection: selection, displayedComponents: displayedComponents, label: label) }
    public init(selection: Binding<Date>, in range: PartialRangeFrom<Date>, displayedComponents: Components = [.hourAndMinute, .date], @ViewBuilder label: () -> Label) { self.init(selection: selection, displayedComponents: displayedComponents, label: label) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        // day and time, each with its own small arrows
        let s = selection, step: (Double) -> Void = { s.wrappedValue = s.wrappedValue.addingTimeInterval($0) }
        func one(_ t: String, _ d: Double) -> some View { HStack(spacing: 3) { Text(verbatim: t); Stepper(onIncrement: { step(d) }, onDecrement: { step(-d) }) { EmptyView() }.labelsHidden() } }
        let v = HStack(spacing: 10) {
            if parts.contains(.date) { one(s.wrappedValue.formatted(date: .numeric, time: .omitted), 86400) }
            if parts.contains(.hourAndMinute) { one(s.wrappedValue.formatted(date: .omitted, time: .shortened), 60) }
        }
        return pair(build(label, c.child("l")), build(v, c.child("d")), c)
    }
}
extension DatePicker where Label == Text {
    public init(_ titleKey: LocalizedStringKey, selection: Binding<Date>, displayedComponents: Components = [.hourAndMinute, .date]) { self.init(selection: selection, displayedComponents: displayedComponents) { Text(titleKey) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, selection: Binding<Date>, displayedComponents: Components = [.hourAndMinute, .date]) { self.init(selection: selection, displayedComponents: displayedComponents) { Text(title) } }
}
public protocol DatePickerStyle {}
public struct DefaultDatePickerStyle: DatePickerStyle { public init() {} }
public struct CompactDatePickerStyle: DatePickerStyle { public init() {} }
public struct FieldDatePickerStyle: DatePickerStyle { public init() {} }
public struct GraphicalDatePickerStyle: DatePickerStyle { public init() {} }
extension View { public func datePickerStyle<S: DatePickerStyle>(_ style: S) -> some View { modifier(LocalModifier()) } }

// MARK: nothing to show

public struct ContentUnavailableView<Label: View, Description: View, Actions: View>: View, Primitive {
    var label: Label, description: Description, actions: Actions
    public init(@ViewBuilder label: () -> Label, @ViewBuilder description: () -> Description = { EmptyView() }, @ViewBuilder actions: () -> Actions = { EmptyView() }) { self.label = label(); self.description = description(); self.actions = actions() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let l = build(label, c.child("l"))
        var icon: Node?, text: [Node] = []
        func walk(_ n: Node) { if let i = n as? ImageNode, icon == nil { icon = ImageNode(i.image, 40, RGBA(a: 0.4)) } else if let t = n as? TextNode { var r = t.runs; for k in r.indices { r[k].font = Font.title2.bold().provider }; text.append(TextNode(r, TextLook(align: 0.5))) } else { for p in n.parts { walk(p) } } }
        for n in l { walk(n) }
        var d = c.child("d")
        d.env.foreground = .color(RGBA(a: 0.5))
        d.env.multilineTextAlignment = .center
        let all = StackNode((icon.map { [$0] } ?? []) + text + build(description, d) + build(actions, c.child("a")), true, 0.5, 8)
        return [WideNode(PadNode(all, 16, 16, 16, 16), true, true)]
    }
}
extension ContentUnavailableView where Label == SwiftUI.Label<Text, Image>, Description == Text?, Actions == EmptyView {
    public init(_ title: LocalizedStringKey, image name: String, description: Text? = nil) { label = SwiftUI.Label(title, image: name); self.description = description; actions = EmptyView() }
    public init(_ title: LocalizedStringKey, systemImage name: String, description: Text? = nil) { label = SwiftUI.Label(title, systemImage: name); self.description = description; actions = EmptyView() }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage name: String, description: Text? = nil) { label = SwiftUI.Label(title, systemImage: name); self.description = description; actions = EmptyView() }
}
public struct SearchUnavailableContent {
    public struct Label: View, Primitive { let text: String; public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { build(SwiftUI.Label { Text(verbatim: text.isEmpty ? "Keine Ergebnisse" : "Keine Ergebnisse für „\(text)“") } icon: { Image(systemName: "magnifyingglass") }, c) } }
    public struct Description: View, Primitive { public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { build(Text(verbatim: "Prüfe die Schreibweise oder versuche eine andere Suche."), c) } }
    public struct Actions: View, Primitive { public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { [] } }
}
extension ContentUnavailableView where Label == SearchUnavailableContent.Label, Description == SearchUnavailableContent.Description, Actions == SearchUnavailableContent.Actions {
    public static var search: ContentUnavailableView<Label, Description, Actions> { search(text: "") }
    public static func search(text: String) -> ContentUnavailableView<Label, Description, Actions> { .init(label: { SearchUnavailableContent.Label(text: text) }, description: { SearchUnavailableContent.Description() }, actions: { SearchUnavailableContent.Actions() }) }
}
