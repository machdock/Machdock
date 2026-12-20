// Apps made only of SwiftUI: scenes, windows, the menu bar, commands, toolbars.
import Foundation
import _Concurrency
import Observation
import FoundationNew

// MARK: scenes

public struct _SceneInputs { var dummy = 0 }
public struct _SceneOutputs { var dummy = 0 }
public protocol Scene {
    associatedtype Body: Scene
    @SceneBuilder @MainActor var body: Body { get }
    static func _makeScene(scene: _GraphValue<Self>, inputs: _SceneInputs) -> _SceneOutputs
}
extension Scene { public static func _makeScene(scene: _GraphValue<Self>, inputs: _SceneInputs) -> _SceneOutputs { _SceneOutputs() } }
extension Scene where Body == Never { public var body: Never { fatalError() } }
extension Never: Scene {}
@resultBuilder public struct SceneBuilder {
    @_alwaysEmitIntoClient public static func buildExpression<Content: Scene>(_ content: Content) -> Content { content }
    public static func buildBlock<Content: Scene>(_ content: Content) -> Content { content }
    @_alwaysEmitIntoClient public static func buildBlock<C0: Scene, C1: Scene>(_ c0: C0, _ c1: C1) -> some Scene { _TupleScene((c0, c1)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: Scene, C1: Scene, C2: Scene>(_ c0: C0, _ c1: C1, _ c2: C2) -> some Scene { _TupleScene((c0, c1, c2)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: Scene, C1: Scene, C2: Scene, C3: Scene>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3) -> some Scene { _TupleScene((c0, c1, c2, c3)) }
    @_alwaysEmitIntoClient public static func buildOptional(_ scene: (any Scene & _LimitedAvailabilitySceneMarker)?) -> some Scene { if let s = scene as? LimitedAvailabilityScene { return s }; return LimitedAvailabilityScene(_EmptyScene()) }
    @_alwaysEmitIntoClient public static func buildLimitedAvailability(_ scene: some Scene) -> any Scene & _LimitedAvailabilitySceneMarker { LimitedAvailabilityScene(scene) }
}
public protocol _LimitedAvailabilitySceneMarker {}
/// The erased types below are one pointer wide in the apps' compiled code.
final class Made<T> { let f: (Ctx) -> [T]; init(_ f: @escaping (Ctx) -> [T]) { self.f = f } }
@frozen public struct LimitedAvailabilityScene: Scene, _LimitedAvailabilitySceneMarker, ScenePrimitive {
    let all: AnyObject
    public init<T: Scene>(_ scene: T) { all = Made { items(scene, $0) } }
    public typealias Body = Never
    func sceneItems(_ c: Ctx) -> [SceneItem] { unsafeDowncast(all, to: Made<SceneItem>.self).f(c) }
}
@frozen public struct _EmptyScene: Scene, ScenePrimitive { public init() {}; public typealias Body = Never; func sceneItems(_ c: Ctx) -> [SceneItem] { [] } }
@frozen public struct _TupleScene<T>: Scene, ScenePrimitive {
    public var value: T
    public init(_ value: T) { self.value = value }
    public typealias Body = Never
    func sceneItems(_ c: Ctx) -> [SceneItem] {
        var out: [SceneItem] = [], i = 0
        for ch in Mirror(reflecting: value).children { if let s = ch.value as? any Scene { func go<S: Scene>(_ s: S) { out += items(s, c.child("s\(i)")) }; go(s) }; i += 1 }
        return out
    }
}
/// One window, settings window or menu bar item an app describes.
struct SceneItem {
    enum Kind { case group, single, settings, bar }
    var kind: Kind, path: String, env: EnvironmentValues, id: String?, title: String?
    var content: (Ctx, AnyHashable?) -> [Node]
    var type: ObjectIdentifier?, label: ((Ctx) -> [Node])?, inserted: Binding<Bool>?
    var size: Sz?, fixed = false, bare = false, panel = false, quiet = false, commands: [(Ctx) -> [CommandItem]] = []
}
protocol ScenePrimitive { func sceneItems(_ c: Ctx) -> [SceneItem] }
func items<S: Scene>(_ s: S, _ c: Ctx) -> [SceneItem] {
    if let p = s as? ScenePrimitive { return p.sceneItems(c) }
    if S.Body.self == Never.self { log("SwiftUI: Szene \(S.self) wird übergangen"); return [] }
    var s = s
    installProperties(&s, c)
    return items(onMainActor { s.body }, c.child("b"))
}
public struct PresentedWindowContent<Data: Decodable & Encodable & Hashable, Content: View>: View, Primitive {
    var make: (Binding<Data?>) -> Content, first: Data?
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let f = first, s = c.host.state(c.path + "/data") { Stored(f, c.host) }
        return build(make(Binding(location: s, value: s.get())), c.child("w"))
    }
    func shown(_ v: AnyHashable?) -> PresentedWindowContent { var s = self; s.first = v?.base as? Data ?? first; return s }
}
protocol Presents { func showing(_ v: AnyHashable?, _ c: Ctx) -> [Node] }
extension PresentedWindowContent: Presents { func showing(_ v: AnyHashable?, _ c: Ctx) -> [Node] { shown(v).nodes(c) } }
public struct WindowGroup<Content: View>: Scene, ScenePrimitive {
    var id: String?, title: Text?, content: () -> Content, type: ObjectIdentifier?
    public init(id: String?, title: Text?, lazyContent: @escaping () -> Content) { self.id = id; self.title = title; content = lazyContent }
    public init(@ViewBuilder content: () -> Content) { let v = content(); self.content = { v } }
    public init(id: String, @ViewBuilder content: @escaping () -> Content) { self.id = id; self.content = content }
    public init(_ titleKey: LocalizedStringKey, id: String, @ViewBuilder content: @escaping () -> Content) { self.id = id; title = Text(titleKey); self.content = content }
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: @escaping () -> Content) { title = Text(titleKey); self.content = content }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, id: String, @ViewBuilder content: @escaping () -> Content) { self.id = id; self.title = Text(title); self.content = content }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: @escaping () -> Content) { self.title = Text(title); self.content = content }
    public init<D: Decodable & Encodable & Hashable, C: View>(for type: D.Type, @ViewBuilder content: @escaping (Binding<D?>) -> C) where Content == PresentedWindowContent<D, C> { self.type = ObjectIdentifier(D.self); self.content = { PresentedWindowContent(make: content, first: nil) } }
    public init<D: Decodable & Encodable & Hashable, C: View>(_ titleKey: LocalizedStringKey, for type: D.Type, @ViewBuilder content: @escaping (Binding<D?>) -> C) where Content == PresentedWindowContent<D, C> { self.init(for: type, content: content); title = Text(titleKey) }
    public init<D: Decodable & Encodable & Hashable, C: View>(id: String, for type: D.Type, @ViewBuilder content: @escaping (Binding<D?>) -> C) where Content == PresentedWindowContent<D, C> { self.init(for: type, content: content); self.id = id }
    public typealias Body = Never
    func sceneItems(_ c: Ctx) -> [SceneItem] {
        let f = content
        return [SceneItem(kind: .group, path: c.path, env: c.env, id: id, title: title?.string, content: { c, v in let w = f(); return (w as? Presents)?.showing(v, c) ?? build(w, c) }, type: type)]
    }
}
public struct Window<Content: View>: Scene, ScenePrimitive {
    var id: String, title: Text, content: () -> Content
    public init(_ title: Text, id: String, @ViewBuilder content: () -> Content) { self.title = title; self.id = id; let v = content(); self.content = { v } }
    public init(_ titleKey: LocalizedStringKey, id: String, @ViewBuilder content: () -> Content) { title = Text(titleKey); self.id = id; let v = content(); self.content = { v } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, id: String, @ViewBuilder content: () -> Content) { self.title = Text(title); self.id = id; let v = content(); self.content = { v } }
    public typealias Body = Never
    func sceneItems(_ c: Ctx) -> [SceneItem] { let f = content; return [SceneItem(kind: .single, path: c.path, env: c.env, id: id, title: title.string, content: { c, _ in build(f(), c) })] }
}
public struct Settings<Content: View>: Scene, ScenePrimitive {
    var content: () -> Content
    public init(@ViewBuilder content: () -> Content) { let v = content(); self.content = { v } }
    public typealias Body = Never
    func sceneItems(_ c: Ctx) -> [SceneItem] { let f = content; return [SceneItem(kind: .settings, path: c.path, env: c.env, id: nil, title: "Einstellungen", content: { c, _ in var c = c; c.env[SettingsKey.self] = true; return build(f(), c) }, fixed: true)] }
}
public struct MenuBarExtra<Label: View, Content: View>: Scene, ScenePrimitive {
    var label: Label, content: () -> Content, inserted: Binding<Bool>?
    public init(@ViewBuilder content: @escaping () -> Content, @ViewBuilder label: () -> Label) { self.label = label(); self.content = content }
    public init(isInserted: Binding<Bool>, @ViewBuilder content: @escaping () -> Content, @ViewBuilder label: () -> Label) { self.label = label(); self.content = content; inserted = isInserted }
    public typealias Body = Never
    func sceneItems(_ c: Ctx) -> [SceneItem] {
        let f = content, l = label
        return [SceneItem(kind: .bar, path: c.path, env: c.env, id: nil, title: nil, content: { c, _ in build(f(), c) }, label: { build(l, $0) }, inserted: inserted)]
    }
}
extension MenuBarExtra where Label == Text {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: @escaping () -> Content) { label = Text(titleKey); self.content = content }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: @escaping () -> Content) { label = Text(title); self.content = content }
    public init(_ titleKey: LocalizedStringKey, isInserted: Binding<Bool>, @ViewBuilder content: () -> Content) { label = Text(titleKey); let v = content(); self.content = { v }; inserted = isInserted }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, isInserted: Binding<Bool>, @ViewBuilder content: () -> Content) { label = Text(title); let v = content(); self.content = { v }; inserted = isInserted }
}
extension MenuBarExtra where Label == SwiftUI.Label<Text, Image> {
    public init(_ titleKey: LocalizedStringKey, systemImage: String, @ViewBuilder content: @escaping () -> Content) { label = SwiftUI.Label(titleKey, systemImage: systemImage); self.content = content }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, @ViewBuilder content: @escaping () -> Content) { label = SwiftUI.Label(title, systemImage: systemImage); self.content = content }
    public init(_ titleKey: LocalizedStringKey, systemImage: String, isInserted: Binding<Bool>, @ViewBuilder content: () -> Content) { label = SwiftUI.Label(titleKey, systemImage: systemImage); let v = content(); self.content = { v }; inserted = isInserted }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, isInserted: Binding<Bool>, @ViewBuilder content: () -> Content) { label = SwiftUI.Label(title, systemImage: systemImage); let v = content(); self.content = { v }; inserted = isInserted }
    public init(_ titleKey: LocalizedStringKey, image: String, @ViewBuilder content: @escaping () -> Content) { label = SwiftUI.Label(titleKey, image: image); self.content = content }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, image: String, @ViewBuilder content: @escaping () -> Content) { label = SwiftUI.Label(title, image: image); self.content = content }
    public init(_ titleKey: LocalizedStringKey, image: String, isInserted: Binding<Bool>, @ViewBuilder content: () -> Content) { label = SwiftUI.Label(titleKey, image: image); let v = content(); self.content = { v }; inserted = isInserted }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, image: String, isInserted: Binding<Bool>, @ViewBuilder content: () -> Content) { label = SwiftUI.Label(title, image: image); let v = content(); self.content = { v }; inserted = isInserted }
}

