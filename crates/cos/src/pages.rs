//! Operazioni sulle pagine e unione di documenti.
use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use turbopdf_core::Rect;

use crate::editor::{Editor, Tx, refs};
use crate::util::{self, get, inherited, n, page_geom, read_text, rect_obj, text};

const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

fn tree(tx: &Tx) -> Result<ObjectId> {
    Ok(tx.dict(tx.root()?)?.get(b"Pages")?.as_reference()?)
}

/// Rende le pagine figlie dirette della radice, nell'ordine dato.
pub fn set_order(tx: &mut Tx, order: &[ObjectId]) -> Result<()> {
    ensure!(!order.is_empty(), "un PDF deve avere almeno una pagina");
    let root = tree(tx)?;
    let old: BTreeSet<ObjectId> = tx.pages().into_iter().collect();
    for p in order {
        let d = tx.dict(*p)?.clone();
        if d.get(b"Parent").and_then(Object::as_reference).is_ok_and(|x| x == root) && INHERITED.iter().all(|k| d.has(k) || !tx.dict(root).is_ok_and(|r| r.has(k))) {
            continue;
        }
        let vals: Vec<_> = INHERITED.iter().filter(|k| !d.has(k)).map(|k| (*k, inherited(tx.doc(), &d, k).clone())).filter(|v| !matches!(v.1, Object::Null)).collect();
        let d = tx.dict_mut(*p)?;
        for (k, v) in vals {
            d.set(k, v);
        }
        d.set("Parent", root);
    }
    let d = tx.dict_mut(root)?;
    for k in INHERITED {
        d.remove(k);
    }
    d.set("Kids", order.iter().map(|p| Object::Reference(*p)).collect::<Vec<_>>());
    d.set("Count", order.len() as i64);
    let gone: BTreeSet<ObjectId> = old.into_iter().filter(|p| !order.contains(p)).collect();
    if !gone.is_empty() {
        forget(tx, &gone)?;
    }
    Ok(())
}

/// Toglie ogni riferimento alle pagine eliminate: altrimenti il loro contenuto resterebbe nel file.
fn forget(tx: &mut Tx, gone: &BTreeSet<ObjectId>) -> Result<()> {
    fn clean(o: &mut Object, gone: &BTreeSet<ObjectId>) {
        match o {
            Object::Reference(r) if gone.contains(r) => *o = Object::Null,
            Object::Array(a) => a.iter_mut().for_each(|o| clean(o, gone)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| clean(o, gone)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| clean(o, gone)),
            _ => {}
        }
    }
    // i campi modulo che stavano solo su quelle pagine spariscono con loro
    let widgets: BTreeSet<ObjectId> = gone.iter().flat_map(|p| crate::annot::ids(tx.doc(), *p)).collect();
    let all: BTreeSet<ObjectId> = gone.iter().chain(&widgets).copied().collect();
    let hit: Vec<ObjectId> = tx.doc().objects.iter().filter(|(id, o)| { let mut f = false; refs(o, &mut |r| f |= all.contains(&r)); f && !all.contains(id) }).map(|(id, _)| *id).collect();
    for id in hit {
        let o = tx.obj_mut(id)?;
        clean(o, &all);
        if let Object::Dictionary(d) = o {
            for k in ["Fields", "Kids"] {
                if let Ok(a) = d.get_mut(k.as_bytes()).and_then(Object::as_array_mut) {
                    a.retain(|o| !matches!(o, Object::Null));
                }
            }
        }
    }
    for id in all {
        tx.remove(id);
    }
    tx.require_rewrite();
    Ok(())
}

pub fn delete(tx: &mut Tx, pages: &[usize]) -> Result<()> {
    let keep: Vec<ObjectId> = tx.pages().into_iter().enumerate().filter(|(i, _)| !pages.contains(i)).map(|p| p.1).collect();
    set_order(tx, &keep)
}

