//! Conversioni e OCR su documenti interi.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use turbopdf_convert::{Flow, compose, docx, epub, layout, markup, pptx, sheet, text};
use turbopdf_core::{Job, PageObjects, PageText, Picture, Rect};
use turbopdf_cos::edit::{self, Word};
use turbopdf_cos::field::{Kind, NewField};
use turbopdf_cos::{Editor, SaveKind};
use turbopdf_ocr::Engine as _;
use turbopdf_render::Pool;

use crate::{Shown, free_name, is_picture};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Docx,
    Xlsx,
    Pptx,
    Md,
    Html,
    Txt,
    Epub,
    Csv,
    Png,
    Jpg,
    Tiff,
}

impl Format {
    pub const ALL: [(Self, &'static str, &'static str); 11] = [
        (Self::Docx, "docx", "Word"), (Self::Xlsx, "xlsx", "Excel"), (Self::Pptx, "pptx", "PowerPoint"), (Self::Md, "md", "Markdown"), (Self::Html, "html", "HTML"), (Self::Txt, "txt", "Testo"), (Self::Epub, "epub", "EPUB"), (Self::Csv, "csv", "CSV"),
        (Self::Png, "png", "PNG"), (Self::Jpg, "jpg", "JPEG"), (Self::Tiff, "tiff", "TIFF"),
    ];
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().find(|f| f.1.eq_ignore_ascii_case(s)).map(|f| f.0)
    }
    pub fn ext(self) -> &'static str {
        Self::ALL.iter().find(|f| f.0 == self).unwrap().1
    }
}

/// I disegni vettoriali non hanno un equivalente nei formati d'ufficio: si portano come immagine, con le loro scritte.
fn figures(shown: &Shown, page: usize, text: &PageText, objects: &PageObjects) -> Result<Vec<Picture>> {
    let mut found = layout::figures(objects, text.geom.crop);
    for r in &mut found {
        // le scritte a cavallo del bordo fanno parte del disegno
        let edge = r.inflate(3.0);
        for c in text.chars.iter().filter(|c| !c.rect.is_empty() && c.rect.intersect(&edge).is_some()) {
            *r = Rect::new(r.l.min(c.rect.l), r.b.min(c.rect.b), r.r.max(c.rect.r), r.t.max(c.rect.t));
        }
        *r = r.inflate(2.0);
    }
    // un riquadro pieno di testo si legge meglio come testo
    found.retain(|r| text.chars.iter().filter(|c| !c.rect.is_empty() && r.contains(c.rect.center().0, c.rect.center().1)).count() < 900);
    if found.is_empty() { return Ok(Vec::new()) }
    let k = 200.0 / 72.0;
    let (w, h, mut px) = shown.pool.image(shown.doc, page as u32, text.geom.size(), k, false)?;
    px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    let whole = image::RgbaImage::from_raw(w, h, px).context("pagina")?;
    Ok(found.into_iter().filter_map(|rect| {
        let v = text.geom.rect_to_view(&rect);
        let (x, y) = ((v.0 * k).max(0.0) as u32, (v.1 * k).max(0.0) as u32);
        let (cw, ch) = (((v.2 * k) as u32).min(w.saturating_sub(x)), ((v.3 * k) as u32).min(h.saturating_sub(y)));
        (cw > 8 && ch > 8).then(|| Picture { rect, w: cw, h: ch, rgba: image::imageops::crop_imm(&whole, x, y, cw, ch).to_image().into_raw() })
    }).collect())
}

/// Struttura delle pagine scelte.
pub fn read(shown: &Shown, pages: &[usize], title: &str, pictures: bool, job: &Job) -> Result<Flow> {
    job.set_total(pages.len());
    let mut input = Vec::new();
    for p in pages {
        let (text, objects) = (shown.text(*p)?, shown.pool.objects(shown.doc, *p as u32, pictures)?);
        let figures = if pictures { figures(shown, *p, &text, &objects)? } else { Vec::new() };
        input.push(layout::Input { text, objects, links: shown.pool.links(shown.doc, *p as u32)?, figures });
        job.step()?;
    }
    Ok(layout::analyse(&input, title))
}

