//! Riduzione della dimensione del file.
use std::collections::HashMap;

use anyhow::Result;
use lopdf::{Object, ObjectId, Stream};
use turbopdf_core::Job;

use crate::content::Matrix;
use crate::editor::Tx;
use crate::scan::{resources, scan};
use crate::util::{self, get};
use crate::{picture, redact};

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Risoluzione massima delle immagini alla dimensione in cui sono mostrate.
    pub dpi: f32,
    pub quality: u8,
    pub drop_metadata: bool,
}

impl Options {
    pub const LIGHT: Self = Self { dpi: 220.0, quality: 85, drop_metadata: false };
    pub const MEDIUM: Self = Self { dpi: 150.0, quality: 75, drop_metadata: false };
    pub const STRONG: Self = Self { dpi: 96.0, quality: 55, drop_metadata: true };
}

/// Quante immagini sono state ridotte.
pub fn run(tx: &mut Tx, o: &Options, job: &Job) -> Result<usize> {
    let pages = tx.pages();
    job.set_total(pages.len());
    // risoluzione effettiva: la più bassa fra gli usi della stessa immagine
    let mut dpi: HashMap<ObjectId, f32> = HashMap::new();
    for p in &pages {
        let res = resources(tx.doc(), *p)?;
        measure(tx, &tx.page_content(*p)?, &res, Matrix::ID, &mut dpi, 0);
        job.step()?;
    }
    let mut n = 0;
    job.set_total(dpi.len());
    for (id, at) in dpi {
        job.step()?;
        let s = tx.doc().get_object(id)?.as_stream()?.clone();
        if s.content.len() < 4096 {
            continue;
        }
        let Some(im) = picture::decode(tx.doc(), &s) else { continue };
        let bits = get(tx.doc(), &s.dict, b"BitsPerComponent").as_i64().unwrap_or(8);
        let k = (o.dpi / at).min(1.0);
        // scritte e disegni a pochi colori peggiorano in JPEG: restano senza perdita
        if bits < 8 && k > 0.9 {
            continue;
        }
        let im = if k < 0.9 { im.resize_exact(((im.width() as f32 * k) as u32).max(1), ((im.height() as f32 * k) as u32).max(1), image::imageops::FilterType::Lanczos3) } else { im };
        let mut new = s.clone();
        picture::replace(&mut new, &im, Some(o.quality))?;
        if new.content.len() * 10 < s.content.len() * 9 {
            tx.set(id, new);
            n += 1;
        }
    }
    // flussi mai compressi
    let raw: Vec<ObjectId> = tx.doc().objects.iter().filter(|(_, o)| o.as_stream().is_ok_and(|s| !s.dict.has(b"Filter") && s.content.len() > 128)).map(|o| *o.0).collect();
    for id in raw {
        if let Object::Stream(s) = tx.obj_mut(id)? {
            s.compress()?;
        }
    }
    unify(tx)?;
    if o.drop_metadata {
        redact::metadata(tx)?;
    } else {
        redact::private_data(tx)?;
    }
    for p in pages {
        tx.touch(p);
    }
    tx.require_rewrite();
    Ok(n)
}

fn measure(tx: &Tx, content: &[u8], res: &lopdf::Dictionary, ctm: Matrix, dpi: &mut HashMap<ObjectId, f32>, depth: usize) {
    let doc = tx.doc();
    let Ok(xo) = get(doc, res, b"XObject").as_dict() else { return };
    for d in scan(content, &Default::default(), ctm).draws {
        let Some(id) = xo.get(&d.name).ok().and_then(|o| o.as_reference().ok()) else { continue };
        let Ok(s) = doc.get_object(id).and_then(Object::as_stream) else { continue };
        match get(doc, &s.dict, b"Subtype").as_name().unwrap_or(b"") {
            b"Image" => {
                let [a, b, c, e, ..] = d.matrix.0;
                let (w, h) = (a.hypot(b).max(0.1), c.hypot(e).max(0.1));
                let (iw, ih) = (get(doc, &s.dict, b"Width").as_float().unwrap_or(1.0), get(doc, &s.dict, b"Height").as_float().unwrap_or(1.0));
                let v = (iw / w).min(ih / h) * 72.0;
                dpi.entry(id).and_modify(|x| *x = x.min(v)).or_insert(v);
            }
            b"Form" if depth < 8 => {
                let m = Matrix::from(&util::floats(doc, get(doc, &s.dict, b"Matrix"))).then(&d.matrix);
                let inner = get(doc, &s.dict, b"Resources").as_dict().unwrap_or(res);
                measure(tx, &s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_default(), inner, m, dpi, depth + 1);
            }
            _ => {}
        }
    }
}

/// Flussi identici (font e immagini ripetuti dopo un'unione) diventano uno solo.
fn unify(tx: &mut Tx) -> Result<usize> {
    use std::hash::{Hash, Hasher};
    let mut seen: HashMap<u64, Vec<ObjectId>> = HashMap::new();
    let mut same: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (id, o) in &tx.doc().objects {
        let Object::Stream(s) = o else { continue };
        if s.content.len() < 256 || s.dict.get(b"Type").and_then(Object::as_name).is_ok_and(|t| t == b"XRef" || t == b"ObjStm") {
            continue;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.content.hash(&mut h);
        let list = seen.entry(h.finish()).or_default();
        let eq = |a: &Stream| a.content == s.content && a.dict == s.dict;
        match list.iter().find(|i| tx.doc().objects[i].as_stream().is_ok_and(eq)) {
            Some(first) => drop(same.insert(*id, *first)),
            None => list.push(*id),
        }
    }
    if same.is_empty() {
        return Ok(0);
    }
    fn fix(o: &mut Object, m: &HashMap<ObjectId, ObjectId>) -> bool {
        match o {
            Object::Reference(r) => m.get(r).map(|n| *r = *n).is_some(),
            Object::Array(a) => a.iter_mut().fold(false, |c, o| fix(o, m) | c),
            Object::Dictionary(d) => d.iter_mut().fold(false, |c, (_, o)| fix(o, m) | c),
            Object::Stream(s) => s.dict.iter_mut().fold(false, |c, (_, o)| fix(o, m) | c),
            _ => false,
        }
    }
    for id in tx.doc().objects.keys().copied().collect::<Vec<_>>() {
        let mut o = tx.doc().objects[&id].clone();
        if !same.contains_key(&id) && fix(&mut o, &same) {
            tx.set(id, o);
        }
    }
    for id in same.keys() {
        tx.remove(*id);
    }
    Ok(same.len())
}
