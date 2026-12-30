//! Filigrane, intestazioni, numeri di pagina, Bates, sfondi.
use anyhow::{Context, Result, ensure};
use lopdf::{Object, ObjectId, Stream, dictionary};
use turbopdf_core::Rect;

use crate::editor::Tx;
use crate::font::{Look, Typeset};
use crate::redact::view_matrix;
use crate::util::{self, n, now, page_geom, text};
use crate::{annot, picture};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Clone, Debug)]
pub enum Mark {
    /// Testo o immagine al centro.
    Watermark { text: String, picture: Option<(u32, u32, Vec<u8>)>, color: [f32; 3], opacity: f32, angle: f32, under: bool },
    /// Riga con `{pagina}`, `{totale}`, `{data}`, `{file}` e `{bates}`.
    Line { text: String, place: Place, size: f32, color: [f32; 3], margin: f32, first: usize, digits: usize },
    Background([f32; 3]),
}

/// Riconosce le aggiunte di turboPDF, per poterle togliere.
const TAG: &str = "/TurboPDFMark BMC";

pub fn fill(t: &str, page: usize, total: usize, file: &str, bates: &str) -> String {
    let [y, m, d, ..] = now();
    t.replace("{pagina}", &(page + 1).to_string()).replace("{page}", &(page + 1).to_string()).replace("{totale}", &total.to_string()).replace("{total}", &total.to_string())
        .replace("{data}", &format!("{d:02}/{m:02}/{y}")).replace("{date}", &format!("{d:02}/{m:02}/{y}")).replace("{file}", file).replace("{bates}", bates)
}

pub fn apply(tx: &mut Tx, pages: &[usize], mark: &Mark, file: &str) -> Result<()> {
    let all = tx.pages();
    let total = all.len();
    let ids: Vec<ObjectId> = pages.iter().map(|i| all.get(*i).copied().context("pagina inesistente")).collect::<Result<_>>()?;
    let gs = |tx: &mut Tx, a: f32| tx.add(dictionary! { "Type" => "ExtGState", "ca" => a, "CA" => a });
    match mark {
        Mark::Background(c) => {
            for p in ids {
                let r = page_geom(tx.doc(), p).crop;
                tx.wrap_content(p, format!("{TAG} {} {} {} rg {} {} {} {} re f EMC", n(c[0]), n(c[1]), n(c[2]), n(r.l), n(r.b), n(r.w()), n(r.h())), true)?;
            }
        }
        Mark::Watermark { text, picture, color, opacity, angle, under } => {
            let g = gs(tx, *opacity);
            let set = if picture.is_none() {
                ensure!(!text.trim().is_empty(), "scrivi il testo della filigrana");
                Some(Typeset::new(tx, &Look { bold: true, ..Look::sans() }, text, "TPW")?)
            } else {
                None
            };
            let im = picture.as_ref().map(|(w, h, px)| annot::image_object(tx, *w, *h, px)).transpose()?;
            let (sin, cos) = angle.to_radians().sin_cos();
            for p in ids {
                let geom = page_geom(tx.doc(), p);
                let (w, h) = geom.size();
                let mut s = format!("{TAG} q {} cm /TPWG gs ", view_matrix(&geom).0.map(n).join(" "));
                s += &format!("{} {} {} {} {} {} cm ", n(cos), n(sin), n(-sin), n(cos), n(w / 2.0), n(h / 2.0));
                if let (Some(im), Some((iw, ih, _))) = (im, picture) {
                    let k = (w * 0.6 / *iw as f32).min(h * 0.6 / *ih as f32);
                    let (iw, ih) = (*iw as f32 * k, *ih as f32 * k);
                    s += &format!("{} 0 0 {} {} {} cm /TPWI Do ", n(iw), n(ih), n(-iw / 2.0), n(-ih / 2.0));
                    tx.page_resource(p, "XObject", &dictionary! { "TPWI" => im })?;
                } else if let Some(t) = &set {
                    let lines: Vec<&str> = text.lines().collect();
                    let widest = lines.iter().map(|l| t.width(l)).fold(0.1, f32::max);
                    // la diagonale disponibile dipende dall'angolo
                    let room = (w / cos.abs().max(0.01)).min(h / sin.abs().max(0.01)) * 0.8;
                    let size = (room / widest).min(h * 0.18);
                    s += &format!("{} {} {} rg BT {} TL ", n(color[0]), n(color[1]), n(color[2]), n(size * 1.1));
                    let mut y = (lines.len() as f32 / 2.0 - 0.75) * size * 1.1 - size * 0.08;
                    for l in &lines {
                        s += &format!("1 0 0 1 {} {} Tm {} ", n(-t.width(l) * size / 2.0), n(y), t.show(l, size));
                        y -= size * 1.1;
                    }
                    s += "ET ";
                    tx.page_resource(p, "Font", &t.resources())?;
                }
                tx.page_resource(p, "ExtGState", &dictionary! { "TPWG" => g })?;
                tx.wrap_content(p, s + "Q EMC", *under)?;
            }
        }
        Mark::Line { text, place, size, color, margin, first, digits } => {
            ensure!(!text.trim().is_empty(), "scrivi il testo da ripetere");
            let list: Vec<String> = pages.iter().enumerate().map(|(k, i)| fill(text, *i, total, file, &format!("{:0w$}", first + k, w = *digits))).collect();
            let prefix = format!("TPL{}", *place as u8);
            let t = Typeset::new(tx, &Look::sans(), &list.concat(), &prefix)?;
            for (p, s) in ids.into_iter().zip(list) {
                let geom = page_geom(tx.doc(), p);
                let (w, h) = geom.size();
                let tw = t.width(&s) * size;
                let x = match place {
                    Place::TopLeft | Place::BottomLeft => *margin,
                    Place::Top | Place::Bottom => (w - tw) / 2.0,
                    _ => w - margin - tw,
                };
                let y = if matches!(place, Place::TopLeft | Place::Top | Place::TopRight) { h - margin - size * 0.8 } else { *margin };
                tx.page_resource(p, "Font", &t.resources())?;
                tx.wrap_content(p, format!("{TAG} q {} cm {} {} {} rg BT {} {} Td {} ET Q EMC", view_matrix(&geom).0.map(n).join(" "), n(color[0]), n(color[1]), n(color[2]), n(x), n(y), t.show(&s, *size)), false)?;
            }
        }
    }
    Ok(())
}