/// Blocchi di ogni pagina, nell'ordine in cui si leggono, per dare al PDF una struttura.
pub fn structure(shown: &Shown, job: &Job) -> Result<Vec<Vec<turbopdf_cos::tag::Part>>> {
    use turbopdf_convert::{Kind, plain};
    use turbopdf_cos::tag::{Part, Role};
    job.set_total(shown.sizes.len());
    let mut input = Vec::new();
    for p in 0..shown.sizes.len() {
        let (text, objects) = (shown.text(p)?, shown.pool.objects(shown.doc, p as u32, false)?);
        let mut areas = layout::figures(&objects, text.geom.crop);
        areas.extend(objects.images.iter().filter(|r| r.w() > 12.0 && r.h() > 12.0));
        // un'immagine grande come il foglio è una scansione: il testo riconosciuto sopra conta più di lei
        let page = text.geom.crop;
        areas.retain(|r| r.w() * r.h() < 0.8 * page.w() * page.h() && text.chars.iter().filter(|c| !c.rect.is_empty() && r.contains(c.rect.center().0, c.rect.center().1)).count() < 900);
        let mut figures: Vec<Picture> = Vec::new();
        for r in areas { if !figures.iter().any(|f: &Picture| f.rect.inflate(1.0).contains(r.center().0, r.center().1)) { figures.push(Picture { rect: r, w: 1, h: 1, rgba: Vec::new() }) } }
        input.push(layout::Input { text, objects, links: shown.pool.links(shown.doc, p as u32)?, figures });
        job.step()?;
    }
    let caption = |s: &str| { let l = s.trim_start().to_lowercase(); ["figura", "figure", "fig.", "grafico", "schema", "chart", "immagine", "image"].iter().any(|k| l.strip_prefix(k).is_some_and(|r| r.trim_start().starts_with(|c: char| c.is_ascii_digit()))) };
    Ok(layout::in_place(&input).pages.into_iter().map(|p| {
        let words = |k: &Kind| if let Kind::Para(r, _) | Kind::Heading(_, r) = k { Some(plain(r)) } else { None };
        p.blocks.iter().map(|b| {
            let (x, y, w, h) = b.at;
            let role = match &b.kind {
                Kind::Heading(l, r) if !caption(&plain(r)) => Role::Heading(*l),
                Kind::List { ordered, .. } => Role::List { ordered: *ordered, rows: b.rows.clone() },
                Kind::Table(cells) if b.grid.is_some() => {
                    let (xs, ys) = b.grid.clone().unwrap();
                    // un'intestazione si riconosce se è in grassetto e il resto no, o se è l'unica riga senza numeri: nel dubbio non si dichiara
                    let bold = |r: &Vec<Vec<turbopdf_convert::Run>>| r.iter().flatten().filter(|x| !x.text.trim().is_empty()).all(|x| x.bold);
                    let digits = |r: &Vec<Vec<turbopdf_convert::Run>>| r.iter().skip(1).any(|c| plain(c).chars().any(|c| c.is_ascii_digit()));
                    let full = cells.first().is_some_and(|r| r.iter().skip(1).all(|c| !plain(c).trim().is_empty()));
                    let head = cells.len() > 1 && full && (bold(&cells[0]) && !cells[1..].iter().all(bold) || !digits(&cells[0]) && cells[1..].iter().all(digits));
                    Role::Table { xs, ys, head }
                }
                Kind::Code(_) => Role::Code,
                // la didascalia l'ha scritta l'autore: è la descrizione migliore che si possa avere senza chiederla
                Kind::Picture { .. } => Role::Figure { alt: p.blocks.iter().filter(|o| o.at.0 < x + w && o.at.0 + o.at.2 > x).filter_map(|o| { let far = (o.at.1 - y - h).abs().min((y - o.at.1 - o.at.3).abs()); words(&o.kind).filter(|t| far < 40.0 && caption(t)).map(|t| (far, t)) }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1).unwrap_or_default() },
                _ => Role::Paragraph,
            };
            Part { at: Rect::new(x, y, x + w, y + h), role }
        }).collect()
    }).collect())
}

