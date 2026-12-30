//! Testo semplice, Markdown e HTML.
use anyhow::Result;

use crate::{Align, Flow, Kind, Run, encode, plain, xml};

pub fn txt(f: &Flow) -> String {
    let mut o = String::new();
    for b in f.pages.iter().flat_map(|p| &p.blocks) {
        match &b.kind {
            Kind::Heading(_, r) | Kind::Para(r, _) | Kind::Quote(r) => o += &(plain(r) + "\n\n"),
            Kind::List { ordered, items } => {
                for (i, (l, r)) in items.iter().enumerate() {
                    o += &format!("{}{} {}\n", "  ".repeat(*l as usize), if *ordered { format!("{}.", i + 1) } else { "•".into() }, plain(r));
                }
                o.push('\n');
            }
            Kind::Table(rows) => {
                rows.iter().for_each(|r| o += &(r.iter().map(|c| plain(c)).collect::<Vec<_>>().join("\t") + "\n"));
                o.push('\n');
            }
            Kind::Code(c) => o += &format!("{c}\n\n"),
            Kind::Picture { .. } | Kind::Rule => {}
        }
    }
    o
}

fn md_escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|') { o.push('\\') }
        o.push(c);
    }
    o
}
fn md_runs(r: &[Run], heading: bool) -> String {
    r.iter().map(|r| {
        let t = r.text.trim();
        if t.is_empty() { return r.text.clone() }
        let (a, b) = (&r.text[..r.text.len() - r.text.trim_start().len()], &r.text[r.text.trim_end().len()..]);
        let mut s = if r.mono { format!("`{}`", t.replace('`', "'")) } else { md_escape(t) };
        if r.bold && !heading { s = format!("**{s}**") }
        if r.italic { s = format!("*{s}*") }
        if let Some(l) = &r.link { s = format!("[{s}]({})", l.replace(')', "%29")) }
        format!("{a}{s}{b}")
    }).collect()
}

/// Markdown e immagini da salvare accanto, con il nome usato nel testo.
pub fn md(f: &Flow, folder: &str) -> Result<(String, Vec<(String, Vec<u8>)>)> {
    let (mut o, mut pics) = (String::new(), Vec::new());
    for b in f.pages.iter().flat_map(|p| &p.blocks) {
        match &b.kind {
            Kind::Heading(l, r) => o += &format!("{} {}\n\n", "#".repeat(*l as usize), md_runs(r, true)),
            Kind::Para(r, _) => {
                let s = md_runs(r, false);
                // un numero o un segno a inizio riga diventerebbe un elenco o un titolo
                let guard = s.starts_with(['#', '+', '-']) || s.split_once('.').is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
                o += &format!("{}{s}\n\n", if guard { "\\" } else { "" });
            }
            Kind::Quote(r) => o += &format!("> {}\n\n", md_runs(r, false)),
            Kind::List { ordered, items } => {
                items.iter().enumerate().for_each(|(i, (l, r))| o += &format!("{}{} {}\n", "    ".repeat(*l as usize), if *ordered { format!("{}.", i + 1) } else { "-".into() }, md_runs(r, false)));
                o.push('\n');
            }
            Kind::Table(rows) => {
                for (i, r) in rows.iter().enumerate() {
                    o += &format!("| {} |\n", r.iter().map(|c| md_runs(c, false).replace('\n', " ")).collect::<Vec<_>>().join(" | "));
                    if i == 0 { o += &format!("|{}\n", " --- |".repeat(r.len())) }
                }
                o.push('\n');
            }
            Kind::Code(c) => o += &format!("```\n{c}\n```\n\n"),
            Kind::Rule => o += "---\n\n",
            Kind::Picture { w, h, rgba } => {
                let (ext, data) = encode(*w, *h, rgba)?;
                let name = format!("figura-{:03}.{}", pics.len() + 1, if ext == "jpeg" { "jpg" } else { ext });
                o += &format!("![]({}/{name})\n\n", folder.replace(' ', "%20"));
                pics.push((name, data));
            }
        }
    }
    Ok((o, pics))
}

