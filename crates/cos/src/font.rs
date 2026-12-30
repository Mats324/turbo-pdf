//! Font: lettura di quelli del documento, incorporazione di quelli del sistema.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use anyhow::{Context, Result, bail};
use fontdb::{Database, Family, Query, Style, Weight};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::editor::Tx;
use crate::util::{deref, get};

/// Font di un documento: da codici a testo e larghezze.
#[derive(Clone, Debug, Default)]
pub struct PdfFont {
    /// Le lettere vengono da una codifica dichiarata, non supposta.
    pub known: bool,
    pub wide: bool,
    pub text: HashMap<u32, String>,
    pub width: HashMap<u32, f32>,
    pub default_width: f32,
    pub name: String,
}

pub fn unligature(t: &str) -> String {
    t.replace('ﬁ', "fi").replace('ﬂ', "fl").replace('ﬀ', "ff").replace('ﬃ', "ffi").replace('ﬄ', "ffl")
}

/// Significato dei nomi di glifo più comuni fuori dall'alfabeto latino di base.
/// Codifica scritta in chiaro all'inizio di un font Type 1: `dup 102 /braceleft put`. `None` se usa quella standard.
fn built_in(data: &[u8]) -> Option<Vec<(u32, String)>> {
    let head = &data[..data.windows(5).position(|w| w == b"eexec").unwrap_or(data.len().min(20_000))];
    let s = String::from_utf8_lossy(head);
    let s = &s[s.find("/Encoding")?..];
    let mut it = s.split_whitespace().peekable();
    let mut out = Vec::new();
    while let Some(t) = it.next() {
        if t == "dup" && let Some(c) = it.next().and_then(|c| c.parse().ok()) && let Some(n) = it.next().and_then(|n| n.strip_prefix('/')) { out.push((c, n.to_string())) }
        if t == "def" && !out.is_empty() { break }
    }
    (!out.is_empty()).then_some(out)
}

