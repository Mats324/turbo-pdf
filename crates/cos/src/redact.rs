//! Censura: ciò che sta sotto il riquadro viene tolto dal file, non coperto.
use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use turbopdf_core::Rect;

use crate::content::Matrix;
use crate::editor::{Editor, Tx};
use crate::font::{Look, Typeset};
use crate::scan::{self, FontCache, Item, Show, scan, write_items};
use crate::util::{self, get, n, page_geom, read_text};
use crate::{annot, picture};

#[derive(Clone, Debug)]
pub struct Style {
    pub fill: [f32; 3],
    /// Scritta sopra il riquadro, per esempio "OMISSIS".
    pub label: String,
}
impl Default for Style {
    fn default() -> Self {
        Self { fill: [0.0; 3], label: String::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Clean,
    /// Sotto il riquadro c'è un'immagine in un formato che non sappiamo riscrivere:
    /// la pagina va sostituita con [`replace_page`].
    NeedsPicture,
}

/// Quota del glifo coperta oltre la quale va tolto. Bassa di proposito: nel dubbio si toglie.
const TOUCH: f32 = 0.12;

fn covered(r: &Rect, areas: &[Rect]) -> bool {
    let a = (r.w() * r.h()).max(1e-6);
    areas.iter().any(|q| r.intersect(q).is_some_and(|i| i.w() * i.h() / a > TOUCH) || q.contains(r.center().0, r.center().1))
}
fn inside(r: &Rect, areas: &[Rect]) -> bool {
    areas.iter().any(|q| r.l >= q.l - 0.5 && r.b >= q.b - 0.5 && r.r <= q.r + 0.5 && r.t <= q.t + 0.5)
}

struct Work<'a> {
    areas: &'a [Rect],
    fonts: FontCache,
    unreadable: bool,
    depth: usize,
}

/// Riscrive un content stream senza ciò che cade nelle aree. Restituisce anche le risorse sostituite.
fn clean(tx: &mut Tx, w: &mut Work, content: &[u8], res: &Dictionary, ctm: Matrix) -> Result<(Vec<u8>, HashMap<Vec<u8>, ObjectId>)> {
    let fonts = w.fonts.of(tx.doc(), res);
    let sc = scan(content, &fonts, ctm);
    let mut edits: Vec<(std::ops::Range<usize>, Vec<u8>)> = Vec::new();
    let mut swaps = HashMap::new();
    let mut touched_text = false;

    for s in &sc.shows {
        let gone: Vec<usize> = s.glyphs.iter().filter(|g| covered(&g.core, w.areas)).map(|g| g.item).collect();
        if gone.is_empty() {
            continue;
        }
        touched_text = true;
        let font = &fonts[&s.font];
        let mut items = Vec::new();
        for (i, it) in s.items.iter().enumerate() {
            if gone.contains(&i) {
                // lo spazio resta, il glifo no
                let unit = s.size / 1000.0 * s.tz;
                items.push(Item::Kern(if unit != 0.0 { -s.step(font, it) / unit } else { 0.0 }));
            } else {
                items.push(*it);
            }
        }
        edits.push((s.span.clone(), rewrite(s, &write_items(font, &items)).into_bytes()));
    }
    for d in &sc.inline {
        let r = d.matrix.rect(&Rect::new(0.0, 0.0, 1.0, 1.0));
        if inside(&r, w.areas) {
            // `BI` e dizionario restano prima di `ID`: si toglie tutto fino a `BI`
            let start = content[..d.span.start].windows(2).rposition(|p| p == b"BI").unwrap_or(d.span.start);
            edits.push((start..d.span.end, Vec::new()));
        } else if w.areas.iter().any(|a| a.intersect(&r).is_some()) {
            w.unreadable = true;
        }
    }
    for p in &sc.paths {
        // i tracciati interamente coperti possono essere lettere disegnate
        if inside(&p.rect, w.areas) {
            edits.push((p.span.clone(), b"n".to_vec()));
        }
    }
    let xo = get(tx.doc(), res, b"XObject").as_dict().cloned().unwrap_or_default();
    for (k, d) in sc.draws.iter().enumerate() {
        let Some(id) = xo.get(&d.name).ok().and_then(|o| o.as_reference().ok()) else { continue };
        let Ok(s) = tx.doc().get_object(id).and_then(Object::as_stream).cloned() else { continue };
        let new = match get(tx.doc(), &s.dict, b"Subtype").as_name().unwrap_or(b"") {
            b"Image" => {
                let r = d.matrix.rect(&Rect::new(0.0, 0.0, 1.0, 1.0));
                if !w.areas.iter().any(|a| a.intersect(&r).is_some()) {
                    continue;
                }
                if inside(&r, w.areas) {
                    edits.push((d.span.clone(), Vec::new()));
                    continue;
                }
                match blacken(tx, &s, &d.matrix, w.areas)? {
                    Some(id) => id,
                    None => {
                        w.unreadable = true;
                        continue;
                    }
                }
            }
            b"Form" => {
                let m = Matrix::from(&util::floats(tx.doc(), get(tx.doc(), &s.dict, b"Matrix"))).then(&d.matrix);
                let bbox = util::rect(tx.doc(), get(tx.doc(), &s.dict, b"BBox")).map(|b| m.rect(&b));
                if bbox.is_some_and(|b| !w.areas.iter().any(|a| a.intersect(&b).is_some())) {
                    continue;
                }
                if w.depth > 8 {
                    w.unreadable = true;
                    continue;
                }
                let inner = get(tx.doc(), &s.dict, b"Resources").as_dict().cloned().unwrap_or_else(|_| res.clone());
                let body = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
                w.depth += 1;
                let (body, sub) = clean(tx, w, &body, &inner, m)?;
                w.depth -= 1;
                let resources = swap(tx.doc(), inner, &sub, &body);
                let mut f = Stream::new(s.dict.clone(), body);
                f.dict.remove(b"Filter");
                f.dict.remove(b"DecodeParms");
                f.dict.set("Resources", resources);
                f.compress()?;
                tx.add(f)
            }
            _ => continue,
        };
        let name = format!("TPR{}_{k}", new.0);
        edits.push((d.span.clone(), format!("/{name} Do").into_bytes()));
        swaps.insert(name.into_bytes(), new);
    }
    if touched_text {
        // il testo alternativo ripeterebbe ciò che è stato tolto
        for m in &sc.marks {
            if content[m.clone()].windows(10).any(|w| w == b"ActualText") || content[m.clone()].windows(4).any(|w| w == b"/Alt") {
                edits.push((m.clone(), b"/Span <<>> BDC".to_vec()));
            }
        }
    }
    edits.sort_by_key(|e| (e.0.start, std::cmp::Reverse(e.0.end)));
    let (mut out, mut at) = (Vec::with_capacity(content.len()), 0);
    for (r, new) in edits {
        if r.start < at {
            continue;
        }
        out.extend(&content[at..r.start]);
        out.extend(new);
        at = r.end;
    }
    out.extend(&content[at..]);
    Ok((out, swaps))
}

/// `'` e `"` cambiano anche la riga e le spaziature: si rendono espliciti.
pub fn rewrite(s: &Show, tj: &str) -> String {
    match s.op.as_slice() {
        b"'" => format!("T* {tj}"),
        b"\"" => format!("{} Tw {} Tc T* {tj}", n(s.tw), n(s.tc)),
        _ => tj.into(),
    }
}

/// Aggiorna le risorse: entrano le copie censurate ed escono le voci che il nuovo contenuto non usa più.
/// Lasciarle significherebbe tenere nel file l'originale, raggiungibile e intatto.
fn swap(doc: &Document, mut res: Dictionary, new: &HashMap<Vec<u8>, ObjectId>, content: &[u8]) -> Dictionary {
    let mut xo = get(doc, &res, b"XObject").as_dict().cloned().unwrap_or_default();
    if xo.is_empty() && new.is_empty() {
        return res;
    }
    let used: std::collections::HashSet<Vec<u8>> = crate::content::operators(content).iter().filter(|o| o.name == b"Do").map(|o| o.name_arg(content, 0)).collect();
    let stale: Vec<Vec<u8>> = xo.iter().map(|(k, _)| k.clone()).filter(|k| !used.contains(k)).collect();
    for k in stale {
        xo.remove(&k);
    }
    for (k, v) in new {
        xo.set(k.clone(), *v);
    }
    res.set("XObject", xo);
    res
}

fn blacken(tx: &mut Tx, s: &Stream, m: &Matrix, areas: &[Rect]) -> Result<Option<ObjectId>> {
    let (Some(mut im), Some(inv)) = (picture::decode(tx.doc(), s), m.invert()) else { return Ok(None) };
    let (w, h) = (im.width() as f32, im.height() as f32);
    let jpeg = s.filters().is_ok_and(|f| f == [b"DCTDecode"]).then_some(88);
    let mut gray = matches!(im, image::DynamicImage::ImageLuma8(_)).then(|| im.to_luma8());
    let mut rgb = if gray.is_none() { Some(im.to_rgb8()) } else { None };
    let mut spots = Vec::new();
    for a in areas {
        // un pixel in più per lato: la compressione sparge il contenuto oltre il bordo
        let q = inv.rect(a);
        let (x0, x1) = ((q.l * w - 1.0).floor().max(0.0) as u32, ((q.r * w + 1.0).ceil().max(0.0) as u32).min(w as u32));
        let (y0, y1) = (((1.0 - q.t) * h - 1.0).floor().max(0.0) as u32, (((1.0 - q.b) * h + 1.0).ceil().max(0.0) as u32).min(h as u32));
        spots.push((x0, y0, x1, y1));
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(g) = &mut gray { g.put_pixel(x, y, image::Luma([0])) }
                if let Some(c) = &mut rgb { c.put_pixel(x, y, image::Rgb([0; 3])) }
            }
        }
    }
    im = gray.map(Into::into).or(rgb.map(Into::into)).unwrap();
    let mut new = s.clone();
    picture::replace(&mut new, &im, jpeg)?;
    // la maschera può contenere la stessa sagoma: nelle aree diventa piena
    if let Ok(r) = s.dict.get(b"SMask").and_then(Object::as_reference) {
        let mask = tx.doc().get_object(r)?.as_stream()?.clone();
        let Some(mm) = picture::decode(tx.doc(), &mask) else { return Ok(None) };
        let mut mm = mm.to_luma8();
        let (kx, ky) = (mm.width() as f32 / w, mm.height() as f32 / h);
        for (x0, y0, x1, y1) in &spots {
            for y in (*y0 as f32 * ky) as u32..((*y1 as f32 * ky).ceil() as u32).min(mm.height()) {
                for x in (*x0 as f32 * kx) as u32..((*x1 as f32 * kx).ceil() as u32).min(mm.width()) {
                    mm.put_pixel(x, y, image::Luma([255]));
                }
            }
        }
        let mut ms = mask.clone();
        picture::replace(&mut ms, &mm.into(), None)?;
        new.dict.set("SMask", tx.add(ms));
    } else if s.dict.has(b"Mask") {
        return Ok(None);
    }
    for k in [b"Metadata".as_slice(), b"PieceInfo", b"Alternates", b"OPI"] {
        new.dict.remove(k);
    }
    Ok(Some(tx.add(new)))
}

