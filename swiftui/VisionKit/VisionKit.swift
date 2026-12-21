// Machdock's own VisionKit: pictures are shown, text in them is not recognised.
import AppKit
import Foundation
import _Concurrency

struct NotSupported: Error {}
public final class ImageAnalysis: @unchecked Sendable { public var transcript: String { "" }; init() {} }
@objc(VKCMachdockAnalyzer) final class Dummy: NSObject {}
public final class ImageAnalyzer {
    public struct AnalysisTypes: OptionSet, Sendable {
        public let rawValue: UInt
        public init(rawValue: UInt) { self.rawValue = rawValue }
        public static var text: AnalysisTypes { .init(rawValue: 1) }
        public static var machineReadableCode: AnalysisTypes { .init(rawValue: 2) }
        public static var visualLookUp: AnalysisTypes { .init(rawValue: 4) }
    }
    public struct Configuration: Sendable { public let analysisTypes: AnalysisTypes; public var locales: [String] = []; public init(_ types: AnalysisTypes) { analysisTypes = types } }
    public init() {}
    public static var isSupported: Bool { false }
    public func analyze(_ image: NSImage, orientation: CGImagePropertyOrientation, configuration: Configuration) async throws -> ImageAnalysis { throw NotSupported() }
}
@objc(VKCImageAnalysisOverlayView) public class ImageAnalysisOverlayView: NSView {
    public struct InteractionTypes: OptionSet, Sendable {
        public let rawValue: UInt
        public init(rawValue: UInt) { self.rawValue = rawValue }
        public static var automatic: InteractionTypes { .init(rawValue: 1) }
        public static var textSelection: InteractionTypes { .init(rawValue: 2) }
    }
    final public var preferredInteractionTypes: InteractionTypes = []
    final public var selectableItemsHighlighted = false
    final public var analysis: ImageAnalysis?
}
