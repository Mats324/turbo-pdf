//! Pagine, censura, compressione, protezione, moduli: su documenti generati qui.
use turbopdf_core::{Job, Rect};
use turbopdf_cos::field::{self, Kind, NewField};
use turbopdf_cos::overlay::{self, Mark, Place};
use turbopdf_cos::redact::{self, Style};
use turbopdf_cos::secure::Allow;
use turbopdf_cos::{Editor, Object, SaveKind, Stream, compress, dictionary, pages, picture};

/// `n` pagine con un testo, un indice e una rotazione diversa per ognuna.
fn doc(n: usize, word: &str) -> Editor {
    let mut e = Editor::blank();
    e.run("prova", |tx| {
        let font = tx.add(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
        let mut voices = Vec::new();
        for i in 0..n {
            let p = pages::insert_blank(tx, i, (595.0, 842.0))?;
            tx.page_resource(p, "Font", &dictionary! { "F1" => font })?;
            tx.set_page_content(p, format!("BT /F1 20 Tf 72 700 Td (Prima {word}{i} dopo) Tj 0 -40 Td (Riga pulita) Tj ET").into_bytes())?;
            tx.dict_mut(p)?.set("Rotate", (i as i64 % 4) * 90);
            voices.push((format!("Capitolo {word}{i}"), 0, p, None));
        }
        pages::append_outline(tx, &voices)
    })
    .unwrap();
    e
}
fn words(e: &Editor) -> Vec<String> {
    use turbopdf_cos::content::Matrix;
    use turbopdf_cos::scan::{FontCache, resources, scan};
    e.page_ids().into_iter().map(|p| {
        let f = FontCache::default().of(e.doc(), &resources(e.doc(), p).unwrap());
        scan(&e.doc().get_page_content(p), &f, Matrix::ID).shows.iter().map(|s| s.text()).collect::<Vec<_>>().join("|")
    }).collect()
}
fn reopen(e: &Editor) -> Editor {
    Editor::from_document(turbopdf_cos::Document::load_mem(&e.to_bytes().unwrap()).unwrap()).unwrap()
}

#[test]
fn deleting_a_page_removes_its_content_from_the_file() {
    let mut e = doc(4, "segreto");
    e.run("elimina", |tx| pages::delete(tx, &[1, 2])).unwrap();
    assert_eq!(e.save_kind(), SaveKind::Rewrite);
    let b = e.to_bytes().unwrap();
    // i titoli dell'indice restano per scelta, il contenuto no
    let back = reopen(&e);
    assert_eq!(words(&back), ["Prima segreto0 dopo|Riga pulita", "Prima segreto3 dopo|Riga pulita"]);
    assert_eq!(back.doc().objects.values().filter(|o| o.as_stream().is_ok_and(|s| !s.dict.has(b"Type"))).count(), 2);
    assert!(b.len() < 4000);
    e.undo();
    assert_eq!(words(&e).len(), 4);
}

#[test]
fn pages_move_rotate_duplicate_and_resize() {
    let mut e = doc(4, "x");
    e.run("sposta", |tx| pages::relocate(tx, &[0], 3)).unwrap();
    assert_eq!(words(&e).iter().map(|w| w[7..8].to_string()).collect::<String>(), "1203");
    e.run("sposta", |tx| pages::relocate(tx, &[0, 2], 4)).unwrap();
    assert_eq!(words(&e).iter().map(|w| w[7..8].to_string()).collect::<String>(), "2310");
    e.run("ruota", |tx| pages::rotate(tx, &[0], 1)).unwrap();
    assert_eq!(e.layout()[0].geom.rot, 3);
    e.run("duplica", |tx| pages::duplicate(tx, &[0])).unwrap();
    assert_eq!(words(&e)[0], words(&e)[1]);
    e.run("misura", |tx| pages::resize(tx, &[0, 1, 2, 3, 4], (420.0, 595.0))).unwrap();
    assert!(reopen(&e).layout().iter().all(|p| { let (w, h) = p.geom.size(); (w.min(h), w.max(h)) == (420.0, 595.0) }));
}

#[test]
fn merging_keeps_fields_and_outline_and_renames_clashes() {
    let field = |e: &mut Editor| e.run("campo", |tx| field::create(tx, &NewField { name: "nome".into(), kind: Kind::Text { multiline: false, password: false, comb: None, max: None }, page: 0, rects: vec![Rect::new(72.0, 100.0, 272.0, 120.0)], required: false })).unwrap();
    let (mut a, mut b) = (doc(2, "a"), doc(3, "b"));
    field(&mut a);
    field(&mut b);
    b.fill(&[("nome".into(), "Bruno".into())]).unwrap();
    let b = reopen(&b);
    a.run("unisci", |tx| pages::import(tx, b.doc(), &b.page_ids()[..2], 2, Some("Secondo"))).unwrap();
    let r = reopen(&a);
    assert_eq!(words(&r).len(), 4);
    let f = r.fields();
    assert_eq!(f.iter().map(|f| (f.name.as_str(), f.value.as_str(), f.widgets[0].page)).collect::<Vec<_>>(), [("nome", "", 0), ("nome_2", "Bruno", 2)]);
    let parts = pages::by_outline(r.doc());
    assert_eq!(parts.iter().map(|p| (p.0.as_str(), p.1.len())).collect::<Vec<_>>(), [("Capitolo a0", 1), ("Capitolo a1", 1), ("Secondo", 2)]);
    // le pagine non scelte non entrano nemmeno come oggetti
    assert!(!String::from_utf8_lossy(&a.to_bytes().unwrap()).contains("b2"));
}

#[test]
fn several_pages_fit_on_one_sheet() {
    let mut e = doc(5, "n");
    e.run("4 per foglio", |tx| pages::n_up(tx, 2, 2, (595.0, 842.0))).unwrap();
    let r = reopen(&e);
    assert_eq!(r.page_ids().len(), 2);
    assert_eq!(r.doc().objects.values().filter(|o| o.as_stream().is_ok_and(|s| s.dict.has(b"BBox"))).count(), 5);
}

#[test]
fn redaction_removes_glyphs_and_keeps_the_rest_in_place() {
    for page in 0..4 {
        let mut e = doc(4, "segreto");
        let id = e.page_ids()[page];
        // "Prima " occupa circa 60 punti a corpo 20
        let area = Rect::new(128.0, 690.0, 211.0, 722.0);
        e.redact(&[(page, vec![area])], &Style { label: "OMISSIS".into(), ..Style::default() }, |_| unreachable!()).unwrap();
        e.run("titoli", |tx| redact::strings(tx, &["segreto".into()])).unwrap();
        let w = words(&e);
        assert!(!w[page].contains("segreto"), "{}", w[page]);
        assert!(w[page].contains("Prima") && w[page].contains("dopo") && w[page].contains("Riga pulita"));
        assert_eq!(e.save_kind(), SaveKind::Rewrite);
        let _ = id;
    }
    // tutte le pagine: il termine deve sparire dal file intero
    let mut e = doc(4, "segreto");
    let marks: Vec<_> = (0..4).map(|i| (i, vec![Rect::new(128.0, 690.0, 211.0, 722.0)])).collect();
    e.redact(&marks, &Style::default(), |_| unreachable!()).unwrap();
    assert!(redact::verify(&e.to_bytes().unwrap(), &["segreto".into()]).is_err(), "i titoli dell'indice lo contengono ancora");
    e.run("titoli", |tx| redact::strings(tx, &["segreto".into()])).unwrap();
    redact::verify(&e.to_bytes().unwrap(), &["segreto".into()]).unwrap();
}

#[test]
fn redaction_reaches_into_forms_and_images() {
    let mut e = doc(1, "z");
    let p = e.page_ids()[0];
    e.run("contenuto", |tx| {
        let font = tx.add(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
        let form = tx.add(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 300.into(), 50.into()], "Resources" => dictionary! { "Font" => dictionary! { "G" => font } } }, b"BT /G 10 Tf 5 5 Td (nascosto fuori) Tj ET".to_vec()));
        let im = tx.add(picture::object(&image::RgbImage::from_pixel(100, 100, image::Rgb([200, 10, 10])).into(), None)?);
        tx.page_resource(p, "XObject", &dictionary! { "Fm" => form, "Im" => im })?;
        tx.set_page_content(p, b"q 2 0 0 2 100 300 cm /Fm Do Q q 200 0 0 200 100 50 cm /Im Do Q".to_vec())
    }).unwrap();
    // la prima parola del modulo e il quarto in basso a sinistra dell'immagine
    e.redact(&[(0, vec![Rect::new(108.0, 305.0, 188.0, 335.0), Rect::new(90.0, 40.0, 200.0, 150.0)])], &Style::default(), |_| unreachable!()).unwrap();
    let r = reopen(&e);
    let forms: Vec<_> = r.doc().objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.has(b"BBox")).collect();
    assert_eq!(forms.len(), 1, "il modulo originale non deve restare");
    let body = String::from_utf8(forms[0].decompressed_content().unwrap()).unwrap();
    assert!(!body.contains("nascosto") && !body.contains("6E6173636F73746F"), "{body}");
    let im = r.doc().objects.values().filter_map(|o| o.as_stream().ok()).find(|s| s.dict.has(b"Width")).unwrap();
    let px = picture::decode(r.doc(), im).unwrap().to_rgb8();
    assert_eq!((px.get_pixel(10, 90).0, px.get_pixel(90, 10).0), ([0, 0, 0], [200, 10, 10]));
}

