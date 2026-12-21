// Tables, outlines, the newer tabs, sharing, dragging and the sizing of sheets.
import Foundation
import FoundationNew
import _Concurrency
import CoreTransferable
import UniformTypeIdentifiers

// MARK: columns

struct ColumnSpec {
    var title: (Ctx) -> [Node], cell: (Any, Ctx) -> [Node]
    var least: Double?, ideal: Double?, most: Double?, align = HorizontalAlignment.leading
    var comparator: Any?
}
protocol ColumnMaker { func columns() -> [ColumnSpec] }
func columnsOf<C: TableColumnContent>(_ c: C) -> [ColumnSpec] {
    if let m = c as? ColumnMaker { return m.columns() }
    return C.TableColumnBody.self == Never.self ? [] : columnsOf(c.tableColumnBody)
}
extension Never: TableColumnContent { public typealias TableColumnSortComparator = Never; public typealias TableColumnBody = Never; public var tableColumnBody: Never { fatalError() } }

public struct TableColumn<RowValue: Identifiable, Sort: SortComparator, Content: View, Label: View>: TableColumnContent, ColumnMaker {
    public typealias TableRowValue = RowValue
    public typealias TableColumnSortComparator = Sort
    public typealias TableColumnBody = Never
    public var tableColumnBody: Never { fatalError() }
    var label: Label, content: (RowValue) -> Content, sort: Sort?, least: CGFloat?, ideal: CGFloat?, most: CGFloat?
    init(_ l: Label, _ s: Sort?, _ c: @escaping (RowValue) -> Content) { label = l; sort = s; content = c }
    public func width(_ width: CGFloat? = nil) -> TableColumn<RowValue, Sort, Content, Label> { var c = self; c.least = width; c.ideal = width; c.most = width; return c }
    public func width(min: CGFloat? = nil, ideal: CGFloat? = nil, max: CGFloat? = nil) -> TableColumn<RowValue, Sort, Content, Label> { var c = self; c.least = min; c.ideal = ideal; c.most = max; return c }
    func columns() -> [ColumnSpec] {
        let l = label, f = content
        return [ColumnSpec(title: { build(l, $0) }, cell: { v, c in (v as? RowValue).map { build(f($0), c) } ?? [] }, least: least?.native, ideal: ideal?.native, most: most?.native, comparator: sort)]
    }
}
extension TableColumn where Sort == Never, Label == Text {
    public init(_ titleKey: LocalizedStringKey, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(Text(titleKey), nil, content) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(Text(title), nil, content) }
    public init(_ text: Text, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(text, nil, content) }
}
extension TableColumn where Sort == Never, Label == Text, Content == Text {
    public init(_ titleKey: LocalizedStringKey, value: KeyPath<RowValue, String>) { self.init(Text(titleKey), nil) { Text(verbatim: $0[keyPath: value]) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, value: KeyPath<RowValue, String>) { self.init(Text(title), nil) { Text(verbatim: $0[keyPath: value]) } }
    public init(_ text: Text, value: KeyPath<RowValue, String>) { self.init(text, nil) { Text(verbatim: $0[keyPath: value]) } }
}
extension TableColumn where RowValue == Sort.Compared, Label == Text {
    public init(_ titleKey: LocalizedStringKey, sortUsing comparator: Sort, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(Text(titleKey), comparator, content) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, sortUsing comparator: Sort, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(Text(title), comparator, content) }
    public init(_ text: Text, sortUsing comparator: Sort, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(text, comparator, content) }
}
extension TableColumn where Sort == KeyPathComparator<RowValue>, Label == Text {
    public init<V: Comparable>(_ titleKey: LocalizedStringKey, value: KeyPath<RowValue, V>, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(Text(titleKey), KeyPathComparator(value), content) }
    @_disfavoredOverload public init<S: StringProtocol, V: Comparable>(_ title: S, value: KeyPath<RowValue, V>, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(Text(title), KeyPathComparator(value), content) }
    public init<V: Comparable>(_ text: Text, value: KeyPath<RowValue, V>, @ViewBuilder content: @escaping (RowValue) -> Content) { self.init(text, KeyPathComparator(value), content) }
    public init<V, C: SortComparator>(_ titleKey: LocalizedStringKey, value: KeyPath<RowValue, V>, comparator: C, @ViewBuilder content: @escaping (RowValue) -> Content) where V == C.Compared { self.init(Text(titleKey), KeyPathComparator(value, comparator: comparator), content) }
    @_disfavoredOverload public init<S: StringProtocol, V, C: SortComparator>(_ title: S, value: KeyPath<RowValue, V>, comparator: C, @ViewBuilder content: @escaping (RowValue) -> Content) where V == C.Compared { self.init(Text(title), KeyPathComparator(value, comparator: comparator), content) }
    public init<V, C: SortComparator>(_ text: Text, value: KeyPath<RowValue, V>, comparator: C, @ViewBuilder content: @escaping (RowValue) -> Content) where V == C.Compared { self.init(text, KeyPathComparator(value, comparator: comparator), content) }
    public init(_ titleKey: LocalizedStringKey, value: KeyPath<RowValue, String>, comparator: String.StandardComparator = .localizedStandard) where Content == Text { self.init(Text(titleKey), KeyPathComparator(value, comparator: comparator)) { Text(verbatim: $0[keyPath: value]) } }
    public init(_ text: Text, value: KeyPath<RowValue, String>, comparator: String.StandardComparator = .localizedStandard) where Content == Text { self.init(text, KeyPathComparator(value, comparator: comparator)) { Text(verbatim: $0[keyPath: value]) } }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, value: KeyPath<RowValue, String>, comparator: String.StandardComparator = .localizedStandard) where Content == Text { self.init(Text(title), KeyPathComparator(value, comparator: comparator)) { Text(verbatim: $0[keyPath: value]) } }
}
@frozen public struct TupleTableColumnContent<RowValue: Identifiable, Sort: SortComparator, T>: TableColumnContent, ColumnMaker {
    public typealias TableRowValue = RowValue
    public typealias TableColumnSortComparator = Sort
    public typealias TableColumnBody = Never
    public var value: T
    @inlinable public init(_ value: T) { self.value = value }
    public var tableColumnBody: Never { fatalError() }
    func columns() -> [ColumnSpec] {
        func go<C: TableColumnContent>(_ c: C) -> [ColumnSpec] { columnsOf(c) }
        return Mirror(reflecting: value).children.flatMap { c -> [ColumnSpec] in if let v = c.value as? any TableColumnContent { return go(v) }; return [] }
    }
}
extension Optional: TableColumnContent where Wrapped: TableColumnContent {
    public typealias TableRowValue = Wrapped.TableRowValue
    public typealias TableColumnSortComparator = Wrapped.TableColumnSortComparator
    public typealias TableColumnBody = Never
    public var tableColumnBody: Never { fatalError() }
}
extension Optional: ColumnMaker where Wrapped: TableColumnContent { func columns() -> [ColumnSpec] { self.map { columnsOf($0) } ?? [] } }
@resultBuilder public struct TableColumnBuilder<RowValue: Identifiable, Sort: SortComparator> {
    @_alwaysEmitIntoClient public static func buildExpression<Content, Label>(_ column: TableColumn<RowValue, Sort, Content, Label>) -> TableColumn<RowValue, Sort, Content, Label> { column }
    @_alwaysEmitIntoClient public static func buildExpression<C: TableColumnContent>(_ column: C) -> C where C.TableRowValue == RowValue { column }
    @_alwaysEmitIntoClient public static func buildBlock<C: TableColumnContent>(_ column: C) -> C where C.TableRowValue == RowValue { column }
    @_alwaysEmitIntoClient public static func buildBlock<C0: TableColumnContent, C1: TableColumnContent>(_ c0: C0, _ c1: C1) -> TupleTableColumnContent<RowValue, Sort, (C0, C1)> { .init((c0, c1)) }
}
public struct TableColumnAlignment: Hashable, Sendable {
    var n = 0
    public static var automatic: TableColumnAlignment { .init() }
    public static var leading: TableColumnAlignment { .init(n: 1) }
    public static var center: TableColumnAlignment { .init(n: 2) }
    public static var trailing: TableColumnAlignment { .init(n: 3) }
    public static var numeric: TableColumnAlignment { .init(n: 3) }
    public static func numeric(_ numberingSystem: Locale) -> TableColumnAlignment { .init(n: 3) }
}
struct ChangedColumns<Base: TableColumnContent>: TableColumnContent, ColumnMaker {
    typealias TableRowValue = Base.TableRowValue
    typealias TableColumnSortComparator = Base.TableColumnSortComparator
    typealias TableColumnBody = Never
    let base: Base, change: (inout ColumnSpec) -> Void
    var tableColumnBody: Never { fatalError() }
    func columns() -> [ColumnSpec] { columnsOf(base).map { var c = $0; change(&c); return c } }
}
extension TableColumnContent {
    public func alignment(_ alignment: TableColumnAlignment) -> some TableColumnContent<TableRowValue, TableColumnSortComparator> { ChangedColumns(base: self) { $0.align = alignment.n == 2 ? .center : alignment.n == 3 ? .trailing : .leading } }
    public func defaultVisibility(_ visibility: Visibility) -> some TableColumnContent<TableRowValue, TableColumnSortComparator> { ChangedColumns(base: self) { _ in } }
    public func customizationID(_ id: String) -> some TableColumnContent<TableRowValue, TableColumnSortComparator> { ChangedColumns(base: self) { _ in } }
    public func disabledCustomizationBehavior(_ behavior: TableColumnCustomizationBehavior) -> some TableColumnContent<TableRowValue, TableColumnSortComparator> { ChangedColumns(base: self) { _ in } }
}
public struct TableColumnCustomizationBehavior: SetAlgebra, Sendable, OptionSet { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static var all: Self { .init(rawValue: 7) }; public static var reorder: Self { .init(rawValue: 1) }; public static var resize: Self { .init(rawValue: 2) }; public static var visibility: Self { .init(rawValue: 4) } }

