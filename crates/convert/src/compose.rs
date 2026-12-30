//! Impagina un [`Flow`] in un PDF nuovo.
use std::collections::BTreeMap;

use anyhow::Result;
use turbopdf_core::Rect;
use turbopdf_cos::font::{Look, Typeset};
use turbopdf_cos::util::n;
use turbopdf_cos::{Editor, ObjectId, Tx, annot, dictionary, overlay, pages};

use crate::{Align, Flow, Kind, Run, plain};

const MARGIN: f32 = 56.0;

type Style = (bool, bool, bool, bool);
fn style(r: &Run) -> Style {
    (r.bold, r.italic, r.mono, r.serif)
}

struct Paper<'a, 'b> {
    tx: &'a mut Tx<'b>,
    sets: BTreeMap<Style, Typeset>,
    size: (f32, f32),
    page: ObjectId,
    out: String,
    y: f32,
    count: usize,
    links: Vec<(ObjectId, Rect, String)>,
    outline: Vec<(String, u16, ObjectId, Option<turbopdf_cos::Object>)>,
}

/// Parola con stile; gli spazi stanno fra una e l'altra.
struct Word {
    parts: Vec<(Style, f32, [u8; 3], Option<String>, String)>,
    brk: bool,
}

fn words(runs: &[Run]) -> Vec<Word> {
    let mut out: Vec<Word> = vec![Word { parts: vec![], brk: false }];
    for r in runs {
        for (i, piece) in r.text.split_inclusive([' ', '\n']).enumerate() {
            let _ = i;
            let t = piece.trim_end_matches([' ', '\n']);
            if !t.is_empty() { out.last_mut().unwrap().parts.push((style(r), r.size, r.color, r.link.clone(), t.into())) }
            if piece.len() > t.len() { let brk = piece.ends_with('\n'); if brk || !out.last().unwrap().parts.is_empty() { out.last_mut().unwrap().brk |= brk; out.push(Word { parts: vec![], brk: false }) } }
        }
    }
    out.retain(|w| !w.parts.is_empty() || w.brk);
    out
}

impl Paper<'_, '_> {
    fn new_page(&mut self) -> Result<()> {
        self.flush()?;
        self.page = pages::insert_blank(self.tx, self.count, self.size)?;
        self.count += 1;
        self.y = self.size.1 - MARGIN;
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        if self.count == 0 { return Ok(()) }
        for t in self.sets.values() { self.tx.page_resource(self.page, "Font", &t.resources())? }
        let s = std::mem::take(&mut self.out);
        self.tx.wrap_content(self.page, s, false)
    }
    fn need(&mut self, h: f32) -> Result<()> {
        if self.y - h < MARGIN && self.y < self.size.1 - MARGIN - 1.0 { self.new_page()? }
        Ok(())
    }
    fn w(&self, w: &Word) -> f32 {
        w.parts.iter().map(|p| self.sets[&p.0].width(&p.4) * p.1).sum()
    }
    /// Righe che stanno in `width`, con la loro altezza.
    fn wrap(&self, runs: &[Run], width: f32) -> Vec<(Vec<Word>, f32)> {
        let (mut lines, mut line, mut used) = (Vec::new(), Vec::new(), 0.0);
        let high = |l: &[Word]| l.iter().flat_map(|w| w.parts.iter().map(|p| p.1)).fold(0.0, f32::max).max(6.0) * 1.38;
        for mut w in words(runs) {
            // una parola più larga della riga si spezza
            while self.w(&w) > width && w.parts.len() == 1 && w.parts[0].4.chars().count() > 1 {
                let p = &mut w.parts[0];
                let set = &self.sets[&p.0];
                let mut cut = p.4.len();
                while set.width(&p.4[..cut]) * p.1 > width && p.4[..cut].chars().count() > 1 { cut = p.4[..cut].char_indices().last().unwrap().0 }
                let rest = p.4.split_off(cut);
                let head = Word { parts: vec![p.clone()], brk: false };
                p.4 = rest;
                if !line.is_empty() { let l = std::mem::take(&mut line); let h = high(&l); lines.push((l, h)) }
                let l = vec![head]; let h = high(&l); lines.push((l, h));
                used = 0.0;
            }
            let (ww, gap) = (self.w(&w), w.parts.first().map_or(0.0, |p| p.1 * 0.26));
            if !line.is_empty() && used + gap + ww > width { let l = std::mem::take(&mut line); let h = high(&l); lines.push((l, h)); used = 0.0 }
            used += ww + if line.is_empty() { 0.0 } else { gap };
            let brk = w.brk;
            line.push(w);
            if brk { let l = std::mem::take(&mut line); let h = high(&l); lines.push((l, h)); used = 0.0 }
        }
        if !line.is_empty() { let h = high(&line); lines.push((line, h)) }
        lines
    }
    fn line(&mut self, l: &[Word], x: f32, y: f32) {
        let mut x = x;
        for (i, w) in l.iter().enumerate() {
            if i > 0 { x += w.parts.first().map_or(0.0, |p| p.1 * 0.26) }
            for (st, size, c, link, t) in &w.parts {
                let set = &self.sets[st];
                let ww = set.width(t) * size;
                // lo spazio fa parte del testo, così copia e ricerca trovano parole separate
                let shown = if i + 1 < l.len() { format!("{t} ") } else { t.clone() };
                self.out += &format!("{} {} {} rg BT {} {} Td {} ET\n", n(c[0] as f32 / 255.0), n(c[1] as f32 / 255.0), n(c[2] as f32 / 255.0), n(x), n(y), set.show(&shown, *size));
                if let Some(u) = link { self.links.push((self.page, Rect::new(x, y - size * 0.25, x + ww, y + size), u.clone())) }
                x += ww;
            }
        }
    }
    fn para(&mut self, runs: &[Run], left: f32, right: f32, align: Align) -> Result<()> {
        let width = self.size.0 - left - right;
        for (l, h) in self.wrap(runs, width) {
            self.need(h)?;
            let used: f32 = l.iter().map(|w| self.w(w)).sum::<f32>() + l.iter().skip(1).map(|w| w.parts.first().map_or(0.0, |p| p.1 * 0.26)).sum::<f32>();
            let x = left + match align { Align::Left => 0.0, Align::Center => (width - used) / 2.0, Align::Right => width - used };
            self.line(&l, x, self.y - h * 0.76);
            self.y -= h;
        }
        Ok(())
    }
}

