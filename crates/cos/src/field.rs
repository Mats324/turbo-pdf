//! Campi dei moduli: elenco, compilazione, creazione.
use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use turbopdf_core::Rect;

use crate::annot::{self, upright};
use crate::editor::{Editor, Tx};
use crate::font::{Look, Typeset};
use crate::util::{self, deref, get, inherited, n, page_geom, read_text, rect_obj, text};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text { multiline: bool, password: bool, comb: Option<usize>, max: Option<usize> },
    Check,
    Radio,
    /// Scelte come valore interno e testo mostrato.
    Choice { options: Vec<(String, String)>, combo: bool, multi: bool },
    Button,
    Signature,
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub id: ObjectId,
    pub page: usize,
    pub rect: Rect,
    /// Stato che accende questa casella.
    pub on: String,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub id: ObjectId,
    pub name: String,
    pub label: String,
    pub kind: Kind,
    pub value: String,
    pub read_only: bool,
    pub required: bool,
    pub widgets: Vec<Widget>,
}

fn acro(doc: &Document) -> Option<&Dictionary> {
    get(doc, doc.catalog().ok()?, b"AcroForm").as_dict().ok()
}

/// Modulo XFA dinamico: la pagina visibile è solo un avviso, i campi veri stanno nell'XML.
pub fn is_dynamic_xfa(doc: &Document) -> bool {
    acro(doc).is_some_and(|f| f.has(b"XFA")) && doc.catalog().is_ok_and(|c| get(doc, c, b"NeedsRendering").as_bool().unwrap_or(false))
}

pub fn list(doc: &Document) -> Vec<Field> {
    let Some(form) = acro(doc) else { return Vec::new() };
    let mut home = std::collections::HashMap::new();
    for (i, p) in doc.page_iter().enumerate() {
        for a in annot::ids(doc, p) {
            home.insert(a, i);
        }
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut todo: Vec<(ObjectId, String)> = get(doc, form, b"Fields").as_array().map(|a| a.iter().rev().filter_map(|o| Some((o.as_reference().ok()?, String::new()))).collect()).unwrap_or_default();
    while let Some((id, parent)) = todo.pop() {
        let Ok(d) = doc.get_dictionary(id) else { continue };
        if !seen.insert(id) {
            continue;
        }
        let own = read_text(get(doc, d, b"T"));
        let name = if own.is_empty() { parent.clone() } else if parent.is_empty() { own.clone() } else { format!("{parent}.{own}") };
        let kids: Vec<ObjectId> = get(doc, d, b"Kids").as_array().map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect()).unwrap_or_default();
        // figli con un nome sono altri campi, senza nome sono caselle di questo
        if kids.iter().any(|k| doc.get_dictionary(*k).is_ok_and(|d| d.has(b"T"))) {
            todo.extend(kids.into_iter().rev().map(|k| (k, name.clone())));
            continue;
        }
        let ids = if kids.is_empty() { vec![id] } else { kids };
        let widgets: Vec<Widget> = ids.into_iter().filter_map(|w| {
            let wd = doc.get_dictionary(w).ok()?;
            let on = get(doc, wd, b"AP").as_dict().ok().and_then(|a| get(doc, a, b"N").as_dict().ok()).and_then(|n| n.iter().map(|(k, _)| k).find(|k| k.as_slice() != b"Off")).map(|k| String::from_utf8_lossy(k).into_owned()).unwrap_or_else(|| "Yes".into());
            Some(Widget { id: w, page: *home.get(&w)?, rect: util::rect(doc, get(doc, wd, b"Rect"))?, on })
        }).collect();
        let ff = inherited(doc, d, b"Ff").as_i64().unwrap_or(0);
        let bit = |b: u32| ff & (1 << (b - 1)) != 0;
        let v = inherited(doc, d, b"V");
        let max = inherited(doc, d, b"MaxLen").as_i64().ok().map(|m| m.max(0) as usize);
        let kind = match inherited(doc, d, b"FT").as_name().unwrap_or(b"") {
            b"Tx" => Kind::Text { multiline: bit(13), password: bit(14), comb: if bit(25) { max } else { None }, max },
            b"Btn" if bit(17) => Kind::Button,
            b"Btn" if bit(16) => Kind::Radio,
            b"Btn" => Kind::Check,
            b"Ch" => Kind::Choice {
                options: inherited(doc, d, b"Opt").as_array().map(|a| a.iter().map(|o| match deref(doc, o) {
                    Object::Array(p) if p.len() == 2 => (read_text(deref(doc, &p[0])), read_text(deref(doc, &p[1]))),
                    o => (read_text(o), read_text(o)),
                }).collect()).unwrap_or_default(),
                combo: bit(18), multi: bit(22),
            },
            b"Sig" => Kind::Signature,
            _ => continue,
        };
        let value = match v {
            Object::Array(a) => a.iter().map(|o| read_text(deref(doc, o))).collect::<Vec<_>>().join("\n"),
            Object::Dictionary(_) if kind == Kind::Signature => "firmato".into(),
            Object::Stream(s) => String::from_utf8_lossy(&s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_default()).into_owned(),
            v => read_text(v),
        };
        out.push(Field { id, label: read_text(get(doc, d, b"TU")), name, kind, value, read_only: bit(1), required: bit(2), widgets });
    }
    out
}