fn glyph_name(n: &str) -> Option<String> {
    if let Some(h) = n.strip_prefix("uni").filter(|h| h.len() >= 4).and_then(|h| h.get(..4)).or(n.strip_prefix('u').filter(|h| (4..=6).contains(&h.len()))) {
        return char::from_u32(u32::from_str_radix(h, 16).ok()?).map(Into::into);
    }
    let base = n.split('.').next().unwrap_or(n);
    let mut c = base.chars();
    if let (Some(one), None) = (c.next(), c.next()) {
        return Some(one.into());
    }
    const NAMES: &str = "space= exclam=! quotedbl=\" numbersign=# dollar=$ percent=% ampersand=& quotesingle=' parenleft=( parenright=) asterisk=* plus=+ comma=, hyphen=- period=. slash=/ zero=0 one=1 two=2 three=3 four=4 five=5 six=6 seven=7 eight=8 nine=9 colon=: semicolon=; less=< equal== greater=> question=? at=@ bracketleft=[ backslash=\\ bracketright=] asciicircum=^ underscore=_ grave=` braceleft={ bar=| braceright=} asciitilde=~ dieresis=¨ acute=´ circumflex=ˆ tilde=˜ macron=¯ breve=˘ caron=ˇ cedilla=¸ ring=˚ dotaccent=˙ hungarumlaut=˝ germandbls=ß section=§ paragraph=¶ copyright=© registered=® trademark=™ degree=° cent=¢ sterling=£ yen=¥ guillemotleft=« guillemotright=» exclamdown=¡ questiondown=¿ ae=æ AE=Æ oe=œ OE=Œ oslash=ø Oslash=Ø lslash=ł Lslash=Ł \
        Gamma=Γ Delta=Δ Theta=Θ Lambda=Λ Xi=Ξ Pi=Π Sigma=Σ Upsilon=Υ Phi=Φ Psi=Ψ Omega=Ω zeta=ζ eta=η iota=ι kappa=κ nu=ν xi=ξ rho=ρ tau=τ upsilon=υ chi=χ psi=ψ epsilon1=ϵ theta1=ϑ pi1=ϖ rho1=ϱ sigma1=ς phi1=φ partialdiff=∂ \
        summation=∑ product=∏ coproduct=∐ integral=∫ contintegral=∮ union=∪ intersection=∩ radical=√ infinity=∞ element=∈ owner=∋ existential=∃ universal=∀ logicalnot=¬ emptyset=∅ negationslash≠ similar=∼ similarequal=≃ approxequal=≈ equivalence=≡ proportional=∝ propersubset=⊂ propersuperset=⊃ reflexsubset=⊆ reflexsuperset=⊇ lessmuch=≪ greatermuch=≫ precedes=≺ follows=≻ logicaland=∧ logicalor=∨ circleplus=⊕ circleminus=⊖ circlemultiply=⊗ circledivide=⊘ circledot=⊙ circlecopyrt=◯ openbullet=◦ divide=÷ minusplus=∓ arrowup=↑ arrowdown=↓ arrowboth=↔ arrowdblright=⇒ arrowdblleft=⇐ arrowdblboth=⇔ mapsto=↦ prime=′ gradient=∇ perpendicular=⊥ turnstileleft=⊢ turnstileright=⊣ bardbl=∥ angbracketleft=⟨ angbracketright=⟩ floorleft=⌊ floorright=⌋ ceilingleft=⌈ ceilingright=⌉ star=⋆ diamondmath=⋄ square=□ check=✓ lscript=ℓ weierstrass=℘ aleph=ℵ Rfractur=ℜ Ifractur=ℑ vector=⃗ slashbig=/ backslashbig=\\";
    // le varianti grandi di TeX sono la stessa lettera
    let plain = ["bigg", "Bigg", "big", "Big", "display", "text"].iter().find_map(|x| base.strip_suffix(x)).filter(|p| p.len() > 2).unwrap_or(base);
    let plain = ["tp", "bt", "ex", "mid", "vertex"].iter().find_map(|x| plain.strip_suffix(x)).filter(|p| p.starts_with("paren") || p.starts_with("brac")).unwrap_or(plain);
    if base == "space" { return Some(" ".into()) }
    if let Some(t) = NAMES.split_whitespace().skip(1).find_map(|p| p.split_once('=').filter(|p| p.0 == plain)) { return Some(t.1.into()) }
    // lettera con accento: «eacute», «Udieresis»
    for (tail, mark) in [("acute", '\u{301}'), ("grave", '\u{300}'), ("circumflex", '\u{302}'), ("dieresis", '\u{308}'), ("tilde", '\u{303}'), ("ring", '\u{30a}'), ("caron", '\u{30c}'), ("cedilla", '\u{327}'), ("macron", '\u{304}'), ("breve", '\u{306}'), ("ogonek", '\u{328}'), ("dotaccent", '\u{307}'), ("hungarumlaut", '\u{30b}')] {
        if let Some(l) = base.strip_suffix(tail) && l.len() == 1 { return Some(format!("{l}{mark}")) }
    }
    Some(match base {
        "fi" | "f_i" => "fi", "fl" | "f_l" => "fl", "ff" | "f_f" => "ff", "ffi" | "f_f_i" => "ffi", "ffl" | "f_f_l" => "ffl",
        "bullet" => "•", "periodcentered" => "·", "endash" => "–", "emdash" => "—", "minus" => "−", "quoteleft" => "‘", "quoteright" => "’", "quotedblleft" => "“", "quotedblright" => "”",
        "dotlessi" => "ı", "ellipsis" => "…", "dagger" => "†", "daggerdbl" => "‡", "asteriskmath" => "∗", "multiply" => "×", "plusminus" => "±", "arrowright" => "→", "arrowleft" => "←", "lessequal" => "≤", "greaterequal" => "≥",
        "alpha" => "α", "beta" => "β", "gamma" => "γ", "delta" => "δ", "epsilon" => "ε", "lambda" => "λ", "mu" => "μ", "pi" => "π", "sigma" => "σ", "theta" => "θ", "phi" => "φ", "omega" => "ω", "Euro" => "€", "nbspace" => " ",
        _ => return None,
    }.into())
}

