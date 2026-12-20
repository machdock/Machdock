//! Icon handling: decode macOS .icns (or .png) and write Windows .ico files.

use crate::model::IconImage;
use anyhow::{Context, Result};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::FilterType;
use image::{ExtendedColorType, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

const PNG_SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// JPEG 2000 (older icns files): JP2 container and raw codestream.
const JP2_SIG: &[u8] = b"\x00\x00\x00\x0cjP  ";
const J2K_SIG: &[u8] = b"\xff\x4f\xff\x51";
/// Refuse absurdly large icons (protects against hostile files).
const MAX_DIM: u32 = 4096;

/// Load the largest decodable icon from an .icns file (or a plain .png).
pub fn load_icns(path: &Path) -> Option<IconImage> {
    let is_png = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if is_png {
        let bytes = std::fs::read(path).ok()?;
        return decode_png(&bytes);
    }

    let file = File::open(path).ok()?;
    let family = icns::IconFamily::read(BufReader::new(file)).ok()?;

    // 1) Any element whose payload is PNG data (covers ic07..ic14 and unknown
    //    newer types); decode via the image crate and keep the largest.
    let mut best: Option<IconImage> = None;
    for el in &family.elements {
        let img = if el.data.starts_with(PNG_SIG) {
            decode_png(&el.data)
        } else if el.data.starts_with(JP2_SIG) || el.data.starts_with(J2K_SIG) {
            decode_jp2(&el.data)
        } else {
            None
        };
        if let Some(img) = img
            && best.as_ref().is_none_or(|b| img.width > b.width)
        {
            best = Some(img);
        }
    }
    if best.is_some() {
        return best;
    }

    // 2) Legacy formats (RLE/ARGB/masks) via the icns crate, largest first.
    let mut types = family.available_icons();
    types.sort_by_key(|t| std::cmp::Reverse(t.pixel_width()));
    for ty in types {
        let Ok(img) = family.get_icon_with_type(ty) else {
            continue; // e.g. JPEG 2000 encoded entries
        };
        let img = img.convert_to(icns::PixelFormat::RGBA);
        let (w, h) = (img.width(), img.height());
        let data = img.into_data().into_vec();
        if w > 0 && h > 0 && data.len() == (w as usize) * (h as usize) * 4 {
            return Some(IconImage { width: w, height: h, rgba: data });
        }
    }
    None
}

fn decode_png(bytes: &[u8]) -> Option<IconImage> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    if img.width() == 0 || img.height() == 0 || img.width() > MAX_DIM || img.height() > MAX_DIM {
        return None;
    }
    let rgba = img.to_rgba8();
    Some(IconImage { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() })
}

fn decode_jp2(bytes: &[u8]) -> Option<IconImage> {
    use hayro_jpeg2000::{ColorSpace, DecodeSettings, DecoderContext, Image};
    let img = Image::new(bytes, &DecodeSettings::default()).ok()?;
    let (w, h, alpha) = (img.width(), img.height(), img.has_alpha());
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || matches!(img.color_space(), ColorSpace::CMYK) {
        return None;
    }
    let mut ctx = DecoderContext::default();
    let data = img.decode(&mut ctx).ok()?.data_u8().ok()?;
    let rgba = to_rgba(&data, (w as usize) * (h as usize), alpha)?;
    Some(IconImage { width: w, height: h, rgba })
}

/// Expands interleaved grey/RGB samples (with or without alpha) to RGBA.
fn to_rgba(data: &[u8], pixels: usize, alpha: bool) -> Option<Vec<u8>> {
    let ch = data.len() / pixels.max(1);
    if ch * pixels != data.len() {
        return None;
    }
    let mut out = Vec::with_capacity(pixels * 4);
    for p in data.chunks_exact(ch.max(1)) {
        out.extend(match (ch, alpha) {
            (1, _) => [p[0], p[0], p[0], 255],
            (2, true) => [p[0], p[0], p[0], p[1]],
            (3, false) => [p[0], p[1], p[2], 255],
            (4, true) => [p[0], p[1], p[2], p[3]],
            _ => return None,
        });
    }
    Some(out)
}

/// Write `img` as a multi-resolution .ico (256, 48, 32, 16 px).
pub fn write_ico(img: &IconImage, out: &Path) -> Result<()> {
    let src = RgbaImage::from_raw(img.width, img.height, img.rgba.clone())
        .context("Ungültige Icon-Daten (Größe passt nicht zu den Pixeln)")?;

    let mut frames = Vec::new();
    for size in [256u32, 48, 32, 16] {
        let resized = if src.width() == size && src.height() == size {
            src.clone()
        } else {
            image::imageops::resize(&src, size, size, FilterType::Lanczos3)
        };
        frames.push(
            IcoFrame::as_png(resized.as_raw(), size, size, ExtendedColorType::Rgba8)
                .context("Icon konnte nicht kodiert werden")?,
        );
    }

    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let file = File::create(out)
        .with_context(|| format!("Icon-Datei konnte nicht erstellt werden: {}", out.display()))?;
    IcoEncoder::new(std::io::BufWriter::new(file))
        .encode_images(&frames)
        .context("ICO-Datei konnte nicht geschrieben werden")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_jpeg2000_samples() {
        assert_eq!(to_rgba(&[1, 2, 3, 4, 5, 6], 2, false).unwrap(), vec![1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(to_rgba(&[9, 8], 1, true).unwrap(), vec![9, 9, 9, 8]);
        assert!(to_rgba(&[1, 2, 3, 4], 1, false).is_none());
        assert!(decode_jp2(b"\x00\x00\x00\x0cjP  broken").is_none());
    }
}
