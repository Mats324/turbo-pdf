//! Lettura dei content stream mantenendo la posizione di ogni operatore: si riscrive solo ciò che cambia.
use std::ops::Range;

/// Operatore con gli intervalli di byte di operandi e operatore.
pub struct Op<'a> {
    pub name: &'a [u8],
    pub args: Vec<Range<usize>>,
    pub span: Range<usize>,
}

pub fn is_space(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
pub fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// Fine del token che inizia in `i`.
pub fn token(s: &[u8], mut i: usize) -> usize {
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

pub fn operators(s: &[u8]) -> Vec<Op<'_>> {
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

pub fn string_bytes(t: &[u8]) -> Vec<u8> {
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
        if i >= t.len() {
            break;
        }
        match t[i] {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'\r' => i += (t.get(i + 1) == Some(&b'\n')) as usize,
            b'\n' => {}
            b'0'..=b'7' => {
                let mut v = 0u32;
                let mut n = 0;
                while n < 3 && t.get(i).is_some_and(|c| (b'0'..=b'7').contains(c)) {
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

impl Op<'_> {
    pub fn num(&self, s: &[u8], i: usize) -> f32 {
        self.args.get(i).and_then(|r| std::str::from_utf8(&s[r.clone()]).ok()).and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }
    pub fn nums(&self, s: &[u8]) -> Vec<f32> {
        (0..self.args.len()).map(|i| self.num(s, i)).collect()
    }
    /// Operando di tipo nome, senza barra e con gli escape risolti.
    pub fn name_arg(&self, s: &[u8], i: usize) -> Vec<u8> {
        self.args.get(i).map(|r| name(&s[r.clone()])).unwrap_or_default()
    }
}

pub fn name(t: &[u8]) -> Vec<u8> {
    let t = t.strip_prefix(b"/").unwrap_or(t);
    let mut out = Vec::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        if t[i] == b'#' && i + 2 < t.len() && let (Some(a), Some(b)) = (hex(t[i + 1]), hex(t[i + 2])) {
            out.push(a << 4 | b);
            i += 3;
        } else {
            out.push(t[i]);
            i += 1;
        }
    }
    out
}

/// Matrice PDF `[a b c d e f]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [f32; 6]);

impl Matrix {
    pub const ID: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn from(v: &[f32]) -> Self {
        v.try_into().map_or(Self::ID, Self)
    }
    /// Prima `self`, poi `o`.
    pub fn then(&self, o: &Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, o.0);
        Self([a * g + b * i, a * h + b * j, c * g + d * i, c * h + d * j, e * g + f * i + k, e * h + f * j + l])
    }
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
    pub fn invert(&self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        (det.abs() > 1e-9).then(|| Self([d / det, -b / det, -c / det, a / det, (c * f - d * e) / det, (b * e - a * f) / det]))
    }
    pub fn rect(&self, r: &turbopdf_core::Rect) -> turbopdf_core::Rect {
        let p = [self.apply(r.l, r.b), self.apply(r.r, r.b), self.apply(r.l, r.t), self.apply(r.r, r.t)];
        p[1..].iter().fold(turbopdf_core::Rect::new(p[0].0, p[0].1, p[0].0, p[0].1), |q, p| q.union(&turbopdf_core::Rect { l: p.0, b: p.1, r: p.0, t: p.1 }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans_cover_operands_and_operator() {
        let s = b"q 1 0 0 1 5 5 cm /F1 12 Tf [(a\\)b) -20 <41>] TJ Q";
        let o = operators(s);
        let names: Vec<_> = o.iter().map(|o| std::str::from_utf8(o.name).unwrap()).collect();
        assert_eq!(names, ["q", "cm", "Tf", "TJ", "Q"]);
        assert_eq!(&s[o[3].span.clone()], b"[(a\\)b) -20 <41>] TJ");
        assert_eq!(o[1].nums(s), [1.0, 0.0, 0.0, 1.0, 5.0, 5.0]);
    }
    #[test]
    fn inline_images_are_one_operator() {
        let s = b"BI /W 1 /H 1 ID \x00Q q\x01 EI Q";
        assert_eq!(operators(s).last().unwrap().name, b"Q");
        assert_eq!(operators(s).len(), 3);
    }
    #[test]
    fn broken_streams_do_not_panic() {
        for s in [&b"(abc"[..], b"[(a", b"<<", b"<4", b"\\", b"(\\", b"BI ID", b"%", b"/", b"(a\\7", b">>", b"]"] {
            operators(s).iter().for_each(|o| { o.nums(s); });
            if !s.is_empty() { string_bytes(s); }
        }
    }
    #[test]
    fn matrices_invert() {
        let m = Matrix([2.0, 0.0, 0.0, 3.0, 5.0, 7.0]);
        let (x, y) = m.apply(4.0, 6.0);
        let (x, y) = m.invert().unwrap().apply(x, y);
        assert!((x - 4.0).abs() < 1e-4 && (y - 6.0).abs() < 1e-4);
        assert_eq!(m.then(&Matrix::ID), m);
    }
}
