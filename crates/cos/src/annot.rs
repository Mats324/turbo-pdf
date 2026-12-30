//! Annotazioni. Ognuna porta il proprio aspetto (`/AP`): così ogni lettore la mostra uguale.
use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use turbopdf_core::{PageGeom, Rect};

use crate::editor::{Editor, Tx};
use crate::font::{Look, Typeset};
use crate::util::{self, date, get, n, page_geom, read_text, rect_obj, text};

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Highlight(Vec<Rect>),
    Underline(Vec<Rect>),
    Strike(Vec<Rect>),
    Squiggly(Vec<Rect>),
    /// Appunto: posizione dell'angolo in alto a sinistra.
    Note(f32, f32),
    Square(Rect),
    Circle(Rect),
    Line { from: (f32, f32), to: (f32, f32), arrow: bool },
    Ink(Vec<Vec<(f32, f32)>>),
    /// `family` vuota: carattere predefinito.
    FreeText { rect: Rect, size: f32, family: String },
    Stamp(Rect),
    /// Immagine RGBA: firma o timbro personale.
    Image { rect: Rect, w: u32, h: u32, rgba: Vec<u8> },
    /// Distanza con unità per punto e nome dell'unità.
    Distance { from: (f32, f32), to: (f32, f32), per_point: f32, unit: String },
    /// Area di un poligono chiuso.
    Area { points: Vec<(f32, f32)>, per_point: f32, unit: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub color: [f32; 3],
    pub opacity: f32,
    pub width: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self { color: [1.0, 0.85, 0.1], opacity: 1.0, width: 1.5 }
    }
}

#[derive(Clone, Debug)]
pub struct Info {
    pub id: ObjectId,
    pub kind: String,
    pub rect: Rect,
    pub contents: String,
    pub author: String,
    pub date: String,
    pub color: [f32; 3],
}

/// Riquadro diritto per chi legge, anche se la pagina è ruotata: larghezza, altezza e matrice.
pub fn upright(g: &PageGeom, r: &Rect) -> (f32, f32, Vec<Object>) {
    let (w, h) = if g.rot % 2 == 0 { (r.w(), r.h()) } else { (r.h(), r.w()) };
    let m = match g.rot % 4 {
        0 => [1, 0, 0, 1],
        1 => [0, 1, -1, 0],
        2 => [-1, 0, 0, -1],
        _ => [0, -1, 1, 0],
    };
    (w, h, m.into_iter().chain([0, 0]).map(Object::from).collect())
}

fn quads(rs: &[Rect]) -> Object {
    rs.iter().flat_map(|r| [r.l, r.t, r.r, r.t, r.l, r.b, r.r, r.b]).map(util::real).collect::<Vec<_>>().into()
}
fn rgb(c: &[f32; 3], op: &str) -> String {
    format!("{} {} {} {op}", n(c[0]), n(c[1]), n(c[2]))
}
fn bounds(p: &[(f32, f32)]) -> Rect {
    p.iter().skip(1).fold(Rect::new(p[0].0, p[0].1, p[0].0, p[0].1), |r, q| r.union(&Rect { l: q.0, b: q.1, r: q.0, t: q.1 }))
}
fn ellipse(r: &Rect) -> String {
    let (cx, cy) = r.center();
    let (a, b) = (r.w() / 2.0, r.h() / 2.0);
    let (p, q) = (a * 0.5523, b * 0.5523);
    let c = |v: [f32; 6]| v.iter().map(|v| n(*v)).collect::<Vec<_>>().join(" ") + " c ";
    format!("{} {} m ", n(cx + a), n(cy)) + &c([cx + a, cy + q, cx + p, cy + b, cx, cy + b]) + &c([cx - p, cy + b, cx - a, cy + q, cx - a, cy]) + &c([cx - a, cy - q, cx - p, cy - b, cx, cy - b]) + &c([cx + p, cy - b, cx + a, cy - q, cx + a, cy])
}
fn arrow_head(from: (f32, f32), to: (f32, f32), size: f32) -> String {
    let a = (to.1 - from.1).atan2(to.0 - from.0);
    let p = |d: f32| (to.0 - size * (a + d).cos(), to.1 - size * (a + d).sin());
    let (p, q) = (p(0.45), p(-0.45));
    format!("{} {} m {} {} l {} {} l S ", n(p.0), n(p.1), n(to.0), n(to.1), n(q.0), n(q.1))
}
/// Linea morbida per i tratti a mano: ogni punto medio è un nodo, ogni punto un controllo.
fn smooth(p: &[(f32, f32)]) -> String {
    let mut s = format!("{} {} m ", n(p[0].0), n(p[0].1));
    let mut cur = p[0];
    for w in p.windows(2).skip(1) {
        let (c, e) = (w[0], ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0));
        let k = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
        s += &format!("{} {} {} {} {} {} c ", n(k(cur.0, c.0)), n(k(cur.1, c.1)), n(k(e.0, c.0)), n(k(e.1, c.1)), n(e.0), n(e.1));
        cur = e;
    }
    let l = p[p.len() - 1];
    s + &format!("{} {} l S ", n(l.0), n(l.1))
}

