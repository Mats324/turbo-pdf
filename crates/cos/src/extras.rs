//! Ciò che sta intorno alle pagine: indice, proprietà, allegati, livelli e controllo di accessibilità.
use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result, bail, ensure};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::pages::{append_outline, resolve_dest};
use crate::util::{self, get, read_text, text};
use crate::Tx;

// ---- indice ----

#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub id: ObjectId,
    pub title: String,
    pub level: u16,
    pub page: Option<u32>,
    pub y: Option<f32>,
}

pub fn outline(doc: &Document) -> Vec<Bookmark> {
    let mut out = Vec::new();
    let Ok(top) = doc.catalog().and_then(|c| get(doc, c, b"Outlines").as_dict()) else { return out };
    let index: HashMap<ObjectId, u32> = doc.page_iter().enumerate().map(|(i, p)| (p, i as u32)).collect();
    let mut stack = vec![(top.get(b"First").and_then(Object::as_reference).ok(), 0u16)];
    let mut seen = BTreeSet::new();
    while let Some((id, level)) = stack.pop() {
        let Some(id) = id.filter(|i| seen.insert(*i)) else { continue };
        let Ok(d) = doc.get_dictionary(id) else { continue };
        let mut dest = get(doc, d, b"Dest");
        if matches!(dest, Object::Null) && let Ok(a) = get(doc, d, b"A").as_dict() {
            dest = get(doc, a, b"D");
        }
        let to = resolve_dest(doc, dest);
        // [/XYZ x y zoom] oppure [/FitH y]
        let y = to.as_ref().and_then(|(_, r)| { let a = r.as_array().ok()?; let k = a.first()?.as_name().ok()?; a.get(match k { b"XYZ" => 2, b"FitH" | b"FitBH" => 1, _ => return None })?.as_float().ok() });
        out.push(Bookmark { id, title: read_text(get(doc, d, b"Title")), level, page: to.and_then(|t| index.get(&t.0).copied()), y });
        stack.push((d.get(b"Next").and_then(Object::as_reference).ok(), level));
        stack.push((d.get(b"First").and_then(Object::as_reference).ok(), level + 1));
    }
    out
}

pub fn rename_bookmark(tx: &mut Tx, id: ObjectId, title: &str) -> Result<()> {
    ensure!(!title.trim().is_empty(), "il segnalibro ha bisogno di un nome");
    tx.dict_mut(id)?.set("Title", text(title));
    Ok(())
}

/// Toglie la voce con le sue sotto-voci.
pub fn remove_bookmark(tx: &mut Tx, id: ObjectId) -> Result<()> {
    let link = |d: &Dictionary, k: &[u8]| d.get(k).and_then(Object::as_reference).ok();
    let (parent, prev, next) = { let d = tx.dict(id)?; (link(d, b"Parent").context("segnalibro isolato")?, link(d, b"Prev"), link(d, b"Next")) };
    let (mut todo, mut gone) = (vec![id], Vec::new());
    while let Some(i) = todo.pop() {
        if gone.contains(&i) { continue }
        gone.push(i);
        let mut child = tx.dict(i).ok().and_then(|d| link(d, b"First"));
        let mut steps = 0;
        while let Some(c) = child.filter(|_| steps < 100_000) {
            todo.push(c);
            child = tx.dict(c).ok().and_then(|d| link(d, b"Next"));
            steps += 1;
        }
    }
    let mut join = |at: ObjectId, key: &str, to: Option<ObjectId>| -> Result<()> { let d = tx.dict_mut(at)?; match to { Some(t) => d.set(key, t), None => { d.remove(key.as_bytes()); } } Ok(()) };
    match prev { Some(p) => join(p, "Next", next)?, None => join(parent, "First", next)? }
    match next { Some(n) => join(n, "Prev", prev)?, None => join(parent, "Last", prev)? }
    gone.into_iter().for_each(|g| tx.remove(g));
    recount(tx)
}