/// Sposta le pagine date davanti alla posizione `to` (contata prima dello spostamento).
pub fn relocate(tx: &mut Tx, pages: &[usize], to: usize) -> Result<()> {
    let all = tx.pages();
    let moved: Vec<ObjectId> = pages.iter().filter_map(|i| all.get(*i).copied()).collect();
    let mut out: Vec<ObjectId> = Vec::new();
    for (i, p) in all.iter().enumerate() {
        if i == to {
            out.extend(&moved);
        }
        if !pages.contains(&i) {
            out.push(*p);
        }
    }
    if to >= all.len() {
        out.extend(&moved);
    }
    set_order(tx, &out)
}

pub fn rotate(tx: &mut Tx, pages: &[usize], quarters: i64) -> Result<()> {
    let all = tx.pages();
    for i in pages {
        let p = *all.get(*i).context("pagina inesistente")?;
        let r = page_geom(tx.doc(), p).rot as i64;
        tx.dict_mut(p)?.set("Rotate", (r + quarters).rem_euclid(4) * 90);
        tx.touch(p);
    }
    Ok(())
}

pub fn duplicate(tx: &mut Tx, pages: &[usize]) -> Result<()> {
    let mut order = Vec::new();
    for (i, p) in tx.pages().into_iter().enumerate() {
        order.push(p);
        if pages.contains(&i) {
            let mut d = tx.dict(p)?.clone();
            // le annotazioni appartengono a una pagina sola
            let list = get(tx.doc(), &d, b"Annots").as_array().cloned().unwrap_or_default();
            let mine: Vec<Dictionary> = list.iter().filter_map(|o| util::deref(tx.doc(), o).as_dict().ok().cloned()).filter(|a| get(tx.doc(), a, b"Subtype").as_name().is_ok_and(|s| s != b"Widget" && s != b"Popup")).collect();
            let mut copy: Vec<Object> = Vec::new();
            for mut a in mine {
                a.remove(b"P");
                a.remove(b"Popup");
                copy.push(tx.add(a).into());
            }
            if copy.is_empty() { d.remove(b"Annots"); } else { d.set("Annots", copy) }
            let id = tx.add(d);
            tx.touch(id);
            order.push(id);
        }
    }
    set_order(tx, &order)
}

pub fn insert_blank(tx: &mut Tx, at: usize, size: (f32, f32)) -> Result<ObjectId> {
    let root = tree(tx)?;
    let id = tx.add(dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => rect_obj(&Rect::new(0.0, 0.0, size.0, size.1)), "Resources" => Dictionary::new() });
    let mut order = tx.pages();
    order.insert(at.min(order.len()), id);
    tx.touch(id);
    set_order(tx, &order)?;
    Ok(id)
}

/// Ritaglia: nasconde i bordi senza cancellarli, come fa ogni programma PDF.
pub fn crop(tx: &mut Tx, pages: &[usize], f: impl Fn(Rect) -> Rect) -> Result<()> {
    let all = tx.pages();
    for i in pages {
        let p = *all.get(*i).context("pagina inesistente")?;
        let c = f(page_geom(tx.doc(), p).crop);
        ensure!(c.w() > 10.0 && c.h() > 10.0, "il ritaglio non lascia nulla della pagina {}", i + 1);
        tx.dict_mut(p)?.set("CropBox", rect_obj(&c));
        tx.touch(p);
    }
    Ok(())
}

/// Porta le pagine a una misura, centrando e scalando il contenuto (annotazioni comprese).
pub fn resize(tx: &mut Tx, pages: &[usize], size: (f32, f32)) -> Result<()> {
    let all = tx.pages();
    for i in pages {
        let p = *all.get(*i).context("pagina inesistente")?;
        let g = page_geom(tx.doc(), p);
        let (vw, vh) = g.size();
        // un foglio orizzontale resta orizzontale
        let (w, h) = if (vw > vh) == (size.0 > size.1) { size } else { (size.1, size.0) };
        let (w, h) = if g.rot % 2 == 0 { (w, h) } else { (h, w) };
        let k = (w / g.crop.w()).min(h / g.crop.h());
        let (dx, dy) = ((w - g.crop.w() * k) / 2.0 - g.crop.l * k, (h - g.crop.h() * k) / 2.0 - g.crop.b * k);
        for a in crate::annot::ids(tx.doc(), p) {
            if let Some(r) = util::rect(tx.doc(), get(tx.doc(), tx.dict(a)?, b"Rect")) {
                crate::annot::set_rect(tx, p, a, Rect::new(r.l * k + dx, r.b * k + dy, r.r * k + dx, r.t * k + dy))?;
            }
        }
        let mut s = format!("q {} 0 0 {} {} {} cm\n", n(k), n(k), n(dx), n(dy)).into_bytes();
        s.extend(tx.page_content(p)?);
        s.extend(b"\nQ");
        tx.set_page_content(p, s)?;
        let d = tx.dict_mut(p)?;
        d.set("MediaBox", rect_obj(&Rect::new(0.0, 0.0, w, h)));
        for k in [b"CropBox".as_slice(), b"TrimBox", b"BleedBox", b"ArtBox"] {
            d.remove(k);
        }
    }
    Ok(())
}

