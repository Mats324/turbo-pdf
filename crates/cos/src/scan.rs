//! Interprete dei content stream: dove finisce ogni glifo, immagine e tracciato, e quale operatore lo disegna.
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use anyhow::Result;
use lopdf::{Dictionary, Document, ObjectId};
use turbopdf_core::Rect;

use crate::content::{Matrix, Op, is_space, operators, string_bytes, token};
use crate::font::PdfFont;
use crate::util::{deref, get};

pub type PageFonts = HashMap<Vec<u8>, Arc<PdfFont>>;

/// Font già letti: decodificarli costa, e lo stesso font torna su tutte le pagine.
#[derive(Default)]
pub struct FontCache(HashMap<ObjectId, Option<Arc<PdfFont>>>);

impl FontCache {
    pub fn of(&mut self, doc: &Document, resources: &Dictionary) -> PageFonts {
        let mut out = PageFonts::new();
        let Ok(fonts) = get(doc, resources, b"Font").as_dict() else { return out };
        for (name, o) in fonts.iter() {
            let load = || deref(doc, o).as_dict().ok().and_then(|d| PdfFont::load(doc, d).ok()).map(Arc::new);
            let f = match o.as_reference() {
                Ok(id) => self.0.entry(id).or_insert_with(load).clone(),
                Err(_) => load(),
            };
            if let Some(f) = f {
                out.insert(name.clone(), f);
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Glyph(u32),
    Kern(f32),
}

#[derive(Clone, Debug)]
pub struct Glyph {
    /// Posizione in [`Show::items`].
    pub item: usize,
    pub text: String,
    /// Solo il corpo delle lettere, per decidere quali tocca un riquadro.
    pub core: Rect,
    pub rect: Rect,
    pub origin: (f32, f32),
}

/// Un operatore che mostra testo.
#[derive(Clone, Debug)]
pub struct Show {
    pub span: Range<usize>,
    pub op: Vec<u8>,
    pub items: Vec<Item>,
    pub glyphs: Vec<Glyph>,
    pub font: Vec<u8>,
    pub size: f32,
    pub tc: f32,
    pub tw: f32,
    /// Scala orizzontale, 1 = normale.
    pub tz: f32,
    pub rise: f32,
    pub render: i32,
    /// Dallo spazio del testo a quello della pagina, all'inizio dell'operatore.
    pub matrix: Matrix,
    /// Avanzamento totale nello spazio del testo.
    pub advance: f32,
    /// Operatori che impostano il colore di riempimento in vigore.
    pub color: String,
    /// Stato appena prima dell'operatore: serve a inserire altro in quel punto senza spostare ciò che segue.
    pub before: Before,
}

#[derive(Clone, Copy, Debug)]
pub struct Before {
    pub ctm: Matrix,
    /// Inizio della riga di testo.
    pub line: Matrix,
    /// Quanto si è già avanzati dall'inizio della riga.
    pub x: f32,
}

#[derive(Clone, Debug)]
pub struct Draw {
    pub span: Range<usize>,
    pub name: Vec<u8>,
    pub matrix: Matrix,
}

#[derive(Clone, Debug)]
pub struct PathDraw {
    pub span: Range<usize>,
    pub rect: Rect,
}

#[derive(Default, Debug)]
pub struct Scan {
    pub shows: Vec<Show>,
    pub draws: Vec<Draw>,
    pub inline: Vec<Draw>,
    pub paths: Vec<PathDraw>,
    /// Intervalli `BDC` con il loro dizionario in linea.
    pub marks: Vec<Range<usize>>,
}

impl Draw {
    /// Quadrato unitario trasformato: dove finisce un'immagine.
    pub fn rect(&self) -> Rect {
        self.matrix.rect(&Rect::new(0.0, 0.0, 1.0, 1.0))
    }
}

#[derive(Clone)]
struct State {
    ctm: Matrix,
    font: Vec<u8>,
    size: f32,
    tc: f32,
    tw: f32,
    tz: f32,
    tl: f32,
    rise: f32,
    render: i32,
    color: String,
    space: String,
}

pub fn items_of(font: &PdfFont, s: &[u8], arg: &Range<usize>) -> Vec<Item> {
    let t = &s[arg.clone()];
    if t.first() != Some(&b'[') {
        return font.codes(&string_bytes(t)).into_iter().map(Item::Glyph).collect();
    }
    let (mut out, mut i) = (Vec::new(), 1);
    while i + 1 < t.len() {
        if is_space(t[i]) {
            i += 1;
            continue;
        }
        let e = token(t, i).max(i + 1);
        if t[i] == b'(' || t[i] == b'<' {
            out.extend(font.codes(&string_bytes(&t[i..e.min(t.len())])).into_iter().map(Item::Glyph));
        } else if let Some(k) = std::str::from_utf8(&t[i..e.min(t.len())]).ok().and_then(|n| n.parse().ok()) {
            out.push(Item::Kern(k));
        }
        i = e;
    }
    out
}

/// Operatore `TJ` che riproduce gli elementi dati.
pub fn write_items(font: &PdfFont, items: &[Item]) -> String {
    let mut s = String::from("[");
    let mut open = false;
    for i in items {
        match i {
            Item::Glyph(c) => {
                if !open {
                    s.push('<');
                }
                s += &font.hex(*c);
                open = true;
            }
            Item::Kern(k) => {
                if open {
                    s.push('>');
                }
                open = false;
                s += &crate::util::n(*k);
                s.push(' ');
            }
        }
    }
    if open {
        s.push('>');
    }
    s + "] TJ"
}

impl Show {
    /// Quanto avanza un elemento nello spazio del testo.
    pub fn step(&self, font: &PdfFont, i: &Item) -> f32 {
        match i {
            Item::Glyph(c) => (font.w(*c) / 1000.0 * self.size + self.tc + if *c == 32 && !font.wide { self.tw } else { 0.0 }) * self.tz,
            Item::Kern(k) => -k / 1000.0 * self.size * self.tz,
        }
    }
    pub fn text(&self) -> String {
        self.glyphs.iter().map(|g| g.text.as_str()).collect()
    }
}

pub fn scan(s: &[u8], fonts: &PageFonts, ctm: Matrix) -> Scan {
    let mut out = Scan::default();
    let mut st = State { ctm, font: Vec::new(), size: 1.0, tc: 0.0, tw: 0.0, tz: 1.0, tl: 0.0, rise: 0.0, render: 0, color: "0 g".into(), space: String::new() };
    let mut stack: Vec<State> = Vec::new();
    let (mut tm, mut tlm) = (Matrix::ID, Matrix::ID);
    let mut run = 0.0f32;
    let mut path: Option<(usize, Rect)> = None;
    let grow = |path: &mut Option<(usize, Rect)>, op: &Op, ctm: &Matrix, pts: &[(f32, f32)]| {
        for p in pts {
            let (x, y) = ctm.apply(p.0, p.1);
            let r = Rect { l: x, b: y, r: x, t: y };
            *path = Some(path.map_or((op.span.start, r), |(a, q)| (a, q.union(&r))));
        }
    };
    let slice = |r: &Range<usize>| String::from_utf8_lossy(&s[r.clone()]).into_owned();
    for op in operators(s) {
        let v = |i: usize| op.num(s, i);
        match op.name {
            b"q" => {
                if stack.len() < 512 {
                    stack.push(st.clone());
                }
            }
            b"Q" => {
                if let Some(p) = stack.pop() {
                    st = p;
                }
            }
            b"cm" => st.ctm = Matrix::from(&op.nums(s)).then(&st.ctm),
            b"BT" => (tm, tlm, run) = (Matrix::ID, Matrix::ID, 0.0),
            b"Tf" => (st.font, st.size) = (op.name_arg(s, 0), v(1)),
            b"Tc" => st.tc = v(0),
            b"Tw" => st.tw = v(0),
            b"Tz" => st.tz = v(0) / 100.0,
            b"TL" => st.tl = v(0),
            b"Ts" => st.rise = v(0),
            b"Tr" => st.render = v(0) as i32,
            b"Td" | b"TD" => {
                if op.name == b"TD" {
                    st.tl = -v(1);
                }
                tlm = Matrix([1.0, 0.0, 0.0, 1.0, v(0), v(1)]).then(&tlm);
                (tm, run) = (tlm, 0.0);
            }
            b"Tm" => {
                tlm = Matrix::from(&op.nums(s));
                (tm, run) = (tlm, 0.0);
            }
            b"T*" => {
                tlm = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, -st.tl]).then(&tlm);
                (tm, run) = (tlm, 0.0);
            }
            b"g" | b"rg" | b"k" => st.color = slice(&op.span),
            b"cs" => (st.space, st.color) = (slice(&op.span), slice(&op.span)),
            b"sc" | b"scn" => st.color = format!("{} {}", st.space, slice(&op.span)),
            b"Tj" | b"TJ" | b"'" | b"\"" => {
                let before = Before { ctm: st.ctm, line: tlm, x: run };
                if op.name == b"\"" {
                    (st.tw, st.tc) = (v(0), v(1));
                }
                if op.name == b"'" || op.name == b"\"" {
                    tlm = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, -st.tl]).then(&tlm);
                    (tm, run) = (tlm, 0.0);
                }
                let (Some(font), Some(arg)) = (fonts.get(&st.font), op.args.last()) else { continue };
                let mut show = Show {
                    span: op.span.clone(), op: op.name.to_vec(), items: items_of(font, s, arg), glyphs: Vec::new(), font: st.font.clone(), size: st.size, tc: st.tc, tw: st.tw, tz: st.tz, rise: st.rise, render: st.render,
                    matrix: tm.then(&st.ctm), advance: 0.0, color: st.color.clone(), before,
                };
                let mut x = 0.0;
                for (i, it) in show.items.iter().enumerate() {
                    let w = show.step(font, it);
                    if let Item::Glyph(c) = it {
                        let ink = font.w(*c) / 1000.0 * st.size * st.tz;
                        let (lo, hi) = (st.rise - 0.24 * st.size, st.rise + 0.92 * st.size);
                        let rect = show.matrix.rect(&Rect::new(x, lo, x + ink.max(0.01), hi));
                        // senza l'aria sopra e sotto le lettere, che nelle righe fitte entra nella riga vicina
                        let core = show.matrix.rect(&Rect::new(x, lo + 0.16 * st.size, x + ink.max(0.01), hi - 0.16 * st.size));
                        show.glyphs.push(Glyph { core, item: i, text: font.text.get(c).cloned().unwrap_or_else(|| "\u{fffd}".into()), rect, origin: show.matrix.apply(x, st.rise) });
                    }
                    x += w;
                }
                show.advance = x;
                run += x;
                tm = Matrix([1.0, 0.0, 0.0, 1.0, x, 0.0]).then(&tm);
                out.shows.push(show);
            }
            b"Do" => out.draws.push(Draw { span: op.span.clone(), name: op.name_arg(s, 0), matrix: st.ctm }),
            b"ID" => out.inline.push(Draw { span: op.span.clone(), name: Vec::new(), matrix: st.ctm }),
            b"BDC" => out.marks.push(op.span.clone()),
            b"m" | b"l" => grow(&mut path, &op, &st.ctm, &[(v(0), v(1))]),
            b"c" => grow(&mut path, &op, &st.ctm, &[(v(0), v(1)), (v(2), v(3)), (v(4), v(5))]),
            b"v" | b"y" => grow(&mut path, &op, &st.ctm, &[(v(0), v(1)), (v(2), v(3))]),
            b"re" => grow(&mut path, &op, &st.ctm, &[(v(0), v(1)), (v(0) + v(2), v(1) + v(3))]),
            b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" => {
                if let Some((a, rect)) = path.take() {
                    out.paths.push(PathDraw { span: a..op.span.end, rect });
                }
            }
            b"n" => path = None,
            _ => {}
        }
    }
    out
}