// MARK: rows

enum RowSpec { case row(Any, AnyHashable, depth: Int, open: Binding<Bool>?), header((Ctx) -> [Node]) }
protocol RowMaker { func rows(_ c: Ctx) -> [RowSpec] }
func rowsOf<R: TableRowContent>(_ r: R, _ c: Ctx) -> [RowSpec] {
    if let m = r as? RowMaker { return m.rows(c) }
    return R.TableRowBody.self == Never.self ? [] : rowsOf(r.tableRowBody, c)
}
extension TableRowContent where TableRowBody == Never { public var tableRowBody: Never { fatalError() } }
public struct TableRow<Value: Identifiable>: TableRowContent, RowMaker {
    public typealias TableRowValue = Value
    public typealias TableRowBody = Never
    let value: Value
    public init(_ value: Value) { self.value = value }
    func rows(_ c: Ctx) -> [RowSpec] { [.row(value, AnyHashable(value.id), depth: 0, open: nil)] }
}
public struct EmptyTableRowContent<Value: Identifiable>: TableRowContent, RowMaker {
    public typealias TableRowValue = Value
    public typealias TableRowBody = Never
    var dummy = 0
    func rows(_ c: Ctx) -> [RowSpec] { [] }
}
public struct TableHeaderRowContent<Value: Identifiable, Content: View>: TableRowContent, RowMaker {
    public typealias TableRowValue = Value
    public typealias TableRowBody = Never
    let content: Content
    func rows(_ c: Ctx) -> [RowSpec] { let v = content; return [.header { build(v, $0) }] }
}
public struct TableForEachContent<Data: RandomAccessCollection>: TableRowContent, RowMaker where Data.Element: Identifiable {
    public typealias TableRowValue = Data.Element
    public typealias TableRowBody = Never
    let data: Data
    func rows(_ c: Ctx) -> [RowSpec] { data.map { .row($0, AnyHashable($0.id), depth: 0, open: nil) } }
}
@frozen public struct TupleTableRowContent<Value: Identifiable, T>: TableRowContent, RowMaker {
    public typealias TableRowValue = Value
    public typealias TableRowBody = Never
    public var value: T
    @inlinable public init(_ value: T) { self.value = value }
    func rows(_ c: Ctx) -> [RowSpec] {
        var n = 0
        func go<R: TableRowContent>(_ r: R) -> [RowSpec] { n += 1; return rowsOf(r, c.child("\(n)")) }
        return Mirror(reflecting: value).children.flatMap { x -> [RowSpec] in if let v = x.value as? any TableRowContent { return go(v) }; return [] }
    }
}
extension Optional: TableRowContent where Wrapped: TableRowContent { public typealias TableRowValue = Wrapped.TableRowValue; public typealias TableRowBody = Never }
extension Optional: RowMaker where Wrapped: TableRowContent { func rows(_ c: Ctx) -> [RowSpec] { self.map { rowsOf($0, c) } ?? [] } }
extension Group: TableRowContent where Content: TableRowContent { public typealias TableRowValue = Content.TableRowValue; public typealias TableRowBody = Never }
extension Group: RowMaker where Content: TableRowContent { func rows(_ c: Ctx) -> [RowSpec] { rowsOf(content, c) } }
@resultBuilder public struct TableRowBuilder<Value: Identifiable> {
    @_alwaysEmitIntoClient public static func buildExpression<C: TableRowContent>(_ content: C) -> C where C.TableRowValue == Value { content }
    @_alwaysEmitIntoClient public static func buildBlock<C: TableRowContent>(_ content: C) -> C where C.TableRowValue == Value { content }
    @_alwaysEmitIntoClient public static func buildBlock<C0: TableRowContent, C1: TableRowContent>(_ c0: C0, _ c1: C1) -> TupleTableRowContent<Value, (C0, C1)> { .init((c0, c1)) }
}
public protocol DynamicTableRowContent: TableRowContent { associatedtype Data: Collection; var data: Data { get } }
extension ForEach: TableRowContent where Content: TableRowContent {
    public typealias TableRowValue = Content.TableRowValue
    public typealias TableRowBody = Never
    public init<V>(_ data: Data, id: KeyPath<Data.Element, ID>, @TableRowBuilder<V> content: @escaping (Data.Element) -> Content) where V == Content.TableRowValue { self.init(data, { $0[keyPath: id] }, content) }
    public init<V>(_ data: Data, @TableRowBuilder<V> content: @escaping (Data.Element) -> Content) where V == Content.TableRowValue, ID == Data.Element.ID, Data.Element: Identifiable { self.init(data, { $0.id }, content) }
    public init<V>(_ data: Data) where Content == TableRow<V>, V == Data.Element, ID == V.ID, Data.Element: Identifiable { self.init(data, { $0.id }, { TableRow($0) }) }
}
extension ForEach: DynamicTableRowContent where Content: TableRowContent {}
extension ForEach: RowMaker where Content: TableRowContent { func rows(_ c: Ctx) -> [RowSpec] { data.flatMap { e in rowsOf(content(e), c.child("#\(id(e))")) } } }
extension Section: TableRowContent where Parent: TableRowContent, Content: TableRowContent, Footer: TableRowContent {
    public typealias TableRowValue = Content.TableRowValue
    public typealias TableRowBody = Never
    public init<V, H: View>(@TableRowBuilder<V> content: () -> Content, @ViewBuilder header: () -> H) where Parent == TableHeaderRowContent<V, H>, Footer == EmptyTableRowContent<V>, V == Content.TableRowValue { self.init(header: TableHeaderRowContent(content: header()), content: content(), footer: EmptyTableRowContent()) }
    @_disfavoredOverload public init<V, S: StringProtocol>(_ title: S, @TableRowBuilder<V> content: () -> Content) where Parent == TableHeaderRowContent<V, Text>, Footer == EmptyTableRowContent<V>, V == Content.TableRowValue { self.init(header: TableHeaderRowContent(content: Text(title)), content: content(), footer: EmptyTableRowContent()) }
    public init<V>(_ titleKey: LocalizedStringKey, @TableRowBuilder<V> content: () -> Content) where Parent == TableHeaderRowContent<V, Text>, Footer == EmptyTableRowContent<V>, V == Content.TableRowValue { self.init(header: TableHeaderRowContent(content: Text(titleKey)), content: content(), footer: EmptyTableRowContent()) }
}
extension Section: RowMaker where Parent: TableRowContent, Content: TableRowContent, Footer: TableRowContent {
    func rows(_ c: Ctx) -> [RowSpec] { rowsOf(header, c.child("h")) + rowsOf(content, c.child("c")) + rowsOf(footer, c.child("f")) }
}
public protocol _TableRowContentModifier {}
public struct OnInsertTableRowModifier: _TableRowContentModifier { var dummy = 0 }
struct PlainRowModifier: _TableRowContentModifier {}
extension ModifiedContent: TableRowContent where Content: TableRowContent, Modifier: _TableRowContentModifier { public typealias TableRowValue = Content.TableRowValue; public typealias TableRowBody = Never }
extension ModifiedContent: RowMaker where Content: TableRowContent, Modifier: _TableRowContentModifier { func rows(_ c: Ctx) -> [RowSpec] { rowsOf(content, c) } }
extension ModifiedContent: DynamicTableRowContent where Content: DynamicTableRowContent, Modifier: _TableRowContentModifier { public var data: Content.Data { content.data } }
extension DynamicTableRowContent { public func dropDestination<T: Transferable>(for payloadType: T.Type = T.self, action: @escaping (Int, [T]) -> Void) -> ModifiedContent<Self, OnInsertTableRowModifier> { .init(content: self, modifier: .init()) } }
extension TableRowContent {
    public func draggable<T: Transferable>(_ payload: @autoclosure @escaping () -> T) -> some TableRowContent<TableRowValue> { ModifiedContent(content: self, modifier: PlainRowModifier()) }
    public func itemProvider(_ action: (() -> NSItemProvider?)?) -> some TableRowContent<TableRowValue> { ModifiedContent(content: self, modifier: PlainRowModifier()) }
    public func contextMenu<M: View>(@ViewBuilder menuItems: () -> M) -> some TableRowContent<TableRowValue> { ModifiedContent(content: self, modifier: PlainRowModifier()) }
}