/// Pagina trasformata in un disegno riusabile, con la sua matrice verso lo spazio di chi legge.
pub fn as_form(tx: &mut Tx, page: ObjectId) -> Result<(ObjectId, (f32, f32))> {
    let g = page_geom(tx.doc(), page);
    let c = g.crop;
    let m = match g.rot % 4 {
        0 => [1.0, 0.0, 0.0, 1.0, -c.l, -c.b],
        1 => [0.0, -1.0, 1.0, 0.0, -c.b, c.r],
        2 => [-1.0, 0.0, 0.0, -1.0, c.r, c.t],
        _ => [0.0, 1.0, -1.0, 0.0, c.t, -c.l],
    };
    let res = inherited(tx.doc(), tx.dict(page)?, b"Resources").clone();
    let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect_obj(&c), "Matrix" => m.iter().map(|v| util::real(*v)).collect::<Vec<_>>(), "Resources" => res }, tx.page_content(page)?);
    s.compress()?;
    Ok((tx.add(s), g.size()))
}

/// Più pagine per foglio.
pub fn n_up(tx: &mut Tx, cols: usize, rows: usize, sheet: (f32, f32)) -> Result<()> {
    ensure!(cols * rows > 1, "servono almeno due pagine per foglio");
    let pages = tx.pages();
    for p in &pages {
        crate::annot::flatten(tx, *p, true)?;
    }
    let (cw, ch) = (sheet.0 / cols as f32, sheet.1 / rows as f32);
    let root = tree(tx)?;
    let mut order = Vec::new();
    for group in pages.chunks(cols * rows) {
        let (mut xo, mut s) = (Dictionary::new(), String::new());
        for (i, p) in group.iter().enumerate() {
            let (f, (w, h)) = as_form(tx, *p)?;
            let k = ((cw - 12.0) / w).min((ch - 12.0) / h);
            let (x, y) = ((i % cols) as f32 * cw + (cw - w * k) / 2.0, sheet.1 - (i / cols + 1) as f32 * ch + (ch - h * k) / 2.0);
            s += &format!("q {} 0 0 {} {} {} cm /P{i} Do Q\n", n(k), n(k), n(x), n(y));
            xo.set(format!("P{i}"), f);
        }
        let c = tx.add(Stream::new(Dictionary::new(), s.into_bytes()));
        let id = tx.add(dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => rect_obj(&Rect::new(0.0, 0.0, sheet.0, sheet.1)), "Contents" => c, "Resources" => dictionary! { "XObject" => xo } });
        tx.touch(id);
        order.push(id);
    }
    set_order(tx, &order)
}

