//! Prova D: cambia una parola toccando solo l'operatore di testo che la contiene.
//! Uso: retext <ingresso> <uscita> <pagina> <vecchia> <nuova> <font di riserva.ttf> [anteprima.pdf]
//!      retext --copertura <ingresso>
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, dictionary};

/// Operatore con gli intervalli di byte di operandi e operatore.
struct Op<'a> {
    name: &'a [u8],
    args: Vec<Range<usize>>,
    span: Range<usize>,
}

fn is_space(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// Fine del token che inizia in `i`.
fn token(s: &[u8], mut i: usize) -> usize {
    let start = i;
    match s[i] {
        b'(' => {
            let mut depth = 0;
            while i < s.len() {
                match s[i] {
                    b'\\' => i += 1,
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            return i + 1;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            s.len()
        }
        b'<' if s.get(i + 1) != Some(&b'<') => s[i..].iter().position(|c| *c == b'>').map_or(s.len(), |p| i + p + 1),
        b'[' | b'<' => {
            let dict = s[i] == b'<';
            i += 1 + dict as usize;
            while i < s.len() {
                match s[i] {
                    b']' if !dict => return i + 1,
                    b'>' if dict && s.get(i + 1) == Some(&b'>') => return i + 2,
                    c if is_space(c) => i += 1,
                    _ => i = token(s, i),
                }
            }
            s.len()
        }
        b'%' => s[i..].iter().position(|c| *c == b'\n' || *c == b'\r').map_or(s.len(), |p| i + p + 1),
        _ => {
            i += 1;
            while i < s.len() && !is_space(s[i]) && !is_delim(s[i]) {
                i += 1;
            }
            i.max(start + 1)
        }
    }
}

fn operators(s: &[u8]) -> Vec<Op<'_>> {
    let (mut out, mut args, mut i) = (Vec::new(), Vec::<Range<usize>>::new(), 0);
    while i < s.len() {
        if is_space(s[i]) {
            i += 1;
            continue;
        }
        let end = token(s, i).min(s.len());
        let t = &s[i..end];
        if t[0] == b'%' {
        } else if t[0].is_ascii_alphabetic() && !matches!(t, b"true" | b"false" | b"null") || matches!(t, b"'" | b"\"") {
            let start = args.first().map_or(i, |a| a.start);
            let mut stop = end;
            if t == b"ID" {
                // immagine in linea: si salta fino a EI isolato
                while stop + 3 < s.len() && !(is_space(s[stop]) && &s[stop + 1..stop + 3] == b"EI" && s.get(stop + 3).is_none_or(|c| is_space(*c))) {
                    stop += 1;
                }
                stop = (stop + 3).min(s.len());
            }
            out.push(Op { name: t, args: std::mem::take(&mut args), span: start..stop });
            i = stop;
            continue;
        } else {
            args.push(i..end);
        }
        i = end;
    }
    out
}

fn string_bytes(t: &[u8]) -> Vec<u8> {
    if t[0] == b'<' {
        let mut hex: Vec<u8> = t.iter().filter_map(|c| (*c as char).to_digit(16).map(|d| d as u8)).collect();
        if hex.len() % 2 == 1 {
            hex.push(0);
        }
        return hex.chunks(2).map(|h| h[0] << 4 | h[1]).collect();
    }
    let (mut out, mut i) = (Vec::new(), 1);
    while i + 1 < t.len() {
        if t[i] != b'\\' {
            out.push(t[i]);
            i += 1;
            continue;
        }
        i += 1;
        match t[i] {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'\r' => i += (t[i + 1] == b'\n') as usize,
            b'\n' => {}
            b'0'..=b'7' => {
                let mut v = 0u32;
                let mut n = 0;
                while n < 3 && (b'0'..=b'7').contains(&t[i]) {
                    v = v * 8 + (t[i] - b'0') as u32;
                    i += 1;
                    n += 1;
                }
                out.push(v as u8);
                continue;
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

#[derive(Clone)]
enum Item {
    Glyph(u32),
    Kern(f32),
}

struct Font {
    wide: bool,
    text: HashMap<u32, String>,
    width: HashMap<u32, f32>,
    default_width: f32,
}

impl Font {
    fn load(doc: &Document, d: &Dictionary) -> Result<Self> {
        let wide = d.get(b"Subtype").and_then(Object::as_name)? == b"Type0";
        let enc = d.get_font_encoding(doc)?;
        let mut text = HashMap::new();
        let mut width = HashMap::new();
        let mut default_width = 0.0;
        let codes = if wide { 0..=0xFFFFu32 } else { 0..=0xFF };
        for c in codes {
            let raw = if wide { vec![(c >> 8) as u8, c as u8] } else { vec![c as u8] };
            if let Ok(t) = Document::decode_text(&enc, &raw)
                && !t.is_empty() && !t.contains('\u{fffd}') && !t.chars().all(|c| c.is_control())
            {
                // le legature si confrontano come lettere separate
                text.insert(c, t.replace('ﬁ', "fi").replace('ﬂ', "fl").replace('ﬀ', "ff").replace('ﬃ', "ffi").replace('ﬄ', "ffl"));
            }
        }
        let deref = |o: &Object| -> Option<Object> { Some(doc.dereference(o).ok()?.1.clone()) };
        if wide {
            let desc = deref(d.get(b"DescendantFonts")?).context("DescendantFonts")?;
            let cid = deref(&desc.as_array()?[0]).context("CIDFont")?;
            let cid = cid.as_dict()?;
            default_width = cid.get(b"DW").and_then(Object::as_float).unwrap_or(1000.0);
            if let Some(Object::Array(w)) = cid.get(b"W").ok().and_then(deref) {
                let mut i = 0;
                while i + 1 < w.len() {
                    let first = w[i].as_i64()? as u32;
                    match deref(&w[i + 1]) {
                        Some(Object::Array(list)) => {
                            for (n, v) in list.iter().enumerate() {
                                width.insert(first + n as u32, v.as_float()?);
                            }
                            i += 2;
                        }
                        Some(last) if i + 2 < w.len() => {
                            for c in first..=last.as_i64()? as u32 {
                                width.insert(c, w[i + 2].as_float()?);
                            }
                            i += 3;
                        }
                        _ => break,
                    }
                }
            }
        } else if let Some(Object::Array(w)) = d.get(b"Widths").ok().and_then(deref) {
            let first = d.get(b"FirstChar").and_then(Object::as_i64).unwrap_or(0) as u32;
            for (n, v) in w.iter().enumerate() {
                if let Some(v) = deref(v) {
                    width.insert(first + n as u32, v.as_float()?);
                }
            }
        }
        Ok(Self { wide, text, width, default_width })
    }
    fn codes(&self, raw: &[u8]) -> Vec<u32> {
        if self.wide { raw.chunks_exact(2).map(|c| (c[0] as u32) << 8 | c[1] as u32).collect() } else { raw.iter().map(|c| *c as u32).collect() }
    }
    fn w(&self, c: u32) -> f32 {
        *self.width.get(&c).unwrap_or(&self.default_width)
    }
    fn hex(&self, items: &[Item]) -> String {
        let mut s = String::from("[");
        let mut open = false;
        for i in items {
            match i {
                Item::Glyph(c) => {
                    if !open {
                        s.push('<');
                    }
                    s += &if self.wide { format!("{c:04X}") } else { format!("{c:02X}") };
                    open = true;
                }
                Item::Kern(k) => {
                    if open {
                        s.push('>');
                    }
                    open = false;
                    s += &format!("{k} ");
                }
            }
        }
        if open {
            s.push('>');
        }
        s + "] TJ"
    }
}

fn items(font: &Font, s: &[u8], arg: &Range<usize>) -> Vec<Item> {
    let t = &s[arg.clone()];
    if t[0] != b'[' {
        return font.codes(&string_bytes(t)).into_iter().map(Item::Glyph).collect();
    }
    let (mut out, mut i) = (Vec::new(), 1);
    while i < t.len() - 1 {
        if is_space(t[i]) {
            i += 1;
            continue;
        }
        let e = token(t, i);
        if t[i] == b'(' || t[i] == b'<' {
            out.extend(font.codes(&string_bytes(&t[i..e])).into_iter().map(Item::Glyph));
        } else if let Some(k) = std::str::from_utf8(&t[i..e]).ok().and_then(|n| n.parse().ok()) {
            out.push(Item::Kern(k));
        }
        i = e;
    }
    out
}

/// Testo dell'operatore e, per ogni byte, l'indice dell'elemento da cui viene. Una spaziatura ampia vale uno spazio.
fn text_of(font: &Font, items: &[Item]) -> (String, Vec<usize>) {
    let (mut s, mut map) = (String::new(), Vec::new());
    for (i, it) in items.iter().enumerate() {
        let t = match it {
            Item::Glyph(c) => font.text.get(c).map_or("\u{fffd}", String::as_str),
            Item::Kern(k) if *k < -180.0 => " ",
            Item::Kern(_) => "",
        };
        s += t;
        map.resize(s.len(), i);
    }
    (s, map)
}

fn fonts_of(doc: &Document, page: ObjectId) -> Result<BTreeMap<Vec<u8>, Font>> {
    let mut out = BTreeMap::new();
    for (n, d) in doc.get_page_fonts(page)? {
        match Font::load(doc, d) {
            Ok(f) => drop(out.insert(n, f)),
            Err(e) => eprintln!("font {}: {e:#}", String::from_utf8_lossy(&n)),
        }
    }
    Ok(out)
}

struct Shown {
    font: Vec<u8>,
    size: String,
    items: Vec<Item>,
    span: Range<usize>,
    simple: bool,
}

fn shown(s: &[u8], fonts: &BTreeMap<Vec<u8>, Font>) -> Vec<Shown> {
    let mut cur: Option<(Vec<u8>, String)> = None;
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for op in operators(s) {
        match op.name {
            b"q" => stack.push(cur.clone()),
            b"Q" => cur = stack.pop().unwrap_or(None),
            b"Tf" if op.args.len() == 2 => cur = Some((s[op.args[0].start + 1..op.args[0].end].to_vec(), String::from_utf8_lossy(&s[op.args[1].clone()]).into())),
            b"Tj" | b"TJ" | b"'" | b"\"" => {
                if let (Some((name, size)), Some(arg)) = (&cur, op.args.last())
                    && let Some(f) = fonts.get(name)
                {
                    out.push(Shown { font: name.clone(), size: size.clone(), items: items(f, s, arg), span: op.span, simple: op.name[0] == b'T' });
                }
            }
            _ => {}
        }
    }
    out
}

/// Copia ciò che la pagina raggiunge in un documento nuovo: serve per l'anteprima.
fn mini(doc: &Document, page: ObjectId) -> Result<Document> {
    let mut out = Document::with_version("1.7");
    let mut dict = doc.get_dictionary(page)?.clone();
    for key in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
        let mut at = dict.clone();
        while !dict.has(key) {
            if let Ok(v) = at.get(key) {
                dict.set(key, v.clone());
                break;
            }
            let Ok(parent) = at.get(b"Parent").and_then(Object::as_reference).and_then(|p| doc.get_dictionary(p)) else { break };
            at = parent.clone();
        }
    }
    for k in [b"Parent".as_slice(), b"Annots", b"StructParents", b"B"] {
        dict.remove(k);
    }
    fn walk(o: &Object, f: &mut dyn FnMut(ObjectId)) {
        match o {
            Object::Reference(r) => f(*r),
            Object::Array(a) => a.iter().for_each(|o| walk(o, f)),
            Object::Dictionary(d) => d.iter().for_each(|(_, o)| walk(o, f)),
            Object::Stream(s) => s.dict.iter().for_each(|(_, o)| walk(o, f)),
            _ => {}
        }
    }
    let mut todo = Vec::new();
    walk(&Object::Dictionary(dict.clone()), &mut |r| todo.push(r));
    while let Some(id) = todo.pop() {
        if out.objects.contains_key(&id) {
            continue;
        }
        if let Ok(o) = doc.get_object(id) {
            walk(o, &mut |r| todo.push(r));
            out.objects.insert(id, o.clone());
        }
    }
    out.max_id = doc.max_id;
    let pages = out.new_object_id();
    dict.set("Parent", pages);
    let p = out.add_object(dict);
    out.objects.insert(pages, dictionary! { "Type" => "Pages", "Kids" => vec![p.into()], "Count" => 1 }.into());
    let root = out.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    out.trailer.set("Root", root);
    Ok(out)
}

/// Sottoinsieme di un font di sistema, con ToUnicode. Restituisce font, glifi e larghezze in millesimi.
fn embed(new: &mut Document, data: &[u8], word: &str) -> Result<(ObjectId, Vec<u16>, f32)> {
    let face = ttf_parser::Face::parse(data, 0)?;
    let k = 1000.0 / face.units_per_em() as f32;
    let mut map = subsetter::GlyphRemapper::new();
    let (mut gids, mut widths, mut bf, mut total) = (Vec::new(), BTreeMap::new(), BTreeMap::new(), 0.0);
    for c in word.chars() {
        let g = face.glyph_index(c).with_context(|| format!("il font di riserva non ha '{c}'"))?;
        let w = face.glyph_hor_advance(g).unwrap_or(0) as f32 * k;
        let n = map.remap(g.0);
        gids.push(n);
        widths.insert(n, w);
        bf.insert(n, c);
        total += w;
    }
    let sub = subsetter::subset(data, 0, &map).map_err(|e| anyhow::anyhow!("sottoinsieme: {e:?}"))?;
    let len = sub.len() as i64;
    let file = new.add_object(Stream::new(dictionary! { "Length1" => len }, sub));
    let b = face.global_bounding_box();
    let desc = new.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "TURBOP+Riserva", "Flags" => 4, "ItalicAngle" => 0, "StemV" => 80,
        "FontBBox" => vec![(b.x_min as f32 * k).into(), (b.y_min as f32 * k).into(), (b.x_max as f32 * k).into(), (b.y_max as f32 * k).into()],
        "Ascent" => face.ascender() as f32 * k, "Descent" => face.descender() as f32 * k, "CapHeight" => 700, "FontFile2" => file,
    });
    let w: Vec<Object> = widths.iter().flat_map(|(g, w)| [(*g as i64).into(), Object::Array(vec![(*w).into()])]).collect();
    let cid = new.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "TURBOP+Riserva", "CIDToGIDMap" => "Identity", "FontDescriptor" => desc, "W" => w,
        "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
    });
    let mut cmap = format!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /TurboPDF def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n{} beginbfchar\n", bf.len());
    for (g, c) in &bf {
        cmap += &format!("<{g:04X}> <{}>\n", c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("{u:04X}")).collect::<String>());
    }
    cmap += "endbfchar endcmap CMapName currentdict /CMap defineresource pop end end";
    let tu = new.add_object(Stream::new(Dictionary::new(), cmap.into_bytes()));
    let font = new.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TURBOP+Riserva", "Encoding" => "Identity-H", "DescendantFonts" => vec![cid.into()], "ToUnicode" => tu,
    });
    Ok((font, gids, total))
}

