//! Dal testo posizionato di una pagina alla sua struttura: colonne, paragrafi, titoli, elenchi, tabelle.
use std::collections::{BTreeMap, HashMap};

use turbopdf_core::page::Picture;
use turbopdf_core::{Link, LinkTarget, PageObjects, PageText, Rect};

use crate::{Align, Block, Flow, Kind, Page, Run, hits, plain};

/// Pagina letta dal motore PDF.
pub struct Input {
    pub text: PageText,
    pub objects: PageObjects,
    pub links: Vec<Link>,
    /// Disegni vettoriali già resi come immagine: ciò che contengono non si legge una seconda volta.
    pub figures: Vec<Picture>,
}

/// Riga nello spazio di chi legge, y verso il basso.
#[derive(Clone, Debug)]
struct Line {
    x: f32,
    y: f32,
    r: f32,
    b: f32,
    size: f32,
    runs: Vec<Run>,
    /// Pezzi separati da vuoti larghi: possibili celle.
    cells: Vec<(f32, f32, Vec<Run>)>,
}

fn push(runs: &mut Vec<Run>, r: Run) {
    match runs.last_mut() {
        Some(l) if (l.bold, l.italic, l.mono, l.color, &l.link) == (r.bold, r.italic, r.mono, r.color, &r.link) && (l.size - r.size).abs() < 0.6 => l.text += &r.text,
        // uno spazio non merita uno stile suo
        Some(l) if r.text.trim().is_empty() => l.text += &r.text,
        _ => runs.push(r),
    }
}
/// Molti PDF scrivono l'accento come segno a sé, prima della lettera: «na¨ıve» torna «naïve».
fn compose(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    let mark = |c| Some(match c { '´' => '\u{301}', 'ˆ' => '\u{302}', '˜' => '\u{303}', '¨' => '\u{308}', '˚' => '\u{30a}', 'ˇ' => '\u{30c}', '¸' => '\u{327}', _ => return None });
    let mut out = String::with_capacity(s.len());
    let mut c = s.chars().peekable();
    while let Some(a) = c.next() {
        if let (Some(m), Some(n)) = (mark(a), c.peek().copied()) {
            let base = match n { 'ı' => 'i', 'ȷ' => 'j', n => n };
            let joined: String = [base, m].iter().collect::<String>().nfc().collect();
            // solo se esiste davvero una lettera con quell'accento
            if n.is_alphabetic() && joined.chars().count() == 1 { out += &joined; c.next(); continue }
        }
        out.push(a);
    }
    out
}

/// Zone della pagina occupate da disegni: gruppi di tracciati curvi od obliqui e di immagini che si toccano.
pub fn figures(o: &PageObjects, page: Rect) -> Vec<Rect> {
    const CELL: f32 = 5.0;
    let (w, h) = ((page.w() / CELL).ceil() as usize + 1, (page.h() / CELL).ceil() as usize + 1);
    if w * h > 4_000_000 { return Vec::new() }
    let parts: Vec<(Rect, u32)> = o.drawings.iter().map(|r| (*r, 2)).chain(o.pictures.iter().map(|p| (p.rect, 1))).chain(o.rules.iter().map(|r| (*r, 0))).filter_map(|(r, k)| Some((r.intersect(&page)?, k))).filter(|(r, _)| r.w() * r.h() < 0.6 * page.w() * page.h()).collect();
    let cells = |r: &Rect| { let x = |v: f32| ((v - page.l) / CELL) as usize; let y = |v: f32| ((v - page.b) / CELL) as usize; (x(r.l).min(w - 1)..=x(r.r).min(w - 1), y(r.b).min(h - 1)..=y(r.t).min(h - 1)) };
    // gruppi di caselle vicine: il costo non dipende da quanti tracciati si toccano
    let mut group = vec![0u32; w * h];
    for (r, _) in &parts { let (x, y) = cells(r); for y in y { group[y * w + x.start()..=y * w + x.end()].fill(u32::MAX) } }
    let (mut n, mut todo) = (0, Vec::new());
    for i in 0..group.len() {
        if group[i] != u32::MAX { continue }
        n += 1;
        group[i] = n;
        todo.push(i);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            for (a, b) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if a < w && b < h && group[b * w + a] == u32::MAX { group[b * w + a] = n; todo.push(b * w + a) }
            }
        }
    }
    let mut found: BTreeMap<u32, (Rect, u32)> = BTreeMap::new();
    for (r, k) in &parts {
        let (x, y) = cells(r);
        let e = found.entry(group[y.start() * w + x.start()]).or_insert((*r, 0));
        e.0 = Rect::new(e.0.l.min(r.l), e.0.b.min(r.b), e.0.r.max(r.r), e.0.t.max(r.t));
        e.1 += k;
    }
    let mut out: Vec<Rect> = found.into_values().filter(|(r, k)| *k >= 10 && r.w() > 50.0 && r.h() > 30.0 && r.w() * r.h() < 0.85 * page.w() * page.h()).map(|f| f.0).collect();
    // pezzi dello stesso disegno
    let mut i = 0;
    while i < out.len() {
        match (i + 1..out.len()).find(|j| out[i].inflate(12.0).intersect(&out[*j]).is_some()) {
            Some(j) => { let b = out.swap_remove(j); let a = &mut out[i]; *a = Rect::new(a.l.min(b.l), a.b.min(b.b), a.r.max(b.r), a.t.max(b.t)); i = 0 }
            None => i += 1,
        }
    }
    out
}