// MARK: outlines

public struct OutlineGroup<Data: RandomAccessCollection, ID: Hashable, Parent, Leaf, Subgroup> {
    let data: Data, id: (Data.Element) -> ID, kids: (Data.Element) -> Data?, leaf: (Data.Element) -> Leaf
}
extension OutlineGroup: TableRowContent where ID == Data.Element.ID, Parent: TableRowContent, Parent == Leaf, Leaf == Subgroup, Data.Element == Parent.TableRowValue {
    public typealias TableRowValue = Data.Element
    public typealias TableRowBody = Never
    public init<V>(_ data: Data, children: KeyPath<V, Data?>) where ID == V.ID, Parent == TableRow<V>, Leaf == TableRow<V>, Subgroup == TableRow<V>, V == Data.Element { self.init(data: data, id: { $0.id }, kids: { $0[keyPath: children] }, leaf: { TableRow($0) }) }
}
extension OutlineGroup: RowMaker where ID == Data.Element.ID, Parent: TableRowContent, Parent == Leaf, Leaf == Subgroup, Data.Element == Parent.TableRowValue {
    func rows(_ c: Ctx) -> [RowSpec] {
        func go(_ d: Data, _ depth: Int) -> [RowSpec] {
            d.flatMap { e -> [RowSpec] in
                let key = AnyHashable(e.id)
                guard let k = kids(e) else { return [.row(e, key, depth: depth, open: nil)] }
                let l = c.host.state(c.path + "/open\(key)") { Stored(false, c.host) }
                return [.row(e, key, depth: depth, open: Binding(location: l, value: l.get()))] + (l.get() ? go(k, depth + 1) : [])
            }
        }
        return go(data, 0)
    }
}
public struct OutlineSubgroupChildren: View, Primitive {
    let s: Slot
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] { s.f(c.child("sub")) }
}
extension OutlineGroup: View where Parent: View, Leaf: View, Subgroup: View { public typealias Body = Never }
extension OutlineGroup: Primitive where Parent: View, Leaf: View, Subgroup: View {
    func nodes(_ c: Ctx) -> [Node] {
        data.flatMap { e -> [Node] in
            let i = id(e), l = leaf(e)
            guard let k = kids(e) else { return build(l, c.child("#\(i)")).map { $0.with(ElementKey.self, AnyHashable(i)) } }
            let sub = OutlineGroup(data: k, id: id, kids: kids, leaf: leaf)
            return build(DisclosureGroup(content: { sub }, label: { l }), c.child("#\(i)")).map { $0.with(ElementKey.self, AnyHashable(i)) }
        }
    }
}
extension OutlineGroup where ID == Data.Element.ID, Parent: View, Parent == Leaf, Subgroup == DisclosureGroup<Parent, OutlineSubgroupChildren>, Data.Element: Identifiable {
    public init<V>(_ root: V, children: KeyPath<V, Data?>, @ViewBuilder content: @escaping (V) -> Leaf) where ID == V.ID, V == Data.Element, V: Identifiable, Data: RangeReplaceableCollection { self.init(data: Data([root]), id: { $0.id }, kids: { $0[keyPath: children] }, leaf: content) }
    public init<V>(_ data: Data, children: KeyPath<V, Data?>, @ViewBuilder content: @escaping (V) -> Leaf) where ID == V.ID, V == Data.Element, V: Identifiable { self.init(data: data, id: { $0.id }, kids: { $0[keyPath: children] }, leaf: content) }
}

// MARK: the table

public protocol TableStyle { associatedtype Body: View; @ViewBuilder func makeBody(configuration: Configuration) -> Body; typealias Configuration = TableStyleConfiguration }
public struct TableStyleConfiguration { var dummy = 0 }
public struct AutomaticTableStyle: TableStyle { public init() {}; public func makeBody(configuration: Configuration) -> some View { EmptyView() } }
public struct InsetTableStyle: TableStyle { public init() {}; public init(alternatesRowBackgrounds: Bool) {}; public func makeBody(configuration: Configuration) -> some View { EmptyView() } }
public struct BorderedTableStyle: TableStyle { public init() {}; public init(alternatesRowBackgrounds: Bool) {}; public func makeBody(configuration: Configuration) -> some View { EmptyView() } }
extension TableStyle where Self == AutomaticTableStyle { public static var automatic: AutomaticTableStyle { .init() } }
extension TableStyle where Self == InsetTableStyle { public static var inset: InsetTableStyle { .init() } }
extension TableStyle where Self == BorderedTableStyle { public static var bordered: BorderedTableStyle { .init() }; public static func bordered(alternatesRowBackgrounds: Bool) -> BorderedTableStyle { .init() } }
struct TableLookKey: EnvironmentKey { static var defaultValue: (frame: Bool, head: Bool) { (false, true) } }
extension View {
    public func tableStyle<S: TableStyle>(_ style: S) -> some View { let f = style is BorderedTableStyle; return modifier(LocalModifier(change: { $0[TableLookKey.self].frame = f })) }
    public func tableColumnHeaders(_ visibility: Visibility) -> some View { modifier(LocalModifier(change: { $0[TableLookKey.self].head = visibility != .hidden })) }
}

