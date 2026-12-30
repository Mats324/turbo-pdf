//! Testo di una pagina: selezione e ricerca, senza tornare al worker.
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::{PageGeom, Rect};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Char {
    pub c: char,
    pub rect: Rect,
    pub size: f32,
    /// Indice in [`PageText::fonts`].
    pub font: u16,
    pub color: [u8; 3],
    /// Spazi e a capo aggiunti dal motore, assenti nel PDF.
    pub made: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Font {
    pub name: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub serif: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageText {
    pub geom: PageGeom,
    pub chars: Vec<Char>,
    pub fonts: Vec<Font>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FindOptions {
    pub case: bool,
    pub whole_word: bool,
}

/// Minuscole senza accenti, così "perche" trova "perché".
fn fold(c: char, case: bool) -> char {
    let c = if case { c } else { c.to_lowercase().next().unwrap_or(c) };
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        '\u{2010}'..='\u{2014}' => '-',
        c => c,
    }
}

fn expand(c: char) -> &'static str {
    match c {
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬀ' => "ff",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        _ => "",
    }
}

impl PageText {
    pub fn text(&self, r: Range<usize>) -> String {
        let s: String = self.chars[r.start.min(self.chars.len())..r.end.min(self.chars.len())].iter().map(|c| c.c).collect();
        s.replace("\r\n", "\n").replace('\u{2}', "-").replace('\u{fffe}', "")
    }
    pub fn all(&self) -> String {
        self.text(0..self.chars.len())
    }

    /// Rettangoli di un intervallo, uno per riga.
    pub fn rects(&self, r: Range<usize>) -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        for c in &self.chars[r.start.min(self.chars.len())..r.end.min(self.chars.len())] {
            if c.rect.is_empty() || c.c == '\r' || c.c == '\n' {
                continue;
            }
            match out.last_mut() {
                Some(l) if same_line(l, &c.rect) => *l = l.union(&c.rect),
                _ => out.push(c.rect),
            }
        }
        out
    }

    /// Indice del carattere sotto il punto, o del più vicino sulla stessa riga.
    pub fn nearest(&self, x: f32, y: f32) -> Option<usize> {
        self.chars
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.rect.is_empty())
            .map(|(i, c)| {
                let dx = (c.rect.l - x).max(x - c.rect.r).max(0.0);
                let dy = (c.rect.b - y).max(y - c.rect.t).max(0.0);
                (i, dy * 8.0 + dx)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.nearest(x, y).filter(|i| self.chars[*i].rect.inflate(2.0).contains(x, y))
    }
    pub fn word(&self, i: usize) -> Range<usize> {
        let ok = |c: &Char| c.c.is_alphanumeric() || matches!(c.c, '\'' | '’' | '_' | '-');
        if self.chars.get(i).is_none_or(|c| !ok(c)) {
            return i..(i + 1).min(self.chars.len());
        }
        let a = self.chars[..i].iter().rposition(|c| !ok(c)).map_or(0, |p| p + 1);
        let b = self.chars[i..].iter().position(|c| !ok(c)).map_or(self.chars.len(), |p| i + p);
        a..b
    }

    pub fn find(&self, query: &str, o: FindOptions) -> Vec<Range<usize>> {
        let q: Vec<char> = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(|c| fold(c, o.case)).collect();
        if q.is_empty() {
            return Vec::new();
        }
        // testo ripulito: spazi e a capo contano come uno spazio, le parole spezzate a fine riga si riuniscono
        let mut t: Vec<(char, usize)> = Vec::with_capacity(self.chars.len());
        let mut i = 0;
        while i < self.chars.len() {
            let c = self.chars[i].c;
            if c == '\u{2}' || c == '\u{fffe}' {
                i += 1;
                while self.chars.get(i).is_some_and(|c| c.c.is_whitespace()) {
                    i += 1;
                }
                continue;
            }
            if c.is_whitespace() {
                if t.last().is_some_and(|l| l.0 != ' ') {
                    t.push((' ', i));
                }
            } else if !expand(c).is_empty() {
                t.extend(expand(c).chars().map(|e| (e, i)));
            } else {
                t.push((fold(c, o.case), i));
            }
            i += 1;
        }
        let mut out = Vec::new();
        let mut at = 0;
        while at + q.len() <= t.len() {
            if t[at..at + q.len()].iter().zip(&q).all(|(a, b)| a.0 == *b) {
                let edge = |i: Option<usize>| i.and_then(|i| t.get(i)).is_none_or(|c| !c.0.is_alphanumeric());
                if !o.whole_word || (edge(at.checked_sub(1)) && edge(Some(at + q.len()))) {
                    out.push(t[at].1..t[at + q.len() - 1].1 + 1);
                    at += q.len();
                    continue;
                }
            }
            at += 1;
        }
        out
    }
}

pub fn same_line(a: &Rect, b: &Rect) -> bool {
    let overlap = a.t.min(b.t) - a.b.max(b.b);
    overlap > 0.5 * a.h().min(b.h()) && b.l > a.l - 2.0 && b.l - a.r < 3.0 * a.h().max(b.h())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(s: &str) -> PageText {
        let mut x = 0.0;
        let chars = s.chars().map(|c| { x += 5.0; Char { c, rect: Rect::new(x, 0.0, x + 5.0, 10.0), size: 10.0, font: 0, color: [0; 3], made: false } }).collect();
        PageText { geom: PageGeom { crop: Rect::new(0.0, 0.0, 500.0, 500.0), rot: 0 }, chars, fonts: vec![] }
    }
    #[test]
    fn search_ignores_accents_case_and_line_breaks() {
        let p = page("Il Perché\r\ndella cosa");
        assert_eq!(p.find("perche della", FindOptions::default()), vec![3..16]);
        assert!(p.find("perche", FindOptions { case: true, whole_word: false }).is_empty());
    }
    #[test]
    fn search_joins_words_split_by_a_hyphen() {
        assert_eq!(page("docu\u{2}\r\nmento").find("documento", FindOptions::default()).len(), 1);
    }
    #[test]
    fn whole_word_rejects_partial_matches() {
        let o = FindOptions { whole_word: true, case: false };
        assert_eq!(page("security cybersecurity").find("security", o), vec![0..8]);
    }
    #[test]
    fn ligatures_match_plain_letters() {
        assert_eq!(page("ﬁne").find("fine", FindOptions::default()), vec![0..3]);
    }
}