/// Nuova voce dopo `after`, allo stesso livello, oppure in fondo.
pub fn add_bookmark(tx: &mut Tx, title: &str, page: usize, y: Option<f32>, after: Option<ObjectId>) -> Result<ObjectId> {
    ensure!(!title.trim().is_empty(), "il segnalibro ha bisogno di un nome");
    let target = *tx.pages().get(page).context("pagina")?;
    let place = |y: Option<f32>| -> Object { match y { Some(y) => vec!["XYZ".into(), Object::Null, util::real(y), Object::Null].into(), None => vec!["Fit".into()].into() } };
    let Some(after) = after else {
        append_outline(tx, &[(title.into(), 0, target, Some(place(y)))])?;
        let last = outline(tx.doc()).into_iter().rfind(|b| b.level == 0).context("indice")?.id;
        return Ok(last);
    };
    let (parent, next) = { let d = tx.dict(after)?; (d.get(b"Parent")?.as_reference()?, d.get(b"Next").and_then(Object::as_reference).ok()) };
    let mut dest = vec![Object::Reference(target)];
    dest.extend(place(y).as_array()?.clone());
    let id = tx.add(dictionary! { "Title" => text(title), "Parent" => parent, "Dest" => dest, "Prev" => after });
    tx.dict_mut(after)?.set("Next", id);
    match next {
        Some(n) => { tx.dict_mut(n)?.set("Prev", id); tx.dict_mut(id)?.set("Next", n) }
        None => tx.dict_mut(parent)?.set("Last", id),
    }
    recount(tx)?;
    Ok(id)
}

/// Sostituisce tutto l'indice: titolo, livello, pagina, altezza.
pub fn set_outline(tx: &mut Tx, items: &[(String, u16, usize, Option<f32>)]) -> Result<()> {
    let old: Vec<ObjectId> = outline(tx.doc()).into_iter().map(|b| b.id).collect();
    let root = tx.root()?;
    if let Ok(top) = tx.dict(root)?.get(b"Outlines").and_then(Object::as_reference) { tx.remove(top) }
    tx.dict_mut(root)?.remove(b"Outlines");
    old.into_iter().for_each(|i| tx.remove(i));
    let pages = tx.pages();
    let list: Vec<_> = items.iter().filter_map(|(t, l, p, y)| Some((t.clone(), *l, *pages.get(*p)?, y.map(|y| Object::from(vec!["XYZ".into(), Object::Null, util::real(y), Object::Null]))))).collect();
    if list.is_empty() { Ok(()) } else { append_outline(tx, &list) }
}

/// `Count` dice ai lettori quante voci sono aperte: dopo un cambiamento si ricalcola, tenendo chiuse le voci chiuse.
fn recount(tx: &mut Tx) -> Result<()> {
    let root = tx.root()?;
    let Ok(top) = tx.dict(root)?.get(b"Outlines").and_then(Object::as_reference) else { return Ok(()) };
    fn visit(tx: &mut Tx, id: ObjectId, top: bool, depth: usize) -> Result<i64> {
        ensure!(depth < 64, "indice troppo profondo");
        let (mut child, open) = { let d = tx.dict(id)?; (d.get(b"First").and_then(Object::as_reference).ok(), top || d.get(b"Count").and_then(Object::as_i64).unwrap_or(-1) > 0) };
        let (mut n, mut steps) = (0, 0);
        while let Some(c) = child.filter(|_| steps < 100_000) {
            n += 1 + visit(tx, c, false, depth + 1)?.max(0);
            child = tx.dict(c)?.get(b"Next").and_then(Object::as_reference).ok();
            steps += 1;
        }
        let now = tx.dict(id)?.get(b"Count").and_then(Object::as_i64).ok();
        let want = if n == 0 { None } else { Some(if open { n } else { -n }) };
        // non si toccano le voci già giuste: resta piccolo ciò che si aggiunge a un file firmato
        if now != want { let d = tx.dict_mut(id)?; match want { Some(n) => d.set("Count", n), None => { d.remove(b"Count"); } } }
        Ok(want.unwrap_or(0))
    }
    visit(tx, top, true, 0).map(|_| ())
}

// ---- proprietà ----

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub language: String,
    /// Solo da leggere.
    pub program: String,
    pub created: String,
    pub changed: String,
    pub version: String,
}

pub fn properties(doc: &Document) -> Properties {
    let empty = Dictionary::new();
    let info = doc.trailer.get(b"Info").ok().map(|o| util::deref(doc, o)).and_then(|o| o.as_dict().ok()).unwrap_or(&empty);
    let f = |k: &[u8]| read_text(get(doc, info, k));
    let (made, by) = (f(b"Creator"), f(b"Producer"));
    Properties {
        title: f(b"Title"), author: f(b"Author"), subject: f(b"Subject"), keywords: f(b"Keywords"),
        language: doc.catalog().map(|c| read_text(get(doc, c, b"Lang"))).unwrap_or_default(),
        program: if made.is_empty() || made == by { by } else if by.is_empty() { made } else { format!("{made} · {by}") },
        created: util::show_date(&f(b"CreationDate")), changed: util::show_date(&f(b"ModDate")), version: doc.version.clone(),
    }
}

