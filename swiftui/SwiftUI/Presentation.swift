// Sheets, popovers, alerts, file dialogs, drag and drop, accessibility, and protocols apps only conform to.
import Foundation
import FoundationNew
import UniformTypeIdentifiers
import DeveloperToolsSupport
import _Concurrency

// MARK: sheets and popovers

/// What one `sheet` or `popover` modifier shows at the moment.
final class Shown: NSObject, Removable {
    var host: Host?, window: NSWindow?, popover: NSPopover?, gone: (() -> Void)?, id: AnyHashable?, content: (Ctx) -> [Node] = { _ in [] }
    func fill(_ env: EnvironmentValues, _ f: @escaping (Ctx) -> [Node]) {
        content = f
        if let h = host { let d = h.env.dismiss; h.env = env; h.env.dismiss = d; h.invalidate() }
    }
    func make(_ env: EnvironmentValues, _ close: @escaping () -> Void) -> Host {
        let h = Host { [weak self] c in self?.content(c) ?? [] }
        h.env = env
        h.env.dismiss = DismissAction(close)
        host = h
        return h
    }
    func sheet(over parent: NSWindow?, _ env: EnvironmentValues, _ close: @escaping () -> Void) {
        let h = make(env, close)
        h.isSheet = true
        let s = h.ideal(), w = NSWindow(wmRect: CGRect(R(w: max(s.w, 80), h: max(s.h, 40))), style: 1, backing: 2, defer: false), watch = SizeWatch()
        w.isReleasedWhenClosed = false
        w.contentView = h.nsView
        window = w
        _ = watch.changed(s)
        h.onRender = { [weak h, weak w] in guard let h = h, let w = w else { return }; let n = h.ideal(); if n.w > 0, watch.changed(n) { w.setContentSize(CGSize(n)) } }
        if let p = parent { p.wmBegin(sheet: w, done: nil) } else { w.center(); w.makeKeyAndOrderFront(nil) }
    }
    func pop(from v: NSView, _ r: R, _ edge: Edge, _ env: EnvironmentValues, _ close: @escaping () -> Void) {
        let p = NSPopover(), h = make(env, close)
        popover = p
        show(h, in: p)
        p.delegate = self
        p.wmShow(CGRect(r), of: v, edge: edge == .leading ? 0 : edge == .trailing ? 2 : edge == .top ? 3 : 1)
        closed = close
    }
    var closed: (() -> Void)?
    @objc func popoverDidClose(_ n: AnyObject?) { let c = closed; closed = nil; popover = nil; c?() }
    func close() {
        closed = nil
        let w = window, p = popover, h = host, g = gone
        window = nil; popover = nil; host = nil; gone = nil; id = nil
        if let w = w { if let s = w.sheetParent { s.endSheet(w) }; w.orderOut(nil) }
        p?.close()
        h?.hide()
        if w != nil || p != nil { g?() }
    }
    func removed() { close() }
}
func presentSheet(_ c: Ctx, _ id: AnyHashable?, _ gone: (() -> Void)?, _ close: @escaping () -> Void, _ f: @escaping (Ctx) -> [Node]) {
    let s = c.host.holder(c.path + "/sheet") { Shown() }, env = c.env, h = c.host
    guard let id = id else { if s.window != nil { h.after.append { s.close() } }; return }
    s.gone = gone
    if s.id == id { s.fill(env, f); return }
    h.after.append { [unowned h] in
        if s.window != nil { let g = s.gone; s.gone = nil; s.close(); s.gone = g }
        s.id = id
        s.content = f
        s.sheet(over: h.window, env, close)
    }
}
func presentPopover(_ n: [Node], _ c: Ctx, _ id: AnyHashable?, _ edge: Edge, _ close: @escaping () -> Void, _ f: @escaping (Ctx) -> [Node]) -> [Node] {
    let s = c.host.holder(c.path + "/popover") { Shown() }, env = c.env
    guard let id = id else { if s.popover != nil { c.host.after.append { s.close() } }; return n }
    if s.id == id, s.popover != nil { s.fill(env, f); return n }
    return [PlacedNode(LayerNode(n, .center), after: { r, h in
        h.after.append { [unowned h] in s.id = id; s.content = f; s.pop(from: h.nsView, r, edge, env, close) }
    })]
}
public enum PopoverAttachmentAnchor { case rect(Anchor<CGRect>.Source), point(UnitPoint) }
extension View {
    public func sheet<Content: View>(isPresented: Binding<Bool>, onDismiss: (() -> Void)? = nil, @ViewBuilder content: @escaping () -> Content) -> some View {
        modifier(LocalModifier(wrapper: { n, c in presentSheet(c, isPresented.wrappedValue ? AnyHashable(0) : nil, onDismiss, { isPresented.wrappedValue = false }) { build(content(), $0) }; return n }))
    }
    public func sheet<Item: Identifiable, Content: View>(item: Binding<Item?>, onDismiss: (() -> Void)? = nil, @ViewBuilder content: @escaping (Item) -> Content) -> some View {
        modifier(LocalModifier(wrapper: { n, c in let i = item.wrappedValue; presentSheet(c, i.map { AnyHashable($0.id) }, onDismiss, { item.wrappedValue = nil }) { c in i.map { build(content($0), c) } ?? [] }; return n }))
    }
    public func popover<Content: View>(isPresented: Binding<Bool>, attachmentAnchor: PopoverAttachmentAnchor = .rect(.bounds), arrowEdge: Edge = .top, @ViewBuilder content: @escaping () -> Content) -> some View {
        modifier(LocalModifier(wrapper: { n, c in presentPopover(n, c, isPresented.wrappedValue ? AnyHashable(0) : nil, arrowEdge, { isPresented.wrappedValue = false }) { build(content(), $0) } }))
    }
    public func popover<Content: View>(isPresented: Binding<Bool>, attachmentAnchor: PopoverAttachmentAnchor = .rect(.bounds), arrowEdge: Edge? = nil, @ViewBuilder content: @escaping () -> Content) -> some View {
        popover(isPresented: isPresented, attachmentAnchor: attachmentAnchor, arrowEdge: arrowEdge ?? Edge.top, content: content)
    }
    public func popover<Item: Identifiable, Content: View>(item: Binding<Item?>, attachmentAnchor: PopoverAttachmentAnchor = .rect(.bounds), arrowEdge: Edge = .top, @ViewBuilder content: @escaping (Item) -> Content) -> some View {
        modifier(LocalModifier(wrapper: { n, c in let i = item.wrappedValue; return presentPopover(n, c, i.map { AnyHashable($0.id) }, arrowEdge, { item.wrappedValue = nil }) { c in i.map { build(content($0), c) } ?? [] } }))
    }
    public func interactiveDismissDisabled(_ isDisabled: Bool = true) -> some View { modifier(LocalModifier()) }
    public func inspector<V: View>(isPresented: Binding<Bool>, @ViewBuilder content: () -> V) -> some View {
        let v = content()
        return modifier(LocalModifier(wrapper: { n, c in isPresented.wrappedValue ? [StackNode([FlexNode(LayerNode(n, .center), (nil, nil, .infinity), (nil, nil, .infinity), .center), DividerNode(), FrameNode(LayerNode(build(v, c.child("inspector")), .top), 260, nil, .top)], false, 0.5, 0)] : n }))
    }
}