/// Numero con al più due decimali e virgola.
fn measure(v: f32, unit: &str) -> String {
    format!("{} {unit}", format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').replace('.', ","))
}
pub fn area(p: &[(f32, f32)]) -> f32 {
    (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a.0 * b.1 - b.0 * a.1 }).sum::<f32>().abs() / 2.0
}

/// Immagine RGBA con trasparenza, compressa senza perdita.
pub fn image_object(tx: &mut Tx, w: u32, h: u32, rgba: &[u8]) -> Result<ObjectId> {
    ensure!(w > 0 && h > 0 && rgba.len() == (w * h * 4) as usize, "immagine non valida");
    let mut im = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 }, rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect());
    im.compress()?;
    if rgba.chunks_exact(4).any(|p| p[3] != 255) {
        let mut mask = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, rgba.chunks_exact(4).map(|p| p[3]).collect());
        mask.compress()?;
        im.dict.set("SMask", tx.add(mask));
    }
    Ok(tx.add(im))
}

pub fn add(tx: &mut Tx, page: ObjectId, shape: &Shape, style: &Style, contents: &str, author: &str) -> Result<ObjectId> {
    let geom = page_geom(tx.doc(), page);
    let c = &style.color;
    let w = style.width;
    let mut d = Dictionary::new();
    let mut res = Dictionary::new();
    let mut blend = "Normal";
    let mut matrix = None;
    let mut bbox = None;
    let mut contents = contents.to_string();
    let stroke = format!("{} {} w 1 J 1 j ", rgb(c, "RG"), n(w));
    let label = |tx: &mut Tx, res: &mut Dictionary, s: &str, at: (f32, f32)| -> Result<(String, Rect)> {
        let t = Typeset::new(tx, &Look::sans(), s, "F")?;
        res.set("Font", t.resources());
        let tw = t.width(s) * 9.0;
        let r = Rect::new(at.0 - tw / 2.0 - 3.0, at.1 - 6.0, at.0 + tw / 2.0 + 3.0, at.1 + 7.0);
        Ok((format!("1 1 1 rg {} {} {} {} re f {} BT {} {} Td {} ET ", n(r.l), n(r.b), n(r.w()), n(r.h()), rgb(c, "rg"), n(r.l + 3.0), n(at.1 - 2.5), t.show(s, 9.0)), r))
    };
    let (subtype, rect, ap) = match shape {
        Shape::Highlight(rs) | Shape::Underline(rs) | Shape::Strike(rs) | Shape::Squiggly(rs) => {
            let first = rs.first().context("nessun testo selezionato")?;
            let mut s = String::new();
            for r in rs {
                match shape {
                    Shape::Highlight(_) => s += &format!("{} {} {} {} {} re f ", rgb(c, "rg"), n(r.l), n(r.b), n(r.w()), n(r.h())),
                    Shape::Squiggly(_) => {
                        s += &format!("{} 0.8 w {} {} m ", rgb(c, "RG"), n(r.l), n(r.b + 0.5));
                        let (mut x, mut up) = (r.l, true);
                        while x < r.r {
                            x += 2.0;
                            s += &format!("{} {} l ", n(x.min(r.r)), n(r.b + if up { 2.2 } else { 0.5 }));
                            up = !up;
                        }
                        s += "S ";
                    }
                    _ => {
                        let y = if matches!(shape, Shape::Strike(_)) { r.b + r.h() * 0.42 } else { r.b + r.h() * 0.08 };
                        s += &format!("{} {} w {} {} m {} {} l S ", rgb(c, "RG"), n((r.h() * 0.07).max(0.6)), n(r.l), n(y), n(r.r), n(y));
                    }
                }
            }
            d.set("QuadPoints", quads(rs));
            let name = match shape {
                Shape::Highlight(_) => {
                    blend = "Multiply";
                    "Highlight"
                }
                Shape::Underline(_) => "Underline",
                Shape::Strike(_) => "StrikeOut",
                _ => "Squiggly",
            };
            (name, rs.iter().fold(*first, |a, r| a.union(r)).inflate(1.0), s)
        }
        Shape::Note(x, y) => {
            let (vx, vy) = geom.to_view(*x, *y);
            let r = geom.rect_to_page(vx, vy, 20.0, 20.0);
            let (_, _, m) = upright(&geom, &r);
            (matrix, bbox) = (Some(m), Some(Rect::new(0.0, 0.0, 20.0, 20.0)));
            d.set("Name", "Comment");
            ("Text", r, format!("{} 0.35 0.35 0.35 RG 0.8 w 2 6 m 2 18 l 18 18 l 18 6 l 9 6 l 5 2 l 5 6 l h B 0.25 0.25 0.25 RG 5 14 m 15 14 l 5 10.5 m 12 10.5 l S", rgb(c, "rg")))
        }
        Shape::Square(r) | Shape::Circle(r) => {
            let i = r.inflate(-w / 2.0);
            let path = if matches!(shape, Shape::Square(_)) { format!("{} {} {} {} re S", n(i.l), n(i.b), n(i.w()), n(i.h())) } else { ellipse(&i) + "s" };
            (if matches!(shape, Shape::Square(_)) { "Square" } else { "Circle" }, *r, stroke.clone() + &path)
        }
        Shape::Line { from, to, arrow } => {
            d.set("L", vec![util::real(from.0), util::real(from.1), util::real(to.0), util::real(to.1)]);
            let mut s = stroke.clone() + &format!("{} {} m {} {} l S ", n(from.0), n(from.1), n(to.0), n(to.1));
            if *arrow {
                d.set("LE", vec!["None".into(), "OpenArrow".into()]);
                s += &arrow_head(*from, *to, 6.0 + w * 3.0);
            }
            ("Line", bounds(&[*from, *to]).inflate(8.0 + w * 3.0), s)
        }
        Shape::Ink(lines) => {
            let all: Vec<_> = lines.iter().flatten().copied().collect();
            ensure!(lines.iter().any(|l| l.len() > 1), "tratto troppo corto");
            d.set("InkList", lines.iter().map(|l| Object::Array(l.iter().flat_map(|p| [util::real(p.0), util::real(p.1)]).collect())).collect::<Vec<_>>());
            ("Ink", bounds(&all).inflate(w + 1.0), stroke.clone() + &lines.iter().filter(|l| l.len() > 1).map(|l| smooth(l)).collect::<String>())
        }
        Shape::FreeText { rect, size, family } => {
            let (bw, bh, m) = upright(&geom, rect);
            (matrix, bbox) = (Some(m), Some(Rect::new(0.0, 0.0, bw, bh)));
            let t = Typeset::new(tx, &Look { family: family.clone(), ..Look::sans() }, &contents, "F")?;
            res.set("Font", t.resources());
            let mut s = format!("{} BT {} TL 2 {} Td ", rgb(c, "rg"), n(size * 1.25), n(bh - 2.0 - t.ascent * size));
            for l in t.wrap(&contents, *size, bw - 4.0) {
                s += &(t.show(&l, *size) + " T* ");
            }
            d.set("DA", Object::string_literal(format!("/Helv {} Tf {}", n(*size), rgb(c, "rg"))));
            d.set("TPSize", *size);
            d.set("TPFamily", text(family));
            ("FreeText", *rect, s + "ET")
        }
        Shape::Stamp(rect) => {
            let (bw, bh, m) = upright(&geom, rect);
            (matrix, bbox) = (Some(m), Some(Rect::new(0.0, 0.0, bw, bh)));
            let up = contents.to_uppercase();
            let t = Typeset::new(tx, &Look { bold: true, ..Look::sans() }, &up, "F")?;
            res.set("Font", t.resources());
            let size = ((bw - 16.0) / t.width(&up).max(0.1)).min(bh * 0.6).max(1.0);
            let x = (bw - t.width(&up) * size) / 2.0;
            d.set("Name", "TurboPDF");
            ("Stamp", *rect, format!("{} {} 2 w 1.5 1.5 {} {} re S BT {} {} Td {} ET", rgb(c, "RG"), rgb(c, "rg"), n(bw - 3.0), n(bh - 3.0), n(x), n((bh - size * 0.72) / 2.0), t.show(&up, size)))
        }
        Shape::Image { rect, w, h, rgba } => {
            let (bw, bh, m) = upright(&geom, rect);
            (matrix, bbox) = (Some(m), Some(Rect::new(0.0, 0.0, bw, bh)));
            let im = image_object(tx, *w, *h, rgba)?;
            res.set("XObject", dictionary! { "I" => im });
            d.set("Name", "TurboPDFImage");
            ("Stamp", *rect, format!("{} 0 0 {} 0 0 cm /I Do", n(bw), n(bh)))
        }
        Shape::Distance { from, to, per_point, unit } => {
            let len = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt() * per_point;
            contents = measure(len, unit);
            d.set("L", vec![util::real(from.0), util::real(from.1), util::real(to.0), util::real(to.1)]);
            d.set("LE", vec!["OpenArrow".into(), "OpenArrow".into()]);
            d.set("IT", "LineDimension");
            let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            let (l, r) = label(tx, &mut res, &contents, mid)?;
            ("Line", bounds(&[*from, *to]).inflate(12.0).union(&r), stroke.clone() + &format!("{} {} m {} {} l S ", n(from.0), n(from.1), n(to.0), n(to.1)) + &arrow_head(*from, *to, 7.0) + &arrow_head(*to, *from, 7.0) + &l)
        }
        Shape::Area { points, per_point, unit } => {
            ensure!(points.len() > 2, "servono almeno tre punti");
            contents = measure(area(points) * per_point * per_point, &format!("{unit}²"));
            d.set("Vertices", points.iter().flat_map(|p| [util::real(p.0), util::real(p.1)]).collect::<Vec<_>>());
            d.set("IT", "PolygonDimension");
            let path: String = points.iter().enumerate().map(|(i, p)| format!("{} {} {} ", n(p.0), n(p.1), if i == 0 { "m" } else { "l" })).collect();
            let b = bounds(points);
            let (l, r) = label(tx, &mut res, &contents, b.center())?;
            ("Polygon", b.inflate(w + 1.0).union(&r), stroke.clone() + &path + "s " + &l)
        }
    };
    res.set("ExtGState", dictionary! { "G" => dictionary! { "BM" => blend, "ca" => style.opacity, "CA" => style.opacity } });
    let mut form = Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect_obj(&bbox.unwrap_or(rect)), "Resources" => res, "Group" => dictionary! { "S" => "Transparency" } },
        format!("/G gs {ap}").into_bytes(),
    );
    if let Some(m) = matrix {
        form.dict.set("Matrix", m);
    }
    form.compress()?;
    let ap = tx.add(form);
    d.extend(&dictionary! {
        "Type" => "Annot", "Subtype" => subtype, "Rect" => rect_obj(&rect), "P" => page, "F" => 4,
        "C" => c.iter().map(|v| util::real(*v)).collect::<Vec<_>>(), "CA" => style.opacity, "BS" => dictionary! { "W" => w },
        "Contents" => text(&contents), "T" => text(author), "M" => date(), "CreationDate" => date(),
        "NM" => Object::string_literal(format!("tp-{}-{}", ap.0, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()))),
        "AP" => dictionary! { "N" => ap },
    });
    if author.trim().is_empty() { d.remove(b"T"); }
    let id = tx.add(d);
    attach(tx, page, id)?;
    Ok(id)
}

