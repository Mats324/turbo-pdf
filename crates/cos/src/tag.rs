//! Struttura del documento (PDF/UA): dice ai lettori di schermo cosa è titolo, paragrafo, elenco, tabella, figura, e in che ordine si legge.
//! Il disegno della pagina non cambia: si aggiungono solo i segni attorno agli operatori che già ci sono.
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use anyhow::{Result, bail, ensure};
use lopdf::{Document, Object, ObjectId, dictionary};
use turbopdf_core::{PageGeom, Rect};

use crate::content::{Matrix, operators};
use crate::scan::{self, FontCache};
use crate::util::{self, get, read_text, text};
use crate::{Tx, extras};

#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    Heading(u8),
    Paragraph,
    /// Alto e basso di ogni voce.
    List { ordered: bool, rows: Vec<(f32, f32)> },
    /// Linee fra colonne e fra righe. `head`: la prima riga dà il nome alle colonne.
    Table { xs: Vec<f32>, ys: Vec<f32>, head: bool },
    /// Descrizione, se la si conosce: una inventata è peggio di nessuna.
    Figure { alt: String },
    Code,
}

/// Un blocco, nello spazio di chi legge (y verso il basso). L'ordine del vettore è l'ordine di lettura.
#[derive(Clone, Debug)]
pub struct Part {
    pub at: Rect,
    pub role: Role,
}

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Outcome {
    pub elements: usize,
    pub figures: usize,
    pub undescribed: usize,
    pub nameless_fields: usize,
    /// Cosa è cambiato o non si è potuto correggere nei caratteri.
    pub notes: Vec<String>,
}

pub fn is_tagged(doc: &Document) -> bool {
    doc.catalog().is_ok_and(|c| !matches!(get(doc, c, b"StructTreeRoot"), Object::Null) && get(doc, c, b"MarkInfo").as_dict().is_ok_and(|m| get(doc, m, b"Marked").as_bool().unwrap_or(false)))
}

/// Dove va un pezzo di pagina: blocco, posto dentro il blocco (voce o cella), collegamento.
type Slot = (usize, usize, Option<usize>);

#[derive(Clone, PartialEq, Debug)]
enum Mark {
    Decor,
    In(Slot),
}

struct Segment {
    span: Range<usize>,
    mark: Mark,
    /// Punto da cui si comincia a leggere: decide l'ordine dentro il blocco.
    from: (f32, f32),
}

/// Toglie i segni di struttura rimasti da altri programmi; quelli dei livelli (`/OC`) restano.
fn strip(s: &[u8]) -> Vec<u8> {
    let (mut cuts, mut stack): (Vec<Range<usize>>, Vec<bool>) = (Vec::new(), Vec::new());
    for op in operators(s) {
        match op.name {
            b"BMC" | b"BDC" => {
                let drop = op.name_arg(s, 0) != b"OC";
                stack.push(drop);
                if drop { cuts.push(op.span.clone()) }
            }
            b"EMC" => if stack.pop().unwrap_or(true) { cuts.push(op.span.clone()) },
            b"MP" | b"DP" => cuts.push(op.span.clone()),
            _ => {}
        }
    }
    let (mut out, mut at) = (Vec::with_capacity(s.len()), 0);
    for c in cuts {
        out.extend_from_slice(&s[at..c.start]);
        out.push(b' ');
        at = c.end;
    }
    out.extend_from_slice(&s[at..]);
    out
}

fn inside(r: &Rect, p: (f32, f32), slack: f32) -> bool {
    p.0 >= r.l - slack && p.0 <= r.r + slack && p.1 >= r.b - slack && p.1 <= r.t + slack
}

/// Voce dell'elenco o cella della tabella in cui cade il punto.
fn place(role: &Role, p: (f32, f32)) -> usize {
    let slot = |v: &[f32], a: f32| v.windows(2).position(|w| a >= w[0] && a < w[1]).unwrap_or(if v.first().is_some_and(|f| a < *f) { 0 } else { v.len().saturating_sub(2) });
    match role {
        Role::List { rows, .. } => rows.iter().rposition(|r| p.1 >= r.0 - 1.0).unwrap_or(0),
        Role::Table { xs, ys, .. } => slot(ys, p.1) * (xs.len() - 1) + slot(xs, p.0),
        _ => 0,
    }
}

