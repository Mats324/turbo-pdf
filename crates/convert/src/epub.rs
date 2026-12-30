//! EPUB 3: un capitolo per ogni titolo principale.
use anyhow::Result;

use crate::text::html_body;
use crate::{Flow, Kind, Package, Page, plain, xml};

pub fn write(f: &Flow, lang: &str) -> Result<Vec<u8>> {
    let top = f.pages.iter().flat_map(|p| &p.blocks).filter_map(|b| if let Kind::Heading(l, _) = b.kind { Some(l) } else { None }).min().unwrap_or(1);
    let mut chapters: Vec<(String, Vec<crate::Block>)> = Vec::new();
    for b in f.pages.iter().flat_map(|p| &p.blocks) {
        if chapters.is_empty() || matches!(&b.kind, Kind::Heading(l, _) if *l == top) {
            chapters.push((if let Kind::Heading(_, r) = &b.kind { plain(r) } else { f.title.clone() }, Vec::new()));
        }
        chapters.last_mut().unwrap().1.push(b.clone());
    }
    let mut z = Package::new();
    // deve essere il primo file e non compresso
    z.store("mimetype", b"application/epub+zip")?;
    z.add("META-INF/container.xml", b"<?xml version=\"1.0\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>")?;
    z.add("OEBPS/stile.css", b"body{line-height:1.5}img{max-width:100%}table{border-collapse:collapse}td{border:1px solid #999;padding:.2em .5em}")?;
    let (mut manifest, mut spine, mut toc, mut pics) = (String::new(), String::new(), String::new(), Vec::new());
    for (i, (title, blocks)) in chapters.into_iter().enumerate() {
        let one = Flow { pages: vec![Page { size: (0.0, 0.0), blocks }], ..Flow::default() };
        let body = html_body(&one, |ext, d| { pics.push((ext, d)); format!("img/{}.{ext}", pics.len()) })?;
        z.add(&format!("OEBPS/c{i}.xhtml"), format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"{lang}\"><head><title>{0}</title><link rel=\"stylesheet\" href=\"stile.css\"/></head><body>{body}</body></html>", xml(&title)).as_bytes())?;
        manifest += &format!("<item id=\"c{i}\" href=\"c{i}.xhtml\" media-type=\"application/xhtml+xml\"/>");
        spine += &format!("<itemref idref=\"c{i}\"/>");
        toc += &format!("<li><a href=\"c{i}.xhtml\">{}</a></li>", if title.trim().is_empty() { format!("{}", i + 1) } else { xml(&title) });
    }
    for (i, (ext, d)) in pics.iter().enumerate() {
        z.store(&format!("OEBPS/img/{}.{ext}", i + 1), d)?;
        manifest += &format!("<item id=\"i{i}\" href=\"img/{}.{ext}\" media-type=\"image/{ext}\"/>", i + 1);
    }
    let [y, m, d, h, mi, s] = turbopdf_cos::util::now();
    let id = f.title.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    z.add("OEBPS/nav.xhtml", format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{lang}\"><head><title>Indice</title></head><body><nav epub:type=\"toc\"><ol>{toc}</ol></nav></body></html>").as_bytes())?;
    z.add("OEBPS/content.opf", format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:identifier id=\"id\">urn:turbopdf:{id:016x}{y}{m:02}{d:02}{h:02}{mi:02}{s:02}</dc:identifier><dc:title>{}</dc:title><dc:language>{lang}</dc:language><meta property=\"dcterms:modified\">{y}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z</meta></metadata><manifest><item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/><item id=\"css\" href=\"stile.css\" media-type=\"text/css\"/>{manifest}</manifest><spine>{spine}</spine></package>", if f.title.is_empty() { "Documento".into() } else { xml(&f.title) }).as_bytes())?;
    z.finish()
}