/// Aspetto dichiarato in `/DA`: corpo e colore.
fn da(doc: &Document, d: &Dictionary) -> (f32, String, bool) {
    let s = match inherited(doc, d, b"DA") {
        Object::Null => acro(doc).map(|f| read_text(get(doc, f, b"DA"))).unwrap_or_default(),
        o => read_text(o),
    };
    let t: Vec<&str> = s.split_whitespace().collect();
    let size = t.iter().position(|x| *x == "Tf").and_then(|i| t.get(i.wrapping_sub(1))).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let color = ["g", "rg", "k"].iter().find_map(|op| { let i = t.iter().position(|x| x == op)?; let n = [1, 3, 4][["g", "rg", "k"].iter().position(|o| o == op)?]; (i >= n).then(|| t[i - n..=i].join(" ")) }).unwrap_or_else(|| "0 g".into());
    (size, color, s.contains("Bold") || s.contains("HeBo"))
}

/// Sfondo e bordo da `/MK` e `/BS`.
fn chrome(doc: &Document, d: &Dictionary, w: f32, h: f32) -> (String, f32) {
    let mk = get(doc, d, b"MK").as_dict().cloned().unwrap_or_default();
    let col = |k: &[u8], up: bool| {
        let v = util::floats(doc, get(doc, &mk, k));
        let op = match (v.len(), up) { (1, true) => "G", (1, _) => "g", (3, true) => "RG", (3, _) => "rg", (4, true) => "K", (4, _) => "k", _ => return None };
        Some(format!("{} {op}", v.iter().map(|v| n(*v)).collect::<Vec<_>>().join(" ")))
    };
    let bw = get(doc, d, b"BS").as_dict().ok().and_then(|b| get(doc, b, b"W").as_float().ok()).unwrap_or(1.0);
    let mut s = String::new();
    if let Some(c) = col(b"BG", false) {
        s += &format!("{c} 0 0 {} {} re f ", n(w), n(h));
    }
    let line = col(b"BC", true).filter(|_| bw > 0.0);
    if let Some(c) = &line {
        s += &format!("{c} {} w {} {} {} {} re S ", n(bw), n(bw / 2.0), n(bw / 2.0), n(w - bw), n(h - bw));
    }
    (s, if line.is_some() { bw } else { 0.0 })
}

fn form_xobject(tx: &mut Tx, w: f32, h: f32, m: Vec<Object>, res: Dictionary, body: String) -> Result<ObjectId> {
    let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect_obj(&Rect::new(0.0, 0.0, w, h)), "Matrix" => m, "Resources" => res }, body.into_bytes());
    s.compress()?;
    Ok(tx.add(s))
}

