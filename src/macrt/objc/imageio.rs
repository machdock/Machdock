//! ImageIO (reading and writing picture files) and data providers.

use super::appkit::quartz;
use super::car::Bitmap;
use super::found2::{self, any, data_bytes, new_data, set_any};
use super::foundation::{self, nsstr, num_ar, str_ar, Num};
use super::*;

struct Source {
    bytes: Vec<u8>,
}
struct Destination {
    data: Id,
    path: String,
    kind: String,
    image: Option<Bitmap>,
}
fn obj(cls: &str) -> Id {
    create_instance(host_class(cls), 0)
}
extern "sysv64" fn src_url(url: Id, _o: Id) -> Id {
    if url == 0 {
        return 0;
    }
    let Ok(bytes) = std::fs::read(found2::to_win(&found2::url_path(url))) else { return 0 };
    let o = obj("CGImageSource");
    set_any(o, Source { bytes });
    o
}
extern "sysv64" fn src_data(d: Id, _o: Id) -> Id {
    if d == 0 {
        return 0;
    }
    let bytes = data_bytes(d);
    let o = obj("CGImageSource");
    set_any(o, Source { bytes });
    o
}
fn bytes_of(o: Id) -> Vec<u8> {
    any(o, |s: &mut Source| s.bytes.clone()).unwrap_or_default()
}
/// Frames of a GIF, otherwise one.
fn frames(b: &[u8]) -> usize {
    use image::AnimationDecoder;
    if b.starts_with(b"GIF8") {
        return image::codecs::gif::GifDecoder::new(std::io::Cursor::new(b)).map_or(0, |d| d.into_frames().take_while(|f| f.is_ok()).count());
    }
    image::guess_format(b).is_ok() as usize
}
extern "sysv64" fn src_count(o: Id) -> u64 {
    frames(&bytes_of(o)) as u64
}
extern "sysv64" fn src_status(o: Id) -> i32 {
    if frames(&bytes_of(o)) > 0 { 0 } else { -4 }
}
extern "sysv64" fn src_type(o: Id) -> Id {
    let t = match image::guess_format(&bytes_of(o)) {
        Ok(image::ImageFormat::Png) => "public.png",
        Ok(image::ImageFormat::Jpeg) => "public.jpeg",
        Ok(image::ImageFormat::Gif) => "com.compuserve.gif",
        Ok(image::ImageFormat::Tiff) => "public.tiff",
        Ok(image::ImageFormat::Bmp) => "com.microsoft.bmp",
        Ok(image::ImageFormat::WebP) => "org.webmproject.webp",
        Ok(image::ImageFormat::Ico) => "com.microsoft.ico",
        _ => return 0,
    };
    str_ar(t)
}
extern "sysv64" fn src_image(o: Id, i: u64, _opt: Id) -> Id {
    use image::AnimationDecoder;
    let b = bytes_of(o);
    if i > 0 && b.starts_with(b"GIF8") {
        let Ok(d) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&b)) else { return 0 };
        let Some(Ok(f)) = d.into_frames().nth(i as usize) else { return 0 };
        let mut png = std::io::Cursor::new(Vec::new());
        if f.into_buffer().write_to(&mut png, image::ImageFormat::Png).is_err() {
            return 0;
        }
        return car::from_file_bytes(png.get_ref(), 1.0).map_or(0, quartz::new_image);
    }
    car::from_file_bytes(&b, 1.0).map_or(0, quartz::new_image)
}
extern "sysv64" fn src_thumb(o: Id, i: u64, opt: Id) -> Id {
    let max = if opt == 0 { 0 } else { send0(send1(opt, sel!("objectForKey:"), str_ar("kCGImageSourceThumbnailMaxPixelSize")), sel!("integerValue")) };
    let img = src_image(o, i, 0);
    let Some(b) = quartz::image_bitmap(img) else { return img };
    if max == 0 || b.w.max(b.h) <= max {
        return img;
    }
    let k = max as f64 / b.w.max(b.h) as f64;
    let (w, h) = (((b.w as f64 * k) as u32).max(1), ((b.h as f64 * k) as u32).max(1));
    let Some(i) = image::RgbaImage::from_raw(b.w as u32, b.h as u32, b.bgra) else { return img };
    let bgra = image::imageops::resize(&i, w, h, image::imageops::FilterType::Triangle).into_raw();
    release(img);
    quartz::new_image(Bitmap { w: w as usize, h: h as usize, scale: 1.0, bgra, gray: b.gray })
}
extern "sysv64" fn src_props(o: Id, _i: u64, _opt: Id) -> Id {
    let b = bytes_of(o);
    let Ok((w, h)) = image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().map_err(|_| ()).and_then(|r| r.into_dimensions().map_err(|_| ())) else { return 0 };
    let n = |v: i64| num_ar(Num::I(v));
    foundation::new_dict(&[
        (str_ar("PixelWidth"), n(w as i64)),
        (str_ar("PixelHeight"), n(h as i64)),
        (str_ar("Depth"), n(8)),
        (str_ar("DPIWidth"), n(72)),
        (str_ar("DPIHeight"), n(72)),
        (str_ar("ColorModel"), str_ar("RGB")),
    ])
}
extern "sysv64" fn dst_data(d: Id, kind: Id, _n: u64, _opt: Id) -> Id {
    let kind = nsstr(kind);
    retain(d);
    let o = obj("CGImageDestination");
    set_any(o, Destination { data: d, path: String::new(), kind, image: None });
    o
}
extern "sysv64" fn dst_url(u: Id, kind: Id, _n: u64, _opt: Id) -> Id {
    let (path, kind) = (found2::url_path(u), nsstr(kind));
    let o = obj("CGImageDestination");
    set_any(o, Destination { data: 0, path, kind, image: None });
    o
}
extern "sysv64" fn dst_add(o: Id, img: Id, _p: Id) {
    let b = quartz::image_bitmap(img);
    any(o, |d: &mut Destination| {
        if d.image.is_none() {
            d.image = b
        }
    });
}
extern "sysv64" fn dst_props(_o: Id, _p: Id) {}
pub fn encode(b: &Bitmap, kind: &str) -> Option<Vec<u8>> {
    let mut px = b.bgra.clone();
    for p in px.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        let u = |v: u8| if a == 0 { 0 } else { (v as u32 * 255 / a).min(255) as u8 };
        *p = [u(p[2]), u(p[1]), u(p[0]), p[3]];
    }
    let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(b.w as u32, b.h as u32, px)?);
    let (f, img) = match kind {
        "public.jpeg" => (image::ImageFormat::Jpeg, image::DynamicImage::ImageRgb8(img.into_rgb8())),
        "public.tiff" => (image::ImageFormat::Tiff, img),
        "com.microsoft.bmp" => (image::ImageFormat::Bmp, img),
        "com.compuserve.gif" => (image::ImageFormat::Gif, img),
        _ => (image::ImageFormat::Png, img),
    };
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, f).ok()?;
    Some(out.into_inner())
}
extern "sysv64" fn dst_end(o: Id) -> u64 {
    let Some((data, path, kind, Some(b))) = any(o, |d: &mut Destination| (d.data, d.path.clone(), d.kind.clone(), d.image.take())) else { return 0 };
    let Some(bytes) = encode(&b, &kind) else { return 0 };
    if data == 0 {
        return std::fs::write(found2::to_win(&path), bytes).is_ok() as u64;
    }
    let d = ar(new_data(host_class("NSData"), bytes));
    send1(data, sel!("setData:"), d);
    1
}

