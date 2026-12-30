//! Modifica del testo per paragrafi e delle immagini già presenti nella pagina.
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use lopdf::{Document, ObjectId, dictionary};
use turbopdf_core::Rect;
use turbopdf_core::diff::{Change, diff};

use crate::annot;
use crate::content::Matrix;
use crate::editor::Tx;
use crate::font::{Look, PdfFont, Typeset};
use crate::redact::rewrite;
use crate::scan::{FontCache, Item, PageFonts, Scan, resources, scan, write_items};
use crate::util::{get, n};

/// Come appare un gruppo di caratteri.
#[derive(Clone, Debug)]
pub struct Face {
    /// Nome della risorsa nella pagina.
    pub font: Vec<u8>,
    pub look: Look,
    /// Corpo effettivo in punti.
    pub size: f32,
    pub color: String,
    /// Scala orizzontale.
    tz: f32,
    /// Quanto sta sopra la linea di base: apici e pedici.
    rise: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Debug)]
struct Cell {
    c: char,
    face: usize,
    /// Glifo di origine: operatore e posizione. Gli spazi ricostruiti non ne hanno.
    /// Codice nel font del documento, quando il glifo vale un solo carattere.
    /// Riusarlo salva anche i simboli di cui il PDF non dice il significato.
    code: Option<u32>,
}

/// Paragrafo ricostruito.
#[derive(Clone, Debug)]
pub struct Block {
    pub rect: Rect,
    pub text: String,
    pub faces: Vec<Face>,
    pub align: Align,
    cells: Vec<Cell>,
    glyphs: Vec<(usize, usize)>,
    /// Direzione della riga nella pagina.
    dir: (f32, f32),
    /// Prima riga: posizione lungo e attraverso la direzione.
    start: (f32, f32),
    /// Rientro della prima riga rispetto alle altre.
    indent: f32,
    width: f32,
    leading: f32,
    lines: usize,
}

struct Line {
    a: f32,
    b: f32,
    /// Posizione della linea di base, crescente verso il basso.
    y: f32,
    size: f32,
    dir: (f32, f32),
    cells: Vec<Cell>,
    glyphs: Vec<(usize, usize)>,
    rect: Rect,
}

pub struct PageText {
    pub blocks: Vec<Block>,
    content: Vec<u8>,
    scan: Scan,
    fonts: PageFonts,
}

/// Riconosce i paragrafi di una pagina.
pub fn read(doc: &Document, page: ObjectId) -> Result<PageText> {
    let content = crate::util::content(doc, page)?;
    let fonts = FontCache::default().of(doc, &resources(doc, page)?);
    let sc = scan(&content, &fonts, Matrix::ID);
    let mut faces: Vec<Face> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    for (si, s) in sc.shows.iter().enumerate() {
        // il testo invisibile è il risultato di un OCR: non è ciò che si vede
        if s.render == 3 || s.glyphs.is_empty() {
            continue;
        }
        let [a, b, c, d, ..] = s.matrix.0;
        let k = c.hypot(d);
        let len = a.hypot(b).max(1e-6);
        let (dir, size) = ((a / len, b / len), (s.size * k).abs());
        if size < 0.5 {
            continue;
        }
        let base = Face { font: s.font.clone(), look: Look::from_pdf(&fonts[&s.font].name), size, color: s.color.clone(), tz: s.tz * len / k.max(1e-6), rise: 0.0 };
        for (gi, g) in s.glyphs.iter().enumerate() {
            let p = g.origin;
            let (x, y) = (p.0 * dir.0 + p.1 * dir.1, p.0 * dir.1 - p.1 * dir.0);
            let w = s.step(&fonts[&s.font], &s.items[g.item]) * len;
            let joins = |l: &Line| (l.dir.0 - dir.0).abs() < 0.02 && (l.dir.1 - dir.1).abs() < 0.02 && ((l.y - y).abs() < 0.12 * l.size.max(size) || size < 0.8 * l.size && (l.y - y).abs() < 0.62 * l.size) && x > l.b - 0.6 * size && (x - l.b < 0.95 * l.size.min(size) || l.glyphs.last().is_some_and(|g| g.0 == si) && x - l.b < 1.6 * size) && l.size / size < 2.2 && size / l.size < 2.2;
            // le righe recenti sono le più probabili
            let i = match lines.iter().rposition(joins) {
                Some(i) => i,
                None => {
                    lines.push(Line { a: x, b: x, y, size, dir, cells: Vec::new(), glyphs: Vec::new(), rect: g.rect });
                    lines.len() - 1
                }
            };
            let l = &mut lines[i];
            let rise = if (l.y - y).abs() > 0.05 * l.size { l.y - y } else { 0.0 };
            let face = match faces.iter().position(|x| x.font == base.font && (x.size - size).abs() < 0.05 && x.color == base.color && (x.tz - base.tz).abs() < 0.01 && (x.rise - rise).abs() < 0.3) {
                Some(i) => i,
                None => { faces.push(Face { rise, ..base.clone() }); faces.len() - 1 }
            };
            let blank = g.text.chars().all(char::is_whitespace);
            if x - l.b > 0.17 * l.size && !l.cells.is_empty() && !blank && l.cells.last().is_some_and(|c| c.c != ' ') {
                l.cells.push(Cell { c: ' ', face, code: None });
            }
            l.glyphs.push((si, gi));
            let code = match s.items[g.item] { Item::Glyph(c) if g.text.chars().count() == 1 => Some(c), _ => None };
            for c in g.text.chars() {
                let c = if c.is_whitespace() { ' ' } else { c };
                if c == ' ' && l.cells.last().is_none_or(|p| p.c == ' ') {
                    continue;
                }
                l.cells.push(Cell { c, face, code });
            }
            l.b = l.b.max(x + w);
            l.size = l.size.max(size);
            if !blank {
                l.rect = l.rect.union(&g.rect);
            }
        }
    }
    for l in &mut lines {
        while l.cells.last().is_some_and(|c| c.c == ' ') {
            l.cells.pop();
        }
    }
    lines.retain(|l| !l.cells.is_empty());
    Ok(PageText { blocks: group(lines, &faces), content, scan: sc, fonts })
}