#[test]
fn unreadable_images_turn_the_page_into_a_picture() {
    let mut e = doc(1, "z");
    let p = e.page_ids()[0];
    e.run("jbig2", |tx| {
        let im = tx.add(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 10, "Height" => 10, "Filter" => "JBIG2Decode", "ColorSpace" => "DeviceGray", "BitsPerComponent" => 1 }, vec![1; 40]));
        tx.page_resource(p, "XObject", &dictionary! { "J" => im })?;
        tx.set_page_content(p, b"q 400 0 0 400 100 100 cm /J Do Q".to_vec())
    }).unwrap();
    let n = e.redact(&[(0, vec![Rect::new(100.0, 100.0, 200.0, 200.0)])], &Style::default(), |_| Ok(image::RgbImage::from_pixel(595, 842, image::Rgb([255; 3])))).unwrap();
    assert_eq!(n, 1);
    assert!(!e.to_bytes().unwrap().windows(11).any(|w| w == b"JBIG2Decode"));
}

#[test]
fn compression_shrinks_large_images() {
    let mut e = doc(1, "z");
    let p = e.page_ids()[0];
    let im = image::RgbImage::from_fn(1200, 1200, |x, y| image::Rgb([(x / 5) as u8, (y / 5) as u8, ((x * y) % 97) as u8]));
    e.run("foto", |tx| {
        let id = tx.add(picture::object(&im.into(), None)?);
        tx.page_resource(p, "XObject", &dictionary! { "I" => id })?;
        tx.set_page_content(p, b"q 200 0 0 200 100 100 cm /I Do Q".to_vec())
    }).unwrap();
    let before = e.to_bytes().unwrap().len();
    assert_eq!(e.run("comprimi", |tx| compress::run(tx, &compress::Options::MEDIUM, &Job::default())).unwrap(), 1);
    let r = reopen(&e);
    assert!(e.to_bytes().unwrap().len() * 4 < before);
    let s = r.doc().objects.values().filter_map(|o| o.as_stream().ok()).find(|s| s.dict.has(b"Width")).unwrap();
    // 200 punti a 150 dpi
    assert_eq!(s.dict.get(b"Width").unwrap().as_i64().unwrap(), 416);
}

