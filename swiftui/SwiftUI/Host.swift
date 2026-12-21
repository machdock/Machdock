// Layout, drawing and events. Everything is painted into one canvas view that Machdock provides;
// only text fields are real controls.

import Observation

// MARK: functions of Machdock (src/macrt/objc/swiftui.rs)

typealias WMCallback = @convention(c) (UnsafeRawPointer, Int32, UnsafePointer<CChar>, UnsafePointer<CChar>) -> Void
@_silgen_name("wm_log") func wm_log(_ s: UnsafePointer<CChar>)
@_silgen_name("wm_translate") func wm_translate(_ s: UnsafePointer<CChar>) -> UnsafePointer<CChar>
@_silgen_name("wm_color_ns") func wm_color_ns(_ c: UnsafeRawPointer, _ out: UnsafeMutablePointer<Double>)
@_silgen_name("wm_color_named") func wm_color_named(_ n: UnsafePointer<CChar>, _ out: UnsafeMutablePointer<Double>) -> Int32
@_silgen_name("wm_text_size") func wm_text_size(_ s: UnsafePointer<CChar>, _ size: Double, _ flags: Int32, _ maxWidth: Double, _ out: UnsafeMutablePointer<Double>)
@_silgen_name("wm_image_size") func wm_image_size(_ s: UnsafePointer<CChar>, _ system: Int32, _ size: Double, _ out: UnsafeMutablePointer<Double>)
@_silgen_name("wm_canvas") func wm_canvas(_ ctx: UnsafeRawPointer, _ f: WMCallback) -> UnsafeMutableRawPointer
@_silgen_name("wm_forget") func wm_forget(_ v: UnsafeRawPointer)
@_silgen_name("wm_bounds") func wm_bounds(_ v: UnsafeRawPointer, _ out: UnsafeMutablePointer<Double>)
@_silgen_name("wm_begin") func wm_begin(_ v: UnsafeRawPointer)
@_silgen_name("wm_end") func wm_end(_ v: UnsafeRawPointer)
@_silgen_name("wm_fill") func wm_fill(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ radius: Double, _ color: UnsafePointer<Double>, _ line: Double)
@_silgen_name("wm_text") func wm_text(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ s: UnsafePointer<CChar>, _ size: Double, _ flags: Int32, _ color: UnsafePointer<Double>)
@_silgen_name("wm_image") func wm_image(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ s: UnsafePointer<CChar>, _ system: Int32, _ color: UnsafePointer<Double>)
@_silgen_name("wm_clip") func wm_clip(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ on: Int32)
@_silgen_name("wm_hit") func wm_hit(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ id: UnsafePointer<CChar>, _ flags: Int32, _ tip: UnsafePointer<CChar>)
@_silgen_name("wm_field") func wm_field(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ id: UnsafePointer<CChar>, _ text: UnsafePointer<CChar>, _ prompt: UnsafePointer<CChar>, _ size: Double, _ flags: Int32)
@_silgen_name("wm_later") func wm_later(_ ctx: UnsafeRawPointer, _ f: WMCallback, _ kind: Int32)
@_silgen_name("wm_menu_begin") func wm_menu_begin()
@_silgen_name("wm_menu_item") func wm_menu_item(_ title: UnsafePointer<CChar>, _ tag: Int32, _ flags: Int32)
@_silgen_name("wm_menu_run") func wm_menu_run(_ v: UnsafeRawPointer, _ x: Double, _ y: Double) -> Int32
@_silgen_name("wm_alert") func wm_alert(_ title: UnsafePointer<CChar>, _ text: UnsafePointer<CChar>, _ a: UnsafePointer<CChar>, _ b: UnsafePointer<CChar>) -> Int32

@_silgen_name("wm_push") func wm_push(_ v: UnsafeRawPointer, _ aff: UnsafePointer<Double>, _ alpha: Double)
@_silgen_name("wm_pop") func wm_pop(_ v: UnsafeRawPointer)
@_silgen_name("wm_clip_path") func wm_clip_path(_ v: UnsafeRawPointer, _ p: UnsafePointer<Double>, _ n: Int32)
@_silgen_name("wm_path") func wm_path(_ v: UnsafeRawPointer, _ p: UnsafePointer<Double>, _ n: Int32, _ paint: UnsafePointer<Double>, _ pn: Int32, _ even: Int32, _ line: UnsafePointer<Double>?, _ ln: Int32)
@_silgen_name("wm_path_make") func wm_path_make(_ p: UnsafePointer<Double>, _ n: Int32) -> UnsafeMutableRawPointer
@_silgen_name("wm_path_read") func wm_path_read(_ p: UnsafeRawPointer, _ out: UnsafeMutablePointer<Double>?, _ n: Int32) -> Int32
typealias WMTask = @convention(c) (UnsafeMutableRawPointer) -> Void
@_silgen_name("wm_after") func wm_after(_ seconds: Double, _ f: WMTask, _ p: UnsafeMutableRawPointer)
/// Puts a real view at a place of the canvas (below nothing, above everything painted).
@_silgen_name("wm_host") func wm_host(_ v: UnsafeRawPointer, _ view: UnsafeRawPointer, _ r: UnsafePointer<Double>)
@_silgen_name("wm_natural") func wm_natural(_ view: UnsafeRawPointer, _ out: UnsafeMutablePointer<Double>)
@_silgen_name("wm_image_ns") func wm_image_ns(_ v: UnsafeRawPointer, _ r: UnsafePointer<Double>, _ image: UnsafeRawPointer, _ template: Int32, _ color: UnsafePointer<Double>)
@_silgen_name("wm_image_ns_size") func wm_image_ns_size(_ image: UnsafeRawPointer, _ out: UnsafeMutablePointer<Double>?) -> Int32
@_silgen_name("wm_focus") func wm_focus(_ v: UnsafeRawPointer, _ id: UnsafePointer<CChar>)
@_silgen_name("wm_render_image") func wm_render_image(_ v: UnsafeRawPointer, _ w: Double, _ h: Double, _ scale: Double) -> UnsafeMutableRawPointer?
@_silgen_name("wm_key_used") func wm_key_used()
@_silgen_name("wm_copy") func wm_copy(_ s: UnsafePointer<CChar>)
@_silgen_name("wm_shown") func wm_shown(_ v: UnsafeRawPointer) -> Int32

