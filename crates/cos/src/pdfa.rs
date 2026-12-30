//! Archiviazione a lungo termine: porta un PDF alle regole di PDF/A-2b, o dice perché non è possibile.
use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::editor::Tx;
use crate::font::{Look, PdfFont, find, with_face};
use crate::util::{self, get, read_text};

/// Profilo sRGB minimo (ICC v2, matrice e curva 2,2), scritto da noi.
fn srgb() -> Vec<u8> {
    let s15 = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |x, y, z| [b"XYZ \0\0\0\0".as_slice(), &s15(x), &s15(y), &s15(z)].concat();
    let mut desc = b"desc\0\0\0\0\0\0\0\x05sRGB\0".to_vec();
    desc.resize(12 + 5 + 8 + 70, 0);
    // curva sRGB campionata: la semplice gamma 2,2 scurirebbe le ombre
    let mut curve = b"curv\0\0\0\0\0\0\x04\0".to_vec();
    for i in 0..1024 {
        let v = i as f64 / 1023.0;
        let l = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        curve.extend(((l * 65535.0).round() as u16).to_be_bytes());
    }
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc), (b"cprt", b"text\0\0\0\0Pubblico dominio\0".to_vec()), (b"wtpt", xyz(0.9505, 1.0, 1.0891)),
        (b"rXYZ", xyz(0.4360, 0.2225, 0.0139)), (b"gXYZ", xyz(0.3851, 0.7169, 0.0971)), (b"bXYZ", xyz(0.1431, 0.0606, 0.7141)), (b"rTRC", curve.clone()), (b"gTRC", curve.clone()), (b"bTRC", curve),
    ];
    let mut body = Vec::new();
    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let base = 128 + 4 + 12 * tags.len();
    for (sig, d) in &tags {
        table.extend(*sig);
        table.extend(((base + body.len()) as u32).to_be_bytes());
        table.extend((d.len() as u32).to_be_bytes());
        body.extend(d);
        while body.len() % 4 != 0 {
            body.push(0);
        }
    }
    let mut h = vec![0u8; 128];
    h[0..4].copy_from_slice(&((base + body.len()) as u32).to_be_bytes());
    h[8..12].copy_from_slice(&[2, 0x10, 0, 0]);
    h[12..24].copy_from_slice(b"mntrRGB XYZ ");
    h[24..36].copy_from_slice(&[0x07, 0xEA, 0, 12, 0, 28, 0, 0, 0, 0, 0, 0]);
    h[36..40].copy_from_slice(b"acsp");
    h[68..80].copy_from_slice(&[s15(0.9642), s15(1.0), s15(0.8249)].concat());
    [h, table, body].concat()
}

