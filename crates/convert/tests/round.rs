//! Markdown verso ogni formato, e controllo che i pacchetti siano ben formati.
use turbopdf_convert::*;

const MD: &str = "# Titolo & prova\n\nUn paragrafo con **grassetto**, *corsivo* e [link](https://example.com/?a=1&b=2). Perché sì: 5 € < 6 €.\n\n- uno\n- due\n    - dentro\n\n1. primo\n2. secondo\n\n| Voce | Euro |\n|---|---|\n| Pane | 1.234,56 |\n\n```\nlet x = 1;\n```\n\n## Capitolo\n\nFine.\n";

fn flow() -> Flow {
    let mut f = markup::markdown(MD, "Prova", |_| None);
    f.pages[0].blocks.push(Block::new((0.0, 0.0, 100.0, 100.0), Kind::Picture { w: 2, h: 2, rgba: vec![9; 16] }));
    f
}
fn balanced(s: &str) {
    let mut stack = Vec::new();
    for t in s.split('<').skip(1) {
        let t = &t[..t.find('>').expect("tag chiuso")];
        if t.starts_with(['?', '!']) || t.ends_with('/') { continue }
        match t.strip_prefix('/') {
            Some(n) => assert_eq!(stack.pop(), Some(n.to_string())),
            None => stack.push(t.split_whitespace().next().unwrap().to_string()),
        }
    }
    assert!(stack.is_empty(), "{stack:?}");
}
fn parts(b: Vec<u8>) -> Vec<(String, String)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
    (0..z.len()).filter_map(|i| { let mut f = z.by_index(i).unwrap(); let n = f.name().unwrap().to_string(); let mut s = String::new(); std::io::Read::read_to_string(&mut f, &mut s).ok()?; Some((n, s)) }).collect()
}

#[test]
fn markdown_structure_is_understood() {
    let f = flow();
    let k: Vec<&str> = f.pages[0].blocks.iter().map(|b| match &b.kind { Kind::Heading(..) => "h", Kind::Para(..) => "p", Kind::List { .. } => "l", Kind::Table(_) => "t", Kind::Code(_) => "c", Kind::Picture { .. } => "i", _ => "?" }).collect();
    assert_eq!(k, ["h", "p", "l", "l", "t", "c", "h", "p", "i"]);
    if let Kind::List { items, .. } = &f.pages[0].blocks[2].kind { assert_eq!(items.iter().map(|i| (i.0, plain(&i.1))).collect::<Vec<_>>(), [(0, "uno".into()), (0, "due".into()), (1, "dentro".into())]) }
}
#[test]
fn office_and_epub_packages_are_well_formed() {
    let f = flow();
    for b in [docx::write(&f).unwrap(), pptx::write(&f).unwrap(), epub::write(&f, "it").unwrap()] {
        let p = parts(b);
        assert!(p.len() > 4);
        for (n, s) in &p { if n.ends_with("xml") || n.ends_with("rels") || n.ends_with("opf") { balanced(s) } }
        assert!(p.iter().any(|(_, s)| s.contains("Titolo &amp; prova")));
    }
    assert!(text::html(&f).unwrap().contains("a=1&amp;b=2"));
    let (m, pics) = text::md(&f, "img").unwrap();
    assert!(m.contains("# Titolo & prova") && m.contains("| Pane | 1.234,56 |") && pics.len() == 1);
}
#[test]
fn a_composed_pdf_has_text_links_and_outline() {
    let mut f = flow();
    // abbastanza testo da occupare più pagine
    for _ in 0..60 { f.pages[0].blocks.push(Block::new((0.0, 0.0, 0.0, 0.0), Kind::Para(vec![Run { text: "Una riga lunga che si ripete per riempire la pagina e costringere il programma ad andare a capo più volte.".into(), size: 11.0, ..Run::default() }], Align::Left))) }
    let e = compose::pdf(&f, (595.0, 842.0)).unwrap();
    assert!(e.page_ids().len() > 1);
    let t: String = e.page_ids().iter().map(|p| turbopdf_cos::edit::read(e.doc(), *p).unwrap().blocks.iter().map(|b| b.text.clone() + "\n").collect::<String>()).collect();
    assert!(t.contains("Titolo & prova") && t.contains("Perché sì: 5 € < 6 €."), "{t}");
    assert_eq!(turbopdf_cos::pages::by_outline(e.doc())[0].0, "Titolo & prova");
}
#[test]
fn html_keeps_structure_and_drops_scripts() {
    let f = markup::html("<title>T</title><script>alert(1)</script><h1>Uno</h1><p>a <b>b</b>&egrave;&#8364;</p><ul><li>x<ul><li>y</li></ul></li></ul><table><tr><th>k</th><td>v</td></tr></table>", "", |_| None);
    let t = text::txt(&f);
    assert_eq!(f.title, "T");
    assert!(t.contains("Uno") && t.contains("a bè€") && t.contains("• x") && t.contains("  • y") && t.contains("k\tv") && !t.contains("alert"), "{t}");
}
