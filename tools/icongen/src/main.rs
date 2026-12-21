// Renders the Machdock app icon (macOS Big Sur style) at 1024px and writes PNG + ICO.
#![allow(dead_code)]
use image::{codecs::ico::{IcoEncoder, IcoFrame}, imageops::FilterType, ExtendedColorType, RgbaImage};

const S: usize = 1024;
type Px = [f32; 4]; // premultiplied rgba, 0..1

fn ss(e0: f32, e1: f32, x: f32) -> f32 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn cov(d: f32) -> f32 { (0.5 - d).clamp(0.0, 1.0) } // sdf -> pixel coverage
fn hex(h: u32) -> [f32; 3] { [((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0] }
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }
fn over(dst: &mut Px, c: [f32; 3], a: f32) { let a = a.clamp(0.0, 1.0); for i in 0..3 { dst[i] = c[i] * a + dst[i] * (1.0 - a); } dst[3] = a + dst[3] * (1.0 - a); }

// superellipse ("squircle") distance approximation, half-size `r`, exponent 5
fn squircle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let (u, v) = (((x - cx) / r).abs(), ((y - cy) / r).abs());
    ((u.powf(4.6) + v.powf(4.6)).powf(1.0 / 4.6) - 1.0) * r
}
fn rrect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, rad: f32) -> f32 {
    let qx = (x - cx).abs() - hw + rad; let qy = (y - cy).abs() - hh + rad;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad
}
fn seg(x: f32, y: f32, a: (f32, f32), b: (f32, f32), w: f32) -> f32 {
    let (px, py, bx, by) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
    let h = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    ((px - bx * h).powi(2) + (py - by * h).powi(2)).sqrt() - w / 2.0
}

fn blur(src: &[Px], r: usize, passes: usize) -> Vec<Px> {
    let mut a = src.to_vec(); let mut b = vec![[0.0; 4]; S * S];
    for _ in 0..passes {
        for (horiz, (from, to)) in [(true, (0, 1)), (false, (1, 0))] {
            let _ = (from, to);
            let (s, d) = if horiz { (&a, &mut b) } else { (&b, &mut a) };
            for line in 0..S {
                let at = |i: usize| if horiz { line * S + i } else { i * S + line };
                let mut acc = [0.0f32; 4]; let n = (2 * r + 1) as f32;
                for k in 0..=2 * r { let i = k.saturating_sub(r).min(S - 1); let p = s[at(i)]; for c in 0..4 { acc[c] += p[c]; } }
                for i in 0..S {
                    for c in 0..4 { d[at(i)][c] = acc[c] / n; }
                    let add = (i + r + 1).min(S - 1); let rem = i.saturating_sub(r);
                    for c in 0..4 { acc[c] += s[at(add)][c] - s[at(rem)][c]; }
                }
            }
        }
    }
    a
}