fn text_look(tx: &mut Tx, page: ObjectId, w: &Widget, value: &str, kind: &Kind) -> Result<()> {
    let d = tx.dict(w.id)?.clone();
    let g = page_geom(tx.doc(), page);
    let (bw, bh, m) = upright(&g, &w.rect);
    let (mut size, color, bold) = da(tx.doc(), &d);
    let (mut s, border) = chrome(tx.doc(), &d, bw, bh);
    let q = inherited(tx.doc(), &d, b"Q").as_i64().unwrap_or(0);
    let (multiline, comb, password) = match kind {
        Kind::Text { multiline, comb, password, .. } => (*multiline, *comb, *password),
        _ => (false, None, false),
    };
    let shown = if password { "•".repeat(value.chars().count()) } else { value.to_string() };
    let mut res = Dictionary::new();
    s += "/Tx BMC ";
    if !shown.is_empty() {
        let t = Typeset::new(tx, &Look { family: "Arial".into(), bold, ..Look::sans() }, &shown, "TPF")?;
        res.set("Font", t.resources());
        let pad = 2.0 + border;
        let room = (bw - 2.0 * pad).max(1.0);
        if size <= 0.0 {
            // corpo automatico: quanto basta per entrare
            size = if multiline { 12.0f32.min(bh * 0.7) } else { (bh * 0.7).min(room / t.width(&shown).max(0.01)).clamp(4.0, 14.0) };
            while multiline && size > 4.0 && t.wrap(&shown, size, room).len() as f32 * size * 1.2 > bh - 2.0 * pad {
                size -= 0.5;
            }
        }
        s += &format!("q {} {} {} {} re W n BT {color} ", n(border), n(border), n(bw - 2.0 * border), n(bh - 2.0 * border));
        let x = |tw: f32| match q { 1 => (bw - tw) / 2.0, 2 => bw - pad - tw, _ => pad };
        if let Some(cells) = comb.filter(|c| *c > 0) {
            let cell = bw / cells as f32;
            for (i, c) in shown.chars().take(cells).enumerate() {
                let c = c.to_string();
                s += &format!("1 0 0 1 {} {} Tm {} ", n(cell * (i as f32 + 0.5) - t.width(&c) * size / 2.0), n((bh - size * 0.72) / 2.0), t.show(&c, size));
            }
        } else if multiline {
            let mut y = bh - pad - size * 0.9;
            for l in t.wrap(&shown, size, room) {
                s += &format!("1 0 0 1 {} {} Tm {} ", n(x(t.width(&l) * size)), n(y), t.show(&l, size));
                y -= size * 1.2;
            }
        } else {
            let l = shown.replace(['\r', '\n'], " ");
            s += &format!("1 0 0 1 {} {} Tm {} ", n(x(t.width(&l) * size)), n((bh - size * 0.72) / 2.0), t.show(&l, size));
        }
        s += "ET Q ";
    }
    s += "EMC";
    let ap = form_xobject(tx, bw, bh, m, res, s)?;
    tx.dict_mut(w.id)?.set("AP", dictionary! { "N" => ap });
    tx.touch(page);
    Ok(())
}

/// Casella senza aspetto: se ne crea uno acceso e uno spento.
fn mark_look(tx: &mut Tx, page: ObjectId, w: &Widget, radio: bool) -> Result<()> {
    let d = tx.dict(w.id)?.clone();
    if get(tx.doc(), &d, b"AP").as_dict().is_ok_and(|a| get(tx.doc(), a, b"N").as_dict().is_ok()) {
        return Ok(());
    }
    let (bw, bh, m) = upright(&page_geom(tx.doc(), page), &w.rect);
    let (mut base, _) = chrome(tx.doc(), &d, bw, bh);
    if base.is_empty() {
        base = format!("0 G 1 w 0.5 0.5 {} {} re S ", n(bw - 1.0), n(bh - 1.0));
    }
    let p = |x: f32, y: f32| format!("{} {}", n(bw * x), n(bh * y));
    let on = if radio { format!("0 g {} w 1 J 0 G {} m {} l S", n(bw.min(bh) * 0.5), p(0.5, 0.5), p(0.5, 0.5)) } else { format!("0 G {} w 1 J 1 j {} m {} l {} l S", n(bw.min(bh) * 0.12), p(0.2, 0.52), p(0.42, 0.27), p(0.8, 0.78)) };
    let off = form_xobject(tx, bw, bh, m.clone(), Dictionary::new(), base.clone())?;
    let on = form_xobject(tx, bw, bh, m, Dictionary::new(), base + &on)?;
    let mut states = dictionary! { "Off" => off };
    states.set(w.on.as_bytes().to_vec(), on);
    tx.dict_mut(w.id)?.set("AP", dictionary! { "N" => states });
    Ok(())
}

