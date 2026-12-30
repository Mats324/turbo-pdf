//! Lettura di testo, Markdown e HTML semplice.
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::{Align, Block, Flow, Kind, Page, Run};

const BODY: f32 = 11.0;

fn flow(title: &str, kinds: Vec<Kind>, notes: Vec<String>) -> Flow {
    Flow { title: title.into(), body: BODY, notes, pages: vec![Page { size: (595.0, 842.0), blocks: kinds.into_iter().map(|kind| Block::new((0.0, 0.0, 0.0, 0.0), kind)).collect() }] }
}

pub fn text(s: &str, title: &str) -> Flow {
    let s = s.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    flow(title, s.split("\n\n").filter(|p| !p.trim().is_empty()).map(|p| Kind::Para(vec![Run { text: p.trim_matches('\n').into(), size: BODY, ..Run::default() }], Align::Left)).collect(), vec![])
}

/// `picture` legge le immagini locali citate; quelle in rete non si scaricano.
pub fn markdown(s: &str, title: &str, picture: impl Fn(&str) -> Option<(u32, u32, Vec<u8>)>) -> Flow {
    let mut out: Vec<Kind> = Vec::new();
    let (mut runs, mut style): (Vec<Run>, Run) = (Vec::new(), Run { size: BODY, ..Run::default() });
    let mut lists: Vec<(bool, Vec<(u8, Vec<Run>)>)> = Vec::new();
    let (mut table, mut code, mut quote, mut lost): (Vec<Vec<Vec<Run>>>, Option<String>, bool, usize) = (Vec::new(), None, false, 0);
    for e in Parser::new_ext(s.trim_start_matches('\u{feff}'), Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match e {
            Event::Start(t) => match t {
                Tag::Strong | Tag::TableHead => { style.bold = true; if matches!(t, Tag::TableHead) { table.push(Vec::new()) } }
                Tag::Emphasis => style.italic = true,
                Tag::Link { dest_url, .. } => (style.link, style.color) = (Some(dest_url.to_string()), [5, 99, 193]),
                Tag::CodeBlock(k) => { let _ = matches!(k, CodeBlockKind::Indented); code = Some(String::new()) }
                Tag::BlockQuote(_) => quote = true,
                Tag::List(n) => {
                    // il testo della voce che contiene il sotto-elenco viene prima
                    if let Some(l) = lists.last_mut() && !runs.is_empty() { let d = 0; l.1.push((d, std::mem::take(&mut runs))) }
                    lists.push((n.is_some(), Vec::new()));
                }
                Tag::TableRow => table.push(Vec::new()),
                Tag::Image { dest_url, .. } => match picture(&dest_url) {
                    Some((w, h, rgba)) => out.push(Kind::Picture { w, h, rgba }),
                    None => lost += 1,
                },
                _ => {}
            },
            Event::End(t) => match t {
                TagEnd::Strong => style.bold = false,
                TagEnd::Emphasis => style.italic = false,
                TagEnd::Link => (style.link, style.color) = (None, [0; 3]),
                TagEnd::Heading(l) => {
                    let l = match l { HeadingLevel::H1 => 1, HeadingLevel::H2 => 2, HeadingLevel::H3 => 3, _ => 4u8 };
                    let size = [22.0, 17.0, 14.0, 12.0][l as usize - 1];
                    out.push(Kind::Heading(l, std::mem::take(&mut runs).into_iter().map(|r| Run { size, bold: true, ..r }).collect()));
                }
                TagEnd::Paragraph if lists.is_empty() && !runs.is_empty() => { let r = std::mem::take(&mut runs); out.push(if quote { Kind::Quote(r) } else { Kind::Para(r, Align::Left) }) }
                TagEnd::BlockQuote(_) => quote = false,
                TagEnd::Item => if let Some(l) = lists.last_mut() && !runs.is_empty() { l.1.push((0, std::mem::take(&mut runs))) },
                TagEnd::List(_) => if let Some((ordered, items)) = lists.pop() {
                    match lists.last_mut() {
                        Some(p) => p.1.extend(items.into_iter().map(|(l, r)| (l + 1, r))),
                        None => out.push(Kind::List { ordered, items }),
                    }
                },
                TagEnd::CodeBlock => if let Some(c) = code.take() { out.push(Kind::Code(c.trim_end().into())) },
                TagEnd::TableCell => if let Some(r) = table.last_mut() { r.push(std::mem::take(&mut runs)) },
                TagEnd::TableHead => style.bold = false,
                TagEnd::Table => out.push(Kind::Table(std::mem::take(&mut table))),
                _ => {}
            },
            Event::Text(t) => match &mut code { Some(c) => *c += &t, None => runs.push(Run { text: t.into(), ..style.clone() }) },
            Event::Code(t) => runs.push(Run { text: t.into(), mono: true, ..style.clone() }),
            Event::SoftBreak => runs.push(Run { text: " ".into(), ..style.clone() }),
            Event::HardBreak => runs.push(Run { text: "\n".into(), ..style.clone() }),
            Event::Rule => out.push(Kind::Rule),
            _ => {}
        }
    }
    flow(title, out, if lost > 0 { vec![format!("{lost} immagini non trovate sul PC sono state tralasciate.")] } else { vec![] })
}