fn group(lines: Vec<Line>, faces: &[Face]) -> Vec<Block> {
    let mut groups: Vec<Vec<Line>> = Vec::new();
    for l in lines {
        let fits = |g: &Vec<Line>| {
            let p = g.last().unwrap();
            let gap = l.y - p.y;
            let same_step = g.len() < 2 || (gap - (p.y - g[g.len() - 2].y)).abs() < 0.25 * l.size;
            let (left, right) = (g.iter().map(|l| l.a).fold(f32::MAX, f32::min), g.iter().map(|l| l.b).fold(f32::MIN, f32::max));
            let overlap = l.b.min(right) - l.a.max(left);
            // una riga che comincia più a destra apre un paragrafo nuovo, a meno che il testo sia centrato
            let centred = ((l.a + l.b) - (p.a + p.b)).abs() < 2.0 * l.size * 0.5;
            let indented = l.a - left > 0.8 * l.size && !centred && g.len() > 1;
            // una riga corta chiude il paragrafo solo se la parola seguente ci sarebbe stata
            let first = l.cells.iter().position(|c| c.c == ' ').unwrap_or(l.cells.len()) as f32 / l.cells.len() as f32 * (l.b - l.a);
            let ended = g.len() > 1 && right - p.b > first + 0.6 * l.size && !centred;
            (p.dir.0 - l.dir.0).abs() < 0.02 && (p.dir.1 - l.dir.1).abs() < 0.02 && (l.size - p.size).abs() < 0.12 * p.size && gap > 0.6 * l.size && gap < 1.75 * l.size && same_step && overlap > 0.4 * (l.b - l.a).min(right - left) && !indented && !ended
        };
        match groups.iter().rposition(fits) {
            Some(i) => groups[i].push(l),
            None => groups.push(vec![l]),
        }
    }
    groups.into_iter().map(|g| block(g, faces)).collect()
}

fn block(g: Vec<Line>, faces: &[Face]) -> Block {
    let (left, right) = (g.iter().map(|l| l.a).fold(f32::MAX, f32::min), g.iter().map(|l| l.b).fold(f32::MIN, f32::max));
    let size = g[0].size;
    let near = |a: f32, b: f32| (a - b).abs() < 0.35 * size;
    let body = &g[1.min(g.len() - 1)..];
    let align = if g.len() == 1 {
        Align::Left
    } else if body.iter().all(|l| near(l.a, body[0].a)) {
        if g[..g.len() - 1].iter().filter(|l| near(l.b, right)).count() * 10 >= (g.len() - 1) * 8 && g.len() > 2 { Align::Justify } else { Align::Left }
    } else if g.iter().all(|l| ((l.a + l.b) - (left + right)).abs() < size) {
        Align::Center
    } else if g.iter().all(|l| near(l.b, right)) {
        Align::Right
    } else {
        Align::Left
    };
    let edge = if matches!(align, Align::Left | Align::Justify) { body.iter().map(|l| l.a).fold(f32::MAX, f32::min) } else { left };
    let leading = if g.len() > 1 { (g[g.len() - 1].y - g[0].y) / (g.len() - 1) as f32 } else { size * 1.2 };
    let mut cells: Vec<Cell> = Vec::new();
    for (i, l) in g.iter().enumerate() {
        if i > 0 {
            // "English-" + "to-German" ha un trattino vero: si toglie solo quello di fine riga in parole semplici
            let tail = |v: &mut dyn Iterator<Item = &Cell>| v.take_while(|c| c.c != ' ').filter(|c| c.c == '-').count();
            let split = cells.last().is_some_and(|c| c.c == '-') && cells.len() > 1 && cells[cells.len() - 2].c.is_alphabetic() && l.cells[0].c.is_lowercase() && tail(&mut cells.iter().rev()) == 1 && tail(&mut l.cells.iter()) == 0;
            if split {
                cells.pop();
            } else if cells.last().is_some_and(|c| c.c != ' ' && c.c != '-') {
                let face = l.cells[0].face;
                cells.push(Cell { c: ' ', face, code: None });
            }
        }
        cells.extend(l.cells.iter().cloned());
    }
    Block {
        rect: g[1..].iter().fold(g[0].rect, |r, l| r.union(&l.rect)),
        text: cells.iter().map(|c| c.c).collect(),
        faces: faces.to_vec(), align, cells,
        glyphs: g.iter().flat_map(|l| l.glyphs.iter().copied()).collect(),
        dir: g[0].dir, start: (edge, g[0].y), indent: g[0].a - edge, width: right - edge, leading, lines: g.len(),
    }
}