/// Compila un campo. Per caselle e pallini il valore è lo stato (`Off` li spegne).
pub fn set(tx: &mut Tx, f: &Field, value: &str) -> Result<()> {
    ensure!(!f.read_only, "il campo «{}» è di sola lettura", f.name);
    let pages = tx.pages();
    match &f.kind {
        Kind::Text { max, .. } => {
            let v: String = value.chars().take(max.filter(|m| *m > 0).unwrap_or(usize::MAX)).collect();
            tx.dict_mut(f.id)?.set("V", text(&v));
            tx.dict_mut(f.id)?.remove(b"RV");
            for w in &f.widgets {
                text_look(tx, pages[w.page], w, &v, &f.kind)?;
            }
        }
        Kind::Choice { options, .. } => {
            let hit: Vec<&(String, String)> = value.split('\n').filter_map(|v| options.iter().find(|o| o.0 == v || o.1 == v)).collect();
            let shown = if hit.is_empty() { value.to_string() } else { hit.iter().map(|h| h.1.as_str()).collect::<Vec<_>>().join(", ") };
            let v = match hit[..] {
                [] => text(value),
                [one] => text(&one.0),
                _ => hit.iter().map(|h| text(&h.0)).collect::<Vec<_>>().into(),
            };
            let d = tx.dict_mut(f.id)?;
            d.set("V", v);
            d.remove(b"I");
            for w in &f.widgets {
                text_look(tx, pages[w.page], w, &shown, &f.kind)?;
            }
        }
        Kind::Check | Kind::Radio => {
            let known = value == "Off" || f.widgets.iter().any(|w| w.on == value);
            ensure!(known, "«{value}» non è una scelta del campo «{}»", f.name);
            tx.dict_mut(f.id)?.set("V", Object::Name(value.as_bytes().to_vec()));
            for w in &f.widgets {
                mark_look(tx, pages[w.page], w, f.kind == Kind::Radio)?;
                tx.dict_mut(w.id)?.set("AS", Object::Name(if w.on == value { value.as_bytes().to_vec() } else { b"Off".to_vec() }));
                tx.touch(pages[w.page]);
            }
        }
        Kind::Button | Kind::Signature => bail!("il campo «{}» non si compila scrivendo", f.name),
    }
    // l'XML di un modulo ibrido contraddirebbe i valori nuovi
    drop_xfa(tx)
}

/// Toglie la seconda copia del modulo, scritta in XML: ripete testi e valori della pagina.
pub fn drop_xfa(tx: &mut Tx) -> Result<()> {
    let root = tx.root()?;
    if acro(tx.doc()).is_some_and(|a| a.has(b"XFA")) {
        tx.sub_dict(root, "AcroForm")?.remove(b"XFA");
    }
    Ok(())
}

impl Editor {
    pub fn fields(&self) -> Vec<Field> {
        list(self.doc())
    }
    /// Compila più campi per nome; restituisce i nomi che non esistono.
    pub fn fill(&mut self, values: &[(String, String)]) -> Result<Vec<String>> {
        ensure!(!is_dynamic_xfa(self.doc()), "questo è un modulo XFA dinamico: si compila solo con Adobe Acrobat");
        ensure!(self.certification() != Some(1), "chi ha certificato questo documento non ammette modifiche");
        let fields = self.fields();
        self.run("Compila modulo", |tx| {
            let mut lost = Vec::new();
            for (k, v) in values {
                match fields.iter().find(|f| f.name == *k) {
                    Some(f) => set(tx, f, v).with_context(|| format!("campo «{k}»"))?,
                    None => lost.push(k.clone()),
                }
            }
            Ok(lost)
        })
    }
}