fn html_runs(r: &[Run]) -> String {
    r.iter().map(|r| {
        let mut s = xml(&r.text);
        if r.mono { s = format!("<code>{s}</code>") }
        if r.italic { s = format!("<em>{s}</em>") }
        if r.bold { s = format!("<strong>{s}</strong>") }
        if r.color != [0; 3] && r.link.is_none() && r.color.iter().any(|c| *c > 40) { s = format!("<span style=\"color:#{:02x}{:02x}{:02x}\">{s}</span>", r.color[0], r.color[1], r.color[2]) }
        // solo indirizzi innocui: un PDF potrebbe contenere javascript:
        if let Some(l) = r.link.as_ref().filter(|l| ["https://", "http://", "mailto:"].iter().any(|p| l.starts_with(p))) { s = format!("<a href=\"{}\">{s}</a>", xml(l)) }
        s
    }).collect()
}

/// Corpo HTML; `picture` decide l'indirizzo di ogni immagine.
pub fn html_body(f: &Flow, mut picture: impl FnMut(&'static str, Vec<u8>) -> String) -> Result<String> {
    let mut o = String::new();
    for b in f.pages.iter().flat_map(|p| &p.blocks) {
        o += &match &b.kind {
            Kind::Heading(l, r) => format!("<h{l}>{}</h{l}>\n", html_runs(&r.iter().map(|r| Run { bold: false, ..r.clone() }).collect::<Vec<_>>())),
            Kind::Para(r, a) => format!("<p{}>{}</p>\n", match a { Align::Left => "", Align::Center => " style=\"text-align:center\"", Align::Right => " style=\"text-align:right\"" }, html_runs(r)),
            Kind::Quote(r) => format!("<blockquote>{}</blockquote>\n", html_runs(r)),
            Kind::List { ordered, items } => {
                let t = if *ordered { "ol" } else { "ul" };
                format!("<{t}>\n{}</{t}>\n", items.iter().map(|(l, r)| format!("<li{}>{}</li>\n", if *l > 0 { format!(" style=\"margin-left:{}em\"", l * 2) } else { String::new() }, html_runs(r))).collect::<String>())
            }
            Kind::Table(rows) => format!("<table>\n{}</table>\n", rows.iter().map(|r| format!("<tr>{}</tr>\n", r.iter().map(|c| format!("<td>{}</td>", html_runs(c))).collect::<String>())).collect::<String>()),
            Kind::Code(c) => format!("<pre><code>{}</code></pre>\n", xml(c)),
            Kind::Rule => "<hr/>\n".into(),
            Kind::Picture { w, h, rgba } => {
                let (ext, data) = encode(*w, *h, rgba)?;
                format!("<p><img src=\"{}\" style=\"width:{}px\" alt=\"\"/></p>\n", picture(ext, data), (b.at.2 * 96.0 / 72.0) as u32)
            }
        };
    }
    Ok(o)
}

pub const CSS: &str = "body{max-width:46rem;margin:2rem auto;padding:0 1rem;font:1rem/1.6 system-ui,sans-serif;color:#1b1b1f;background:#fff}table{border-collapse:collapse;margin:1rem 0}td{border:1px solid #bbb;padding:.3rem .6rem;vertical-align:top}img{max-width:100%}pre{overflow:auto;background:#f4f4f6;padding:.8rem}@media(prefers-color-scheme:dark){body{background:#1a1a1d;color:#e6e6ea}pre{background:#26262a}td{border-color:#555}}";

/// Una pagina HTML autonoma, immagini comprese.
pub fn html(f: &Flow) -> Result<String> {
    let body = html_body(f, |ext, d| format!("data:image/{ext};base64,{}", base64(&d)))?;
    Ok(format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"/><meta name=\"viewport\" content=\"width=device-width\"/><title>{}</title><style>{CSS}</style></head>\n<body>\n{body}</body></html>\n", xml(&f.title)))
}

pub fn base64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| super::base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }
    #[test]
    fn markdown_signs_are_escaped() {
        assert_eq!(super::md_escape("a*b_c|d"), "a\\*b\\_c\\|d");
    }
}