impl PdfFont {
    pub fn load(doc: &Document, d: &Dictionary) -> Result<Self> {
        let wide = get(doc, d, b"Subtype").as_name()? == b"Type0";
        let enc = d.get_font_encoding(doc)?;
        let mut f = Self { wide, name: String::from_utf8_lossy(get(doc, d, b"BaseFont").as_name().unwrap_or(b"")).into_owned(), ..Self::default() };
        for c in if wide { 0..=0xFFFFu32 } else { 0..=0xFF } {
            let raw = if wide { vec![(c >> 8) as u8, c as u8] } else { vec![c as u8] };
            if let Ok(t) = Document::decode_text(&enc, &raw) && !t.is_empty() && !t.contains('\u{fffd}') && !t.chars().all(char::is_control) {
                f.text.insert(c, unligature(&t));
            }
        }
        let own = !wide && matches!(get(doc, d, b"Encoding"), Object::Null) || get(doc, d, b"Encoding").as_dict().is_ok_and(|e| !e.has(b"BaseEncoding"));
        if own && !wide && !d.has(b"ToUnicode") && let Some(data) = get(doc, d, b"FontDescriptor").as_dict().ok().and_then(|x| get(doc, x, b"FontFile").as_stream().ok()).map(|s| s.decompressed_content_with_limit(crate::util::MOST).unwrap_or_else(|_| s.content.clone())) {
            // senza una codifica dichiarata vale quella scritta nel font: supporre la standard darebbe lettere sbagliate
            if let Some(names) = built_in(&data) {
                f.text = names.iter().filter_map(|(c, n)| Some((*c, glyph_name(n)?))).collect();
                f.known = true;
            }
        }
        f.known |= !matches!(get(doc, d, b"Encoding"), Object::Null) || get(doc, d, b"FontDescriptor").as_dict().map_or(true, |x| ![b"FontFile".as_slice(), b"FontFile2", b"FontFile3"].iter().any(|k| x.has(k)));
        if !wide && let Ok(e) = get(doc, d, b"Encoding").as_dict() && let Ok(diff) = get(doc, e, b"Differences").as_array() {
            // nomi di glifo che la decodifica generale non conosce
            let mut code = 0u32;
            for o in diff {
                match deref(doc, o) {
                    Object::Integer(i) => code = *i as u32,
                    Object::Name(n) => {
                        if (own || !f.text.contains_key(&code)) && let Some(t) = glyph_name(&String::from_utf8_lossy(n)) {
                            f.text.insert(code, t);
                        }
                        code += 1;
                    }
                    _ => {}
                }
            }
        }
        if wide {
            let cid = get(doc, d, b"DescendantFonts").as_array()?.first().context("font senza discendente")?;
            let cid = deref(doc, cid).as_dict()?;
            f.default_width = get(doc, cid, b"DW").as_float().unwrap_or(1000.0);
            let empty = Vec::new();
            let w = get(doc, cid, b"W").as_array().unwrap_or(&empty);
            let num = |i: usize| w.get(i).and_then(|o| deref(doc, o).as_float().ok());
            let mut i = 0;
            while i + 1 < w.len() {
                let Some(first) = num(i) else { break };
                if let Ok(list) = deref(doc, &w[i + 1]).as_array() {
                    for (k, v) in list.iter().enumerate() {
                        f.width.insert(first as u32 + k as u32, deref(doc, v).as_float().unwrap_or(0.0));
                    }
                    i += 2;
                } else if let (Some(last), Some(v)) = (num(i + 1), num(i + 2)) {
                    for c in first as u32..=(last as u32).min(0xFFFF) {
                        f.width.insert(c, v);
                    }
                    i += 3;
                } else {
                    break;
                }
            }
        } else if let Ok(w) = get(doc, d, b"Widths").as_array() {
            let first = get(doc, d, b"FirstChar").as_i64().unwrap_or(0) as u32;
            for (k, v) in w.iter().enumerate() {
                f.width.insert(first + k as u32, deref(doc, v).as_float().unwrap_or(0.0));
            }
        } else {
            // i 14 font standard non dichiarano le larghezze
            f.default_width = if f.name.contains("Courier") { 600.0 } else { 0.0 };
            if f.default_width == 0.0 {
                let (bold, italic) = (f.name.contains("Bold"), f.name.contains("Italic") || f.name.contains("Oblique"));
                let families: &[&str] = if f.name.contains("Times") { &["Times New Roman"] } else { &["Arial"] };
                if let Some(id) = find(families, bold, italic) {
                    with_face(id, |face, _, _| {
                        let k = 1000.0 / face.units_per_em() as f32;
                        for (c, t) in &f.text {
                            if let Some(a) = t.chars().next().and_then(|c| face.glyph_index(c)).and_then(|g| face.glyph_hor_advance(g)) {
                                f.width.insert(*c, a as f32 * k);
                            }
                        }
                    });
                }
            }
        }
        Ok(f)
    }
    pub fn codes(&self, raw: &[u8]) -> Vec<u32> {
        if self.wide { raw.chunks_exact(2).map(|c| (c[0] as u32) << 8 | c[1] as u32).collect() } else { raw.iter().map(|c| *c as u32).collect() }
    }
    pub fn w(&self, c: u32) -> f32 {
        *self.width.get(&c).unwrap_or(&self.default_width)
    }
    pub fn hex(&self, c: u32) -> String {
        if self.wide { format!("{c:04X}") } else { format!("{c:02X}") }
    }
}