fn segments(s: &[u8], scan: &scan::Scan, geom: &PageGeom, parts: &mut Vec<Part>, links: &[Rect], forms: &dyn Fn(&[u8]) -> Option<bool>) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let height = geom.size().1;
    let given = parts.len();
    let find = |parts: &[Part], p: (f32, f32), slack: f32| parts.iter().position(|q| inside(&q.at, p, slack)).or_else(|| parts.iter().position(|q| inside(&q.at, p, slack + 3.0)));
    let mut stray: Option<(usize, f32)> = None;
    for show in &scan.shows {
        let ink: Vec<_> = show.glyphs.iter().filter(|g| !g.text.trim().is_empty()).map(|g| { let c = g.core.center(); geom.to_view(c.0, c.1) }).collect();
        // spazi soli: seguono il pezzo precedente, o sarebbero contenuto senza posto
        let Some(first) = ink.first().copied() else {
            let mark = out.last().map_or(Mark::Decor, |l| l.mark.clone());
            let from = out.last().map_or((0.0, 0.0), |l| l.from);
            out.push(Segment { span: show.span.clone(), mark, from });
            continue;
        };
        // un operatore può toccare due blocchi: vince quello con più lettere
        let mut votes: BTreeMap<Option<usize>, usize> = BTreeMap::new();
        for p in &ink { *votes.entry(find(parts, *p, 1.0)).or_default() += 1 }
        let best = votes.into_iter().max_by_key(|v| (v.1, v.0.is_some())).and_then(|v| v.0);
        let block = match best {
            Some(b) => b,
            // intestazioni e piè di pagina: ripetuti a ogni pagina, disturbano chi ascolta
            None if first.1 < 0.1 * height || first.1 > 0.9 * height => {
                out.push(Segment { span: show.span.clone(), mark: Mark::Decor, from: first });
                continue;
            }
            // testo che l'analisi non ha collocato: si legge comunque, come paragrafo, riga dopo riga
            None => match stray.filter(|x| (x.1 - first.1).abs() < 30.0) {
                Some((b, _)) => { stray = Some((b, first.1)); let r = &mut parts[b].at; for p in &ink { *r = r.union(&Rect { l: p.0, b: p.1, r: p.0, t: p.1 }) } b }
                None => {
                    let r = ink.iter().fold(Rect { l: first.0, b: first.1, r: first.0, t: first.1 }, |r, p| r.union(&Rect { l: p.0, b: p.1, r: p.0, t: p.1 }));
                    parts.push(Part { at: r, role: Role::Paragraph });
                    stray = Some((parts.len() - 1, first.1));
                    parts.len() - 1
                }
            },
        };
        let mid = show.glyphs[show.glyphs.len() / 2].core.center();
        let link = links.iter().position(|r| r.contains(mid.0, mid.1));
        out.push(Segment { span: show.span.clone(), mark: Mark::In((block, place(&parts[block].role, first), link)), from: first });
    }
    let figure = |parts: &[Part], r: &Rect| { let v = geom.rect_to_view(r); let c = (v.0 + v.2 / 2.0, v.1 + v.3 / 2.0); parts[..given].iter().position(|q| matches!(q.role, Role::Figure { .. }) && inside(&q.at, c, 1.0)).map(|i| (i, (v.0, v.1))) };
    for d in &scan.draws {
        let r = d.rect();
        let (mark, from) = match (figure(parts, &r), forms(&d.name)) {
            (Some((i, p)), _) => (Mark::In((i, 0, None)), p),
            // un modulo con del testo dentro è contenuto anche se l'analisi non lo ha visto
            (None, Some(true)) => {
                let v = geom.rect_to_view(&r);
                let p = (v.0, v.1);
                let b = find(parts, p, 1.0).unwrap_or_else(|| { parts.push(Part { at: Rect::new(p.0, p.1, p.0 + 1.0, p.1 + 1.0), role: Role::Paragraph }); parts.len() - 1 });
                (Mark::In((b, place(&parts[b].role, p), None)), p)
            }
            _ => (Mark::Decor, (0.0, 0.0)),
        };
        out.push(Segment { span: d.span.clone(), mark, from });
    }
    for d in &scan.inline {
        let (mark, from) = figure(parts, &d.rect()).map_or((Mark::Decor, (0.0, 0.0)), |(i, p)| (Mark::In((i, 0, None)), p));
        out.push(Segment { span: d.span.clone(), mark, from });
    }
    for p in &scan.paths {
        let (mark, from) = figure(parts, &p.rect).map_or((Mark::Decor, (0.0, 0.0)), |(i, p)| (Mark::In((i, 0, None)), p));
        out.push(Segment { span: p.span.clone(), mark, from });
    }
    out.extend(operators(s).into_iter().filter(|o| o.name == b"sh").map(|o| Segment { span: o.span, mark: Mark::Decor, from: (0.0, 0.0) }));
    out.sort_by_key(|s| s.span.start);
    out
}