impl Face {
    /// Colore per lo schermo, dagli operatori del PDF. Un motivo o uno spazio colore particolare vale nero.
    pub fn rgb(&self) -> [f32; 3] {
        let w: Vec<&str> = self.color.split_whitespace().collect();
        let v = |n: usize| -> Option<Vec<f32>> { w.len().checked_sub(n + 1).map(|i| w[i..i + n].iter().filter_map(|x| x.parse().ok()).collect::<Vec<f32>>()).filter(|v| v.len() == n) };
        match w.last().copied() {
            Some("rg") => v(3).map(|v| [v[0], v[1], v[2]]),
            Some("g") => v(1).map(|v| [v[0]; 3]),
            Some("k") => v(4).map(|v| [0, 1, 2].map(|i| (1.0 - v[i]) * (1.0 - v[3]))),
            _ => None,
        }.unwrap_or([0.0; 3])
    }
}

impl Block {
    /// Righe, distanza fra le righe, rientro della prima.
    pub fn measure(&self) -> (usize, f32, f32) {
        (self.lines, self.leading, self.indent)
    }
    /// Scritto in orizzontale: solo così si può spostare e allargare.
    pub fn level(&self) -> bool {
        self.dir.0 > 0.99
    }
    /// Stile prevalente, da mostrare a chi modifica.
    pub fn main_face(&self) -> &Face {
        let mut n: BTreeMap<usize, usize> = BTreeMap::new();
        self.cells.iter().for_each(|c| *n.entry(c.face).or_default() += 1);
        &self.faces[n.into_iter().max_by_key(|x| x.1).map_or(0, |x| x.0)]
    }
}

/// Cambiamenti di stile chiesti per tutto il paragrafo.
#[derive(Clone, Debug, Default)]
pub struct Restyle {
    pub size: Option<f32>,
    pub color: Option<[f32; 3]>,
    pub family: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub align: Option<Align>,
    /// Spostamento in punti, verso destra e verso l'alto.
    pub shift: Option<(f32, f32)>,
    /// Larghezza nuova in punti.
    pub width: Option<f32>,
}