fn trim(runs: &mut Vec<Run>) {
    for r in runs.iter_mut() { if !r.text.is_ascii() { r.text = compose(&r.text) } }
    if let Some(r) = runs.first_mut() { r.text = r.text.trim_start().into() }
    if let Some(r) = runs.last_mut() { r.text = r.text.trim_end().into() }
    runs.retain(|r| !r.text.is_empty());
}

fn lines(p: &Input, skip: &dyn Fn(usize) -> bool) -> Vec<Line> {
    let t = &p.text;
    let mut out: Vec<Line> = Vec::new();
    // `broken`: il motore ha chiuso la riga, ma un apice subito accanto ne fa ancora parte
    let (mut open, mut broken) = (false, false);
    let standing = upright(p);
    for (i, c) in t.chars.iter().enumerate() {
        if c.c == '\n' || c.c == '\r' {
            broken = true;
            continue;
        }
        if standing.contains(&i) || skip(i) || (c.rect.is_empty() && !c.c.is_whitespace()) {
            continue;
        }
        let v = t.geom.rect_to_view(&c.rect);
        let f = t.fonts.get(c.font as usize);
        let link = p.links.iter().find(|l| { let q = c.rect.center(); hits(&l.rect, q.0, q.1) }).and_then(|l| if let LinkTarget::Uri(u) = &l.target { Some(u.clone()) } else { None });
        let ch = match c.c { '\u{2}' | '\u{ad}' | '\u{fffe}' => "-".to_string(), '\u{a0}' => " ".into(), c => c.to_string() };
        // alcuni programmi dichiarano corpo 1 e ingrandiscono con la matrice: allora vale l'altezza vista
        let size = if v.3 <= 0.5 { c.size } else if c.size.abs() < 2.5 && v.3 > 1.5 * c.size.abs() { v.3 * 1.35 } else { c.size.abs().min(v.3 * 1.4) };
        let run = Run { text: ch, bold: f.is_some_and(|f| f.bold), italic: f.is_some_and(|f| f.italic), mono: f.is_some_and(|f| f.mono), serif: f.is_some_and(|f| f.serif), size, color: c.color, link };
        if c.c.is_whitespace() {
            if open && !broken && let Some(l) = out.last_mut() {
                push(&mut l.runs, run.clone());
                if let Some(k) = l.cells.last_mut() { push(&mut k.2, run) }
            }
            continue;
        }
        let same = open && out.last().is_some_and(|l| { let o = l.b.min(v.1 + v.3) - l.y.max(v.1); o > 0.4 * v.3.min(l.b - l.y) && v.0 > l.r - v.3 * 0.7 && v.0 - l.r < if broken { 0.7 * v.3.max(l.size) } else { 25.0 * v.3 } });
        broken = false;
        if !same {
            out.push(Line { x: v.0, y: v.1, r: v.0 + v.2, b: v.1 + v.3, size, runs: vec![run.clone()], cells: vec![(v.0, v.0 + v.2, vec![run])] });
            open = true;
            continue;
        }
        let l = out.last_mut().unwrap();
        if v.0 - l.r > 1.0 * v.3.max(l.size) {
            l.cells.push((v.0, v.0 + v.2, vec![run.clone()]));
            push(&mut l.runs, Run { text: " ".into(), ..run.clone() });
        } else {
            let k = l.cells.last_mut().unwrap();
            k.1 = v.0 + v.2;
            push(&mut k.2, run.clone());
        }
        push(&mut l.runs, run);
        (l.r, l.y, l.b, l.size) = (l.r.max(v.0 + v.2), l.y.min(v.1), l.b.max(v.1 + v.3), l.size.max(size));
    }
    for l in &mut out {
        trim(&mut l.runs);
        l.cells.iter_mut().for_each(|c| trim(&mut c.2));
        l.cells.retain(|c| !c.2.is_empty());
    }
    out.retain(|l| !l.runs.is_empty());
    out
}