fn main() {
    let c = S as f32 / 2.0;
    let body_r = 412.0; // 824px body on 1024 canvas (Big Sur grid)
    let body_cy = c - 6.0;

    // --- liquid-glass design: dark glass tile, silky colour ribbon along the rim,
    //     one glossy download glyph in the middle
    let tau = std::f32::consts::TAU;
    let hsv = |h: f32, sat: f32, v: f32| -> [f32; 3] {
        let h = h.rem_euclid(1.0) * 6.0; let i = h.floor(); let f = h - i;
        let (p, q, t) = (v * (1.0 - sat), v * (1.0 - sat * f), v * (1.0 - sat * (1.0 - f)));
        match i as i32 { 0 => [v, t, p], 1 => [q, v, p], 2 => [p, v, t], 3 => [p, q, v], 4 => [t, p, v], _ => [v, p, q] }
    };

    // ribbon layer: prism-like silky streaks that hug the rim at two corners and curl inward
    let stops: [(f32, u32); 11] = [(0.0, 0xFFF4D6), (0.035, 0xFFB43C), (0.09, 0xFF2D55), (0.19, 0xD0157E),
        (0.31, 0x2A1BD6), (0.41, 0x1EC8FF), (0.51, 0x2F5BFF), (0.61, 0xFF2E7E), (0.71, 0x3A12B8), (0.84, 0x0B0A33), (1.0, 0x05060A)];
    let pal = |v: f32| -> [f32; 3] {
        let v = v.clamp(0.0, 1.0);
        for k in 0..stops.len() - 1 {
            let (a0, c0) = stops[k]; let (a1, c1) = stops[k + 1];
            if v <= a1 { return mix3(hex(c0), hex(c1), ss(0.0, 1.0, (v - a0) / (a1 - a0))); }
        }
        hex(0x05060A)
    };
    let bump = |th: f32, at: f32, sig: f32| { let d = (th - at + tau / 2.0).rem_euclid(tau) - tau / 2.0; (-(d / sig).powi(2)).exp() };
    let mut ribbon = vec![[0.0f32; 4]; S * S];
    for y in 0..S { for x in 0..S {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let depth = -squircle(fx, fy, c, body_cy, body_r);
        if depth < -3.0 { continue; }
        let th = (fy - body_cy).atan2(fx - c);
        let w = 270.0 * bump(th, -0.80, 0.55) + 250.0 * bump(th, 2.30, 0.52) + 50.0 * bump(th, -1.70, 0.30);
        if w < 2.0 { continue; }
        // swirl: bend the iso-lines so the streaks flow in S-curves
        let u = depth * (1.0 + 0.45 * (th * 2.6 + depth / 110.0).sin() + 0.15 * (th * 6.0 - depth / 60.0).sin() + 0.10 * (th * 10.0 + depth / 38.0).sin()).max(0.2);
        let v = u / w;
        if v >= 1.0 { continue; }
        let streak = 0.62 + 0.38 * (u / 4.2 + 2.0 * (th * 3.0).sin()).sin().powi(2);
        let col = pal(v);
        let a = (1.0 - ss(0.72, 1.0, v)) * (1.0 - ss(-2.0, 0.0, -depth)) * ss(2.0, 60.0, w);
        let col = [col[0] * streak, col[1] * streak, col[2] * streak];
        ribbon[y * S + x] = [col[0] * a, col[1] * a, col[2] * a, a];
    }}
    let ribbon = blur(&ribbon, 1, 1);
    let _ = hsv;

    // glyph: arrow + base bar as one solid shape
    let sw = 92.0;
    let gy = body_cy - 14.0;
    let glyph_at = |x: f32, y: f32| {
        let tip = (c, gy + 100.0);
        seg(x, y, (c, gy - 190.0), tip, sw)
            .min(seg(x, y, (c - 128.0, gy - 28.0), tip, sw))
            .min(seg(x, y, (c + 128.0, gy - 28.0), tip, sw))
            .min(seg(x, y, (c - 180.0, gy + 232.0), (c + 180.0, gy + 232.0), sw))
    };
    let (gtop, gbot) = (gy - 190.0 - sw / 2.0, gy + 232.0 + sw / 2.0);

    let mut out = vec![[0.0f32; 4]; S * S];
    for y in 0..S { for x in 0..S {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let i = y * S + x;
        let p = &mut out[i];
        let ds = squircle(fx, fy, c, body_cy + 14.0, body_r);
        over(p, [0.0; 3], 0.42 * (1.0 - ss(-10.0, 34.0, ds)));
        let db = squircle(fx, fy, c, body_cy, body_r);
        let bcov = cov(db);
        if bcov <= 0.0 { continue; }
        let ny = ((fy - (body_cy - body_r)) / (2.0 * body_r)).clamp(0.0, 1.0);

        // dark glass base
        let mut col = mix3(hex(0x111320), hex(0x040509), ny);
        // ribbon
        let r = ribbon[i];
        col = [col[0] * (1.0 - r[3]) + r[0], col[1] * (1.0 - r[3]) + r[1], col[2] * (1.0 - r[3]) + r[2]];

        // glyph: soft glow + shadow, then glossy blue body
        let g = glyph_at(fx, fy);
        let gsh = glyph_at(fx, fy - 18.0);
        col = mix3(col, [0.0; 3], 0.55 * (1.0 - ss(-10.0, 40.0, gsh)));
        col = mix3(col, hex(0x2F8BFF), 0.12 * (1.0 - ss(0.0, 70.0, g)));
        let gc = cov(g);
        if gc > 0.0 {
            let bar_top = gy + 232.0 - sw / 2.0;
            let in_bar = fy > bar_top - 8.0 && (fx - c).abs() > 0.0 && seg(fx, fy, (c - 180.0, gy + 232.0), (c + 180.0, gy + 232.0), sw) < 1.0;
            let t = if in_bar { ((fy - bar_top) / sw).clamp(0.0, 1.0) } else { ((fy - gtop) / (gy + 100.0 + sw / 2.0 - gtop)).clamp(0.0, 1.0) };
            let _ = gbot;
            let mut gcol = mix3(hex(0x9BE6FF), hex(0x2D6DFF), t);
            // inner shading toward the edges, bright specular band on the upper half
            let inner = ss(0.0, 26.0, -g);
            gcol = mix3(hex(0x0B2F9E), gcol, 0.72 + 0.28 * inner);
            gcol = mix3(gcol, [1.0; 3], 0.45 * (1.0 - ss(0.0, 0.40, t)) * inner);
            // thin bright top edge
            let rim = (1.0 - ss(0.0, 5.0, -g)) * (1.0 - t);
            gcol = mix3(gcol, [1.0; 3], 0.6 * rim);
            col = mix3(col, gcol, gc);
        }

        // glass tile lighting: diagonal gloss, thick glass rim with inner bevel, corner sparkles
        let gloss = 1.0 - ss(-0.15, 0.25, (fx + fy) / (2.0 * S as f32) - 0.35);
        col = mix3(col, [1.0; 3], 0.06 * gloss);
        let dep = -db;
        let diag = ((fx - c) - (fy - body_cy)).abs() / (2.0 * body_r);
        let lit = (1.0 - diag.min(1.0)).powi(2);
        col = mix3(col, hex(0x8A93B8), 0.08 * (1.0 - ss(26.0, 34.0, dep)));           // glass thickness
        col = mix3(col, [1.0; 3], (1.0 - ss(0.0, 4.0, dep)) * (0.35 + 0.55 * lit));   // outer edge
        let bevel = 1.0 - ss(0.0, 3.0, (dep - 32.0).abs());
        col = mix3(col, [1.0; 3], bevel * (0.18 + 0.35 * lit));                       // inner bevel line
        for (sx, sy) in [(c - body_r * 0.86, body_cy - body_r * 0.86), (c + body_r * 0.86, body_cy + body_r * 0.86)] {
            let d = ((fx - sx).powi(2) + (fy - sy).powi(2)).sqrt();
            col = mix3(col, [1.0; 3], 0.95 * (1.0 - ss(0.0, 60.0, d)) * (1.0 - ss(3.0, 14.0, dep)));
        }

        over(p, col, bcov);
    }}

    let mut img = RgbaImage::new(S as u32, S as u32);
    for (i, p) in out.iter().enumerate() {
        let a = p[3];
        let un = |v: f32| if a > 0.0 { ((v / a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8 } else { 0 };
        img.put_pixel((i % S) as u32, (i / S) as u32, image::Rgba([un(p[0]), un(p[1]), un(p[2]), (a * 255.0 + 0.5) as u8]));
    }
    let dir = std::env::args().nth(1).unwrap_or(".".into());
    img.save(format!("{dir}/icon-1024.png")).unwrap();
    image::imageops::resize(&img, 512, 512, FilterType::Lanczos3).save(format!("{dir}/icon.png")).unwrap();
    let frames: Vec<IcoFrame> = [256u32, 128, 64, 48, 40, 32, 24, 20, 16].iter().map(|&s| {
        let r = image::imageops::resize(&img, s, s, FilterType::Lanczos3);
        IcoFrame::as_png(r.as_raw(), s, s, ExtendedColorType::Rgba8).unwrap()
    }).collect();
    IcoEncoder::new(std::fs::File::create(format!("{dir}/icon.ico")).unwrap()).encode_images(&frames).unwrap();
}