/// Mette un'annotazione in fondo all'elenco della pagina.
pub fn attach(tx: &mut Tx, page: ObjectId, id: ObjectId) -> Result<()> {
    match tx.dict(page)?.get(b"Annots").ok().cloned() {
        Some(Object::Reference(r)) if tx.doc().get_object(r).is_ok_and(|o| o.as_array().is_ok()) => tx.obj_mut(r)?.as_array_mut()?.push(id.into()),
        Some(Object::Array(mut a)) => {
            a.push(id.into());
            tx.dict_mut(page)?.set("Annots", a);
        }
        _ => tx.dict_mut(page)?.set("Annots", vec![id.into()]),
    }
    tx.touch(page);
    Ok(())
}

pub fn ids(doc: &Document, page: ObjectId) -> Vec<ObjectId> {
    doc.get_dictionary(page).ok().and_then(|d| get(doc, d, b"Annots").as_array().ok()).map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect()).unwrap_or_default()
}

/// Annotazioni leggibili come commenti: senza link, campi e finestrelle.
pub fn list(doc: &Document, page: ObjectId) -> Vec<Info> {
    ids(doc, page)
        .into_iter()
        .filter_map(|id| {
            let d = doc.get_dictionary(id).ok()?;
            let kind = String::from_utf8_lossy(get(doc, d, b"Subtype").as_name().ok()?).into_owned();
            if matches!(kind.as_str(), "Link" | "Widget" | "Popup") {
                return None;
            }
            let c = util::floats(doc, get(doc, d, b"C"));
            let color = match c[..] {
                [r, g, b] => [r, g, b],
                [g] => [g; 3],
                _ => [0.5; 3],
            };
            Some(Info { id, kind, rect: util::rect(doc, get(doc, d, b"Rect"))?, contents: read_text(get(doc, d, b"Contents")), author: read_text(get(doc, d, b"T")), date: util::show_date(&read_text(get(doc, d, b"M"))), color })
        })
        .collect()
}

