use turbopdf_cos::extras::*;
use turbopdf_cos::{Editor, Object, ObjectId, SaveKind, dictionary, pages};

fn doc(n: usize) -> Editor {
    let mut e = Editor::blank();
    e.run("p", |tx| (0..n).try_for_each(|i| pages::insert_blank(tx, i, (595.0, 842.0)).map(|_| ()))).unwrap();
    e
}
fn again(e: &mut Editor) -> Editor {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let p = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("extras-{}.pdf", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    e.save(&p, SaveKind::Rewrite).unwrap();
    let r = Editor::open(&p, None).unwrap();
    r
}
fn shape(e: &Editor) -> Vec<(String, u16, Option<u32>)> {
    outline(e.doc()).into_iter().map(|b| (b.title, b.level, b.page)).collect()
}
fn find(e: &Editor, t: &str) -> ObjectId { outline(e.doc()).into_iter().find(|b| b.title == t).unwrap().id }

#[test]
fn bookmarks_are_added_renamed_removed_and_survive_a_save() {
    let mut e = doc(5);
    e.run("i", |tx| set_outline(tx, &[("Uno".into(), 0, 0, None), ("Uno A".into(), 1, 1, Some(700.0)), ("Uno B".into(), 1, 2, None), ("Due".into(), 0, 3, None)])).unwrap();
    let b = find(&e, "Uno A");
    e.run("i", |tx| add_bookmark(tx, "Perché è qui", 4, Some(500.0), Some(b))).unwrap();
    e.run("i", |tx| add_bookmark(tx, "Fine", 4, None, None)).unwrap();
    let u = find(&e, "Uno B");
    e.run("i", |tx| rename_bookmark(tx, u, "Uno C")).unwrap();
    let mut e = again(&mut e);
    let s = |t: &str, l, p| (t.to_string(), l, Some(p));
    assert_eq!(shape(&e), [s("Uno", 0, 0), s("Uno A", 1, 1), s("Perché è qui", 1, 4), s("Uno C", 1, 2), s("Due", 0, 3), s("Fine", 0, 4)]);
    assert_eq!(outline(e.doc())[1].y, Some(700.0));
    let u = find(&e, "Uno");
    e.run("i", |tx| remove_bookmark(tx, u)).unwrap();
    assert_eq!(shape(&again(&mut e)), [s("Due", 0, 3), s("Fine", 0, 4)]);
    // le pagine si spostano, le voci le seguono
    e.run("i", |tx| pages::delete(tx, &[0, 1])).unwrap();
    assert_eq!(shape(&e), [s("Due", 0, 1), s("Fine", 0, 2)]);
    let (a, b) = (find(&e, "Due"), find(&e, "Fine"));
    e.run("i", |tx| { remove_bookmark(tx, b)?; remove_bookmark(tx, a) }).unwrap();
    assert!(shape(&e).is_empty());
}

#[test]
fn properties_and_xmp_say_the_same_and_keep_the_archive_claim() {
    let mut e = doc(1);
    e.run("a", |tx| turbopdf_cos::pdfa::convert(tx, "prima")).unwrap();
    let p = Properties { title: "Città & <paesi>".into(), author: "Ann".into(), language: "it-IT".into(), ..Default::default() };
    e.run("p", |tx| set_properties(tx, &p)).unwrap();
    let e = again(&mut e);
    let q = properties(e.doc());
    assert_eq!((q.title.as_str(), q.author.as_str(), q.language.as_str()), ("Città & <paesi>", "Ann", "it-IT"));
    let m = e.doc().catalog().unwrap().get(b"Metadata").unwrap().as_reference().unwrap();
    let x = String::from_utf8(e.doc().get_object(m).unwrap().as_stream().unwrap().content.clone()).unwrap();
    assert!(x.contains("Città &amp; &lt;paesi&gt;") && x.contains("<pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>") && x.contains("<xmp:CreateDate>20"), "{x}");
    let mut e = doc(1);
    assert!(e.run("p", |tx| set_properties(tx, &Properties { language: "it IT!".into(), ..Default::default() })).is_err());
}

#[test]
fn attachments_round_trip_and_leave_no_trace_when_removed() {
    let mut e = doc(1);
    let secret = b"contenuto da non lasciare in giro".repeat(3);
    e.run("a", |tx| { attach(tx, "zeta.txt", secret.clone(), "nota")?; attach(tx, "àlfa.bin", vec![0, 255, 7], "")?; attach(tx, "zeta.txt", vec![1], "") }).unwrap();
    let mut e = again(&mut e);
    let l = attachments(e.doc());
    assert_eq!(l.iter().map(|a| (a.name.as_str(), a.size)).collect::<std::collections::BTreeSet<_>>(), [("zeta.txt", secret.len()), ("zeta (2).txt", 1), ("àlfa.bin", 3)].into());
    let z = l.iter().find(|a| a.name == "zeta.txt").unwrap();
    assert_eq!((attachment_bytes(e.doc(), z.data).unwrap(), z.note.as_str()), (secret.clone(), "nota"));
    let id = z.data;
    e.run("a", |tx| detach(tx, id)).unwrap();
    assert!(attachments(e.doc()).len() == 2 && e.save_kind() == SaveKind::Rewrite);
    let e = again(&mut e);
    assert!(e.doc().objects.values().filter_map(|o| o.as_stream().ok()).all(|s| s.decompressed_content().unwrap_or_else(|_| s.content.clone()) != secret));
}

#[test]
fn layers_switch_and_accessibility_is_reported_and_partly_fixed() {
    let mut e = doc(2);
    e.run("l", |tx| {
        let (a, b) = (tx.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Quote") }), tx.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Muri") }));
        let r = tx.root()?;
        tx.dict_mut(r)?.set("OCProperties", dictionary! { "OCGs" => vec![a.into(), b.into()], "D" => dictionary! { "OFF" => vec![b.into()] } });
        Ok(())
    }).unwrap();
    let l = layers(e.doc());
    assert_eq!(l.iter().map(|l| (l.name.as_str(), l.on)).collect::<Vec<_>>(), [("Quote", true), ("Muri", false)]);
    e.run("l", |tx| { show_layer(tx, l[1].id, true)?; show_layer(tx, l[0].id, false) }).unwrap();
    let mut e = again(&mut e);
    assert_eq!(layers(e.doc()).iter().map(|l| l.on).collect::<Vec<_>>(), [false, true]);
    let bad = |e: &Editor| accessibility(e.doc()).into_iter().filter(|c| !c.ok).map(|c| c.rule).collect::<Vec<_>>();
    assert_eq!(bad(&e), [Rule::Tagged, Rule::Language, Rule::Title, Rule::ShowTitle, Rule::Text]);
    e.run("x", |tx| fix_accessibility(tx, "Prova", "it-IT")).unwrap();
    assert_eq!(bad(&again(&mut e)), [Rule::Tagged, Rule::Text]);
}