/// Esporta e restituisce i file scritti con le note su ciò che si è perso.
pub fn export(shown: &Shown, pages: &[usize], f: Format, to: &Path, dpi: f32, job: &Job) -> Result<(Vec<PathBuf>, Vec<String>)> {
    let title = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let dir = to.parent().map(PathBuf::from).unwrap_or_default();
    if matches!(f, Format::Png | Format::Jpg | Format::Tiff) {
        job.set_total(pages.len());
        let mut out = Vec::new();
        for p in pages {
            let im = shown.rgb(*p, dpi)?;
            let name = if pages.len() == 1 { to.to_path_buf() } else { free_name(&dir, &format!("{title} {:03}", p + 1), f.ext()) };
            let mut b = std::io::Cursor::new(Vec::new());
            match f {
                Format::Jpg => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 90).encode_image(&im)?,
                Format::Tiff => im.write_to(&mut b, image::ImageFormat::Tiff)?,
                _ => im.write_to(&mut b, image::ImageFormat::Png)?,
            }
            turbopdf_core::store::write(&name, b.get_ref())?;
            out.push(name);
            job.step()?;
        }
        return Ok((out, vec![]));
    }
    let flow = read(shown, pages, &title, !matches!(f, Format::Txt | Format::Csv | Format::Xlsx), job)?;
    let mut out = vec![to.to_path_buf()];
    let bytes = match f {
        Format::Docx => docx::write(&flow)?,
        Format::Xlsx => sheet::xlsx(&flow)?,
        Format::Pptx => pptx::write(&flow)?,
        Format::Epub => epub::write(&flow, "it")?,
        Format::Csv => sheet::csv(&flow)?.into_bytes(),
        Format::Txt => text::txt(&flow).into_bytes(),
        Format::Html => text::html(&flow)?.into_bytes(),
        Format::Md => {
            let folder = format!("{title} - figure");
            let (s, pics) = text::md(&flow, &folder)?;
            if !pics.is_empty() {
                std::fs::create_dir_all(dir.join(&folder))?;
                for (n, d) in pics {
                    std::fs::write(dir.join(&folder).join(n), d)?;
                }
                out.push(dir.join(folder));
            }
            s.into_bytes()
        }
        _ => unreachable!(),
    };
    turbopdf_core::store::write(to, &bytes)?;
    let mut notes = flow.notes;
    if f == Format::Docx || f == Format::Epub { notes.push("Il testo è stato reimpaginato: posizioni e colonne originali non sono conservate.".into()) }
    if matches!(f, Format::Xlsx | Format::Csv) { notes.push("Sono state esportate solo le tabelle riconosciute.".into()) }
    Ok((out, notes))
}

