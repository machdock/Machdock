//! Units, measurements and their formatter.

use super::found2::{any, get, put, set_any};
use super::foundation::{nsstr, str_ar};
use super::*;

struct Linear(f64, f64);

type Table = &'static [(&'static str, &'static str, f64, f64)];
/// Class, name of the base unit, units: method, symbol, factor and offset to the base unit.
const DIMENSIONS: &[(&str, &str, Table)] = &[
    ("NSUnitTemperature", "kelvin", &[("kelvin", "K", 1.0, 0.0), ("celsius", "°C", 1.0, 273.15), ("fahrenheit", "°F", 0.555_555_555_555_56, 255.372_222_222_224_27)]),
    ("NSUnitDuration", "seconds", &[
        ("hours", "hr", 3600.0, 0.0), ("minutes", "min", 60.0, 0.0), ("seconds", "s", 1.0, 0.0), ("milliseconds", "ms", 1e-3, 0.0),
        ("microseconds", "µs", 1e-6, 0.0), ("nanoseconds", "ns", 1e-9, 0.0), ("picoseconds", "ps", 1e-12, 0.0),
    ]),
    ("NSUnitLength", "meters", &[
        ("megameters", "Mm", 1e6, 0.0), ("kilometers", "km", 1e3, 0.0), ("hectometers", "hm", 1e2, 0.0), ("decameters", "dam", 10.0, 0.0),
        ("meters", "m", 1.0, 0.0), ("decimeters", "dm", 0.1, 0.0), ("centimeters", "cm", 0.01, 0.0), ("millimeters", "mm", 1e-3, 0.0),
        ("micrometers", "µm", 1e-6, 0.0), ("nanometers", "nm", 1e-9, 0.0), ("picometers", "pm", 1e-12, 0.0), ("inches", "in", 0.0254, 0.0),
        ("feet", "ft", 0.3048, 0.0), ("yards", "yd", 0.9144, 0.0), ("miles", "mi", 1609.344, 0.0), ("nauticalMiles", "NM", 1852.0, 0.0),
    ]),
    ("NSUnitMass", "kilograms", &[
        ("kilograms", "kg", 1.0, 0.0), ("grams", "g", 1e-3, 0.0), ("milligrams", "mg", 1e-6, 0.0), ("metricTons", "t", 1e3, 0.0),
        ("ounces", "oz", 0.028_349_5, 0.0), ("poundsMass", "lb", 0.453_592, 0.0), ("stones", "st", 6.350_29, 0.0),
    ]),
    ("NSUnitSpeed", "metersPerSecond", &[("metersPerSecond", "m/s", 1.0, 0.0), ("kilometersPerHour", "km/h", 0.277_778, 0.0), ("milesPerHour", "mph", 0.447_04, 0.0), ("knots", "kn", 0.514_444, 0.0)]),
    ("NSUnitAngle", "degrees", &[("degrees", "°", 1.0, 0.0), ("radians", "rad", 57.2958, 0.0), ("arcMinutes", "ʹ", 0.016_667, 0.0), ("arcSeconds", "ʺ", 0.000_277_78, 0.0), ("revolutions", "rev", 360.0, 0.0)]),
    ("NSUnitPower", "watts", &[
        ("gigawatts", "GW", 1e9, 0.0), ("megawatts", "MW", 1e6, 0.0), ("kilowatts", "kW", 1e3, 0.0), ("watts", "W", 1.0, 0.0), ("milliwatts", "mW", 1e-3, 0.0), ("microwatts", "µW", 1e-6, 0.0),
        ("horsepower", "hp", 745.7, 0.0),
    ]),
    ("NSUnitEnergy", "joules", &[("joules", "J", 1.0, 0.0), ("kilojoules", "kJ", 1e3, 0.0), ("kilocalories", "kCal", 4184.0, 0.0), ("calories", "cal", 4.184, 0.0), ("kilowattHours", "kWh", 3.6e6, 0.0)]),
    ("NSUnitElectricPotentialDifference", "volts", &[("kilovolts", "kV", 1e3, 0.0), ("volts", "V", 1.0, 0.0), ("millivolts", "mV", 1e-3, 0.0), ("microvolts", "µV", 1e-6, 0.0)]),
    ("NSUnitElectricCurrent", "amperes", &[("kiloamperes", "kA", 1e3, 0.0), ("amperes", "A", 1.0, 0.0), ("milliamperes", "mA", 1e-3, 0.0), ("microamperes", "µA", 1e-6, 0.0)]),
    ("NSUnitElectricCharge", "coulombs", &[("coulombs", "C", 1.0, 0.0), ("ampereHours", "Ah", 3600.0, 0.0), ("milliampereHours", "mAh", 3.6, 0.0)]),
    ("NSUnitElectricResistance", "ohms", &[("kiloohms", "kΩ", 1e3, 0.0), ("ohms", "Ω", 1.0, 0.0), ("milliohms", "mΩ", 1e-3, 0.0)]),
    ("NSUnitFrequency", "hertz", &[("gigahertz", "GHz", 1e9, 0.0), ("megahertz", "MHz", 1e6, 0.0), ("kilohertz", "kHz", 1e3, 0.0), ("hertz", "Hz", 1.0, 0.0), ("millihertz", "mHz", 1e-3, 0.0), ("framesPerSecond", "FPS", 1.0, 0.0)]),
    ("NSUnitPressure", "newtonsPerMetersSquared", &[
        ("newtonsPerMetersSquared", "N/m²", 1.0, 0.0), ("kilopascals", "kPa", 1e3, 0.0), ("hectopascals", "hPa", 100.0, 0.0), ("bars", "bar", 1e5, 0.0), ("millibars", "mbar", 100.0, 0.0),
        ("millimetersOfMercury", "mmHg", 133.322, 0.0), ("poundsForcePerSquareInch", "psi", 6894.76, 0.0),
    ]),
    ("NSUnitVolume", "liters", &[("liters", "L", 1.0, 0.0), ("milliliters", "mL", 1e-3, 0.0), ("centiliters", "cL", 0.01, 0.0), ("cubicMeters", "m³", 1e3, 0.0), ("gallons", "gal", 3.785_41, 0.0)]),
    ("NSUnitArea", "squareMeters", &[("squareMeters", "m²", 1.0, 0.0), ("squareKilometers", "km²", 1e6, 0.0), ("squareCentimeters", "cm²", 1e-4, 0.0), ("squareFeet", "ft²", 0.092_903, 0.0), ("hectares", "ha", 1e4, 0.0)]),
    ("NSUnitInformationStorage", "bytes", &[
        ("bytes", "byte", 1.0, 0.0), ("bits", "bit", 0.125, 0.0), ("kilobytes", "kB", 1e3, 0.0), ("megabytes", "MB", 1e6, 0.0), ("gigabytes", "GB", 1e9, 0.0), ("terabytes", "TB", 1e12, 0.0), ("petabytes", "PB", 1e15, 0.0),
        ("kibibytes", "KiB", 1024.0, 0.0), ("mebibytes", "MiB", 1_048_576.0, 0.0), ("gibibytes", "GiB", 1_073_741_824.0, 0.0), ("tebibytes", "TiB", 1_099_511_627_776.0, 0.0),
        ("kilobits", "kb", 125.0, 0.0), ("megabits", "Mb", 125e3, 0.0), ("gigabits", "Gb", 125e6, 0.0),
    ]),
    ("NSUnitIlluminance", "lux", &[("lux", "lx", 1.0, 0.0)]),
];