// MARK: alerts

public struct Alert {
    var title: Text, message: Text?, primary: Button, secondary: Button?
    public struct Button {
        var label: Text, action: (() -> Void)?, role = 0
        public static func `default`(_ label: Text, action: (() -> Void)? = {}) -> Button { Button(label: label, action: action) }
        public static func cancel(_ label: Text, action: (() -> Void)? = {}) -> Button { Button(label: label, action: action, role: 1) }
        public static func cancel(_ action: (() -> Void)? = {}) -> Button { Button(label: Text(verbatim: "Abbrechen"), action: action, role: 1) }
        public static func destructive(_ label: Text, action: (() -> Void)? = {}) -> Button { Button(label: label, action: action, role: 2) }
    }
    public init(title: Text, message: Text? = nil, dismissButton: Button? = nil) { self.title = title; self.message = message; primary = dismissButton ?? .default(Text(verbatim: "OK")) }
    public init(title: Text, message: Text? = nil, primaryButton: Button, secondaryButton: Button) { self.title = title; self.message = message; primary = primaryButton; secondary = secondaryButton }
}
struct SuppressKey: EnvironmentKey { static var defaultValue: Binding<Bool>? { nil } }
/// Alerts with views as buttons are small sheets of our own, so that any number of buttons fits.
func presentAlert(_ c: Ctx, _ on: Bool, _ title: String, _ close: @escaping () -> Void, _ actions: @escaping (Ctx) -> [Node], _ message: @escaping (Ctx) -> [Node]) {
    let quiet = c.env[SuppressKey.self]
    presentSheet(c, on ? AnyHashable(1) : nil, nil, close) { c in
        var i = c
        i.env[ButtonStyleKey.self] = nil
        i.env[ButtonKey.self] = .bordered
        i.env[FormKey.self] = false
        var fields: [Node] = [], buttons: [ButtonNode] = []
        func walk(_ n: Node) {
            if let b = n as? ButtonNode { buttons.append(b) } else if n is FieldNode { fields.append(n) } else { for p in n.parts { walk(p) } }
        }
        for n in actions(i.child("a")) { walk(n) }
        if buttons.isEmpty { buttons = [ButtonNode(build(Text(verbatim: "OK"), i)[0], .bordered, true, c.path + "/ok") {}] }
        let cancel = c.host.alertRoles
        let order = buttons.filter { cancel[$0.id] != 2 } + buttons.filter { cancel[$0.id] == 2 }
        var rows: [Node] = []
        for (k, b) in order.enumerated() {
            var white = b.child
            if k == 0 { var w = i; w.env.foregroundColor = Color.white; white = build(Text(verbatim: SwiftUI.title(b.child).0), w)[0] }
            let act: () -> Void = { close(); b.action() }
            let n = ButtonNode(FlexNode(white, (nil, nil, .infinity), (nil, nil, nil), .center), k == 0 ? .prominent : .bordered, b.enabled, b.id, size: .large, act)
            rows.append(k == 0 ? ShortcutNode(n, KeyboardShortcut(.return, modifiers: []), act) : cancel[b.id] == 2 ? ShortcutNode(n, KeyboardShortcut(.escape, modifiers: []), act) : n)
        }
        var head = i
        head.env.font = Font.headline
        head.env.multilineTextAlignment = .center
        i.env.multilineTextAlignment = .center
        i.env.font = Font.subheadline
        let pair = rows.count == 2 ? [StackNode([rows[1], rows[0]], false, 0.5, 8)] as [Node] : rows
        let toggle = quiet.map { build(Toggle(isOn: $0) { Text(verbatim: "Nicht mehr fragen") }, i.child("q")) } ?? []
        let all = build(Text(verbatim: title), head.child("t")) + message(i.child("m")) + fields + toggle + [FrameNode(SpacerNode(0), nil, 4, .center)] + pair
        return [PadNode(FrameNode(StackNode(all, true, 0.5, 8), 240, nil, .center), 20, 16, 16, 16)]
    }
}
extension View {
    public func alert(isPresented: Binding<Bool>, content: () -> Alert) -> some View {
        let a = isPresented.wrappedValue ? content() : nil
        return modifier(LocalModifier(wrapper: { n, c in if let a = a { c.host.present(a, c.path) { isPresented.wrappedValue = false } }; return n }))
    }
    public func alert<Item: Identifiable>(item: Binding<Item?>, content: (Item) -> Alert) -> some View {
        let a = item.wrappedValue.map(content)
        return modifier(LocalModifier(wrapper: { n, c in if let a = a { c.host.present(a, c.path) { item.wrappedValue = nil } }; return n }))
    }
    func asking<A: View, M: View>(_ t: Text, _ on: Binding<Bool>, _ a: A?, _ m: M?) -> some View {
        modifier(LocalModifier(wrapper: { n, c in presentAlert(c, on.wrappedValue && a != nil, t.string, { on.wrappedValue = false }, { c in a.map { build($0, c) } ?? [] }, { c in m.map { build($0, c) } ?? [] }); return n }))
    }
    public func alert<A: View>(_ titleKey: LocalizedStringKey, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A) -> some View { asking(Text(titleKey), isPresented, actions(), EmptyView()) }
    @_disfavoredOverload public func alert<S: StringProtocol, A: View>(_ title: S, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A) -> some View { asking(Text(title), isPresented, actions(), EmptyView()) }
    public func alert<A: View>(_ title: Text, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A) -> some View { asking(title, isPresented, actions(), EmptyView()) }
    public func alert<A: View, M: View>(_ titleKey: LocalizedStringKey, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { asking(Text(titleKey), isPresented, actions(), message()) }
    @_disfavoredOverload public func alert<S: StringProtocol, A: View, M: View>(_ title: S, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { asking(Text(title), isPresented, actions(), message()) }
    public func alert<A: View, M: View>(_ title: Text, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { asking(title, isPresented, actions(), message()) }
    public func alert<A: View, M: View, T>(_ titleKey: LocalizedStringKey, isPresented: Binding<Bool>, presenting data: T?, @ViewBuilder actions: (T) -> A, @ViewBuilder message: (T) -> M) -> some View { asking(Text(titleKey), isPresented, data.map(actions), data.map(message)) }
    public func alert<A: View, M: View, T>(_ title: Text, isPresented: Binding<Bool>, presenting data: T?, @ViewBuilder actions: (T) -> A, @ViewBuilder message: (T) -> M) -> some View { asking(title, isPresented, data.map(actions), data.map(message)) }
    public func alert<A: View, T>(_ titleKey: LocalizedStringKey, isPresented: Binding<Bool>, presenting data: T?, @ViewBuilder actions: (T) -> A) -> some View { asking(Text(titleKey), isPresented, data.map(actions), EmptyView()) }
    public func alert<E: LocalizedError, A: View>(isPresented: Binding<Bool>, error: E?, @ViewBuilder actions: () -> A) -> some View { asking(Text(verbatim: error?.errorDescription ?? "Fehler"), isPresented, actions(), error?.recoverySuggestion.map { Text(verbatim: $0) }) }
    public func alert<E: LocalizedError, A: View, M: View>(isPresented: Binding<Bool>, error: E?, @ViewBuilder actions: (E) -> A, @ViewBuilder message: (E) -> M) -> some View { asking(Text(verbatim: error?.errorDescription ?? "Fehler"), isPresented, error.map(actions), error.map(message)) }
    public func confirmationDialog<A: View>(_ titleKey: LocalizedStringKey, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A) -> some View { asking(Text(titleKey), isPresented, actions(), EmptyView()) }
    @_disfavoredOverload public func confirmationDialog<S: StringProtocol, A: View>(_ title: S, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A) -> some View { asking(Text(title), isPresented, actions(), EmptyView()) }
    public func confirmationDialog<A: View, M: View>(_ titleKey: LocalizedStringKey, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { asking(Text(titleKey), isPresented, actions(), message()) }
    @_disfavoredOverload public func confirmationDialog<S: StringProtocol, A: View, M: View>(_ title: S, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { asking(Text(title), isPresented, actions(), message()) }
    public func dialogSuppressionToggle(isSuppressed: Binding<Bool>) -> some View { modifier(LocalModifier(change: { $0[SuppressKey.self] = isSuppressed })) }
    public func dialogSuppressionToggle(_ titleKey: LocalizedStringKey, isSuppressed: Binding<Bool>) -> some View { dialogSuppressionToggle(isSuppressed: isSuppressed) }
    public func dialogIcon(_ icon: Image?) -> some View { modifier(LocalModifier()) }
    public func dialogSeverity(_ severity: DialogSeverity) -> some View { modifier(LocalModifier()) }
}
public struct DialogSeverity: Equatable, Sendable { var n = 0; public static let automatic = Self(), critical = Self(n: 1), standard = Self(n: 2) }

// MARK: files

struct FolderKey: EnvironmentKey { static var defaultValue: URL? { nil } }
final class Asking { var now = false }
func presentPanel(_ c: Ctx, _ on: Binding<Bool>, _ run: @escaping () -> Void) {
    let a = c.host.holder(c.path + "/panel") { Asking() }
    guard on.wrappedValue, !a.now else { return }
    a.now = true
    c.host.after.append { onMain { run(); a.now = false } }
}
func wanted(_ p: NSOpenPanel, _ types: [UTType], _ many: Bool, _ dir: URL?) {
    let folders = types.contains { $0.identifier == "public.folder" || $0.identifier == "public.directory" }
    let names = types.compactMap { $0.preferredFilenameExtension }
    p.canChooseDirectories = folders
    p.canChooseFiles = !folders || types.count > 1
    p.allowsMultipleSelection = many
    if !names.isEmpty, names.count == types.count { p.only(names) }
    if let d = dir { p.start(d) }
}
public struct FileDocumentReadConfiguration {
    public typealias ReadConfiguration = FileDocumentReadConfiguration
    public let contentType: UTType
    public let file: FileWrapper
}
public struct FileDocumentWriteConfiguration {
    public let contentType: UTType
    public let existingFile: FileWrapper?
}
public protocol FileDocument {
    static var readableContentTypes: [UTType] { get }
    static var writableContentTypes: [UTType] { get }
    init(configuration: ReadConfiguration) throws
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper
    typealias ReadConfiguration = FileDocumentReadConfiguration
    typealias WriteConfiguration = FileDocumentWriteConfiguration
}
extension FileDocument { public static var writableContentTypes: [UTType] { readableContentTypes } }
extension View {
    public func fileImporter(isPresented: Binding<Bool>, allowedContentTypes: [UTType], onCompletion: @escaping (Result<URL, Error>) -> Void) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            presentPanel(c, isPresented) { [d = c.env[FolderKey.self]] in
                let p = NSOpenPanel.wmOpen()
                wanted(p, allowedContentTypes, false, d)
                let ok = p.runModal() == 1
                isPresented.wrappedValue = false
                if ok, let u = p.chosen { onCompletion(.success(u)) }
            }
            return n
        }))
    }
    public func fileImporter(isPresented: Binding<Bool>, allowedContentTypes: [UTType], allowsMultipleSelection: Bool, onCompletion: @escaping (Result<[URL], Error>) -> Void) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            presentPanel(c, isPresented) { [d = c.env[FolderKey.self]] in
                let p = NSOpenPanel.wmOpen()
                wanted(p, allowedContentTypes, allowsMultipleSelection, d)
                let ok = p.runModal() == 1
                isPresented.wrappedValue = false
                if ok { onCompletion(.success(p.all)) }
            }
            return n
        }))
    }
    public func fileExporter<D: FileDocument>(isPresented: Binding<Bool>, document: D?, contentType: UTType, defaultFilename: String? = nil, onCompletion: @escaping (Result<URL, Error>) -> Void) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            presentPanel(c, isPresented) { [d = c.env[FolderKey.self]] in
                let p = NSSavePanel.wmSave()
                if let f = defaultFilename { p.nameFieldStringValue = ns(f) }
                if let e = contentType.preferredFilenameExtension { p.only([e]) }
                if let d = d { p.start(d) }
                let ok = p.runModal() == 1
                isPresented.wrappedValue = false
                guard ok, let u = p.chosen, let doc = document else { return }
                do {
                    let w = try doc.fileWrapper(configuration: FileDocumentWriteConfiguration(contentType: contentType, existingFile: nil))
                    try w.wmWrite(to: u as NSURL, options: 1, original: nil)
                    onCompletion(.success(u))
                } catch { onCompletion(.failure(error)) }
            }
            return n
        }))
    }
    public func fileDialogDefaultDirectory(_ defaultDirectory: URL?) -> some View { modifier(LocalModifier(change: { $0[FolderKey.self] = defaultDirectory })) }
}