impl Restyle {
    fn changes_font(&self) -> bool {
        self.family.is_some() || self.bold.is_some() || self.italic.is_some()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Righe in più rispetto a prima.
    pub extra_lines: isize,
    /// Caratteri scritti con un font diverso dall'originale.
    pub substituted: String,
    /// Riduzione del corpo servita a non coprire ciò che segue, in percento.
    pub shrunk: u32,
    /// Il testo nuovo copre comunque qualcosa.
    pub overlaps: bool,
    /// Sottolineature disegnate a parte: restano dov'erano.
    pub loose_rules: bool,
}

/// Codici che il documento usa davvero con un font: solo quelli hanno di sicuro il disegno nel sottoinsieme.
pub fn used_codes(doc: &Document, font: ObjectId, f: &Arc<PdfFont>) -> HashMap<char, u32> {
    let mut out = HashMap::new();
    for p in doc.page_iter() {
        let Ok(res) = resources(doc, p) else { continue };
        let Ok(d) = get(doc, &res, b"Font").as_dict() else { continue };
        let names: PageFonts = d.iter().filter(|(_, o)| o.as_reference().is_ok_and(|r| r == font)).map(|(k, _)| (k.clone(), f.clone())).collect();
        if names.is_empty() {
            continue;
        }
        for s in scan(&crate::util::content(doc, p).unwrap_or_default(), &names, Matrix::ID).shows {
            for it in &s.items {
                if let Item::Glyph(c) = it && let Some(t) = f.text.get(c) {
                    let mut cs = t.chars();
                    if let (Some(ch), None) = (cs.next(), cs.next()) {
                        out.entry(ch).or_insert(*c);
                    }
                }
            }
        }
    }
    out
}

fn known(doc: &Document, id: ObjectId, f: &Arc<PdfFont>, codes: &crate::editor::Codes) -> Arc<HashMap<char, u32>> {
    if let Some(c) = codes.lock().unwrap_or_else(|e| e.into_inner()).get(&id) { return c.clone() }
    let c = Arc::new(used_codes(doc, id, f));
    codes.lock().unwrap_or_else(|e| e.into_inner()).insert(id, c.clone());
    c
}
pub(crate) fn warm(doc: &Document, page: ObjectId, codes: &crate::editor::Codes) -> Result<()> {
    let res = resources(doc, page)?;
    let fonts = FontCache::default().of(doc, &res);
    for (k, f) in &fonts {
        if let Some(id) = get(doc, &res, b"Font").as_dict().ok().and_then(|d| d.get(k).ok()?.as_reference().ok()) && !is_whole(doc, &res, k) { known(doc, id, f, codes); }
    }
    Ok(())
}

/// Il font è completo: non incorporato, quindi preso dal sistema di chi legge.
fn is_whole(doc: &Document, res: &lopdf::Dictionary, name: &[u8]) -> bool {
    let Ok(d) = get(doc, res, b"Font").as_dict().and_then(|f| get(doc, f, name).as_dict()) else { return false };
    let Ok(desc) = get(doc, d, b"FontDescriptor").as_dict() else { return get(doc, d, b"Subtype").as_name().is_ok_and(|s| s == b"Type1" || s == b"TrueType") };
    ![b"FontFile".as_slice(), b"FontFile2", b"FontFile3"].iter().any(|k| desc.has(k)) && get(doc, d, b"Subtype").as_name().is_ok_and(|s| s != b"Type0")
}

enum Ink {
    Own(u32),
    Spare,
}

/// Riscrive un paragrafo: il testo rimasto uguale conserva il suo stile, le righe si reimpaginano nella stessa larghezza.
pub fn replace(tx: &mut Tx, page: ObjectId, index: usize, new: &str, style: &Restyle) -> Result<Report> {
    let pt = read(tx.doc(), page)?;
    let mut b = pt.blocks.get(index).context("il paragrafo non c'è più")?.clone();
    if style.shift.is_some() || style.width.is_some() {
        ensure!(b.level(), "il testo ruotato non si può spostare o allargare");
        if let Some((x, y)) = style.shift { (b.start, b.rect) = ((b.start.0 + x, b.start.1 - y), b.rect.shift(x, y)) }
        if let Some(w) = style.width { b.width = w.max(b.main_face().size) }
    }
    let b = &b;
    let res = resources(tx.doc(), page)?;
    let new: String = new.replace("\r\n", "\n").trim_end().chars().map(|c| if c == '\t' { ' ' } else { c }).collect();

    // stile di ogni carattere nuovo
    let (old, now): (Vec<char>, Vec<char>) = (b.cells.iter().map(|c| c.c).collect(), new.chars().collect());
    let mut face = b.cells.first().map_or(0, |c| c.face);
    let mut chars: Vec<(char, usize, Option<u32>)> = Vec::new();
    for c in diff(&old, &now) {
        match c {
            Change::Same(i, j) => {
                face = b.cells[i].face;
                chars.push((now[j], face, b.cells[i].code));
            }
            Change::Added(j) => chars.push((now[j], face, None)),
            Change::Removed(_) => {}
        }
    }

    // per ogni stile: glifi disponibili nel font del documento e ricambi per quelli che mancano
    let mut codes: HashMap<Vec<u8>, HashMap<char, u32>> = HashMap::new();
    if !style.changes_font() {
        let list = get(tx.doc(), &res, b"Font").as_dict().cloned().unwrap_or_default();
        for f in chars.iter().map(|c| &b.faces[c.1].font).collect::<std::collections::BTreeSet<_>>() {
            let font = &pt.fonts[f];
            let have = if is_whole(tx.doc(), &res, f) {
                font.text.iter().filter_map(|(c, t)| { let mut i = t.chars(); Some((i.next().filter(|_| i.next().is_none())?, *c)) }).collect()
            } else if let Some(id) = list.get(f).ok().and_then(|o| o.as_reference().ok()) {
                known(tx.doc(), id, font, &tx.codes.clone()).as_ref().clone()
            } else {
                HashMap::new()
            };
            codes.insert(f.clone(), have);
        }
    }
    let keep = !style.changes_font();
    let ink = |c: &(char, usize, Option<u32>)| c.2.filter(|_| keep).or_else(|| codes.get(&b.faces[c.1].font).and_then(|m| m.get(&c.0)).copied()).map_or(Ink::Spare, Ink::Own);
    let mut lacking: BTreeMap<usize, String> = BTreeMap::new();
    for c in &chars {
        if c.0 != '\n' && c.0 != ' ' && matches!(ink(c), Ink::Spare) {
            lacking.entry(c.1).or_default().push(c.0);
        }
    }
    let mut spare: HashMap<usize, Typeset> = HashMap::new();
    for (f, s) in &lacking {
        let mut look = b.faces[*f].look.clone();
        if let Some(v) = &style.family { look = Look { family: v.clone(), bold: look.bold, italic: look.italic, ..Look::default() } }
        if let Some(v) = style.bold { look.bold = v }
        if let Some(v) = style.italic { look.italic = v }
        let t = Typeset::new(tx, &look, s, &format!("TPE{}x{f}x", tx.doc().max_id))?;
        tx.page_resource(page, "Font", &t.resources())?;
        spare.insert(*f, t);
    }
    let scale = style.size.map_or(1.0, |s| s / b.main_face().size);
    let size = |f: usize| b.faces[f].size * scale;
    let width = |k: &(char, usize, Option<u32>)| -> f32 {
        let (c, f) = (k.0, k.1);
        let fc = &b.faces[f];
        match ink(k) {
            Ink::Own(code) => pt.fonts[&fc.font].w(code) / 1000.0 * size(f) * fc.tz,
            Ink::Spare if c == ' ' => 0.26 * size(f),
            Ink::Spare => spare.get(&f).map_or(0.0, |t| t.width(c.encode_utf8(&mut [0; 4]))) * size(f),
        }
    };

    // righe: si va a capo alle parole, e dove lo chiede chi scrive
    let align = style.align.unwrap_or(b.align);
    let around = Around::of(&pt, index);
    // un titolo di una riga può allungarsi fino a ciò che ha accanto
    let limit = if style.width.is_some() { b.width } else if b.lines == 1 { b.width.max(around.right(tx.doc(), page, b)) } else { b.width };
    let wrap = |k: f32| {
        let mut lines: Vec<(Vec<(char, usize, Option<u32>)>, bool)> = Vec::new();
        for par in chars.split(|c| c.0 == '\n') {
            let (mut line, mut w) = (Vec::new(), 0.0);
            let mut i = 0;
            while i < par.len() {
                let end = par[i..].iter().position(|c| c.0 == ' ').map_or(par.len(), |p| i + p);
                let word = &par[i..end];
                let ww: f32 = word.iter().map(&width).sum();
                let max = (limit - if lines.is_empty() { b.indent } else { 0.0 }) / k + 0.02 * size(0);
                let gap = if line.is_empty() { 0.0 } else { width(&(' ', word.first().map_or(0, |c| c.1), None)) };
                if !line.is_empty() && !word.is_empty() && w + gap + ww > max {
                    lines.push((std::mem::take(&mut line), false));
                    w = 0.0;
                } else if !line.is_empty() && !word.is_empty() {
                    line.push((' ', word[0].1, None));
                    w += gap;
                }
                line.extend_from_slice(word);
                w += ww;
                i = end + 1;
            }
            lines.push((line, true));
        }
        lines
    };
    // se le righe in più coprirebbero ciò che segue si riduce un poco il corpo, come farebbe un grafico
    // chi sposta o allarga un paragrafo decide lui che cosa copre
    let placed = style.shift.is_some() || style.width.is_some();
    let free = if placed { f32::MAX } else { around.below(b) };
    let height = |n: usize, k: f32| (n as f32 - b.lines as f32) * b.leading * scale * k;
    let (mut k, mut lines) = (1.0f32, wrap(1.0));
    while style.size.is_none() && k > 0.86 && height(lines.len(), k) > free {
        k -= 0.03;
        lines = wrap(k);
    }
    let overlaps = height(lines.len(), k) > free;
    if overlaps {
        (k, lines) = (1.0, wrap(1.0));
    }
    let shrink = k;
    let size = |f: usize| size(f) * shrink;
    let width = |c: &(char, usize, Option<u32>)| width(c) * shrink;

    let leading = b.leading * scale * shrink;
    let (ux, uy) = b.dir;
    let mut out = String::from("q BT ");
    let mut substituted = std::collections::BTreeSet::new();
    let paint = style.color.map(|c| format!("{} {} {} rg", n(c[0]), n(c[1]), n(c[2])));
    for (k, (line, last)) in lines.iter().enumerate() {
        let total: f32 = line.iter().map(&width).sum();
        let spaces = line.iter().filter(|c| c.0 == ' ').count();
        let indent = if k == 0 && matches!(align, Align::Left | Align::Justify) { b.indent } else { 0.0 };
        let free = b.width - indent - total;
        let stretch = if align == Align::Justify && !last && spaces > 0 && free > 0.0 { free / spaces as f32 } else { 0.0 };
        let mut x = b.start.0 + indent + match align { Align::Center => free / 2.0, Align::Right => free, _ => 0.0 };
        let y = b.start.1 + leading * k as f32;
        let mut i = 0;
        while i < line.len() {
            // tratto con lo stesso stile e lo stesso tipo di font
            let (f, own) = (line[i].1, matches!(ink(&line[i]), Ink::Own(_)));
            if line[i].0 == ' ' {
                x += width(&line[i]) + stretch;
                i += 1;
                continue;
            }
            let end = line[i..].iter().position(|c| c.0 == ' ' || c.1 != f || matches!(ink(c), Ink::Own(_)) != own).map_or(line.len(), |p| i + p);
            let run = &line[i..end];
            let fc = &b.faces[f];
            // da lungo/attraverso alle coordinate della pagina, con l'apice alla sua altezza
            let up = y - fc.rise * scale * shrink;
            let (px, py) = (x * ux + up * uy, x * uy - up * ux);
            let tz = if own { fc.tz } else { 1.0 };
            out += &format!("{} {} {} {} {} {} {} Tm ", paint.as_deref().unwrap_or(&fc.color), n(ux * tz), n(uy * tz), n(-uy), n(ux), n(px), n(py));
            if own {
                let font = &pt.fonts[&fc.font];
                let hex: String = run.iter().map(|c| if let Ink::Own(k) = ink(c) { font.hex(k) } else { String::new() }).collect();
                out += &format!("/{} {} Tf <{hex}> Tj ", escape(&fc.font), n(size(f)));
            } else {
                let s: String = run.iter().map(|c| c.0).collect();
                out += &(spare[&f].show(&s, size(f)) + " ");
                if !style.changes_font() {
                    substituted.extend(s.chars());
                }
            }
            x += run.iter().map(&width).sum::<f32>();
            i = end;
        }
    }
    out += "ET Q";
    // il testo nuovo entra dov'era il vecchio: copia, ricerca e confronto seguono l'ordine del contenuto
    let first = b.glyphs.iter().map(|g| g.0).min().context("paragrafo vuoto")?;
    let show = &pt.scan.shows[first];
    let body = match show.before.ctm.invert() {
        Some(inv) => {
            let unit = show.size / 1000.0 * show.tz;
            let back = if show.before.x != 0.0 && unit != 0.0 { format!(" [{}] TJ", n(-show.before.x / unit)) } else { String::new() };
            let m = |m: &Matrix| m.0.map(n5).join(" ");
            erase(&pt, &b.glyphs, Some((first, format!("ET q {} cm {out} Q BT {} Tm{back} ", m(&inv), m(&show.before.line)))))
        }
        None => anyhow::bail!("il paragrafo è disegnato con una trasformazione non modificabile"),
    };
    tx.set_page_content(page, body)?;
    Ok(Report { extra_lines: lines.len() as isize - b.lines as isize, substituted: substituted.into_iter().collect(), shrunk: ((1.0 - shrink) * 100.0).round() as u32, overlaps, loose_rules: around.rules })
}

/// Larghezza che un paragrafo può occupare senza toccare ciò che ha accanto.
pub fn room(doc: &Document, page: ObjectId, pt: &PageText, index: usize) -> f32 {
    let b = &pt.blocks[index];
    if b.lines == 1 { b.width.max(Around::of(pt, index).right(doc, page, b)) } else { b.width }
}

/// Ciò che sta intorno a un paragrafo orizzontale.
struct Around {
    boxes: Vec<Rect>,
    rules: bool,
}

impl Around {
    fn of(pt: &PageText, index: usize) -> Self {
        let me = &pt.blocks[index].rect;
        let mut boxes: Vec<Rect> = pt.blocks.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, b)| b.rect).collect();
        // i riquadri che contengono il paragrafo sono il suo sfondo, non un ostacolo
        let around = |r: &Rect| r.l <= me.l + 1.0 && r.r >= me.r - 1.0 && r.b <= me.b + 1.0 && r.t >= me.t - 1.0;
        boxes.extend(pt.scan.paths.iter().map(|p| p.rect).filter(|r| !around(r)));
        let rules = pt.scan.paths.iter().any(|p| p.rect.h() < 1.5 && p.rect.w() > 4.0 && p.rect.l >= me.l - 1.0 && p.rect.r <= me.r + 1.0 && p.rect.b > me.b && p.rect.t < me.t);
        Self { boxes, rules }
    }
    /// Larghezza disponibile fino al primo ostacolo a destra.
    fn right(&self, doc: &Document, page: ObjectId, b: &Block) -> f32 {
        if b.dir.0 < 0.99 {
            return b.width;
        }
        let edge = crate::util::page_geom(doc, page).crop.r - 24.0;
        let wall = self.boxes.iter().filter(|r| r.l > b.rect.r - 1.0 && r.b < b.rect.t && r.t > b.rect.b).map(|r| r.l - 3.0).fold(edge, f32::min);
        wall - b.start.0
    }
    /// Spazio libero sotto.
    fn below(&self, b: &Block) -> f32 {
        if b.dir.0 < 0.99 {
            return f32::MAX;
        }
        self.boxes.iter().filter(|r| r.t < b.rect.b + 0.3 * b.leading && r.l < b.rect.r && r.r > b.rect.l).map(|r| b.rect.b - r.t).fold(b.rect.b - 18.0, f32::min).max(0.0) + 0.15 * b.leading
    }
}

