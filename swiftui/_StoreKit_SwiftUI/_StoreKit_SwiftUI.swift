// Machdock's own StoreKit views: products always count as not available.
import Foundation
import FoundationNew
import StoreKit
import SwiftUI
import _Concurrency

extension Product {
    public enum CollectionTaskState { case loading, failure(any Error), success([Product], [String]) }
    public enum TaskState { case loading, unavailable, failure(any Error), success(Product) }
}
public enum EntitlementTaskState<Value> {
    case loading, failure(any Error), success(Value)
    public var value: Value? { if case .success(let v) = self { return v }; return nil }
}
public struct AutomaticProductPlaceholderIcon: View { public init() {}; public var body: some View { Image(systemName: "bag") } }
public struct ProductViewStyleConfiguration {
    public struct Icon: View { let view: AnyView; public var body: some View { view } }
    public let state: Product.TaskState, icon: Icon
}
public protocol ProductViewStyle {
    associatedtype Body: View
    @ViewBuilder func makeBody(configuration: Configuration) -> Body
    typealias Configuration = ProductViewStyleConfiguration
}
struct StyleKey: EnvironmentKey { static var defaultValue: ((ProductViewStyleConfiguration) -> AnyView)? { nil } }
extension EnvironmentValues { var productStyle: ((ProductViewStyleConfiguration) -> AnyView)? { get { self[StyleKey.self] } set { self[StyleKey.self] = newValue } } }
public struct ProductView<Icon: View, PlaceholderIcon: View>: View {
    @Environment(\.productStyle) var style
    let configuration: ProductViewStyleConfiguration, plain: Bool
    public var body: some View {
        if let s = style, !plain { s(configuration) } else {
            HStack { configuration.icon; Text(verbatim: "Der App Store ist unter Windows nicht verfügbar.").foregroundColor(.secondary) }
        }
    }
}
extension ProductView {
    public init(id productID: String, prefersPromotionalIcon: Bool = false, @ViewBuilder icon: () -> Icon) where PlaceholderIcon == AutomaticProductPlaceholderIcon { configuration = .init(state: .unavailable, icon: .init(view: AnyView(icon()))); plain = false }
}
extension ProductView {
    public init(_ configuration: ProductViewStyleConfiguration) where Icon == ProductViewStyleConfiguration.Icon, PlaceholderIcon == ProductViewStyleConfiguration.Icon { self.configuration = configuration; plain = true }
}
extension View {
    public func productViewStyle<S: ProductViewStyle>(_ style: S) -> some View { environment(\.productStyle) { AnyView(style.makeBody(configuration: $0)) } }
    public func productIconBorder() -> some View { padding(0) }
    public func storeProductsTask<C: Collection & Equatable & Sendable>(for ids: C, priority: TaskPriority = .medium, action: @escaping (Product.CollectionTaskState) async -> Void) -> some View where C.Element == String { task(priority: priority) { await action(.success([], Array(ids))) } }
    public func subscriptionStatusTask(for groupID: String, priority: TaskPriority = .medium, action: @escaping (EntitlementTaskState<[Product.SubscriptionInfo.Status]>) async -> Void) -> some View { task(priority: priority) { await action(.success([])) } }
}