/// Unisce i pezzi vicini dello stesso blocco quando in mezzo cambiano solo posizione e colore del testo.
fn merge(s: &[u8], list: Vec<Segment>) -> Vec<Segment> {
    const CALM: [&[u8]; 26] = [b"Tf", b"Td", b"TD", b"Tm", b"T*", b"Tc", b"Tw", b"Tz", b"TL", b"Ts", b"Tr", b"g", b"rg", b"k", b"G", b"RG", b"K", b"cs", b"CS", b"sc", b"scn", b"SC", b"SCN", b"w", b"gs", b"i"];
    let walls: Vec<usize> = operators(s).into_iter().filter(|o| !CALM.contains(&o.name)).map(|o| o.span.start).collect();
    let mut out: Vec<Segment> = Vec::new();
    for g in list {
        if let Some(l) = out.last_mut() && l.mark == g.mark && g.span.start >= l.span.end {
            let i = walls.partition_point(|w| *w < l.span.end);
            if walls.get(i).is_none_or(|w| *w >= g.span.start) { l.span.end = g.span.end; continue }
        }
        out.push(g);
    }
    out
}

/// Titolo o lingua mancanti si danno qui; `declare` scrive nel file che è conforme a PDF/UA: solo dopo averlo controllato.
pub fn apply(tx: &mut Tx, pages: &mut [Vec<Part>], title: &str, language: &str, declare: bool) -> Result<Outcome> {
    ensure!(!is_tagged(tx.doc()), "il documento ha già una struttura");
    let ids = tx.pages();
    ensure!(ids.len() == pages.len(), "pagine cambiate durante l'analisi");
    if crate::field::is_dynamic_xfa(tx.doc()) { bail!("i moduli XFA dinamici non si possono strutturare") }
    levels(pages);
    let mut out = Outcome { notes: crate::pdfa::readable_fonts(tx), ..Outcome::default() };
    let mut cache = FontCache::default();
    let (tree, root) = (tx.add(Object::Null), tx.add(Object::Null));
    let mut kids: Vec<Object> = Vec::new();
    // voci del ParentTree: da numero a elementi
    let mut parents: Vec<(i64, Object)> = Vec::new();
    let mut key = 0i64;
    let element = |tx: &mut Tx, kind: &str, parent: ObjectId, page: ObjectId| tx.add(dictionary! { "Type" => "StructElem", "S" => kind, "P" => parent, "Pg" => page });

    for (page, parts) in ids.iter().zip(pages.iter_mut()) {
        let page = *page;
        let geom = util::page_geom(tx.doc(), page);
        let content = strip(&tx.page_content(page)?);
        let res = scan::resources(tx.doc(), page)?;
        let fonts = cache.of(tx.doc(), &res);
        let sc = scan::scan(&content, &fonts, Matrix::ID);
        let annots = crate::annot::ids(tx.doc(), page);
        let kind = |tx: &Tx, id: ObjectId| tx.dict(id).ok().map(|d| String::from_utf8_lossy(get(tx.doc(), d, b"Subtype").as_name().unwrap_or_default()).into_owned()).unwrap_or_default();
        let link_ids: Vec<ObjectId> = annots.iter().copied().filter(|a| kind(tx, *a) == "Link").collect();
        let link_rects: Vec<Rect> = link_ids.iter().map(|a| util::rect(tx.doc(), get(tx.doc(), tx.dict(*a).unwrap(), b"Rect")).unwrap_or_default().inflate(1.0)).collect();
        let given = parts.len();
        let segs = {
            let doc = tx.doc();
            let xs = get(doc, &res, b"XObject").as_dict().ok();
            // Some(true): modulo con testo. Some(false): modulo di solo disegno. None: immagine
            let forms = |n: &[u8]| -> Option<bool> {
                let s = util::deref(doc, xs?.get(n).ok()?).as_stream().ok()?;
                (get(doc, &s.dict, b"Subtype").as_name().ok()? == b"Form").then(|| { let c = s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone()); operators(&c).iter().any(|o| matches!(o.name, b"Tj" | b"TJ" | b"'" | b"\"")) })
            };
            merge(&content, segments(&content, &sc, &geom, parts, &link_rects, &forms))
        };
        // scrittura dei segni
        let (mut new, mut at, mut mcid) = (Vec::with_capacity(content.len() + segs.len() * 32), 0, 0i64);
        let mut found: BTreeMap<Slot, Vec<((f32, f32), i64)>> = BTreeMap::new();
        for g in &segs {
            if g.span.start < at { continue }
            new.extend_from_slice(&content[at..g.span.start]);
            match &g.mark {
                Mark::Decor => new.extend_from_slice(b"/Artifact BMC "),
                Mark::In(slot) => {
                    new.extend_from_slice(format!("/{} <</MCID {mcid}>>BDC ", if matches!(parts[slot.0].role, Role::Figure { .. }) { "Figure" } else { "P" }).as_bytes());
                    found.entry(*slot).or_default().push((g.from, mcid));
                    mcid += 1;
                }
            }
            new.extend_from_slice(&content[g.span.clone()]);
            new.extend_from_slice(b" EMC");
            at = g.span.end;
        }
        new.extend_from_slice(&content[at..]);
        // elementi
        let mut owner: Vec<Object> = vec![Object::Null; mcid as usize];
        let mut used = vec![false; link_ids.len()];
        // ciò che l'analisi non conosceva sta in fondo al vettore: si legge alla sua altezza
        let mut order: Vec<usize> = (0..parts.len()).filter(|i| found.keys().any(|k| k.0 == *i)).collect();
        reorder(&mut order, parts, given);
        let mut placed: Vec<(Rect, ObjectId)> = Vec::new();
        for b in order {
            let part = parts[b].clone();
            // riempie un elemento con i suoi segni, in ordine di lettura, e con i collegamenti
            let mut fill = |tx: &mut Tx, el: ObjectId, place: usize| -> Vec<Object> {
                let mut list: Vec<((f32, f32), Option<usize>, Vec<((f32, f32), i64)>)> = Vec::new();
                for (slot, m) in found.range((b, place, None)..=(b, place, Some(usize::MAX))) {
                    match slot.2 {
                        None => list.extend(m.iter().map(|x| (x.0, None, vec![*x]))),
                        Some(l) => list.push((m[0].0, Some(l), m.clone())),
                    }
                }
                // prima si formano le righe, poi si va da sinistra a destra: «quasi alla stessa altezza» non è un ordine
                list.sort_by(|a, b| a.0.1.total_cmp(&b.0.1));
                let (mut line, mut top) = (0, f32::MIN);
                let rows: Vec<usize> = list.iter().map(|x| { if x.0.1 - top > 4.0 { line += 1; top = x.0.1 } line }).collect();
                let mut list: Vec<_> = rows.into_iter().zip(list).collect();
                list.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.0.0.total_cmp(&b.1.0.0)));
                let mut k: Vec<Object> = Vec::new();
                for (_, (_, link, m)) in list {
                    let Some(l) = link else { owner[m[0].1 as usize] = el.into(); k.push(m[0].1.into()); continue };
                    let e = tx.add(dictionary! { "Type" => "StructElem", "S" => "Link", "P" => el, "Pg" => page });
                    let mut inner: Vec<Object> = m.iter().map(|x| { owner[x.1 as usize] = e.into(); x.1.into() }).collect();
                    if !std::mem::replace(&mut used[l], true) {
                        inner.push(dictionary! { "Type" => "OBJR", "Obj" => link_ids[l], "Pg" => page }.into());
                        parents.push((-(link_ids[l].0 as i64), e.into()));
                    }
                    if let Ok(d) = tx.dict_mut(e) { d.set("K", inner) }
                    k.push(e.into());
                }
                k
            };
            let name = match &part.role { Role::Heading(l) => format!("H{}", (*l).clamp(1, 6)), Role::Paragraph => "P".into(), Role::List { .. } => "L".into(), Role::Table { .. } => "Table".into(), Role::Figure { .. } => "Figure".into(), Role::Code => "Code".into() };
            // Code è un elemento in linea: vuole un paragrafo attorno
            let holder = if part.role == Role::Code { let p = element(tx, "P", root, page); kids.push(p.into()); Some(p) } else { None };
            let el = element(tx, &name, holder.unwrap_or(root), page);
            match holder { Some(p) => tx.dict_mut(p)?.set("K", vec![el.into()]), None => kids.push(el.into()) }
            out.elements += 1;
            if matches!(part.role, Role::Paragraph | Role::Heading(_)) { placed.push((part.at, el)) }
            match &part.role {
                Role::List { ordered, rows } => {
                    let mut items = Vec::new();
                    for i in 0..rows.len().max(1) {
                        let (li, body) = (element(tx, "LI", el, page), element(tx, "LBody", el, page));
                        let k = fill(tx, body, i);
                        if k.is_empty() { tx.remove(li); tx.remove(body); continue }
                        tx.dict_mut(body)?.set("K", k);
                        tx.dict_mut(body)?.set("P", li);
                        tx.dict_mut(li)?.set("K", vec![body.into()]);
                        items.push(li.into());
                    }
                    let d = tx.dict_mut(el)?;
                    d.set("K", items);
                    d.set("A", dictionary! { "O" => "List", "ListNumbering" => if *ordered { "Decimal" } else { "Disc" } });
                }
                Role::Table { xs, ys, head } => {
                    let cols = xs.len() - 1;
                    // righe e colonne senza nulla dentro non sono celle: sono spazio
                    let full = |r: usize, c: usize| found.keys().any(|k| k.0 == b && k.1 == r * cols + c);
                    let live: Vec<usize> = (0..cols).filter(|c| (0..ys.len() - 1).any(|r| full(r, *c))).collect();
                    let mut rows = Vec::new();
                    for r in (0..ys.len() - 1).filter(|r| (0..cols).any(|c| full(*r, c))) {
                        let tr = element(tx, "TR", el, page);
                        let mut cells = Vec::new();
                        for c in &live {
                            let head = *head && rows.is_empty();
                            let td = element(tx, if head { "TH" } else { "TD" }, tr, page);
                            let k = fill(tx, td, r * cols + c);
                            let d = tx.dict_mut(td)?;
                            if !k.is_empty() { d.set("K", k) }
                            if head { d.set("A", dictionary! { "O" => "Table", "Scope" => "Column" }) }
                            cells.push(td.into());
                        }
                        tx.dict_mut(tr)?.set("K", cells);
                        rows.push(tr.into());
                    }
                    tx.dict_mut(el)?.set("K", rows);
                }
                role => {
                    let k = fill(tx, el, 0);
                    let d = tx.dict_mut(el)?;
                    d.set("K", k);
                    if let Role::Figure { alt } = role {
                        out.figures += 1;
                        let r = geom.rect_to_page(part.at.l, part.at.b, part.at.w(), part.at.h());
                        d.set("A", dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => util::rect_obj(&r) });
                        if alt.trim().is_empty() { out.undescribed += 1 } else { d.set("Alt", text(alt.trim())) }
                    }
                }
            }
        }
        // annotazioni che nessun testo ha portato con sé
        for a in annots {
            let k = kind(tx, a);
            if k == "Popup" { continue }
            let hidden = tx.dict(a)?.get(b"F").and_then(Object::as_i64).is_ok_and(|f| f & 2 != 0);
            let pos = link_ids.iter().position(|l| *l == a);
            let objr = |id: ObjectId| -> Object { dictionary! { "Type" => "OBJR", "Obj" => id, "Pg" => page }.into() };
            if !pos.is_some_and(|p| used[p]) && !hidden {
                let at = pos.map(|p| { let c = link_rects[p].center(); geom.to_view(c.0, c.1) });
                let home = at.and_then(|c| placed.iter().find(|x| inside(&x.0, c, 2.0)).map(|x| x.1));
                let e = match k.as_str() { "Link" if home.is_some() => {
                    // il suo testo l'ha già preso un altro collegamento: resta nello stesso paragrafo
                    let h = home.unwrap();
                    let e = element(tx, "Link", h, page);
                    let mut k = tx.dict(h)?.get(b"K").and_then(Object::as_array).cloned().unwrap_or_default();
                    k.push(e.into());
                    tx.dict_mut(h)?.set("K", k);
                    e
                } "Link" => { let p = element(tx, "P", root, page); let e = element(tx, "Link", p, page); tx.dict_mut(p)?.set("K", vec![e.into()]); kids.push(p.into()); e } s => { let e = element(tx, if s == "Widget" { "Form" } else { "Annot" }, root, page); kids.push(e.into()); e } };
                tx.dict_mut(e)?.set("K", vec![objr(a)]);
                parents.push((-(a.0 as i64), e.into()));
                out.elements += 1;
            }
            // chi ascolta sente questa descrizione al posto dell'indirizzo
            if k == "Link" && read_text(get(tx.doc(), tx.dict(a)?, b"Contents")).is_empty() {
                let d = tx.dict(a)?;
                let act = get(tx.doc(), d, b"A").as_dict().ok();
                let uri = act.map(|x| read_text(get(tx.doc(), x, b"URI"))).unwrap_or_default();
                let dest = crate::pages::resolve_dest(tx.doc(), if matches!(get(tx.doc(), d, b"Dest"), Object::Null) { act.map_or(&Object::Null, |x| get(tx.doc(), x, b"D")) } else { get(tx.doc(), d, b"Dest") }).and_then(|t| ids.iter().position(|p| *p == t.0));
                let en = language.to_lowercase().starts_with("en");
                let s = if !uri.is_empty() { uri } else if let Some(p) = dest { format!("{} {}", if en { "Go to page" } else { "Vai alla pagina" }, p + 1) } else { (if en { "Link" } else { "Collegamento" }).into() };
                tx.dict_mut(a)?.set("Contents", text(&s));
            }
        }
        tx.set_page_content(page, new)?;
        let d = tx.dict_mut(page)?;
        d.set("Tabs", "S");
        if mcid > 0 {
            d.set("StructParents", key);
            parents.push((key, owner.into()));
            key += 1;
        } else {
            d.remove(b"StructParents");
        }
    }
    // numeri definitivi per le annotazioni, dopo quelli delle pagine
    for (n, _) in parents.iter_mut().filter(|p| p.0 < 0) {
        let id = tx.doc().objects.range((-*n as u32, 0)..=(-*n as u32, u16::MAX)).next().map(|o| *o.0).unwrap_or((-*n as u32, 0));
        tx.dict_mut(id)?.set("StructParent", key);
        *n = key;
        key += 1;
    }
    parents.sort_by_key(|p| p.0);
    let nums: Vec<Object> = parents.into_iter().flat_map(|(n, o)| [n.into(), o]).collect();
    let nums = tx.add(dictionary! { "Nums" => nums });
    tx.set(root, dictionary! { "Type" => "StructElem", "S" => "Document", "P" => tree, "K" => kids });
    tx.set(tree, dictionary! { "Type" => "StructTreeRoot", "K" => vec![root.into()], "ParentTree" => nums, "ParentTreeNextKey" => key });
    let cat = tx.root()?;
    tx.dict_mut(cat)?.set("StructTreeRoot", tree);
    tx.sub_dict(cat, "MarkInfo")?.set("Marked", true);
    out.nameless_fields = crate::field::list(tx.doc()).iter().filter(|f| f.label.trim().is_empty()).count();
    extras::fix_accessibility(tx, title, language)?;
    if declare { extras::declare_ua(tx)? }
    Ok(out)
}

