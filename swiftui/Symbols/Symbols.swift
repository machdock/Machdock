// Machdock's own version of the symbol effects. Machdock shows symbols without moving them, so an effect only carries its name.
import Swift

public struct SymbolEffectConfiguration: Hashable { var name: String }
public protocol SymbolEffect { var configuration: SymbolEffectConfiguration { get } }
public protocol ContentTransitionSymbolEffect {}
public protocol DiscreteSymbolEffect {}
public protocol IndefiniteSymbolEffect {}
public protocol TransitionSymbolEffect {}
public struct SymbolEffectOptions: Hashable {
    var speed = 1.0
    var count: Int?
    public struct RepeatBehavior: Hashable {
        var count: Int?
        public static var continuous: RepeatBehavior { RepeatBehavior(count: nil) }
        public static func periodic(_ count: Int? = nil, delay: Double? = nil) -> RepeatBehavior { RepeatBehavior(count: count) }
    }
    public static var `default`: SymbolEffectOptions { SymbolEffectOptions() }
    public static var repeating: SymbolEffectOptions { SymbolEffectOptions() }
    public var repeating: SymbolEffectOptions { self }
    public static var nonRepeating: SymbolEffectOptions { SymbolEffectOptions(count: 1) }
    public var nonRepeating: SymbolEffectOptions { SymbolEffectOptions(speed: speed, count: 1) }
    public static func `repeat`(_ count: Int?) -> SymbolEffectOptions { SymbolEffectOptions(count: count) }
    public func `repeat`(_ count: Int?) -> SymbolEffectOptions { SymbolEffectOptions(speed: speed, count: count) }
    public static func `repeat`(_ b: RepeatBehavior) -> SymbolEffectOptions { SymbolEffectOptions(count: b.count) }
    public func `repeat`(_ b: RepeatBehavior) -> SymbolEffectOptions { SymbolEffectOptions(speed: speed, count: b.count) }
    public static func speed(_ speed: Double) -> SymbolEffectOptions { SymbolEffectOptions(speed: speed) }
    public func speed(_ speed: Double) -> SymbolEffectOptions { SymbolEffectOptions(speed: speed, count: count) }
}
public struct PulseSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Pulse") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == PulseSymbolEffect { public static var pulse: PulseSymbolEffect { PulseSymbolEffect() } }
public struct ScaleSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Scale") }
    public var up: Self { self }
    public var down: Self { self }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == ScaleSymbolEffect { public static var scale: ScaleSymbolEffect { ScaleSymbolEffect() } }
public struct AppearSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Appear") }
    public var up: Self { self }
    public var down: Self { self }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == AppearSymbolEffect { public static var appear: AppearSymbolEffect { AppearSymbolEffect() } }
public struct BounceSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Bounce") }
    public var up: Self { self }
    public var down: Self { self }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == BounceSymbolEffect { public static var bounce: BounceSymbolEffect { BounceSymbolEffect() } }
public struct DrawOnSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "DrawOn") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == DrawOnSymbolEffect { public static var drawOn: DrawOnSymbolEffect { DrawOnSymbolEffect() } }
public struct RotateSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Rotate") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == RotateSymbolEffect { public static var rotate: RotateSymbolEffect { RotateSymbolEffect() } }
public struct WiggleSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Wiggle") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == WiggleSymbolEffect { public static var wiggle: WiggleSymbolEffect { WiggleSymbolEffect() } }
public struct BreatheSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Breathe") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == BreatheSymbolEffect { public static var breathe: BreatheSymbolEffect { BreatheSymbolEffect() } }
public struct DrawOffSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "DrawOff") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == DrawOffSymbolEffect { public static var drawOff: DrawOffSymbolEffect { DrawOffSymbolEffect() } }
public struct ReplaceSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect, ContentTransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Replace") }
    public var downUp: Self { self }
    public var upUp: Self { self }
    public var offUp: Self { self }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == ReplaceSymbolEffect { public static var replace: ReplaceSymbolEffect { ReplaceSymbolEffect() } }
public struct DisappearSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Disappear") }
    public var up: Self { self }
    public var down: Self { self }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == DisappearSymbolEffect { public static var disappear: DisappearSymbolEffect { DisappearSymbolEffect() } }
public struct VariableColorSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "VariableColor") }
    public var cumulative: Self { self }
    public var iterative: Self { self }
    public var reversing: Self { self }
    public var nonReversing: Self { self }
    public var hideInactiveLayers: Self { self }
    public var dimInactiveLayers: Self { self }
}
extension SymbolEffect where Self == VariableColorSymbolEffect { public static var variableColor: VariableColorSymbolEffect { VariableColorSymbolEffect() } }
public struct AutomaticSymbolEffect: Hashable, SymbolEffect, DiscreteSymbolEffect, IndefiniteSymbolEffect, TransitionSymbolEffect, ContentTransitionSymbolEffect {
    public init() {}
    public var configuration: SymbolEffectConfiguration { SymbolEffectConfiguration(name: "Automatic") }
    public var wholeSymbol: Self { self }
    public var byLayer: Self { self }
}
extension SymbolEffect where Self == AutomaticSymbolEffect { public static var automatic: AutomaticSymbolEffect { AutomaticSymbolEffect() } }