pub fn can_import(p: &Path) -> bool {
    is_picture(p) || turbopdf_win::office::app_for(p).is_some() || p.extension().is_some_and(|e| ["md", "markdown", "txt", "html", "htm"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Un'immagine citata da un documento, cercata solo a partire dalla sua cartella. Un percorso completo potrebbe
/// indicare un server (`\\server\…`): Windows proverebbe a farsi riconoscere da chi ha scritto il file.
fn beside(base: &Path, cited: &str) -> Option<PathBuf> {
    use std::path::Component::{Prefix, RootDir};
    let cited = cited.replace("%20", " ");
    if cited.contains("://") || cited.starts_with("data:") || cited.starts_with(['/', '\\']) || Path::new(&cited).components().any(|c| matches!(c, Prefix(_) | RootDir)) { return None }
    Some(base.join(cited))
}

/// Crea un PDF da un altro tipo di file. Restituisce le note.
pub fn import(input: &Path, to: &Path) -> Result<Vec<String>> {
    let ext = input.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let title = input.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if turbopdf_win::office::app_for(input).is_some() {
        let who = turbopdf_win::office::to_pdf(input, to)?;
        return Ok(vec![format!("Convertito con {who}.")]);
    }
    if is_picture(input) {
        crate::merge(&[(input.to_path_buf(), None)], &Job::default())?.save(to, SaveKind::Rewrite)?;
        return Ok(vec![]);
    }
    let raw = std::fs::read(input).with_context(|| input.display().to_string())?;
    // i file di testo vecchi non sono in UTF-8
    let s = String::from_utf8(raw).unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect());
    let base = input.parent().map(PathBuf::from).unwrap_or_default();
    let picture = |u: &str| {
        let im = image::open(beside(&base, u)?).ok()?.to_rgba8();
        Some((im.width(), im.height(), im.into_raw()))
    };
    let flow = match ext.as_str() {
        "md" | "markdown" => markup::markdown(&s, &title, picture),
        "html" | "htm" => markup::html(&s, &title, picture),
        "txt" => markup::text(&s, &title),
        _ => bail!("i file .{ext} non si possono convertire in PDF"),
    };
    compose::pdf(&flow, (595.0, 842.0))?.save(to, SaveKind::Rewrite)?;
    Ok(flow.notes)
}

/// Riconosce il testo delle pagine che non ne hanno. `editable` lo scrive visibile, coprendo l'originale.
pub fn ocr(e: &mut Editor, shown: &Shown, pages: &[usize], language: Option<&str>, editable: bool, force: bool, job: &Job) -> Result<(usize, usize)> {
    let ids = e.page_ids();
    let todo: Vec<usize> = pages.iter().copied().filter(|p| force || !edit::has_text(e.doc(), ids[*p])).collect();
    job.set_total(todo.len());
    let engine = turbopdf_ocr::Windows;
    let mut words = 0;
    let mut found = Vec::new();
    for p in &todo {
        let (w, h) = shown.sizes[*p];
        // 300 dpi, meno se il foglio è enorme
        let dpi = 300f32.min(4000.0 * 72.0 / w.max(h));
        let im = shown.rgb(*p, dpi)?;
        let lines = engine.recognize(&im, language)?;
        let k = 72.0 / dpi;
        let paper: Vec<[f32; 3]> = lines.iter().map(|l| paper(&im, l)).collect();
        let lines: Vec<Vec<Word>> = lines.into_iter().map(|l| l.into_iter().map(|w| Word { text: w.text, x: w.x * k, y: w.y * k, w: w.w * k, h: w.h * k }).collect()).collect();
        words += lines.iter().map(Vec::len).sum::<usize>();
        found.push((ids[*p], lines, paper));
        job.step()?;
    }
    if !found.is_empty() {
        e.run("Riconosci testo", |tx| found.iter().try_for_each(|(p, l, c)| edit::ocr_layer(tx, *p, l, editable.then_some(c))))?;
    }
    Ok((todo.len(), words))
}

/// Colore della carta attorno a una riga: il più chiaro fra i toni frequenti ai bordi.
fn paper(im: &image::RgbImage, l: &[turbopdf_ocr::Word]) -> [f32; 3] {
    let (x0, y0) = (l.iter().map(|w| w.x).fold(f32::MAX, f32::min), l.iter().map(|w| w.y).fold(f32::MAX, f32::min));
    let (x1, y1) = (l.iter().map(|w| w.x + w.w).fold(0.0, f32::max), l.iter().map(|w| w.y + w.h).fold(0.0, f32::max));
    let mut px: Vec<[u8; 3]> = Vec::new();
    for i in 0..64 {
        let x = x0 + (x1 - x0) * i as f32 / 63.0;
        for y in [y0 - 3.0, y1 + 3.0] {
            if x >= 0.0 && y >= 0.0 && (x as u32) < im.width() && (y as u32) < im.height() { px.push(im.get_pixel(x as u32, y as u32).0) }
        }
    }
    if px.is_empty() { return [1.0; 3] }
    px.sort_by_key(|p| p.iter().map(|c| *c as u32).sum::<u32>());
    px[px.len() * 3 / 5].map(|c| c as f32 / 255.0)
}

/// Testo di un'area della pagina, senza cambiare il documento.
pub fn ocr_area(shown: &Shown, page: usize, area: Rect, language: Option<&str>) -> Result<String> {
    let g = shown.text(page)?.geom;
    let im = shown.rgb(page, 300.0)?;
    let k = 300.0 / 72.0;
    let v = g.rect_to_view(&area);
    let (x, y) = (((v.0 * k).max(0.0) as u32).min(im.width() - 1), ((v.1 * k).max(0.0) as u32).min(im.height() - 1));
    let (w, h) = (((v.2 * k) as u32).min(im.width() - x), ((v.3 * k) as u32).min(im.height() - y));
    ensure!(w > 20 && h > 20, "area troppo piccola");
    let cut = image::imageops::crop_imm(&im, x, y, w, h).to_image();
    Ok(turbopdf_ocr::Windows.recognize(&cut, language)?.iter().map(|l| l.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n"))
}

/// Differenza fra due documenti, parola per parola.
pub struct Compared {
    /// Vecchio a sinistra, nuovo a destra, con le differenze colorate.
    pub report: Editor,
    pub removed: usize,
    pub added: usize,
}

pub fn compare(pool: &Arc<Pool>, a: &Path, b: &Path, job: &Job) -> Result<Compared> {
    use turbopdf_core::diff::{Change, diff};
    use turbopdf_cos::annot::{self, Shape, Style};
    let docs = [Shown::file(pool, a, None)?, Shown::file(pool, b, None)?];
    job.set_total(docs[0].sizes.len() + docs[1].sizes.len());
    // parole con pagina e riquadro
    let mut words: [Vec<(String, usize, Vec<Rect>)>; 2] = Default::default();
    for (k, d) in docs.iter().enumerate() {
        for p in 0..d.sizes.len() {
            let t = d.text(p)?;
            let mut i = 0;
            while i < t.chars.len() {
                let a = i + t.chars[i..].iter().take_while(|c| c.c.is_whitespace()).count();
                let b = a + t.chars[a..].iter().take_while(|c| !c.c.is_whitespace()).count();
                if b > a { words[k].push((t.text(a..b), p, t.rects(a..b))) }
                i = b.max(i + 1);
            }
            job.step()?;
        }
    }
    let texts: Vec<Vec<&str>> = words.iter().map(|w| w.iter().map(|w| w.0.as_str()).collect()).collect();
    let changes = diff(&texts[0], &texts[1]);
    let mut marks: [std::collections::BTreeMap<usize, Vec<Rect>>; 2] = Default::default();
    let (mut removed, mut added) = (0, 0);
    for c in &changes {
        let (k, i) = match c { Change::Removed(i) => { removed += 1; (0, *i) } Change::Added(i) => { added += 1; (1, *i) } _ => continue };
        let w = &words[k][i];
        marks[k].entry(w.1).or_default().extend(&w.2);
    }
    let mut parts = Vec::new();
    for (k, path) in [a, b].into_iter().enumerate() {
        let mut e = Editor::open(path, None)?;
        let ids = e.page_ids();
        let color = if k == 0 { [1.0, 0.55, 0.5] } else { [0.5, 0.9, 0.5] };
        e.run("Differenze", |tx| marks[k].iter().try_for_each(|(p, r)| annot::add(tx, ids[*p], &Shape::Highlight(r.clone()), &Style { color, ..Style::default() }, "", "turboPDF").map(|_| ())))?;
        parts.push(e);
    }
    // pagine alternate, poi due per foglio
    let mut report = Editor::blank();
    let n = parts.iter().map(|p| p.page_ids().len()).max().unwrap_or(0);
    report.run("Confronto", |tx| {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for (k, e) in parts.iter().enumerate() {
            let at = tx.pages().len();
            let ids = turbopdf_cos::pages::import(tx, e.doc(), &e.page_ids(), at, None)?;
            if k == 0 { left = ids } else { right = ids }
        }
        let size = docs[0].sizes[0];
        let mut order = Vec::new();
        for i in 0..n {
            for side in [&left, &right] {
                order.push(match side.get(i) { Some(p) => *p, None => turbopdf_cos::pages::insert_blank(tx, 0, size)? });
            }
        }
        turbopdf_cos::pages::set_order(tx, &order)?;
        turbopdf_cos::pages::n_up(tx, 2, 1, (size.0.max(size.1) * 1.42, size.0.max(size.1)))
    })?;
    Ok(Compared { report, removed, added })
}

/// Trova i punti da compilare: righe di trattini, linee dopo un'etichetta, quadratini vuoti.
pub fn detect_fields(shown: &Shown, taken: &[String], job: &Job) -> Result<Vec<NewField>> {
    let mut out: Vec<NewField> = Vec::new();
    let mut used: std::collections::BTreeSet<String> = taken.iter().cloned().collect();
    job.set_total(shown.sizes.len());
    for p in 0..shown.sizes.len() {
        let t = shown.text(p)?;
        let o = shown.pool.objects(shown.doc, p as u32, false)?;
        // etichetta: le parole appena a sinistra, o subito sopra
        let label = |r: &Rect| -> String {
            let near = |c: &&turbopdf_core::Char| !c.rect.is_empty() && c.c != '_';
            let left: Vec<_> = t.chars.iter().filter(near).filter(|c| c.rect.center().1 > r.b - 3.0 && c.rect.center().1 < r.b + 14.0 && c.rect.r <= r.l + 2.0 && r.l - c.rect.r < 170.0).collect();
            let pick = if left.is_empty() { t.chars.iter().filter(near).filter(|c| c.rect.b > r.b + 8.0 && c.rect.b < r.b + 30.0 && c.rect.l >= r.l - 4.0 && c.rect.r <= r.r + 4.0).collect() } else { left };
            let mut s = String::new();
            let mut end = None;
            for c in pick { if end.is_some_and(|e| c.rect.l - e > 1.5) { s.push(' ') } s.push(c.c); end = Some(c.rect.r) }
            s.split_whitespace().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ").trim_end_matches([':', '.', ' ']).replace('.', "").chars().take(48).collect()
        };
        let mut add = |r: Rect, kind: Kind, name: String| {
            if out.iter().any(|f| f.page == p && f.rects[0].intersect(&r).is_some_and(|i| i.w() * i.h() > 0.3 * r.w() * r.h())) { return }
            let base = if name.trim().is_empty() { format!("Campo p{}", p + 1) } else { name.trim().to_string() };
            let name = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} {i}"))).find(|n| !used.contains(n)).unwrap();
            used.insert(name.clone());
            out.push(NewField { name, kind, page: p, rects: vec![r], required: false });
        };
        let text = |h: f32| Kind::Text { multiline: h > 30.0, password: false, comb: None, max: None };
        let mut i = 0;
        while i < t.chars.len() {
            let n = t.chars[i..].iter().take_while(|c| c.c == '_').count();
            if n >= 4 {
                let r = t.rects(i..i + n)[0];
                let r = Rect::new(r.l, r.b, r.r, r.b + r.h().max(13.0));
                add(r, text(0.0), label(&r));
            }
            i += n.max(1);
        }
        for r in o.rules.iter().filter(|r| r.w() > 40.0 && r.h() < 2.0) {
            let above = Rect::new(r.l, r.t + 0.5, r.r, r.t + 14.0);
            let busy = t.chars.iter().any(|c| !c.rect.is_empty() && above.contains(c.rect.center().0, c.rect.center().1));
            // più linee vicine sono una tabella, non un campo
            let grid = o.rules.iter().filter(|q| (q.w() > 40.0 && (q.l - r.l).abs() < 2.0 && (q.b - r.b).abs() > 3.0 && (q.b - r.b).abs() < 24.0) || q.h() > 8.0 && q.w() < 2.0 && (q.l - r.l).abs() < 2.0).count() > 1;
            let name = label(&above);
            if !busy && !grid && !name.is_empty() && r.w() < 0.8 * shown.sizes[p].0 { add(above, text(0.0), name) }
        }
        // i quadratini arrivano come quattro lati: basso, alto, sinistra, destra
        for q in o.rules.windows(4) {
            let b = q.iter().skip(1).fold(q[0], |a, r| a.union(r));
            if (6.0..=18.0).contains(&b.w()) && (b.w() - b.h()).abs() < 2.0 && !t.chars.iter().any(|c| !c.rect.is_empty() && b.contains(c.rect.center().0, c.rect.center().1)) {
                let after: String = t.chars.iter().filter(|c| c.rect.l > b.r && c.rect.l < b.r + 120.0 && c.rect.center().1 > b.b && c.rect.center().1 < b.t).map(|c| c.c).collect();
                add(b, Kind::Check, after.split_whitespace().take(3).collect::<Vec<_>>().join(" ").replace('.', ""));
            }
        }
        job.step()?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::beside;
    use std::path::Path;
    #[test]
    fn a_document_never_reaches_a_server() {
        let base = Path::new(r"C:\carte");
        for bad in [r"\\server\x.png", "//server/x.png", r"\\?\UNC\server\x.png", r"C:\altro.png", "C:altro.png", "/x.png", "file://server/x.png", "https://a.it/x.png", "data:image/png,x", "%20/../x.png:"] {
            let got = beside(base, bad);
            assert!(got.as_ref().is_none_or(|p| p.starts_with(base)), "{bad}: {got:?}");
        }
        assert_eq!(beside(base, "img/due%20foto.png").unwrap(), base.join("img/due foto.png"));
        assert!(beside(base, "../img/x.png").is_some());
    }
}
