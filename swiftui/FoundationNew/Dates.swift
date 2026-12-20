import Foundation
import Swift

@F public struct FormatStyleCapitalizationContext: Codable, Hashable {
    var kind: Int
    public static var unknown: Self { .init(kind: 0) }
    public static var standalone: Self { .init(kind: 1) }
    public static var listItem: Self { .init(kind: 2) }
    public static var beginningOfSentence: Self { .init(kind: 3) }
    public static var middleOfSentence: Self { .init(kind: 4) }
}
func dateText(_ d: Date, _ template: String, _ locale: Locale, _ zone: TimeZone?, pattern: String? = nil) -> String {
    let f = DateFormatter()
    f.locale = locale._bridgeToObjectiveC()
    if let z = zone { f.timeZone = z._bridgeToObjectiveC() }
    if let p = pattern { f.dateFormat = p as NSString } else { f.setLocalizedDateFormatFromTemplate(template as NSString) }
    return f.string(from: d._bridgeToObjectiveC()) as String
}

@F extension Date {
    public static var now: Date { Date() }
    public static func >= (a: Date, b: Date) -> Bool { !(a < b) }

    public struct FormatStyle: Codable, Hashable {
        var template: String
        public var locale: Locale
        public var timeZone: TimeZone
        public var calendar: Calendar
        public var capitalizationContext: FormatStyleCapitalizationContext
        public init(date: DateStyle? = nil, time: TimeStyle? = nil, locale: Locale = .autoupdatingCurrent, calendar: Calendar = .autoupdatingCurrent, timeZone: TimeZone = .autoupdatingCurrent, capitalizationContext: FormatStyleCapitalizationContext = .unknown) {
            template = (date?.template ?? "") + (time?.template ?? "")
            self.locale = locale; self.calendar = calendar; self.timeZone = timeZone; self.capitalizationContext = capitalizationContext
        }
        public struct DateStyle: Codable, Hashable {
            var template: String
            public static var omitted: DateStyle { .init(template: "") }
            public static var numeric: DateStyle { .init(template: "yMd") }
            public static var abbreviated: DateStyle { .init(template: "yMMMd") }
            public static var long: DateStyle { .init(template: "yMMMMd") }
            public static var complete: DateStyle { .init(template: "yMMMMEEEEd") }
        }
        public struct TimeStyle: Codable, Hashable {
            var template: String
            public static var omitted: TimeStyle { .init(template: "") }
            public static var shortened: TimeStyle { .init(template: "jmm") }
            public static var standard: TimeStyle { .init(template: "jmmss") }
            public static var complete: TimeStyle { .init(template: "jmmssz") }
        }
        public struct Symbol: Hashable {
            var s: String
            public struct Era: Hashable { var s: String; public static var abbreviated: Era { .init(s: "G") }; public static var wide: Era { .init(s: "GGGG") }; public static var narrow: Era { .init(s: "GGGGG") } }
            public struct Year: Hashable {
                var s: String
                public static var defaultDigits: Year { .init(s: "y") }
                public static var twoDigits: Year { .init(s: "yy") }
                public static func padded(_ length: Int) -> Year { .init(s: String(repeating: "y", count: length)) }
                public static var extendedYear: Year { .init(s: "u") }
            }
            public struct Quarter: Hashable { var s: String; public static var oneDigit: Quarter { .init(s: "Q") }; public static var twoDigits: Quarter { .init(s: "QQ") }; public static var abbreviated: Quarter { .init(s: "QQQ") }; public static var wide: Quarter { .init(s: "QQQQ") }; public static var narrow: Quarter { .init(s: "QQQQQ") } }
            public struct Month: Hashable {
                var s: String
                public static var defaultDigits: Month { .init(s: "M") }
                public static var twoDigits: Month { .init(s: "MM") }
                public static var abbreviated: Month { .init(s: "MMM") }
                public static var wide: Month { .init(s: "MMMM") }
                public static var narrow: Month { .init(s: "MMMMM") }
            }
            public struct Week: Hashable { var s: String; public static var defaultDigits: Week { .init(s: "w") }; public static var twoDigits: Week { .init(s: "ww") }; public static var weekOfMonth: Week { .init(s: "W") } }
            public struct Day: Hashable {
                var s: String
                public static var defaultDigits: Day { .init(s: "d") }
                public static var twoDigits: Day { .init(s: "dd") }
                public static var ordinalOfDayInMonth: Day { .init(s: "F") }
            }
            public struct DayOfYear: Hashable { var s: String; public static var defaultDigits: DayOfYear { .init(s: "D") }; public static var twoDigits: DayOfYear { .init(s: "DD") }; public static var threeDigits: DayOfYear { .init(s: "DDD") } }
            public struct Weekday: Hashable {
                var s: String
                public static var abbreviated: Weekday { .init(s: "EEE") }
                public static var wide: Weekday { .init(s: "EEEE") }
                public static var narrow: Weekday { .init(s: "EEEEE") }
                public static var short: Weekday { .init(s: "EEEEEE") }
                public static var oneDigit: Weekday { .init(s: "e") }
                public static var twoDigits: Weekday { .init(s: "ee") }
            }
            public struct Hour: Hashable {
                var s: String
                public struct AMPMStyle: Codable, Hashable {
                    var kind: Int
                    public static var omitted: AMPMStyle { .init(kind: 0) }
                    public static var narrow: AMPMStyle { .init(kind: 1) }
                    public static var abbreviated: AMPMStyle { .init(kind: 1) }
                    public static var wide: AMPMStyle { .init(kind: 1) }
                }
                public static func defaultDigits(amPM: AMPMStyle) -> Hour { .init(s: amPM.kind == 0 ? "J" : "j") }
                public static func twoDigits(amPM: AMPMStyle) -> Hour { .init(s: amPM.kind == 0 ? "JJ" : "jj") }
                public static func conversationalDefaultDigits(amPM: AMPMStyle) -> Hour { defaultDigits(amPM: amPM) }
                public static func conversationalTwoDigits(amPM: AMPMStyle) -> Hour { twoDigits(amPM: amPM) }
            }
            public struct Minute: Hashable { var s: String; public static var defaultDigits: Minute { .init(s: "m") }; public static var twoDigits: Minute { .init(s: "mm") } }
            public struct Second: Hashable { var s: String; public static var defaultDigits: Second { .init(s: "s") }; public static var twoDigits: Second { .init(s: "ss") } }
            public struct SecondFraction: Hashable { var s: String; public static func fractional(_ n: Int) -> SecondFraction { .init(s: String(repeating: "S", count: n)) }; public static func milliseconds(_ n: Int) -> SecondFraction { .init(s: String(repeating: "S", count: n)) } }
            public struct TimeZone: Hashable {
                var s: String
                public enum Width: Int, Codable, Hashable { case short, long }
                public static func specificName(_ w: Width) -> TimeZone { .init(s: w == .short ? "z" : "zzzz") }
                public static func genericName(_ w: Width) -> TimeZone { .init(s: w == .short ? "v" : "vvvv") }
                public static func localizedGMT(_ w: Width) -> TimeZone { .init(s: w == .short ? "O" : "OOOO") }
                public static func iso8601(_ w: Width) -> TimeZone { .init(s: w == .short ? "Z" : "ZZZZZ") }
            }
        }
        func adding(_ s: String) -> Self { var x = self; x.template += s; return x }
        public func era(_ f: Symbol.Era = .abbreviated) -> Self { adding(f.s) }
        public func year(_ f: Symbol.Year = .defaultDigits) -> Self { adding(f.s) }
        public func quarter(_ f: Symbol.Quarter = .abbreviated) -> Self { adding(f.s) }
        public func month(_ f: Symbol.Month = .abbreviated) -> Self { adding(f.s) }
        public func week(_ f: Symbol.Week = .defaultDigits) -> Self { adding(f.s) }
        public func day(_ f: Symbol.Day = .defaultDigits) -> Self { adding(f.s) }
        public func dayOfYear(_ f: Symbol.DayOfYear = .defaultDigits) -> Self { adding(f.s) }
        public func weekday(_ f: Symbol.Weekday = .abbreviated) -> Self { adding(f.s) }
        public func hour(_ f: Symbol.Hour = .defaultDigits(amPM: .abbreviated)) -> Self { adding(f.s) }
        public func minute(_ f: Symbol.Minute = .defaultDigits) -> Self { adding(f.s) }
        public func second(_ f: Symbol.Second = .defaultDigits) -> Self { adding(f.s) }
        public func secondFraction(_ f: Symbol.SecondFraction) -> Self { adding(f.s) }
        public func timeZone(_ f: Symbol.TimeZone = .specificName(.short)) -> Self { adding(f.s) }
    }
    public func formatted() -> String { dateText(self, "yMdjmm", .autoupdatingCurrent, nil) }
    public func formatted(date: FormatStyle.DateStyle, time: FormatStyle.TimeStyle) -> String { FormatStyle(date: date, time: time).format(self) }
    public func formatted<F>(_ format: F) -> F.FormatOutput where F: FoundationNew.FormatStyle, F.FormatInput == Date { format.format(self) }
    public init<T>(_ value: T.ParseInput, strategy: T) throws where T: ParseStrategy, T.ParseOutput == Date { self = try strategy.parse(value) }
}
@F extension Date.FormatStyle: FormatStyle {
    public func format(_ value: Date) -> String { dateText(value, template.isEmpty ? "yMdjmm" : template, locale, timeZone) }
    public func locale(_ locale: Locale) -> Self { var s = self; s.locale = locale; return s }
}
@F extension Date.FormatStyle: ParseStrategy {
    public func parse(_ value: String) throws -> Date {
        let f = DateFormatter()
        f.locale = locale._bridgeToObjectiveC(); f.timeZone = timeZone._bridgeToObjectiveC()
        f.setLocalizedDateFormatFromTemplate((template.isEmpty ? "yMdjmm" : template) as NSString)
        guard let d = f.date(from: value as NSString) else { throw ParseError(text: value) }
        return Date._unconditionallyBridgeFromObjectiveC(d)
    }
}
@F extension Date.FormatStyle: ParseableFormatStyle { public var parseStrategy: Date.FormatStyle { self } }
@F extension FormatStyle where Self == Date.FormatStyle { public static var dateTime: Date.FormatStyle { Date.FormatStyle() } }

