//! L'analisi della pagina su testo disposto a mano.
use turbopdf_convert::layout::{Input, analyse};
use turbopdf_convert::{Kind, plain};
use turbopdf_core::{Char, PageGeom, PageObjects, PageText, Rect};

struct Sheet(Vec<Char>);
impl Sheet {
    /// Testo a partire da `x`, con la base a `y` punti dall'alto; ogni lettera larga mezzo corpo.
    fn put(&mut self, x: f32, y: f32, size: f32, s: &str) -> &mut Self {
        for (i, c) in s.chars().enumerate() {
            let l = x + i as f32 * size * 0.5;
            let rect = if c == ' ' { Rect::default() } else { Rect::new(l, 800.0 - y, l + size * 0.5, 800.0 - y + size) };
            self.0.push(Char { c, rect, size, font: 0, color: [0; 3], made: false });
        }
        self.0.push(Char { c: '\n', rect: Rect::default(), size, font: 0, color: [0; 3], made: true });
        self
    }
    fn read(&self) -> Vec<String> {
        let text = PageText { geom: PageGeom { crop: Rect::new(0.0, 0.0, 600.0, 800.0), rot: 0 }, chars: self.0.clone(), fonts: vec![] };
        let f = analyse(&[Input { text, objects: PageObjects::default(), links: vec![], figures: vec![] }], "");
        f.pages[0].blocks.iter().map(|b| match &b.kind {
            Kind::Heading(l, r) => format!("H{l} {}", plain(r)),
            Kind::Para(r, _) => format!("P {}", plain(r)),
            Kind::List { items, .. } => format!("L {}", items.iter().map(|i| plain(&i.1)).collect::<Vec<_>>().join("|")),
            Kind::Table(t) => format!("T {}", t.iter().map(|r| r.iter().map(|c| plain(c)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";")),
            _ => "?".into(),
        }).collect()
    }
}

#[test]
fn headings_paragraphs_and_lists() {
    let mut s = Sheet(vec![]);
    s.put(50.0, 60.0, 20.0, "Il titolo").put(50.0, 100.0, 10.0, "Una riga di testo piuttosto lunga per il docu-").put(50.0, 113.0, 10.0, "mento finisce qui.").put(50.0, 150.0, 10.0, "• primo").put(50.0, 163.0, 10.0, "• secondo");
    assert_eq!(s.read(), ["H1 Il titolo", "P Una riga di testo piuttosto lunga per il documento finisce qui.", "L primo|secondo"]);
}
#[test]
fn columns_are_read_one_after_the_other() {
    let mut s = Sheet(vec![]);
    for i in 0..5 { s.put(50.0, 100.0 + 13.0 * i as f32, 10.0, "sinistra parole e altre parole ancora").put(320.0, 100.0 + 13.0 * i as f32, 10.0, "destra parole diverse e altre ancora"); }
    let r = s.read();
    assert_eq!(r.len(), 2, "{r:?}");
    assert!(!r[0].contains("destra") && !r[1].contains("sinistra"));
}
#[test]
fn tables_without_borders_keep_close_columns_apart() {
    let mut s = Sheet(vec![]);
    s.put(50.0, 60.0, 10.0, "Una frase normale che precede la tabella e la introduce.");
    for (i, (a, b, c)) in [("GNMT", "24.6", "39.92"), ("ConvS2S", "25.16", "40.46"), ("MoE", "26.03", "40.56")].iter().enumerate() {
        let y = 100.0 + 13.0 * i as f32;
        // le tre celle stanno sulla stessa riga del motore
        s.put(50.0, y, 10.0, a);
        s.0.pop();
        s.put(150.0, y, 10.0, b);
        s.0.pop();
        s.put(188.0, y, 10.0, c);
    }
    assert_eq!(s.read()[1], "T GNMT,24.6,39.92;ConvS2S,25.16,40.46;MoE,26.03,40.56");
}
#[test]
fn superscripts_stay_in_their_line_and_vertical_text_goes() {
    let mut s = Sheet(vec![]);
    s.put(50.0, 100.0, 10.0, "area n").put(80.0, 96.0, 6.0, "2").put(84.0, 100.0, 10.0, "vale sempre");
    for (i, c) in "arXiv:1706".chars().enumerate() { let y = 300.0 - i as f32 * 8.0; s.0.push(Char { c, rect: Rect::new(20.0, 800.0 - y, 30.0, 806.0 - y), size: 10.0, font: 0, color: [0; 3], made: false }); }
    assert_eq!(s.read(), ["P area n2vale sempre"]);
}
#[test]
fn separate_accents_join_their_letter() {
    let mut s = Sheet(vec![]);
    s.put(50.0, 60.0, 10.0, "Una versione na¨ıve del caff´e, e un segno ¨ solo.");
    assert_eq!(s.read(), ["P Una versione naïve del caffé, e un segno ¨ solo."]);
}
#[test]
fn drawings_are_found_and_boxes_are_not() {
    use turbopdf_convert::layout::figures;
    let page = Rect::new(0.0, 0.0, 600.0, 800.0);
    let mut o = PageObjects::default();
    for i in 0..8 { o.drawings.push(Rect::new(100.0 + 14.0 * i as f32, 500.0, 113.0 + 14.0 * i as f32, 560.0)) }
    // una tabella: solo linee dritte
    for i in 0..9 { o.rules.push(Rect::new(100.0, 100.0 + 20.0 * i as f32, 400.0, 100.5 + 20.0 * i as f32)) }
    // un riquadro dagli angoli tondi attorno a del testo
    o.drawings.push(Rect::new(100.0, 300.0, 400.0, 400.0));
    let f = figures(&o, page);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!((f[0].l, f[0].r) == (100.0, 211.0));
}