public struct Table<Value, Rows, Columns>: View, Primitive where Value == Rows.TableRowValue, Rows: TableRowContent, Columns: TableColumnContent, Rows.TableRowValue == Columns.TableRowValue {
    var rows: Rows, columns: Columns, selector: Selector?, sorting: Binding<[Any]>?
    init(_ r: Rows, _ c: Columns, _ s: Selector? = nil, _ o: Binding<[Any]>? = nil) { rows = r; columns = c; selector = s; sorting = o }
    static func many(_ b: Binding<Set<Value.ID>>) -> Selector? { List<Value.ID, EmptyView>.many(b) }
    static func one(_ b: Binding<Value.ID?>) -> Selector? { List<Value.ID, EmptyView>.one(b) }
    static func order<S: SortComparator>(_ b: Binding<[S]>) -> Binding<[Any]> { Binding(get: { b.wrappedValue }, set: { b.wrappedValue = $0.compactMap { $0 as? S } }) }
    public init(@TableColumnBuilder<Value, Never> columns: () -> Columns, @TableRowBuilder<Value> rows: () -> Rows) { self.init(rows(), columns()) }
    public init(selection: Binding<Value.ID?>, @TableColumnBuilder<Value, Never> columns: () -> Columns, @TableRowBuilder<Value> rows: () -> Rows) { self.init(rows(), columns(), Self.one(selection)) }
    public init(selection: Binding<Set<Value.ID>>, @TableColumnBuilder<Value, Never> columns: () -> Columns, @TableRowBuilder<Value> rows: () -> Rows) { self.init(rows(), columns(), Self.many(selection)) }
    public init<S: SortComparator>(sortOrder: Binding<[S]>, @TableColumnBuilder<Value, S> columns: () -> Columns, @TableRowBuilder<Value> rows: () -> Rows) where Columns.TableRowValue == S.Compared { self.init(rows(), columns(), nil, Self.order(sortOrder)) }
    public init<S: SortComparator>(selection: Binding<Value.ID?>, sortOrder: Binding<[S]>, @TableColumnBuilder<Value, S> columns: () -> Columns, @TableRowBuilder<Value> rows: () -> Rows) where Columns.TableRowValue == S.Compared { self.init(rows(), columns(), Self.one(selection), Self.order(sortOrder)) }
    public init<S: SortComparator>(selection: Binding<Set<Value.ID>>, sortOrder: Binding<[S]>, @TableColumnBuilder<Value, S> columns: () -> Columns, @TableRowBuilder<Value> rows: () -> Rows) where Columns.TableRowValue == S.Compared { self.init(rows(), columns(), Self.many(selection), Self.order(sortOrder)) }
    public init<Data: RandomAccessCollection>(_ data: Data, @TableColumnBuilder<Value, Never> columns: () -> Columns) where Rows == TableForEachContent<Data>, Columns.TableRowValue == Data.Element { self.init(TableForEachContent(data: data), columns()) }
    public init<Data: RandomAccessCollection>(_ data: Data, selection: Binding<Value.ID?>, @TableColumnBuilder<Value, Never> columns: () -> Columns) where Rows == TableForEachContent<Data>, Columns.TableRowValue == Data.Element { self.init(TableForEachContent(data: data), columns(), Self.one(selection)) }
    public init<Data: RandomAccessCollection>(_ data: Data, selection: Binding<Set<Value.ID>>, @TableColumnBuilder<Value, Never> columns: () -> Columns) where Rows == TableForEachContent<Data>, Columns.TableRowValue == Data.Element { self.init(TableForEachContent(data: data), columns(), Self.many(selection)) }
    public init<Data: RandomAccessCollection, S: SortComparator>(_ data: Data, sortOrder: Binding<[S]>, @TableColumnBuilder<Value, S> columns: () -> Columns) where Rows == TableForEachContent<Data>, Columns.TableRowValue == Data.Element, Data.Element == S.Compared { self.init(TableForEachContent(data: data), columns(), nil, Self.order(sortOrder)) }
    public init<Data: RandomAccessCollection, S: SortComparator>(_ data: Data, selection: Binding<Value.ID?>, sortOrder: Binding<[S]>, @TableColumnBuilder<Value, S> columns: () -> Columns) where Rows == TableForEachContent<Data>, Columns.TableRowValue == Data.Element, Data.Element == S.Compared { self.init(TableForEachContent(data: data), columns(), Self.one(selection), Self.order(sortOrder)) }
    public init<Data: RandomAccessCollection, S: SortComparator>(_ data: Data, selection: Binding<Set<Value.ID>>, sortOrder: Binding<[S]>, @TableColumnBuilder<Value, S> columns: () -> Columns) where Rows == TableForEachContent<Data>, Columns.TableRowValue == Data.Element, Data.Element == S.Compared { self.init(TableForEachContent(data: data), columns(), Self.many(selection), Self.order(sortOrder)) }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let cols = columnsOf(columns), s = selector, h = c.host, look = c.env[TableLookKey.self], order = sorting
        var inner = c.child("T"), order2: [AnyHashable] = []
        inner.env[TableLookKey.self] = (false, true)
        if inner.env.lineLimit == nil { inner.env.lineLimit = 1 }
        var list: [Node] = [], at = 0
        for r in rowsOf(rows, inner) {
            switch r {
            case .header(let f): var i = inner; i.env.font = .headline; list += f(i.child("h\(at)")).map { PadNode($0, 8, 8, 3, 8) }
            case .row(let v, let id, let depth, let open):
                let ctx = inner.child("#\(id)"), key = c.path + "/row\(at)"
                order2.append(id)
                var cells = cols.enumerated().map { k, col in row(col.cell(v, ctx.child(String(k))), 4) }
                if !cells.isEmpty, depth > 0 || open != nil || rows is any OutlineRows {
                    let arrow: Node = open.map { o in ButtonNode(FrameNode(ImageNode(Image(systemName: o.wrappedValue ? "chevron.down" : "chevron.right"), 8, RGBA(a: 0.6)), 12, 14, .center), .plain, true, key + "/arrow") { o.wrappedValue.toggle() } } ?? FrameNode(SpacerNode(0), 12, 14, .center)
                    cells[0] = PadNode(StackNode([arrow, cells[0]], false, 0.5, 2), 0, Double(depth) * 14, 0, 0)
                }
                list.append(TableRowNode(cells, cols, key, s?.has(id) ?? false, at % 2 == 1, c.env.accent.rgba, s.map { s in { add in s.pick(id, add) } }))
            }
            at += 1
        }
        if let s = s {
            h.keys.append { k in
                let d = k.key == .upArrow ? -1 : k.key == .downArrow ? 1 : 0
                guard d != 0, !order2.isEmpty, k.modifiers.isEmpty else { return false }
                let now = order2.firstIndex { s.has($0) }
                s.pick(order2[min(max((now ?? (d > 0 ? -1 : order2.count)) + d, 0), order2.count - 1)], false)
                return true
            }
        }
        let sc = ScrollNode(c.path, WideNode(StackNode(list, true, 0, 0), true, false, .topLeading), bars: c.env[EK.bars.self])
        var head: Node?
        if look.head {
            var t = c.child("head")
            t.env.font = .system(size: 11, weight: .medium)
            t.env.foreground = t.env.foreground.faded(0.6)
            let first = order?.wrappedValue.first.map(orderKey)
            head = TableHeadNode(cols.enumerated().map { row($1.title(t.child(String($0)))) }, cols, c.path, cols.map { x in x.comparator.flatMap { orderKey($0).0 == first?.0 ? first?.1 : nil } }) { n in
                guard let o = order, var want = cols[n].comparator else { return }
                if let f = first, f.0 == orderKey(want).0 { want = flipped(o.wrappedValue[0]) }
                o.wrappedValue = [want] + o.wrappedValue.filter { orderKey($0).0 != orderKey(want).0 }
            }
        }
        let body = TableNode(head, sc)
        return [TallNode(DecorNode(body, [FillNode(.color(RGBA(r: 1, g: 1, b: 1)))] + (look.frame ? [shapeNode(Rectangle(), .color(RGBA(a: 0.15)), line: StrokeStyle(lineWidth: 1))] : []), .center, true))]
    }
}
protocol OutlineRows {}
extension OutlineGroup: OutlineRows {}
/// What a comparator sorts by and whether it counts up.
func orderKey(_ a: Any) -> (AnyHashable, Bool) {
    func go<S: SortComparator>(_ s: S) -> (AnyHashable, Bool) { var f = s; f.order = .forward; return (AnyHashable(f), s.order == .forward) }
    if let s = a as? any SortComparator { return go(s) }
    return (0, true)
}
func flipped(_ a: Any) -> Any {
    func go<S: SortComparator>(_ s: S) -> Any { var f = s; f.order = s.order == .forward ? .reverse : .forward; return f }
    if let s = a as? any SortComparator { return go(s) }
    return a
}
/// Left edge and width of every column.
func spread(_ cols: [ColumnSpec], _ w: Double) -> [(Double, Double)] {
    let gap = 8.0
    var ws = cols.map { max($0.ideal ?? 0, $0.least ?? 40) }
    var free = w - gap * Double(cols.count + 1) - ws.reduce(0, +)
    // what is left goes to the columns that may still grow
    for _ in 0..<4 where free > 0.5 {
        let grow = cols.indices.filter { ws[$0] + 0.5 < cols[$0].most ?? .infinity }
        if grow.isEmpty { break }
        let each = free / Double(grow.count)
        for i in grow { let n = min(ws[i] + each, cols[i].most ?? .infinity); free -= n - ws[i]; ws[i] = n }
    }
    var x = gap
    return ws.map { let a = (x, $0); x += $0 + gap; return a }
}
func placeCells(_ cells: [Node], _ cols: [ColumnSpec], _ r: R, _ h: Host) {
    for (n, (x, w)) in spread(cols, r.w).enumerated() {
        let box = R(x: r.x + x, y: r.y, w: w, h: r.h), s = cells[n].size(Prop(w: w, h: nil))
        cells[n].place(aligned(Sz(w: min(s.w, w), h: s.h), box, Alignment(horizontal: cols[n].align, vertical: .center)), h)
    }
}
final class TableRowNode: Node {
    let cells: [Node], cols: [ColumnSpec], id: String, on: Bool, odd: Bool, accent: RGBA, pick: ((Bool) -> Void)?
    init(_ c: [Node], _ k: [ColumnSpec], _ id: String, _ on: Bool, _ odd: Bool, _ a: RGBA, _ p: ((Bool) -> Void)?) { cells = c; cols = k; self.id = id; self.on = on; self.odd = odd; accent = a; pick = p; super.init(); for c in cells { c.inStack(vertical: false) } }
    override var parts: [Node] { cells }
    override func measured(_ p: Prop) -> Sz {
        let ws = spread(cols, p.w ?? 300)
        return Sz(w: p.w ?? 300, h: max(zip(cells, ws).map { $0.size(Prop(w: $1.1, h: nil)).h }.max() ?? 0, 16) + 8)
    }
    override func place(_ r: R, _ h: Host) {
        if let s = h.scrollStack.last, let v = h.scrolls[s]?.r, r.y > v.y + v.h || r.y + r.h < v.y { return }
        if let p = pick {
            h.clicks[id] = { _ in let m = EventModifiers(flags: Int(NSEvent.wmModifiers)); p(m.contains(.command) || m.contains(.control)) }
            h.hit(r, id, 1)
        }
        if on { wm_fill(h.view, r.list, 0, accent.list, 0) } else if odd { wm_fill(h.view, r.list, 0, [0, 0, 0, 0.035], 0) }
        let old = h.onAccent
        h.onAccent = on || old
        placeCells(cells, cols, r, h)
        h.onAccent = old
    }
}
final class TableHeadNode: Node {
    let cells: [Node], cols: [ColumnSpec], id: String, marks: [Bool?], sort: (Int) -> Void
    init(_ c: [Node], _ k: [ColumnSpec], _ id: String, _ m: [Bool?], _ s: @escaping (Int) -> Void) { cells = c; cols = k; self.id = id; marks = m; sort = s }
    override var parts: [Node] { cells }
    override func measured(_ p: Prop) -> Sz { Sz(w: p.w ?? 300, h: 24) }
    override func place(_ r: R, _ h: Host) {
        placeCells(cells, cols, r, h)
        for (n, (x, w)) in spread(cols, r.w).enumerated() {
            if n > 0 { wm_fill(h.view, [r.x + x - 4, r.y + 5, 1, r.h - 10], 0, [0, 0, 0, 0.12], 0) }
            if let up = marks[n] { ImageNode(Image(systemName: up ? "chevron.up" : "chevron.down"), 8, RGBA(a: 0.6)).place(R(x: r.x + x + w - 10, y: r.y + 8, w: 9, h: 8), h) }
            if cols[n].comparator != nil { let f = sort; h.clicks[id + "/head\(n)"] = { _ in f(n) }; h.hit(R(x: r.x + x - 4, y: r.y, w: w + 8, h: r.h), id + "/head\(n)", 1) }
        }
        wm_fill(h.view, [r.x, r.y + r.h - 1, r.w, 1], 0, [0, 0, 0, 0.13], 0)
    }
}
final class TableNode: Node {
    let head: Node?, body: Node
    init(_ h: Node?, _ b: Node) { head = h; body = b }
    override var parts: [Node] { (head.map { [$0] } ?? []) + [body] }
    var top: Double { head == nil ? 0 : 24 }
    override func measured(_ p: Prop) -> Sz { let s = body.size(Prop(w: p.w, h: p.h.map { max($0 - top, 0) })); return Sz(w: p.w ?? max(s.w, 200), h: p.h ?? s.h + top) }
    override func place(_ r: R, _ h: Host) {
        head?.place(R(x: r.x, y: r.y, w: r.w, h: top), h)
        body.place(R(x: r.x, y: r.y + top, w: r.w, h: max(r.h - top, 0)), h)
    }
}

