use turbopdf_core::Rect;
use turbopdf_cos::font::Look;
use turbopdf_cos::tag::{self, Part, Role};
use turbopdf_cos::{Editor, edit, extras, overlay, pages};

/// Riquadro come lo vede chi legge: y verso il basso, foglio alto 842.
fn at(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect::new(x, y, x + w, y + h) }

fn doc() -> Editor {
    let mut e = Editor::blank();
    e.run("p", |tx| {
        let p = pages::insert_blank(tx, 0, (595.0, 842.0))?;
        // scritti in ordine sparso: a contare è la posizione
        for (s, y) in [("Secondo paragrafo", 200.0), ("Titolo", 90.0), ("Primo paragrafo", 150.0), ("Pagina 1", 815.0)] {
            edit::insert(tx, p, Rect::new(60.0, 842.0 - y - 20.0, 400.0, 842.0 - y), s, &Look::sans(), 12.0, [0.0; 3], edit::Align::Left)?;
        }
        edit::insert_picture(tx, p, Rect::new(60.0, 442.0, 160.0, 542.0), 1, 1, &[9, 9, 9, 255])?;
        overlay::link(tx, p, Rect::new(58.0, 660.0, 300.0, 695.0), Some("https://example.org"), None)
    }).unwrap();
    e
}
fn parts() -> Vec<Vec<Part>> {
    vec![vec![
        Part { at: at(60.0, 88.0, 340.0, 24.0), role: Role::Heading(3) },
        Part { at: at(60.0, 148.0, 340.0, 24.0), role: Role::Paragraph },
        Part { at: at(60.0, 198.0, 340.0, 24.0), role: Role::Paragraph },
        Part { at: at(60.0, 300.0, 100.0, 100.0), role: Role::Figure { alt: String::new() } },
    ]]
}

#[test]
fn structure_follows_the_reader_and_leaves_the_page_alone() {
    let mut e = doc();
    let before = edit::read(e.doc(), e.page_id(0).unwrap()).unwrap().blocks.len();
    let r = e.run("s", |tx| tag::apply(tx, &mut parts(), "Prova", "it-IT", true)).unwrap();
    assert_eq!((r.figures, r.undescribed), (1, 1));
    let heard: Vec<(String, String)> = tag::read(e.doc(), 100).into_iter().map(|h| (h.role, h.text)).collect();
    let want = [("Document", ""), ("H1", "Titolo"), ("P", ""), ("Link", "Primo paragrafo"), ("P", "Secondo paragrafo"), ("Figure", "")];
    assert_eq!(heard, want.map(|(a, b)| (a.to_string(), b.to_string())));
    assert_eq!(edit::read(e.doc(), e.page_id(0).unwrap()).unwrap().blocks.len(), before);
    // il numero di pagina è un ornamento, non si legge
    let c = String::from_utf8_lossy(&e.doc().get_page_content(e.page_id(0).unwrap())).into_owned();
    assert_eq!(c.matches("BMC").count() + c.matches("BDC").count(), c.matches("EMC").count());
    assert_eq!(c.matches("/Artifact BMC").count(), 1);
    // restano da fare solo le cose che chiedono una persona
    let bad: Vec<_> = extras::accessibility(e.doc()).into_iter().filter(|c| !c.ok).map(|c| c.rule).collect();
    assert_eq!(bad, [extras::Rule::Figures]);
    let f = tag::figures(e.doc()).remove(0);
    assert_eq!(f.page, Some(0));
    e.run("d", |tx| tag::describe(tx, f.id, "Un quadrato grigio")).unwrap();
    assert!(extras::accessibility(e.doc()).iter().all(|c| c.ok));
    assert!(e.run("s", |tx| tag::apply(tx, &mut parts(), "", "it", false)).is_err());
}

#[test]
fn lists_and_tables_get_their_cells() {
    let mut e = Editor::blank();
    e.run("p", |tx| {
        let p = pages::insert_blank(tx, 0, (595.0, 842.0))?;
        for (s, x, y) in [("uno", 60.0, 100.0), ("due", 60.0, 120.0), ("Nome", 60.0, 200.0), ("Peso", 200.0, 200.0), ("Vite", 60.0, 220.0), ("12", 200.0, 220.0)] {
            edit::insert(tx, p, Rect::new(x, 842.0 - y - 16.0, x + 100.0, 842.0 - y), s, &Look::sans(), 11.0, [0.0; 3], edit::Align::Left)?;
        }
        Ok(())
    }).unwrap();
    let mut parts = vec![vec![
        Part { at: at(60.0, 98.0, 200.0, 42.0), role: Role::List { ordered: true, rows: vec![(98.0, 117.0), (118.0, 140.0)] } },
        Part { at: at(60.0, 198.0, 250.0, 42.0), role: Role::Table { xs: vec![55.0, 190.0, 310.0], ys: vec![197.0, 218.0, 240.0], head: true } },
    ]];
    e.run("s", |tx| tag::apply(tx, &mut parts, "t", "it", false)).unwrap();
    let heard: Vec<String> = tag::read(e.doc(), 100).into_iter().map(|h| format!("{} {}", h.role, h.text).trim().to_string()).collect();
    assert_eq!(heard, ["Document", "L", "LI", "LBody uno", "LI", "LBody due", "Table", "TR", "TH Nome", "TH Peso", "TR", "TD Vite", "TD 12"]);
}