/// `[NSUnitLength meters]` and all the others; every unit exists once.
extern "sysv64" fn unit_named(c: usize, s: Sel) -> Id {
    static MADE: Mutex<Vec<(usize, usize, Id)>> = Mutex::new(Vec::new());
    let known = MADE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|m| m.0 == c && m.1 == s as usize).map(|m| m.2);
    if let Some(u) = known {
        return u;
    }
    let mut class = c;
    let table = loop {
        let n = class_name(class);
        if let Some(d) = DIMENSIONS.iter().find(|d| d.0 == n) {
            break d;
        }
        class = rt(|r| r.classes.get(&class).map_or(0, |i| i.sup));
        if class == 0 {
            return 0;
        }
    };
    let name = sel_name(s);
    let name = if name == "baseUnit" { table.1.to_string() } else { name };
    let Some(&(_, symbol, k, z)) = table.2.iter().find(|u| u.0 == name) else { return 0 };
    let u = create_instance(c, 0);
    put(u, "symbol", str_ar(symbol));
    let conv = create_instance(host_class("NSUnitConverterLinear"), 0);
    set_any(conv, Linear(k, z));
    put(u, "converter", conv);
    release(conv);
    MADE.lock().unwrap_or_else(|e| e.into_inner()).push((c, s as usize, u));
    u
}
extern "sysv64" fn u_init(o: Id, _s: Sel, symbol: Id) -> Id {
    put(o, "symbol", symbol);
    o
}
extern "sysv64" fn u_init_conv(o: Id, _s: Sel, symbol: Id, conv: Id) -> Id {
    put(o, "symbol", symbol);
    put(o, "converter", conv);
    o
}
extern "sysv64" fn u_symbol(o: Id, _s: Sel) -> Id {
    get(o, "symbol")
}
extern "sysv64" fn u_converter(o: Id, _s: Sel) -> Id {
    get(o, "converter")
}
extern "sysv64" fn u_equal(o: Id, _s: Sel, p: Id) -> i8 {
    (o == p || p != 0 && class_of(o) == class_of(p) && nsstr(get(o, "symbol")) == nsstr(get(p, "symbol"))) as i8
}
extern "sysv64" fn u_hash(o: Id, _s: Sel) -> usize {
    nsstr(get(o, "symbol")).bytes().fold(7, |h, b| h.wrapping_mul(31).wrapping_add(b as usize))
}