// data providers: an object with the bytes
fn provider(b: Vec<u8>) -> Id {
    let o = obj("CGDataProvider");
    set_any(o, Source { bytes: b });
    o
}
extern "sysv64" fn pr_data(d: Id) -> Id {
    if d == 0 { 0 } else { provider(data_bytes(d)) }
}
extern "sysv64" fn pr_url(u: Id) -> Id {
    std::fs::read(found2::to_win(&found2::url_path(u))).map_or(0, provider)
}
extern "sysv64" fn pr_raw(info: usize, p: *const u8, n: usize, free: usize) -> Id {
    // SAFETY: the guest passes `n` readable bytes.
    let b = if p.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(p, n) }.to_vec() };
    if free != 0 {
        // SAFETY: CGDataProviderReleaseDataCallback(info, data, size); the bytes were copied.
        let f: extern "sysv64" fn(usize, *const u8, usize) = unsafe { std::mem::transmute(free) };
        f(info, p, n);
    }
    provider(b)
}
extern "sysv64" fn pr_copy(o: Id) -> Id {
    new_data(host_class("NSData"), bytes_of(o))
}
/// The pixels of a picture as a provider (BGRA, as `CGImageGetBytesPerRow` and friends say).
extern "sysv64" fn img_provider(o: Id) -> Id {
    quartz::image_bitmap(o).map_or(0, |b| ar(provider(b.bgra)))
}
extern "sysv64" fn img_from_png(p: Id, _decode: usize, _smooth: u64, _intent: u32) -> Id {
    car::from_file_bytes(&bytes_of(p), 1.0).map_or(0, quartz::new_image)
}
/// CGImageCreate: grey, RGB and RGBA pixels with 8 bits per channel.
extern "sysv64" fn img_create(w: usize, h: usize, _bpc: usize, bpp: usize, row: usize, _space: Id, info: u32, prov: Id, _decode: usize, _smooth: u64, _intent: u32) -> Id {
    let src = bytes_of(prov);
    let n = bpp / 8;
    if n == 0 || w == 0 || h == 0 || w.checked_mul(h).is_none_or(|p| p > 1 << 28) {
        return 0;
    }
    let (alpha, little) = (info & 31, info & 0x7000 == 0x2000);
    let mut bgra = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = y * row + x * n;
            let mut p = [0u8; 4];
            for (i, v) in p.iter_mut().enumerate().take(n.min(4)) {
                *v = src.get(at + i).copied().unwrap_or(0);
            }
            if n == 4 && little {
                p.reverse();
            }
            let (r, g, b, a) = match (n, alpha) {
                (1, _) => (p[0], p[0], p[0], 255),
                (2, _) => (p[0], p[0], p[0], p[1]),
                (4, 2 | 4) => (p[1], p[2], p[3], p[0]),
                (4, 6) => (p[1], p[2], p[3], 255),
                (4, 1 | 3) => (p[0], p[1], p[2], p[3]),
                _ => (p[0], p[1], p[2], 255),
            };
            let m = |v: u8| if matches!(alpha, 3 | 4) { (v as u32 * a as u32 / 255) as u8 } else { v };
            bgra.extend([m(b), m(g), m(r), a]);
        }
    }
    quartz::new_image(Bitmap { w, h, scale: 1.0, bgra, gray: n < 3 })
}

