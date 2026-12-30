use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use turbopdf_core::{PageGeom, Rect};

/// Quanto può diventare grande un solo flusso: pochi byte compressi possono gonfiarsi fino a riempire la memoria.
pub const MOST: usize = 512 << 20;
/// Lo stesso per il contenuto di una pagina, che poi si scompone in milioni di operazioni.
const PAGE: usize = 128 << 20;
/// Contenuto di una pagina, tutti i flussi uniti. Troppo grande è un errore, mai una pagina vuota: riscrivendola si perderebbe tutto.
pub fn content(doc: &Document, page: ObjectId) -> anyhow::Result<Vec<u8>> {
    match doc.get_page_content_with_limit(page, PAGE) {
        Err(lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded { .. })) => anyhow::bail!("il contenuto di questa pagina è troppo grande"),
        r => Ok(r.unwrap_or_default()),
    }
}
/// Segue i riferimenti; `Null` se mancano.
pub fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map_or(&Object::Null, |r| r.1)
}
pub fn get<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> &'a Object {
    d.get(key).map_or(&Object::Null, |o| deref(doc, o))
}
/// Valore di una pagina o di un campo, ereditato dai genitori se manca.
pub fn inherited<'a>(doc: &'a Document, mut d: &'a Dictionary, key: &[u8]) -> &'a Object {
    for _ in 0..64 {
        let v = get(doc, d, key);
        if !matches!(v, Object::Null) {
            return v;
        }
        let Ok(p) = get(doc, d, b"Parent").as_dict() else { break };
        d = p;
    }
    &Object::Null
}
pub fn floats(doc: &Document, o: &Object) -> Vec<f32> {
    o.as_array().map(|a| a.iter().filter_map(|v| deref(doc, v).as_float().ok()).collect()).unwrap_or_default()
}
pub fn rect(doc: &Document, o: &Object) -> Option<Rect> {
    match floats(doc, o)[..] {
        [a, b, c, d] => Some(Rect::new(a, b, c, d)),
        _ => None,
    }
}
pub fn rect_obj(r: &Rect) -> Object {
    vec![r.l.into(), r.b.into(), r.r.into(), r.t.into()].into()
}
pub fn page_geom(doc: &Document, page: ObjectId) -> PageGeom {
    let empty = Dictionary::new();
    let d = doc.get_dictionary(page).unwrap_or(&empty);
    let media = rect(doc, inherited(doc, d, b"MediaBox")).filter(|r| !r.is_empty()).unwrap_or(Rect::new(0.0, 0.0, 612.0, 792.0));
    let crop = rect(doc, inherited(doc, d, b"CropBox")).and_then(|c| c.intersect(&media)).unwrap_or(media);
    let rot = inherited(doc, d, b"Rotate").as_i64().unwrap_or(0);
    PageGeom { crop, rot: (rot / 90).rem_euclid(4) as u8 }
}

/// Stringa di testo: ASCII com'è, altrimenti UTF-16.
pub fn text(s: &str) -> Object {
    if s.is_ascii() {
        return Object::String(s.as_bytes().to_vec(), StringFormat::Literal);
    }
    let mut b = vec![0xFE, 0xFF];
    b.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
    Object::String(b, StringFormat::Hexadecimal)
}
pub fn read_text(o: &Object) -> String {
    match o {
        Object::String(..) => lopdf::decode_text_string(o).unwrap_or_default(),
        Object::Name(n) => String::from_utf8_lossy(n).into_owned(),
        _ => String::new(),
    }
}

/// Giorni dal 1970 in anno, mese, giorno.
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
pub fn now() -> [i64; 6] {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (y, m, d) = civil(s.div_euclid(86_400));
    let t = s.rem_euclid(86_400);
    [y, m, d, t / 3600, t / 60 % 60, t % 60]
}
pub fn date() -> Object {
    let [y, m, d, h, mi, s] = now();
    Object::string_literal(format!("D:{y:04}{m:02}{d:02}{h:02}{mi:02}{s:02}Z"))
}
/// `D:20261228...` in `28/12/2026`.
pub fn show_date(s: &str) -> String {
    let s = s.trim_start_matches("D:");
    if s.len() >= 8 && s.is_char_boundary(8) && s[..8].bytes().all(|b| b.is_ascii_digit()) { format!("{}/{}/{}", &s[6..8], &s[4..6], &s[..4]) } else { String::new() }
}

pub fn real(v: f32) -> Object {
    v.into()
}

/// Numero come lo scrive un content stream.
pub fn n(v: f32) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_numbers_are_written_as_pdf_wants() {
        assert_eq!(civil(20_815), (2026, 12, 28));
        assert_eq!((n(1.5), n(-0.0001), n(100.0)), ("1.5".into(), "0".into(), "100".into()));
        assert_eq!(show_date("D:20261228101500Z"), "28/12/2026");
    }
    #[test]
    fn accented_text_survives() {
        assert_eq!(read_text(&text("Perché €")), "Perché €");
    }
}