/// I blocchi aggiunti durante la scansione (in fondo) entrano prima del primo che comincia più in basso nella stessa colonna.
fn reorder(order: &mut Vec<usize>, parts: &[Part], given: usize) {
    for i in 1..order.len() {
        if order[i] < given { continue }
        let x = order.remove(i);
        let b = parts[x].at;
        let to = order[..i].iter().position(|j| { let o = &parts[*j].at; o.b > b.b && o.l < b.r + 1.0 && o.r > b.l - 1.0 }).unwrap_or(i);
        order.insert(to, x);
    }
}

/// I livelli dei titoli cominciano da 1 e non saltano: un salto fa pensare a chi ascolta di aver perso un pezzo.
fn levels(pages: &mut [Vec<Part>]) {
    let mut path: Vec<u8> = Vec::new();
    for p in pages.iter_mut().flatten() {
        if let Role::Heading(l) = &mut p.role {
            while path.last().is_some_and(|x| *x >= *l) { path.pop(); }
            path.push(*l);
            *l = path.len().min(6) as u8;
        }
    }
}

/// Un elemento della struttura come lo incontra chi ascolta: profondità, ruolo, pagina, testo.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub depth: usize,
    pub role: String,
    pub page: Option<usize>,
    pub text: String,
}

/// La struttura nell'ordine di lettura. `limit` ferma i documenti enormi.
pub fn read(doc: &Document, limit: usize) -> Vec<Heard> {
    let Ok(top) = doc.catalog().and_then(|c| get(doc, c, b"StructTreeRoot").as_dict()) else { return Vec::new() };
    let empty = lopdf::Dictionary::new();
    let roles = get(doc, top, b"RoleMap").as_dict().unwrap_or(&empty);
    let index: HashMap<ObjectId, usize> = doc.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
    let mut cache = FontCache::default();
    let mut texts: HashMap<ObjectId, HashMap<i64, String>> = HashMap::new();
    let mut load = |page: ObjectId| -> HashMap<i64, String> {
        let s = crate::util::content(doc, page).unwrap_or_default();
        let Ok(res) = scan::resources(doc, page) else { return HashMap::new() };
        let sc = scan::scan(&s, &cache.of(doc, &res), Matrix::ID);
        let props = get(doc, &res, b"Properties").as_dict().unwrap_or(&empty);
        let (mut stack, mut spans): (Vec<Option<(i64, usize)>>, Vec<(i64, Range<usize>)>) = (Vec::new(), Vec::new());
        for op in operators(&s) {
            match op.name {
                b"BMC" => stack.push(None),
                b"BDC" => {
                    let arg = op.args.get(1).map(|r| String::from_utf8_lossy(&s[r.clone()]).into_owned()).unwrap_or_default();
                    let id = arg.find("/MCID").and_then(|i| arg[i + 5..].split(|c: char| !c.is_ascii_digit()).find(|t| !t.is_empty())?.parse().ok()).or_else(|| get(doc, props, arg.trim_start_matches('/').as_bytes()).as_dict().ok().and_then(|d| get(doc, d, b"MCID").as_i64().ok()));
                    stack.push(id.map(|i| (i, op.span.end)));
                }
                b"EMC" => if let Some(Some((i, a))) = stack.pop() { spans.push((i, a..op.span.start)) },
                _ => {}
            }
        }
        let mut out: HashMap<i64, String> = HashMap::new();
        let (mut last, mut k) = (None::<(f32, f32)>, 0);
        spans.sort_by_key(|x| x.1.start);
        for show in &sc.shows {
            while k < spans.len() && spans[k].1.end <= show.span.start { k += 1 }
            let Some((i, _)) = spans[k..].iter().take(4).find(|x| x.1.contains(&show.span.start)) else { continue };
            let t = out.entry(*i).or_default();
            for g in &show.glyphs {
                // uno spazio disegnato come vuoto resta uno spazio
                if let Some((x, y)) = last && !t.is_empty() && show.matrix.0[1].abs() < 0.01 && !t.ends_with(' ') && ((g.rect.l - x).abs() > 0.11 * g.rect.h() || (g.origin.1 - y).abs() > 0.5 * g.rect.h()) { t.push(' ') }
                t.push_str(&g.text);
                last = Some((g.rect.r, g.origin.1));
            }
        }
        out
    };
    let mut out: Vec<Heard> = Vec::new();
    // elemento o pezzo, profondità, pagina ereditata, posizione del genitore in `out`
    let mut stack: Vec<(Object, usize, Option<ObjectId>, Option<usize>)> = vec![(get(doc, top, b"K").clone(), 0, None, None)];
    let mut steps = 0;
    while let Some((o, depth, page, parent)) = stack.pop() {
        steps += 1;
        if out.len() >= limit || steps > 2_000_000 || depth > 64 { break }
        match util::deref(doc, &o) {
            Object::Array(a) => stack.extend(a.iter().rev().map(|x| (x.clone(), depth, page, parent))),
            Object::Integer(i) => if let (Some(p), Some(at)) = (page, parent) {
                let t = texts.entry(p).or_insert_with(|| load(p)).get(i).cloned().unwrap_or_default();
                let into = &mut out[at].text;
                if !into.is_empty() && !into.ends_with(' ') && !t.is_empty() { into.push(' ') }
                into.push_str(t.trim());
            },
            Object::Dictionary(d) => {
                let page = d.get(b"Pg").and_then(Object::as_reference).ok().or(page);
                if let Ok(i) = d.get(b"MCID") { stack.push((i.clone(), depth, page, parent)); continue }
                let Ok(s) = get(doc, d, b"S").as_name() else { continue };
                let role = get(doc, roles, s).as_name().unwrap_or(s);
                let alt = [b"Alt".as_slice(), b"ActualText"].iter().map(|k| read_text(get(doc, d, k))).find(|t| !t.is_empty()).unwrap_or_default();
                out.push(Heard { depth, role: String::from_utf8_lossy(role).into_owned(), page: page.and_then(|p| index.get(&p).copied()), text: alt.clone() });
                // con una descrizione, ciò che sta dentro non si legge
                if alt.is_empty() { stack.push((get(doc, d, b"K").clone(), depth + 1, page, Some(out.len() - 1))) }
            }
            _ => {}
        }
    }
    out
}