// MARK: newer tabs

public struct _TabInputs { var dummy = 0 }
public protocol TabContent<TabValue> {
    associatedtype TabValue: Hashable
    associatedtype _IdentifiedView: View
    associatedtype Body: TabContent
    var body: Body { get }
    var _identifiedView: _IdentifiedView { get }
}
extension Never: TabContent { public typealias TabValue = Never; public var _identifiedView: some View { EmptyView() } }
protocol PlainTab { func view() -> AnyView }
func tabView<T: TabContent>(_ t: T) -> AnyView {
    if let p = t as? PlainTab { return p.view() }
    return T.Body.self == Never.self ? AnyView(t._identifiedView) : tabView(t.body)
}
extension TabContent where Body == Never { public var body: Never { fatalError() } }
public struct DefaultTabLabel: View { let title: Text, icon: Image?; public var body: some View { if let i = icon { i }; title } }
public struct Tab<Value, Content, Label> { var value: Value?, content: Content, label: Label }
extension Tab: TabContent where Value: Hashable, Content: View, Label: View {
    public typealias TabValue = Value
    public typealias Body = Never
    public var body: Never { fatalError() }
    public var _identifiedView: some View { view() }
}
extension Tab: PlainTab where Value: Hashable, Content: View, Label: View {
    func view() -> AnyView { let l = label; if let v = value { return AnyView(content.tabItem { l }.tag(v)) }; return AnyView(content.tabItem { l }) }
}
extension Tab where Value == Never, Content: View, Label: View { public init(@ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label) { self.content = content(); self.label = label() } }
extension Tab where Value: Hashable, Content: View, Label: View { public init(value: Value, @ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label) { self.value = value; self.content = content(); self.label = label() } }
extension Tab where Value: Hashable, Content: View, Label == DefaultTabLabel {
    public init(_ titleKey: LocalizedStringKey, systemImage: String, value: Value, @ViewBuilder content: () -> Content) { self.value = value; self.content = content(); label = DefaultTabLabel(title: Text(titleKey), icon: Image(systemName: systemImage)) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, value: Value, @ViewBuilder content: () -> Content) { self.value = value; self.content = content(); label = DefaultTabLabel(title: Text(title), icon: Image(systemName: systemImage)) }
    public init(_ titleKey: LocalizedStringKey, image: String, value: Value, @ViewBuilder content: () -> Content) { self.value = value; self.content = content(); label = DefaultTabLabel(title: Text(titleKey), icon: Image(image)) }
    public init(_ titleKey: LocalizedStringKey, value: Value, @ViewBuilder content: () -> Content) { self.value = value; self.content = content(); label = DefaultTabLabel(title: Text(titleKey), icon: nil) }
}
extension Tab where Value == Never, Content: View, Label == DefaultTabLabel {
    public init(_ titleKey: LocalizedStringKey, systemImage: String, @ViewBuilder content: () -> Content) { self.content = content(); label = DefaultTabLabel(title: Text(titleKey), icon: Image(systemName: systemImage)) }
    @_disfavoredOverload public init<S: StringProtocol>(_ title: S, systemImage: String, @ViewBuilder content: () -> Content) { self.content = content(); label = DefaultTabLabel(title: Text(title), icon: Image(systemName: systemImage)) }
    public init(_ titleKey: LocalizedStringKey, image: String, @ViewBuilder content: () -> Content) { self.content = content(); label = DefaultTabLabel(title: Text(titleKey), icon: Image(image)) }
}
@frozen public struct _TupleTabContent<TabValue: Hashable, Content>: TabContent, PlainTab {
    public typealias Body = Never
    @usableFromInline var content: Content
    @inlinable public init(_ content: Content) { self.content = content }
    public var body: Never { fatalError() }
    public var _identifiedView: some View { view() }
    func view() -> AnyView {
        func go<T: TabContent>(_ t: T) -> AnyView { tabView(t) }
        let all = Mirror(reflecting: content).children.compactMap { x -> AnyView? in if let t = x.value as? any TabContent { return go(t) }; return nil }
        return AnyView(ForEach(all.indices, id: \.self) { all[$0] })
    }
}
@resultBuilder public struct TabContentBuilder<TabValue: Hashable> {
    public struct Content<C: TabContent>: View { let tabs: C; public var body: some View { tabView(tabs) } }
    @_alwaysEmitIntoClient public static func buildExpression<C: TabContent>(_ content: C) -> C where C.TabValue == TabValue { content }
    @_alwaysEmitIntoClient public static func buildBlock<C: TabContent>(_ content: C) -> C where C.TabValue == TabValue { content }
    @_alwaysEmitIntoClient public static func buildBlock<C0: TabContent, C1: TabContent>(_ c0: C0, _ c1: C1) -> _TupleTabContent<TabValue, (C0, C1)> { .init((c0, c1)) }
}
extension TabView {
    public init<C: TabContent>(selection: Binding<SelectionValue>, @TabContentBuilder<SelectionValue> content: () -> C) where Content == TabContentBuilder<SelectionValue>.Content<C> { self.selection = selection; self.content = .init(tabs: content()) }
    public init<C: TabContent>(@TabContentBuilder<Never> content: () -> C) where SelectionValue == Never, Content == TabContentBuilder<Never>.Content<C> { selection = nil; self.content = .init(tabs: content()) }
}