pub fn database() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

pub fn find(families: &[&str], bold: bool, italic: bool) -> Option<fontdb::ID> {
    let families: Vec<Family> = families.iter().map(|f| Family::Name(f)).collect();
    database().query(&Query { families: &families, weight: if bold { Weight::BOLD } else { Weight::NORMAL }, style: if italic { Style::Italic } else { Style::Normal }, ..Query::default() })
}

pub fn with_face<T>(id: fontdb::ID, f: impl FnOnce(&ttf_parser::Face, &[u8], u32) -> T) -> Option<T> {
    database().with_face_data(id, |data, index| ttf_parser::Face::parse(data, index).ok().map(|face| f(&face, data, index)))?
}

/// Aspetto richiesto; la famiglia può non esistere sul PC.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub serif: bool,
    pub mono: bool,
}

impl Look {
    pub fn sans() -> Self {
        Self::default()
    }
    /// Ricava famiglia e stile dal nome che il font ha nel PDF, per esempio `ABCDEF+TimesNewRomanPS-BoldMT`.
    pub fn from_pdf(name: &str) -> Self {
        let n = name.split_once('+').map_or(name, |p| p.1);
        let low = n.to_lowercase();
        let base = n.split(['-', ',']).next().unwrap_or(n).trim_end_matches("MT").trim_end_matches("PS");
        // "TimesNewRoman" diventa "Times New Roman"
        let mut family = String::new();
        let cs: Vec<char> = base.chars().collect();
        for (i, c) in cs.iter().enumerate() {
            if i > 0 && c.is_uppercase() && cs[i - 1].is_lowercase() {
                family.push(' ');
            }
            family.push(*c);
        }
        Self {
            family,
            bold: ["bold", "medi", "black", "heavy", "demi", "blk", "-bd"].iter().any(|k| low.contains(k)),
            italic: ["ital", "obli", "slant"].iter().any(|k| low.contains(k)),
            serif: ["times", "roman", "nimbusrom", "serif", "georgia", "garamond", "cambria", "cmr", "sfrm", "sftt", "book", "minion", "palat"].iter().any(|k| low.contains(k)) && !low.contains("sans"),
            mono: ["courier", "mono", "consol", "cmtt", "code"].iter().any(|k| low.contains(k)),
        }
    }
    fn candidates(&self) -> Vec<&str> {
        let mut v = Vec::new();
        if !self.family.is_empty() {
            v.push(self.family.as_str());
        }
        v.extend(if self.mono { ["Consolas", "Courier New"] } else if self.serif { ["Times New Roman", "Cambria"] } else { ["Arial", "Segoe UI"] });
        v.extend(["Segoe UI", "Arial", "Segoe UI Symbol", "Nirmala UI", "Yu Gothic", "Malgun Gothic", "Microsoft YaHei", "SimSun"]);
        v
    }
}

struct Part {
    res: String,
    id: ObjectId,
    glyphs: HashMap<char, (u16, f32)>,
}