/// Campo nuovo da mettere su una pagina.
#[derive(Clone, Debug)]
pub struct NewField {
    pub name: String,
    pub kind: Kind,
    pub page: usize,
    /// Uno per i campi semplici, più d'uno per i pallini.
    pub rects: Vec<Rect>,
    pub required: bool,
}

pub fn create(tx: &mut Tx, f: &NewField) -> Result<ObjectId> {
    ensure!(!f.name.trim().is_empty() && !f.name.contains('.'), "il nome del campo non può essere vuoto né contenere punti");
    ensure!(!list(tx.doc()).iter().any(|x| x.name == f.name), "esiste già un campo «{}»", f.name);
    let page = *tx.pages().get(f.page).context("pagina inesistente")?;
    let root = tx.root()?;
    let helv = tx.add(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    {
        let af = tx.sub_dict(root, "AcroForm")?;
        if !af.has(b"DA") {
            af.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
        }
        if !af.has(b"DR") {
            af.set("DR", dictionary! { "Font" => dictionary! { "Helv" => helv } });
        }
    }
    let mut ff = if f.required { 2i64 } else { 0 };
    let mut d = dictionary! { "T" => text(&f.name), "TU" => text(&f.name), "DA" => Object::string_literal("/Helv 0 Tf 0 g") };
    match &f.kind {
        Kind::Text { multiline, password, comb, max } => {
            d.set("FT", "Tx");
            ff |= (*multiline as i64) << 12 | (*password as i64) << 13 | (comb.is_some() as i64) << 24;
            if let Some(m) = comb.or(*max) {
                d.set("MaxLen", m as i64);
            }
        }
        Kind::Check => d.set("FT", "Btn"),
        Kind::Radio => {
            d.set("FT", "Btn");
            ff |= 1 << 15 | 1 << 14;
        }
        Kind::Choice { options, combo, multi } => {
            d.set("FT", "Ch");
            ff |= (*combo as i64) << 17 | (*multi as i64) << 21;
            d.set("Opt", options.iter().map(|o| if o.0 == o.1 { text(&o.0) } else { vec![text(&o.0), text(&o.1)].into() }).collect::<Vec<_>>());
        }
        Kind::Signature => d.set("FT", "Sig"),
        Kind::Button => bail!("i pulsanti con azioni non si creano"),
    }
    d.set("Ff", ff);
    let look = dictionary! { "BC" => vec![0.45.into(), 0.5.into(), 0.6.into()], "BG" => vec![0.95.into(), 0.97.into(), 1.0.into()] };
    let base = |r: &Rect| dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Rect" => rect_obj(r), "F" => 4, "P" => page, "MK" => look.clone() };
    let id = if f.kind == Kind::Radio {
        ensure!(f.rects.len() > 1, "una scelta esclusiva vuole almeno due pallini");
        let id = tx.add(d);
        let mut kids = Vec::new();
        for (i, r) in f.rects.iter().enumerate() {
            let mut w = base(r);
            w.set("Parent", id);
            w.set("AS", "Off");
            let k = tx.add(w);
            mark_look(tx, page, &Widget { id: k, page: f.page, rect: *r, on: format!("Scelta{}", i + 1) }, true)?;
            annot::attach(tx, page, k)?;
            kids.push(k.into());
        }
        tx.dict_mut(id)?.set("Kids", kids);
        id
    } else {
        let r = f.rects.first().context("manca il riquadro del campo")?;
        d.extend(&base(r));
        if f.kind == Kind::Check {
            d.set("AS", "Off");
        }
        let id = tx.add(d);
        let w = Widget { id, page: f.page, rect: *r, on: "Yes".into() };
        match f.kind {
            Kind::Check => mark_look(tx, page, &w, false)?,
            Kind::Signature => {}
            _ => text_look(tx, page, &w, "", &f.kind)?,
        }
        annot::attach(tx, page, id)?;
        id
    };
    let af = tx.sub_dict(root, "AcroForm")?;
    let mut list = af.get(b"Fields").and_then(Object::as_array).cloned().unwrap_or_default();
    list.push(id.into());
    af.set("Fields", list);
    tx.touch(page);
    Ok(id)
}