// MARK: drag and drop (not connected to Windows yet)

public enum DropOperation: Hashable, Sendable { case cancel, forbidden, copy, move, delete, alias }
public struct DropProposal { public let operation: DropOperation; public init(operation: DropOperation) { self.operation = operation } }
public struct DropInfo {
    var at: CGPoint
    public var location: CGPoint { at }
    public func hasItemsConforming(to contentTypes: [UTType]) -> Bool { false }
    public func itemProviders(for contentTypes: [UTType]) -> [NSItemProvider] { [] }
}
public protocol DropDelegate {
    func validateDrop(info: DropInfo) -> Bool
    func performDrop(info: DropInfo) -> Bool
    func dropEntered(info: DropInfo)
    func dropUpdated(info: DropInfo) -> DropProposal?
    func dropExited(info: DropInfo)
}
extension DropDelegate {
    public func validateDrop(info: DropInfo) -> Bool { true }
    public func dropEntered(info: DropInfo) {}
    public func dropUpdated(info: DropInfo) -> DropProposal? { nil }
    public func dropExited(info: DropInfo) {}
}
public struct DragConfiguration {
    public struct OperationsWithinApp { public init(allowCopy: Bool = true, allowMove: Bool = false, allowDelete: Bool = false) {} }
    public struct OperationsOutsideApp { public init(allowCopy: Bool = true, allowMove: Bool = false, allowDelete: Bool = false) {} }
    public init(operationsWithinApp: OperationsWithinApp = .init(), operationsOutsideApp: OperationsOutsideApp = .init()) {}
}
public struct DragSession {
    public enum Phase: Hashable { case initial, active, ended(DropOperation), dataTransferCompleted }
    public var phase: Phase
}
public struct DropSession {
    public enum Phase: Hashable { case entering, active, exiting, ended(DropOperation), dataTransferCompleted }
    public var phase: Phase, location: CGPoint, size: CGSize
}
extension View {
    public func onDrag(_ data: @escaping () -> NSItemProvider) -> some View { modifier(LocalModifier()) }
    public func onDrag<V: View>(_ data: @escaping () -> NSItemProvider, @ViewBuilder preview: () -> V) -> some View { modifier(LocalModifier()) }
    public func onDrop(of supportedContentTypes: [UTType], isTargeted: Binding<Bool>?, perform action: @escaping ([NSItemProvider]) -> Bool) -> some View { modifier(LocalModifier()) }
    public func onDrop(of supportedContentTypes: [UTType], isTargeted: Binding<Bool>?, perform action: @escaping ([NSItemProvider], CGPoint) -> Bool) -> some View { modifier(LocalModifier()) }
    public func onDrop(of supportedContentTypes: [UTType], delegate: DropDelegate) -> some View { modifier(LocalModifier()) }
    public func dragConfiguration(_ configuration: DragConfiguration) -> some View { modifier(LocalModifier()) }
    public func onDragSessionUpdated(_ onUpdate: @escaping (DragSession) -> Void) -> some View { modifier(LocalModifier()) }
    public func onDropSessionUpdated(_ onUpdate: @escaping (DropSession) -> Void) -> some View { modifier(LocalModifier()) }
}