fn drop_annotations(tx: &mut Tx, page: ObjectId, areas: &[Rect]) -> Result<()> {
    for id in annot::ids(tx.doc(), page) {
        let Ok(d) = tx.dict(id).cloned() else { continue };
        let Some(r) = util::rect(tx.doc(), get(tx.doc(), &d, b"Rect")) else { continue };
        if !areas.iter().any(|a| a.intersect(&r).is_some()) {
            continue;
        }
        if get(tx.doc(), &d, b"Subtype").as_name().is_ok_and(|s| s == b"Widget") {
            // il campo resta, il suo valore no
            let mut field = Some(id);
            for _ in 0..16 {
                let Some(f) = field else { break };
                let dm = tx.dict_mut(f)?;
                for k in [b"V".as_slice(), b"DV", b"RV", b"AP", b"TU"] {
                    dm.remove(k);
                }
                field = dm.get(b"Parent").and_then(Object::as_reference).ok();
            }
        } else {
            annot::remove(tx, page, id)?;
        }
    }
    Ok(())
}

fn paint(tx: &mut Tx, page: ObjectId, areas: &[Rect], style: &Style) -> Result<()> {
    let g = page_geom(tx.doc(), page);
    let mut s = format!("{} {} {} rg ", n(style.fill[0]), n(style.fill[1]), n(style.fill[2]));
    for a in areas {
        s += &format!("{} {} {} {} re f ", n(a.l), n(a.b), n(a.w()), n(a.h()));
    }
    if !style.label.trim().is_empty() {
        let t = Typeset::new(tx, &Look { bold: true, ..Look::sans() }, &style.label, "TPR")?;
        tx.page_resource(page, "Font", &t.resources())?;
        let light = style.fill.iter().sum::<f32>() < 1.5;
        s += if light { "1 g " } else { "0 g " };
        for a in areas {
            let (w, h, m) = annot::upright(&g, a);
            let size = (h * 0.7).min(w * 0.9 / t.width(&style.label).max(0.1)).min(14.0);
            let m: Vec<f32> = m.iter().map(|v| v.as_float().unwrap_or(0.0)).collect();
            let (x, y) = (-t.width(&style.label) * size / 2.0, -size * 0.35);
            let c = a.center();
            s += &format!("BT {} {} {} {} {} {} Tm {} {} Td {} ET ", n(m[0]), n(m[1]), n(m[2]), n(m[3]), n(c.0), n(c.1), n(x), n(y), t.show(&style.label, size));
        }
    }
    tx.wrap_content(page, s, false)
}