pub fn remove(tx: &mut Tx, page: ObjectId, id: ObjectId) -> Result<()> {
    let popup = tx.dict(id).ok().and_then(|d| d.get(b"Popup").and_then(Object::as_reference).ok());
    let gone = |o: &Object| o.as_reference().is_ok_and(|r| r == id || Some(r) == popup);
    let list: Vec<Object> = get(tx.doc(), tx.dict(page)?, b"Annots").as_array().context("nessuna annotazione")?.iter().filter(|o| !gone(o)).cloned().collect();
    match tx.dict(page)?.get(b"Annots").ok().cloned() {
        Some(Object::Reference(r)) => tx.set(r, list),
        _ => tx.dict_mut(page)?.set("Annots", list),
    }
    tx.remove(id);
    if let Some(p) = popup {
        tx.remove(p);
    }
    tx.touch(page);
    Ok(())
}

/// Sposta o ridimensiona: l'aspetto segue il riquadro.
pub fn set_rect(tx: &mut Tx, page: ObjectId, id: ObjectId, to: Rect) -> Result<()> {
    let from = util::rect(tx.doc(), get(tx.doc(), tx.dict(id)?, b"Rect")).context("annotazione senza riquadro")?;
    let (kx, ky) = (to.w() / from.w().max(0.01), to.h() / from.h().max(0.01));
    let map = |i: usize, v: f32| if i % 2 == 0 { to.l + (v - from.l) * kx } else { to.b + (v - from.b) * ky };
    let conv = |a: &[Object]| -> Object { a.iter().enumerate().map(|(i, v)| util::real(map(i, v.as_float().unwrap_or(0.0)))).collect::<Vec<_>>().into() };
    let d = tx.dict_mut(id)?;
    for k in ["QuadPoints", "L", "Vertices"] {
        if let Ok(a) = d.get(k.as_bytes()).and_then(Object::as_array) {
            let v = conv(a);
            d.set(k, v);
        }
    }
    if let Ok(a) = d.get(b"InkList").and_then(Object::as_array) {
        let v: Vec<Object> = a.iter().map(|l| l.as_array().map_or(Object::Null, |l| conv(l))).collect();
        d.set("InkList", v);
    }
    d.set("Rect", rect_obj(&to));
    d.set("M", date());
    tx.touch(page);
    Ok(())
}