#[test]
fn passwords_protect_and_can_be_removed() {
    let dir = std::env::temp_dir().join(format!("turbopdf-pw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.pdf");
    let mut e = doc(2, "z");
    e.protect("aprì€", "capo", Allow { print: false, copy: true, edit: false, comment: true }).unwrap();
    assert!(e.is_modified());
    e.save(&path, SaveKind::Rewrite).unwrap();
    assert!(Editor::open(&path, None).is_err());
    assert!(Editor::open(&path, Some("no")).is_err());
    let mut b = Editor::open(&path, Some("aprì€")).unwrap();
    assert_eq!(words(&b)[0], "Prima z0 dopo|Riga pulita");
    // una modifica in coda resta cifrata
    let p = b.page_ids()[0];
    b.annotate(p, &turbopdf_cos::annot::Shape::Note(10.0, 10.0), &Default::default(), "testo in chiaro", "io").unwrap();
    b.save(&path, SaveKind::Incremental).unwrap();
    assert!(!std::fs::read(&path).unwrap().windows(15).any(|w| w == b"testo in chiaro"));
    let mut c = Editor::open(&path, Some("aprì€")).unwrap();
    assert_eq!(turbopdf_cos::annot::list(c.doc(), c.page_ids()[0])[0].contents, "testo in chiaro");
    c.unprotect();
    c.save(&path, SaveKind::Rewrite).unwrap();
    assert!(Editor::open(&path, None).is_ok());
}

#[test]
fn marks_are_added_and_removed_without_residue() {
    let mut e = doc(3, "z");
    let clean = words(&e);
    e.run("numeri", |tx| overlay::apply(tx, &[0, 1, 2], &Mark::Line { text: "Atto {bates} p. {pagina}/{totale}".into(), place: Place::BottomRight, size: 9.0, color: [0.0; 3], margin: 24.0, first: 41, digits: 6 }, "a.pdf")).unwrap();
    e.run("filigrana", |tx| overlay::apply(tx, &[0, 1, 2], &Mark::Watermark { text: "BOZZA".into(), picture: None, color: [0.5; 3], opacity: 0.3, angle: 45.0, under: true }, "")).unwrap();
    let w = words(&reopen(&e));
    assert!(w[1].contains("Atto 000042 p. 2/3") && w[1].contains("BOZZA"), "{}", w[1]);
    assert_eq!(e.run("togli", |tx| overlay::remove(tx)).unwrap(), 6);
    assert_eq!(words(&reopen(&e)), clean);
}

#[test]
fn forms_are_created_filled_and_read_back() {
    let mut e = doc(2, "z");
    let r = |y: f32| Rect::new(72.0, y, 272.0, y + 20.0);
    let text = |multiline| Kind::Text { multiline, password: false, comb: None, max: None };
    let options: Vec<_> = ["Rosso", "Verde"].iter().map(|s| (s.to_string(), s.to_string())).collect();
    for f in [
        NewField { name: "nome".into(), kind: text(false), page: 0, rects: vec![r(500.0)], required: true },
        NewField { name: "note".into(), kind: text(true), page: 1, rects: vec![Rect::new(72.0, 300.0, 272.0, 380.0)], required: false },
        NewField { name: "ok".into(), kind: Kind::Check, page: 0, rects: vec![Rect::new(72.0, 460.0, 86.0, 474.0)], required: false },
        NewField { name: "colore".into(), kind: Kind::Choice { options, combo: true, multi: false }, page: 0, rects: vec![r(420.0)], required: false },
        NewField { name: "scelta".into(), kind: Kind::Radio, page: 0, rects: vec![Rect::new(72.0, 380.0, 86.0, 394.0), Rect::new(100.0, 380.0, 114.0, 394.0)], required: false },
    ] {
        e.run("campo", |tx| field::create(tx, &f)).unwrap();
    }
    assert!(e.run("doppio", |tx| field::create(tx, &NewField { name: "nome".into(), kind: Kind::Check, page: 0, rects: vec![r(1.0)], required: false })).is_err());
    let v: Vec<(String, String)> = [("nome", "Łucja Però"), ("note", "una riga\nun'altra"), ("ok", "Yes"), ("colore", "Verde"), ("scelta", "Scelta2"), ("manca", "x")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    assert_eq!(e.fill(&v).unwrap(), ["manca"]);
    let b = reopen(&e);
    let got: Vec<_> = b.fields().into_iter().map(|f| (f.name, f.value)).collect();
    assert_eq!(got, v[..5]);
    assert!(b.fields()[0].required);
    assert!(e.fill(&[("scelta".into(), "Scelta9".into())]).is_err());
    // appiattire lascia il testo sulla pagina e toglie i campi dalla vista
    for p in e.page_ids() {
        e.run("appiattisci", |tx| turbopdf_cos::annot::flatten(tx, p, true)).unwrap();
    }
    assert!(turbopdf_cos::annot::ids(e.doc(), e.page_ids()[0]).is_empty());
    let _ = Object::Null;
}

#[test]
fn a_rewritten_paragraph_reflows_and_keeps_its_neighbours() {
    use turbopdf_cos::edit;
    let mut e = doc(1, "z");
    let p = e.page_ids()[0];
    e.run("testo", |tx| tx.set_page_content(p, b"BT /F1 12 Tf 14 TL 72 700 Td (Il gatto nero dorme tutto il) Tj T* (giorno sul divano della casa) Tj T* (grande.) Tj 0 -40 Td (Altro paragrafo.) Tj ET".to_vec())).unwrap();
    let b = edit::read(e.doc(), p).unwrap().blocks;
    assert_eq!(b.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Il gatto nero dorme tutto il giorno sul divano della casa grande.", "Altro paragrafo."]);
    let r = e.run("riscrivi", |tx| edit::replace(tx, p, 0, "Il gatto nero dorme tutto il giorno, sereno e soddisfatto, sul divano della casa grande con Łucja.", &Default::default())).unwrap();
    assert_eq!((r.extra_lines, r.substituted.as_str()), (1, "Ł"));
    let a = edit::read(e.doc(), p).unwrap().blocks;
    assert_eq!(a.len(), 2, "{:?}", a.iter().map(|b| (&b.text, b.rect)).collect::<Vec<_>>());
    let new = a.iter().find(|b| b.text.starts_with("Il gatto")).unwrap();
    assert!(new.text.ends_with("con Łucja."), "{}", new.text);
    // l'ordine di lettura resta quello di prima
    let order: String = words(&e)[0].replace('|', " ");
    assert!(order.find("ucja").unwrap() < order.find("Altro").unwrap(), "{order}");
    // nessuna riga esce dalla larghezza originale, il paragrafo accanto non si muove
    assert!(new.rect.r <= b[0].rect.r + 1.0 && (new.rect.l - b[0].rect.l).abs() < 0.5);
    assert_eq!(a.iter().find(|b| b.text == "Altro paragrafo.").unwrap().rect, b[1].rect);
}

#[test]
fn pictures_move_turn_swap_and_go() {
    use turbopdf_cos::edit::{self, PictureEdit};
    let mut e = doc(1, "z");
    let p = e.page_ids()[0];
    e.run("foto", |tx| {
        let im = tx.add(picture::object(&image::RgbImage::new(4, 2).into(), None)?);
        tx.page_resource(p, "XObject", &dictionary! { "I" => im })?;
        tx.set_page_content(p, b"q 0.5 0 0 0.5 10 10 cm q 200 0 0 100 50 60 cm /I Do Q Q".to_vec())
    }).unwrap();
    let at = |e: &Editor| edit::pictures(e.doc(), p).unwrap().first().map(|x| x.rect);
    assert_eq!(at(&e), Some(Rect::new(35.0, 40.0, 135.0, 90.0)));
    let to = Rect::new(100.0, 200.0, 300.0, 260.0);
    e.run("sposta", |tx| edit::edit_picture(tx, p, 0, &PictureEdit::Move(to))).unwrap();
    let near = |a: Rect, b: Rect| [(a.l, b.l), (a.b, b.b), (a.r, b.r), (a.t, b.t)].iter().all(|(a, b)| (a - b).abs() < 0.1);
    assert!(near(at(&e).unwrap(), to));
    e.run("gira", |tx| edit::edit_picture(tx, p, 0, &PictureEdit::Turn(1))).unwrap();
    assert!(near(at(&e).unwrap(), Rect::new(170.0, 130.0, 230.0, 330.0)));
    e.run("cambia", |tx| edit::edit_picture(tx, p, 0, &PictureEdit::Swap { w: 10, h: 10, rgba: vec![255; 400] })).unwrap();
    assert!(near(at(&e).unwrap(), Rect::new(170.0, 200.0, 230.0, 260.0)));
    e.run("togli", |tx| edit::edit_picture(tx, p, 0, &PictureEdit::Delete)).unwrap();
    assert_eq!(at(&e), None);
}
#[test]
fn redaction_drops_the_xml_copy_of_the_form() {
    let mut d = doc(1, "x").doc().clone();
    let xml = d.add_object(Stream::new(dictionary! {}, b"<text>segreto</text>".to_vec()));
    let form = d.add_object(dictionary! { "Fields" => Vec::<Object>::new(), "XFA" => xml });
    d.catalog_mut().unwrap().set("AcroForm", form);
    let mut e = Editor::from_document(d).unwrap();
    let there = |e: &Editor| reopen(e).doc().objects.values().any(|o| o.as_stream().is_ok_and(|s| s.decompressed_content().unwrap_or_else(|_| s.content.clone()).windows(7).any(|w| w == b"segreto")));
    assert!(there(&e));
    e.redact(&[(0, vec![Rect::new(0.0, 0.0, 5.0, 5.0)])], &Style::default(), |_| unreachable!()).unwrap();
    assert!(!there(&e));
}
#[test]
fn redaction_empties_scripts_that_repeat_a_term() {
    let mut d = doc(1, "x").doc().clone();
    let js = d.add_object(Stream::new(dictionary! {}, b"app.alert('segreto')".to_vec()));
    let other = d.add_object(Stream::new(dictionary! {}, b"app.alert('ciao')".to_vec()));
    d.catalog_mut().unwrap().set("OpenAction", dictionary! { "S" => "JavaScript", "JS" => js, "Next" => dictionary! { "S" => "JavaScript", "JS" => other } });
    let mut e = Editor::from_document(d).unwrap();
    assert!(redact::verify(&e.to_bytes().unwrap(), &["segreto".into()]).is_err());
    e.run("termini", |tx| redact::strings(tx, &["segreto".into()])).unwrap();
    let b = e.to_bytes().unwrap();
    redact::verify(&b, &["segreto".into()]).unwrap();
    assert!(redact::verify(&b, &["ciao".into()]).is_err(), "gli altri script restano");
}
#[test]
fn redaction_spares_the_letters_of_close_lines() {
    let mut e = Editor::blank();
    e.run("prova", |tx| {
        let font = tx.add(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
        let p = pages::insert_blank(tx, 0, (595.0, 842.0))?;
        tx.page_resource(p, "Font", &dictionary! { "F1" => font })?;
        // righe distanti quanto il corpo
        tx.set_page_content(p, b"BT /F1 20 Tf 72 700 Td (sopra) Tj 0 -20 Td (segreto) Tj 0 -20 Td (sotto) Tj ET".to_vec())
    }).unwrap();
    // il riquadro che il motore dà alla parola di mezzo
    let area = Rect::new(71.0, 680.0 - 5.0, 160.0, 680.0 + 18.6);
    e.redact(&[(0, vec![area])], &Style::default(), |_| unreachable!()).unwrap();
    assert_eq!(words(&e), ["sopra||sotto"]);
}

/// Una pagina che si gonfia a dismisura si rifiuta: trattarla da vuota, riscrivendola, ne cancellerebbe il contenuto.
#[test]
fn a_page_too_big_is_refused_not_emptied() {
    let mut e = doc(1, "bomba");
    let p = e.page_id(0).unwrap();
    e.run("gonfia", |tx| tx.set_page_content(p, vec![b' '; 130 << 20])).unwrap();
    assert!(e.run("censura", |tx| redact::page(tx, p, &[], &Style::default()).map(|_| ())).is_err());
    assert_eq!(e.doc().get_page_content(p).len(), (130 << 20) + 1);
}