// MARK: scene modifiers

public protocol _SceneModifier {
    associatedtype Body: Scene
    static func _makeScene(modifier: _GraphValue<Self>, inputs: _SceneInputs, body: @escaping (_Graph, _SceneInputs) -> _SceneOutputs) -> _SceneOutputs
    @SceneBuilder func body(content: SceneContent) -> Body
    typealias SceneContent = _SceneModifier_Content<Self>
}
public struct _SceneModifier_Content<Modifier>: Scene { public typealias Body = Never }
extension _SceneModifier { public static func _makeScene(modifier: _GraphValue<Self>, inputs: _SceneInputs, body: @escaping (_Graph, _SceneInputs) -> _SceneOutputs) -> _SceneOutputs { _SceneOutputs() } }
extension _SceneModifier where Body == Never { public func body(content: SceneContent) -> Never { fatalError() } }
protocol SceneChanging { func around(_ c: inout Ctx); func change(_ i: inout SceneItem) }
extension SceneChanging { func around(_ c: inout Ctx) {}; func change(_ i: inout SceneItem) {} }
extension _EnvironmentKeyWritingModifier: _SceneModifier {}
extension _EnvironmentKeyWritingModifier: SceneChanging { func around(_ c: inout Ctx) { context(&c) } }
struct SceneChange: _SceneModifier, SceneChanging {
    typealias Body = Never
    let f: (inout SceneItem) -> Void
    init(_ f: @escaping (inout SceneItem) -> Void = { _ in }) { self.f = f }
    func change(_ i: inout SceneItem) { f(&i) }
}
extension ModifiedContent: Scene where Content: Scene, Modifier: _SceneModifier {}
extension ModifiedContent: ScenePrimitive where Content: Scene, Modifier: _SceneModifier {
    func sceneItems(_ c: Ctx) -> [SceneItem] {
        var i = c.child("m")
        let m = modifier as? SceneChanging
        m?.around(&i)
        return items(content, i).map { var x = $0; m?.change(&x); return x }
    }
}
public protocol WindowStyle {}
public struct DefaultWindowStyle: WindowStyle { public init() {} }
public struct HiddenTitleBarWindowStyle: WindowStyle { public init() {} }
public struct TitleBarWindowStyle: WindowStyle { public init() {} }
public struct PlainWindowStyle: WindowStyle { public init() {} }
extension WindowStyle where Self == DefaultWindowStyle { public static var automatic: DefaultWindowStyle { .init() } }
extension WindowStyle where Self == HiddenTitleBarWindowStyle { public static var hiddenTitleBar: HiddenTitleBarWindowStyle { .init() } }
extension WindowStyle where Self == TitleBarWindowStyle { public static var titleBar: TitleBarWindowStyle { .init() } }
extension WindowStyle where Self == PlainWindowStyle { public static var plain: PlainWindowStyle { .init() } }
public protocol WindowToolbarStyle {}
public struct DefaultWindowToolbarStyle: WindowToolbarStyle { public init() {} }
public struct ExpandedWindowToolbarStyle: WindowToolbarStyle { public init() {} }
public struct UnifiedWindowToolbarStyle: WindowToolbarStyle { public init(showsTitle: Bool = true) {} }
public struct UnifiedCompactWindowToolbarStyle: WindowToolbarStyle { public init(showsTitle: Bool = true) {} }
extension WindowToolbarStyle where Self == DefaultWindowToolbarStyle { public static var automatic: Self { .init() } }
extension WindowToolbarStyle where Self == ExpandedWindowToolbarStyle { public static var expanded: Self { .init() } }
extension WindowToolbarStyle where Self == UnifiedWindowToolbarStyle { public static var unified: Self { .init() }; public static func unified(showsTitle: Bool) -> Self { .init() } }
extension WindowToolbarStyle where Self == UnifiedCompactWindowToolbarStyle { public static var unifiedCompact: Self { .init() }; public static func unifiedCompact(showsTitle: Bool) -> Self { .init() } }
public protocol MenuBarExtraStyle {}
public struct AutomaticMenuBarExtraStyle: MenuBarExtraStyle { public init() {} }
public struct PullDownMenuBarExtraStyle: MenuBarExtraStyle { public init() {} }
public struct WindowMenuBarExtraStyle: MenuBarExtraStyle { public init() {} }
extension MenuBarExtraStyle where Self == AutomaticMenuBarExtraStyle { public static var automatic: Self { .init() } }
extension MenuBarExtraStyle where Self == PullDownMenuBarExtraStyle { public static var menu: PullDownMenuBarExtraStyle { .init() } }
extension MenuBarExtraStyle where Self == WindowMenuBarExtraStyle { public static var window: WindowMenuBarExtraStyle { .init() } }
public struct WindowResizability: Sendable { var n = 0; public static var automatic: Self { .init() }; public static var contentSize: Self { .init(n: 1) }; public static var contentMinSize: Self { .init(n: 2) } }
public struct SceneLaunchBehavior: Sendable { var n = 0; public static let automatic = Self(), presented = Self(n: 1), suppressed = Self(n: 2) }
public struct SceneRestorationBehavior: Sendable { var n = 0; public static let automatic = Self(), disabled = Self(n: 1) }
extension Scene {
    public func modifier<T>(_ modifier: T) -> ModifiedContent<Self, T> { .init(content: self, modifier: modifier) }
    func changed(_ f: @escaping (inout SceneItem) -> Void = { _ in }) -> some Scene { modifier(SceneChange(f)) }
    @_alwaysEmitIntoClient public func environment<V>(_ keyPath: WritableKeyPath<EnvironmentValues, V>, _ value: V) -> some Scene { modifier(_EnvironmentKeyWritingModifier(keyPath: keyPath, value: value)) }
    public func environmentObject<T: ObservableObject>(_ object: T) -> some Scene { modifier(_EnvironmentKeyWritingModifier<T?>(keyPath: T.environmentStore, value: object)) }
    public func environment<T: AnyObject & Observable>(_ object: T?) -> some Scene { modifier(_EnvironmentKeyWritingModifier<T?>(keyPath: \EnvironmentValues[object: TypeKey<T>()], value: object)) }
    public func commands<Content: Commands>(@CommandsBuilder content: () -> Content) -> some Scene { let c = content(); return changed { $0.commands.append { resolve(c, $0) } } }
    public func commandsRemoved() -> some Scene { changed { $0.commands = [] } }
    public func commandsReplaced<Content: Commands>(@CommandsBuilder content: () -> Content) -> some Scene { let c = content(); return changed { $0.commands = [{ resolve(c, $0) }] } }
    public func windowStyle<S: WindowStyle>(_ style: S) -> some Scene { let b = style is HiddenTitleBarWindowStyle || style is PlainWindowStyle; return changed { $0.bare = b } }
    public func windowToolbarStyle<S: WindowToolbarStyle>(_ style: S) -> some Scene { changed() }
    public func windowResizability(_ resizability: WindowResizability) -> some Scene { changed { $0.fixed = resizability.n == 1 || ($0.kind == .settings && resizability.n == 0) } }
    public func defaultSize(_ size: CGSize) -> some Scene { changed { $0.size = Sz(w: size.width.native, h: size.height.native) } }
    public func defaultSize(width: CGFloat, height: CGFloat) -> some Scene { changed { $0.size = Sz(w: width.native, h: height.native) } }
    public func defaultPosition(_ position: UnitPoint) -> some Scene { changed() }
    public func defaultLaunchBehavior(_ behavior: SceneLaunchBehavior) -> some Scene { changed { $0.quiet = behavior.n == 2 } }
    public func restorationBehavior(_ behavior: SceneRestorationBehavior) -> some Scene { changed() }
    public func menuBarExtraStyle<S: MenuBarExtraStyle>(_ style: S) -> some Scene { let p = style is WindowMenuBarExtraStyle; return changed { $0.panel = p } }
    public func keyboardShortcut(_ shortcut: KeyboardShortcut?) -> some Scene { changed() }
    public func handlesExternalEvents(matching conditions: Set<String>) -> some Scene { changed() }
    public func defaultAppStorage(_ store: UserDefaults) -> some Scene { DefaultStore.current = store; return changed() }
    public func onChange<V: Equatable>(of value: V, initial: Bool = false, _ action: @escaping (V, V) -> Void) -> some Scene { changed { i in AppHost.current?.host.changed(i.path + "/scenechange", value, initial, action) } }
    public func onChange<V: Equatable>(of value: V, initial: Bool = false, _ action: @escaping () -> Void) -> some Scene { onChange(of: value, initial: initial) { _, _ in action() } }
    public func onChange<V: Equatable>(of value: V, perform action: @escaping (V) -> Void) -> some Scene { onChange(of: value, initial: false) { action($1) } }
}