pub fn set_contents(tx: &mut Tx, page: ObjectId, id: ObjectId, s: &str) -> Result<()> {
    let info = list(tx.doc(), page).into_iter().find(|i| i.id == id).context("annotazione mancante")?;
    let size = tx.dict(id)?.get(b"TPSize").and_then(Object::as_float).ok();
    if let ("FreeText", Some(size)) = (info.kind.as_str(), size) {
        // il testo è anche l'aspetto: si rifà
        let color = tx.dict(id)?.get(b"DA").map(read_text).unwrap_or_default().split_whitespace().rev().skip(1).take(3).filter_map(|v| v.parse().ok()).collect::<Vec<f32>>();
        let color = if let [b, g, r] = color[..] { [r, g, b] } else { [0.0; 3] };
        let family = tx.dict(id)?.get(b"TPFamily").map(read_text).unwrap_or_default();
        remove(tx, page, id)?;
        add(tx, page, &Shape::FreeText { rect: info.rect, size, family }, &Style { color, ..Style::default() }, s, &info.author)?;
        return Ok(());
    }
    let d = tx.dict_mut(id)?;
    d.set("Contents", text(s));
    d.set("M", date());
    tx.touch(page);
    Ok(())
}

/// Rende le annotazioni parte della pagina.
pub fn flatten(tx: &mut Tx, page: ObjectId, forms_too: bool) -> Result<usize> {
    let mut content = String::new();
    let mut xo = Dictionary::new();
    let (mut kept, mut done) = (Vec::new(), 0);
    let list = get(tx.doc(), tx.dict(page)?, b"Annots").as_array().cloned().unwrap_or_default();
    for o in list {
        let doc = tx.doc();
        let Ok(d) = util::deref(doc, &o).as_dict() else { continue };
        let kind = get(doc, d, b"Subtype").as_name().unwrap_or(b"");
        if kind == b"Link" || (kind == b"Widget" && !forms_too) {
            kept.push(o);
            continue;
        }
        let flags = get(doc, d, b"F").as_i64().unwrap_or(0);
        if kind == b"Popup" || flags & 2 != 0 {
            continue;
        }
        let Some((id, m)) = appearance(doc, d) else { continue };
        let name = format!("TPF{done}");
        content += &format!("q {} cm /{name} Do Q\n", m.map(n).join(" "));
        xo.set(name, id);
        done += 1;
    }
    if done > 0 {
        tx.page_resource(page, "XObject", &xo)?;
        tx.wrap_content(page, content, false)?;
    }
    if kept.is_empty() { tx.dict_mut(page)?.remove(b"Annots"); } else { tx.dict_mut(page)?.set("Annots", kept) }
    tx.touch(page);
    Ok(done)
}