/// HTML ridotto alla sua struttura: titoli, paragrafi, elenchi, tabelle, grassetto, corsivo, link.
pub fn html(s: &str, title: &str, picture: impl Fn(&str) -> Option<(u32, u32, Vec<u8>)>) -> Flow {
    let mut out: Vec<Kind> = Vec::new();
    let mut st = Run { size: BODY, ..Run::default() };
    let (mut runs, mut head, mut lists, mut items, mut table, mut pre, mut skip, mut lost, mut name): (Vec<Run>, Option<u8>, Vec<bool>, Vec<(u8, Vec<Run>)>, Vec<Vec<Vec<Run>>>, bool, Option<String>, usize, String) = (vec![], None, vec![], vec![], vec![], false, None, 0, title.into());
    let flush = |runs: &mut Vec<Run>, out: &mut Vec<Kind>, head: Option<u8>, pre: bool| {
        while runs.last().is_some_and(|r| r.text.trim().is_empty()) { runs.pop(); }
        if runs.is_empty() { return }
        let r = std::mem::take(runs);
        out.push(match head { Some(l) => Kind::Heading(l, r.into_iter().map(|r| Run { size: [22.0, 17.0, 14.0, 12.0][(l.min(4) - 1) as usize], bold: true, ..r }).collect()), None if pre => Kind::Code(crate::plain(&r)), None => Kind::Para(r, Align::Left) });
    };
    let mut rest = s.trim_start_matches('\u{feff}');
    while !rest.is_empty() {
        let Some(tag) = rest.strip_prefix('<') else {
            let end = rest.find('<').unwrap_or(rest.len());
            let t = unescape(&rest[..end]);
            rest = &rest[end..];
            if let Some(k) = &skip { if k == "title" { name = t.trim().into() } continue }
            let t = if pre { t } else { let mut c = t.split_whitespace().collect::<Vec<_>>().join(" "); if t.starts_with(char::is_whitespace) && !runs.is_empty() { c.insert(0, ' ') } if t.ends_with(char::is_whitespace) && !c.trim().is_empty() { c.push(' ') } c };
            if !t.is_empty() && !(t == " " && runs.last().is_none_or(|r| r.text.ends_with(' '))) { runs.push(Run { text: t, ..st.clone() }) }
            continue;
        };
        if let Some(c) = tag.strip_prefix("!--") { rest = c.find("-->").map_or("", |i| &c[i + 3..]); continue }
        let end = tag.find('>').unwrap_or(tag.len());
        let body = &tag[..end];
        rest = tag.get(end + 1..).unwrap_or("");
        let (close, body) = body.strip_prefix('/').map_or((false, body), |b| (true, b));
        let el = body.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_ascii_lowercase();
        if let Some(k) = &skip { if close && *k == el { skip = None } continue }
        let attr = |n: &str| { let l = body.to_ascii_lowercase(); let i = l.find(&format!("{n}="))? + n.len() + 1; let v = body.get(i..)?; let q = v.chars().next()?; Some(unescape(if q == '"' || q == '\'' { v[1..].split(q).next()? } else { v.split(char::is_whitespace).next()? })) };
        match (el.as_str(), close) {
            ("script" | "style" | "title" | "noscript" | "svg" | "template", false) => skip = Some(el),
            ("b" | "strong", c) => st.bold = !c,
            ("i" | "em", c) => st.italic = !c,
            ("code" | "kbd" | "tt", c) => st.mono = !c,
            ("a", false) => if let Some(h) = attr("href").filter(|h| !h.starts_with('#')) { (st.link, st.color) = (Some(h), [5, 99, 193]) },
            ("a", true) => (st.link, st.color) = (None, [0; 3]),
            ("br", _) => runs.push(Run { text: "\n".into(), ..st.clone() }),
            ("hr", _) => { flush(&mut runs, &mut out, head, pre); out.push(Kind::Rule) }
            ("img", _) => match attr("src").and_then(|s| picture(&s)) { Some((w, h, rgba)) => { flush(&mut runs, &mut out, head, pre); out.push(Kind::Picture { w, h, rgba }) } None => lost += 1 },
            ("pre", c) => { flush(&mut runs, &mut out, head, pre); pre = !c }
            (h, c) if h.len() == 2 && h.starts_with('h') && h.as_bytes()[1].is_ascii_digit() => { flush(&mut runs, &mut out, head, pre); head = (!c).then(|| (h.as_bytes()[1] - b'0').clamp(1, 6)) }
            ("ul" | "ol", false) => { if !runs.is_empty() { if lists.is_empty() { flush(&mut runs, &mut out, head, pre) } else { items.push((lists.len() as u8 - 1, std::mem::take(&mut runs))) } } lists.push(el == "ol") }
            ("li", _) => if !runs.is_empty() && !lists.is_empty() { items.push((lists.len() as u8 - 1, std::mem::take(&mut runs))) },
            ("ul" | "ol", true) => { if !runs.is_empty() && !lists.is_empty() { items.push((lists.len() as u8 - 1, std::mem::take(&mut runs))) } let o = lists.pop().unwrap_or(false); if lists.is_empty() && !items.is_empty() { out.push(Kind::List { ordered: o, items: std::mem::take(&mut items) }) } }
            ("table", false) => flush(&mut runs, &mut out, head, pre),
            ("tr", false) => table.push(Vec::new()),
            ("th", c) => { st.bold = !c; if c && let Some(r) = table.last_mut() { r.push(std::mem::take(&mut runs)) } }
            ("td", true) => if let Some(r) = table.last_mut() { r.push(std::mem::take(&mut runs)) },
            ("table", true) => { table.retain(|r| !r.is_empty()); if !table.is_empty() { out.push(Kind::Table(std::mem::take(&mut table))) } }
            ("p" | "div" | "section" | "article" | "header" | "footer" | "blockquote" | "figure" | "body" | "main", _) if lists.is_empty() && table.is_empty() => flush(&mut runs, &mut out, head, pre),
            _ => {}
        }
    }
    flush(&mut runs, &mut out, head, pre);
    let mut notes = vec!["Dell'HTML si conserva la struttura, non la grafica della pagina.".to_string()];
    if lost > 0 { notes.push(format!("{lost} immagini in rete o mancanti sono state tralasciate.")) }
    flow(&name, out, notes)
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o += &rest[..i];
        rest = &rest[i..];
        let end = rest[..rest.len().min(rest.char_indices().nth(12).map_or(rest.len(), |c| c.0))].find(';');
        let c = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''), "nbsp" => Some(' '), "euro" => Some('€'), "ndash" => Some('–'), "mdash" => Some('—'), "hellip" => Some('…'), "rsquo" => Some('’'), "lsquo" => Some('‘'), "ldquo" => Some('“'), "rdquo" => Some('”'),
            "agrave" => Some('à'), "egrave" => Some('è'), "eacute" => Some('é'), "igrave" => Some('ì'), "ograve" => Some('ò'), "ugrave" => Some('ù'), "Egrave" => Some('È'), "copy" => Some('©'), "bull" => Some('•'),
            n => n.strip_prefix("#x").or(n.strip_prefix("#X")).and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
        }.map(|c| (c, e)));
        match c { Some((c, e)) => { o.push(c); rest = &rest[e + 1..] } None => { o.push('&'); rest = &rest[1..] } }
    }
    o + rest
}
