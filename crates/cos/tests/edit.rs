//! Il ciclo completo: modifica, annulla, salva, riapri.
use std::path::PathBuf;

use turbopdf_core::Rect;
use turbopdf_cos::annot::{self, Shape, Style};
use turbopdf_cos::{Editor, Object, SaveKind, Stream, dictionary};

fn doc(pages: usize) -> Editor {
    let mut e = Editor::blank();
    e.run("prova", |tx| {
        let tree = tx.dict(tx.root()?)?.get(b"Pages")?.as_reference()?;
        let font = tx.add(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
        let mut kids = Vec::new();
        for i in 0..pages {
            let c = tx.add(Stream::new(Default::default(), format!("BT /F1 24 Tf 72 700 Td (Pagina {}) Tj ET", i + 1).into_bytes()));
            let rot = (i as i64 % 4) * 90;
            kids.push(Object::from(tx.add(dictionary! { "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Rotate" => rot, "Contents" => c, "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } } })));
        }
        let d = tx.dict_mut(tree)?;
        d.set("Count", kids.len() as i64);
        d.set("Kids", kids);
        Ok(())
    })
    .unwrap();
    e
}
fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("turbopdf-test-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}
fn shapes() -> Vec<Shape> {
    let r = Rect::new(72.0, 600.0, 272.0, 660.0);
    vec![
        Shape::Highlight(vec![r]), Shape::Underline(vec![r]), Shape::Strike(vec![r]), Shape::Squiggly(vec![r]), Shape::Note(100.0, 500.0), Shape::Square(r), Shape::Circle(r),
        Shape::Line { from: (72.0, 400.0), to: (300.0, 450.0), arrow: true },
        Shape::Ink(vec![vec![(72.0, 300.0), (90.0, 330.0), (120.0, 300.0), (150.0, 330.0)]]),
        Shape::FreeText { rect: r, size: 12.0, family: String::new() }, Shape::Stamp(r),
        Shape::Image { rect: r, w: 2, h: 2, rgba: vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 0, 0, 0, 0] },
        Shape::Distance { from: (72.0, 200.0), to: (272.0, 200.0), per_point: 25.4 / 72.0, unit: "mm".into() },
        Shape::Area { points: vec![(72.0, 100.0), (172.0, 100.0), (172.0, 200.0)], per_point: 1.0, unit: "pt".into() },
    ]
}

#[test]
fn every_annotation_survives_an_incremental_save() {
    let path = tmp("annotazioni.pdf");
    let mut e = doc(4);
    e.save(&path, SaveKind::Rewrite).unwrap();
    let before = std::fs::read(&path).unwrap();
    let ids = e.page_ids();
    for (i, s) in shapes().iter().enumerate() {
        e.annotate(ids[i % 4], s, &Style::default(), "Perché sì, 5 €", "Zoë").unwrap();
    }
    assert_eq!(e.save_kind(), SaveKind::Incremental);
    e.save(&path, SaveKind::Incremental).unwrap();
    assert!(!e.is_modified());
    let after = std::fs::read(&path).unwrap();
    assert!(after.starts_with(&before), "i byte originali non si toccano");
    let back = Editor::open(&path, None).unwrap();
    let all: Vec<_> = back.page_ids().iter().flat_map(|p| annot::list(back.doc(), *p)).collect();
    assert_eq!(all.len(), shapes().len());
    assert!(all.iter().all(|a| a.author == "Zoë"));
    assert_eq!(all.iter().filter(|a| a.contents == "Perché sì, 5 €").count(), shapes().len() - 2);
    assert!(all.iter().any(|a| a.contents == "70,56 mm") && all.iter().any(|a| a.contents == "5000 pt²"));
}

#[test]
fn undo_and_redo_restore_every_object() {
    let mut e = doc(2);
    let start = format!("{:?}", e.doc().objects);
    let p = e.page_ids()[0];
    for s in shapes() {
        e.annotate(p, &s, &Style::default(), "x", "y").unwrap();
    }
    let end = format!("{:?}", e.doc().objects);
    for _ in shapes() {
        assert!(e.undo());
    }
    assert_eq!(format!("{:?}", e.doc().objects), start);
    while e.redo() {}
    assert_eq!(format!("{:?}", e.doc().objects), end);
}

#[test]
fn a_failed_operation_leaves_no_trace() {
    let mut e = doc(1);
    let start = format!("{:?}{:?}", e.doc().objects, e.doc().trailer);
    let p = e.page_ids()[0];
    let r: anyhow::Result<()> = e.run("rotta", |tx| {
        tx.dict_mut(p)?.set("Rotate", 90);
        tx.add(Object::Null);
        tx.trailer_mut().set("Info", 1);
        anyhow::bail!("no")
    });
    assert!(r.is_err());
    assert_eq!(format!("{:?}{:?}", e.doc().objects, e.doc().trailer), start);
}

#[test]
fn annotations_can_be_moved_edited_flattened_and_removed() {
    let mut e = doc(1);
    let p = e.page_ids()[0];
    let r = Rect::new(72.0, 600.0, 272.0, 660.0);
    let id = e.annotate(p, &Shape::Highlight(vec![r]), &Style::default(), "a", "b").unwrap();
    let t = e.annotate(p, &Shape::FreeText { rect: r, size: 12.0, family: String::new() }, &Style { color: [1.0, 0.0, 0.0], ..Style::default() }, "prima", "b").unwrap();
    e.run("sposta", |tx| annot::set_rect(tx, p, id, r.shift(10.0, -20.0))).unwrap();
    e.run("testo", |tx| annot::set_contents(tx, p, t, "dopo")).unwrap();
    let l = annot::list(e.doc(), p);
    assert_eq!(l[0].rect, r.shift(10.0, -20.0));
    assert_eq!((l[1].contents.as_str(), l[1].color), ("dopo", [1.0, 0.0, 0.0]));
    assert_eq!(e.run("appiattisci", |tx| annot::flatten(tx, p, true)).unwrap(), 2);
    assert!(annot::list(e.doc(), p).is_empty());
    e.undo();
    let id = annot::list(e.doc(), p)[0].id;
    e.run("togli", |tx| annot::remove(tx, p, id)).unwrap();
    assert_eq!(annot::list(e.doc(), p).len(), 1);
}

#[test]
fn a_file_changed_by_others_is_not_overwritten() {
    let path = tmp("conteso.pdf");
    let mut e = doc(1);
    e.save(&path, SaveKind::Rewrite).unwrap();
    let mut other = std::fs::read(&path).unwrap();
    other.push(b'\n');
    std::fs::write(&path, &other).unwrap();
    let p = e.page_ids()[0];
    e.annotate(p, &Shape::Note(1.0, 1.0), &Style::default(), "x", "y").unwrap();
    assert!(e.save(&path, SaveKind::Incremental).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), other);
    assert!(!std::fs::read_dir(path.parent().unwrap()).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("conteso.pdf.")));
}

#[test]
fn preview_contains_only_one_page() {
    let e = doc(3);
    let b = e.preview(e.page_ids()[1]).unwrap();
    let d = turbopdf_cos::Document::load_mem(&b).unwrap();
    assert_eq!(d.page_iter().count(), 1);
    assert!(b.len() < 2000);
}

/// Un blocco, poi si riprende dalla copia e si salva al posto dell'originale.
#[test]
fn a_draft_brings_back_unsaved_work_and_saves_over_the_original() {
    for whole in [false, true] {
        let path = tmp(&format!("bozza-{whole}.pdf"));
        let mut e = doc(3);
        e.save(&path, SaveKind::Rewrite).unwrap();
        let before = std::fs::read(&path).unwrap();
        let p = e.page_ids()[1];
        e.annotate(p, &Shape::Note(100.0, 500.0), &Style::default(), "da non perdere", "Zoë").unwrap();
        if whole { e.protect("aprì", "", turbopdf_cos::secure::Allow { print: true, copy: true, edit: true, comment: true }).unwrap() }
        let (copy, w) = e.draft().unwrap();
        assert_eq!(w, whole);
        let (from, stamp) = e.origin().map(|(p, s)| (p.to_path_buf(), s)).unwrap();
        drop(e);
        assert_eq!(std::fs::read(&path).unwrap(), before, "la copia non tocca l'originale");
        let pw = whole.then_some("aprì");
        if whole { assert!(Editor::resume(copy.clone(), None, &from, stamp, w).is_err(), "la copia di un file protetto è protetta") }
        let mut e = Editor::resume(copy, pw, &from, stamp, w).unwrap();
        assert!(e.is_modified());
        // si continua a lavorare, con altre copie, e poi si salva
        let p = e.page_ids()[2];
        e.annotate(p, &Shape::Note(100.0, 500.0), &Style::default(), "dopo", "Zoë").unwrap();
        let (copy, w) = e.draft().unwrap();
        let mut e = Editor::resume(copy, pw, &from, stamp, w).unwrap();
        let k = e.save_kind();
        e.save(&path, k).unwrap();
        assert!(!e.is_modified());
        let p = e.page_ids()[0];
        e.annotate(p, &Shape::Note(100.0, 500.0), &Style::default(), "ancora", "Zoë").unwrap();
        let k = e.save_kind();
        e.save(&path, k).unwrap();
        let back = Editor::open(&path, pw).unwrap();
        let all: Vec<String> = back.page_ids().iter().flat_map(|p| annot::list(back.doc(), *p)).map(|a| a.contents).collect();
        assert_eq!(all, ["ancora", "da non perdere", "dopo"]);
        if !whole { assert!(std::fs::read(&path).unwrap().starts_with(&before)) }
    }
}
#[test]
fn a_changed_or_missing_original_is_never_overwritten_but_the_work_can_go_elsewhere() {
    let (path, other) = (tmp("cambiato.pdf"), tmp("altrove.pdf"));
    let mut e = doc(2);
    e.save(&path, SaveKind::Rewrite).unwrap();
    let p = e.page_ids()[0];
    e.annotate(p, &Shape::Note(100.0, 500.0), &Style::default(), "mio", "Zoë").unwrap();
    std::fs::write(&path, b"lavoro di un altro programma").unwrap();
    assert!(e.draft().unwrap().1, "senza l'originale la copia si basta da sola");
    assert!(e.save(&path, SaveKind::Incremental).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"lavoro di un altro programma");
    std::fs::remove_file(&path).unwrap();
    assert!(e.save(&path, SaveKind::Incremental).is_err() && e.is_modified());
    e.save(&other, SaveKind::Incremental).unwrap();
    assert_eq!(annot::list(Editor::open(&other, None).unwrap().doc(), Editor::open(&other, None).unwrap().page_ids()[0])[0].contents, "mio");
}
#[test]
fn a_panic_inside_an_operation_leaves_the_document_as_it_was() {
    let mut e = doc(2);
    let start = format!("{:?}", e.doc().objects);
    let r: anyhow::Result<()> = e.run("rotta", |tx| { let r = tx.root()?; tx.dict_mut(r)?.remove(b"Pages"); panic!("difetto") });
    assert!(r.is_err());
    assert_eq!(format!("{:?}", e.doc().objects), start);
    let p = e.page_ids()[0];
    e.annotate(p, &Shape::Note(1.0, 1.0), &Style::default(), "x", "y").unwrap();
}

#[test]
fn a_paragraph_can_be_moved_widened_and_dressed_on_the_page() {
    use turbopdf_cos::edit::{self, Align, Restyle};
    let mut e = doc(1);
    let p = e.page_ids()[0];
    let before = edit::read(e.doc(), p).unwrap().blocks[0].rect;
    let style = Restyle { shift: Some((40.0, -60.0)), width: Some(60.0), color: Some([0.8, 0.0, 0.0]), align: Some(Align::Right), ..Restyle::default() };
    let r = e.run("sposta", |tx| edit::replace(tx, p, 0, "Pagina spostata", &style)).unwrap();
    assert_eq!((r.extra_lines, r.overlaps, r.shrunk), (1, false, 0), "va a capo nella larghezza nuova senza rimpicciolire");
    let b = edit::read(e.doc(), p).unwrap().blocks;
    assert_eq!(b.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join(" "), "Pagina spostata");
    assert!((b[0].rect.t - before.t + 60.0).abs() < 2.0 && b[0].rect.l > before.l + 8.0, "{:?} {before:?}", b[0].rect);
    assert_eq!(b[0].main_face().rgb(), [0.8, 0.0, 0.0]);
    assert!(e.undo());
    assert_eq!(edit::read(e.doc(), p).unwrap().blocks[0].rect, before);
}