/// Runs `f` on the main thread, after `after` seconds.
func onMain(after: Double = 0, _ f: @escaping () -> Void) {
    final class Job { let f: () -> Void; init(_ f: @escaping () -> Void) { self.f = f } }
    wm_after(after, { p in Unmanaged<Job>.fromOpaque(p).takeRetainedValue().f() }, Unmanaged.passRetained(Job(f)).toOpaque())
}

@_silgen_name("wm_default_log") func wm_default_log() -> UnsafeRawPointer
func log(_ s: String) { wm_log(s) }
func translated(_ s: String) -> String { String(cString: wm_translate(s)) }

struct R { var x = 0.0, y = 0.0, w = 0.0, h = 0.0; var list: [Double] { [x, y, w, h] } }
struct Sz { var w = 0.0, h = 0.0 }
struct Prop { var w: Double?, h: Double? }
extension RGBA { var list: [Double] { [r, g, b, a] } }

func textSize(_ s: String, _ f: AnyFontBox, _ maxW: Double) -> Sz {
    var o = [0.0, 0.0]
    wm_text_size(s, f.size, f.flags, maxW, &o)
    return Sz(w: o[0], h: o[1])
}
/// Place something of size `s` inside `r`.
func aligned(_ s: Sz, _ r: R, _ a: Alignment) -> R {
    R(x: r.x + a.horizontal.key.value(ViewDimensions(w: r.w - s.w, h: 0), true).native, y: r.y + a.vertical.key.value(ViewDimensions(w: 0, h: r.h - s.h), false).native, w: s.w, h: s.h)
}

// MARK: nodes