/// Uno o più font incorporati che insieme coprono un testo.
pub struct Typeset {
    parts: Vec<Part>,
    pub ascent: f32,
    pub descent: f32,
}

impl Typeset {
    /// `prefix` distingue i nomi delle risorse nella pagina.
    pub fn new(tx: &mut Tx, look: &Look, text: &str, prefix: &str) -> Result<Self> {
        let mut need: BTreeSet<char> = text.chars().filter(|c| !c.is_control()).collect();
        need.insert(' ');
        let mut out = Self { parts: Vec::new(), ascent: 0.0, descent: 0.0 };
        for fam in look.candidates() {
            if need.is_empty() {
                break;
            }
            let Some(id) = find(&[fam], look.bold, look.italic) else { continue };
            // fontdb può proporre una famiglia diversa: si accetta solo quella chiesta
            if !database().face(id).is_some_and(|f| f.families.iter().any(|n| n.0.eq_ignore_ascii_case(fam))) {
                continue;
            }
            let made = with_face(id, |face, data, index| -> Result<Option<(Part, f32, f32)>> {
                let have: Vec<char> = need.iter().copied().filter(|c| face.glyph_index(*c).is_some()).collect();
                // solo contorni TrueType, e solo se la licenza del font ammette di incorporarlo
                if have.is_empty() || face.tables().glyf.is_none() || face.permissions() == Some(ttf_parser::Permissions::Restricted) {
                    return Ok(None);
                }
                let (font, glyphs) = embed(tx, face, data, index, &have)?;
                for c in &have {
                    need.remove(c);
                }
                let k = 1.0 / face.units_per_em() as f32;
                Ok(Some((Part { res: String::new(), id: font, glyphs }, face.ascender() as f32 * k, face.descender() as f32 * k)))
            });
            if let Some(Some((mut p, a, d))) = made.transpose()? {
                p.res = format!("{prefix}{}", out.parts.len());
                if out.parts.is_empty() {
                    (out.ascent, out.descent) = (a, d);
                }
                out.parts.push(p);
            }
        }
        if out.parts.is_empty() {
            bail!("nessun font del sistema può scrivere questo testo");
        }
        if let Some(c) = need.iter().find(|c| !c.is_whitespace()) {
            bail!("nessun font del sistema contiene il carattere «{c}»");
        }
        Ok(out)
    }
    /// Risorse da mettere sotto `/Font`.
    pub fn resources(&self) -> Dictionary {
        let mut d = Dictionary::new();
        for p in &self.parts {
            d.set(p.res.as_bytes().to_vec(), p.id);
        }
        d
    }
    /// Larghezza per corpo 1.
    pub fn width(&self, s: &str) -> f32 {
        s.chars().filter_map(|c| self.parts.iter().find_map(|p| p.glyphs.get(&c))).map(|g| g.1 / 1000.0).sum()
    }
    /// Operatori che scrivono una riga, compresi i cambi di font.
    pub fn show(&self, s: &str, size: f32) -> String {
        let mut out = String::new();
        let mut cur = usize::MAX;
        for c in s.chars() {
            let Some((i, g)) = self.parts.iter().enumerate().find_map(|(i, p)| p.glyphs.get(&c).map(|g| (i, g.0))) else { continue };
            if i != cur {
                if cur != usize::MAX {
                    out += "> Tj ";
                }
                out += &format!("/{} {} Tf <", self.parts[i].res, crate::util::n(size));
                cur = i;
            }
            out += &format!("{g:04X}");
        }
        if cur != usize::MAX {
            out += "> Tj";
        }
        out
    }
    /// Spezza un testo in righe non più larghe di `max` punti.
    pub fn wrap(&self, text: &str, size: f32, max: f32) -> Vec<String> {
        let mut out = Vec::new();
        for par in text.replace("\r\n", "\n").split('\n') {
            let mut line = String::new();
            for word in par.split(' ') {
                let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if self.width(&next) * size <= max || line.is_empty() {
                    line = next;
                } else {
                    out.push(std::mem::replace(&mut line, word.to_string()));
                }
                // parola più larga dello spazio: si spezza dove serve
                while self.width(&line) * size > max && line.chars().count() > 1 {
                    let mut cut = line.len();
                    while self.width(&line[..cut]) * size > max && line[..cut].chars().count() > 1 {
                        cut = line[..cut].char_indices().last().unwrap().0;
                    }
                    let rest = line.split_off(cut);
                    out.push(std::mem::replace(&mut line, rest));
                }
            }
            out.push(line);
        }
        out
    }
}