// MARK: marks on sliders

public protocol SliderTickContent<Value> { associatedtype Value: BinaryFloatingPoint; associatedtype Body: SliderTickContent; var body: Body { get } }
/// Stands in for Never, whose `Value` already belongs to gestures.
public enum _NoTicks: SliderTickContent { public typealias Value = Double; public typealias Body = _NoTicks }
extension SliderTickContent where Body == _NoTicks { public var body: _NoTicks { fatalError() } }
protocol TickMaker { func ticks() -> [Double] }
func ticksOf<T: SliderTickContent>(_ t: T) -> [Double] { if let m = t as? TickMaker { return m.ticks() }; return T.Body.self == _NoTicks.self ? [] : ticksOf(t.body) }
public struct SliderTick<Value: BinaryFloatingPoint>: SliderTickContent, TickMaker {
    public typealias Body = _NoTicks
    let value: Value
    public init(_ value: Value) { self.value = value }
    func ticks() -> [Double] { [Double(value)] }
}
public struct SliderTickContentForEach<Data: RandomAccessCollection, ID: Hashable, Content: SliderTickContent>: SliderTickContent, TickMaker {
    public typealias Value = Content.Value
    public typealias Body = _NoTicks
    let data: Data, content: (Data.Element) -> Content
    public init<E>(_ data: Data, id: KeyPath<E, ID>, content: @escaping (E) -> Content) where E == Data.Element, Data.Element == Content.Value { self.data = data; self.content = content }
    func ticks() -> [Double] { data.flatMap { ticksOf(content($0)) } }
}
@resultBuilder public struct SliderTickBuilder<Value: BinaryFloatingPoint> { @_alwaysEmitIntoClient public static func buildBlock<C: SliderTickContent>(_ content: C) -> C where C.Value == Value { content } }
extension Slider {
    public init<V: BinaryFloatingPoint, C: View, T: SliderTickContent>(value: Binding<V>, in bounds: ClosedRange<V> = 0...1, neutralValue: V? = nil, enabledBounds: ClosedRange<V>? = nil, @ViewBuilder label: () -> Label, @ViewBuilder currentValueLabel: () -> C, @ViewBuilder minimumValueLabel: () -> ValueLabel, @ViewBuilder maximumValueLabel: () -> ValueLabel, @SliderTickBuilder<V> ticks: () -> T, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint, V == T.Value {
        self.init(value, bounds, nil, label(), minimumValueLabel(), maximumValueLabel(), onEditingChanged)
        marks = ticksOf(ticks())
    }
}

// MARK: sheets that choose their size

public struct PresentationSizingRoot { let f: (ProposedViewSize) -> CGSize; public func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize { f(proposal) } }
public struct PresentationSizingContext { var dummy = 0 }
public protocol PresentationSizing { func proposedSize(for root: PresentationSizingRoot, context: PresentationSizingContext) -> ProposedViewSize }
public struct FittedPresentationSizing: PresentationSizing { var dummy = 0; public func proposedSize(for root: PresentationSizingRoot, context: PresentationSizingContext) -> ProposedViewSize { .unspecified } }
public struct AutomaticPresentationSizing: PresentationSizing { var dummy = 0; public func proposedSize(for root: PresentationSizingRoot, context: PresentationSizingContext) -> ProposedViewSize { .unspecified } }
public struct FormPresentationSizing: PresentationSizing { var dummy = 0; public func proposedSize(for root: PresentationSizingRoot, context: PresentationSizingContext) -> ProposedViewSize { .unspecified } }
public struct PagePresentationSizing: PresentationSizing { var dummy = 0; public func proposedSize(for root: PresentationSizingRoot, context: PresentationSizingContext) -> ProposedViewSize { .unspecified } }
extension PresentationSizing where Self == FittedPresentationSizing { public static var fitted: FittedPresentationSizing { .init() } }
extension PresentationSizing where Self == AutomaticPresentationSizing { public static var automatic: AutomaticPresentationSizing { .init() } }
extension PresentationSizing where Self == FormPresentationSizing { public static var form: FormPresentationSizing { .init() } }
extension PresentationSizing where Self == PagePresentationSizing { public static var page: PagePresentationSizing { .init() } }
extension PresentationSizing {
    public func fitted(horizontal: Bool, vertical: Bool) -> some PresentationSizing { self }
    public func sticky(horizontal: Bool = false, vertical: Bool = false) -> some PresentationSizing { self }
}
extension View { public func presentationSizing<S: PresentationSizing>(_ sizing: S) -> some View { modifier(LocalModifier()) } }

extension NSWindow {
    /// A sheet that shows a SwiftUI view.
    public final class HostingSheetRepresentation<Content: View> {
        let window: NSWindow, part: NSHostingController<Content>
        init(window: NSWindow, part: NSHostingController<Content>) { self.window = window; self.part = part }
        public var rootView: Content { get { part.rootView } set { part.rootView = newValue } }
        public func dismiss() { window.sheetParent?.endSheet(window) }
    }
    @discardableResult public func beginSheet<Content: View>(@ViewBuilder content: () -> Content, completionHandler: (() -> Void)? = nil) -> HostingSheetRepresentation<Content> {
        let part = NSHostingController(rootView: content()), v = part.view, done = completionHandler
        let w = NSWindow(wmRect: v.frame, style: 1, backing: 2, defer: false)
        w.isReleasedWhenClosed = false
        w.contentViewController = part
        part.host.env.dismiss = DismissAction { [weak w] in if let w = w { w.sheetParent?.endSheet(w); w.orderOut(nil) } }
        wmBegin(sheet: w) { _ in w.orderOut(nil); done?() }
        return HostingSheetRepresentation(window: w, part: part)
    }
}

// MARK: files of values that can be transferred

func savePanel(_ c: Ctx, _ on: Binding<Bool>, _ name: String?, _ types: [UTType], _ cancel: @escaping () -> Void, _ write: @escaping (URL) -> Void) {
    presentPanel(c, on) { [d = c.env[FolderKey.self]] in
        let p = NSSavePanel.wmSave(), names = types.compactMap { $0.preferredFilenameExtension }
        if let f = name { p.nameFieldStringValue = ns(f) }
        if !names.isEmpty { p.only(names) }
        if let d = d { p.start(d) }
        let ok = p.runModal() == 1
        on.wrappedValue = false
        if ok, let u = p.chosen { write(u) } else { cancel() }
    }
}
extension View {
    public func fileExporter<T: Transferable>(isPresented: Binding<Bool>, item: T?, contentTypes: [UTType] = [], defaultFilename: String? = nil, onCompletion: @escaping (Result<URL, Error>) -> Void, onCancellation: @escaping () -> Void = {}) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            savePanel(c, isPresented, defaultFilename, contentTypes, onCancellation) { u in
                guard let i = item, let e = _machdockExports(T.self).first(where: { e in contentTypes.isEmpty || contentTypes.contains { e.type.conforms(to: $0) } }) else { return }
                Task { @MainActor in
                    do {
                        let (data, file) = try await e.run(i)
                        if let d = data { try NSFileWrapper.wmFile(with: d as NSData).wmWrite(to: u as NSURL, options: 1, original: nil) } else if let f = file { try NSFileWrapper.wmFile(at: f as NSURL).wmWrite(to: u as NSURL, options: 1, original: nil) }
                        onCompletion(.success(u))
                    } catch { onCompletion(.failure(error)) }
                }
            }
            return n
        }))
    }
    public func fileExporter<D: FileDocument>(isPresented: Binding<Bool>, document: D?, contentTypes: [UTType] = [], defaultFilename: String? = nil, onCompletion: @escaping (Result<URL, Error>) -> Void, onCancellation: @escaping () -> Void = {}) -> some View {
        modifier(LocalModifier(wrapper: { n, c in
            let types = contentTypes.isEmpty ? D.writableContentTypes : contentTypes
            savePanel(c, isPresented, defaultFilename, types, onCancellation) { u in
                guard let doc = document, let t = types.first else { return }
                do {
                    try doc.fileWrapper(configuration: FileDocumentWriteConfiguration(contentType: t, existingFile: nil)).wmWrite(to: u as NSURL, options: 1, original: nil)
                    onCompletion(.success(u))
                } catch { onCompletion(.failure(error)) }
            }
            return n
        }))
    }
    public func fileDialogMessage(_ message: Text?) -> some View { modifier(LocalModifier()) }
    public func fileDialogConfirmationLabel(_ label: Text?) -> some View { modifier(LocalModifier()) }
}