/// Toglie filigrane e righe aggiunte da turboPDF.
pub fn remove(tx: &mut Tx) -> Result<usize> {
    let mut count = 0;
    for p in tx.pages() {
        let Ok(Object::Array(a)) = tx.dict(p)?.get(b"Contents").cloned() else { continue };
        let ours = |o: &Object| {
            let Ok(s) = util::deref(tx.doc(), o).as_stream() else { return false };
            let body = s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone());
            body.windows(TAG.len()).any(|w| w == TAG.as_bytes())
        };
        let mut hits = Vec::new();
        for (i, o) in a.iter().enumerate() {
            if ours(o) {
                hits.push(i);
            }
        }
        if hits.is_empty() {
            continue;
        }
        count += hits.len();
        let mut out = a.clone();
        for i in &hits {
            // il flusso chiudeva anche il `q` messo prima del contenuto originale
            let s = util::deref(tx.doc(), &a[*i]).as_stream()?;
            let body = s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone());
            let keep = if body.starts_with(b"\nQ") { b"\nQ\n".to_vec() } else { b"\n".to_vec() };
            out[*i] = tx.add(Stream::new(Default::default(), keep)).into();
        }
        tx.dict_mut(p)?.set("Contents", out);
        tx.touch(p);
    }
    Ok(count)
}

/// Link su un'area della pagina.
pub fn link(tx: &mut Tx, page: ObjectId, r: Rect, uri: Option<&str>, to: Option<ObjectId>) -> Result<()> {
    let mut d = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => util::rect_obj(&r), "Border" => vec![0.into(), 0.into(), 0.into()] };
    match (uri, to) {
        (Some(u), _) => d.set("A", dictionary! { "S" => "URI", "URI" => text(u) }),
        (_, Some(p)) => d.set("Dest", vec![p.into(), "Fit".into()]),
        _ => anyhow::bail!("indica dove porta il collegamento"),
    }
    let id = tx.add(d);
    annot::attach(tx, page, id)
}

/// Pagina nuova con un'immagine, grande quanto l'immagine o adattata al foglio.
pub fn picture_page(tx: &mut Tx, at: usize, data: &[u8], sheet: Option<(f32, f32)>) -> Result<ObjectId> {
    let format = image::guess_format(data).context("immagine non riconosciuta")?;
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), format).into_decoder()?;
    use image::ImageDecoder as _;
    let turn = reader.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let (w, h) = reader.dimensions();
    let plain = matches!(reader.color_type(), image::ColorType::L8 | image::ColorType::Rgb8);
    let (id, w, h) = if format == image::ImageFormat::Jpeg && turn == image::metadata::Orientation::NoTransforms && plain && !is_cmyk(data) {
        // il JPEG entra così com'è: nessuna perdita
        let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "BitsPerComponent" => 8, "ColorSpace" => if reader.color_type() == image::ColorType::L8 { "DeviceGray" } else { "DeviceRGB" }, "Filter" => "DCTDecode" }, data.to_vec());
        s.allows_compression = false;
        (tx.add(s), w, h)
    } else {
        let mut im = image::DynamicImage::from_decoder(reader)?;
        im.apply_orientation(turn);
        let (w, h) = (im.width(), im.height());
        if im.color().has_alpha() { (annot::image_object(tx, w, h, &im.to_rgba8())?, w, h) } else { (tx.add(picture::object(&im, None)?), w, h) }
    };
    let (iw, ih) = (w as f32 * 72.0 / 150.0, h as f32 * 72.0 / 150.0);
    let (pw, ph) = sheet.map_or((iw, ih), |s| if (iw > ih) == (s.0 > s.1) { s } else { (s.1, s.0) });
    let k = if sheet.is_some() { ((pw - 36.0) / iw).min((ph - 36.0) / ih) } else { 1.0 };
    let page = crate::pages::insert_blank(tx, at, (pw, ph))?;
    tx.page_resource(page, "XObject", &dictionary! { "I" => id })?;
    tx.set_page_content(page, format!("q {} 0 0 {} {} {} cm /I Do Q", n(iw * k), n(ih * k), n((pw - iw * k) / 2.0), n((ph - ih * k) / 2.0)).into_bytes())?;
    Ok(page)
}

/// Quattro componenti nell'intestazione del JPEG.
fn is_cmyk(data: &[u8]) -> bool {
    let mut i = 2;
    while i + 9 < data.len() && data[i] == 0xFF {
        let (m, len) = (data[i + 1], u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize);
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            return data[i + 9] == 4;
        }
        i += 2 + len;
    }
    false
}
