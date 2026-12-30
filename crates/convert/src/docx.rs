//! Word: testo che si può modificare, non una fotografia della pagina.
use anyhow::Result;

use crate::{Align, Flow, Kind, Package, Run, encode, xml};

struct Rels {
    items: Vec<String>,
}
impl Rels {
    fn add(&mut self, kind: &str, target: &str, external: bool) -> String {
        let id = format!("rId{}", self.items.len() + 10);
        self.items.push(format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}\" Target=\"{}\"{}/>", xml(target), if external { " TargetMode=\"External\"" } else { "" }));
        id
    }
}

fn runs(rs: &[Run], body: f32, heading: bool, rels: &mut Rels) -> String {
    rs.iter().map(|r| {
        let mut p = String::new();
        if r.mono { p += "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>" } else if r.serif { p += "<w:rFonts w:ascii=\"Times New Roman\" w:hAnsi=\"Times New Roman\" w:cs=\"Times New Roman\"/>" }
        if r.bold { p += "<w:b/>" }
        if r.italic { p += "<w:i/>" }
        if r.color.iter().any(|c| *c > 24) && r.color != [255; 3] { p += &format!("<w:color w:val=\"{:02X}{:02X}{:02X}\"/>", r.color[0], r.color[1], r.color[2]) }
        if !heading && r.size > 0.0 && (r.size - body).abs() > 0.4 || heading && r.size > 0.0 { p += &format!("<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", (r.size * 2.0).round()) }
        if r.link.is_some() { p += "<w:u w:val=\"single\"/>" }
        let t = xml(&r.text).split('\n').collect::<Vec<_>>().join("</w:t><w:br/><w:t xml:space=\"preserve\">");
        let s = format!("<w:r><w:rPr>{p}</w:rPr><w:t xml:space=\"preserve\">{t}</w:t></w:r>");
        match &r.link { Some(l) => format!("<w:hyperlink r:id=\"{}\">{s}</w:hyperlink>", rels.add("hyperlink", l, true)), None => s }
    }).collect()
}

pub fn write(f: &Flow) -> Result<Vec<u8>> {
    let mut rels = Rels { items: Vec::new() };
    let mut media: Vec<(String, Vec<u8>)> = Vec::new();
    let mut lists = 0;
    let mut o = String::new();
    let mut last = (595.0f32, 842.0f32);
    for (pi, page) in f.pages.iter().enumerate() {
        // una sezione nuova solo dove cambia il foglio
        let turned = pi > 0 && ((page.size.0 - last.0).abs() > 2.0 || (page.size.1 - last.1).abs() > 2.0);
        if turned { o += &format!("<w:p><w:pPr>{}</w:pPr></w:p>", section(last)) }
        if pi == 0 || turned { last = page.size }
        for b in &page.blocks {
            match &b.kind {
                Kind::Heading(l, r) => o += &format!("<w:p><w:pPr><w:pStyle w:val=\"Heading{l}\"/></w:pPr>{}</w:p>", runs(r, f.body, true, &mut rels)),
                Kind::Para(r, a) => o += &format!("<w:p><w:pPr>{}</w:pPr>{}</w:p>", match a { Align::Left => "", Align::Center => "<w:jc w:val=\"center\"/>", Align::Right => "<w:jc w:val=\"right\"/>" }, runs(r, f.body, false, &mut rels)),
                Kind::Quote(r) => o += &format!("<w:p><w:pPr><w:ind w:left=\"567\"/></w:pPr>{}</w:p>", runs(r, f.body, false, &mut rels)),
                Kind::List { ordered, items } => {
                    // ogni elenco numerato riparte da uno
                    let num = if *ordered { lists += 1; lists + 1 } else { 1 };
                    for (l, r) in items { o += &format!("<w:p><w:pPr><w:pStyle w:val=\"ListParagraph\"/><w:numPr><w:ilvl w:val=\"{l}\"/><w:numId w:val=\"{num}\"/></w:numPr></w:pPr>{}</w:p>", runs(r, f.body, false, &mut rels)) }
                }
                Kind::Code(c) => o += &format!("<w:p><w:pPr><w:shd w:val=\"clear\" w:fill=\"F4F4F6\"/></w:pPr>{}</w:p>", runs(&[Run { text: c.clone(), mono: true, size: f.body * 0.9, ..Run::default() }], f.body, false, &mut rels)),
                Kind::Rule => o += "<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"999999\"/></w:pBdr></w:pPr></w:p>",
                Kind::Table(rows) => {
                    let n = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    let w = (b.at.2 * 20.0) as i32 / n as i32;
                    let edge: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|e| format!("<w:{e} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/>")).collect();
                    o += &format!("<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders>{edge}</w:tblBorders></w:tblPr><w:tblGrid>{}</w:tblGrid>", format!("<w:gridCol w:w=\"{w}\"/>").repeat(n));
                    for r in rows {
                        o += "<w:tr>";
                        for c in 0..n { o += &format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr><w:p>{}</w:p></w:tc>", r.get(c).map(|c| runs(c, f.body, false, &mut rels)).unwrap_or_default()) }
                        o += "</w:tr>";
                    }
                    o += "</w:tbl><w:p/>";
                }
                Kind::Picture { w, h, rgba } => {
                    let (ext, data) = encode(*w, *h, rgba)?;
                    let name = format!("image{}.{ext}", media.len() + 1);
                    let id = rels.add("image", &format!("media/{name}"), false);
                    media.push((name, data));
                    let k = (450.0 / b.at.2.max(1.0)).min(1.0);
                    let (cx, cy, n) = ((b.at.2 * k * 12700.0) as i64, (b.at.3 * k * 12700.0) as i64, media.len());
                    o += &format!("<w:p><w:r><w:drawing><wp:inline><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Figura {n}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Figura {n}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>");
                }
            }
        }
    }
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let mut z = Package::new();
    z.add("[Content_Types].xml", format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/></Types>").as_bytes())?;
    z.add("_rels/.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>").as_bytes())?;
    z.add("word/document.xml", format!("{HEAD}<w:document {W} xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><w:body>{o}{}</w:body></w:document>", section(last)).as_bytes())?;
    let mut st = format!("{HEAD}<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:contextualSpacing/></w:pPr></w:style>", (f.body.max(6.0) * 2.0).round());
    for l in 1..=6 {
        st += &format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"80\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{}\"/></w:rPr></w:style>", l - 1, 34 - 3 * l);
    }
    z.add("word/styles.xml", (st + "</w:styles>").as_bytes())?;
    let level = |fmt: &str, text: &str, l: usize| format!("<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>", 720 + 360 * l);
    let mut nu = format!("{HEAD}<w:numbering {W}><w:abstractNum w:abstractNumId=\"0\">{}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\">{}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>", (0..6).map(|l| level("bullet", "•", l)).collect::<String>(), (0..6).map(|l| level("decimal", &format!("%{}.", l + 1), l)).collect::<String>());
    for i in 0..lists { nu += &format!("<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride></w:num>", i + 2) }
    z.add("word/numbering.xml", (nu + "</w:numbering>").as_bytes())?;
    let base = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    z.add("word/_rels/document.xml.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{base}/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId2\" Type=\"{base}/numbering\" Target=\"numbering.xml\"/>{}</Relationships>", rels.items.concat()).as_bytes())?;
    for (n, d) in media { z.store(&format!("word/media/{n}"), &d)? }
    z.finish()
}

fn section(s: (f32, f32)) -> String {
    format!("<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"{}/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr>", (s.0 * 20.0) as i32, (s.1 * 20.0) as i32, if s.0 > s.1 { " w:orient=\"landscape\"" } else { "" })
}