/// Caratteri di scritte verticali: ognuno sta sopra o sotto il precedente, non accanto.
fn upright(p: &Input) -> std::collections::HashSet<usize> {
    let (g, mut out, mut run) = (&p.text.geom, std::collections::HashSet::new(), Vec::new());
    let mut last: Option<(usize, (f32, f32, f32, f32))> = None;
    let close = |run: &mut Vec<usize>, out: &mut std::collections::HashSet<usize>| { if run.len() > 5 { out.extend(run.iter()) } run.clear() };
    for (i, c) in p.text.chars.iter().enumerate() {
        if c.rect.is_empty() || c.c.is_whitespace() { continue }
        let v = g.rect_to_view(&c.rect);
        if let Some((k, q)) = last {
            let (dx, dy) = ((v.0 + v.2 / 2.0 - q.0 - q.2 / 2.0).abs(), (v.1 + v.3 / 2.0 - q.1 - q.3 / 2.0).abs());
            if dx < 0.6 * v.2.max(q.2) && dy > 0.35 * v.3.min(q.3) && dy < 3.0 * v.3.max(q.3) && i - k < 4 {
                if run.is_empty() { run.push(k) }
                run.push(i);
            } else { close(&mut run, &mut out) }
        }
        last = Some((i, v));
    }
    close(&mut run, &mut out);
    out
}