/// Cosa è stato cambiato per rispettare le regole.
pub fn convert(tx: &mut Tx, title: &str) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let root = tx.root()?;
    let any = |tx: &Tx, f: &dyn Fn(&Dictionary) -> bool| tx.doc().objects.values().any(|o| match o { Object::Dictionary(d) => f(d), Object::Stream(s) => f(&s.dict), _ => false });

    // azioni e contenuti attivi
    if any(tx, &|d| d.has(b"JS") || d.has(b"AA") || d.has(b"OpenAction")) {
        notes.push("Script e azioni automatiche tolti.".into());
    }
    let ids: Vec<ObjectId> = tx.doc().objects.keys().copied().collect();
    for id in &ids {
        let o = &tx.doc().objects[id];
        let d = match o { Object::Dictionary(d) => d, Object::Stream(s) => &s.dict, _ => continue };
        let bad = |k: &[u8]| d.has(k);
        let action = get(tx.doc(), d, b"A").as_dict().ok().and_then(|a| get(tx.doc(), a, b"S").as_name().ok().map(<[u8]>::to_vec));
        let drop_action = action.is_some_and(|s| !matches!(s.as_slice(), b"GoTo" | b"GoToR" | b"URI" | b"Named" | b"Thread" | b"SubmitForm"));
        let annot = d.has(b"Rect") && d.has(b"Subtype");
        if bad(b"AA") || bad(b"OpenAction") || bad(b"XFA") || bad(b"NeedAppearances") || drop_action || bad(b"TR") || annot || bad(b"Alternates") || bad(b"OPI") || bad(b"JavaScript") {
            let kind = get(tx.doc(), d, b"Subtype").as_name().unwrap_or(b"").to_vec();
            let flags = get(tx.doc(), d, b"F").as_i64().unwrap_or(0);
            let d = tx.dict_mut(*id)?;
            for k in [b"AA".as_slice(), b"OpenAction", b"XFA", b"NeedAppearances", b"TR", b"Alternates", b"OPI", b"JavaScript"] {
                d.remove(k);
            }
            if drop_action {
                d.remove(b"A");
            }
            if annot && kind != b"Popup" {
                // stampabile, non nascosta
                d.set("F", flags & !(1 | 2 | 32 | 256) | 4);
            }
        }
    }
    for id in &ids {
        if let Object::Stream(s) = &tx.doc().objects[id] {
            if s.filters().is_ok_and(|f| f.contains(&b"LZWDecode".as_slice())) {
                let raw = s.decompressed_content_with_limit(crate::util::MOST)?;
                if let Object::Stream(s) = tx.obj_mut(*id)? {
                    s.set_plain_content(raw);
                    s.compress()?;
                }
            }
        }
        let has = |k: &[u8]| match &tx.doc().objects[id] { Object::Dictionary(d) => d.has(k), Object::Stream(s) => s.dict.has(k), _ => false };
        // i metadati interni usano spesso schemi non dichiarati: quelli del documento si riscrivono più sotto
        if has(b"Interpolate") || has(b"Metadata") {
            let d = tx.dict_mut(*id)?;
            d.remove(b"Interpolate");
            d.remove(b"Metadata");
        }
    }
    // una firma non sopravvive alla riscrittura: tenerla mostrerebbe un documento manomesso
    let signed: Vec<ObjectId> = tx.doc().objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|d| get(tx.doc(), d, b"V").as_dict().is_ok_and(|v| v.has(b"ByteRange")))).map(|o| *o.0).collect();
    if !signed.is_empty() {
        for id in signed { tx.dict_mut(id)?.remove(b"V"); }
        notes.push("La firma digitale è stata tolta: dopo la conversione non sarebbe più valida.".into());
    }
    if tx.dict(root)?.has(b"Perms") { tx.dict_mut(root)?.remove(b"Perms"); }
    // annotazioni senza aspetto o di tipo vietato
    for p in tx.pages() {
        for a in crate::annot::ids(tx.doc(), p) {
            let Ok(d) = tx.dict(a).cloned() else { continue };
            let kind = get(tx.doc(), &d, b"Subtype").as_name().unwrap_or(b"").to_vec();
            let empty = util::rect(tx.doc(), get(tx.doc(), &d, b"Rect")).is_none_or(|r| r.is_empty());
            let media = matches!(kind.as_slice(), b"Movie" | b"Sound" | b"Screen" | b"3D" | b"RichMedia" | b"FileAttachment");
            let bare = !matches!(kind.as_slice(), b"Popup" | b"Link") && !empty && !d.has(b"AP");
            if media || bare && kind != b"Widget" {
                crate::annot::remove(tx, p, a)?;
                notes.push(if media { "Contenuti multimediali e allegati tolti.".into() } else { "Annotazioni senza aspetto tolte.".into() });
            } else if bare {
                let r = util::rect(tx.doc(), get(tx.doc(), &d, b"Rect")).unwrap_or_default();
                let f = tx.add(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => util::rect_obj(&turbopdf_core::Rect::new(0.0, 0.0, r.w(), r.h())), "Resources" => Dictionary::new() }, Vec::new()));
                tx.dict_mut(a)?.set("AP", dictionary! { "N" => f });
            }
        }
    }
    if let Ok(n) = tx.dict(root)?.get(b"Names").cloned() && let Ok(n) = util::deref(tx.doc(), &n).as_dict() && (n.has(b"EmbeddedFiles") || n.has(b"JavaScript")) {
        let mut n = n.clone();
        n.remove(b"EmbeddedFiles");
        n.remove(b"JavaScript");
        tx.dict_mut(root)?.set("Names", n);
        notes.push("Allegati tolti.".into());
    }

    fonts(tx, &mut notes)?;

    // colori: il CMYK avrebbe bisogno del profilo della macchina da stampa
    let cmyk = tx.doc().objects.values().any(|o| matches!(o, Object::Stream(s) if get(tx.doc(), &s.dict, b"ColorSpace").as_name().is_ok_and(|n| n == b"DeviceCMYK")))
        || tx.pages().iter().any(|p| { let c = tx.page_content(*p).unwrap_or_default(); crate::content::operators(&c).iter().any(|o| o.name == b"k" || o.name == b"K") });
    if cmyk {
        bail!("il documento usa colori CMYK: senza il profilo di stampa originale non può diventare PDF/A");
    }
    let mut icc = Stream::new(dictionary! { "N" => 3 }, srgb());
    icc.compress()?;
    let icc = tx.add(icc);
    let intent = tx.add(dictionary! { "Type" => "OutputIntent", "S" => "GTS_PDFA1", "OutputConditionIdentifier" => Object::string_literal("sRGB"), "Info" => Object::string_literal("sRGB"), "DestOutputProfile" => icc });

    let info = tx.doc().trailer.get(b"Info").ok().map(|o| util::deref(tx.doc(), o)).and_then(|o| o.as_dict().ok()).cloned().unwrap_or_default();
    let field = |k: &[u8]| read_text(get(tx.doc(), &info, k));
    let [y, mo, d, h, mi, s] = util::now();
    let date = format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z");
    let title = Some(field(b"Title")).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| title.into());
    let x = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").chars().filter(|c| !c.is_control()).collect::<String>();
    let (author, subject, keywords, creator) = (field(b"Author"), field(b"Subject"), field(b"Keywords"), field(b"Creator"));
    let mut xmp = format!("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\"><pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance><dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>", x(&title));
    if !author.is_empty() { xmp += &format!("<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>", x(&author)) }
    if !subject.is_empty() { xmp += &format!("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>", x(&subject)) }
    if !keywords.is_empty() { xmp += &format!("<pdf:Keywords>{}</pdf:Keywords>", x(&keywords)) }
    if !creator.is_empty() { xmp += &format!("<xmp:CreatorTool>{}</xmp:CreatorTool>", x(&creator)) }
    xmp += &format!("<pdf:Producer>turboPDF</pdf:Producer><xmp:CreateDate>{date}</xmp:CreateDate><xmp:ModifyDate>{date}</xmp:ModifyDate></rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>");
    let mut meta = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, xmp.into_bytes());
    meta.allows_compression = false;
    let meta = tx.add(meta);
    // le proprietà classiche e l'XMP devono dire le stesse cose
    let mut new = dictionary! { "Title" => util::text(&title), "Producer" => "turboPDF" };
    new.set("Producer", Object::string_literal("turboPDF"));
    let stamp = Object::string_literal(format!("D:{y:04}{mo:02}{d:02}{h:02}{mi:02}{s:02}Z"));
    new.set("CreationDate", stamp.clone());
    new.set("ModDate", stamp);
    for (k, v) in [("Author", author), ("Subject", subject), ("Keywords", keywords), ("Creator", creator)] {
        if !v.is_empty() { new.set(k, util::text(&v)) }
    }
    let new = tx.add(new);
    let c = tx.dict_mut(root)?;
    c.set("Metadata", meta);
    c.set("OutputIntents", vec![intent.into()]);
    c.remove(b"Requirements");
    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(|e| anyhow::anyhow!("{e}"))?;
    let id = Object::String(id.to_vec(), lopdf::StringFormat::Hexadecimal);
    let t = tx.trailer_mut();
    t.set("Info", new);
    t.set("ID", vec![id.clone(), id]);
    tx.require_rewrite();
    notes.dedup();
    Ok(notes)
}