extern "sysv64" fn c_init(o: Id, _s: Sel, k: f64) -> Id {
    set_any(o, Linear(k, 0.0));
    o
}
extern "sysv64" fn c_init2(o: Id, _s: Sel, k: f64, z: f64) -> Id {
    set_any(o, Linear(k, z));
    o
}
fn linear(o: Id) -> (f64, f64) {
    any(o, |l: &mut Linear| (l.0, l.1)).unwrap_or((1.0, 0.0))
}
extern "sysv64" fn c_coefficient(o: Id, _s: Sel) -> f64 {
    linear(o).0
}
extern "sysv64" fn c_constant(o: Id, _s: Sel) -> f64 {
    linear(o).1
}
extern "sysv64" fn c_to_base(o: Id, _s: Sel, v: f64) -> f64 {
    let (k, z) = linear(o);
    v * k + z
}
extern "sysv64" fn c_from_base(o: Id, _s: Sel, v: f64) -> f64 {
    let (k, z) = linear(o);
    (v - z) / k
}

// ---------------------------------------------------------------- measurements

struct Amount(f64);

type Convert = extern "sysv64" fn(Id, Sel, f64) -> f64;
/// Asks the converter object, which may be the app's own.
fn through(conv: Id, sel: Sel, v: f64) -> f64 {
    if conv == 0 {
        return v;
    }
    // SAFETY: -baseUnitValueFromValue: and -valueFromBaseUnitValue: take and return a double.
    let f: Convert = unsafe { std::mem::transmute(imp_for(conv, sel).imp) };
    f(conv, sel, v)
}
fn converted(v: f64, from: Id, to: Id) -> f64 {
    if from == to {
        return v;
    }
    let b = through(send0(from, sel!("converter")), sel!("baseUnitValueFromValue:"), v);
    through(send0(to, sel!("converter")), sel!("valueFromBaseUnitValue:"), b)
}
fn new_measurement(v: f64, unit: Id) -> Id {
    let o = create_instance(host_class("NSMeasurement"), 0);
    m_init(o, sel!("initWithDoubleValue:unit:"), v, unit);
    autorelease(o)
}
extern "sysv64" fn m_init(o: Id, _s: Sel, v: f64, unit: Id) -> Id {
    set_any(o, Amount(v));
    put(o, "unit", unit);
    o
}
extern "sysv64" fn m_value(o: Id, _s: Sel) -> f64 {
    any(o, |a: &mut Amount| a.0).unwrap_or(0.0)
}
extern "sysv64" fn m_unit(o: Id, _s: Sel) -> Id {
    get(o, "unit")
}
extern "sysv64" fn m_can(o: Id, _s: Sel, u: Id) -> i8 {
    (class_of(get(o, "unit")) == class_of(u)) as i8
}
extern "sysv64" fn m_converted(o: Id, s: Sel, u: Id) -> Id {
    new_measurement(converted(m_value(o, s), get(o, "unit"), u), u)
}
extern "sysv64" fn m_add(o: Id, s: Sel, p: Id) -> Id {
    let u = get(o, "unit");
    new_measurement(m_value(o, s) + converted(m_value(p, s), get(p, "unit"), u), u)
}
extern "sysv64" fn m_sub(o: Id, s: Sel, p: Id) -> Id {
    let u = get(o, "unit");
    new_measurement(m_value(o, s) - converted(m_value(p, s), get(p, "unit"), u), u)
}