/// Proprietà classiche e XMP insieme: se dicono cose diverse ogni lettore ne mostra una a caso.
pub fn set_properties(tx: &mut Tx, p: &Properties) -> Result<()> {
    let info = match tx.doc().trailer.get(b"Info").and_then(Object::as_reference) {
        Ok(r) if tx.dict(r).is_ok() => r,
        _ => {
            let old = tx.doc().trailer.get(b"Info").and_then(Object::as_dict).cloned().unwrap_or_default();
            let r = tx.add(old);
            tx.trailer_mut().set("Info", r);
            r
        }
    };
    let d = tx.dict_mut(info)?;
    for (k, v) in [("Title", &p.title), ("Author", &p.author), ("Subject", &p.subject), ("Keywords", &p.keywords)] {
        if v.trim().is_empty() { d.remove(k.as_bytes()); } else { d.set(k, text(v.trim())) }
    }
    d.set("ModDate", util::date());
    let root = tx.root()?;
    let old = tx.dict(root)?.get(b"Metadata").and_then(Object::as_reference).ok();
    let xmp = old.and_then(|r| tx.doc().get_object(r).ok()).and_then(|o| o.as_stream().ok()).map(|s| String::from_utf8_lossy(&s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone())).into_owned()).unwrap_or_default();
    // la dichiarazione PDF/A resta: cambiare un titolo non la rende falsa
    let after = |tag: &str| -> Option<String> { let i = xmp.find(tag)? + tag.len(); let r = xmp[i..].trim_start_matches(['>', '=', '"', '\'']); Some(r.chars().take_while(|c| c.is_ascii_alphanumeric()).collect()) };
    let archive = after("pdfaid:part").filter(|p| !p.is_empty()).map(|n| format!("<pdfaid:part>{n}</pdfaid:part><pdfaid:conformance>{}</pdfaid:conformance>", after("pdfaid:conformance").unwrap_or_else(|| "B".into()))).unwrap_or_default();
    let ua = after("pdfuaid:part").filter(|p| !p.is_empty()).map(|n| format!("<pdfuaid:part>{n}</pdfuaid:part>")).unwrap_or_default();
    if old.is_some() || !archive.is_empty() {
        let x = |s: &str| s.trim().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").chars().filter(|c| !c.is_control()).collect::<String>();
        let alt = |k: &str, v: &str| if v.trim().is_empty() { String::new() } else { format!("<{k}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></{k}>", x(v)) };
        let info = tx.dict(info)?.clone();
        let f = |k: &[u8]| read_text(get(tx.doc(), &info, k));
        let iso = |s: String| -> Option<String> { let s = s.strip_prefix("D:").unwrap_or(&s).to_string(); let n: String = s.chars().take_while(char::is_ascii_digit).collect(); (n.len() >= 14).then(|| { let rest = s[14..].replace('\'', ":"); let zone = if rest.starts_with(['+', '-']) && rest.len() >= 6 { rest[..6].to_string() } else { "Z".into() }; format!("{}-{}-{}T{}:{}:{}{zone}", &n[..4], &n[4..6], &n[6..8], &n[8..10], &n[10..12], &n[12..14]) }) };
        let one = |k: &str, v: Option<String>| v.filter(|v| !v.is_empty()).map(|v| format!("<{k}>{}</{k}>", x(&v))).unwrap_or_default();
        let body = [
            archive, ua, alt("dc:title", &p.title), alt("dc:description", &p.subject),
            if p.author.trim().is_empty() { String::new() } else { format!("<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>", x(&p.author)) },
            one("pdf:Keywords", Some(p.keywords.clone())), one("pdf:Producer", Some(f(b"Producer"))), one("xmp:CreatorTool", Some(f(b"Creator"))), one("xmp:CreateDate", iso(f(b"CreationDate"))), one("xmp:ModifyDate", iso(f(b"ModDate"))),
        ].concat();
        let s = format!("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\" xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\">{body}</rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>");
        let mut m = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, s.into_bytes());
        m.allows_compression = false;
        match old { Some(r) => tx.set(r, m), None => { let r = tx.add(m); tx.dict_mut(root)?.set("Metadata", r) } }
    }
    let lang = p.language.trim();
    ensure!(lang.is_empty() || (lang.len() >= 2 && lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')), "la lingua si scrive come it-IT o en");
    let c = tx.dict_mut(root)?;
    if lang.is_empty() { c.remove(b"Lang"); } else { c.set("Lang", Object::string_literal(lang)) }
    Ok(())
}

// ---- allegati ----

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub name: String,
    pub note: String,
    pub size: usize,
    /// Oggetto con il contenuto.
    pub data: ObjectId,
}