fn descriptor<'a>(doc: &'a Document, d: &'a Dictionary) -> Option<&'a Dictionary> {
    let d = if get(doc, d, b"Subtype").as_name().is_ok_and(|s| s == b"Type0") { util::deref(doc, get(doc, d, b"DescendantFonts").as_array().ok()?.first()?).as_dict().ok()? } else { d };
    get(doc, d, b"FontDescriptor").as_dict().ok()
}

/// Ogni font deve essere dentro il file: quelli mancanti si incorporano dal sistema, a parità di larghezze.
/// Corrispondenza fra codici e lettere di un font a un byte.
fn unicode_map(f: &PdfFont) -> Stream {
    let rows: Vec<String> = f.text.iter().filter(|(_, t)| !t.chars().any(|c| matches!(c, '\0' | '\u{feff}' | '\u{fffe}' | '\u{fffd}'))).collect::<BTreeMap<_, _>>().into_iter().map(|(c, t)| format!("<{c:02X}> <{}>", t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())).collect();
    // blocchi di cento: il massimo ammesso dal formato
    let mut cm = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /TurboPDF def /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange\n");
    for part in rows.chunks(100) { cm += &format!("{} beginbfchar\n{}\nendbfchar\n", part.len(), part.join("\n")) }
    Stream::new(Dictionary::new(), (cm + "endcmap CMapName currentdict /CMap defineresource pop end end").into_bytes())
}