/// Crea il documento; `size` è il foglio in punti.
pub fn pdf(f: &Flow, size: (f32, f32)) -> Result<Editor> {
    let mut e = Editor::blank();
    e.run("Crea", |tx| {
        // un solo sottoinsieme per stile, con tutti i caratteri del documento
        let mut chars: BTreeMap<Style, String> = BTreeMap::new();
        let base = Run { size: f.body, ..Run::default() };
        chars.entry(style(&base)).or_default().push_str("•0123456789.");
        let mut eat = |r: &[Run]| r.iter().for_each(|r| chars.entry(style(r)).or_default().push_str(&r.text));
        for b in f.pages.iter().flat_map(|p| &p.blocks) {
            match &b.kind {
                Kind::Heading(_, r) | Kind::Para(r, _) | Kind::Quote(r) => eat(r),
                Kind::List { items, .. } => items.iter().for_each(|i| eat(&i.1)),
                Kind::Table(t) => t.iter().flatten().for_each(|c| eat(c)),
                Kind::Code(c) => eat(&[Run { text: c.replace(' ', "\u{a0}"), mono: true, ..Run::default() }]),
                _ => {}
            }
        }
        let mut sets = BTreeMap::new();
        for (i, (s, t)) in chars.into_iter().enumerate() {
            sets.insert(s, Typeset::new(tx, &Look { bold: s.0, italic: s.1, mono: s.2, serif: s.3, family: String::new() }, &t, &format!("F{i}x"))?);
        }
        let mut p = Paper { tx, sets, size, page: (0, 0), out: String::new(), y: 0.0, count: 0, links: vec![], outline: vec![] };
        p.new_page()?;
        for b in f.pages.iter().flat_map(|p| &p.blocks) {
            match &b.kind {
                Kind::Heading(l, r) => {
                    p.y -= 8.0;
                    // un titolo non resta solo in fondo alla pagina
                    p.need(r.first().map_or(12.0, |r| r.size) * 1.4 + 40.0)?;
                    p.outline.push((plain(r), *l as u16 - 1, p.page, None));
                    p.para(r, MARGIN, MARGIN, Align::Left)?;
                    p.y -= 4.0;
                }
                Kind::Para(r, a) => { p.para(r, MARGIN, MARGIN, *a)?; p.y -= 7.0 }
                Kind::Quote(r) => { p.para(r, MARGIN + 22.0, MARGIN + 22.0, Align::Left)?; p.y -= 7.0 }
                Kind::List { ordered, items } => {
                    let mut counters = [0usize; 8];
                    for (l, r) in items {
                        let l = (*l as usize).min(7);
                        counters[l] += 1;
                        counters[l + 1..].fill(0);
                        let mark = if *ordered { format!("{}.", counters[l]) } else { "•".into() };
                        let x = MARGIN + 18.0 + 18.0 * l as f32;
                        p.need(f.body * 1.4)?;
                        let y = p.y - f.body * 1.38 * 0.76;
                        let w = words(&[Run { text: mark, ..base.clone() }]);
                        p.line(&w, x - 14.0, y);
                        p.para(r, x + if *ordered { 6.0 } else { 0.0 }, MARGIN, Align::Left)?;
                        p.y -= 2.0;
                    }
                    p.y -= 6.0;
                }
                Kind::Code(c) => {
                    for l in c.lines() { p.para(&[Run { text: if l.is_empty() { " ".into() } else { l.replace(' ', "\u{a0}") }, mono: true, size: f.body * 0.88, ..Run::default() }], MARGIN + 8.0, MARGIN, Align::Left)? }
                    p.y -= 8.0;
                }
                Kind::Rule => { p.need(14.0)?; p.out += &format!("0.7 G 0.6 w {} {} m {} {} l S\n", n(MARGIN), n(p.y - 6.0), n(size.0 - MARGIN), n(p.y - 6.0)); p.y -= 14.0 }
                Kind::Picture { w, h, rgba } => {
                    let room = (size.0 - 2.0 * MARGIN, size.1 - 2.0 * MARGIN);
                    let k = (room.0 / *w as f32).min(room.1 / *h as f32).min(0.75);
                    let (iw, ih) = (*w as f32 * k, *h as f32 * k);
                    p.need(ih)?;
                    let id = annot::image_object(p.tx, *w, *h, rgba)?;
                    let name = format!("I{}", id.0);
                    p.tx.page_resource(p.page, "XObject", &dictionary! { name.as_str() => id })?;
                    p.out += &format!("q {} 0 0 {} {} {} cm /{name} Do Q\n", n(iw), n(ih), n(MARGIN), n(p.y - ih));
                    p.y -= ih + 10.0;
                }
                Kind::Table(rows) => {
                    let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    // larghezze proporzionali al contenuto, con un minimo
                    let room = size.0 - 2.0 * MARGIN;
                    let want: Vec<f32> = (0..cols).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|c| plain(c).chars().count() as f32).fold(3.0, f32::max).min(60.0)).collect();
                    let sum: f32 = want.iter().sum();
                    let wide: Vec<f32> = want.iter().map(|w| room * (0.25 / cols as f32 + 0.75 * w / sum)).collect();
                    for r in rows {
                        let cells: Vec<_> = (0..cols).map(|c| p.wrap(r.get(c).map_or(&[], Vec::as_slice), wide[c] - 8.0)).collect();
                        let h = cells.iter().map(|l| l.iter().map(|l| l.1).sum::<f32>()).fold(f.body * 1.4, f32::max) + 6.0;
                        p.need(h)?;
                        let (mut x, top) = (MARGIN, p.y);
                        for (c, lines) in cells.into_iter().enumerate() {
                            p.out += &format!("0.65 G 0.5 w {} {} {} {} re S\n", n(x), n(top - h), n(wide[c]), n(h));
                            let mut y = top - 3.0;
                            for (l, lh) in lines { p.line(&l, x + 4.0, y - lh * 0.76); y -= lh }
                            x += wide[c];
                        }
                        p.y -= h;
                    }
                    p.y -= 10.0;
                }
            }
        }
        p.flush()?;
        let (links, outline) = (std::mem::take(&mut p.links), std::mem::take(&mut p.outline));
        for (page, r, u) in links { if ["https://", "http://", "mailto:"].iter().any(|s| u.starts_with(s)) { overlay::link(tx, page, r, Some(&u), None)? } }
        if !outline.is_empty() { pages::append_outline(tx, &outline)? }
        let info = tx.add(dictionary! { "Title" => turbopdf_cos::util::text(&f.title), "Producer" => "turboPDF", "CreationDate" => turbopdf_cos::util::date() });
        tx.trailer_mut().set("Info", info);
        Ok(())
    })?;
    Ok(e)
}