/// Voci dell'albero dei nomi, in ordine.
fn embedded(doc: &Document) -> Vec<(String, Object)> {
    let mut out = Vec::new();
    let Ok(top) = doc.catalog().and_then(|c| get(doc, c, b"Names").as_dict()).and_then(|n| get(doc, n, b"EmbeddedFiles").as_dict()) else { return out };
    let (mut todo, mut steps) = (vec![top], 0);
    while let Some(d) = todo.pop() {
        steps += 1;
        if steps > 10_000 { break }
        if let Ok(a) = get(doc, d, b"Names").as_array() { out.extend(a.chunks_exact(2).map(|p| (read_text(util::deref(doc, &p[0])), p[1].clone()))) }
        if let Ok(k) = get(doc, d, b"Kids").as_array() { todo.extend(k.iter().rev().filter_map(|o| util::deref(doc, o).as_dict().ok())) }
    }
    out
}

pub fn attachments(doc: &Document) -> Vec<Attachment> {
    embedded(doc).into_iter().filter_map(|(key, spec)| {
        let d = util::deref(doc, &spec).as_dict().ok()?;
        let ef = get(doc, d, b"EF").as_dict().ok()?;
        let data = ef.get(b"UF").or_else(|_| ef.get(b"F")).and_then(Object::as_reference).ok()?;
        let s = doc.get_object(data).ok()?.as_stream().ok()?;
        let size = get(doc, &s.dict, b"Params").as_dict().ok().and_then(|p| get(doc, p, b"Size").as_i64().ok()).map_or(s.content.len(), |n| n.max(0) as usize);
        let name = [b"UF".as_slice(), b"F"].iter().map(|k| read_text(get(doc, d, k))).find(|n| !n.is_empty()).unwrap_or(key);
        Some(Attachment { name, note: read_text(get(doc, d, b"Desc")), size, data })
    }).collect()
}

pub fn attachment_bytes(doc: &Document, data: ObjectId) -> Result<Vec<u8>> {
    let s = doc.get_object(data)?.as_stream()?;
    Ok(if s.dict.has(b"Filter") { s.decompressed_content_with_limit(crate::util::MOST)? } else { s.content.clone() })
}

fn write_embedded(tx: &mut Tx, mut list: Vec<(String, Object)>) -> Result<()> {
    // l'albero dei nomi va in ordine, o i lettori non trovano le voci
    list.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let root = tx.root()?;
    let names = tx.sub_dict(root, "Names")?;
    if list.is_empty() {
        names.remove(b"EmbeddedFiles");
    } else {
        let v: Vec<Object> = list.into_iter().flat_map(|(n, o)| [text(&n), o]).collect();
        names.set("EmbeddedFiles", dictionary! { "Names" => v });
    }
    Ok(())
}

pub fn attach(tx: &mut Tx, name: &str, bytes: Vec<u8>, note: &str) -> Result<()> {
    let mut list = embedded(tx.doc());
    let (stem, ext) = name.rsplit_once('.').map_or((name.to_string(), String::new()), |(a, b)| (a.to_string(), format!(".{b}")));
    let name = std::iter::once(name.to_string()).chain((2..).map(|i| format!("{stem} ({i}){ext}"))).find(|n| !list.iter().any(|l| l.0 == *n)).unwrap();
    let size = bytes.len() as i64;
    let mut s = Stream::new(dictionary! { "Type" => "EmbeddedFile", "Params" => dictionary! { "Size" => size, "ModDate" => util::date() } }, bytes);
    s.compress()?;
    let data = tx.add(s);
    let mut spec = dictionary! { "Type" => "Filespec", "F" => text(&name), "UF" => text(&name), "EF" => dictionary! { "F" => data, "UF" => data } };
    if !note.trim().is_empty() { spec.set("Desc", text(note.trim())) }
    let spec = tx.add(spec);
    list.push((name, spec.into()));
    write_embedded(tx, list)
}