// MARK: accessibility

public struct AccessibilityTraits: SetAlgebra, Sendable {
    var bits: UInt64 = 0
    public init() {}
    init(_ n: UInt64) { bits = 1 << n }
    public static let isButton = Self(0), isHeader = Self(1), isSelected = Self(2), isLink = Self(3), isSearchField = Self(4), isImage = Self(5), playsSound = Self(6), isKeyboardKey = Self(7), isStaticText = Self(8), isSummaryElement = Self(9), updatesFrequently = Self(10), startsMediaSession = Self(11), allowsDirectInteraction = Self(12), causesPageTurn = Self(13), isModal = Self(14), isToggle = Self(15)
    public typealias Element = AccessibilityTraits
    public typealias ArrayLiteralElement = AccessibilityTraits
    public func union(_ o: Self) -> Self { var s = self; s.bits |= o.bits; return s }
    public func intersection(_ o: Self) -> Self { var s = self; s.bits &= o.bits; return s }
    public func symmetricDifference(_ o: Self) -> Self { var s = self; s.bits ^= o.bits; return s }
    public func contains(_ m: Self) -> Bool { bits & m.bits == m.bits }
    public mutating func insert(_ m: __owned Self) -> (inserted: Bool, memberAfterInsert: Self) { let n = !contains(m); bits |= m.bits; return (n, m) }
    public mutating func remove(_ m: Self) -> Self? { let h = contains(m); bits &= ~m.bits; return h ? m : nil }
    public mutating func update(with m: __owned Self) -> Self? { let h = contains(m); bits |= m.bits; return h ? m : nil }
    public mutating func formUnion(_ o: __owned Self) { bits |= o.bits }
    public mutating func formIntersection(_ o: Self) { bits &= o.bits }
    public mutating func formSymmetricDifference(_ o: __owned Self) { bits ^= o.bits }
    public static func == (a: Self, b: Self) -> Bool { a.bits == b.bits }
}
public struct AccessibilityActionKind: Equatable, Sendable { var n: Int; public static let `default` = Self(n: 0), escape = Self(n: 1), magicTap = Self(n: 2), delete = Self(n: 3), showMenu = Self(n: 4); public init(named name: Text) { n = 9 }; init(n: Int) { self.n = n } }
public struct AccessibilityChildBehavior: Hashable, Sendable { var n: Int; public static let ignore = Self(n: 0), contain = Self(n: 1), combine = Self(n: 2) }
public enum AccessibilityAdjustmentDirection: Sendable { case increment, decrement }
public struct AccessibilityAttachmentModifier: ViewModifier, PrimitiveModifier { public typealias Body = Never; init() {} }
public typealias _Spoken<V> = ModifiedContent<V, AccessibilityAttachmentModifier>
extension View {
    var spoken: ModifiedContent<Self, AccessibilityAttachmentModifier> { .init(content: self, modifier: .init()) }
    public func accessibilityElement(children: AccessibilityChildBehavior = .ignore) -> some View { modifier(LocalModifier()) }
    public func accessibilityLabel(_ label: Text) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityLabel(_ labelKey: LocalizedStringKey) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    @_disfavoredOverload public func accessibilityLabel<S: StringProtocol>(_ label: S) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityValue(_ value: Text) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityValue(_ valueKey: LocalizedStringKey) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    @_disfavoredOverload public func accessibilityValue<S: StringProtocol>(_ value: S) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityHint(_ hint: Text) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityHint(_ hintKey: LocalizedStringKey) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    @_disfavoredOverload public func accessibilityHint<S: StringProtocol>(_ hint: S) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityHidden(_ hidden: Bool) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibility(hidden: Bool) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibility(label: Text) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityIdentifier(_ identifier: String) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityAddTraits(_ traits: AccessibilityTraits) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityRemoveTraits(_ traits: AccessibilityTraits) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilitySortPriority(_ sortPriority: Double) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityInputLabels(_ inputLabels: [Text]) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityAction(_ actionKind: AccessibilityActionKind = .default, _ handler: @escaping () -> Void) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityAction(named name: Text, _ handler: @escaping () -> Void) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityAction(named nameKey: LocalizedStringKey, _ handler: @escaping () -> Void) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    @_disfavoredOverload public func accessibilityAction<S: StringProtocol>(named name: S, _ handler: @escaping () -> Void) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityAdjustableAction(_ handler: @escaping (AccessibilityAdjustmentDirection) -> Void) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityRepresentation<V: View>(@ViewBuilder representation: () -> V) -> some View { modifier(LocalModifier()) }
    public func accessibilityChildren<V: View>(@ViewBuilder children: () -> V) -> some View { modifier(LocalModifier()) }
}
extension ModifiedContent where Modifier == AccessibilityAttachmentModifier {
    public func accessibilityLabel(_ label: Text) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityLabel(_ labelKey: LocalizedStringKey) -> ModifiedContent<Content, Modifier> { self }
    @_disfavoredOverload public func accessibilityLabel<S: StringProtocol>(_ label: S) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityValue(_ value: Text) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityValue(_ valueKey: LocalizedStringKey) -> ModifiedContent<Content, Modifier> { self }
    @_disfavoredOverload public func accessibilityValue<S: StringProtocol>(_ value: S) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityHint(_ hint: Text) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityHint(_ hintKey: LocalizedStringKey) -> ModifiedContent<Content, Modifier> { self }
    @_disfavoredOverload public func accessibilityHint<S: StringProtocol>(_ hint: S) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityHidden(_ hidden: Bool) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityIdentifier(_ identifier: String) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityAddTraits(_ traits: AccessibilityTraits) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityRemoveTraits(_ traits: AccessibilityTraits) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityAction(_ actionKind: AccessibilityActionKind = .default, _ handler: @escaping () -> Void) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityAction(named name: Text, _ handler: @escaping () -> Void) -> ModifiedContent<Content, Modifier> { self }
    public func accessibilityAction(named nameKey: LocalizedStringKey, _ handler: @escaping () -> Void) -> ModifiedContent<Content, Modifier> { self }
}