/// Aspetto normale di un'annotazione e matrice che lo porta nel suo riquadro (ISO 32000, 12.5.5).
pub fn appearance(doc: &Document, d: &Dictionary) -> Option<(ObjectId, [f32; 6])> {
    use crate::content::Matrix;
    let ap = get(doc, d, b"AP").as_dict().ok()?;
    let mut o = ap.get(b"N").ok()?;
    if let Ok(states) = util::deref(doc, o).as_dict() && util::deref(doc, o).as_stream().is_err() {
        o = states.get(get(doc, d, b"AS").as_name().ok()?).ok()?;
    }
    let id = o.as_reference().ok()?;
    let form = doc.get_object(id).ok()?.as_stream().ok()?;
    let bbox = util::rect(doc, get(doc, &form.dict, b"BBox"))?;
    let m = Matrix::from(&util::floats(doc, get(doc, &form.dict, b"Matrix")));
    let (q, r) = (m.rect(&bbox), util::rect(doc, get(doc, d, b"Rect"))?);
    let (sx, sy) = (if q.w() > 0.0 { r.w() / q.w() } else { 1.0 }, if q.h() > 0.0 { r.h() / q.h() } else { 1.0 });
    Some((id, [sx, 0.0, 0.0, sy, r.l - q.l * sx, r.b - q.b * sy]))
}