class Node {
    /// Nested stacks ask for the same sizes again and again: without this memory the work
    /// doubles with every level.
    private var known: [(Prop, Sz)] = []
    final func size(_ p: Prop) -> Sz {
        for k in known where k.0.w == p.w && k.0.h == p.h { return k.1 }
        let s = measured(p)
        if known.count < 24 { known.append((p, s)) }
        return s
    }
    func measured(_ p: Prop) -> Sz { Sz() }
    func place(_ r: R, _ h: Host) {}
    /// The axis of the surrounding stack (dividers and spacers depend on it).
    func inStack(vertical: Bool) {}
    var isSpacer: Bool { false }
    /// For menus: what this node contains.
    var parts: [Node] { [] }
    /// What `tag`, `tabItem`, `zIndex` … say about this node, for the container around it.
    var traits: [ObjectIdentifier: Any] { [:] }
}
class Wrapper: Node {
    let child: Node
    init(_ c: Node) { child = c }
    override func measured(_ p: Prop) -> Sz { child.size(p) }
    override func place(_ r: R, _ h: Host) { child.place(r, h) }
    override func inStack(vertical: Bool) { child.inStack(vertical: vertical) }
    override var parts: [Node] { [child] }
    override var isSpacer: Bool { child.isSpacer }
    override var traits: [ObjectIdentifier: Any] { child.traits }
}
struct TextLook { var lines: Int?; var align = 0.0; var trunc = Text.TruncationMode.tail; var selectable = false; var least = 1.0 }
struct Run { var text: String, font: AnyFontBox, color: RGBA, under = false, strike = false, image: Image? = nil }
final class TextNode: Node {
    let runs: [Run], look: TextLook
    init(_ r: [Run], _ l: TextLook) { runs = r.isEmpty ? [Run(text: "", font: Font.body.provider, color: RGBA())] : r; look = l }
    var text: String { runs.reduce("") { $0 + $1.text } }
    var first: Run { runs[0] }
    var line: Double { runs.reduce(0) { max($0, textSize("X", $1.font, 0).h) } }
    /// Pieces that stay together, with their sizes.
    lazy var words: [(Run, Sz)] = runs.flatMap { r -> [(Run, Sz)] in
        if let i = r.image { var o = [0.0, 0.0]; i.measure(r.font.size, &o); return [(r, Sz(w: o[0] + 2, h: o[1]))] }
        var out: [(Run, Sz)] = [], cur = ""
        func flush() { if !cur.isEmpty { var q = r; q.text = cur; out.append((q, textSize(cur, r.font, 0))); cur = "" } }
        for c in r.text { if c == "\n" { flush(); var q = r; q.text = "\n"; out.append((q, Sz())); continue }; cur.append(c); if c == " " { flush() } }
        flush()
        return out
    }
    func flow(_ w: Double) -> [[(Run, Sz)]] {
        var lines: [[(Run, Sz)]] = [[]], x = 0.0
        for p in words {
            if p.0.text == "\n" { lines.append([]); x = 0; continue }
            if x > 0, x + p.1.w > w + 0.5 { lines.append([]); x = 0 }
            lines[lines.count - 1].append(p); x += p.1.w
        }
        if let m = look.lines, lines.count > m { lines = Array(lines[..<max(m, 1)]) }
        return lines
    }
    var simple: Bool { runs.count == 1 && first.image == nil }
    override func measured(_ p: Prop) -> Sz {
        if !simple {
            let l = flow(p.w ?? .infinity)
            return Sz(w: l.map { $0.reduce(0) { $0 + $1.1.w } }.max() ?? 0, h: l.reduce(0) { $0 + max(line, $1.map { $0.1.h }.max() ?? 0) })
        }
        let f = first.font, n = textSize(first.text, f, 0)
        let hard = look.lines.map { Double($0) * line } ?? .infinity
        guard let w = p.w, w < n.w else { return Sz(w: n.w, h: min(n.h, hard)) }
        if look.lines == 1 { return Sz(w: max(w, 0), h: min(n.h, line)) }
        let m = textSize(first.text, f, max(w, 1))
        var h = min(m.h, hard)
        if let o = p.h, o < h { h = max((o / line).rounded(.down), 1) * line }
        return Sz(w: min(m.w, max(w, 1)), h: h)
    }
    override func place(_ r: R, _ h: Host) {
        if simple {
            let f = first.font, one = r.h < line * 1.6, a = look.align, n = textSize(first.text, f, 0)
            var flags: Int32 = f.flags | (one ? 2 : 0) | (a == 0.5 ? 4 : a == 1 ? 8 : 0)
            if one { flags |= look.trunc == .middle ? 256 : look.trunc == .head ? 512 : 0 } else { flags |= Int32(min((r.h / line).rounded(), 2000)) << 16 }
            wm_text(h.view, r.list, first.text, f.size, flags, h.ink(first.color).list)
            if one, first.under || first.strike {
                let w = min(n.w, r.w), y = first.under ? r.y + r.h - 1.5 : r.y + r.h / 2
                wm_fill(h.view, [r.x + (r.w - w) * a, y, w, 1], 0, h.ink(first.color).list, 0)
            }
            return
        }
        var y = r.y
        for l in flow(r.w) {
            let hh = max(line, l.map { $0.1.h }.max() ?? 0), w = l.reduce(0) { $0 + $1.1.w }
            var x = r.x + (r.w - w) * look.align
            for (q, s) in l {
                let box = R(x: x, y: y + (hh - s.h) / 2, w: s.w, h: s.h)
                if let i = q.image { i.draw(R(x: box.x, y: box.y, w: box.w - 2, h: box.h), q.color, h) } else { wm_text(h.view, box.list, q.text, q.font.size, q.font.flags | 2, h.ink(q.color).list) }
                if q.under { wm_fill(h.view, [box.x, box.y + box.h - 1.5, box.w, 1], 0, q.color.list, 0) }
                if q.strike { wm_fill(h.view, [box.x, box.y + box.h / 2, box.w, 1], 0, q.color.list, 0) }
                x += s.w
            }
            y += hh
        }
    }
}
final class ImageNode: Node {
    let image: Image, points: Double, color: RGBA
    init(_ i: Image, _ p: Double, _ c: RGBA) { image = i; points = p; color = c }
    var box: AnyImageProviderBox { image.provider }
    override func measured(_ p: Prop) -> Sz {
        var o = [0.0, 0.0]
        image.measure(points, &o)
        return box.resizable ? Sz(w: p.w ?? o[0], h: p.h ?? o[1]) : Sz(w: o[0], h: o[1])
    }
    override func place(_ r: R, _ h: Host) { image.draw(r, h.ink(color), h) }
}
final class SpacerNode: Node {
    let least: Double
    var vertical: Bool?
    init(_ l: Double) { least = l }
    override var isSpacer: Bool { true }
    override func inStack(vertical: Bool) { self.vertical = vertical }
    override func measured(_ p: Prop) -> Sz {
        switch vertical {
        case true?: return Sz(w: 0, h: max(p.h ?? least, least))
        case false?: return Sz(w: max(p.w ?? least, least), h: 0)
        default: return Sz(w: max(p.w ?? least, least), h: max(p.h ?? least, least))
        }
    }
}
final class DividerNode: Node {
    var vertical = true
    override func inStack(vertical: Bool) { self.vertical = vertical }
    override func measured(_ p: Prop) -> Sz { vertical ? Sz(w: p.w ?? 10, h: 1) : Sz(w: 1, h: p.h ?? 10) }
    override func place(_ r: R, _ h: Host) { wm_fill(h.view, r.list, 0, [0, 0, 0, 0.13], 0) }
}
final class StackNode: Node {
    let kids: [Node], vertical: Bool, align: AlignmentKey, spacing: Double
    init(_ k: [Node], _ v: Bool, _ a: AlignmentKey, _ s: Double?) {
        kids = k; vertical = v; align = a; spacing = s ?? 8
        super.init()
        for n in k { n.inStack(vertical: v) }
    }
    convenience init(_ k: [Node], _ v: Bool, _ a: Double, _ s: Double?) { self.init(k, v, AlignmentKey(UInt(a * 2)), s) }
    override var parts: [Node] { kids }
    func main(_ s: Sz) -> Double { vertical ? s.h : s.w }
    func cross(_ s: Sz) -> Double { vertical ? s.w : s.h }
    func prop(_ m: Double?, _ c: Double?) -> Prop { vertical ? Prop(w: c, h: m) : Prop(w: m, h: c) }
    private var memo: [(Prop, [Sz])] = []
    func sizes(_ p: Prop) -> [Sz] {
        if let m = memo.first(where: { $0.0.w == p.w && $0.0.h == p.h }) { return m.1 }
        let s = fresh(p)
        if memo.count > 8 { memo.removeFirst() }
        memo.append((p, s))
        return s
    }
    private func fresh(_ p: Prop) -> [Sz] {
        let c = vertical ? p.w : p.h
        guard let total = vertical ? p.h : p.w, total.isFinite else { return kids.map { $0.size(prop(nil, c)) } }
        var left = total - spacing * Double(max(kids.count - 1, 0))
        var out = [Sz](repeating: Sz(), count: kids.count)
        let least = kids.map { main($0.size(prop(0, c))) }, rank = kids.map { $0.isSpacer ? -Double.infinity : $0.trait(LayoutPriorityTraitKey.self) }
        let flex = kids.indices.map { main(kids[$0].size(prop(100_000, c))) - least[$0] }
        // views of higher priority choose first; the others keep their minimum meanwhile
        for level in Set(rank).sorted(by: >) {
            let mine = kids.indices.filter { rank[$0] == level }
            let reserve = kids.indices.reduce(0.0) { rank[$1] < level ? $0 + least[$1] : $0 }
            left -= reserve
            var n = mine.count
            for i in mine.sorted(by: { (flex[$0], $0) < (flex[$1], $1) }) {
                out[i] = kids[i].size(prop(max(left / Double(n), 0), c))
                left -= main(out[i])
                n -= 1
            }
            left += reserve
        }
        return out
    }
    /// Guide of the stack and of every child, from the start of the child.
    func guides(_ s: [Sz]) -> (before: Double, after: Double, at: [Double]) {
        let at = kids.indices.map { kids[$0].guide(align, s[$0], vertical) }
        return (at.max() ?? 0, kids.indices.map { cross(s[$0]) - at[$0] }.max() ?? 0, at)
    }
    override func measured(_ p: Prop) -> Sz {
        if kids.isEmpty { return Sz() }
        let s = sizes(p), m = s.reduce(0) { $0 + main($1) } + spacing * Double(max(s.count - 1, 0)), g = guides(s)
        return vertical ? Sz(w: g.before + g.after, h: m) : Sz(w: m, h: g.before + g.after)
    }
    override func place(_ r: R, _ h: Host) { for (k, b) in zip(kids, frames(r)) { k.place(b, h) } }
    func frames(_ r: R) -> [R] {
        if kids.isEmpty { return [] }
        let s = sizes(Prop(w: r.w, h: r.h)), g = guides(s)
        // the stack may be given more or less room than it asked for
        let room = cross(Sz(w: r.w, h: r.h)) - g.before - g.after
        let line = g.before + room * (align.bits < 8 ? Double(min(align.bits, 2)) / 2 : 0.5)
        var at = vertical ? r.y : r.x
        return s.enumerated().map { i, z -> R in
            if i > 0 { at += spacing }
            defer { at += main(z) }
            let c = line - g.at[i]
            return vertical ? R(x: r.x + c, y: at, w: z.w, h: z.h) : R(x: at, y: r.y + c, w: z.w, h: z.h)
        }
    }
}
final class LayerNode: Node {
    let kids: [Node], align: Alignment
    init(_ k: [Node], _ a: Alignment) { kids = k; align = a }
    override var parts: [Node] { kids }
    override var traits: [ObjectIdentifier: Any] { kids.count == 1 ? kids[0].traits : [:] }
    override func measured(_ p: Prop) -> Sz { kids.reduce(Sz()) { let s = $1.size(p); return Sz(w: max($0.w, s.w), h: max($0.h, s.h)) } }
    override func place(_ r: R, _ h: Host) {
        let all = kids.contains { $0.has(ZIndexTraitKey.self) } ? kids.enumerated().sorted { ($0.1.trait(ZIndexTraitKey.self), $0.0) < ($1.1.trait(ZIndexTraitKey.self), $1.0) }.map { $0.1 } : kids
        for k in all {
            let s = k.size(Prop(w: r.w, h: r.h)), d = Sz(w: r.w, h: r.h), v = ViewDimensions(w: d.w, h: d.h)
            let x = align.horizontal.key.value(v, true).native - k.guide(align.horizontal.key, s, true), y = align.vertical.key.value(v, false).native - k.guide(align.vertical.key, s, false)
            k.place(R(x: r.x + x, y: r.y + y, w: s.w, h: s.h), h)
        }
    }
}
final class PadNode: Wrapper {
    let t: Double, l: Double, b: Double, rr: Double
    init(_ n: Node, _ t: Double, _ l: Double, _ b: Double, _ r: Double) { self.t = t; self.l = l; self.b = b; rr = r; super.init(n) }
    override func measured(_ p: Prop) -> Sz {
        let s = child.size(Prop(w: p.w.map { max($0 - l - rr, 0) }, h: p.h.map { max($0 - t - b, 0) }))
        return Sz(w: s.w + l + rr, h: s.h + t + b)
    }
    override func place(_ r: R, _ h: Host) { child.place(R(x: r.x + l, y: r.y + t, w: r.w - l - rr, h: r.h - t - b), h) }
}
final class FrameNode: Wrapper {
    let w: Double?, hh: Double?, a: Alignment
    init(_ n: Node, _ w: Double?, _ h: Double?, _ a: Alignment) { self.w = w; hh = h; self.a = a; super.init(n) }
    override func measured(_ p: Prop) -> Sz {
        if let w = w, let h = hh { return Sz(w: w, h: h) }
        let s = child.size(Prop(w: w ?? p.w, h: hh ?? p.h))
        return Sz(w: w ?? s.w, h: hh ?? s.h)
    }
    override func place(_ r: R, _ h: Host) { child.place(aligned(child.size(Prop(w: r.w, h: r.h)), r, a), h) }
}
final class FlexNode: Wrapper {
    typealias Lim = (min: Double?, ideal: Double?, max: Double?)
    let x: Lim, y: Lim, a: Alignment
    init(_ n: Node, _ x: Lim, _ y: Lim, _ a: Alignment) { self.x = x; self.y = y; self.a = a; super.init(n) }
    func one(_ l: Lim, _ p: Double?, _ c: Double) -> Double {
        guard let p = p ?? l.ideal else { return max(min(c, l.max ?? .infinity), l.min ?? 0) }
        if l.min == nil && l.max == nil { return c }
        return max(min(p, l.max ?? c), l.min ?? min(c, p))
    }
    override func measured(_ p: Prop) -> Sz {
        func lim(_ v: Double?, _ l: Lim) -> Double? { (v ?? l.ideal).map { max(min($0, l.max ?? .infinity), l.min ?? 0) } }
        let s = child.size(Prop(w: lim(p.w, x), h: lim(p.h, y)))
        return Sz(w: one(x, p.w, s.w), h: one(y, p.h, s.h))
    }
    override func place(_ r: R, _ h: Host) { child.place(aligned(child.size(Prop(w: r.w, h: r.h)), r, a), h) }
}
/// Background or overlay.
final class DecorNode: Wrapper {
    let extra: [Node], a: Alignment, behind: Bool
    init(_ n: Node, _ e: [Node], _ a: Alignment, _ b: Bool) { extra = e; self.a = a; behind = b; super.init(n) }
    override func place(_ r: R, _ h: Host) {
        if !behind { child.place(r, h) }
        for e in extra { e.place(aligned(e.size(Prop(w: r.w, h: r.h)), r, a), h) }
        if behind { child.place(r, h) }
    }
}
final class HoverNode: Wrapper {
    let id: String, tip: String, f: ((Bool) -> Void)?
    init(_ n: Node, _ id: String, _ tip: String, _ f: ((Bool) -> Void)?) { self.id = id; self.tip = tip; self.f = f; super.init(n) }
    override func place(_ r: R, _ h: Host) {
        if let f = f { h.hovers[id] = f }
        h.hit(r, id, f == nil ? 0 : 2, tip)
        child.place(r, h)
    }
}
final class CheckNode: Node {
    let on: Bool
    init(_ o: Bool) { on = o }
    override func measured(_ p: Prop) -> Sz { Sz(w: 14, h: 14) }
    override func place(_ r: R, _ h: Host) {
        wm_fill(h.view, r.list, 3.5, on ? [0, 0.478, 1, 1] : [1, 1, 1, 1], 0)
        if on { wm_image(h.view, [r.x + 2, r.y + 2, 10, 10], "checkmark", 1, [1, 1, 1, 1]) } else { wm_fill(h.view, r.list, 3.5, [0, 0, 0, 0.25], 0.8) }
    }
}
final class ButtonNode: Wrapper {
    let look: ButtonLook, enabled: Bool, id: String, action: () -> Void, size: ControlSize, tint: RGBA, label: Node?, pressable: Bool, round: Double?
    /// `label` = what menus show when the button was drawn by a style of the app.
    init(_ n: Node, _ l: ButtonLook, _ e: Bool, _ id: String, size: ControlSize = .regular, tint: RGBA = RGBA(r: 0, g: 0.478, b: 1), label: Node? = nil, pressable: Bool = false, round: Double? = nil, _ a: @escaping () -> Void) {
        look = l; enabled = e; self.id = id; action = a; self.size = size; self.tint = tint; self.label = label; self.pressable = pressable; self.round = round
        super.init(n)
    }
    var bordered: Bool { look == .bordered || look == .prominent }
    override func inStack(vertical: Bool) {}
    var pad: (Double, Double, Double) { // sides, top and bottom, least height
        switch size { case .mini: return (12, 1, 15); case .small: return (16, 2, 18); case .large, .extraLarge: return (28, 8, 30); default: return (24, 5, 21) }
    }
    override func measured(_ p: Prop) -> Sz {
        guard bordered else { return child.size(p) }
        let s = child.size(Prop(w: p.w.map { max($0 - pad.0, 0) }, h: p.h.map { max($0 - pad.1, 0) }))
        return Sz(w: s.w + pad.0, h: max(s.h + pad.1, pad.2))
    }
    override func place(_ r: R, _ h: Host) {
        if enabled { h.clicks[id] = { [action] _ in action() } }
        if bordered {
            let q = round ?? (size == .large || size == .extraLarge ? 7 : 5), down = h.pressed == id
            if look == .prominent {
                var c = tint; if !enabled { c.a *= 0.4 }
                wm_fill(h.view, r.list, min(q, r.h / 2), c.list, 0)
            } else {
                wm_fill(h.view, r.list, min(q, r.h / 2), down ? [0.88, 0.88, 0.88, 1] : [1, 1, 1, enabled ? 1 : 0.5], 0)
                wm_fill(h.view, r.list, min(q, r.h / 2), [0, 0, 0, enabled ? 0.2 : 0.1], 0.8)
            }
            let s = child.size(Prop(w: max(r.w - pad.0, 0), h: max(r.h - pad.1, 0)))
            child.place(aligned(s, r, .center), h)
        } else { child.place(r, h) }
        if enabled { h.hit(r, id, pressable || bordered ? 65 : 1) }
    }
}
final class MenuNode: Wrapper {
    let bordered: Bool, enabled: Bool, id: String, items: () -> [Node], arrow: Double
    init(_ n: Node, _ b: Bool, _ e: Bool, _ id: String, arrow: Bool = true, _ i: @escaping () -> [Node]) { bordered = b; enabled = e; self.id = id; items = i; self.arrow = arrow ? 12 : 0; super.init(n) }
    override func inStack(vertical: Bool) {}
    override func measured(_ p: Prop) -> Sz {
        let pad = (bordered ? 16.0 : 0) + arrow
        let s = child.size(Prop(w: p.w.map { max($0 - pad, 0) }, h: p.h))
        return Sz(w: s.w + pad, h: bordered ? max(s.h + 5, 21) : max(s.h, 10))
    }
    override func place(_ r: R, _ h: Host) {
        if bordered { wm_fill(h.view, r.list, 5, [1, 1, 1, 1], 0); wm_fill(h.view, r.list, 5, [0, 0, 0, 0.2], 0.8) }
        let s = child.size(Prop(w: nil, h: r.h)), x = r.x + max((r.w - s.w - arrow) / 2, 0)
        child.place(R(x: x, y: r.y + (r.h - s.h) / 2, w: s.w, h: s.h), h)
        if arrow > 0 { wm_image(h.view, [x + s.w + (arrow - 8) / 2, r.y + (r.h - 8) / 2, 8, 8], "chevron.down", 1, [0, 0, 0, 0.7]) }
        guard enabled else { return }
        h.clicks[id] = { [items] h in
            var actions: [() -> Void] = []
            wm_menu_begin()
            menu(items(), &actions)
            let n = Int(wm_menu_run(h.view, r.x, r.y + r.h + 3))
            if n > 0, n <= actions.count { actions[n - 1]() }
        }
        h.hit(r, id, 1)
    }
}
/// Menu entries from ordinary view nodes.
func menu(_ nodes: [Node], _ actions: inout [() -> Void]) {
    for n in nodes {
        switch n {
        case let b as ButtonNode:
            let (t, check) = title(b.label ?? b.child)
            actions.append(b.action)
            wm_menu_item(t, Int32(actions.count), (check ? 1 : 0) | (b.enabled ? 0 : 2))
        case let m as MenuNode:
            wm_menu_item(title(m.child).0, 0, 4)
            menu(m.items(), &actions)
            wm_menu_item("", 0, 8)
        case let p as ChoiceNode: p.menu(&actions)
        case is DividerNode: wm_menu_item("", 0, 16)
        case let t as TextNode: wm_menu_item(t.text, 0, 2)
        default: menu(n.parts, &actions)
        }
    }
}
func title(_ n: Node) -> (String, Bool) {
    if let t = n as? TextNode { return (t.text, false) }
    if let i = n as? ImageNode { return ("", i.box.name == "checkmark") }
    if let c = n as? CheckNode { return ("", c.on) }
    var out = "", check = false
    for p in n.parts { let (t, c) = title(p); out += t; check = check || c }
    // apps indent the titles without a check mark by hand; the menu has its own column for it
    while out.hasPrefix(" ") { out.removeFirst() }
    return (out, check)
}
final class FieldNode: Node {
    enum Kind: Int32 { case line = 0, secret = 4, lines = 8, search = 16 }
    let id: String, text: String, prompt: String, font: AnyFontBox, plain: Bool, enabled: Bool, kind: Kind, align: Double, link: FocusLink?
    let set: (String) -> Void, editing: (Bool) -> Void, commit: () -> Void
    init(_ id: String, _ t: String, _ p: String, _ f: AnyFontBox, _ plain: Bool, _ e: Bool, _ kind: Kind = .line, _ align: Double = 0, _ link: FocusLink? = nil, _ s: @escaping (String) -> Void, _ ed: @escaping (Bool) -> Void, _ c: @escaping () -> Void) {
        self.id = id; text = t; prompt = p; font = f; self.plain = plain; enabled = e; self.kind = kind; self.align = align; self.link = link; set = s; editing = ed; commit = c
    }
    override func measured(_ p: Prop) -> Sz {
        if kind == .lines { return Sz(w: p.w ?? 200, h: p.h ?? 100) }
        return Sz(w: max(p.w ?? 120, 20), h: plain ? (font.size * 1.25).rounded(.up) : max(22, (font.size * 1.25 + 5).rounded(.up)))
    }
    override func place(_ r: R, _ h: Host) {
        h.fields[id] = self
        wm_field(h.view, r.list, id, text, prompt, font.size, (plain ? 1 : 0) | (enabled ? 0 : 2) | kind.rawValue | (align == 0.5 ? 64 : align == 1 ? 128 : 0))
        if let l = link {
            let want = l.get(), was = h.values[id + "/focus"] as? Bool
            if want, was != true { h.after.append { [id] in wm_focus(h.view, id) } }
            h.values[id + "/focus"] = want
        }
    }
}
/// Connects `focused(…)` with the view that can have the keyboard.
struct FocusLink { var get: () -> Bool, set: (Bool) -> Void }
final class ScrollNode: Wrapper {
    let id: String, down: Bool, side: Bool, bars: Bool, insets: EdgeInsets, start: UnitPoint?, watch: ((R, Sz, Sz) -> Void)?
    init(_ id: String, _ n: Node, down: Bool = true, side: Bool = false, bars: Bool = true, insets: EdgeInsets = EdgeInsets(), start: UnitPoint? = nil, watch: ((R, Sz, Sz) -> Void)? = nil) {
        self.id = id; self.down = down; self.side = side; self.bars = bars; self.insets = insets; self.start = start; self.watch = watch
        super.init(n)
    }
    override func inStack(vertical: Bool) {}
    func inner(_ w: Double?, _ h: Double?) -> Sz {
        let s = child.size(Prop(w: side ? nil : w.map { max($0 - insets.leading.native - insets.trailing.native, 0) }, h: down ? nil : h.map { max($0 - insets.top.native - insets.bottom.native, 0) }))
        return Sz(w: s.w + insets.leading.native + insets.trailing.native, h: s.h + insets.top.native + insets.bottom.native)
    }
    override func measured(_ p: Prop) -> Sz { let s = inner(p.w, p.h); return Sz(w: side ? p.w ?? s.w : s.w, h: down ? p.h ?? s.h : s.h) }
    override func place(_ r: R, _ h: Host) {
        let s = inner(r.w, r.h), most = Sz(w: side ? max(s.w - r.w, 0) : 0, h: down ? max(s.h - r.h, 0) : 0)
        var off = h.scrolls[id]?.offset ?? Sz(w: most.w * (start?.x.native ?? 0), h: most.h * (start?.y.native ?? 0))
        off = Sz(w: min(max(off.w, 0), most.w), h: min(max(off.h, 0), most.h))
        h.scrolls[id] = Scrolled(offset: off, r: r, most: most)
        h.liveScrolls.insert(id)
        let old = h.spaces[AnyHashable("_scroll")]
        h.spaces[AnyHashable("_scroll")] = r
        h.scrollStack.append(id)
        wm_clip(h.view, r.list, 1)
        let w = max(s.w, side ? 0 : r.w) - insets.leading.native - insets.trailing.native, hh = max(s.h, down ? 0 : r.h) - insets.top.native - insets.bottom.native
        child.place(R(x: r.x - off.w + insets.leading.native, y: r.y - off.h + insets.top.native, w: w, h: hh), h)
        if bars, most.h > 0 {
            let bar = max(r.h * r.h / s.h, 24)
            wm_fill(h.view, [r.x + r.w - 9, r.y + 2 + (r.h - 4 - bar) * off.h / most.h, 6, bar], 3, [0, 0, 0, 0.3], 0)
        }
        if bars, most.w > 0 {
            let bar = max(r.w * r.w / s.w, 24)
            wm_fill(h.view, [r.x + 2 + (r.w - 4 - bar) * off.w / most.w, r.y + r.h - 9, bar, 6], 3, [0, 0, 0, 0.3], 0)
        }
        wm_clip(h.view, r.list, 0)
        h.scrollStack.removeLast()
        h.spaces[AnyHashable("_scroll")] = old
        watch?(r, s, off)
    }
}
struct Scrolled { var offset: Sz, r: R, most: Sz }