/// Copia pagine da un altro documento con ciò che serve: risorse, commenti, campi, indice.
pub fn import(tx: &mut Tx, src: &Document, pages: &[ObjectId], at: usize, title: Option<&str>) -> Result<Vec<ObjectId>> {
    let root = tree(tx)?;
    let chosen: BTreeSet<ObjectId> = pages.iter().copied().collect();
    let every: BTreeSet<ObjectId> = src.page_iter().collect();
    // una pagina ripetuta va copiata una volta sola: le altre volte si duplica
    let mut map: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut todo: Vec<ObjectId> = Vec::new();
    for p in pages {
        if !map.contains_key(p) {
            map.insert(*p, tx.add(Object::Null));
            todo.push(*p);
        }
    }
    let is_tree = |id: &ObjectId| src.get_dictionary(*id).is_ok_and(|d| get(src, d, b"Type").as_name().is_ok_and(|t| t == b"Pages" || t == b"Catalog"));
    while let Some(id) = todo.pop() {
        let mut o = src.objects.get(&id).cloned().unwrap_or(Object::Null);
        if chosen.contains(&id) && let Object::Dictionary(d) = &mut o {
            for k in INHERITED {
                let v = inherited(src, src.get_dictionary(id)?, k);
                if !matches!(v, Object::Null) && !d.has(k) {
                    d.set(k, v.clone());
                }
            }
            for k in [b"Parent".as_slice(), b"StructParents", b"B"] {
                d.remove(k);
            }
        }
        let mut found = Vec::new();
        refs(&o, &mut |r| found.push(r));
        for r in found {
            if !map.contains_key(&r) && (chosen.contains(&r) || !every.contains(&r)) && !is_tree(&r) {
                map.insert(r, tx.add(Object::Null));
                todo.push(r);
            }
        }
        remap(&mut o, &map);
        if chosen.contains(&id) && let Object::Dictionary(d) = &mut o {
            d.set("Parent", root);
        }
        tx.set(map[&id], o);
    }
    let mut new = Vec::new();
    for p in pages {
        let id = map[p];
        if new.contains(&id) {
            let d = tx.dict(id)?.clone();
            new.push(tx.add(d));
        } else {
            new.push(id);
        }
    }
    let mut order = tx.pages();
    let at = at.min(order.len());
    order.splice(at..at, new.iter().copied());
    for p in &new {
        tx.touch(*p);
    }
    set_order(tx, &order)?;
    import_fields(tx, src, &map)?;
    import_outline(tx, src, &map, title, new.first().copied())?;
    Ok(new)
}

fn remap(o: &mut Object, map: &HashMap<ObjectId, ObjectId>) {
    match o {
        Object::Reference(r) => match map.get(r) {
            Some(n) => *r = *n,
            None => *o = Object::Null,
        },
        Object::Array(a) => a.iter_mut().for_each(|o| remap(o, map)),
        Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| remap(o, map)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| remap(o, map)),
        _ => {}
    }
}

/// I campi importati entrano nel modulo; un nome già usato cambia, o i due campi diventerebbero uno solo.
fn import_fields(tx: &mut Tx, src: &Document, map: &HashMap<ObjectId, ObjectId>) -> Result<()> {
    let Ok(form) = src.catalog().and_then(|c| get(src, c, b"AcroForm").as_dict()) else { return Ok(()) };
    let fields: Vec<ObjectId> = get(src, form, b"Fields").as_array().map(|a| a.iter().filter_map(|o| o.as_reference().ok()).filter_map(|r| map.get(&r).copied()).collect()).unwrap_or_default();
    if fields.is_empty() {
        return Ok(());
    }
    let root = tx.root()?;
    let mut dr = get(src, form, b"DR").clone();
    let mut inner = Vec::new();
    refs(&dr, &mut |r| inner.push(r));
    // le risorse comuni dei campi seguono la stessa copia
    if inner.iter().any(|r| !map.contains_key(r)) {
        let mut m = map.clone();
        let mut todo = inner;
        while let Some(id) = todo.pop() {
            if m.contains_key(&id) {
                continue;
            }
            m.insert(id, tx.add(Object::Null));
            if let Some(o) = src.objects.get(&id) {
                refs(o, &mut |r| todo.push(r));
            }
        }
        for (old, new) in m.iter().filter(|(k, _)| !map.contains_key(k)) {
            let mut o = src.objects.get(old).cloned().unwrap_or(Object::Null);
            remap(&mut o, &m);
            tx.set(*new, o);
        }
        remap(&mut dr, &m);
    } else {
        remap(&mut dr, map);
    }
    let have: BTreeSet<String> = {
        let d = tx.doc();
        tx.dict(root)?.get(b"AcroForm").ok().map(|o| util::deref(d, o)).and_then(|o| o.as_dict().ok()).and_then(|f| get(d, f, b"Fields").as_array().ok()).map(|a| a.iter().filter_map(|o| util::deref(d, o).as_dict().ok()).map(|f| read_text(get(d, f, b"T"))).collect()).unwrap_or_default()
    };
    for f in &fields {
        let name = read_text(get(tx.doc(), tx.dict(*f)?, b"T"));
        if have.contains(&name) {
            let new = (2..).map(|i| format!("{name}_{i}")).find(|n| !have.contains(n)).unwrap();
            tx.dict_mut(*f)?.set("T", text(&new));
        }
    }
    let af = tx.sub_dict(root, "AcroForm")?;
    let mut list = af.get(b"Fields").and_then(Object::as_array).cloned().unwrap_or_default();
    list.extend(fields.into_iter().map(Object::Reference));
    af.set("Fields", list);
    if !af.has(b"DR") && !matches!(dr, Object::Null) {
        af.set("DR", dr);
    }
    if !af.has(b"DA") {
        af.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
    }
    Ok(())
}