/// Font incorporati e lettere riconoscibili: senza, un lettore di schermo pronuncia suoni a caso. Ciò che non si può correggere si racconta, non ferma il lavoro.
pub fn readable_fonts(tx: &mut Tx) -> Vec<String> {
    let mut notes = Vec::new();
    // elenco facoltativo e spesso incompleto: sbagliato è peggio che assente
    let sets: Vec<ObjectId> = tx.doc().objects.iter().filter(|o| o.1.as_dict().is_ok_and(|d| d.has(b"CIDSet"))).map(|o| *o.0).collect();
    for id in sets { if let Ok(d) = tx.dict_mut(id) { d.remove(b"CIDSet"); } }
    if let Err(e) = fonts(tx, &mut notes) { notes.push(format!("{e:#}")) }
    let list: Vec<(ObjectId, PdfFont)> = tx.doc().objects.iter().filter_map(|(id, o)| {
        let d = o.as_dict().ok()?;
        if get(tx.doc(), d, b"Type").as_name().ok()? != b"Font" || d.has(b"ToUnicode") || !matches!(get(tx.doc(), d, b"Subtype").as_name().ok()?, b"Type1" | b"TrueType" | b"MMType1" | b"Type3") { return None }
        // una corrispondenza supposta farebbe leggere lettere sbagliate: meglio nessuna
        PdfFont::load(tx.doc(), d).ok().filter(|f| f.known && !f.text.is_empty()).map(|f| (*id, f))
    }).collect();
    for (id, f) in list {
        let m = tx.add(unicode_map(&f));
        if let Ok(d) = tx.dict_mut(id) { d.set("ToUnicode", m) }
    }
    notes
}