pub fn symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($n:literal => $f:expr),* $(,)?) => { match name { $($n => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None } };
    }
    t! {
        "CGImageSourceCreateWithURL" => src_url, "CGImageSourceCreateWithData" => src_data, "CGImageSourceGetCount" => src_count,
        "CGImageSourceGetStatus" => src_status, "CGImageSourceGetType" => src_type, "CGImageSourceCreateImageAtIndex" => src_image,
        "CGImageSourceCreateThumbnailAtIndex" => src_thumb, "CGImageSourceCopyPropertiesAtIndex" => src_props,
        "CGImageDestinationCreateWithData" => dst_data, "CGImageDestinationCreateWithURL" => dst_url, "CGImageDestinationAddImage" => dst_add,
        "CGImageDestinationSetProperties" => dst_props, "CGImageDestinationFinalize" => dst_end,
        "CGDataProviderCreateWithCFData" => pr_data, "CGDataProviderCreateWithURL" => pr_url, "CGDataProviderCreateWithData" => pr_raw,
        "CGDataProviderCopyData" => pr_copy, "CGImageGetDataProvider" => img_provider,
        "CGImageCreateWithPNGDataProvider" => img_from_png, "CGImageCreateWithJPEGDataProvider" => img_from_png, "CGImageCreate" => img_create,
    }
}
pub fn extend(defs: &mut Vec<ClassDef>) {
    for c in ["CGImageSource", "CGImageDestination", "CGDataProvider"] {
        defs.push(ClassDef::new(c, Some("NSObject")));
    }
}