@F extension Date {
    public struct ISO8601FormatStyle: Codable, Hashable {
        public enum TimeZoneSeparator: String, Codable { case colon = ":", omitted = "" }
        public enum DateSeparator: String, Codable { case dash = "-", omitted = "" }
        public enum TimeSeparator: String, Codable { case colon = ":", omitted = "" }
        public enum DateTimeSeparator: String, Codable { case space = " ", standard = "'T'" }
        public private(set) var timeSeparator: TimeSeparator
        public private(set) var includingFractionalSeconds: Bool
        public private(set) var timeZoneSeparator: TimeZoneSeparator
        public private(set) var dateSeparator: DateSeparator
        public private(set) var dateTimeSeparator: DateTimeSeparator
        public var timeZone: TimeZone
        /// 1 year, 2 month, 4 week, 8 day, 16 time, 32 zone; 0 means the usual full form.
        var fields = 0
        public init(dateSeparator: DateSeparator = .dash, dateTimeSeparator: DateTimeSeparator = .standard, timeSeparator: TimeSeparator = .colon, timeZoneSeparator: TimeZoneSeparator = .omitted, includingFractionalSeconds: Bool = false, timeZone: TimeZone = TimeZone(secondsFromGMT: 0)!) {
            self.dateSeparator = dateSeparator; self.dateTimeSeparator = dateTimeSeparator; self.timeSeparator = timeSeparator
            self.timeZoneSeparator = timeZoneSeparator; self.includingFractionalSeconds = includingFractionalSeconds; self.timeZone = timeZone
        }
        func with(_ f: (inout Self) -> Void) -> Self { var s = self; f(&s); return s }
        public func year() -> Self { with { $0.fields |= 1 } }
        public func month() -> Self { with { $0.fields |= 2 } }
        public func weekOfYear() -> Self { with { $0.fields |= 4 } }
        public func day() -> Self { with { $0.fields |= 8 } }
        public func time(includingFractionalSeconds: Bool) -> Self { with { $0.fields |= 16; $0.includingFractionalSeconds = includingFractionalSeconds } }
        public func timeZone(separator: TimeZoneSeparator) -> Self { with { $0.fields |= 32; $0.timeZoneSeparator = separator } }
        public func dateSeparator(_ s: DateSeparator) -> Self { with { $0.dateSeparator = s } }
        public func dateTimeSeparator(_ s: DateTimeSeparator) -> Self { with { $0.dateTimeSeparator = s } }
        public func timeSeparator(_ s: TimeSeparator) -> Self { with { $0.timeSeparator = s } }
        public func timeZoneSeparator(_ s: TimeZoneSeparator) -> Self { with { $0.timeZoneSeparator = s } }
    }
    public func ISO8601Format(_ style: ISO8601FormatStyle = .init()) -> String { style.format(self) }
}
func pad(_ v: Int, _ n: Int) -> String { let s = String(v); return s.count < n ? String(repeating: "0", count: n - s.count) + s : s }
/// Calendar date for days since 1 January 1970 and back.
func civil(_ days: Int) -> (Int, Int, Int) {
    let z = days + 719468, era = (z >= 0 ? z : z - 146096) / 146097, doe = z - era * 146097
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365, doy = doe - (365 * yoe + yoe / 4 - yoe / 100), mp = (5 * doy + 2) / 153
    let m = mp < 10 ? mp + 3 : mp - 9
    return (yoe + era * 400 + (m <= 2 ? 1 : 0), m, doy - (153 * mp + 2) / 5 + 1)
}
func days(_ y0: Int, _ m: Int, _ d: Int) -> Int {
    let y = m <= 2 ? y0 - 1 : y0, era = (y >= 0 ? y : y - 399) / 400, yoe = y - era * 400
    let doy = (153 * (m > 2 ? m - 3 : m + 9) + 2) / 5 + d - 1
    return era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
@F extension Date.ISO8601FormatStyle: FormatStyle {
    public func format(_ value: Date) -> String {
        let offset = timeZone.secondsFromGMT(for: value)
        let t = value.timeIntervalSince1970 + Double(offset), milli = Int((t * 1000).rounded(.down)), secs = Int((Double(milli) / 1000).rounded(.down))
        let day = Int((Double(secs) / 86400).rounded(.down)), rest = secs - day * 86400, (y, m, d) = civil(day)
        let f = fields == 0 ? 1 | 2 | 8 | 16 | 32 : fields & 16 != 0 && fields & 15 == 0 ? fields | 11 : fields
        var date: [String] = []
        if f & 1 != 0 { date.append(pad(y, 4)) }
        if f & 2 != 0 { date.append(pad(m, 2)) }
        if f & 8 != 0 { date.append(pad(d, 2)) }
        var out = date.joined(separator: dateSeparator.rawValue)
        if f & 16 != 0 {
            if !out.isEmpty { out += dateTimeSeparator == .space ? " " : "T" }
            out += [pad(rest / 3600, 2), pad(rest / 60 % 60, 2), pad(rest % 60, 2)].joined(separator: timeSeparator.rawValue)
            if includingFractionalSeconds { out += "." + pad(milli - secs * 1000, 3) }
        }
        if f & 32 != 0 { out += offset == 0 ? "Z" : (offset < 0 ? "-" : "+") + pad(abs(offset) / 3600, 2) + timeZoneSeparator.rawValue + pad(abs(offset) / 60 % 60, 2) }
        return out
    }
}
@F extension Date.ISO8601FormatStyle: ParseStrategy {
    public func parse(_ value: String) throws -> Date {
        var n: [Int] = [], now = "", frac = 0.0, zone = 0
        var rest = Substring(value)
        for len in [4, 2, 2, 2, 2, 2] {
            while let c = rest.first, !c.isNumber { if c == "Z" || c == "+" { break }; rest.removeFirst() }
            now = String(rest.prefix(len))
            guard now.count == len, let v = Int(now) else { break }
            n.append(v); rest = rest.dropFirst(len)
        }
        guard n.count >= 3 else { throw ParseError(text: value) }
        if rest.first == "." { let d = rest.dropFirst().prefix { $0.isNumber }; frac = Double("0." + d) ?? 0; rest = rest.dropFirst(d.count + 1) }
        if let c = rest.first, c == "+" || c == "-" { let d = rest.dropFirst().filter { $0.isNumber }; if let v = Int(d.prefix(2)) { zone = (v * 3600 + (Int(d.dropFirst(2).prefix(2)) ?? 0) * 60) * (c == "-" ? -1 : 1) } }
        while n.count < 6 { n.append(0) }
        let t = days(n[0], n[1], n[2]) * 86400 + n[3] * 3600 + n[4] * 60 + n[5] - zone
        return Date(timeIntervalSinceReferenceDate: Double(t) + frac - 978307200)
    }
}
@F extension Date.ISO8601FormatStyle: ParseableFormatStyle { public var parseStrategy: Self { self } }
@F extension FormatStyle where Self == Date.ISO8601FormatStyle { public static var iso8601: Self { .init() } }
@F extension ParseStrategy where Self == Date.ISO8601FormatStyle { public static var iso8601: Self { .init() } }

@F extension Date {
    public struct RelativeFormatStyle: Codable, Hashable {
        public struct Presentation: Codable, Hashable { var named: Bool; public static var numeric: Presentation { .init(named: false) }; public static var named: Presentation { .init(named: true) } }
        public struct UnitsStyle: Codable, Hashable { var kind: Int; public static var wide: UnitsStyle { .init(kind: 0) }; public static var spellOut: UnitsStyle { .init(kind: 0) }; public static var abbreviated: UnitsStyle { .init(kind: 1) }; public static var narrow: UnitsStyle { .init(kind: 2) } }
        public var presentation: Presentation
        public var unitsStyle: UnitsStyle
        public var capitalizationContext: FormatStyleCapitalizationContext
        public var locale: Locale
        public var calendar: Calendar
        public init(presentation: Presentation = .numeric, unitsStyle: UnitsStyle = .wide, locale: Locale = .autoupdatingCurrent, calendar: Calendar = .autoupdatingCurrent, capitalizationContext: FormatStyleCapitalizationContext = .unknown) {
            self.presentation = presentation; self.unitsStyle = unitsStyle; self.locale = locale; self.calendar = calendar; self.capitalizationContext = capitalizationContext
        }
    }
}
@F extension Date.RelativeFormatStyle: FormatStyle {
    public func format(_ d: Date) -> String {
        let diff = d.timeIntervalSinceReferenceDate - Date().timeIntervalSinceReferenceDate, a = abs(diff), de = locale.languageCode == "de"
        let all: [(Double, String, String, String, String)] = [(31536000, "year", "years", "Jahr", "Jahren"), (2592000, "month", "months", "Monat", "Monaten"), (604800, "week", "weeks", "Woche", "Wochen"),
            (86400, "day", "days", "Tag", "Tagen"), (3600, "hour", "hours", "Stunde", "Stunden"), (60, "minute", "minutes", "Minute", "Minuten"), (1, "second", "seconds", "Sekunde", "Sekunden")]
        let u = all.first { a >= $0.0 } ?? all[6], n = Int(a / u.0)
        if presentation.named, u.0 == 86400, n == 1 { return diff < 0 ? (de ? "gestern" : "yesterday") : (de ? "morgen" : "tomorrow") }
        if presentation.named, n == 0 { return de ? "jetzt" : "now" }
        let w = de ? (n == 1 ? u.3 : u.4) : (n == 1 ? u.1 : u.2)
        return de ? "\(diff > 0 ? "in" : "vor") \(n) \(w)" : diff > 0 ? "in \(n) \(w)" : "\(n) \(w) ago"
    }
    public func locale(_ locale: Locale) -> Self { var s = self; s.locale = locale; return s }
}
@F extension FormatStyle where Self == Date.RelativeFormatStyle {
    public static func relative(presentation: Date.RelativeFormatStyle.Presentation, unitsStyle: Date.RelativeFormatStyle.UnitsStyle = .wide) -> Self { Self(presentation: presentation, unitsStyle: unitsStyle) }
}

// MARK: durations

@F extension Duration {
    public struct TimeFormatStyle: Codable, Hashable {
        public struct Pattern: Codable, Hashable {
            var hours: Bool, seconds: Bool, pad: Int, fraction: Int
            public static var hourMinute: Pattern { .init(hours: true, seconds: false, pad: 1, fraction: 0) }
            public static func hourMinute(padHourToLength: Int, roundSeconds: FloatingPointRoundingRule = .toNearestOrEven) -> Pattern { .init(hours: true, seconds: false, pad: padHourToLength, fraction: 0) }
            public static var hourMinuteSecond: Pattern { .init(hours: true, seconds: true, pad: 1, fraction: 0) }
            public static func hourMinuteSecond(padHourToLength: Int, fractionalSecondsLength: Int = 0, roundFractionalSeconds: FloatingPointRoundingRule = .toNearestOrEven) -> Pattern { .init(hours: true, seconds: true, pad: padHourToLength, fraction: fractionalSecondsLength) }
            public static var minuteSecond: Pattern { .init(hours: false, seconds: true, pad: 1, fraction: 0) }
            public static func minuteSecond(padMinuteToLength: Int, fractionalSecondsLength: Int = 0, roundFractionalSeconds: FloatingPointRoundingRule = .toNearestOrEven) -> Pattern { .init(hours: false, seconds: true, pad: padMinuteToLength, fraction: fractionalSecondsLength) }
        }
        public var pattern: Pattern
        public var locale: Locale
        public init(pattern: Pattern, locale: Locale = .autoupdatingCurrent) { self.pattern = pattern; self.locale = locale }
    }
    var inSeconds: Double { let c = components; return Double(c.seconds) + Double(c.attoseconds) / 1e18 }
    public func formatted<S>(_ v: S) -> S.FormatOutput where S: FormatStyle, S.FormatInput == Duration { v.format(self) }
    public func formatted() -> String { TimeFormatStyle(pattern: .hourMinuteSecond).format(self) }

    public struct UnitsFormatStyle: Codable, Hashable {
        public struct Unit: Codable, Hashable {
            var size: Double, name: String, short: String, narrow: String
            public static var weeks: Unit { .init(size: 604800, name: "week", short: "wk", narrow: "w") }
            public static var days: Unit { .init(size: 86400, name: "day", short: "day", narrow: "d") }
            public static var hours: Unit { .init(size: 3600, name: "hour", short: "hr", narrow: "h") }
            public static var minutes: Unit { .init(size: 60, name: "minute", short: "min", narrow: "m") }
            public static var seconds: Unit { .init(size: 1, name: "second", short: "sec", narrow: "s") }
            public static var milliseconds: Unit { .init(size: 1e-3, name: "millisecond", short: "ms", narrow: "ms") }
            public static var microseconds: Unit { .init(size: 1e-6, name: "microsecond", short: "μs", narrow: "μs") }
            public static var nanoseconds: Unit { .init(size: 1e-9, name: "nanosecond", short: "ns", narrow: "ns") }
        }
        public struct UnitWidth: Codable, Hashable {
            var kind: Int
            public static var wide: UnitWidth { .init(kind: 0) }
            public static var abbreviated: UnitWidth { .init(kind: 1) }
            public static var condensedAbbreviated: UnitWidth { .init(kind: 2) }
            public static var narrow: UnitWidth { .init(kind: 3) }
        }
        public struct ZeroValueUnitsDisplayStrategy: Codable, Hashable {
            public var length: Int
            public static var hide: Self { .init(length: 0) }
            public static func show(length: Int) -> Self { .init(length: length) }
        }
        public struct FractionalPartDisplayStrategy: Codable, Hashable {
            public var minimumLength: Int
            public var maximumLength: Int
            var ruleIndex = 0
            public var increment: Double?
            public init(lengthLimits: some RangeExpression<Int>, roundingRule: FloatingPointRoundingRule = .toNearestOrEven, roundingIncrement: Double? = nil) {
                let r = lengthLimits.relative(to: 0..<20); minimumLength = r.lowerBound; maximumLength = r.upperBound - 1; ruleIndex = NumberShape.number(roundingRule); increment = roundingIncrement
            }
            public static var hide: Self { .init(lengthLimits: 0...0) }
            public static func hide(rounded: FloatingPointRoundingRule) -> Self { .init(lengthLimits: 0...0, roundingRule: rounded) }
            public static func show(length: Int, rounded: FloatingPointRoundingRule = .toNearestOrEven, increment: Double? = nil) -> Self { .init(lengthLimits: length...length, roundingRule: rounded, roundingIncrement: increment) }
        }
        public var locale: Locale
        public var allowedUnits: Set<Unit>
        public var unitWidth: UnitWidth
        public var maximumUnitCount: Int?
        public var zeroValueUnitsDisplay: ZeroValueUnitsDisplayStrategy
        public var fractionalPartDisplay: FractionalPartDisplayStrategy
        var valueLength: Int?
        public init(allowedUnits: Set<Unit>, width: UnitWidth, maximumUnitCount: Int? = nil, zeroValueUnits: ZeroValueUnitsDisplayStrategy = .hide, valueLength: Int? = nil, fractionalPart: FractionalPartDisplayStrategy = .hide) {
            self.allowedUnits = allowedUnits; unitWidth = width; self.maximumUnitCount = maximumUnitCount; zeroValueUnitsDisplay = zeroValueUnits; self.valueLength = valueLength; fractionalPartDisplay = fractionalPart; locale = .autoupdatingCurrent
        }
    }
}
@F extension Duration.TimeFormatStyle: FormatStyle {
    public func format(_ value: Duration) -> String {
        var t = value.inSeconds
        let neg = t < 0; t = abs(t)
        var p = 1.0; for _ in 0..<pattern.fraction { p *= 10 }
        t = pattern.seconds ? (t * p).rounded() / p : (t / 60).rounded() * 60
        let whole = Int(t), s = whole % 60
        var out = pattern.hours ? pad(whole / 3600, pattern.pad) + ":" + pad(whole / 60 % 60, 2) : pad(whole / 60, pattern.pad)
        if pattern.seconds { out += ":" + pad(s, 2) }
        if pattern.seconds, pattern.fraction > 0 { out += (locale.decimalSeparator ?? ".") + pad(Int(((t - Double(whole)) * p).rounded()), pattern.fraction) }
        return neg ? "-" + out : out
    }
    public func locale(_ locale: Locale) -> Self { var s = self; s.locale = locale; return s }
}
@F extension Duration.UnitsFormatStyle: FormatStyle {
    public func format(_ value: Duration) -> String {
        let units = allowedUnits.sorted { $0.size > $1.size }
        guard let least = units.last else { return "" }
        var t = abs(value.inSeconds), parts: [String] = []
        let de = locale.languageCode == "de"
        for (i, u) in units.enumerated() {
            let last = i == units.count - 1 || parts.count + 1 == maximumUnitCount
            let n = last ? t / u.size : (t / u.size + 1e-9).rounded(.down)
            t -= last ? 0 : n * u.size
            var s = NumberShape(locale: locale)
            s.digits = .init(intMin: valueLength, fracMin: last ? fractionalPartDisplay.minimumLength : 0, fracMax: last ? fractionalPartDisplay.maximumLength : 0)
            s.rule = last ? fractionalPartDisplay.ruleIndex : 0
            let text = s.text(n, whole: false), zero = !text.contains { $0.isNumber && $0 != "0" }
            if zero, zeroValueUnitsDisplay.length == 0, !(u == least && parts.isEmpty) { if last { break }; continue }
            let german = ["week": ("Woche", "Wochen"), "day": ("Tag", "Tage"), "hour": ("Stunde", "Stunden"), "minute": ("Minute", "Minuten"), "second": ("Sekunde", "Sekunden")]
            switch unitWidth.kind {
            case 0: let g = german[u.name]; parts.append(text + " " + (de && g != nil ? (text == "1" ? g!.0 : g!.1) : u.name + (text == "1" ? "" : "s")))
            case 1: parts.append(text + " " + (u.name == "day" && text != "1" ? "days" : de && u.name == "hour" ? "Std." : de && u.name == "minute" ? "Min." : de && u.name == "second" ? "Sek." : u.short))
            default: parts.append(text + u.narrow)
            }
            if last { break }
        }
        return (value.inSeconds < 0 ? "-" : "") + parts.joined(separator: unitWidth.kind < 2 ? ", " : " ")
    }
    public func locale(_ locale: Locale) -> Self { var s = self; s.locale = locale; return s }
}
@F extension FormatStyle where Self == Duration.TimeFormatStyle { public static func time(pattern: Duration.TimeFormatStyle.Pattern) -> Self { Self(pattern: pattern) } }
@F extension FormatStyle where Self == Duration.UnitsFormatStyle {
    public static func units(allowed units: Set<Duration.UnitsFormatStyle.Unit> = [.hours, .minutes, .seconds], width: Duration.UnitsFormatStyle.UnitWidth = .abbreviated, maximumUnitCount: Int? = nil, zeroValueUnits: Duration.UnitsFormatStyle.ZeroValueUnitsDisplayStrategy = .hide, valueLength: Int? = nil, fractionalPart: Duration.UnitsFormatStyle.FractionalPartDisplayStrategy = .hide) -> Self {
        Self(allowedUnits: units, width: width, maximumUnitCount: maximumUnitCount, zeroValueUnits: zeroValueUnits, valueLength: valueLength, fractionalPart: fractionalPart)
    }
}