/// Aggiunge all'indice una voce per il documento importato, con le sue sotto-voci.
fn import_outline(tx: &mut Tx, src: &Document, map: &HashMap<ObjectId, ObjectId>, title: Option<&str>, first: Option<ObjectId>) -> Result<()> {
    let Some(first) = first else { return Ok(()) };
    let mut items: Vec<(String, u16, ObjectId, Option<Object>)> = Vec::new();
    if let Some(t) = title {
        items.push((t.into(), 0, first, None));
    }
    let base = title.is_some() as u16;
    if let Ok(o) = src.catalog().and_then(|c| get(src, c, b"Outlines").as_dict()) {
        let mut stack = vec![(o.get(b"First").and_then(Object::as_reference).ok(), 0u16)];
        let mut seen = BTreeSet::new();
        while let Some((id, level)) = stack.pop() {
            let Some(id) = id.filter(|i| seen.insert(*i)) else { continue };
            let Ok(d) = src.get_dictionary(id) else { continue };
            let mut dest = get(src, d, b"Dest");
            if matches!(dest, Object::Null) && let Ok(a) = get(src, d, b"A").as_dict() {
                dest = get(src, a, b"D");
            }
            let dest = resolve_dest(src, dest);
            if let Some((page, rest)) = dest && let Some(new) = map.get(&page) {
                items.push((read_text(get(src, d, b"Title")), level + base, *new, Some(rest)));
            }
            stack.push((d.get(b"Next").and_then(Object::as_reference).ok(), level));
            stack.push((d.get(b"First").and_then(Object::as_reference).ok(), level + 1));
        }
    }
    if items.is_empty() { Ok(()) } else { append_outline(tx, &items) }
}

/// Destinazione, anche con nome, come pagina e resto dell'array.
pub fn resolve_dest(doc: &Document, o: &Object) -> Option<(ObjectId, Object)> {
    let named = |name: &[u8]| -> Option<Object> {
        let cat = doc.catalog().ok()?;
        if let Ok(d) = get(doc, cat, b"Dests").as_dict() && let Ok(v) = d.get(name) {
            return Some(util::deref(doc, v).clone());
        }
        let mut todo = vec![get(doc, get(doc, cat, b"Names").as_dict().ok()?, b"Dests").as_dict().ok()?];
        let mut steps = 0;
        while let Some(d) = todo.pop() {
            steps += 1;
            if steps > 10_000 {
                break;
            }
            if let Ok(a) = get(doc, d, b"Names").as_array() {
                for p in a.chunks_exact(2) {
                    if util::deref(doc, &p[0]).as_str().is_ok_and(|s| s == name) {
                        return Some(util::deref(doc, &p[1]).clone());
                    }
                }
            }
            if let Ok(k) = get(doc, d, b"Kids").as_array() {
                todo.extend(k.iter().filter_map(|o| util::deref(doc, o).as_dict().ok()));
            }
        }
        None
    };
    let v = match o {
        Object::Name(n) => named(n)?,
        Object::String(s, _) => named(s)?,
        o => o.clone(),
    };
    let v = if let Object::Dictionary(d) = &v { get(doc, d, b"D").clone() } else { v };
    let a = v.as_array().ok()?;
    Some((a.first()?.as_reference().ok()?, a[1..].to_vec().into()))
}

