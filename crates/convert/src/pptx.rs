//! PowerPoint: ogni pagina una diapositiva, ogni blocco una casella modificabile al suo posto.
use anyhow::Result;

use crate::{Align, Flow, Kind, Package, Run, encode, xml};

fn para(r: &[Run], align: Align, bullet: &str) -> String {
    let body: String = r.iter().map(|r| format!("<a:r><a:rPr lang=\"it-IT\" sz=\"{}\"{}{} dirty=\"0\"><a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill><a:latin typeface=\"{}\"/></a:rPr><a:t>{}</a:t></a:r>", (r.size.clamp(4.0, 200.0) * 100.0) as i32, if r.bold { " b=\"1\"" } else { "" }, if r.italic { " i=\"1\"" } else { "" }, r.color[0], r.color[1], r.color[2], if r.mono { "Consolas" } else if r.serif { "Times New Roman" } else { "Calibri" }, xml(&r.text))).collect();
    format!("<a:p><a:pPr{}>{bullet}</a:pPr>{body}</a:p>", match align { Align::Left => "", Align::Center => " algn=\"ctr\"", Align::Right => " algn=\"r\"" })
}

pub fn write(f: &Flow) -> Result<Vec<u8>> {
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const EMPTY: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>";
    let emu = |v: f32| (v * 12700.0) as i64;
    let mut z = Package::new();
    let n = f.pages.len();
    let size = f.pages.first().map_or((960.0, 540.0), |p| p.size);
    let mut pics = 0;
    for (i, p) in f.pages.iter().enumerate() {
        let (kx, ky) = (size.0 / p.size.0, size.1 / p.size.1);
        let k = kx.min(ky);
        let (mut shapes, mut rels, mut id) = (String::new(), String::new(), 2);
        for b in &p.blocks {
            // un po' di margine: i font di chi apre possono essere più larghi
            let frame = |pad: f32| format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu((b.at.0 - pad) * k), emu((b.at.1 - pad / 2.0) * k), emu((b.at.2 * (1.0 + pad * 0.012) + 2.0 * pad) * k), emu((b.at.3 + pad) * k));
            let scaled = |r: &[Run]| r.iter().map(|r| Run { size: r.size * k, ..r.clone() }).collect::<Vec<_>>();
            let body = match &b.kind {
                Kind::Heading(_, r) => para(&scaled(r), Align::Left, ""),
                Kind::Para(r, a) => para(&scaled(r), *a, ""),
                Kind::Quote(r) => para(&scaled(r), Align::Left, ""),
                Kind::List { ordered, items } => items.iter().map(|(_, r)| para(&scaled(r), Align::Left, if *ordered { "<a:buAutoNum type=\"arabicPeriod\"/>" } else { "<a:buChar char=\"•\"/>" }).replace("<a:pPr>", "<a:pPr marL=\"228600\" indent=\"-228600\">")).collect(),
                Kind::Code(c) => c.lines().map(|l| para(&[Run { text: l.into(), mono: true, size: f.body * k, ..Run::default() }], Align::Left, "")).collect(),
                Kind::Table(rows) => {
                    let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    let (cw, rh) = (emu(b.at.2 * k) / cols as i64, emu(b.at.3 * k) / rows.len().max(1) as i64);
                    let line: String = ["L", "R", "T", "B"].iter().map(|e| format!("<a:ln{e} w=\"6350\"><a:solidFill><a:srgbClr val=\"808080\"/></a:solidFill></a:ln{e}>")).collect();
                    let body: String = rows.iter().map(|r| format!("<a:tr h=\"{rh}\">{}</a:tr>", (0..cols).map(|c| format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{}</a:txBody><a:tcPr marL=\"36000\" marR=\"36000\" marT=\"18000\" marB=\"18000\">{line}</a:tcPr></a:tc>", r.get(c).filter(|c| !c.is_empty()).map_or("<a:p/>".into(), |c| para(&scaled(c), Align::Left, "")))).collect::<String>())).collect();
                    shapes += &format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Tabella {id}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>{}</a:tblGrid>{body}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>", frame(0.0), format!("<a:gridCol w=\"{cw}\"/>").repeat(cols));
                    id += 1;
                    continue;
                }
                Kind::Picture { w, h, rgba } => {
                    let (ext, data) = encode(*w, *h, rgba)?;
                    pics += 1;
                    z.store(&format!("ppt/media/image{pics}.{ext}"), &data)?;
                    rels += &format!("<Relationship Id=\"rId{}\" Type=\"{REL}/image\" Target=\"../media/image{pics}.{ext}\"/>", id + 10);
                    // le immagini stanno dietro al testo
                    shapes = format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Figura {id}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId{}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>{}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>{shapes}", id + 10, frame(0.0));
                    id += 1;
                    continue;
                }
                Kind::Rule => continue,
            };
            shapes += &format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Testo {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>{}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:normAutofit/></a:bodyPr><a:lstStyle/>{body}</p:txBody></p:sp>", frame(3.0));
            id += 1;
        }
        z.add(&format!("ppt/slides/slide{}.xml", i + 1), format!("{HEAD}<p:sld {NS}><p:cSld><p:spTree>{EMPTY}{shapes}</p:spTree></p:cSld></p:sld>").as_bytes())?;
        z.add(&format!("ppt/slides/_rels/slide{}.xml.rels", i + 1), format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>{rels}</Relationships>").as_bytes())?;
    }
    let p = "application/vnd.openxmlformats-officedocument.presentationml";
    z.add("[Content_Types].xml", format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"{p}.presentation.main+xml\"/><Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"{p}.slideMaster+xml\"/><Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"{p}.slideLayout+xml\"/><Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>{}</Types>", (1..=n).map(|i| format!("<Override PartName=\"/ppt/slides/slide{i}.xml\" ContentType=\"{p}.slide+xml\"/>")).collect::<String>()).as_bytes())?;
    z.add("_rels/.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"ppt/presentation.xml\"/></Relationships>").as_bytes())?;
    z.add("ppt/presentation.xml", format!("{HEAD}<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", (0..n).map(|i| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + i, i + 2)).collect::<String>(), emu(size.0).clamp(914_400, 51_206_400), emu(size.1).clamp(914_400, 51_206_400)).as_bytes())?;
    z.add("ppt/_rels/presentation.xml.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>{}</Relationships>", (1..=n).map(|i| format!("<Relationship Id=\"rId{}\" Type=\"{REL}/slide\" Target=\"slides/slide{i}.xml\"/>", i + 1)).collect::<String>()).as_bytes())?;
    z.add("ppt/slideMasters/slideMaster1.xml", format!("{HEAD}<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{EMPTY}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst></p:sldMaster>").as_bytes())?;
    z.add("ppt/slideMasters/_rels/slideMaster1.xml.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/><Relationship Id=\"rId2\" Type=\"{REL}/theme\" Target=\"../theme/theme1.xml\"/></Relationships>").as_bytes())?;
    z.add("ppt/slideLayouts/slideLayout1.xml", format!("{HEAD}<p:sldLayout {NS} type=\"blank\"><p:cSld name=\"Vuota\"><p:spTree>{EMPTY}</p:spTree></p:cSld></p:sldLayout>").as_bytes())?;
    z.add("ppt/slideLayouts/_rels/slideLayout1.xml.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/></Relationships>").as_bytes())?;
    let c = |n: &str, v: &str| format!("<a:{n}><a:srgbClr val=\"{v}\"/></a:{n}>");
    let colors: String = [("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "2F5FE0"), ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"), ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")].iter().map(|(n, v)| c(n, v)).collect();
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>".repeat(3);
    let font = |k: &str| format!("<a:{k}Font><a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:{k}Font>");
    z.add("ppt/theme/theme1.xml", format!("{HEAD}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"turboPDF\"><a:themeElements><a:clrScheme name=\"turboPDF\">{colors}</a:clrScheme><a:fontScheme name=\"turboPDF\">{}{}</a:fontScheme><a:fmtScheme name=\"turboPDF\"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{}</a:lnStyleLst><a:effectStyleLst>{}</a:effectStyleLst><a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>", font("major"), font("minor"), "<a:ln w=\"6350\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln>".repeat(3), "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3)).as_bytes())?;
    z.finish()
}