/// Una figura della struttura, da descrivere.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub id: ObjectId,
    pub page: Option<usize>,
    pub rect: Option<Rect>,
    pub alt: String,
}

pub fn figures(doc: &Document) -> Vec<Figure> {
    let index: HashMap<ObjectId, usize> = doc.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
    let empty = lopdf::Dictionary::new();
    let roles = doc.catalog().ok().and_then(|c| get(doc, c, b"StructTreeRoot").as_dict().ok()).map_or(&empty, |t| get(doc, t, b"RoleMap").as_dict().unwrap_or(&empty));
    let mut out: Vec<Figure> = doc.objects.iter().filter_map(|(id, o)| {
        let d = o.as_dict().ok()?;
        let s = get(doc, d, b"S").as_name().ok()?;
        if !d.has(b"P") || !(s == b"Figure" || get(doc, roles, s).as_name().is_ok_and(|r| r == b"Figure")) { return None }
        let a = get(doc, d, b"A");
        let attr = a.as_dict().ok().or_else(|| a.as_array().ok()?.iter().find_map(|x| util::deref(doc, x).as_dict().ok().filter(|x| x.has(b"BBox"))));
        let alt = [b"Alt".as_slice(), b"ActualText"].iter().map(|k| read_text(get(doc, d, k))).find(|t| !t.is_empty()).unwrap_or_default();
        Some(Figure { id: *id, page: d.get(b"Pg").and_then(Object::as_reference).ok().and_then(|p| index.get(&p).copied()), rect: attr.and_then(|x| util::rect(doc, get(doc, x, b"BBox"))), alt })
    }).collect();
    out.sort_by(|a, b| a.page.cmp(&b.page).then(b.rect.map_or(0.0, |r| r.t).total_cmp(&a.rect.map_or(0.0, |r| r.t))));
    out
}

pub fn describe(tx: &mut Tx, id: ObjectId, alt: &str) -> Result<()> {
    let d = tx.dict_mut(id)?;
    if alt.trim().is_empty() { d.remove(b"Alt"); } else { d.set("Alt", text(alt.trim())) }
    Ok(())
}

/// Etichetta di un campo: ciò che un lettore di schermo pronuncia.
pub fn label_field(tx: &mut Tx, id: ObjectId, label: &str) -> Result<()> {
    ensure!(!label.trim().is_empty(), "scrivi un'etichetta");
    tx.dict_mut(id)?.set("TU", text(label.trim()));
    Ok(())
}