// MARK: dragging, copying (inside the app only)

public struct DragDropPreviewsFormation: Equatable, Sendable { var n = 0; public static var `default`: Self { .init() }; public static var pile: Self { .init(n: 1) }; public static var stack: Self { .init(n: 2) }; public static var list: Self { .init(n: 3) } }
extension DragConfiguration { public init(allowMove: Bool, allowDelete: Bool = false) { self.init() } }
extension DragSession { public func draggedItemIDs<ID: Hashable>(for type: ID.Type) -> [ID] { [] } }
extension DropSession {
    public struct LocalSession { var dummy = 0; public func draggedItemIDs<ID: Hashable>(for type: ID.Type) -> [ID] { [] } }
    public var localSession: LocalSession? { nil }
}
extension View {
    public func draggable<T: Transferable>(_ payload: @autoclosure @escaping () -> T) -> some View { modifier(LocalModifier()) }
    public func draggable<T: Transferable, V: View>(_ payload: @autoclosure @escaping () -> T, @ViewBuilder preview: () -> V) -> some View { modifier(LocalModifier()) }
    public func draggable<ID: Hashable & Sendable>(containerItemID: ID, containerNamespace: Namespace.ID? = nil) -> some View { modifier(LocalModifier()) }
    public func draggable<T: Transferable & Identifiable>(_ type: T.Type, containerNamespace: Namespace.ID? = nil, _ item: @escaping () -> T?) -> some View where T.ID: Sendable { modifier(LocalModifier()) }
    public func draggable<T: Transferable & Identifiable>(_ type: T.Type, item: @autoclosure @escaping () -> T?, containerNamespace: Namespace.ID? = nil) -> some View where T.ID: Sendable { modifier(LocalModifier()) }
    public func dragContainer<T: Transferable & Identifiable, C: Collection>(for itemType: T.Type = T.self, in namespace: Namespace.ID? = nil, _ payload: @escaping ([T.ID]) -> C) -> some View where C.Element == T, T.ID: Sendable { modifier(LocalModifier()) }
    public func dragPreviewsFormation(_ formation: DragDropPreviewsFormation) -> some View { modifier(LocalModifier()) }
    public func dropDestination<T: Transferable>(for type: T.Type = T.self, isEnabled: Bool = true, action: @escaping ([T], DropSession) -> Void) -> some View { modifier(LocalModifier()) }
    public func dropDestination<T: Transferable>(for type: T.Type = T.self, action: @escaping ([T], CGPoint) -> Bool, isTargeted: @escaping (Bool) -> Void = { _ in }) -> some View { modifier(LocalModifier()) }
    public func copyable<T: Transferable>(_ payload: @autoclosure @escaping () -> [T]) -> some View { modifier(LocalModifier()) }
    public func cuttable<T: Transferable>(for type: T.Type = T.self, action: @escaping () -> [T]) -> some View { modifier(LocalModifier()) }
    public func pasteDestination<T: Transferable>(for type: T.Type = T.self, action: @escaping ([T]) -> Void, validator: @escaping ([T]) -> [T] = { $0 }) -> some View { modifier(LocalModifier()) }
}

// MARK: sharing

public struct DefaultShareLinkLabel: View { let title: Text?; public var body: some View { SwiftUI.Label { title ?? Text(verbatim: "Teilen") } icon: { Image(systemName: "square.and.arrow.up") } } }
public struct SharePreview<Image, Icon> { var title: Text }
extension SharePreview where Image == Never, Icon == Never { public init(_ titleKey: LocalizedStringKey) { title = Text(titleKey) }; @_disfavoredOverload public init<S: StringProtocol>(_ title: S) { self.title = Text(title) } }
extension SharePreview where Image: Transferable, Icon == Never { public init(_ titleKey: LocalizedStringKey, image: Image) { title = Text(titleKey) }; @_disfavoredOverload public init<S: StringProtocol>(_ title: S, image: Image) { self.title = Text(title) } }
public struct ShareLink<Data, PreviewImage, PreviewIcon, Label>: View, Primitive where Data: RandomAccessCollection, PreviewImage: Transferable, PreviewIcon: Transferable, Label: View, Data.Element: Transferable {
    var items: Data, label: Label
    init(_ d: Data, _ l: Label) { items = d; label = l }
    public typealias Body = Never
    func nodes(_ c: Ctx) -> [Node] {
        let d = items
        // links open in the browser, everything else is put on the clipboard
        return build(Button(action: {
            for x in d {
                if let u = x as? URL { _ = NSWorkspace.wmShared().open(u as NSURL) } else if let e = _machdockExports(Data.Element.self).first { Task { @MainActor in if let d = try? await e.run(x).0 { wm_copy(String(decoding: (0..<d.count).map { d[d.startIndex + $0] }, as: UTF8.self)) } } }
            }
        }) { label }, c)
    }
}
extension ShareLink {
    public init<I: Transferable>(item: I, subject: Text? = nil, message: Text? = nil, preview: SharePreview<PreviewImage, PreviewIcon>, @ViewBuilder label: () -> Label) where Data == CollectionOfOne<I> { self.init(CollectionOfOne(item), label()) }
}
extension ShareLink where PreviewImage == Never, PreviewIcon == Never {
    public init(item: URL, subject: Text? = nil, message: Text? = nil, @ViewBuilder label: () -> Label) where Data == CollectionOfOne<URL> { self.init(CollectionOfOne(item), label()) }
    public init(item: String, subject: Text? = nil, message: Text? = nil, @ViewBuilder label: () -> Label) where Data == CollectionOfOne<String> { self.init(CollectionOfOne(item), label()) }
}
extension ShareLink where PreviewImage == Never, PreviewIcon == Never, Label == DefaultShareLinkLabel {
    public init(item: URL, subject: Text? = nil, message: Text? = nil) where Data == CollectionOfOne<URL> { self.init(CollectionOfOne(item), DefaultShareLinkLabel(title: nil)) }
    public init(item: String, subject: Text? = nil, message: Text? = nil) where Data == CollectionOfOne<String> { self.init(CollectionOfOne(item), DefaultShareLinkLabel(title: nil)) }
    public init(_ titleKey: LocalizedStringKey, item: URL, subject: Text? = nil, message: Text? = nil) where Data == CollectionOfOne<URL> { self.init(CollectionOfOne(item), DefaultShareLinkLabel(title: Text(titleKey))) }
}

// MARK: smaller parts