/// Censura le aree di una pagina.
pub fn page(tx: &mut Tx, id: ObjectId, areas: &[Rect], style: &Style) -> Result<Outcome> {
    let content = tx.page_content(id)?;
    let res = scan::resources(tx.doc(), id)?;
    let mut w = Work { areas, fonts: FontCache::default(), unreadable: false, depth: 0 };
    let (body, swaps) = clean(tx, &mut w, &content, &res, Matrix::ID)?;
    if w.unreadable {
        return Ok(Outcome::NeedsPicture);
    }
    let res = swap(tx.doc(), res, &swaps, &body);
    tx.dict_mut(id)?.set("Resources", res);
    tx.set_page_content(id, body)?;
    finish(tx, id, areas, style)?;
    Ok(Outcome::Clean)
}

fn finish(tx: &mut Tx, id: ObjectId, areas: &[Rect], style: &Style) -> Result<()> {
    drop_annotations(tx, id, areas)?;
    paint(tx, id, areas, style)?;
    let d = tx.dict_mut(id)?;
    for k in [b"Thumb".as_slice(), b"PieceInfo", b"Metadata"] {
        d.remove(k);
    }
    // descrizioni per lettori di schermo legate a questa pagina
    let said: Vec<ObjectId> = tx.doc().objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|d| d.has(b"S") && (d.has(b"ActualText") || d.has(b"Alt") || d.has(b"E")) && d.get(b"Pg").and_then(Object::as_reference).map_or(true, |p| p == id))).map(|o| *o.0).collect();
    for s in said {
        let d = tx.dict_mut(s)?;
        for k in [b"ActualText".as_slice(), b"Alt", b"E"] {
            d.remove(k);
        }
    }
    tx.require_rewrite();
    Ok(())
}