/// Risorse di una pagina, anche ereditate.
pub fn resources(doc: &Document, page: ObjectId) -> Result<Dictionary> {
    Ok(crate::util::inherited(doc, doc.get_dictionary(page)?, b"Resources").as_dict().cloned().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fonts() -> PageFonts {
        let f = PdfFont { text: (32..127).map(|c| (c, (c as u8 as char).to_string())).collect(), default_width: 500.0, ..PdfFont::default() };
        [(b"F".to_vec(), Arc::new(f))].into()
    }
    #[test]
    fn glyphs_land_where_the_matrices_say() {
        let s = scan(b"2 0 0 2 10 20 cm BT /F 10 Tf 5 7 Td (ab) Tj 0 -12 Td [(c) -1000 (d)] TJ ET", &fonts(), Matrix::ID);
        let o: Vec<_> = s.shows.iter().flat_map(|s| &s.glyphs).map(|g| g.origin).collect();
        // larghezza 0,5 × 10 × 2 = 10
        assert_eq!(o, [(20.0, 34.0), (30.0, 34.0), (20.0, 10.0), (50.0, 10.0)]);
    }
    #[test]
    fn graphics_state_is_restored() {
        let s = scan(b"q 0.5 g 5 0 0 5 0 0 cm /X Do Q /Y Do BT /F 1 Tf (a) Tj ET", &fonts(), Matrix::ID);
        assert_eq!(s.draws[0].matrix.0[0], 5.0);
        assert_eq!(s.draws[1].matrix, Matrix::ID);
        assert_eq!(s.shows[0].color, "0 g");
    }
    #[test]
    fn items_round_trip() {
        let f = fonts()[&b"F"[..]].clone();
        let s = b"[(ab) -20 (c)]";
        let i = items_of(&f, s, &(0..s.len()));
        assert_eq!(write_items(&f, &i), "[<6162>-20 <63>] TJ");
    }
}