fn escape(name: &[u8]) -> String {
    name.iter().map(|c| if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+' | b'.' | b',') { (*c as char).to_string() } else { format!("#{c:02X}") }).collect()
}

/// Contenuto senza i glifi dati; quelli vicini non si muovono.
/// `insert` aggiunge operatori subito prima di un operatore toccato.
fn erase(pt: &PageText, glyphs: &[(usize, usize)], insert: Option<(usize, String)>) -> Vec<u8> {
    let mut by: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    glyphs.iter().for_each(|(s, g)| by.entry(*s).or_default().push(pt.scan.shows[*s].glyphs[*g].item));
    let (mut out, mut at) = (Vec::with_capacity(pt.content.len()), 0);
    for (si, gone) in by {
        let s = &pt.scan.shows[si];
        let font = &pt.fonts[&s.font];
        let unit = s.size / 1000.0 * s.tz;
        let items: Vec<Item> = s.items.iter().enumerate().map(|(i, it)| if gone.contains(&i) { Item::Kern(if unit != 0.0 { -s.step(font, it) / unit } else { 0.0 }) } else { *it }).collect();
        out.extend(&pt.content[at..s.span.start]);
        if let Some((_, extra)) = insert.as_ref().filter(|i| i.0 == si) {
            out.extend(extra.bytes());
        }
        out.extend(rewrite(s, &write_items(font, &items)).bytes());
        at = s.span.end;
    }
    out.extend(&pt.content[at..]);
    out
}

/// Cancella un paragrafo.
pub fn delete(tx: &mut Tx, page: ObjectId, index: usize) -> Result<()> {
    let pt = read(tx.doc(), page)?;
    let b = pt.blocks.get(index).context("il paragrafo non c'è più")?;
    let body = erase(&pt, &b.glyphs, None);
    tx.set_page_content(page, body)
}

/// Testo nuovo, scritto direttamente nella pagina.
pub fn insert(tx: &mut Tx, page: ObjectId, rect: Rect, s: &str, look: &Look, size: f32, color: [f32; 3], align: Align) -> Result<()> {
    let g = crate::util::page_geom(tx.doc(), page);
    let (w, h, _) = annot::upright(&g, &rect);
    let v = g.rect_to_view(&rect);
    let t = Typeset::new(tx, look, s, &format!("TPN{}x", tx.doc().max_id))?;
    tx.page_resource(page, "Font", &t.resources())?;
    let m = crate::redact::view_matrix(&g).0.map(n).join(" ");
    let top = g.size().1 - v.1 - t.ascent * size;
    let _ = h;
    let mut c = format!("{m} cm {} {} {} rg BT ", n(color[0]), n(color[1]), n(color[2]));
    for (i, l) in t.wrap(s, size, w.max(size)).iter().enumerate() {
        let free = (w - t.width(l) * size).max(0.0);
        let x = v.0 + match align { Align::Center => free / 2.0, Align::Right => free, _ => 0.0 };
        c += &format!("1 0 0 1 {} {} Tm {} ", n(x), n(top - i as f32 * size * 1.25), t.show(l, size));
    }
    tx.wrap_content(page, c + "ET", false)
}

/// Immagine disegnata direttamente dalla pagina.
#[derive(Clone, Debug)]
pub struct Picture {
    pub index: usize,
    pub rect: Rect,
}

fn draws(doc: &Document, page: ObjectId) -> Result<(Vec<u8>, Vec<crate::scan::Draw>, lopdf::Dictionary)> {
    let content = crate::util::content(doc, page)?;
    let res = resources(doc, page)?;
    let xo = get(doc, &res, b"XObject").as_dict().cloned().unwrap_or_default();
    let list = scan(&content, &PageFonts::new(), Matrix::ID).draws.into_iter().filter(|d| get(doc, &xo, &d.name).as_stream().is_ok_and(|s| get(doc, &s.dict, b"Subtype").as_name().is_ok_and(|n| n == b"Image"))).collect();
    Ok((content, list, xo))
}

pub fn pictures(doc: &Document, page: ObjectId) -> Result<Vec<Picture>> {
    Ok(draws(doc, page)?.1.iter().enumerate().map(|(index, d)| Picture { index, rect: d.matrix.rect(&Rect::new(0.0, 0.0, 1.0, 1.0)) }).collect())
}

pub enum PictureEdit {
    Move(Rect),
    /// Quarti di giro in senso orario.
    Turn(i32),
    Delete,
    /// Pixel RGBA al posto dell'immagine, senza deformarli.
    Swap { w: u32, h: u32, rgba: Vec<u8> },
}

pub fn edit_picture(tx: &mut Tx, page: ObjectId, index: usize, e: &PictureEdit) -> Result<()> {
    let (content, list, _) = draws(tx.doc(), page)?;
    let d = list.get(index).context("l'immagine non c'è più")?;
    let r = d.matrix.rect(&Rect::new(0.0, 0.0, 1.0, 1.0));
    let inv = d.matrix.invert().context("immagine senza area")?;
    let name = escape(&d.name);
    // `after` è la trasformazione da aggiungere nello spazio della pagina
    let wrap = |after: Matrix, name: &str| format!("q {} cm /{name} Do Q", d.matrix.then(&after).then(&inv).0.map(n5).join(" "));
    let new = match e {
        PictureEdit::Delete => String::new(),
        PictureEdit::Move(to) => {
            ensure!(!to.is_empty(), "l'immagine deve avere un'area");
            let (sx, sy) = (to.w() / r.w(), to.h() / r.h());
            wrap(Matrix([sx, 0.0, 0.0, sy, to.l - r.l * sx, to.b - r.b * sy]), &name)
        }
        PictureEdit::Turn(q) => {
            let (c, s) = [(1.0, 0.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 1.0)][q.rem_euclid(4) as usize];
            let (x, y) = r.center();
            wrap(Matrix([1.0, 0.0, 0.0, 1.0, -x, -y]).then(&Matrix([c, s, -s, c, x, y])), &name)
        }
        PictureEdit::Swap { w, h, rgba } => {
            let id = annot::image_object(tx, *w, *h, rgba)?;
            let key = format!("TPI{}", id.0);
            tx.page_resource(page, "XObject", &dictionary! { key.as_str() => id })?;
            let k = (r.w() / *w as f32).min(r.h() / *h as f32);
            let (iw, ih) = (*w as f32 * k, *h as f32 * k);
            let (x, y) = r.center();
            format!("q {} cm /{key} Do Q", Matrix([iw, 0.0, 0.0, ih, x - iw / 2.0, y - ih / 2.0]).then(&inv).0.map(n5).join(" "))
        }
    };
    let mut out = content[..d.span.start].to_vec();
    out.extend(new.bytes());
    out.extend(&content[d.span.end..]);
    tx.set_page_content(page, out)
}

/// Le matrici relative all'unità vogliono più cifre dei punti.
fn n5(v: f32) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.into() }
}

