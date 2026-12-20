//! CPU painter for the Freefall windows: tiny-skia for anti-aliased shapes,
//! gradients and soft shadows, cosmic-text/swash for text and icon glyphs.
//! Everything is drawn in points; the canvas scales to device pixels.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap};
use std::cell::RefCell;
use std::collections::HashMap;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Point, SpreadMode, Stroke, Transform,
};

// ---------------------------------------------------------------------------
// Colors and geometry
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn hex(v: u32) -> Rgba {
        Rgba(((v >> 16) & 0xFF) as f32 / 255.0, ((v >> 8) & 0xFF) as f32 / 255.0, (v & 0xFF) as f32 / 255.0, 1.0)
    }
    pub const fn hexa(v: u32, a: f32) -> Rgba {
        let c = Rgba::hex(v);
        Rgba(c.0, c.1, c.2, a)
    }
    pub fn a(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * a)
    }
    pub fn mix(self, o: Rgba, t: f32) -> Rgba {
        Rgba(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t, self.3 + (o.3 - self.3) * t)
    }
    fn sk(self) -> Color {
        Color::from_rgba(self.0.clamp(0.0, 1.0), self.1.clamp(0.0, 1.0), self.2.clamp(0.0, 1.0), self.3.clamp(0.0, 1.0))
            .unwrap_or(Color::TRANSPARENT)
    }
    pub const WHITE: Rgba = Rgba(1.0, 1.0, 1.0, 1.0);
    pub const BLACK: Rgba = Rgba(0.0, 0.0, 0.0, 1.0);
    pub const CLEAR: Rgba = Rgba(0.0, 0.0, 0.0, 0.0);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn inset(&self, dx: f32, dy: f32) -> R {
        R::new(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn offset(&self, dx: f32, dy: f32) -> R {
        R::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn intersect(&self, o: &R) -> R {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        R::new(x, y, (r - x).max(0.0), (b - y).max(0.0))
    }
}

/// A rounded rectangle path (circular corners, like SwiftUI's RoundedRectangle
/// with `.continuous` approximated by a slightly longer curve).
pub fn rrect_path(r: R, radius: f32) -> Option<Path> {
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    if rad <= 0.01 {
        pb.push_rect(tiny_skia::Rect::from_xywh(r.x, r.y, r.w.max(0.01), r.h.max(0.01))?);
        return pb.finish();
    }
    // Continuous-corner approximation: the curve starts a bit earlier than
    // a circular arc (1.15 r) and uses a softer control point.
    let e = (rad * 1.15).min(r.w / 2.0).min(r.h / 2.0);
    let k = 0.42 * e;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    pb.move_to(x0 + e, y0);
    pb.line_to(x1 - e, y0);
    pb.cubic_to(x1 - e + k, y0, x1, y0 + e - k, x1, y0 + e);
    pb.line_to(x1, y1 - e);
    pb.cubic_to(x1, y1 - e + k, x1 - e + k, y1, x1 - e, y1);
    pb.line_to(x0 + e, y1);
    pb.cubic_to(x0 + e - k, y1, x0, y1 - e + k, x0, y1 - e);
    pb.line_to(x0, y0 + e);
    pb.cubic_to(x0, y0 + e - k, x0 + e - k, y0, x0 + e, y0);
    pb.close();
    pb.finish()
}

pub fn circle_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(cx, cy, r.max(0.01))
}

/// Freefall's Drop mark (BuddyViews.swift DropShape) in a `size` box at (x, y):
/// a tip at the top left and a round body.
pub fn drop_path(x: f32, y: f32, size: f32) -> Option<Path> {
    let s = size / 28.0;
    let (cx, cy, r) = (16.0, 16.0, 9.0);
    let a0 = (7.34f32 - cy).atan2(18.43 - cx);
    let a1 = (18.43f32 - cy).atan2(7.34 - cx);
    let mut pb = PathBuilder::new();
    pb.move_to(x + 3.0 * s, y + 3.0 * s);
    pb.line_to(x + 18.43 * s, y + 7.34 * s);
    // clockwise in screen space from a0 around to a1 (the long way round)
    let mut end = a1;
    while end <= a0 {
        end += std::f32::consts::TAU;
    }
    let steps = 24;
    for i in 1..=steps {
        let t = a0 + (end - a0) * i as f32 / steps as f32;
        pb.line_to(x + (cx + r * t.cos()) * s, y + (cy + r * t.sin()) * s);
    }
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

pub const SANS: &str = "Segoe UI Variable";
pub const SANS_FALLBACK: &str = "Segoe UI";
pub const MONO: &str = "Cascadia Mono";
pub const ICONS: &str = "Segoe Fluent Icons";

struct Fonts {
    fs: FontSystem,
    cache: SwashCache,
    layouts: HashMap<LayoutKey, (Buffer, f32, f32)>,
    sans: String,
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct LayoutKey {
    text: String,
    size: u32,
    weight: u16,
    family: u8,
    max_w: u32,
    tracking: i32,
}

thread_local! {
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
}

fn with_fonts<T>(f: impl FnOnce(&mut Fonts) -> T) -> T {
    FONTS.with(|cell| {
        let mut b = cell.borrow_mut();
        if b.is_none() {
            *b = Some(load_fonts());
        }
        f(b.as_mut().expect("fonts"))
    })
}

fn load_fonts() -> Fonts {
    let mut db = cosmic_text::fontdb::Database::new();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    for f in [
        "SegUIVar.ttf", "segoeui.ttf", "seguisb.ttf", "segoeuib.ttf", "seguisym.ttf", "seguiemj.ttf", "SegoeIcons.ttf",
        "segmdl2.ttf", "CascadiaMono.ttf", "consola.ttf", "consolab.ttf", "arial.ttf", "msyh.ttc", "malgun.ttf",
        "YuGothR.ttc",
    ] {
        let p = dir.join(f);
        if p.is_file() {
            let _ = db.load_font_file(&p);
        }
    }
    let has = |db: &cosmic_text::fontdb::Database, name: &str| db.faces().any(|f| f.families.iter().any(|(n, _)| n == name));
    let sans = if has(&db, SANS) { SANS } else { SANS_FALLBACK }.to_string();
    db.set_sans_serif_family(sans.clone());
    db.set_monospace_family(if has(&db, MONO) { MONO } else { "Consolas" });
    let fs = FontSystem::new_with_locale_and_db("en-US".into(), db);
    Fonts { fs, cache: SwashCache::new(), layouts: HashMap::new(), sans }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    Sans,
    Mono,
    Icons,
}

#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub size: f32,
    pub weight: u16,
    pub face: Face,
    /// Extra spacing between letters, in points (negative = tighter).
    pub tracking: f32,
}

impl Font {
    pub const fn sans(size: f32, weight: u16) -> Font {
        Font { size, weight, face: Face::Sans, tracking: 0.0 }
    }
    pub const fn mono(size: f32, weight: u16) -> Font {
        Font { size, weight, face: Face::Mono, tracking: 0.0 }
    }
    pub const fn icons(size: f32) -> Font {
        Font { size, weight: 400, face: Face::Icons, tracking: 0.0 }
    }
    pub const fn tracked(mut self, t: f32) -> Font {
        self.tracking = t;
        self
    }
    /// Line height used for layout (SF-like ratio).
    pub fn line_h(&self) -> f32 {
        (self.size * 1.24).round()
    }
}

/// Layout of `text`; returns (width, height) in device pixels at `px_scale`.
fn layout<T>(text: &str, font: Font, max_w: Option<f32>, px_scale: f32, f: impl FnOnce(&mut Fonts, &Buffer, f32, f32) -> T) -> T {
    with_fonts(|fx| {
        let key = LayoutKey {
            text: text.to_string(),
            size: (font.size * px_scale * 64.0) as u32,
            weight: font.weight,
            family: font.face as u8,
            max_w: max_w.map(|w| (w * px_scale) as u32).unwrap_or(u32::MAX),
            tracking: (font.tracking * 100.0) as i32,
        };
        if !fx.layouts.contains_key(&key) {
            if fx.layouts.len() > 3000 {
                fx.layouts.clear();
            }
            let size = font.size * px_scale;
            let lh = font.line_h() * px_scale;
            let mut buf = Buffer::new(&mut fx.fs, Metrics::new(size, lh));
            let fam = match font.face {
                Face::Sans => Family::Name(&fx.sans),
                Face::Mono => Family::Monospace,
                Face::Icons => Family::Name(ICONS),
            };
            let mut attrs = Attrs::new().family(fam).weight(Weight(font.weight));
            if font.tracking != 0.0 {
                attrs.letter_spacing_opt = Some(cosmic_text::LetterSpacing(font.tracking / font.size));
            }
            buf.set_wrap(if max_w.is_some() { Wrap::WordOrGlyph } else { Wrap::None });
            buf.set_size(max_w.map(|w| w * px_scale), None);
            buf.set_text(text, &attrs, Shaping::Advanced, None);
            buf.shape_until_scroll(&mut fx.fs, false);
            let mut w: f32 = 0.0;
            let mut h: f32 = 0.0;
            for run in buf.layout_runs() {
                w = w.max(run.line_w);
                h = h.max(run.line_top + run.line_height);
            }
            fx.layouts.insert(key.clone(), (buf, w, h));
        }
        let (buf, w, h) = fx.layouts.remove(&key).expect("layout");
        let out = f(fx, &buf, w, h);
        fx.layouts.insert(key, (buf, w, h));
        out
    })
}

/// Size of `text` in points.
pub fn measure(text: &str, font: Font, max_w: Option<f32>) -> (f32, f32) {
    // Measure at 2x for sub-point accuracy; layouts are cached per scale.
    layout(text, font, max_w, 2.0, |_, _, w, h| (w / 2.0, h / 2.0))
}

/// Byte offsets of each character boundary and its x position (points), for carets.
pub fn caret_stops(text: &str, font: Font) -> Vec<(usize, f32)> {
    layout(text, font, None, 2.0, |_, buf, _, _| {
        let mut stops = vec![(0usize, 0.0f32)];
        for run in buf.layout_runs() {
            for g in run.glyphs.iter() {
                stops.push((g.end, (g.x + g.w) / 2.0));
            }
        }
        stops.sort_by_key(|s| s.0);
        stops.dedup_by_key(|s| s.0);
        stops
    })
}

/// Shortens `text` with "…" so it fits in `max_w` points.
pub fn ellipsize(text: &str, font: Font, max_w: f32) -> String {
    if measure(text, font, None).0 <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "…";
        if measure(&s, font, None).0 <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
}

// ---------------------------------------------------------------------------
// Canvas
// ---------------------------------------------------------------------------

pub struct Canvas {
    pub pm: Pixmap,
    pub scale: f32,
    /// Translation applied to all drawing (points), e.g. for scrolling.
    pub off: (f32, f32),
    clip: Option<(R, Mask)>,
    clip_r: Option<R>,
}

impl Canvas {
    /// A canvas of `w`×`h` points at `scale` device pixels per point.
    pub fn new(w: f32, h: f32, scale: f32) -> Canvas {
        let pw = ((w * scale).ceil() as u32).max(1);
        let ph = ((h * scale).ceil() as u32).max(1);
        Canvas { pm: Pixmap::new(pw, ph).expect("pixmap"), scale, off: (0.0, 0.0), clip: None, clip_r: None }
    }

    pub fn height(&self) -> f32 {
        self.pm.height() as f32 / self.scale
    }

    fn tf(&self) -> Transform {
        Transform::from_row(self.scale, 0.0, 0.0, self.scale, self.off.0 * self.scale, self.off.1 * self.scale)
    }

    /// Restricts drawing to `r` (in current coordinates, after the offset), or lifts it.
    pub fn set_clip(&mut self, r: Option<R>) {
        match r {
            None => {
                self.clip = None;
                self.clip_r = None;
            }
            Some(local) => self.set_clip_abs(Some(local.offset(self.off.0, self.off.1))),
        }
    }

    /// Sets the clip in canvas coordinates (already offset), as `clip_rect` returns it.
    pub fn set_clip_abs(&mut self, r: Option<R>) {
        match r {
            None => {
                self.clip = None;
                self.clip_r = None;
            }
            Some(r) => {
                let mut m = Mask::new(self.pm.width(), self.pm.height()).expect("mask");
                if let Some(p) = rrect_path(r, 0.0) {
                    m.fill_path(&p, FillRule::Winding, false, Transform::from_scale(self.scale, self.scale));
                }
                self.clip = Some((r, m));
                self.clip_r = Some(r);
            }
        }
    }

    /// Clip rect in absolute points (for hit testing).
    pub fn clip_rect(&self) -> Option<R> {
        self.clip_r
    }

    fn paint(c: Rgba) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color(c.sk());
        p.anti_alias = true;
        p
    }

    pub fn fill_path(&mut self, path: &Path, c: Rgba) {
        let tf = self.tf();
        let mask = self.clip.as_ref().map(|c| &c.1);
        self.pm.fill_path(path, &Self::paint(c), FillRule::Winding, tf, mask);
    }

    pub fn fill_path_paint(&mut self, path: &Path, paint: &Paint) {
        let tf = self.tf();
        let mask = self.clip.as_ref().map(|c| &c.1);
        self.pm.fill_path(path, paint, FillRule::Winding, tf, mask);
    }

    pub fn stroke_path(&mut self, path: &Path, c: Rgba, width: f32) {
        self.stroke_path_dash(path, c, width, None);
    }

    pub fn stroke_path_dash(&mut self, path: &Path, c: Rgba, width: f32, dash: Option<(f32, f32)>) {
        let tf = self.tf();
        let mask = self.clip.as_ref().map(|c| &c.1);
        let stroke = Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            dash: dash.and_then(|(a, b)| tiny_skia::StrokeDash::new(vec![a, b], 0.0)),
            ..Stroke::default()
        };
        self.pm.stroke_path(path, &Self::paint(c), &stroke, tf, mask);
    }

    pub fn rrect(&mut self, r: R, radius: f32, c: Rgba) {
        if c.3 <= 0.0 {
            return;
        }
        if let Some(p) = rrect_path(r, radius) {
            self.fill_path(&p, c);
        }
    }

    pub fn rrect_stroke(&mut self, r: R, radius: f32, c: Rgba, width: f32) {
        // Strokes sit inside the shape, like SwiftUI's strokeBorder.
        let r2 = r.inset(width / 2.0, width / 2.0);
        if let Some(p) = rrect_path(r2, (radius - width / 2.0).max(0.0)) {
            self.stroke_path(&p, c, width);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        if let Some(p) = circle_path(cx, cy, r) {
            self.fill_path(&p, c);
        }
    }

    pub fn circle_stroke(&mut self, cx: f32, cy: f32, r: f32, c: Rgba, width: f32) {
        if let Some(p) = circle_path(cx, cy, r) {
            self.stroke_path(&p, c, width);
        }
    }

    /// An arc of a circle from angle a0 to a1 (radians, 0 = 3 o'clock, clockwise).
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, c: Rgba, width: f32) {
        let mut pb = PathBuilder::new();
        let steps = (((a1 - a0).abs() * r / 2.0).ceil() as usize).clamp(4, 200);
        for i in 0..=steps {
            let t = a0 + (a1 - a0) * i as f32 / steps as f32;
            let (x, y) = (cx + r * t.cos(), cy + r * t.sin());
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        if let Some(p) = pb.finish() {
            self.stroke_path(&p, c, width);
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgba, width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(p) = pb.finish() {
            self.stroke_path(&p, c, width);
        }
    }

    /// Linear gradient fill of a path from point a to point b (points).
    pub fn gradient_path(&mut self, path: &Path, a: (f32, f32), b: (f32, f32), stops: &[(f32, Rgba)]) {
        let st: Vec<GradientStop> = stops.iter().map(|(p, c)| GradientStop::new(*p, c.sk())).collect();
        let Some(shader) = LinearGradient::new(Point::from_xy(a.0, a.1), Point::from_xy(b.0, b.1), st, SpreadMode::Pad, Transform::identity())
        else {
            if let Some((_, c)) = stops.first() {
                self.fill_path(path, *c);
            }
            return;
        };
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        self.fill_path_paint(path, &paint);
    }

    pub fn gradient_rrect(&mut self, r: R, radius: f32, a: (f32, f32), b: (f32, f32), stops: &[(f32, Rgba)]) {
        if let Some(p) = rrect_path(r, radius) {
            self.gradient_path(&p, a, b, stops);
        }
    }

    /// A soft drop shadow of `path` (SwiftUI `.shadow(color, radius, x, y)`).
    pub fn shadow(&mut self, path: &Path, c: Rgba, radius: f32, dx: f32, dy: f32) {
        if c.3 <= 0.0 {
            return;
        }
        let s = self.scale;
        let b = path.bounds();
        let pad = (radius * 2.0 + 2.0) * s;
        let ox = ((b.left() + dx + self.off.0) * s - pad).floor();
        let oy = ((b.top() + dy + self.off.1) * s - pad).floor();
        let w = (b.width() * s + 2.0 * pad).ceil() as u32 + 2;
        let h = (b.height() * s + 2.0 * pad).ceil() as u32 + 2;
        let Some(mut tmp) = Pixmap::new(w.max(1), h.max(1)) else { return };
        let tf = Transform::from_row(s, 0.0, 0.0, s, (dx + self.off.0) * s - ox, (dy + self.off.1) * s - oy);
        tmp.fill_path(path, &Self::paint(Rgba(c.0, c.1, c.2, 1.0)), FillRule::Winding, tf, None);
        // SwiftUI's radius is roughly the Gaussian's 2 sigma.
        let sigma = (radius * s / 2.0).max(0.5);
        blur_alpha(&mut tmp, sigma);
        let a = c.3;
        // multiply all premultiplied channels by the shadow's alpha
        for px in tmp.data_mut().chunks_exact_mut(4) {
            px[0] = (px[0] as f32 * a) as u8;
            px[1] = (px[1] as f32 * a) as u8;
            px[2] = (px[2] as f32 * a) as u8;
            px[3] = (px[3] as f32 * a) as u8;
        }
        let mask = self.clip.as_ref().map(|c| &c.1);
        self.pm.draw_pixmap(ox as i32, oy as i32, tmp.as_ref(), &PixmapPaint::default(), Transform::identity(), mask);
    }

    pub fn shadow_rrect(&mut self, r: R, radius: f32, c: Rgba, blur: f32, dx: f32, dy: f32) {
        if let Some(p) = rrect_path(r, radius) {
            self.shadow(&p, c, blur, dx, dy);
        }
    }

    /// Draws text with its top-left at (x, y); wraps at `max_w`. Returns its size in points.
    pub fn text(&mut self, text: &str, x: f32, y: f32, font: Font, c: Rgba, max_w: Option<f32>) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, font.line_h());
        }
        let s = self.scale;
        let ox = ((x + self.off.0) * s).round();
        let oy = ((y + self.off.1) * s).round();
        let clip = self.clip_r.map(|r| {
            (
                (r.x * s).floor() as i32,
                (r.y * s).floor() as i32,
                (r.right() * s).ceil() as i32,
                (r.bottom() * s).ceil() as i32,
            )
        });
        let pw = self.pm.width() as i32;
        let ph = self.pm.height() as i32;
        let data = self.pm.data_mut();
        layout(text, font, max_w, s, |fx, buf, w, h| {
            for run in buf.layout_runs() {
                for g in run.glyphs.iter() {
                    let pg = g.physical((ox, oy + run.line_y), 1.0);
                    let Some(img) = fx.cache.get_image(&mut fx.fs, pg.cache_key).as_ref() else { continue };
                    let gx = pg.x + img.placement.left;
                    let gy = pg.y - img.placement.top;
                    let (iw, ih) = (img.placement.width as i32, img.placement.height as i32);
                    for yy in 0..ih {
                        let py = gy + yy;
                        if py < 0 || py >= ph {
                            continue;
                        }
                        if let Some((_, cy0, _, cy1)) = clip
                            && (py < cy0 || py >= cy1)
                        {
                            continue;
                        }
                        for xx in 0..iw {
                            let px = gx + xx;
                            if px < 0 || px >= pw {
                                continue;
                            }
                            if let Some((cx0, _, cx1, _)) = clip
                                && (px < cx0 || px >= cx1)
                            {
                                continue;
                            }
                            let i = (yy * iw + xx) as usize;
                            let (sr, sg, sb, sa) = match img.content {
                                SwashContent::Mask => {
                                    let cov = img.data[i] as f32 / 255.0 * c.3;
                                    (c.0 * cov, c.1 * cov, c.2 * cov, cov)
                                }
                                SwashContent::SubpixelMask => {
                                    let cov = img.data[i * 4 + 1] as f32 / 255.0 * c.3;
                                    (c.0 * cov, c.1 * cov, c.2 * cov, cov)
                                }
                                SwashContent::Color => {
                                    let a = img.data[i * 4 + 3] as f32 / 255.0 * c.3;
                                    (
                                        img.data[i * 4] as f32 / 255.0 * a,
                                        img.data[i * 4 + 1] as f32 / 255.0 * a,
                                        img.data[i * 4 + 2] as f32 / 255.0 * a,
                                        a,
                                    )
                                }
                            };
                            if sa <= 0.0 {
                                continue;
                            }
                            let o = ((py * pw + px) * 4) as usize;
                            let inv = 1.0 - sa;
                            data[o] = (sr * 255.0 + data[o] as f32 * inv).min(255.0) as u8;
                            data[o + 1] = (sg * 255.0 + data[o + 1] as f32 * inv).min(255.0) as u8;
                            data[o + 2] = (sb * 255.0 + data[o + 2] as f32 * inv).min(255.0) as u8;
                            data[o + 3] = (sa * 255.0 + data[o + 3] as f32 * inv).min(255.0) as u8;
                        }
                    }
                }
            }
            (w / s, h / s)
        })
    }

    /// Text centred in `r` (one line).
    pub fn text_center(&mut self, text: &str, r: R, font: Font, c: Rgba) {
        let (w, h) = measure(text, font, None);
        self.text(text, r.cx() - w / 2.0, r.cy() - h / 2.0, font, c, None);
    }

    /// Text vertically centred in `r`, left aligned.
    pub fn text_left(&mut self, text: &str, x: f32, r_cy: f32, font: Font, c: Rgba) -> f32 {
        let (w, h) = measure(text, font, None);
        self.text(text, x, r_cy - h / 2.0, font, c, None);
        w
    }

    /// An icon glyph from Segoe Fluent Icons centred at (cx, cy).
    pub fn icon(&mut self, glyph: char, cx: f32, cy: f32, size: f32, c: Rgba) {
        let s = glyph.to_string();
        let f = Font::icons(size);
        let (w, _) = measure(&s, f, None);
        // Fluent icon glyphs sit on a square em box: centre on the em box, not the line box.
        let lh = f.line_h();
        self.text(&s, cx - w / 2.0, cy - lh / 2.0, f, c, None);
    }
}