fn embed(tx: &mut Tx, face: &ttf_parser::Face, data: &[u8], index: u32, chars: &[char]) -> Result<(ObjectId, HashMap<char, (u16, f32)>)> {
    let k = 1000.0 / face.units_per_em() as f32;
    let mut map = subsetter::GlyphRemapper::new();
    let (mut glyphs, mut widths, mut uni) = (HashMap::new(), BTreeMap::new(), BTreeMap::new());
    for c in chars {
        let g = face.glyph_index(*c).context("glifo")?;
        let (id, w) = (map.remap(g.0), face.glyph_hor_advance(g).unwrap_or(0) as f32 * k);
        glyphs.insert(*c, (id, w));
        widths.insert(id, w);
        uni.insert(id, *c);
    }
    let sub = subsetter::subset(data, index, &map).map_err(|e| anyhow::anyhow!("font non riducibile: {e:?}"))?;
    let name = face.names().into_iter().find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode()).and_then(|n| n.to_string()).unwrap_or_else(|| "Font".into());
    // etichetta di sei maiuscole, diversa per ogni sottoinsieme
    let mut h = chars.iter().fold(17u32, |h, c| h.wrapping_mul(31).wrapping_add(*c as u32));
    let tag: String = (0..6).map(|_| { let c = (b'A' + (h % 26) as u8) as char; h /= 26; c }).collect();
    let name = format!("{tag}+{}", name.replace(' ', ""));
    let mut file = Stream::new(dictionary! { "Length1" => sub.len() as i64 }, sub);
    file.compress()?;
    let file = tx.add(file);
    let b = face.global_bounding_box();
    let s = |v: i16| crate::util::real(v as f32 * k);
    let desc = tx.add(dictionary! {
        "Type" => "FontDescriptor", "FontName" => name.as_str(), "Flags" => if face.is_italic() { 68 } else { 4 },
        "ItalicAngle" => face.italic_angle(), "StemV" => if face.is_bold() { 140 } else { 80 },
        "FontBBox" => vec![s(b.x_min), s(b.y_min), s(b.x_max), s(b.y_max)],
        "Ascent" => s(face.ascender()), "Descent" => s(face.descender()), "CapHeight" => s(face.capital_height().unwrap_or(face.ascender())), "FontFile2" => file,
    });
    let w: Vec<Object> = widths.iter().flat_map(|(g, w)| [(*g as i64).into(), Object::Array(vec![(*w).into()])]).collect();
    let cid = tx.add(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => name.as_str(), "CIDToGIDMap" => "Identity", "FontDescriptor" => desc, "W" => w,
        "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
    });
    let tu = tx.add(to_unicode(uni.iter().map(|(g, c)| (*g, c.to_string()))));
    let font = tx.add(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => name.as_str(), "Encoding" => "Identity-H", "DescendantFonts" => vec![cid.into()], "ToUnicode" => tu });
    Ok((font, glyphs))
}

pub fn to_unicode(map: impl Iterator<Item = (u16, String)>) -> Stream {
    let rows: Vec<String> = map.map(|(g, t)| format!("<{g:04X}> <{}>\n", t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())).collect();
    let mut s = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
    for c in rows.chunks(100) {
        s += &format!("{} beginbfchar\n{}endbfchar\n", c.len(), c.concat());
    }
    s += "endcmap CMapName currentdict /CMap defineresource pop end end";
    Stream::new(Dictionary::new(), s.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn look_is_read_from_the_embedded_name() {
        let l = Look::from_pdf("ABCDEF+TimesNewRomanPS-BoldItalicMT");
        assert_eq!((l.family.as_str(), l.bold, l.italic, l.serif), ("Times New Roman", true, true, true));
        assert!(!Look::from_pdf("DSAUMI+Calibri").bold);
        assert!(Look::from_pdf("XEXHSJ+SFTT1000").serif);
    }
}