// MARK: commands

public struct _CommandsInputs { var dummy = 0 }
public struct _CommandsOutputs { var dummy = 0 }
public struct _ResolvedCommands { var dummy = 0 }
public protocol Commands {
    associatedtype Body: Commands
    @CommandsBuilder @MainActor var body: Body { get }
    func _resolve(into resolved: inout _ResolvedCommands)
    static func _makeCommands(content: _GraphValue<Self>, inputs: _CommandsInputs) -> _CommandsOutputs
}
extension Commands {
    public func _resolve(into resolved: inout _ResolvedCommands) {}
    public static func _makeCommands(content: _GraphValue<Self>, inputs: _CommandsInputs) -> _CommandsOutputs { _CommandsOutputs() }
}
extension Commands where Body == Never { public var body: Never { fatalError() } }
extension Never: Commands {}
enum CommandItem { case menu(String, [Node]), group(Int, Int, [Node]) } // place, -1 before / 0 instead / 1 after
protocol CommandPrimitive { func commands(_ c: Ctx) -> [CommandItem] }
func resolve<C: Commands>(_ m: C, _ c: Ctx) -> [CommandItem] {
    if let p = m as? CommandPrimitive { return p.commands(c) }
    if C.Body.self == Never.self { return [] }
    var m = m
    installProperties(&m, c)
    return resolve(onMainActor { m.body }, c.child("b"))
}
@resultBuilder public struct CommandsBuilder {
    @_alwaysEmitIntoClient public static func buildExpression<Content: Commands>(_ content: Content) -> Content { content }
    @_alwaysEmitIntoClient public static func buildBlock() -> EmptyCommands { EmptyCommands() }
    @_alwaysEmitIntoClient public static func buildBlock<Content: Commands>(_ content: Content) -> Content { content }
    @_alwaysEmitIntoClient public static func buildBlock<C0: Commands, C1: Commands>(_ c0: C0, _ c1: C1) -> some Commands { TupleCommandContent((c0, c1)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: Commands, C1: Commands, C2: Commands>(_ c0: C0, _ c1: C1, _ c2: C2) -> some Commands { TupleCommandContent((c0, c1, c2)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: Commands, C1: Commands, C2: Commands, C3: Commands>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3) -> some Commands { TupleCommandContent((c0, c1, c2, c3)) }
}
public struct EmptyCommands: Commands { public init() {}; public typealias Body = Never }
public struct TupleCommandContent<T>: Commands, CommandPrimitive {
    var value: T
    public init(_ value: T) { self.value = value }
    public typealias Body = Never
    func commands(_ c: Ctx) -> [CommandItem] {
        var out: [CommandItem] = [], i = 0
        for ch in Mirror(reflecting: value).children { if let m = ch.value as? any Commands { func go<C: Commands>(_ m: C) { out += resolve(m, c.child("c\(i)")) }; go(m) }; i += 1 }
        return out
    }
}
public struct CommandGroupPlacement: Sendable {
    var n: Int
    public static let appInfo = Self(n: 1), appSettings = Self(n: 2), systemServices = Self(n: 3), appVisibility = Self(n: 4), appTermination = Self(n: 5)
    public static let newItem = Self(n: 10), saveItem = Self(n: 11), importExport = Self(n: 12), printItem = Self(n: 13)
    public static let undoRedo = Self(n: 20), pasteboard = Self(n: 21), textEditing = Self(n: 22), textFormatting = Self(n: 23)
    public static let toolbar = Self(n: 30), sidebar = Self(n: 31), windowSize = Self(n: 40), windowList = Self(n: 41), singleWindowList = Self(n: 42), windowArrangement = Self(n: 43), help = Self(n: 50)
}
public struct CommandGroup<Content: View>: Commands, CommandPrimitive {
    var content: Content, place: Int, how: Int
    public init(before group: CommandGroupPlacement, @ViewBuilder addition: () -> Content) { content = addition(); place = group.n; how = -1 }
    public init(after group: CommandGroupPlacement, @ViewBuilder addition: () -> Content) { content = addition(); place = group.n; how = 1 }
    public init(replacing group: CommandGroupPlacement, @ViewBuilder addition: () -> Content) { content = addition(); place = group.n; how = 0 }
    public typealias Body = Never
    func commands(_ c: Ctx) -> [CommandItem] { [.group(place, how, build(content, menuContext(c)))] }
}
public struct CommandMenu<Content: View>: Commands, CommandPrimitive {
    var name: Text, content: Content
    public init(_ name: Text, @ViewBuilder content: () -> Content) { self.name = name; self.content = content() }
    public init(_ nameKey: LocalizedStringKey, @ViewBuilder content: () -> Content) { name = Text(nameKey); self.content = content() }
    @_disfavoredOverload public init<S: StringProtocol>(_ name: S, @ViewBuilder content: () -> Content) { self.name = Text(name); self.content = content() }
    public typealias Body = Never
    func commands(_ c: Ctx) -> [CommandItem] { [.menu(name.string, build(content, menuContext(c)))] }
}
public struct SidebarCommands: Commands { public init() {}; public typealias Body = Never }
public struct ToolbarCommands: Commands { public init() {}; public typealias Body = Never }
public struct TextEditingCommands: Commands { public init() {}; public typealias Body = Never }
public struct TextFormattingCommands: Commands { public init() {}; public typealias Body = Never }
public struct InspectorCommands: Commands { public init() {}; public typealias Body = Never }

/// Target of menu entries and buttons of real controls.
final class Act: NSObject {
    let f: () -> Void
    init(_ f: @escaping () -> Void) { self.f = f; super.init() }
    @objc func run(_ sender: AnyObject?) { f() }
}
/// Fills real menus. The actions live as long as the menu is not filled again.
final class MenuFiller: NSObject {
    var acts: [Act] = [], fill: ((MenuFiller, NSMenu) -> Void)?
    @objc func menuNeedsUpdate(_ menu: NSMenu) { if let f = fill { menu.removeAllItems(); acts = []; f(self, menu) } }
    @discardableResult func add(_ m: NSMenu, _ title: String, _ key: KeyboardShortcut? = nil, _ f: (() -> Void)? = nil) -> NSMenuItem {
        let i = NSMenuItem(title, f == nil ? nil : #selector(Act.run(_:)), key.map { String($0.key.character) } ?? "")
        if let k = key { i.wmModifiers = Int(k.modifiers.flags) }
        if let f = f { let a = Act(f); acts.append(a); i.target = a } else { i.isEnabled = false }
        m.addItem(i)
        return i
    }
    func add(_ m: NSMenu, _ nodes: [Node], _ key: KeyboardShortcut? = nil) {
        for n in nodes {
            switch n {
            case let k as ShortcutNode: add(m, [k.child], k.s)
            case let b as ButtonNode:
                let (t, on) = title(b.label ?? b.child), i = add(m, t, key, b.action)
                i.wmState = on ? 1 : 0
                i.isEnabled = b.enabled
            case let s as MenuNode:
                let i = add(m, title(s.child).0, nil, nil), sub = NSMenu(i.title.s)
                sub.autoenablesItems = false
                add(sub, s.items())
                i.isEnabled = s.enabled
                i.submenu = sub
            case let p as ChoiceNode:
                var into = m
                if p.under, !p.title.isEmpty { let i = add(m, p.title, nil, nil); into = NSMenu(p.title); into.autoenablesItems = false; i.isEnabled = p.enabled; i.submenu = into }
                for (k, o) in p.options.enumerated() { if o is DividerNode { into.addItem(NSMenuItem.separator()); continue }; let i = add(into, title(o).0, nil) { [pick = p.pick] in pick(k) }; i.wmState = k == p.now ? 1 : 0; i.isEnabled = p.enabled }
            case is DividerNode: m.addItem(NSMenuItem.separator())
            case let t as TextNode: add(m, t.text)
            case is SpacerNode: break
            case let s as SectionNode:
                if m.numberOfItems > 0 { m.addItem(NSMenuItem.separator()) }
                for h in s.s.header { let t = title(h).0; if !t.isEmpty { add(m, t) } }
                add(m, s.s.content)
            default: add(m, n.parts, key)
            }
        }
    }
}

// MARK: app

public protocol App {
    associatedtype Body: Scene
    @SceneBuilder @MainActor var body: Body { get }
    @MainActor init()
}
@propertyWrapper public struct NSApplicationDelegateAdaptor<DelegateType: NSObject>: DynamicProperty {
    var object: DelegateType
    public init(_ delegateType: DelegateType.Type = DelegateType.self) { object = delegateType.init(); AppHost.delegate = object }
    public var wrappedValue: DelegateType { object }
}
extension NSApplicationDelegateAdaptor where DelegateType: ObservableObject { public var projectedValue: ObservedObject<DelegateType>.Wrapper { ObservedObject.Wrapper(root: object) } }
extension App {
    @MainActor public static func main() {
        let app = NSApplication.wmShared(), a = Self()
        let h = AppHost { c in var a = a; installProperties(&a, c); return items(onMainActor { a.body }, c.child("b")) }
        AppHost.current = h
        if let d = AppHost.delegate { app.delegate = d } else { let d = PlainDelegate(); AppHost.delegate = d; app.delegate = d }
        h.evaluate()
        _ = NotificationCenter.default.addObserver(forName: Notification.Name(ns("NSApplicationWillFinishLaunchingNotification")), object: nil, queue: nil) { _ in onMainActor { h.start() } }
        app.run()
    }
}
final class PlainDelegate: NSObject {
    /// Without a menu bar item nothing is left to see once the last window is closed.
    @objc func applicationShouldTerminateAfterLastWindowClosed(_ app: NSApplication) -> Bool { AppHost.current?.scenes.contains { $0.kind == .bar } == false }
}
/// A window of a scene.
final class SceneWindow: NSObject {
    let window: NSWindow, host: Host, path: String, value: AnyHashable?
    var item: SceneItem
    init(_ i: SceneItem, _ v: AnyHashable?) {
        item = i; path = i.path; value = v
        var me: SceneWindow?
        let h = Host { c in guard let s = me else { return [] }; return s.item.content(c, s.value) }
        h.env = i.env
        host = h
        let bare = i.bare, style: Int = 1 | 2 | (i.kind == .settings ? 0 : 4 | 8) | (bare ? 1 << 15 : 0)
        window = NSWindow(wmRect: CGRect(R(w: 480, h: 320)), style: style, backing: 2, defer: false)
        super.init()
        me = self // the host is let go in `closed`
        window.isReleasedWhenClosed = false
        window.title = ns(i.title ?? AppHost.name)
        if bare { window.titlebarAppearsTransparent = true; window.wmTitleVisibility = 1 }
        h.env.dismiss = DismissAction { [weak window] in window?.close() }
        let least = h.ideal(Prop(w: 0, h: 0)), want = h.ideal(), room = h.ideal(Prop(w: i.size?.w ?? 900, h: i.size?.h ?? 500))
        let s = i.fixed ? want : i.size.map { Sz(w: max($0.w, least.w), h: max($0.h, least.h)) } ?? Sz(w: min(max(want.w, room.w), 1200), h: min(max(want.h, room.h), 800))
        window.contentView = h.nsView
        window.setContentSize(CGSize(Sz(w: max(s.w, 60), h: max(s.h, 30))))
        if !i.fixed { window.contentMinSize = CGSize(Sz(w: min(least.w, 1200), h: min(least.h, 800))) }
        window.center()
        window.delegate = self
        if i.fixed {
            let w = SizeWatch()
            _ = w.changed(want)
            h.onRender = { [weak self] in guard let m = self else { return }; let n = m.host.ideal(); if n.w > 0, w.changed(n) { m.window.setContentSize(CGSize(n)) } }
        }
        host.after.append { [weak self] in self?.focus() }
    }
    func focus() {}
    var gone: (() -> Void)?
    @objc func windowWillClose(_ n: AnyObject?) { host.hide(); let g = gone; gone = nil; g?() }
}
final class AppHost {
    static var current: AppHost?, delegate: NSObject?
    static var name: String { (Bundle.main.wmInfo(ns("CFBundleDisplayName")) ?? Bundle.main.wmInfo(ns("CFBundleName"))) as? String ?? "App" }
    let host: Host, make: (Ctx) -> [SceneItem]
    var scenes: [SceneItem] = [], windows: [SceneWindow] = [], bars: [String: BarItem] = [:], started = false, filler = MenuFiller()
    init(_ f: @escaping (Ctx) -> [SceneItem]) {
        make = f
        host = Host { _ in [] }
        host.instead = { [unowned self] in self.evaluate() }
    }
    func evaluate() {
        let todo = host.observed { () -> [() -> Void] in
            scenes = make(Ctx(path: "app", env: EnvironmentValues(), host: host))
            let t = host.after
            host.after = []
            return t
        }
        for t in todo { t() }
        guard started else { return }
        for w in windows { if let i = scenes.first(where: { $0.path == w.path }) { w.item = i; let d = w.host.env.dismiss; w.host.env = i.env; w.host.env.dismiss = d; w.host.invalidate() } }
        for b in bars.values { b.refresh() }
        updateBars()
        menus()
    }
    func start() {
        if started { return }
        started = true
        wm_settings { _ in AppHost.current?.settings() }
        updateBars()
        menus()
        if let f = scenes.first(where: { $0.kind == .group || $0.kind == .single }), !f.quiet, f.type == nil { open(f, nil) }
    }
    func updateBars() {
        for s in scenes where s.kind == .bar {
            let want = s.inserted?.wrappedValue ?? true
            if want, bars[s.path] == nil { bars[s.path] = BarItem(s.path) } else if !want, let b = bars.removeValue(forKey: s.path) { b.remove() }
        }
    }
    func open(_ i: SceneItem, _ v: AnyHashable?) {
        if let w = windows.first(where: { $0.path == i.path && (i.kind != .group || v != nil && $0.value == v) }) { w.window.makeKeyAndOrderFront(nil); return }
        let w = SceneWindow(i, v)
        windows.append(w)
        w.gone = { [weak self, weak w] in if let s = self { s.windows.removeAll { $0 === w } } }
        NSApplication.wmShared().activateIgnoringOtherApps(true)
        w.window.makeKeyAndOrderFront(nil)
    }
    func settings() { if let s = scenes.first(where: { $0.kind == .settings }) { open(s, nil) } }
    func open(id: String) { if let s = scenes.first(where: { $0.id == id }) { open(s, nil) } }
    func open(value: AnyHashable, _ t: ObjectIdentifier) { if let s = scenes.first(where: { $0.type == t }) { open(s, value) } }
    func close(id: String) { if let s = scenes.first(where: { $0.id == id }) { for w in windows where w.path == s.path { w.window.close() } } }

    /// The menu bar of the app with the changes its commands ask for.
    func menus() {
        let app = NSApplication.wmShared(), f: MenuFiller = MenuFiller(), name = AppHost.name
        var extra: [(String, [Node])] = [], groups: [Int: [(Int, [Node])]] = [:]
        for s in scenes { for (n, m) in s.commands.enumerated() {
            for i in m(Ctx(path: s.path + "/cmd\(n)", env: s.env, host: host)) { switch i { case .menu(let t, let k): extra.append((t, k)); case .group(let p, let h, let k): groups[p, default: []].append((h, k)) } }
        } }
        let bar = NSMenu("")
        func menu(_ t: String, _ fill: (NSMenu) -> Void) {
            let m = NSMenu(t)
            m.autoenablesItems = false
            fill(m)
            if m.numberOfItems == 0 { return }
            let i = NSMenuItem(t, nil)
            i.submenu = m
            bar.addItem(i)
        }
        func group(_ m: NSMenu, _ p: CommandGroupPlacement, line: Bool = true, _ own: () -> Void = {}) {
            let g = groups[p.n] ?? [], n = m.numberOfItems
            if line, n > 0 { m.addItem(NSMenuItem.separator()) }
            let k = m.numberOfItems
            for (h, x) in g where h == -1 { f.add(m, x) }
            if let r = g.last(where: { $0.0 == 0 }) { f.add(m, r.1) } else { own() }
            for (h, x) in g where h == 1 { f.add(m, x) }
            if m.numberOfItems == k, k > n { m.wmRemove(at: m.numberOfItems - 1) }
        }
        func send(_ m: NSMenu, _ t: String, _ sel: String, _ key: Character) { let i = NSMenuItem(t, SwiftSelector(sel), String(key)); i.wmModifiers = Int(EventModifiers.command.flags); m.addItem(i) }
        menu(name) { m in
            group(m, .appInfo) { f.add(m, "Über \(name)") { app.orderFrontStandardAboutPanel(nil) } }
            group(m, .appSettings) { if scenes.contains(where: { $0.kind == .settings }) { f.add(m, "Einstellungen …", KeyboardShortcut(",")) { [weak self] in self?.settings() } } }
            group(m, .systemServices)
            group(m, .appVisibility)
            group(m, .appTermination) { f.add(m, "\(name) beenden", KeyboardShortcut("q")) { app.terminate(nil) } }
        }
        menu("Ablage") { m in
            group(m, .newItem) {
                if let g = scenes.first(where: { $0.kind == .group && $0.type == nil }) { f.add(m, "Neues Fenster", KeyboardShortcut("n")) { [weak self] in self?.open(g, nil) } }
                f.add(m, "Fenster schließen", KeyboardShortcut("w")) { app.keyWindow?.close() }
            }
            group(m, .saveItem); group(m, .importExport); group(m, .printItem)
        }
        menu("Bearbeiten") { m in
            group(m, .undoRedo) { send(m, "Widerrufen", "undo:", "z") }
            group(m, .pasteboard) { send(m, "Ausschneiden", "cut:", "x"); send(m, "Kopieren", "copy:", "c"); send(m, "Einsetzen", "paste:", "v"); send(m, "Alles auswählen", "selectAll:", "a") }
            group(m, .textEditing); group(m, .textFormatting)
        }
        menu("Darstellung") { m in group(m, .toolbar); group(m, .sidebar) }
        for (t, n) in extra { menu(t) { f.add($0, n) } }
        menu("Fenster") { m in
            group(m, .windowSize)
            group(m, .singleWindowList) { for s in scenes where s.kind == .single { f.add(m, s.title ?? "Fenster") { [weak self] in self?.open(s, nil) } } }
            group(m, .windowArrangement)
        }
        menu("Hilfe") { m in group(m, .help) }
        filler = f
        app.mainMenu = bar
    }
}
@_silgen_name("wm_settings") func wm_settings(_ f: WMTask)
/// An item in the menu bar (in the notification area on Windows).
final class BarItem: NSObject {
    let path: String, item: NSStatusItem, filler: MenuFiller = MenuFiller(), label: Host, menu = NSMenu("")
    var popover: NSPopover?, content: Host?, act: Act?
    var scene: SceneItem? { AppHost.current?.scenes.first { $0.path == path } }
    init(_ p: String) {
        path = p
        item = NSStatusBar.wmSystem().statusItem(withLength: CGFloat(-1))
        label = Host { _ in [] }
        super.init()
        label.instead = { [unowned self] in self.refresh() }
        if scene?.panel == true {
            let a = Act { [unowned self] in self.toggle() }
            act = a
            item.button?.target = a
            item.button?.action = #selector(Act.run(_:))
        } else {
            menu.autoenablesItems = false
            filler.fill = { [unowned self] f, m in
                guard let s = self.scene else { return }
                f.add(m, s.content(menuContext(Ctx(path: "menu", env: s.env, host: self.label)), nil))
            }
            menu.delegate = filler
            filler.menuNeedsUpdate(menu)
            item.menu = menu
        }
        refresh()
    }
    func refresh() {
        guard let s = scene, let b = item.button, let l = s.label else { return }
        let n = label.observed { l(Ctx(path: "label", env: s.env, host: label)) }
        for t in label.after { t() }
        label.after = []
        var text = "", image: Image?
        func walk(_ n: Node) { if let t = n as? TextNode { text += t.text } else if let i = n as? ImageNode { image = image ?? i.image } else { for p in n.parts { walk(p) } } }
        let only = n.count == 1 && n[0] is LabelNode
        for x in n { walk(x) }
        if let i = image { b.image = i.native; if only { text = "" } }
        if b.title.s != text { b.title = ns(text) }
        b.wmImagePosition = image == nil ? 0 : text.isEmpty ? 1 : 2
        content?.env = s.env
        content?.invalidate()
    }
    func toggle() {
        if let p = popover, p.isShown { p.close(); return }
        guard let s = scene, let b = item.button else { return }
        let h = content ?? Host { [unowned self] c in self.scene?.content(c, nil) ?? [] }
        content = h
        h.env = s.env
        let p = popover ?? NSPopover()
        popover = p
        h.env.dismiss = DismissAction { [weak p] in p?.close() }
        show(h, in: p)
        p.wmShow(b.bounds, of: b, edge: 1)
    }
    func remove() { popover?.close(); NSStatusBar.wmSystem().removeStatusItem(item) }
}
/// Gives a popover the content and the size of a host.
func show(_ h: Host, in p: NSPopover) {
    let v = NSViewController(nibName: nil, bundle: nil), i = h.ideal(), w = SizeWatch()
    h.nsView.frame = CGRect(R(w: i.w, h: i.h))
    v.view = h.nsView
    _ = w.changed(i)
    p.contentViewController = v
    p.contentSize = CGSize(i)
    p.wmBehavior = 1
    h.onRender = { [weak h, weak p] in guard let h = h, let p = p else { return }; let n = h.ideal(); if n.w > 0, w.changed(n) { p.contentSize = CGSize(n) } }
}
extension Image {
    /// The picture for real controls.
    var native: NSImage? {
        if let n = provider.ns { return n }
        if provider.paint != nil { return ImageRenderer(content: self).nsImage }
        return wm_image_make(provider.name, provider.system ? 1 : 0).map { Unmanaged<NSImage>.fromOpaque($0).takeRetainedValue() }
    }
}
@_silgen_name("wm_image_make") func wm_image_make(_ name: UnsafePointer<CChar>, _ system: Int32) -> UnsafeMutableRawPointer?

public struct OpenWindowAction {
    public func callAsFunction(id: String) { onMain { AppHost.current?.open(id: id) } }
    public func callAsFunction<D: Decodable & Encodable & Hashable>(value: D) { onMain { AppHost.current?.open(value: AnyHashable(value), ObjectIdentifier(D.self)) } }
    public func callAsFunction<D: Decodable & Encodable & Hashable>(id: String, value: D) { onMain { if let s = AppHost.current?.scenes.first(where: { $0.id == id }) { AppHost.current?.open(s, AnyHashable(value)) } } }
}
public struct OpenSettingsAction { public func callAsFunction() { onMain { AppHost.current?.settings() } } }
public struct DismissWindowAction { public func callAsFunction(id: String) { onMain { AppHost.current?.close(id: id) } }; public func callAsFunction() { onMain { NSApplication.wmShared().keyWindow?.close() } } }
public struct SettingsLink<Label: View>: View, Primitive {
    var label: Label
    public init(@ViewBuilder label: () -> Label) { self.label = label() }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { build(Button(action: { AppHost.current?.settings() }) { label }, c) }
}
public struct DefaultSettingsLinkLabel: View { public var body: some View { SwiftUI.Label("Einstellungen …" as String, systemImage: "gear") } }
extension SettingsLink where Label == DefaultSettingsLinkLabel { public init() { label = DefaultSettingsLinkLabel() } }

// MARK: toolbars

public struct _ToolbarInputs { var dummy = 0 }
public struct _ToolbarOutputs { var dummy = 0 }
public struct _ToolbarItemList { var dummy = 0 }
public protocol ToolbarContent {
    associatedtype Body: ToolbarContent
    @ToolbarContentBuilder @MainActor var body: Body { get }
    static func _makeToolbar(content: _GraphValue<Self>, inputs: _ToolbarInputs) -> _ToolbarOutputs
    static func _makeContent(content: _GraphValue<Self>, inputs: _GraphInputs, resolved: inout _ToolbarItemList)
}
extension ToolbarContent {
    public static func _makeToolbar(content: _GraphValue<Self>, inputs: _ToolbarInputs) -> _ToolbarOutputs { _ToolbarOutputs() }
    public static func _makeContent(content: _GraphValue<Self>, inputs: _GraphInputs, resolved: inout _ToolbarItemList) {}
}
extension ToolbarContent where Body == Never { public var body: Never { fatalError() } }
extension Never: ToolbarContent {}
public protocol CustomizableToolbarContent: ToolbarContent where Body: CustomizableToolbarContent {}
extension Never: CustomizableToolbarContent {}
struct Tool { var place: Int, nodes: [Node] }
protocol ToolPrimitive { func tools(_ c: Ctx) -> [Tool] }
func tools<T: ToolbarContent>(_ t: T, _ c: Ctx) -> [Tool] {
    if let p = t as? ToolPrimitive { return p.tools(c) }
    if T.Body.self == Never.self { return [] }
    var t = t
    installProperties(&t, c)
    return tools(onMainActor { t.body }, c.child("b"))
}
public struct ToolbarItemPlacement: Equatable, Sendable {
    var n = 0
    public static let automatic = Self(), principal = Self(n: 1), navigation = Self(n: 2), primaryAction = Self(n: 3), status = Self(n: 4)
    public static let confirmationAction = Self(n: 5), cancellationAction = Self(n: 6), destructiveAction = Self(n: 7), secondaryAction = Self(n: 8)
    public static func accessoryBar<ID: Hashable>(id: ID) -> Self { .init() }
}
public struct ToolbarItem<ID, Content: View>: ToolbarContent, ToolPrimitive {
    var placement: ToolbarItemPlacement, content: Content
    public typealias Body = Never
    func tools(_ c: Ctx) -> [Tool] { [Tool(place: placement.n, nodes: build(content, c.child("i")))] }
}
extension ToolbarItem where ID == () { public init(placement: ToolbarItemPlacement = .automatic, @ViewBuilder content: () -> Content) { self.placement = placement; self.content = content() } }
extension ToolbarItem: CustomizableToolbarContent where ID == String { public init(id: String, placement: ToolbarItemPlacement = .automatic, showsByDefault: Bool = true, @ViewBuilder content: () -> Content) { self.placement = placement; self.content = content() } }
public struct ToolbarItemGroup<Content: View>: ToolbarContent, ToolPrimitive {
    var placement: ToolbarItemPlacement, content: Content
    public init(placement: ToolbarItemPlacement = .automatic, @ViewBuilder content: () -> Content) { self.placement = placement; self.content = content() }
    public typealias Body = Never
    func tools(_ c: Ctx) -> [Tool] { [Tool(place: placement.n, nodes: build(content, c.child("g")))] }
}
public struct SpacerSizing: Equatable, Sendable { var n = 0; public static let flexible = Self(), fixed = Self(n: 1) }
public struct ToolbarSpacer: ToolbarContent, ToolPrimitive {
    var sizing: SpacerSizing, placement: ToolbarItemPlacement
    public init(_ sizing: SpacerSizing = .flexible, placement: ToolbarItemPlacement = .automatic) { self.sizing = sizing; self.placement = placement }
    public typealias Body = Never
    func tools(_ c: Ctx) -> [Tool] { [Tool(place: placement.n, nodes: [sizing.n == 0 ? SpacerNode(8) : FrameNode(FillNode(.color(RGBA(a: 0))), 12, 1, .center)])] }
}
public struct TupleToolbarContent<T>: ToolbarContent, ToolPrimitive {
    var value: T
    public init(_ value: T) { self.value = value }
    public typealias Body = Never
    func tools(_ c: Ctx) -> [Tool] {
        var out: [Tool] = [], i = 0
        for ch in Mirror(reflecting: value).children { if let m = ch.value as? any ToolbarContent { func go<C: ToolbarContent>(_ m: C) { out += SwiftUI.tools(m, c.child("t\(i)")) }; go(m) }; i += 1 }
        return out
    }
}
@frozen public struct LimitedAvailabilityToolbarContent: ToolbarContent, ToolPrimitive {
    let f: AnyObject
    public init<T: ToolbarContent>(erasing content: T) { f = Made { SwiftUI.tools(content, $0) } }
    public typealias Body = Never
    func tools(_ c: Ctx) -> [Tool] { unsafeDowncast(f, to: Made<Tool>.self).f(c) }
}
extension _ConditionalContent: ToolbarContent where TrueContent: ToolbarContent, FalseContent: ToolbarContent {}
extension _ConditionalContent: ToolPrimitive where TrueContent: ToolbarContent, FalseContent: ToolbarContent {
    func tools(_ c: Ctx) -> [Tool] { switch storage { case .trueContent(let v): return SwiftUI.tools(v, c.child("T")); case .falseContent(let v): return SwiftUI.tools(v, c.child("F")) } }
}
extension Optional: ToolbarContent where Wrapped: ToolbarContent {}
extension Optional: ToolPrimitive where Wrapped: ToolbarContent { func tools(_ c: Ctx) -> [Tool] { self.map { SwiftUI.tools($0, c.child("?")) } ?? [] } }
@resultBuilder public struct ToolbarContentBuilder {
    @_alwaysEmitIntoClient public static func buildExpression<Content: ToolbarContent>(_ content: Content) -> Content { content }
    public static func buildBlock<Content: ToolbarContent>(_ content: Content) -> some ToolbarContent { content }
    @_alwaysEmitIntoClient public static func buildIf<Content: ToolbarContent>(_ content: Content?) -> Content? { content }
    public static func buildEither<T: ToolbarContent, F: ToolbarContent>(first: T) -> _ConditionalContent<T, F> { .init(raw: .trueContent(first)) }
    public static func buildEither<T: ToolbarContent, F: ToolbarContent>(second: F) -> _ConditionalContent<T, F> { .init(raw: .falseContent(second)) }
    @_alwaysEmitIntoClient public static func buildLimitedAvailability<Content: ToolbarContent>(_ content: Content) -> some ToolbarContent { LimitedAvailabilityToolbarContent(erasing: content) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: ToolbarContent, C1: ToolbarContent>(_ c0: C0, _ c1: C1) -> some ToolbarContent { TupleToolbarContent((c0, c1)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: ToolbarContent, C1: ToolbarContent, C2: ToolbarContent>(_ c0: C0, _ c1: C1, _ c2: C2) -> some ToolbarContent { TupleToolbarContent((c0, c1, c2)) }
    @_alwaysEmitIntoClient public static func buildBlock<C0: ToolbarContent, C1: ToolbarContent, C2: ToolbarContent, C3: ToolbarContent>(_ c0: C0, _ c1: C1, _ c2: C2, _ c3: C3) -> some ToolbarContent { TupleToolbarContent((c0, c1, c2, c3)) }
}
public struct ToolbarDefaultItemKind: Sendable { var n = 0; public static let sidebarToggle = Self(), title = Self(n: 1) }
public struct ToolbarPlacement: Sendable { var n = 0; public static var automatic: Self { .init() }; public static var windowToolbar: Self { .init(n: 1) } }
extension View {
    public func toolbar<Content: ToolbarContent>(@ToolbarContentBuilder content: () -> Content) -> some View { let t = content(); return modifier(LocalModifier(wrapper: { n, c in c.host.tools += tools(t, toolContext(c)); return n })) }
    @_disfavoredOverload public func toolbar<Content: View>(@ViewBuilder content: () -> Content) -> some View { let t = content(); return modifier(LocalModifier(wrapper: { n, c in c.host.tools.append(Tool(place: 0, nodes: build(t, toolContext(c)))); return n })) }
    public func toolbar(removing defaultItemKind: ToolbarDefaultItemKind?) -> some View { modifier(LocalModifier()) }
    public func toolbar(_ visibility: Visibility, for bars: ToolbarPlacement...) -> some View { modifier(LocalModifier(wrapper: { n, c in if visibility == .hidden { c.host.bareTools = true }; return n })) }
    public func toolbarBackground(_ visibility: Visibility, for bars: ToolbarPlacement...) -> some View { modifier(LocalModifier()) }
    public func toolbarBackground<S: ShapeStyle>(_ style: S, for bars: ToolbarPlacement...) -> some View { modifier(LocalModifier()) }
    public func toolbarVisibility(_ visibility: Visibility, for bars: ToolbarPlacement...) -> some View { modifier(LocalModifier(wrapper: { n, c in if visibility == .hidden { c.host.bareTools = true }; return n })) }
    public func presentedWindowStyle<S: WindowStyle>(_ style: S) -> some View { modifier(LocalModifier()) }
    public func presentedWindowToolbarStyle<S: WindowToolbarStyle>(_ style: S) -> some View { modifier(LocalModifier()) }
}
func toolContext(_ c: Ctx) -> Ctx {
    var t = c.child("toolbar")
    t.env[FormKey.self] = false
    t.env.labelsHidden = false
    return t
}
/// Content plus the bar with the tools it asks for: on top of windows, below the content of sheets.
func dressed(_ n: [Node], _ h: Host) -> LayerNode {
    let body = LayerNode(n, .center)
    var t = h.tools
    h.tools = []
    if h.bareTools { t = [] }
    h.bareTools = false
    if t.isEmpty { return body }
    /// Labels in toolbars show only their picture.
    func slim(_ n: Node) -> Node {
        if let b = n as? ButtonNode { return ButtonNode(slim(b.child), b.look, b.enabled, b.id, size: b.size, tint: b.tint, label: b.child, pressable: b.pressable, round: b.round, b.action) }
        if let s = n as? ShortcutNode { return ShortcutNode(slim(s.child), s.s, s.f) }
        if n is LabelNode { var i: Node?; func walk(_ n: Node) { if n is ImageNode { i = i ?? n } else { for p in n.parts { walk(p) } } }; walk(n); return i ?? n }
        if let s = n as? StackNode, s.kids.count == 1 { return slim(s.kids[0]) }
        return n
    }
    func pick(_ p: [Int]) -> [Node] { t.filter { p.contains($0.place) }.flatMap { $0.nodes.map(slim) } }
    let sheet = h.isSheet
    let left = pick(sheet ? [7, 2] : [2]), mid = pick([1, 4]), right = sheet ? pick([0, 8, 6, 3, 5]) : pick([0, 8, 7, 6, 3, 5])
    let bar = PadNode(StackNode(left + [SpacerNode(0)] + mid + [SpacerNode(0)] + right, false, 0.5, 8), sheet ? 10 : 7, sheet ? 16 : 12, sheet ? 14 : 7, sheet ? 16 : 12)
    let wide = FlexNode(body, (nil, nil, .infinity), (nil, nil, .infinity), .center)
    return LayerNode([StackNode(sheet ? [wide, DividerNode(), bar] : [bar, DividerNode(), wide], true, 0.5, 0)], .center)
}
public struct SearchFieldPlacement: Sendable { var n = 0; public static let automatic = Self(), toolbar = Self(n: 1), sidebar = Self(n: 2), toolbarPrincipal = Self(n: 3) }
extension View {
    public func searchable(text: Binding<String>, placement: SearchFieldPlacement = .automatic, prompt: Text? = nil) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            let e = c.env, f = FieldNode(c.path + "/search", text.wrappedValue, prompt?.string ?? "Suchen", Font.body.provider, false, e.isEnabled, .search, 0, nil, { text.wrappedValue = $0 }, { _ in }, {})
            if placement.n == 2 || e[SidebarKey.self] { return [StackNode([PadNode(f, 8, 10, 4, 10), LayerNode(n, .center)], true, 0.5, 0)] }
            c.host.tools.append(Tool(place: 8, nodes: [FrameNode(f, 180, nil, .center)]))
            return n
        }))
    }
    public func searchable(text: Binding<String>, placement: SearchFieldPlacement = .automatic, prompt: LocalizedStringKey) -> some View { searchable(text: text, placement: placement, prompt: Text(prompt)) }
    @_disfavoredOverload public func searchable<S: StringProtocol>(text: Binding<String>, placement: SearchFieldPlacement = .automatic, prompt: S) -> some View { searchable(text: text, placement: placement, prompt: Text(prompt)) }
    public func searchable(text: Binding<String>, isPresented: Binding<Bool>, placement: SearchFieldPlacement = .automatic, prompt: Text? = nil) -> some View { searchable(text: text, placement: placement, prompt: prompt) }
}