/// Sostituisce la pagina con la sua immagine, già disegnata da chi chiama, annerendo le aree nei pixel.
pub fn replace_page(tx: &mut Tx, id: ObjectId, mut im: image::RgbImage, areas: &[Rect], style: &Style) -> Result<()> {
    let g = page_geom(tx.doc(), id);
    let (vw, vh) = g.size();
    let (kx, ky) = (im.width() as f32 / vw, im.height() as f32 / vh);
    for a in areas {
        let v = g.rect_to_view(a);
        for y in ((v.1 * ky - 1.0).max(0.0) as u32)..(((v.1 + v.3) * ky + 1.0) as u32).min(im.height()) {
            for x in ((v.0 * kx - 1.0).max(0.0) as u32)..(((v.0 + v.2) * kx + 1.0) as u32).min(im.width()) {
                im.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
    }
    let pic = tx.add(picture::object(&im.into(), Some(90))?);
    let m = view_matrix(&g);
    let m = Matrix([vw, 0.0, 0.0, vh, 0.0, 0.0]).then(&m);
    tx.dict_mut(id)?.set("Resources", dictionary! { "XObject" => dictionary! { "P" => pic } });
    tx.set_page_content(id, format!("q {} cm /P Do Q", m.0.map(n).join(" ")).into_bytes())?;
    finish(tx, id, areas, style)
}

/// Dallo spazio di chi legge (origine in basso a sinistra, y in alto) a quello della pagina.
pub fn view_matrix(g: &turbopdf_core::PageGeom) -> Matrix {
    let c = &g.crop;
    Matrix(match g.rot % 4 {
        0 => [1.0, 0.0, 0.0, 1.0, c.l, c.b],
        1 => [0.0, 1.0, -1.0, 0.0, c.r, c.b],
        2 => [-1.0, 0.0, 0.0, -1.0, c.r, c.t],
        _ => [0.0, -1.0, 1.0, 0.0, c.l, c.t],
    })
}

/// Toglie autore, titolo, XMP, miniature e dati privati dei programmi.
pub fn metadata(tx: &mut Tx) -> Result<()> {
    if let Ok(r) = tx.doc().trailer.get(b"Info").and_then(Object::as_reference) {
        tx.remove(r);
    }
    tx.trailer_mut().remove(b"Info");
    drop_keys(tx, &[b"Metadata", b"PieceInfo", b"Thumb", b"LastModified"])
}

/// Dati di lavoro di altri programmi e miniature: spesso pesano più della pagina e nessun lettore li usa.
pub fn private_data(tx: &mut Tx) -> Result<()> {
    drop_keys(tx, &[b"PieceInfo", b"Thumb"])
}

fn drop_keys(tx: &mut Tx, keys: &[&[u8]]) -> Result<()> {
    let ids: Vec<ObjectId> = tx.doc().objects.iter().filter(|(_, o)| {
        let d = match o { Object::Dictionary(d) => d, Object::Stream(s) => &s.dict, _ => return false };
        keys.iter().any(|k| d.has(k))
    }).map(|o| *o.0).collect();
    for id in ids {
        let d = tx.dict_mut(id)?;
        for k in keys {
            d.remove(k);
        }
    }
    tx.require_rewrite();
    Ok(())
}

/// Titoli dell'indice e altre stringhe che ripetono un termine censurato.
pub fn strings(tx: &mut Tx, terms: &[String]) -> Result<usize> {
    let low: Vec<String> = terms.iter().map(|t| t.to_lowercase()).filter(|t| !t.is_empty()).collect();
    fn fix(o: &mut Object, low: &[String], n: &mut usize) {
        match o {
            Object::String(..) => {
                let t = read_text(o).to_lowercase();
                if low.iter().any(|l| t.contains(l)) {
                    *o = util::text("***");
                    *n += 1;
                }
            }
            Object::Array(a) => a.iter_mut().for_each(|o| fix(o, low, n)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| fix(o, low, n)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| fix(o, low, n)),
            _ => {}
        }
    }
    let mut count = names(tx, &low)?;
    let ids: Vec<ObjectId> = tx.doc().objects.keys().copied().collect();
    // script e testo formattato possono stare in un flusso invece che in una stringa
    let mut texts = std::collections::BTreeSet::new();
    fn refs(o: &Object, out: &mut std::collections::BTreeSet<ObjectId>) {
        match o {
            Object::Array(a) => a.iter().for_each(|o| refs(o, out)),
            Object::Dictionary(d) => for (k, v) in d.iter() {
                match v {
                    Object::Reference(r) if matches!(k.as_slice(), b"JS" | b"RC" | b"RV") => { out.insert(*r); }
                    v => refs(v, out),
                }
            },
            Object::Stream(s) => refs(&Object::Dictionary(s.dict.clone()), out),
            _ => {}
        }
    }
    tx.doc().objects.values().for_each(|o| refs(o, &mut texts));
    for id in texts {
        let Some(Object::Stream(s)) = tx.doc().objects.get(&id) else { continue };
        let body = read_text(&Object::string_literal(s.decompressed_content().unwrap_or_else(|_| s.content.clone()))).to_lowercase();
        if low.iter().any(|l| body.contains(l)) {
            tx.set(id, lopdf::Stream::new(lopdf::Dictionary::new(), Vec::new()));
            count += 1;
        }
    }
    for id in ids {
        let mut o = tx.doc().objects[&id].clone();
        let before = count;
        fix(&mut o, &low, &mut count);
        if count > before {
            tx.set(id, o);
        }
    }
    Ok(count)
}

/// Le chiavi degli alberi dei nomi devono restare ordinate: le voci con un termine si tolgono
/// e l'albero si riscrive in un solo nodo.
fn names(tx: &mut Tx, low: &[String]) -> Result<usize> {
    let Ok(all) = get(tx.doc(), tx.doc().catalog()?, b"Names").as_dict().cloned() else { return Ok(0) };
    let mut gone = 0;
    for (_, root) in all.iter() {
        let Ok(root) = root.as_reference() else { continue };
        let (mut pairs, mut todo, mut seen) = (Vec::new(), vec![root], std::collections::HashSet::new());
        while let Some(id) = todo.pop() {
            let Ok(d) = tx.dict(id) else { continue };
            if !seen.insert(id) {
                continue;
            }
            if let Ok(a) = get(tx.doc(), d, b"Names").as_array() {
                pairs.extend(a.chunks_exact(2).map(|p| (p[0].clone(), p[1].clone())));
            }
            if let Ok(k) = get(tx.doc(), d, b"Kids").as_array() {
                todo.extend(k.iter().filter_map(|o| o.as_reference().ok()));
            }
        }
        let n = pairs.len();
        pairs.retain(|(k, _)| { let t = read_text(k).to_lowercase(); !low.iter().any(|l| t.contains(l)) });
        if pairs.len() == n {
            continue;
        }
        gone += n - pairs.len();
        pairs.sort_by(|a, b| a.0.as_str().unwrap_or(b"").cmp(b.0.as_str().unwrap_or(b"")));
        for id in seen.into_iter().filter(|i| *i != root) {
            tx.remove(id);
        }
        tx.set(root, dictionary! { "Names" => pairs.into_iter().flat_map(|p| [p.0, p.1]).collect::<Vec<_>>() });
    }
    Ok(gone)
}

/// Cerca i termini in ogni stringa e in ogni flusso decompresso di un file già salvato.
pub fn verify(bytes: &[u8], terms: &[String]) -> Result<()> {
    let doc = Document::load_mem(bytes).context("il file censurato non si riapre")?;
    let low: Vec<String> = terms.iter().map(|t| t.trim().to_lowercase()).filter(|t| t.chars().count() > 2).collect();
    let pats: Vec<Vec<u8>> = low.iter().flat_map(|t| [t.as_bytes().to_vec(), t.encode_utf16().flat_map(u16::to_be_bytes).collect(), t.encode_utf16().flat_map(u16::to_le_bytes).collect()]).collect();
    fn walk(o: &Object, low: &[String]) -> bool {
        match o {
            Object::String(..) => { let t = read_text(o).to_lowercase(); low.iter().any(|l| t.contains(l)) }
            Object::Array(a) => a.iter().any(|o| walk(o, low)),
            Object::Dictionary(d) => d.iter().any(|(_, o)| walk(o, low)),
            Object::Stream(s) => s.dict.iter().any(|(_, o)| walk(o, low)),
            _ => false,
        }
    }
    for (id, o) in &doc.objects {
        let mut hit = walk(o, &low);
        if let Object::Stream(s) = o && !get(&doc, &s.dict, b"Subtype").as_name().is_ok_and(|n| n == b"Image") && !s.dict.has(b"Length1") {
            let body = s.decompressed_content().unwrap_or_else(|_| s.content.clone()).to_ascii_lowercase();
            hit |= pats.iter().any(|p| body.windows(p.len()).any(|w| w == p.as_slice()));
        }
        if hit {
            bail!("un termine censurato è ancora nel file (oggetto {}): il risultato non è stato consegnato", id.0);
        }
    }
    Ok(())
}

impl Editor {
    /// Riquadri di censura uno per pagina, con ciò che va sostituito con un'immagine.
    pub fn redact(&mut self, marks: &[(usize, Vec<Rect>)], style: &Style, mut picture: impl FnMut(usize) -> Result<image::RgbImage>) -> Result<usize> {
        let ids = self.page_ids();
        self.run("Censura", |tx| {
            let mut pictures = 0;
            for (i, areas) in marks.iter().filter(|m| !m.1.is_empty()) {
                let id = *ids.get(*i).context("pagina inesistente")?;
                if page(tx, id, areas, style)? == Outcome::NeedsPicture {
                    replace_page(tx, id, picture(*i)?, areas, style)?;
                    pictures += 1;
                }
            }
            // la copia XML del modulo conserverebbe il testo appena tolto dalla pagina
            crate::field::drop_xfa(tx)?;
            Ok(pictures)
        })
    }
}