// MARK: help, feedback

extension View {
    public func help(_ textKey: LocalizedStringKey) -> some View { tip { textKey.text } }
    public func help(_ text: Text) -> some View { tip { text.string } }
    @_disfavoredOverload public func help<S: StringProtocol>(_ text: S) -> some View { let t = String(text); return tip { t } }
    func tip(_ t: @escaping () -> String) -> some View { modifier(LocalModifier(wrapper: { n, c in n.map { HoverNode($0, c.path + "?", t(), nil) } })) }
    public func sensoryFeedback<T: Equatable>(_ feedback: SensoryFeedback, trigger: T) -> some View { modifier(LocalModifier()) }
    public func sensoryFeedback<T: Equatable>(trigger: T, _ feedback: @escaping (T, T) -> SensoryFeedback?) -> some View { modifier(LocalModifier()) }
    public func sensoryFeedback<T: Equatable>(_ feedback: SensoryFeedback, trigger: T, condition: @escaping (T, T) -> Bool) -> some View { modifier(LocalModifier()) }
}
public struct SensoryFeedback: Equatable, Sendable { var n = 0; public static let success = Self(), warning = Self(n: 1), error = Self(n: 2), selection = Self(n: 3), increase = Self(n: 4), decrease = Self(n: 5), start = Self(n: 6), stop = Self(n: 7), alignment = Self(n: 8), levelChange = Self(n: 9), impact = Self(n: 10) }