fn coverage(path: &str) -> Result<()> {
    let doc = Document::load(path)?;
    let ids: Vec<_> = doc.page_iter().collect();
    let step = (ids.len() / 40).max(1);
    let (mut words, mut unknown, mut glyphs, mut identical, mut ops) = (0, 0, 0, 0, 0);
    for id in ids.iter().step_by(step) {
        let s = doc.get_page_content(*id);
        let fonts = fonts_of(&doc, *id)?;
        ops += operators(&s).len();
        // ricomporre gli intervalli deve ridare lo stesso flusso
        identical += operators(&s).windows(2).all(|w| w[0].span.end <= w[1].span.start) as usize;
        for sh in shown(&s, &fonts) {
            let f = &fonts[&sh.font];
            let (t, _) = text_of(f, &sh.items);
            words += t.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 3).count();
            glyphs += sh.items.iter().filter(|i| matches!(i, Item::Glyph(_))).count();
            unknown += t.matches('\u{fffd}').count();
        }
    }
    println!("{path}: pagine_campione={} ordinate={identical} operatori={ops} glifi={glyphs} senza_unicode={unknown} parole_in_un_operatore={words}", ids.iter().step_by(step).count());
    Ok(())
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "--copertura" {
        return coverage(&a[2]);
    }
    let bytes = std::fs::read(&a[1])?;
    let doc = Document::load_mem(&bytes)?;
    let page = doc.page_iter().nth(a[3].parse::<usize>()? - 1).context("pagina")?;
    let (old, new_word) = (&a[4], &a[5]);
    let t = Instant::now();
    let fonts = fonts_of(&doc, page)?;
    let content = doc.get_page_content(page);
    let all = shown(&content, &fonts);
    let (sh, at) = all.iter().filter(|s| s.simple)
        .find_map(|s| text_of(&fonts[&s.font], &s.items).0.find(old.as_str()).map(|p| (s, p)))
        .with_context(|| format!("'{old}' non è dentro un solo operatore"))?;
    let font = &fonts[&sh.font];
    let (_, map) = text_of(font, &sh.items);
    let (from, to) = (map[at], map[at + old.len() - 1] + 1);
    let adv = |v: &[Item]| v.iter().map(|i| match i { Item::Glyph(c) => font.w(*c), Item::Kern(k) => -k }).sum::<f32>();
    let old_w = adv(&sh.items[from..to]);

    // Un glifo è disponibile di sicuro solo se il documento lo usa già con questo font.
    let target = doc.get_page_fonts(page)?[&sh.font] as *const Dictionary;
    let mut used = BTreeSet::new();
    for p in doc.page_iter() {
        let names: Vec<_> = doc.get_page_fonts(p)?.into_iter().filter(|(_, d)| std::ptr::eq(*d, target)).map(|(n, _)| n).collect();
        if names.is_empty() {
            continue;
        }
        let one: BTreeMap<_, _> = names.iter().map(|n| (n.clone(), Font { wide: font.wide, text: HashMap::new(), width: HashMap::new(), default_width: 0.0 })).collect();
        for s in shown(&doc.get_page_content(p), &one) {
            used.extend(s.items.iter().filter_map(|i| match i { Item::Glyph(c) => Some(*c), _ => None }));
        }
    }
    let by_char: HashMap<&str, u32> = used.iter().filter_map(|c| Some((font.text.get(c)?.as_str(), *c))).collect();
    let codes: Vec<Option<u32>> = new_word.chars().map(|c| by_char.get(c.encode_utf8(&mut [0; 4]) as &str).copied()).collect();
    let missing: String = new_word.chars().zip(&codes).filter(|(_, c)| c.is_none()).map(|(c, _)| c).collect();

    let mut inc = IncrementalDocument::create_from(bytes, doc.clone());
    let (before, after) = (&sh.items[..from], &sh.items[to..]);
    let (patch, new_w, how) = if missing.is_empty() {
        let word: Vec<Item> = codes.into_iter().map(|c| Item::Glyph(c.unwrap())).collect();
        let w = adv(&word);
        let mut v = before.to_vec();
        v.extend(word);
        // il resto della riga non si sposta
        v.push(Item::Kern(w - old_w));
        v.extend_from_slice(after);
        (font.hex(&v), w, "stesso font".to_string())
    } else {
        let (id, gids, w) = embed(&mut inc.new_document, &std::fs::read(&a[6])?, new_word)?;
        let res = inc.get_or_create_resources(page)?.as_dict_mut()?;
        let name = "TurboPDFRiserva";
        match res.get(b"Font").cloned() {
            Ok(Object::Reference(r)) => {
                inc.opt_clone_object_to_new_document(r)?;
                inc.new_document.get_object_mut(r)?.as_dict_mut()?.set(name, id);
            }
            Ok(Object::Dictionary(mut d)) => {
                d.set(name, id);
                res.set("Font", d);
            }
            _ => bail!("la pagina non ha risorse font"),
        }
        let hex: String = gids.iter().map(|g| format!("{g:04X}")).collect();
        let mut rest = vec![Item::Kern(w - old_w)];
        rest.extend_from_slice(after);
        let orig = String::from_utf8_lossy(&sh.font);
        (format!("{} /{name} {} Tf <{hex}> Tj /{orig} {} Tf {}", font.hex(before), sh.size, sh.size, font.hex(&rest)), w, format!("font di riserva, mancava '{missing}'"))
    };
    let mut out = content[..sh.span.start].to_vec();
    out.extend(patch.bytes());
    out.extend(&content[sh.span.end..]);
    let same = content.len() - sh.span.len();
    let mut stream = Stream::new(Dictionary::new(), out);
    stream.compress()?;
    let sid = inc.new_document.add_object(stream);
    inc.opt_clone_object_to_new_document(page)?;
    inc.new_document.get_object_mut(page)?.as_dict_mut()?.set("Contents", sid);
    let edited = t.elapsed();
    inc.save(&a[2])?;
    println!("'{old}' -> '{new_word}': {how}; larghezza {old_w:.0} -> {new_w:.0}; byte del flusso intatti {same}/{}; modifica {edited:?}", content.len());
    if let Some(p) = a.get(7) {
        let mut full = doc;
        full.objects.extend(inc.new_document.objects.clone());
        full.max_id = inc.new_document.max_id;
        let t = Instant::now();
        let mut m = mini(&full, page)?;
        m.save(p)?;
        println!("  anteprima: {} KB in {:?}", std::fs::metadata(p)?.len() >> 10, t.elapsed());
    }
    Ok(())
}