public struct DefaultButtonLabel: View { let role: ButtonRole; public var body: some View { Text(verbatim: role == .cancel ? "Abbrechen" : role == .destructive ? "Löschen" : "OK") } }
extension Button where Label == DefaultButtonLabel { public init(role: ButtonRole, action: @escaping () -> Void) { self.init(role: role, action: action) { DefaultButtonLabel(role: role) } } }
public struct BadgeProminence: Hashable, Sendable { var n = 1; public static var decreased: Self { .init(n: 0) }; public static var standard: Self { .init() }; public static var increased: Self { .init(n: 2) } }
public struct ButtonSizing: Hashable, Sendable { var n = 0; public static var automatic: Self { .init() }; public static var fitted: Self { .init(n: 1) }; public static var flexible: Self { .init(n: 2) } }
@frozen public enum AccessibilityHeadingLevel: UInt, Sendable { case unspecified, h1, h2, h3, h4, h5, h6 }
@frozen public enum AccessibilityLabeledPairRole: Sendable { case label, content }
public struct AccessibilityTextContentType: Sendable { var n = 0; public static var plain: Self { .init() }; public static var console: Self { .init(n: 1) }; public static var fileSystem: Self { .init(n: 2) }; public static var messaging: Self { .init(n: 3) }; public static var narrative: Self { .init(n: 4) }; public static var sourceCode: Self { .init(n: 5) }; public static var spreadsheet: Self { .init(n: 6) }; public static var wordProcessing: Self { .init(n: 7) } }
public struct ResetFocusAction { var dummy = 0; public func callAsFunction(in namespace: Namespace.ID) {} }
extension EK {
    struct badge: EnvironmentKey { static var defaultValue: BadgeProminence { .standard } }
    struct content: EnvironmentKey { static var defaultValue: String? { nil } }
    struct shape: EnvironmentKey { static var defaultValue: ButtonBorderShape { .automatic } }
    struct symbols: EnvironmentKey { static var defaultValue: SymbolRenderingMode? { nil } }
    struct symbolColors: EnvironmentKey { static var defaultValue: SymbolColorRenderingMode? { nil } }
    struct rowHeight: EnvironmentKey { static var defaultValue: CGFloat { 24 } }
    struct headHeight: EnvironmentKey { static var defaultValue: CGFloat? { nil } }
    struct tintColor: EnvironmentKey { static var defaultValue: Color? { nil } }
}
extension EnvironmentValues {
    public var resetFocus: ResetFocusAction { .init() }
    public var undoManager: UndoManager? { NSApplication.wmShared().keyWindow?.wmUndo }
    public var badgeProminence: BadgeProminence { get { self[EK.badge.self] } set { self[EK.badge.self] = newValue } }
    public var textContentType: String? { get { self[EK.content.self] } set { self[EK.content.self] = newValue } }
    public var _buttonBorderShape: ButtonBorderShape { get { self[EK.shape.self] } set { self[EK.shape.self] = newValue } }
    public var buttonBorderShape: ButtonBorderShape { get { self[EK.shape.self] } set { self[EK.shape.self] = newValue } }
    public var symbolRenderingMode: SymbolRenderingMode? { get { self[EK.symbols.self] } set { self[EK.symbols.self] = newValue } }
    public var symbolColorRenderingMode: SymbolColorRenderingMode? { get { self[EK.symbolColors.self] } set { self[EK.symbolColors.self] = newValue } }
    public var defaultMinListRowHeight: CGFloat { get { self[EK.rowHeight.self] } set { self[EK.rowHeight.self] = newValue } }
    public var defaultMinListHeaderHeight: CGFloat? { get { self[EK.headHeight.self] } set { self[EK.headHeight.self] = newValue } }
    public var tintColor: Color? { get { self[EK.tintColor.self] } set { self[EK.tintColor.self] = newValue; if let c = newValue { tint = AnyShapeStyle(c) } } }
}
extension SymbolVariants { public var fill: SymbolVariants { n.contains2(".fill") ? self : .init(n: n + ".fill") }; public var circle: SymbolVariants { .init(n: n + ".circle") }; public var square: SymbolVariants { .init(n: n + ".square") }; public var slash: SymbolVariants { .init(n: n + ".slash") } }
extension String { func contains2(_ s: String) -> Bool { has(s) } }
extension ScrollPosition { public init<ID: Hashable & Sendable>(idType: ID.Type = ID.self, edge: Edge) { self.init(edge: edge) } }
extension LabeledContent where Label == Text, Content: View { @_disfavoredOverload public init(_ titleResource: LocalizedStringResource, @ViewBuilder content: () -> Content) { label = Text(titleResource); self.content = content() } }
extension LabeledContent where Label == Text, Content == Text {
    @_disfavoredOverload public init<S: StringProtocol>(_ titleResource: LocalizedStringResource, value: S) { label = Text(titleResource); content = Text(value) }
    @_disfavoredOverload public init<F: FormatStyle>(_ titleResource: LocalizedStringResource, value: F.FormatInput, format: F) where F.FormatInput: Equatable, F.FormatOutput == String { label = Text(titleResource); content = Text(value, format: format) }
}
extension TextField where Label == Text { @_disfavoredOverload public init(_ titleResource: LocalizedStringResource, text: Binding<String>) { self.init(text: text) { Text(titleResource) } } }
extension Picker {
    public init<C: View>(selection: Binding<SelectionValue>, @ViewBuilder content: () -> Content, @ViewBuilder label: () -> Label, @ViewBuilder currentValueLabel: () -> C) { self.init(selection: selection, content: content, label: label) }
}
extension Stepper {
    public init<F: ParseableFormatStyle>(value: Binding<F.FormatInput>, in bounds: ClosedRange<F.FormatInput>, step: F.FormatInput.Stride = 1, format: F, @ViewBuilder label: () -> Label, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where F.FormatInput: BinaryFloatingPoint, F.FormatOutput == String {
        self.init(value: value, in: bounds, step: step, onEditingChanged: onEditingChanged, label: label)
        shown = { format.format(value.wrappedValue) }
    }
}
extension Text {
    public func accessibilityTextContentType(_ value: AccessibilityTextContentType) -> Text { self }
    public func accessibilityHeading(_ level: AccessibilityHeadingLevel) -> Text { self }
    public func speechSpellsOutCharacters(_ value: Bool = true) -> Text { self }
    public func speechAlwaysIncludesPunctuation(_ value: Bool = true) -> Text { self }
    public func speechAnnouncementsQueued(_ value: Bool = true) -> Text { self }
    public func speechAdjustedPitch(_ value: Double) -> Text { self }
}
extension ModifiedContent where Modifier == AccessibilityAttachmentModifier { public func accessibilityHeading(_ level: AccessibilityHeadingLevel) -> ModifiedContent<Content, Modifier> { self } }
extension View {
    public func accessibilityHeading(_ level: AccessibilityHeadingLevel) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityTextContentType(_ value: AccessibilityTextContentType) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityLabel(_ label: Text, isEnabled: Bool) -> ModifiedContent<Self, AccessibilityAttachmentModifier> { spoken }
    public func accessibilityLabeledPair<ID: Hashable>(role: AccessibilityLabeledPairRole, id: ID, in namespace: Namespace.ID) -> some View { modifier(LocalModifier()) }
    public func accessibilityRotor<E, ID: Hashable>(_ rotorLabel: Text, entries: [E], entryID: KeyPath<E, ID>, entryLabel: KeyPath<E, String>) -> some View { modifier(LocalModifier()) }
    public func focusScope(_ namespace: Namespace.ID) -> some View { modifier(LocalModifier()) }
    public func prefersDefaultFocus(_ prefersDefaultFocus: Bool = true, in namespace: Namespace.ID) -> some View { modifier(LocalModifier()) }
    public func safeAreaBar<V: View>(edge: VerticalEdge, alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> V) -> some View { safeAreaInset(edge: edge, alignment: alignment, spacing: spacing, content: content) }
    public func safeAreaBar<V: View>(edge: HorizontalEdge, alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> V) -> some View { safeAreaInset(edge: edge, alignment: alignment, spacing: spacing, content: content) }
    public func buttonSizing(_ sizing: ButtonSizing) -> some View { modifier(LocalModifier()) }
    public func scenePadding(_ edges: Edge.Set = .all) -> some View { padding(edges, CGFloat(20)) }
    public func labelsVisibility(_ visibility: Visibility) -> some View { modifier(LocalModifier(change: { $0.labelsHidden = visibility == .hidden })) }
    public func confirmationDialog<A: View, M: View>(_ title: Text, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { asking(title, isPresented, actions(), message()) }
    public func confirmationDialog<A: View>(_ title: Text, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A) -> some View { asking(title, isPresented, actions(), EmptyView()) }
    public func confirmationDialog<A: View, M: View, T>(_ title: Text, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, presenting data: T?, @ViewBuilder actions: (T) -> A, @ViewBuilder message: (T) -> M) -> some View { asking(title, isPresented, data.map(actions), data.map(message)) }
    public func modifierKeyAlternate<V: View>(_ modifiers: EventModifiers, @ViewBuilder _ alternate: () -> V) -> some View { modifier(LocalModifier()) }
    public func onModifierKeysChanged(mask: EventModifiers = .all, initial: Bool = true, _ action: @escaping (EventModifiers, EventModifiers) -> Void) -> some View { modifier(LocalModifier()) }
    public func containerCornerOffset(_ edges: Edge.Set = .all, sizeToFit: Bool = false) -> some View { modifier(LocalModifier()) }
    public func containerRelativeFrame(_ axes: Axis.Set, alignment: Alignment = .center) -> some View { modifier(LocalModifier(wrapper: { n, _ in n.map { WideNode($0, axes.contains(.horizontal), axes.contains(.vertical), alignment) } })) }
    public func labelReservedIconWidth(_ value: CGFloat) -> some View { modifier(LocalModifier()) }
    public func labelIconToTitleSpacing(_ value: CGFloat) -> some View { modifier(LocalModifier()) }
    public func onCommand(_ selector: Selector_, perform action: (() -> Void)?) -> some View { modifier(LocalModifier()) }
    public func textScale(_ scale: Text.Scale, isEnabled: Bool = true) -> some View { modifier(LocalModifier()) }
}
public typealias Selector_ = ObjectiveC.Selector