// MARK: protocols apps conform to without Machdock using them

public struct _TableRowInputs { var dummy = 0 }
public struct _TableRowOutputs { var dummy = 0 }
public struct _TableColumnInputs { var dummy = 0 }
public struct _TableColumnOutputs { var dummy = 0 }
public protocol TableRowContent<TableRowValue> {
    associatedtype TableRowValue: Identifiable = TableRowBody.TableRowValue
    associatedtype TableRowBody: TableRowContent
    var tableRowBody: TableRowBody { get }
    static func _makeRows(content: _GraphValue<Self>, inputs: _TableRowInputs) -> _TableRowOutputs
    static func _tableRowCount(inputs: _TableRowInputs) -> Int?
    static func _containsOutlineSymbol(inputs: _TableRowInputs) -> Bool
}
extension TableRowContent {
    public static func _makeRows(content: _GraphValue<Self>, inputs: _TableRowInputs) -> _TableRowOutputs { _TableRowOutputs() }
    public static func _tableRowCount(inputs: _TableRowInputs) -> Int? { nil }
    public static func _containsOutlineSymbol(inputs: _TableRowInputs) -> Bool { false }
}
extension Never: TableRowContent { public typealias TableRowValue = Never; public typealias TableRowBody = Never; public var tableRowBody: Never { fatalError() } }
public protocol TableColumnContent<TableRowValue, TableColumnSortComparator> {
    associatedtype TableRowValue: Identifiable = TableColumnBody.TableRowValue
    associatedtype TableColumnSortComparator: SortComparator = TableColumnBody.TableColumnSortComparator
    associatedtype TableColumnBody: TableColumnContent
    var tableColumnBody: TableColumnBody { get }
    static func _makeContent(content: _GraphValue<Self>, inputs: _TableColumnInputs) -> _TableColumnOutputs
    static func _tableColumnCount(inputs: _TableColumnInputs) -> Int?
}
extension TableColumnContent {
    public static func _makeContent(content: _GraphValue<Self>, inputs: _TableColumnInputs) -> _TableColumnOutputs { _TableColumnOutputs() }
    public static func _tableColumnCount(inputs: _TableColumnInputs) -> Int? { nil }
}
public struct _AccessibilityRotorEntryInputs { var dummy = 0 }
public struct _AccessibilityRotorEntryOutputs { var dummy = 0 }
public protocol AccessibilityRotorContent {
    associatedtype Body: AccessibilityRotorContent
    var body: Body { get }
    static func _makeEntries(content: _GraphValue<Self>, inputs: _AccessibilityRotorEntryInputs) -> _AccessibilityRotorEntryOutputs
    static func _entryCount(inputs: _AccessibilityRotorEntryInputs) -> Int?
}
extension AccessibilityRotorContent {
    public static func _makeEntries(content: _GraphValue<Self>, inputs: _AccessibilityRotorEntryInputs) -> _AccessibilityRotorEntryOutputs { _AccessibilityRotorEntryOutputs() }
    public static func _entryCount(inputs: _AccessibilityRotorEntryInputs) -> Int? { nil }
}
extension Never: AccessibilityRotorContent {}
public protocol WidgetConfiguration { associatedtype Body: WidgetConfiguration; var body: Body { get } }
extension Never: WidgetConfiguration {}
public protocol Widget { associatedtype Body: WidgetConfiguration; var body: Body { get }; init() }
public struct PreviewModifierContent: View, Primitive { public typealias Body = Never; func nodes(_ c: Ctx) -> [Node] { [] } }
public protocol PreviewModifier {
    associatedtype Context = Void
    static func makeSharedContext() async throws -> Context
    typealias Content = PreviewModifierContent
    associatedtype Body: View
    func body(content: Content, context: Context) -> Body
}
extension PreviewModifier where Context == () { public static func makeSharedContext() async throws {} }

extension View {
    public func popoverCore<Content: View>(isPresented: Binding<Bool>, attachmentAnchor: PopoverAttachmentAnchor, arrowEdges: Edge.Set?, isDetachable: Bool, content: @escaping () -> Content) -> some View {
        let edge: Edge = arrowEdges.map { $0.contains(.bottom) ? .bottom : $0.contains(.leading) ? .leading : $0.contains(.trailing) ? .trailing : .top } ?? .top
        return popover(isPresented: isPresented, attachmentAnchor: attachmentAnchor, arrowEdge: edge, content: content)
    }
}