pub fn insert_picture(tx: &mut Tx, page: ObjectId, rect: Rect, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let id = annot::image_object(tx, w, h, rgba)?;
    let key = format!("TPI{}", id.0);
    tx.page_resource(page, "XObject", &dictionary! { key.as_str() => id })?;
    let g = crate::util::page_geom(tx.doc(), page);
    let v = g.rect_to_view(&rect);
    let k = (v.2 / w as f32).min(v.3 / h as f32);
    tx.wrap_content(page, format!("{} cm {} 0 0 {} {} {} cm /{key} Do", crate::redact::view_matrix(&g).0.map(n).join(" "), n(w as f32 * k), n(h as f32 * k), n(v.0), n(g.size().1 - v.1 - h as f32 * k)), false)
}

/// Parola riconosciuta: testo e riquadro nello spazio della pagina com'è vista (y verso il basso).
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Testo dell'OCR allineato parola per parola sopra l'immagine. `visible` lo mostra su un fondo del colore dato.
pub fn ocr_layer(tx: &mut Tx, page: ObjectId, lines: &[Vec<Word>], visible: Option<&[[f32; 3]]>) -> Result<()> {
    let all: String = lines.iter().flatten().flat_map(|w| w.text.chars()).collect();
    if all.trim().is_empty() {
        return Ok(());
    }
    let g = crate::util::page_geom(tx.doc(), page);
    let t = Typeset::new(tx, &Look::sans(), &all, "TPO")?;
    tx.page_resource(page, "Font", &t.resources())?;
    let h = g.size().1;
    let mut s = format!("{} cm ", crate::redact::view_matrix(&g).0.map(n).join(" "));
    if let Some(bg) = visible {
        for (l, c) in lines.iter().zip(bg) {
            for w in l {
                s += &format!("{} {} {} rg {} {} {} {} re f ", n(c[0]), n(c[1]), n(c[2]), n(w.x - 0.8), n(h - w.y - w.h - 0.8), n(w.w + 1.6), n(w.h + 1.6));
            }
        }
        s += "0.1 0.1 0.1 rg ";
    }
    s += if visible.is_some() { "BT 0 Tr " } else { "BT 3 Tr " };
    for l in lines.iter().filter(|l| !l.is_empty()) {
        // una sola linea di base e un solo corpo per riga: selezione e ricerca restano ordinate
        let (top, bottom) = (l.iter().map(|w| w.y).fold(f32::MAX, f32::min), l.iter().map(|w| w.y + w.h).fold(0.0, f32::max));
        let size = ((bottom - top) * 0.95).max(2.0);
        for (i, w) in l.iter().enumerate() {
            let natural = t.width(&w.text) * size;
            if natural <= 0.0 {
                continue;
            }
            let text = if i + 1 < l.len() { format!("{} ", w.text) } else { w.text.clone() };
            s += &format!("{} Tz 1 0 0 1 {} {} Tm {} ", n(w.w / natural * 100.0), n(w.x), n(h - bottom + size * 0.18), t.show(&text, size));
        }
    }
    tx.wrap_content(page, s + "ET", false)
}

/// Vero se la pagina ha già testo, anche invisibile.
pub fn has_text(doc: &Document, page: ObjectId) -> bool {
    let Ok(res) = resources(doc, page) else { return false };
    scan(&crate::util::content(doc, page).unwrap_or_default(), &FontCache::default().of(doc, &res), Matrix::ID).shows.iter().map(|s| s.glyphs.iter().filter(|g| !g.text.trim().is_empty()).count()).sum::<usize>() > 8
}