/// Voci con livello in coda all'indice esistente.
pub fn append_outline(tx: &mut Tx, items: &[(String, u16, ObjectId, Option<Object>)]) -> Result<()> {
    let root = tx.root()?;
    let top = match tx.dict(root)?.get(b"Outlines").and_then(Object::as_reference) {
        Ok(r) if tx.dict(r).is_ok() => r,
        _ => {
            let r = tx.add(dictionary! { "Type" => "Outlines" });
            tx.dict_mut(root)?.set("Outlines", r);
            r
        }
    };
    let mut parents: Vec<ObjectId> = vec![top];
    for (title, level, page, rest) in items {
        let level = (*level as usize).min(parents.len() - 1);
        parents.truncate(level + 1);
        let parent = parents[level];
        let mut dest = vec![Object::Reference(*page)];
        match rest {
            Some(Object::Array(a)) if !a.is_empty() => dest.extend(a.clone()),
            _ => dest.push("Fit".into()),
        }
        let id = tx.add(dictionary! { "Title" => text(title), "Parent" => parent, "Dest" => dest });
        let last = tx.dict(parent)?.get(b"Last").and_then(Object::as_reference).ok();
        if let Some(l) = last {
            tx.dict_mut(l)?.set("Next", id);
            tx.dict_mut(id)?.set("Prev", l);
        } else {
            tx.dict_mut(parent)?.set("First", id);
        }
        let p = tx.dict_mut(parent)?;
        p.set("Last", id);
        // aperto solo il primo livello
        let c = p.get(b"Count").and_then(Object::as_i64).unwrap_or(0);
        p.set("Count", if parent == top { c.max(0) + 1 } else { c.min(0) - 1 });
        parents.push(id);
    }
    Ok(())
}

/// Nuovo documento con le pagine scelte, completo di campi e indice.
pub fn extract(src: &Document, pages: &[ObjectId]) -> Result<Editor> {
    let mut e = Editor::blank();
    e.run("Estrai", |tx| import(tx, src, pages, 0, None))?;
    Ok(e)
}

/// Divide in gruppi: ogni `n` pagine.
pub fn every(count: usize, n: usize) -> Vec<Vec<usize>> {
    (0..count).collect::<Vec<_>>().chunks(n.max(1)).map(<[usize]>::to_vec).collect()
}

/// Divide ai segnalibri di primo livello; ogni gruppo ha il titolo del suo.
pub fn by_outline(doc: &Document) -> Vec<(String, Vec<usize>)> {
    let index: HashMap<ObjectId, usize> = doc.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
    let mut cuts: Vec<(usize, String)> = Vec::new();
    if let Ok(o) = doc.catalog().and_then(|c| get(doc, c, b"Outlines").as_dict()) {
        let mut next = o.get(b"First").and_then(Object::as_reference).ok();
        let mut seen = BTreeSet::new();
        while let Some(id) = next.filter(|i| seen.insert(*i)) {
            let Ok(d) = doc.get_dictionary(id) else { break };
            let mut dest = get(doc, d, b"Dest");
            if matches!(dest, Object::Null) && let Ok(a) = get(doc, d, b"A").as_dict() {
                dest = get(doc, a, b"D");
            }
            if let Some(i) = resolve_dest(doc, dest).and_then(|d| index.get(&d.0).copied()) {
                cuts.push((i, read_text(get(doc, d, b"Title"))));
            }
            next = d.get(b"Next").and_then(Object::as_reference).ok();
        }
    }
    cuts.sort_by_key(|c| c.0);
    cuts.dedup_by_key(|c| c.0);
    if cuts.first().is_some_and(|c| c.0 > 0) {
        cuts.insert(0, (0, "Inizio".into()));
    }
    let n = index.len();
    (0..cuts.len()).map(|i| (cuts[i].1.clone(), (cuts[i].0..cuts.get(i + 1).map_or(n, |c| c.0)).collect())).collect()
}
