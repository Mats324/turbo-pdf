//! Immagini dentro il PDF: lettura dei pixel e riscrittura.
use anyhow::{Context, Result};
use image::{DynamicImage, GrayImage, RgbImage};
use lopdf::{Document, Object, Stream, dictionary};

use crate::util::{deref, get};

enum Space {
    Gray,
    Rgb,
    Cmyk,
    Indexed(Box<Space>, Vec<u8>),
}

fn space(doc: &Document, o: &Object) -> Option<Space> {
    match deref(doc, o) {
        Object::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"G" | b"CalGray" => Some(Space::Gray),
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(Space::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(Space::Cmyk),
            _ => None,
        },
        Object::Array(a) => match deref(doc, a.first()?).as_name().ok()? {
            b"ICCBased" => match get(doc, &deref(doc, a.get(1)?).as_stream().ok()?.dict, b"N").as_i64().ok()? {
                1 => Some(Space::Gray),
                3 => Some(Space::Rgb),
                4 => Some(Space::Cmyk),
                _ => None,
            },
            b"CalRGB" => Some(Space::Rgb),
            b"CalGray" => Some(Space::Gray),
            b"Indexed" | b"I" => {
                let table = match deref(doc, a.get(3)?) {
                    Object::String(s, _) => s.clone(),
                    Object::Stream(s) => s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone()),
                    _ => return None,
                };
                Some(Space::Indexed(Box::new(space(doc, a.get(1)?)?), table))
            }
            _ => None,
        },
        _ => None,
    }
}

fn rgb(s: &Space, p: &[u8]) -> [u8; 3] {
    match s {
        Space::Gray => [p[0]; 3],
        Space::Rgb => [p[0], p[1], p[2]],
        Space::Cmyk => {
            let k = 255 - p[3] as u32;
            [0, 1, 2].map(|i| ((255 - p[i] as u32) * k / 255) as u8)
        }
        Space::Indexed(base, table) => {
            let n = channels(base);
            let i = p[0] as usize * n;
            table.get(i..i + n).map_or([0; 3], |c| rgb(base, c))
        }
    }
}
fn channels(s: &Space) -> usize {
    match s {
        Space::Gray | Space::Indexed(..) => 1,
        Space::Rgb => 3,
        Space::Cmyk => 4,
    }
}

/// Pixel dell'immagine. `None` per i formati che non sappiamo leggere: chi chiama deve avere un'alternativa.
pub fn decode(doc: &Document, s: &Stream) -> Option<DynamicImage> {
    let d = &s.dict;
    let (w, h) = (get(doc, d, b"Width").as_i64().ok()? as u32, get(doc, d, b"Height").as_i64().ok()? as u32);
    if w == 0 || h == 0 || w as u64 * h as u64 > 200_000_000 || get(doc, d, b"ImageMask").as_bool().unwrap_or(false) {
        return None;
    }
    let filters = s.filters().unwrap_or_default();
    let invert = d.get(b"Decode").ok().map(|o| crate::util::floats(doc, o)).is_some_and(|v| v.first() == Some(&1.0));
    if filters == [b"DCTDecode"] {
        // CMYK di Adobe: i colori invertiti non sono riconoscibili con certezza
        if get(doc, d, b"ColorSpace").as_name().is_ok_and(|n| n == b"DeviceCMYK") || matches!(space(doc, get(doc, d, b"ColorSpace")), Some(Space::Cmyk)) {
            return None;
        }
        return image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg).ok();
    }
    if filters.iter().any(|f| !matches!(*f, b"FlateDecode" | b"LZWDecode" | b"ASCII85Decode" | b"ASCIIHexDecode" | b"RunLengthDecode")) {
        return None;
    }
    let data = if filters.is_empty() { s.content.clone() } else { s.decompressed_content_with_limit(crate::util::MOST).ok()? };
    let bits = get(doc, d, b"BitsPerComponent").as_i64().unwrap_or(8) as usize;
    let sp = space(doc, get(doc, d, b"ColorSpace"))?;
    let n = channels(&sp);
    let row = (w as usize * n * bits).div_ceil(8);
    if !matches!(bits, 1 | 2 | 4 | 8) || data.len() < row * h as usize {
        return None;
    }
    let indexed = matches!(sp, Space::Indexed(..));
    let max = (1u32 << bits) - 1;
    let mut out = Vec::with_capacity(w as usize * h as usize * 3);
    let mut px = vec![0u8; n];
    for r in data.chunks_exact(row).take(h as usize) {
        for x in 0..w as usize {
            for (c, v) in px.iter_mut().enumerate() {
                let i = x * n + c;
                let raw = if bits == 8 { r[i] } else { r[i * bits / 8] >> (8 - bits - (i * bits) % 8) & max as u8 };
                let raw = if invert { max as u8 - raw } else { raw };
                *v = if indexed { raw } else { (raw as u32 * 255 / max) as u8 };
            }
            out.extend(rgb(&sp, &px));
        }
    }
    let im = RgbImage::from_raw(w, h, out)?;
    if matches!(sp, Space::Gray) { Some(GrayImage::from_raw(w, h, im.pixels().map(|p| p.0[0]).collect())?.into()) } else { Some(im.into()) }
}

/// Sostituisce i pixel mantenendo maschera e altre proprietà.
pub fn replace(s: &mut Stream, im: &DynamicImage, jpeg: Option<u8>) -> Result<()> {
    let gray = matches!(im, DynamicImage::ImageLuma8(_));
    let (w, h) = (im.width(), im.height());
    let raw = if gray { im.to_luma8().into_raw() } else { im.to_rgb8().into_raw() };
    let d = &mut s.dict;
    for k in [b"DecodeParms".as_slice(), b"Decode", b"Filter", b"Intent"] {
        d.remove(k);
    }
    d.set("Width", w as i64);
    d.set("Height", h as i64);
    d.set("BitsPerComponent", 8);
    d.set("ColorSpace", if gray { "DeviceGray" } else { "DeviceRGB" });
    match jpeg {
        Some(q) => {
            let mut b = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, q).encode(&raw, w, h, if gray { image::ExtendedColorType::L8 } else { image::ExtendedColorType::Rgb8 }).context("JPEG")?;
            s.set_content(b);
            s.dict.set("Filter", "DCTDecode");
        }
        None => {
            s.set_content(raw);
            s.compress()?;
        }
    }
    Ok(())
}

/// Nuova immagine opaca, JPEG se conviene.
pub fn object(im: &DynamicImage, jpeg: Option<u8>) -> Result<Stream> {
    let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image" }, Vec::new());
    replace(&mut s, im, jpeg)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_and_indexed_pixels_are_read() {
        let doc = Document::new();
        let one = Stream::new(dictionary! { "Width" => 3, "Height" => 1, "BitsPerComponent" => 1, "ColorSpace" => "DeviceGray" }, vec![0b1010_0000]);
        assert_eq!(decode(&doc, &one).unwrap().to_luma8().into_raw(), [255, 0, 255]);
        let table = Object::String(vec![1, 2, 3, 4, 5, 6], lopdf::StringFormat::Literal);
        let idx = Stream::new(dictionary! { "Width" => 2, "Height" => 1, "BitsPerComponent" => 4, "ColorSpace" => vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), table] }, vec![0x10]);
        assert_eq!(decode(&doc, &idx).unwrap().to_rgb8().into_raw(), [4, 5, 6, 1, 2, 3]);
    }
    #[test]
    fn short_data_is_refused() {
        let s = Stream::new(dictionary! { "Width" => 9, "Height" => 9, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB" }, vec![0; 5]);
        assert!(decode(&Document::new(), &s).is_none());
    }
}