impl Editor {
    /// Rifiuta le annotazioni che invaliderebbero una certificazione.
    pub fn annotate(&mut self, page: ObjectId, shape: &Shape, style: &Style, contents: &str, author: &str) -> Result<ObjectId> {
        ensure!(!matches!(self.certification(), Some(1 | 2)), "chi ha certificato questo documento non ammette commenti: salva una copia per annotarla");
        self.run("Commento", |tx| add(tx, page, shape, style, contents, author))
    }
}

/// Cambia colore, spessore e opacità di un commento già messo: lo si ridisegna con la stessa forma.
pub fn restyle(tx: &mut Tx, page: ObjectId, id: ObjectId, style: &Style) -> Result<ObjectId> {
    let info = list(tx.doc(), page).into_iter().find(|i| i.id == id).context("annotazione mancante")?;
    let d = tx.dict(id)?.clone();
    let nums = |k: &[u8]| util::floats(tx.doc(), get(tx.doc(), &d, k));
    let quads = || -> Vec<Rect> { nums(b"QuadPoints").chunks_exact(8).map(|q| { let (x, y): (Vec<f32>, Vec<f32>) = q.chunks_exact(2).map(|p| (p[0], p[1])).unzip(); let f = |v: &[f32], g: fn(f32, f32) -> f32| v.iter().copied().reduce(g).unwrap_or(0.0); Rect::new(f(&x, f32::min), f(&y, f32::min), f(&x, f32::max), f(&y, f32::max)) }).collect() };
    let shape = match info.kind.as_str() {
        "Highlight" => Shape::Highlight(quads()),
        "Underline" => Shape::Underline(quads()),
        "StrikeOut" => Shape::Strike(quads()),
        "Squiggly" => Shape::Squiggly(quads()),
        // una misura ha anche una scritta calcolata: ridisegnarla la perderebbe
        _ if d.has(b"IT") && info.kind != "FreeText" => anyhow::bail!("il colore di una misura non si cambia dopo"),
        "Square" => Shape::Square(info.rect),
        "Circle" => Shape::Circle(info.rect),
        "Line" => { let l = nums(b"L"); anyhow::ensure!(l.len() == 4, "linea incompleta"); Shape::Line { from: (l[0], l[1]), to: (l[2], l[3]), arrow: get(tx.doc(), &d, b"LE").as_array().is_ok_and(|a| a.iter().any(|o| o.as_name().is_ok_and(|n| n != b"None"))) } }
        "Ink" => Shape::Ink(get(tx.doc(), &d, b"InkList").as_array()?.iter().map(|l| util::floats(tx.doc(), l).chunks_exact(2).map(|p| (p[0], p[1])).collect()).collect()),
        "FreeText" if d.has(b"TPSize") => Shape::FreeText { rect: info.rect, size: d.get(b"TPSize")?.as_float()?, family: d.get(b"TPFamily").map(read_text).unwrap_or_default() },
        "Text" => Shape::Note(info.rect.l, info.rect.t),
        _ => anyhow::bail!("il colore di questo commento non si può cambiare"),
    };
    remove(tx, page, id)?;
    add(tx, page, &shape, style, &info.contents, &info.author)
}