// MARK: host

final class Host {
    var view: UnsafeMutableRawPointer
    var content: (Ctx) -> [Node]
    var env = EnvironmentValues()
    var states: [String: AnyObject] = [:]
    var used: Set<String> = []
    var clicks: [String: (Host) -> Void] = [:]
    var hovers: [String: (Bool) -> Void] = [:]
    var fields: [String: FieldNode] = [:]
    var scrolls: [String: Scrolled] = [:]
    var scrollStack: [String] = []
    var liveScrolls: Set<String> = []
    var shown: [String: (() -> Void)?] = [:]
    var nowShown: [String: (() -> Void)?] = [:]
    var after: [() -> Void] = []
    var values: [String: Any] = [:]
    var usedValues: Set<String> = []
    var prefs = Prefs()
    var spaces: [AnyHashable: R] = [:]
    /// Where the views with an `id` are, and in which scroll views.
    var places: [AnyHashable: (R, [String])] = [:]
    var gestures: [String: (Sink, String?)] = [:]
    var gestureStack: [String] = []
    var keys: [(KeyPress) -> Bool] = []
    var shortcuts: [(KeyboardShortcut, () -> Void)] = []
    var contexts: [String: () -> [Node]] = [:]
    var pressed: String?
    /// Views on a selected row or segment: text and symbols are white there.
    var onAccent = false
    func ink(_ c: RGBA) -> RGBA { onAccent ? RGBA(r: 1, g: 1, b: 1, a: c.a) : c }
    /// Tools of the bar, gathered while the views are built.
    var tools: [Tool] = [], bareTools = false, isSheet = false
    /// Buttons with a role (1 = destructive, 2 = cancel), for alerts.
    var alertRoles: [String: Int] = [:]
    /// Hosts without a picture of their own (scenes, menu bar items) do this instead of painting.
    var instead: (() -> Void)?
    /// > 0 while views are placed that let the mouse through.
    var deaf = 0
    /// The window content this host shows, for the size of hosting views.
    var root: LayerNode?
    var onRender: (() -> Void)?
    var token = 0
    var watched: [ObjectIdentifier: ObservableObjectPublisher] = [:]
    var dirty = false, rendering = false, visible = false
    var alerting = false