struct Style {
    options: u64,
    style: i64,
}
fn style(o: Id) -> (u64, i64) {
    any(o, |s: &mut Style| (s.options, s.style)).unwrap_or((0, 2))
}
fn set_style(o: Id, f: impl FnOnce(&mut Style)) {
    let (options, style) = style(o);
    let mut s = Style { options, style };
    f(&mut s);
    set_any(o, s);
}
extern "sysv64" fn f_options(o: Id, _s: Sel) -> u64 {
    style(o).0
}
extern "sysv64" fn f_set_options(o: Id, _s: Sel, v: u64) {
    set_style(o, |s| s.options = v);
}
extern "sysv64" fn f_style(o: Id, _s: Sel) -> i64 {
    style(o).1
}
extern "sysv64" fn f_set_style(o: Id, _s: Sel, v: i64) {
    set_style(o, |s| s.style = v);
}
extern "sysv64" fn f_numbers(o: Id, _s: Sel) -> Id {
    let n = get(o, "numbers");
    if n != 0 {
        return n;
    }
    let n = send0(send0(host_class("NSNumberFormatter"), sel!("alloc")), sel!("init"));
    let set = |k: Sel, v: usize| {
        send1(n, k, v);
    };
    set(sel!("setNumberStyle:"), 1);
    set(sel!("setMaximumFractionDigits:"), 3);
    put(o, "numbers", n);
    release(n);
    n
}
extern "sysv64" fn f_set_numbers(o: Id, _s: Sel, n: Id) {
    put(o, "numbers", n);
}
fn unit_text(u: Id, short: bool) -> String {
    let s = nsstr(send0(u, sel!("symbol")));
    if short { s.trim_end_matches(['C', 'F']).to_string() } else { s }
}
extern "sysv64" fn f_object(o: Id, s: Sel, m: Id) -> Id {
    if m != 0 && any(m, |_: &mut Amount| ()).is_some() { f_string(o, s, m) } else { 0 }
}
extern "sysv64" fn f_string(o: Id, s: Sel, m: Id) -> Id {
    let (options, st) = style(o);
    let (mut v, mut u) = (m_value(m, s), send0(m, sel!("unit")));
    if class_name(class_of(u)) == "NSUnitTemperature" && options & 1 == 0 {
        // the unit people use here
        let c = unit_named(host_class("NSUnitTemperature"), sel!("celsius"));
        v = converted(v, u, c);
        u = c;
    }
    let n = nsstr(send1(f_numbers(o, s), sel!("stringFromNumber:"), foundation::num_ar(foundation::Num::D(v))));
    if class_name(class_of(u)) == "NSUnitTemperature" && options & 4 != 0 {
        return str_ar(&format!("{n}°"));
    }
    let t = unit_text(u, false);
    str_ar(&if st == 1 || t == "°" { format!("{n}{t}") } else { format!("{n} {t}") })
}
extern "sysv64" fn f_unit_string(_o: Id, _s: Sel, u: Id) -> Id {
    str_ar(&unit_text(u, false))
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, $($sel:literal => $f:expr),* $(,)?) => {
            defs.push(ClassDef::new($name, Some($sup))$(.i($sel, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)))*)
        };
    }
    cls!("NSUnit": "NSObject", "initWithSymbol:" => u_init, "symbol" => u_symbol, "isEqual:" => u_equal, "hash" => u_hash);
    cls!("NSDimension": "NSUnit", "initWithSymbol:converter:" => u_init_conv, "converter" => u_converter);
    cls!("NSUnitConverter": "NSObject", "baseUnitValueFromValue:" => c_to_base, "valueFromBaseUnitValue:" => c_from_base);
    cls!("NSUnitConverterLinear": "NSUnitConverter", "initWithCoefficient:" => c_init, "initWithCoefficient:constant:" => c_init2,
        "coefficient" => c_coefficient, "constant" => c_constant);
    for (name, _, units) in DIMENSIONS {
        let mut d = ClassDef::new(name, Some("NSDimension")).c("baseUnit", crate::macrt::arm::sig::note(file!(), stringify!(unit_named), unit_named as *const () as usize));
        for u in *units {
            d = d.c(u.0, crate::macrt::arm::sig::note(file!(), stringify!(unit_named), unit_named as *const () as usize));
        }
        defs.push(d);
    }
    cls!("NSMeasurement": "NSObject", "initWithDoubleValue:unit:" => m_init, "doubleValue" => m_value, "unit" => m_unit,
        "canBeConvertedToUnit:" => m_can, "measurementByConvertingToUnit:" => m_converted, "measurementByAddingMeasurement:" => m_add,
        "measurementBySubtractingMeasurement:" => m_sub);
    cls!("NSMeasurementFormatter": "NSFormatter", "unitOptions" => f_options, "setUnitOptions:" => f_set_options, "unitStyle" => f_style,
        "setUnitStyle:" => f_set_style, "numberFormatter" => f_numbers, "setNumberFormatter:" => f_set_numbers,
        "stringFromMeasurement:" => f_string, "stringForObjectValue:" => f_object, "stringFromUnit:" => f_unit_string);
}