/// Tabelle con bordi: griglie formate da linee che si incrociano.
fn grids(p: &Input) -> Vec<(Rect, Vec<f32>, Vec<f32>)> {
    let g = &p.text.geom;
    let (mut hs, mut vs): (Vec<Rect>, Vec<Rect>) = (Vec::new(), Vec::new());
    for r in &p.objects.rules {
        let v = g.rect_to_view(r);
        let q = Rect::new(v.0, v.1, v.0 + v.2, v.1 + v.3);
        if q.w() > 8.0 && q.h() < 2.5 { hs.push(q) } else if q.h() > 5.0 && q.w() < 2.5 { vs.push(q) }
    }
    // componenti collegate di linee che si toccano
    let all: Vec<Rect> = hs.iter().chain(&vs).copied().collect();
    let mut group: Vec<usize> = (0..all.len()).collect();
    fn root(g: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while g[i] != i { g[i] = g[g[i]]; i = g[i] }
        i
    }
    for i in 0..hs.len() {
        for j in hs.len()..all.len() {
            if all[i].inflate(1.5).intersect(&all[j].inflate(1.5)).is_some() {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let mut by: BTreeMap<usize, (Vec<f32>, Vec<f32>)> = BTreeMap::new();
    for (i, r) in all.iter().enumerate() {
        let k = root(&mut group, i);
        let e = by.entry(k).or_default();
        if i < hs.len() { e.1.push(r.center().1) } else { e.0.push(r.center().0) }
    }
    let uniq = |mut v: Vec<f32>| { v.sort_by(f32::total_cmp); v.dedup_by(|a, b| (*a - *b).abs() < 3.0); v };
    by.into_values().map(|(x, y)| (uniq(x), uniq(y))).filter(|(x, y)| x.len() > 2 && y.len() > 2 && (x.len() - 1) * (y.len() - 1) >= 4).map(|(x, y)| (Rect::new(x[0], y[0], x[x.len() - 1], y[y.len() - 1]), x, y)).collect()
}

fn ruled(p: &Input, grid: &(Rect, Vec<f32>, Vec<f32>)) -> Vec<Vec<Vec<Run>>> {
    let (_, xs, ys) = grid;
    let slot = |v: &[f32], a: f32| v.windows(2).position(|w| a >= w[0] && a <= w[1]);
    let g = &p.text.geom;
    let mut map: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    let mut last = None;
    for (i, c) in p.text.chars.iter().enumerate() {
        if c.rect.is_empty() {
            if let Some(k) = last { map.entry(k).or_default().push(i) }
            continue;
        }
        let v = g.rect_to_view(&c.rect);
        last = slot(ys, v.1 + v.3 / 2.0).zip(slot(xs, v.0 + v.2 / 2.0));
        if let Some(k) = last { map.entry(k).or_default().push(i) }
    }
    let mut rows: Vec<Vec<Vec<Run>>> = (0..ys.len() - 1).map(|r| (0..xs.len() - 1).map(|c| {
        let Some(ids) = map.get(&(r, c)) else { return Vec::new() };
        let set: std::collections::HashSet<usize> = ids.iter().copied().collect();
        let mut out = Vec::new();
        for l in lines(p, &|i| !set.contains(&i)) {
            if !out.is_empty() { push(&mut out, Run { text: " ".into(), ..Run::default() }) }
            l.runs.into_iter().for_each(|r| push(&mut out, r));
        }
        out
    }).collect()).collect();
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    let used: Vec<bool> = (0..xs.len() - 1).map(|c| rows.iter().any(|r| !r[c].is_empty())).collect();
    for r in &mut rows {
        let mut i = 0;
        r.retain(|_| { i += 1; used[i - 1] });
    }
    rows
}

/// Tabelle senza bordi: righe consecutive con gli stessi vuoti verticali.
fn aligned(ls: &[Line]) -> Option<(usize, Vec<f32>, Vec<Vec<Vec<Run>>>)> {
    // un listato ha rientri e numeri di riga allineati, ma non è una tabella
    let n = ls.iter().take_while(|l| l.cells.len() > 1 && !l.runs.iter().all(|r| r.mono)).count();
    if n < 3 {
        return None;
    }
    // colonne: intervalli coperti da almeno una cella, uniti se si sovrappongono
    let mut cols: Vec<(f32, f32)> = Vec::new();
    let mut all: Vec<(f32, f32)> = ls[..n].iter().flat_map(|l| l.cells.iter().map(|c| (c.0, c.1))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for c in all {
        match cols.last_mut() {
            Some(l) if c.0 < l.1 + 2.0 => l.1 = l.1.max(c.1),
            _ => cols.push(c),
        }
    }
    let full = ls[..n].iter().filter(|l| l.cells.len() * 3 >= cols.len() * 2).count();
    if cols.len() < 2 || full * 3 < n * 2 || (cols.len() == 2 && ls[..n].iter().any(|l| l.cells[0].1 - l.cells[0].0 > 260.0)) {
        return None;
    }
    let mut xs = vec![cols[0].0 - 1.0];
    xs.extend(cols.windows(2).map(|w| (w[0].1 + w[1].0) / 2.0));
    xs.push(cols[cols.len() - 1].1 + 1.0);
    Some((n, xs, ls[..n].iter().map(|l| {
        let mut row = vec![Vec::new(); cols.len()];
        for c in &l.cells {
            let k = cols.iter().position(|q| c.0 >= q.0 - 1.0 && c.0 <= q.1).unwrap_or(0);
            c.2.iter().for_each(|r| push(&mut row[k], r.clone()));
        }
        row
    }).collect()))
}

/// Ordine di lettura: si taglia la pagina dove un vuoto la attraversa, prima in orizzontale poi in verticale.
fn order(mut ls: Vec<Line>, depth: usize, out: &mut Vec<Vec<Line>>) {
    if ls.len() < 2 || depth > 12 {
        if !ls.is_empty() { out.push(ls) }
        return;
    }
    let size = { let mut s: Vec<f32> = ls.iter().map(|l| l.size).collect(); s.sort_by(f32::total_cmp); s[s.len() / 2] };
    // vuoto verticale che separa colonne
    ls.sort_by(|a, b| a.x.total_cmp(&b.x));
    let (mut right, mut best) = (ls[0].r, None);
    for i in 1..ls.len() {
        let gap = ls[i].x - right;
        if gap > 0.8 * size && i >= 3 && ls.len() - i >= 3 && best.is_none_or(|b: (f32, usize)| gap > b.0) { best = Some((gap, i)) }
        right = right.max(ls[i].r);
    }
    if let Some((_, i)) = best {
        let b = ls.split_off(i);
        // due colonne vere si affiancano per un buon tratto
        let span = |v: &[Line]| (v.iter().map(|l| l.y).fold(f32::MAX, f32::min), v.iter().map(|l| l.b).fold(0.0, f32::max));
        let (p, q) = (span(&ls), span(&b));
        if p.1.min(q.1) - p.0.max(q.0) > 3.0 * size {
            order(ls, depth + 1, out);
            order(b, depth + 1, out);
            return;
        }
        ls.extend(b);
    }
    ls.sort_by(|a, b| a.y.total_cmp(&b.y));
    let (mut bottom, mut best) = (ls[0].b, None);
    for i in 1..ls.len() {
        let gap = ls[i].y - bottom;
        if gap > 0.9 * size && best.is_none_or(|b: (f32, usize)| gap > b.0) { best = Some((gap, i)) }
        bottom = bottom.max(ls[i].b);
    }
    match best {
        Some((_, i)) => {
            let b = ls.split_off(i);
            order(ls, depth + 1, out);
            order(b, depth + 1, out);
        }
        None => out.push(ls),
    }
}

/// Pallino o numero a inizio riga: tipo e testo che resta.
fn bullet(l: &[Run]) -> Option<(bool, usize)> {
    let t = plain(l);
    let mut c = t.chars();
    let f = c.next()?;
    if matches!(f, '•' | '◦' | '▪' | '■' | '●' | '○' | '–' | '—' | '·' | '\u{f0b7}' | '\u{f0a7}' | '➢' | '✓') && c.next().is_some_and(char::is_whitespace) {
        return Some((false, 2));
    }
    let head: String = t.chars().take_while(|c| !c.is_whitespace()).collect();
    let body = head.trim_start_matches('(').trim_end_matches([')', '.']);
    let ok = head.len() > body.len() && head.len() <= 5 && t.chars().count() > head.chars().count() + 1 && (body.chars().all(|c| c.is_ascii_digit()) && !body.is_empty() || body.len() == 1 && body.chars().all(char::is_alphabetic));
    ok.then(|| (true, head.chars().count() + 1))
}
fn drop_head(runs: &mut Vec<Run>, mut n: usize) {
    for r in runs.iter_mut() {
        let k = r.text.chars().count().min(n);
        r.text = r.text.chars().skip(k).collect();
        n -= k;
    }
    trim(runs);
}

fn join(into: &mut Vec<Run>, l: Vec<Run>) {
    let hyphen = into.last().is_some_and(|r| r.text.ends_with('-') && r.text.chars().rev().nth(1).is_some_and(char::is_alphabetic)) && l.first().is_some_and(|r| r.text.chars().next().is_some_and(char::is_lowercase));
    let word = |r: Option<&Run>, end: bool| r.map(|r| if end { r.text.rsplit(' ').next().unwrap_or("").to_string() } else { r.text.split(' ').next().unwrap_or("").to_string() }).unwrap_or_default();
    if hyphen && word(into.last(), true).matches('-').count() == 1 && !word(l.first(), false).contains('-') {
        into.last_mut().unwrap().text.pop();
    } else if !hyphen && into.last().is_some_and(|r| !r.text.ends_with(' ')) {
        let r = into.last().unwrap().clone();
        push(into, Run { text: " ".into(), ..r });
    }
    l.into_iter().for_each(|r| push(into, r));
}

fn blocks(ls: Vec<Line>, body: f32, sizes: &[f32], width: f32) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let (left, right) = (ls.iter().map(|l| l.x).fold(f32::MAX, f32::min), ls.iter().map(|l| l.r).fold(0.0, f32::max));
    let mut i = 0;
    while i < ls.len() {
        if let Some((n, xs, rows)) = aligned(&ls[i..]) {
            let r = &ls[i..i + n];
            let (x, x1) = (r.iter().map(|l| l.x).fold(f32::MAX, f32::min), r.iter().map(|l| l.r).fold(0.0, f32::max));
            let mut ys = vec![r[0].y - 1.0];
            ys.extend(r.windows(2).map(|w| (w[0].b + w[1].y) / 2.0));
            ys.push(r[n - 1].b + 1.0);
            out.push(Block { grid: Some((xs, ys)), ..Block::new((x, r[0].y, x1 - x, r[n - 1].b - r[0].y), Kind::Table(rows)) });
            i += n;
            continue;
        }
        let l = &ls[i];
        let bold = l.runs.iter().all(|r| r.bold || r.text.trim().is_empty());
        let big = l.size > 1.14 * body;
        let text = plain(&l.runs);
        let head = (big || bold && l.r - l.x < 0.75 * (right - left).max(200.0) && text.chars().count() < 110 && !text.ends_with(['.', ',', ';', ':'])) && text.chars().any(char::is_alphabetic) && text.chars().count() < 220;
        let mut j = i + 1;
        let near = |p: &Line, q: &Line| q.y - p.b < 0.75 * p.size.max(q.size) && q.y > p.y;
        if head {
            let mut runs = l.runs.clone();
            while j < ls.len() && near(&ls[j - 1], &ls[j]) && (ls[j].size - l.size).abs() < 0.5 && ls[j].runs.iter().all(|r| r.bold == l.runs[0].bold || r.text.trim().is_empty()) && (big || bold) && j - i < 4 {
                join(&mut runs, ls[j].runs.clone());
                j += 1;
            }
            let level = if big { sizes.iter().position(|s| l.size >= s - 0.3).unwrap_or(sizes.len()) as u8 + 1 } else { sizes.len() as u8 + 1 };
            let x1 = ls[i..j].iter().map(|l| l.r).fold(0.0, f32::max);
            out.push(Block::new((l.x, l.y, x1 - l.x, ls[j - 1].b - l.y), Kind::Heading(level.min(6), runs)));
            i = j;
            continue;
        }
        let item = bullet(&l.runs);
        let mut runs = l.runs.clone();
        let (mut x, mut x1) = (l.x, l.r);
        while j < ls.len() {
            let (p, q) = (&ls[j - 1], &ls[j]);
            let first = plain(&q.runs).split(' ').next().unwrap_or("").chars().count() as f32 * q.size * 0.5;
            let short = item.is_none() && right - p.r > first + 0.6 * p.size && (p.x - q.x).abs() < 0.5 * p.size;
            let indent = item.is_none() && j - i > 1 && q.x - ls[j - 1].x > 0.8 * q.size;
            if !near(p, q) || (q.size - p.size).abs() > 0.14 * p.size || bullet(&q.runs).is_some() || short || indent || q.cells.len() > 1 && aligned(&ls[j..]).is_some() || q.runs.iter().all(|r| r.bold) != runs.iter().all(|r| r.bold) && q.runs.iter().all(|r| r.bold) {
                break;
            }
            join(&mut runs, q.runs.clone());
            (x, x1) = (x.min(q.x), x1.max(q.r));
            j += 1;
        }
        let at = (x, l.y, x1 - x, ls[j - 1].b - l.y);
        if let Some((ordered, n)) = item {
            drop_head(&mut runs, n);
            let level = (((l.x - left) / 14.0).round().max(0.0) as u8).min(5);
            match out.last_mut() {
                Some(Block { at: a, kind: Kind::List { ordered: o, items }, rows, .. }) if *o == ordered || level > 0 => {
                    items.push((level, runs));
                    rows.push((at.1, at.1 + at.3));
                    (a.2, a.3) = ((a.0 + a.2).max(at.0 + at.2) - a.0.min(at.0), at.1 + at.3 - a.1);
                    a.0 = a.0.min(at.0);
                }
                _ => out.push(Block { rows: vec![(at.1, at.1 + at.3)], ..Block::new(at, Kind::List { ordered, items: vec![(level, runs)] }) }),
            }
        } else if runs.iter().all(|r| r.mono) {
            // in un listato gli spazi contano: ogni pezzo torna alla sua colonna
            let code: Vec<String> = ls[i..j].iter().map(|l| l.cells.iter().fold(String::new(), |mut s, c| {
                let col = ((c.0 - left) / (0.6 * l.size)).round().max(0.0) as usize;
                let n = s.chars().count();
                s.extend(std::iter::repeat_n(' ', col.saturating_sub(n).max((n > 0) as usize)));
                s + &plain(&c.2)
            })).collect();
            match out.last_mut() {
                Some(Block { at: a, kind: Kind::Code(c), .. }) => { *c += &format!("\n{}", code.join("\n")); a.3 = at.1 + at.3 - a.1; }
                _ => out.push(Block::new(at, Kind::Code(code.join("\n")))),
            }
        } else {
            let mid = ((x + x1) - width).abs() < 6.0 && x - left > 12.0;
            let align = if mid { Align::Center } else if x - left > 0.45 * (right - left) && (x1 - right).abs() < 3.0 { Align::Right } else { Align::Left };
            out.push(Block::new(at, Kind::Para(runs, align)));
        }
        i = j;
    }
    out
}

pub fn analyse(input: &[Input], title: &str) -> Flow {
    build(input, title, true)
}
/// Come [`analyse`], ma ogni blocco resta nella sua pagina: serve a dare una struttura al PDF stesso.
pub fn in_place(input: &[Input]) -> Flow {
    build(input, "", false)
}

fn build(input: &[Input], title: &str, whole: bool) -> Flow {
    // il corpo del testo è la misura più usata, contata a caratteri
    let mut count: BTreeMap<i32, usize> = BTreeMap::new();
    let all: Vec<Vec<Line>> = input.iter().map(|p| {
        let g = grids(p);
        let geom = p.text.geom;
        lines(p, &|i| { let c = &p.text.chars[i]; if c.rect.is_empty() { return false } let q = c.rect.center(); if p.figures.iter().any(|f| f.rect.contains(q.0, q.1)) { return true } let v = geom.rect_to_view(&c.rect); g.iter().any(|g| g.0.contains(v.0 + v.2 / 2.0, v.1 + v.3 / 2.0)) })
    }).collect();
    for l in all.iter().flatten() {
        *count.entry((l.size * 2.0).round() as i32).or_default() += plain(&l.runs).chars().count();
    }
    let body = count.iter().max_by_key(|c| c.1).map_or(11.0, |c| *c.0 as f32 / 2.0);
    let mut sizes: Vec<f32> = count.keys().map(|k| *k as f32 / 2.0).filter(|s| *s > 1.14 * body).collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    sizes.dedup_by(|a, b| (*b - *a).abs() < 0.8);
    sizes.truncate(4);

    // intestazioni e piè di pagina: stesso testo, a meno dei numeri, nello stesso punto di molte pagine
    let key = |l: &Line, h: f32| (plain(&l.runs).chars().filter(|c| !c.is_ascii_digit()).collect::<String>().trim().to_string(), ((l.y / h) * 60.0) as i32);
    let mut seen: HashMap<(String, i32), usize> = HashMap::new();
    let margin = |l: &Line, h: f32| l.b < 0.1 * h || l.y > 0.9 * h;
    for (ls, p) in all.iter().zip(input) {
        let h = p.text.geom.size().1;
        let mut k: Vec<_> = ls.iter().filter(|l| margin(l, h)).map(|l| key(l, h)).collect();
        k.sort();
        k.dedup();
        k.into_iter().for_each(|k| *seen.entry(k).or_default() += 1);
    }
    let often = (input.len() / 3).max(3);
    let mut flow = Flow { title: title.into(), body, ..Flow::default() };
    let (mut dropped, mut turned) = (0, input.iter().map(|p| upright(p).len()).sum::<usize>());
    for (mut ls, p) in all.into_iter().zip(input) {
        let size = p.text.geom.size();
        let n = ls.len();
        ls.retain(|l| !(margin(l, size.1) && seen.get(&key(l, size.1)).is_some_and(|n| *n >= often)));
        dropped += n - ls.len();
        // testo scritto in verticale: righe di un solo carattere, illeggibili fuori dal loro posto
        let n = ls.len();
        ls.retain(|l| !(l.b - l.y > 3.0 * l.size && l.r - l.x < 1.6 * l.size));
        turned += n - ls.len();
        let mut groups = Vec::new();
        order(ls, 0, &mut groups);
        let mut out: Vec<Block> = groups.into_iter().flat_map(|g| blocks(g, body, &sizes, size.0)).collect();
        let mut place = |b: Block| {
            // tabelle e immagini entrano prima del primo blocco che comincia più in basso nella stessa colonna
            let i = out.iter().position(|o| o.at.1 > b.at.1 && o.at.0 < b.at.0 + b.at.2 && o.at.0 + o.at.2 > b.at.0).unwrap_or(out.len());
            out.insert(i, b);
        };
        for g in grids(p) {
            let in_figure = |f: &Picture| { let v = p.text.geom.rect_to_view(&f.rect); let c = g.0.center(); c.0 > v.0 && c.0 < v.0 + v.2 && c.1 > v.1 && c.1 < v.1 + v.3 };
            if p.figures.iter().any(in_figure) { continue }
            let rows = ruled(p, &g);
            if !rows.is_empty() {
                place(Block { grid: Some((g.1.clone(), g.2.clone())), ..Block::new((g.0.l, g.0.b, g.0.w(), g.0.h()), Kind::Table(rows)) });
            }
        }
        let whole = p.objects.pictures.iter().filter(|i| { let c = i.rect.center(); !p.figures.iter().any(|f| f.rect.contains(c.0, c.1)) });
        for im in whole.chain(&p.figures) {
            let v = p.text.geom.rect_to_view(&im.rect);
            // filetti e puntini non sono figure
            if v.2 > 12.0 && v.3 > 12.0 {
                place(Block::new(v, Kind::Picture { w: im.w, h: im.h, rgba: im.rgba.clone() }));
            }
        }
        flow.pages.push(Page { size, blocks: out });
    }
    // un paragrafo spezzato fra due pagine torna intero
    for i in (1..flow.pages.len()).filter(|_| whole) {
        let (a, b) = flow.pages.split_at_mut(i);
        let next = b[0].blocks.first().and_then(|b| if let Kind::Para(r, Align::Left) = &b.kind { Some(r.clone()) } else { None });
        if let (Some(Block { kind: Kind::Para(r, Align::Left), .. }), Some(n)) = (a[i - 1].blocks.last_mut(), next) && n[0].text.starts_with(char::is_lowercase) && !plain(r).ends_with(['.', '!', '?', ':', ';']) {
            join(r, n);
            b[0].blocks.remove(0);
        }
    }
    if dropped > 0 { flow.notes.push("Intestazioni e piè di pagina ripetuti sono stati tolti.".into()) }
    if turned > 0 { flow.notes.push("Il testo scritto in verticale è stato tolto.".into()) }
    let empty = flow.pages.iter().filter(|p| p.blocks.iter().all(|b| matches!(b.kind, Kind::Picture { .. }))).count();
    if empty > 0 { flow.notes.push(format!("{empty} pagine non contengono testo: riconoscilo prima con l'OCR.")) }
    flow
}