fn fonts(tx: &mut Tx, notes: &mut Vec<String>) -> Result<()> {
    let list: Vec<(ObjectId, Dictionary)> = tx.doc().objects.iter().filter_map(|(id, o)| { let d = o.as_dict().ok()?; (get(tx.doc(), d, b"Type").as_name().ok()? == b"Font" && !d.has(b"CIDSystemInfo")).then(|| (*id, d.clone())) }).collect();
    let mut changed = Vec::new();
    for (id, d) in list {
        let kind = get(tx.doc(), &d, b"Subtype").as_name().unwrap_or(b"").to_vec();
        if kind == b"Type3" || descriptor(tx.doc(), &d).is_some_and(|x| [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"].iter().any(|k| x.has(k))) {
            continue;
        }
        let name = String::from_utf8_lossy(get(tx.doc(), &d, b"BaseFont").as_name().unwrap_or(b"")).into_owned();
        if kind == b"Type0" {
            bail!("il font «{name}» non è incorporato e non si può sostituire con sicurezza");
        }
        let look = Look::from_pdf(&name);
        let family = match name.split_once('+').map_or(name.as_str(), |p| p.1) {
            n if n.starts_with("Helvetica") || n.starts_with("Arial") => "Arial",
            n if n.starts_with("Times") => "Times New Roman",
            n if n.starts_with("Courier") => "Courier New",
            n if n.starts_with("Symbol") => "Symbol",
            n if n.starts_with("ZapfDingbats") => bail!("il font ZapfDingbats non è incorporato e Windows non ne ha uno equivalente"),
            _ => look.family.as_str(),
        };
        let f = PdfFont::load(tx.doc(), &d)?;
        let Some(face) = find(&[family], look.bold, look.italic).filter(|i| crate::font::database().face(*i).is_some_and(|f| f.families.iter().any(|n| n.0.eq_ignore_ascii_case(family)))) else {
            bail!("il font «{name}» non è incorporato e non c'è su questo PC");
        };
        let (d2, desc) = with_face(face, |face, data, index| -> Result<_> {
            let k = 1000.0 / face.units_per_em() as f32;
            let mut widths = Vec::new();
            let mut map = subsetter::GlyphRemapper::new();
            let mut cmap: BTreeMap<u8, u16> = BTreeMap::new();
            for c in 32..=255u32 {
                let g = f.text.get(&c).and_then(|t| t.chars().next()).and_then(|ch| face.glyph_index(ch)).or_else(|| face.glyph_index(char::from_u32(0xF000 + c)?));
                widths.push(util::real(g.and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32 * k));
                if let Some(g) = g { cmap.insert(c as u8, map.remap(g.0)); }
            }
            let sub = subsetter::subset(data, index, &map).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            // il sottoinsieme perde la tabella dei caratteri: se ne scrive una dai codici ai glifi
            let file = with_symbol_cmap(&sub, &cmap)?;
            let b = face.global_bounding_box();
            let s = |v: i16| util::real(v as f32 * k);
            let ps = format!("TPARCH+{}", family.replace(' ', ""));
            let desc = dictionary! { "Type" => "FontDescriptor", "FontName" => ps.as_str(), "Flags" => 4, "ItalicAngle" => face.italic_angle(), "StemV" => 80, "Ascent" => s(face.ascender()), "Descent" => s(face.descender()), "CapHeight" => s(face.capital_height().unwrap_or(700)), "FontBBox" => vec![s(b.x_min), s(b.y_min), s(b.x_max), s(b.y_max)] };
            let n = dictionary! { "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => ps.as_str(), "FirstChar" => 32, "LastChar" => 255, "Widths" => widths };
            Ok((n, (desc, file)))
        }).context("font")??;
        let (mut d2, (mut desc, file)) = (d2, desc);
        let mut st = Stream::new(dictionary! { "Length1" => file.len() as i64 }, file);
        st.compress()?;
        desc.set("FontFile2", tx.add(st));
        d2.set("FontDescriptor", tx.add(desc));
        d2.set("ToUnicode", tx.add(unicode_map(&f)));
        tx.set(id, d2);
        changed.push(name);
    }
    if !changed.is_empty() {
        changed.sort();
        changed.dedup();
        notes.push(format!("Font incorporati dal sistema al posto di: {}.", changed.join(", ")));
        for p in tx.pages() { tx.touch(p) }
    }
    Ok(())
}

/// Aggiunge a un font TrueType una tabella `cmap` (3,0) dai codici 0xF000+c ai glifi.
fn with_symbol_cmap(font: &[u8], map: &BTreeMap<u8, u16>) -> Result<Vec<u8>> {
    let u16at = |i: usize| font.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]])).context("font troncato");
    let u32at = |i: usize| font.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])).context("font troncato");
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    for i in 0..u16at(4)? as usize {
        let e = 12 + 16 * i;
        let (tag, off, len) = (font.get(e..e + 4).context("font troncato")?, u32at(e + 8)? as usize, u32at(e + 12)? as usize);
        if tag != b"cmap" { tables.push((tag.try_into()?, font.get(off..off + len).context("font troncato")?.to_vec())) }
    }
    // formato 4 con un segmento per codice, più quello finale obbligatorio
    let n = map.len() as u16 + 1;
    let (mut end, mut start, mut delta) = (Vec::new(), Vec::new(), Vec::new());
    for (c, g) in map {
        let code = 0xF000 + *c as u16;
        end.extend(code.to_be_bytes());
        start.extend(code.to_be_bytes());
        delta.extend(g.wrapping_sub(code).to_be_bytes());
    }
    end.extend([0xFF, 0xFF]);
    start.extend([0xFF, 0xFF]);
    delta.extend([0, 1]);
    let log = 15 - n.leading_zeros() as u16;
    let range = 2u16 << log;
    let mut sub: Vec<u8> = [4u16, 16 + 8 * n, 0, 2 * n, range, log, 2 * n - range].iter().flat_map(|v| v.to_be_bytes()).collect();
    sub.extend(end);
    sub.extend([0, 0]);
    sub.extend(start);
    sub.extend(delta);
    sub.extend(vec![0; 2 * n as usize]);
    let mut cmap: Vec<u8> = [0u16, 1, 3, 0].iter().flat_map(|v| v.to_be_bytes()).collect();
    cmap.extend(12u32.to_be_bytes());
    cmap.extend(sub);
    tables.push((*b"cmap", cmap));
    tables.sort_by_key(|t| t.0);
    let k = tables.len() as u16;
    let log = 15 - k.leading_zeros() as u16;
    let mut out = font[..4].to_vec();
    out.extend([k, 16 << log, log, 16 * k - (16 << log)].iter().flat_map(|v| v.to_be_bytes()));
    let mut off = 12 + 16 * tables.len();
    let sum = |d: &[u8]| d.chunks(4).fold(0u32, |s, c| { let mut b = [0; 4]; b[..c.len()].copy_from_slice(c); s.wrapping_add(u32::from_be_bytes(b)) });
    for (t, d) in &tables {
        out.extend(t);
        out.extend(sum(d).to_be_bytes());
        out.extend((off as u32).to_be_bytes());
        out.extend((d.len() as u32).to_be_bytes());
        off += d.len().next_multiple_of(4);
    }
    for (_, d) in &tables {
        out.extend(d);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Ok(out)
}