/// Three box blurs approximate a Gaussian (on all premultiplied channels).
fn blur_alpha(pm: &mut Pixmap, sigma: f32) {
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let boxes = boxes_for_gauss(sigma, 3);
    let data = pm.data_mut();
    let mut tmp = vec![0u8; data.len()];
    for r in boxes {
        box_blur_h(data, &mut tmp, w, h, r);
        box_blur_v(&tmp, data, w, h, r);
    }
}

fn boxes_for_gauss(sigma: f32, n: usize) -> Vec<usize> {
    let w_ideal = ((12.0 * sigma * sigma / n as f32) + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - (n as i32 * wl * wl) as f32 - 4.0 * n as f32 * wl as f32 - 3.0 * n as f32) / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as i32;
    (0..n as i32).map(|i| (((if i < m { wl } else { wu }) - 1) / 2).max(0) as usize).collect()
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let div = (2 * r + 1) as u32;
    for y in 0..h {
        let row = y * w * 4;
        for ch in 0..4 {
            let mut acc: u32 = 0;
            let get = |x: isize| -> u32 {
                if x < 0 || x >= w as isize { 0 } else { src[row + x as usize * 4 + ch] as u32 }
            };
            for x in -(r as isize)..=(r as isize) {
                acc += get(x);
            }
            for x in 0..w {
                dst[row + x * 4 + ch] = (acc / div) as u8;
                acc += get(x as isize + r as isize + 1);
                acc -= get(x as isize - r as isize);
            }
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let div = (2 * r + 1) as u32;
    for x in 0..w {
        for ch in 0..4 {
            let mut acc: u32 = 0;
            let get = |y: isize| -> u32 {
                if y < 0 || y >= h as isize { 0 } else { src[y as usize * w * 4 + x * 4 + ch] as u32 }
            };
            for y in -(r as isize)..=(r as isize) {
                acc += get(y);
            }
            for y in 0..h {
                dst[y * w * 4 + x * 4 + ch] = (acc / div) as u8;
                acc += get(y as isize + r as isize + 1);
                acc -= get(y as isize - r as isize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_cover_sigma() {
        let b = boxes_for_gauss(4.0, 3);
        assert_eq!(b.len(), 3);
        assert!(b.iter().all(|r| *r >= 2 && *r <= 6));
    }

    #[test]
    fn rect_helpers() {
        let r = R::new(10.0, 10.0, 20.0, 10.0);
        assert!(r.contains(15.0, 15.0));
        assert!(!r.contains(31.0, 15.0));
        assert_eq!(r.inset(2.0, 2.0), R::new(12.0, 12.0, 16.0, 6.0));
    }

    #[test]
    fn drop_path_builds() {
        assert!(drop_path(0.0, 0.0, 28.0).is_some());
        assert!(rrect_path(R::new(0.0, 0.0, 40.0, 20.0), 10.0).is_some());
    }
}
