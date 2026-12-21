// Machdock's own StoreKit: there is no App Store on Windows, so no product is found and nothing can be bought.
import Foundation
import FoundationNew
import _Concurrency

public enum StoreKitError: Error { case unknown, userCancelled, networkError(URLError), systemError(any Error), notAvailableInStorefront, notEntitled, unsupported }
public enum AppStore { public static func sync() async throws { throw StoreKitError.unsupported } }
public struct Transaction: Sendable {
    public let id: UInt64, productID: String
    public func finish() async {}
}
@frozen public enum VerificationResult<SignedType> {
    public enum VerificationError: Error { case revokedCertificate, invalidCertificateChain, invalidDeviceVerification, invalidEncoding, invalidSignature, missingRequiredProperties }
    case unverified(SignedType, VerificationError), verified(SignedType)
}
public struct Product: Identifiable, Sendable {
    public let id: String
    public var displayName: String { id }
    public var description: String { "" }
    public var price: Decimal { Decimal() }
    public var priceFormatStyle: Decimal.FormatStyle.Currency { .init(code: "EUR") }
    public struct PurchaseOption: Hashable, Sendable { let n: Int; public static func quantity(_ quantity: Int) -> PurchaseOption { .init(n: quantity) } }
    public enum PurchaseResult { case success(VerificationResult<Transaction>), userCancelled, pending }
    public struct SubscriptionInfo: Sendable {
        public struct RenewalState: Hashable, Sendable {
            let n: Int
            public static var subscribed: RenewalState { .init(n: 1) }
            public static var expired: RenewalState { .init(n: 2) }
            public static var inBillingRetryPeriod: RenewalState { .init(n: 3) }
            public static var inGracePeriod: RenewalState { .init(n: 4) }
            public static var revoked: RenewalState { .init(n: 5) }
        }
        public struct Status: Sendable { public let state: RenewalState }
    }
    public func purchase(options: Set<PurchaseOption> = []) async throws -> PurchaseResult { throw StoreKitError.unsupported }
}