pub fn detach(tx: &mut Tx, data: ObjectId) -> Result<()> {
    let list = embedded(tx.doc());
    let is = |o: &Object| util::deref(tx.doc(), o).as_dict().ok().and_then(|d| get(tx.doc(), d, b"EF").as_dict().ok()).is_some_and(|e| e.iter().any(|(_, v)| v.as_reference().is_ok_and(|r| r == data)));
    let (gone, keep): (Vec<_>, Vec<_>) = list.into_iter().partition(|l| is(&l.1));
    if gone.is_empty() { bail!("allegato non trovato") }
    for (_, o) in gone { if let Ok(r) = o.as_reference() { tx.remove(r) } }
    tx.remove(data);
    // ciò che si toglie non deve restare nel file
    tx.require_rewrite();
    write_embedded(tx, keep)
}

// ---- livelli ----

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: ObjectId,
    pub name: String,
    pub on: bool,
}

pub fn layers(doc: &Document) -> Vec<Layer> {
    let Ok(oc) = doc.catalog().and_then(|c| get(doc, c, b"OCProperties").as_dict()) else { return Vec::new() };
    let empty = Dictionary::new();
    let d = get(doc, oc, b"D").as_dict().unwrap_or(&empty);
    let ids = |k: &[u8]| -> Vec<ObjectId> { get(doc, d, k).as_array().map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect()).unwrap_or_default() };
    let (on, off) = (ids(b"ON"), ids(b"OFF"));
    let base = !get(doc, d, b"BaseState").as_name().is_ok_and(|n| n == b"OFF");
    get(doc, oc, b"OCGs").as_array().map(|a| a.iter().filter_map(|o| {
        let id = o.as_reference().ok()?;
        let name = read_text(get(doc, doc.get_dictionary(id).ok()?, b"Name"));
        Some(Layer { id, name, on: if base { !off.contains(&id) } else { on.contains(&id) } })
    }).collect()).unwrap_or_default()
}

/// Mostra o nasconde un livello per chiunque apra il file. Tutte le pagine si ridisegnano.
pub fn show_layer(tx: &mut Tx, id: ObjectId, on: bool) -> Result<()> {
    let now = layers(tx.doc());
    ensure!(now.iter().any(|l| l.id == id), "livello non trovato");
    let state = |want: bool| -> Vec<Object> { now.iter().filter(|l| (if l.id == id { on } else { l.on }) == want).map(|l| l.id.into()).collect() };
    let (shown, hidden) = (state(true), state(false));
    let root = tx.root()?;
    let oc = match tx.dict(root)?.get(b"OCProperties")?.clone() { Object::Reference(r) => r, o => { let r = tx.add(o); tx.dict_mut(root)?.set("OCProperties", r); r } };
    let d = tx.sub_dict(oc, "D")?;
    d.set("BaseState", "ON");
    d.set("ON", shown);
    d.set("OFF", hidden);
    // gli stati automatici per stampa e schermo scavalcherebbero la scelta
    d.remove(b"AS");
    for p in tx.pages() { tx.touch(p) }
    Ok(())
}

// ---- accessibilità ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Tagged,
    Language,
    Title,
    ShowTitle,
    Text,
    Figures,
    Fields,
    TabOrder,
    Bookmarks,
    Reading,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub rule: Rule,
    pub ok: bool,
    /// Quanti casi, quando ha senso contarli.
    pub count: usize,
}