    init(_ c: @escaping (Ctx) -> [Node]) {
        content = c
        view = UnsafeMutableRawPointer(bitPattern: 1)!
        view = wm_canvas(me, hostEvent)
    }
    deinit { for r in states.values { (r as? Removable)?.removed() }; wm_forget(view); for p in watched.values { p._machdockForget(key) } }
    var me: UnsafeRawPointer { UnsafeRawPointer(Unmanaged.passUnretained(self).toOpaque()) }
    var key: Int { Int(bitPattern: me) }

    func hit(_ r: R, _ id: String, _ flags: Int32, _ tip: String = "") { if deaf == 0 { wm_hit(view, r.list, id, flags, tip) } }
    func draw(_ v: [Double], _ p: Paint, _ r: R, _ even: Bool, _ line: StrokeStyle?) {
        if v.isEmpty { return }
        if case .color(let c) = p, c.a <= 0 { return }
        let q = p.numbers(r)
        if let l = line?.numbers { wm_path(view, v, Int32(v.count), q, Int32(q.count), 0, l, Int32(l.count)) } else { wm_path(view, v, Int32(v.count), q, Int32(q.count), even ? 1 : 0, nil, 0) }
    }
    /// Any object that stays as long as the view at `path` is there.
    func holder<T: AnyObject>(_ path: String, _ make: () -> T) -> T {
        used.insert(path)
        if let s = states[path] as? T { return s }
        let s = make()
        (states[path] as? Removable)?.removed()
        states[path] = s
        return s
    }
    func state<T>(_ path: String, _ make: () -> AnyLocation<T>) -> AnyLocation<T> {
        used.insert(path)
        if let s = states[path] as? AnyLocation<T> { return s }
        let s = make()
        states[path] = s
        return s
    }
    func watch(_ p: ObservableObjectPublisher) {
        if watched[ObjectIdentifier(p)] != nil { return }
        watched[ObjectIdentifier(p)] = p
        p._machdockListen(key) { [weak self] in self?.invalidate() }
    }
    /// Show the views again in the next turn of the run loop.
    func invalidate() {
        if dirty { return }
        dirty = true
        wm_later(me, hostEvent, 10)
    }
    func alive(_ path: String, _ appear: (() -> Void)?, _ disappear: (() -> Void)?) {
        if shown[path] == nil, nowShown[path] == nil, let a = appear { after.append(a) }
        nowShown[path] = .some(disappear)
    }
    func changed<V: Equatable>(_ path: String, _ v: V, _ f: @escaping (V) -> Void) { changed(path, v, false) { f($1) } }
    func changed<V: Equatable>(_ path: String, _ v: V, _ initial: Bool, _ f: @escaping (V, V) -> Void) {
        let path = path + "/of"
        usedValues.insert(path)
        if let old = values[path] as? V { if old != v { after.append { f(old, v) } } } else if initial { after.append { f(v, v) } }
        values[path] = v
    }
    /// Brings the view with this `id` into sight.
    func scroll(to id: AnyHashable, _ a: UnitPoint?) {
        guard let (r, l) = places[id], let k = l.last, var s = scrolls[k] else { return }
        func one(_ at: Double, _ len: Double, _ from: Double, _ room: Double, _ off: Double, _ most: Double, _ u: Double?) -> Double {
            let p = at - from + off // place inside the content
            let n: Double
            if let u = u { n = p - (room - len) * u } else if p < off { n = p } else if p + len > off + room { n = p + len - room } else { n = off }
            return min(max(n, 0), most)
        }
        let n = Sz(w: one(r.x, r.w, s.r.x, s.r.w, s.offset.w, s.most.w, a?.x.native), h: one(r.y, r.h, s.r.y, s.r.h, s.offset.h, s.most.h, a?.y.native))
        if n.w != s.offset.w || n.h != s.offset.h { s.offset = n; scrolls[k] = s; invalidate() }
    }
    func present(_ a: Alert, _ path: String, _ dismiss: @escaping () -> Void) {
        if alerting { return }
        alerting = true
        after.append { [self] in
            let n = wm_alert(a.title.string, a.message?.string ?? "", a.primary.label.string, a.secondary?.label.string ?? "")
            alerting = false
            dismiss()
            (n == 0 ? a.primary : a.secondary ?? a.primary).action?()
        }
    }
    /// Builds and places with every `@Observable` object read on the way being watched.
    func observed<T>(_ f: () -> T) -> T {
        token += 1
        let mine = token
        return withObservationTracking(f) { [weak self] in onMain { if let h = self, h.token == mine { h.invalidate() } } }
    }
    func tree() -> [Node] {
        var e = env
        wm_fill_environment(&e, self)
        return content(Ctx(path: "", env: e, host: self))
    }
    /// Size the content would like to have.
    func ideal(_ p: Prop = Prop()) -> Sz {
        if rendering { return root?.size(p) ?? Sz() }
        rendering = true
        let keep = (used, nowShown, after, values)
        let l = dressed(tree(), self), s = l.size(p)
        (used, nowShown, after, values) = keep
        rendering = false
        return s
    }
    func render() {
        if rendering || !visible { return }
        rendering = true
        dirty = false
        used = []; nowShown = [:]; liveScrolls = []; usedValues = []
        clicks = [:]; hovers = [:]; fields = [:]; gestures = [:]; gestureStack = []; places = [:]; spaces = [:]; keys = []; shortcuts = []; contexts = [:]; deaf = 0
        prefs = Prefs()
        var b = [0.0, 0.0]
        wm_bounds(view, &b)
        let r = R(w: b[0], h: b[1])
        observed {
            let l = dressed(tree(), self)
            root = l
            wm_begin(view)
            l.place(aligned(l.size(Prop(w: r.w, h: r.h)), r, .center), self)
            wm_end(view)
        }
        let lost = states.filter { !used.contains($0.key) }
        for k in lost.keys { states[k] = nil }
        values = values.filter { !$0.key.hasSuffix("/of") || usedValues.contains($0.key) }
        scrolls = scrolls.filter { liveScrolls.contains($0.key) }
        let gone = shown.filter { nowShown[$0.key] == nil }
        shown = nowShown
        let todo = after
        after = []
        rendering = false
        for l in lost.values { (l as? Removable)?.removed() }
        for g in gone.values { g?() }
        for t in todo { t() }
        onRender?()
    }
    func event(_ kind: Int32, _ id: String, _ text: String) {
        switch kind {
        case 1: clicks[id]?(self)
        case 2: hovers[id]?(true)
        case 3: hovers[id]?(false)
        case 4: fields[id]?.set(text)
        case 20, 21, 22: pointer(kind, id, text)
        case 23: key(id, text)
        case 24: // right click: text = "x,y"
            guard let f = contexts[id] else { return }
            let p = text.split(separator: ",").map { Double($0) ?? 0 }
            var actions: [() -> Void] = []
            wm_menu_begin()
            menu(f(), &actions)
            let n = Int(wm_menu_run(view, p.first ?? 0, p.last ?? 0))
            if n > 0, n <= actions.count { actions[n - 1]() }
        case 25: pressed = text == "1" ? id : nil; render()
        case 5: fields[id]?.commit()
        case 6:
            values[id + "/focus"] = text == "1"
            fields[id]?.link?.set(text == "1")
            fields[id]?.editing(text == "1")
        case 7: // wheel: id = "x,y", text = points
            let p = id.split(separator: ",").map { Double($0) ?? 0 }, d = Double(text) ?? 0
            guard p.count == 2 else { return }
            // the innermost scroll view there that can still move
            for (k, s) in scrolls.sorted(by: { $0.value.r.w * $0.value.r.h < $1.value.r.w * $1.value.r.h }) where p[0] >= s.r.x && p[0] < s.r.x + s.r.w && p[1] >= s.r.y && p[1] < s.r.y + s.r.h {
                var n = s.offset
                if s.most.h > 0 { n.h = min(max(n.h + d, 0), s.most.h) } else { n.w = min(max(n.w + d, 0), s.most.w) }
                if n.h != s.offset.h || n.w != s.offset.w { scrolls[k]?.offset = n; invalidate(); return }
            }
        case 8, 10: if let f = instead { dirty = false; f() } else { render() } // size changed, or state changed
        case 11: visible = true; render()
        case 12: hide()
        default: break
        }
    }
    func hide() {
        visible = false
        let s = shown
        shown = [:]
        for g in s.values { g?() }
    }
}
let hostEvent: WMCallback = { ctx, kind, id, text in
    let h = Unmanaged<Host>.fromOpaque(ctx).retain()
    h.takeUnretainedValue().event(kind, String(cString: id), String(cString: text))
    h.release()
}

/// Apps built with a debug SDK report a missing environment object here.
public enum Log {
    public static var runtimeIssuesLog: OS_os_log { unsafeBitCast(wm_default_log(), to: OS_os_log.self) }
}
/// Things in `Host.states` that clean up when their view goes away.
protocol Removable: AnyObject { func removed() }