/// Regole di PDF/UA e WCAG che si possono controllare senza una persona. Superarle non basta a dire che il documento è accessibile.
pub fn accessibility(doc: &Document) -> Vec<Check> {
    let empty = Dictionary::new();
    let cat = doc.catalog().unwrap_or(&empty);
    let pages: Vec<ObjectId> = doc.page_iter().collect();
    let tagged = !matches!(get(doc, cat, b"StructTreeRoot"), Object::Null) && get(doc, cat, b"MarkInfo").as_dict().is_ok_and(|m| get(doc, m, b"Marked").as_bool().unwrap_or(false));
    let p = properties(doc);
    let no_text = pages.iter().filter(|p| !crate::edit::has_text(doc, **p)).count();
    // le figure senza descrizione si contano nell'albero, seguendo i nomi ridefiniti
    let roles = get(doc, get(doc, cat, b"StructTreeRoot").as_dict().unwrap_or(&empty), b"RoleMap").as_dict().unwrap_or(&empty);
    let figures = doc.objects.values().filter_map(|o| o.as_dict().ok()).filter(|d| {
        let Ok(s) = get(doc, d, b"S").as_name() else { return false };
        d.has(b"P") && (s == b"Figure" || get(doc, roles, s).as_name().is_ok_and(|r| r == b"Figure")) && !d.has(b"Alt") && !d.has(b"ActualText")
    }).count();
    let nameless = crate::field::list(doc).iter().filter(|f| f.label.trim().is_empty()).count();
    let order = pages.iter().filter(|p| doc.get_dictionary(**p).is_ok_and(|d| !get(doc, d, b"Annots").as_array().map_or(true, |a| a.is_empty()) && !get(doc, d, b"Tabs").as_name().is_ok_and(|n| n == b"S"))).count();
    // bit 10: i lettori di schermo possono leggere il testo
    let blocked = doc.encryption_state.is_some() && get(doc, doc.trailer.get(b"Encrypt").ok().map(|o| util::deref(doc, o)).and_then(|o| o.as_dict().ok()).unwrap_or(&empty), b"P").as_i64().is_ok_and(|p| p & (1 << 9) == 0);
    let marks = outline(doc).len();
    let c = |rule, count: usize| Check { rule, ok: count == 0, count };
    vec![
        c(Rule::Tagged, !tagged as usize), c(Rule::Language, p.language.is_empty() as usize), c(Rule::Title, p.title.trim().is_empty() as usize),
        c(Rule::ShowTitle, !get(doc, cat, b"ViewerPreferences").as_dict().is_ok_and(|v| get(doc, v, b"DisplayDocTitle").as_bool().unwrap_or(false)) as usize),
        c(Rule::Text, no_text), c(Rule::Figures, figures), c(Rule::Fields, nameless), c(Rule::TabOrder, order), c(Rule::Bookmarks, (pages.len() > 20 && marks == 0) as usize), c(Rule::Reading, blocked as usize),
    ]
}

/// Scrive nell'XMP che il documento segue PDF/UA-1. È una dichiarazione: la fa una persona dopo aver controllato.
pub fn declare_ua(tx: &mut Tx) -> Result<()> {
    let root = tx.root()?;
    if tx.dict(root)?.get(b"Metadata").is_err() {
        let m = tx.add(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b"pdfuaid:part>1<".to_vec()));
        tx.dict_mut(root)?.set("Metadata", m);
    } else {
        let id = tx.dict(root)?.get(b"Metadata")?.as_reference()?;
        let mut s = tx.doc().get_object(id)?.as_stream()?.clone();
        let mut b = s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone());
        if b.windows(12).any(|w| w == b"pdfuaid:part") { return Ok(()) }
        b.extend_from_slice(b"<!-- pdfuaid:part>1< -->");
        s = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b);
        tx.set(id, s);
    }
    // l'XMP si riscrive intero a partire dalle proprietà, con la dichiarazione appena messa
    let p = properties(tx.doc());
    set_properties(tx, &p)
}

/// Corregge ciò che non richiede giudizio: titolo mostrato, ordine di tabulazione, lingua e titolo se dati.
pub fn fix_accessibility(tx: &mut Tx, title: &str, language: &str) -> Result<()> {
    let mut p = properties(tx.doc());
    if p.title.trim().is_empty() { p.title = title.into() }
    if p.language.is_empty() { p.language = language.into() }
    set_properties(tx, &p)?;
    let root = tx.root()?;
    tx.sub_dict(root, "ViewerPreferences")?.set("DisplayDocTitle", true);
    for p in tx.pages() {
        let need = { let (doc, d) = (tx.doc(), tx.dict(p)?); !get(doc, d, b"Annots").as_array().map_or(true, |a| a.is_empty()) && !get(doc, d, b"Tabs").as_name().is_ok_and(|n| n == b"S") };
        if need { tx.dict_mut(p)?.set("Tabs", "S") }
    }
    Ok(())
}
