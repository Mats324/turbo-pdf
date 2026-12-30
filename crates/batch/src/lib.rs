//! Operazioni su file interi, uguali per app, riga di comando ed elaborazione in serie.
pub mod convert;
pub mod insight;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use turbopdf_core::{FindOptions, Job, Rect};
use turbopdf_cos::overlay::{self, Mark};
use turbopdf_cos::redact::{self, Style};
use turbopdf_cos::secure::Allow;
use turbopdf_cos::{Editor, SaveKind, annot, compress, pages};
use turbopdf_render::{DocId, Pool, Source};

#[derive(Clone, Debug)]
pub enum Op {
    Compress(compress::Options),
    Protect { open: String, owner: String, allow: Allow },
    Unprotect,
    Mark(Mark),
    Flatten,
    CleanMetadata,
    /// Termini da togliere ovunque compaiano.
    Redact { terms: Vec<String>, style: Style },
    Split(Split),
    DropBlank,
    Ocr { language: String, editable: bool },
    PdfA,
    Export(convert::Format),
    /// Da altri formati a PDF.
    Import,
    /// Cerca e sostituisce nel testo delle pagine.
    Replace { find: String, with: String, options: FindOptions },
    /// Più operazioni sullo stesso file, una dopo l'altra. Esportazione e divisione solo in fondo.
    Steps(Vec<Op>),
}

#[derive(Clone, Debug)]
pub enum Split {
    Every(usize),
    Outline,
    /// Un file per gruppo, scritti come `1-3;4-`.
    Ranges(String),
}

impl Op {
    /// Aggiunta al nome del file prodotto.
    pub fn suffix(&self) -> &'static str {
        match self {
            Self::Compress(_) => "compresso",
            Self::Protect { .. } => "protetto",
            Self::Unprotect => "aperto",
            Self::Mark(_) => "segnato",
            Self::Flatten => "appiattito",
            Self::CleanMetadata => "ripulito",
            Self::Redact { .. } => "censurato",
            Self::Split(_) => "parte",
            Self::DropBlank => "senza-vuote",
            Self::Ocr { .. } => "ocr",
            Self::PdfA => "archivio",
            Self::Replace { .. } => "sostituito",
            Self::Steps(_) => "elaborato",
            Self::Export(_) | Self::Import => "",
        }
    }
}

/// Documento aperto per il disegno, chiuso da solo.
pub struct Shown {
    pub pool: Arc<Pool>,
    pub doc: DocId,
    pub sizes: Vec<(f32, f32)>,
}
impl Shown {
    pub fn file(pool: &Arc<Pool>, path: &Path, password: Option<&str>) -> Result<Self> {
        Self::open(pool, Source::File(std::path::absolute(path)?.to_string_lossy().into_owned()), password)
    }
    pub fn bytes(pool: &Arc<Pool>, b: Vec<u8>) -> Result<Self> {
        Self::open(pool, Source::Bytes(b), None)
    }
    fn open(pool: &Arc<Pool>, s: Source, password: Option<&str>) -> Result<Self> {
        let doc = pool.add(s, password.map(Into::into));
        match pool.sizes(doc) {
            Ok(sizes) => Ok(Self { pool: pool.clone(), doc, sizes }),
            Err(e) => {
                pool.remove(doc);
                Err(e)
            }
        }
    }
    pub fn rgb(&self, page: usize, dpi: f32) -> Result<image::RgbImage> {
        let (w, h, px) = self.pool.image(self.doc, page as u32, self.sizes[page], dpi / 72.0, true)?;
        image::RgbImage::from_raw(w, h, px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect()).context("immagine della pagina")
    }
    pub fn text(&self, page: usize) -> Result<turbopdf_core::PageText> {
        self.pool.text(self.doc, page as u32)
    }
}
impl Drop for Shown {
    fn drop(&mut self) {
        self.pool.remove(self.doc);
    }
}

/// Nome libero nella cartella: non si sovrascrive mai nulla.
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean: String = stem.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').chars().take(120).collect::<String>();
    let clean = if clean.is_empty() { "documento".into() } else { clean };
    std::iter::once(String::new()).chain((2..).map(|i| format!(" ({i})"))).map(|s| dir.join(format!("{clean}{s}.{ext}"))).find(|p| !p.exists()).unwrap()
}

/// Un filo sopra e sotto; ai lati no, o si prenderebbero le lettere accanto.
fn margin(r: Rect) -> Rect {
    Rect { b: r.b - 0.5, t: r.t + 0.5, ..r }
}

/// Punti in cui compaiono i termini, pagina per pagina.
pub fn locate(shown: &Shown, terms: &[String], job: &Job) -> Result<Vec<(usize, Vec<Rect>)>> {
    let mut out = Vec::new();
    for p in 0..shown.sizes.len() {
        job.check()?;
        let t = shown.text(p)?;
        let rects: Vec<Rect> = terms.iter().flat_map(|q| t.find(q, FindOptions::default())).flat_map(|r| t.rects(r)).map(margin).collect();
        if !rects.is_empty() {
            out.push((p, rects));
        }
    }
    Ok(out)
}

/// Censura completa: contenuto, titoli, metadati, e verifica del risultato prima di scriverlo.
/// Restituisce quante pagine sono diventate immagini.
pub fn redact(e: &mut Editor, shown: &Shown, marks: &[(usize, Vec<Rect>)], terms: &[String], style: &Style) -> Result<usize> {
    let n = e.redact(marks, style, |p| shown.rgb(p, 200.0))?;
    e.run("Censura", |tx| {
        if !terms.is_empty() {
            redact::strings(tx, terms)?;
        }
        redact::metadata(tx)
    })?;
    let bytes = e.to_bytes()?;
    redact::verify(&bytes, terms)?;
    // il secondo controllo legge il risultato come farebbe chiunque: con un motore PDF
    let after = Shown::bytes(&shown.pool, bytes)?;
    for (p, areas) in marks {
        let t = after.text(*p)?;
        for c in t.chars.iter().filter(|c| !c.made && !c.c.is_whitespace()) {
            let (x, y) = c.rect.center();
            ensure!(style.label.contains(c.c) || !areas.iter().any(|a| a.contains(x, y)), "a pagina {} resta del testo sotto la censura: il file non è stato scritto", p + 1);
        }
        for q in terms {
            ensure!(t.find(q, FindOptions::default()).is_empty(), "«{q}» si legge ancora a pagina {}: il file non è stato scritto", p + 1);
        }
    }
    Ok(n)
}

/// Sostituisce ovunque, un paragrafo alla volta. Restituisce quante volte e cosa controllare.
pub fn replace_all(e: &mut Editor, find: &str, with: &str, o: FindOptions, job: &Job) -> Result<(usize, String)> {
    use turbopdf_cos::edit;
    ensure!(!find.is_empty(), "scrivi cosa cercare");
    let (mut count, mut tight, mut font, mut missed) = (0, 0, false, 0);
    let ids = e.page_ids();
    e.run("Cerca e sostituisci", |tx| {
        for id in ids {
            job.check()?;
            let targets: Vec<String> = edit::read(tx.doc(), id)?.blocks.into_iter().map(|b| b.text).filter(|t| !swap(t, find, with, o).0.is_empty()).collect();
            for old in targets {
                // dopo ogni modifica i paragrafi si rileggono: gli indici possono cambiare
                let Some(i) = edit::read(tx.doc(), id)?.blocks.iter().position(|b| b.text == old) else { missed += 1; continue };
                let (at, new) = swap(&old, find, with, o);
                if new.trim().is_empty() { edit::delete(tx, id, i)?; count += at.len(); continue }
                let r = edit::replace(tx, id, i, &new, &Default::default())?;
                count += at.len();
                tight += (r.overlaps || r.shrunk > 0) as usize;
                font |= !r.substituted.is_empty();
            }
        }
        Ok(())
    })?;
    let mut notes = Vec::new();
    if tight > 0 { notes.push(format!("{tight} paragrafi ora sono più stretti o coprono ciò che segue: controllali")) }
    if font { notes.push("alcune lettere sono scritte con un font simile".into()) }
    if missed > 0 { notes.push(format!("{missed} paragrafi non modificati")) }
    Ok((count, notes.join("; ")))
}

/// Posizioni trovate e testo nuovo. Un a capo nel paragrafo vale uno spazio.
fn swap(s: &str, find: &str, with: &str, o: FindOptions) -> (Vec<usize>, String) {
    let fold = |c: char| if c.is_whitespace() { ' ' } else if o.case { c } else { c.to_lowercase().next().unwrap_or(c) };
    let (t, q): (Vec<char>, Vec<char>) = (s.chars().collect(), find.chars().map(fold).collect());
    let (mut at, mut out, mut i) = (Vec::new(), String::with_capacity(s.len()), 0);
    while i < t.len() {
        let hit = i + q.len() <= t.len() && (0..q.len()).all(|k| fold(t[i + k]) == q[k]) && (!o.whole_word || (!(i > 0 && t[i - 1].is_alphanumeric()) && !t.get(i + q.len()).is_some_and(|c| c.is_alphanumeric())));
        if hit { at.push(i); out.push_str(with); i += q.len() } else { out.push(t[i]); i += 1 }
    }
    (at, out)
}

/// Struttura PDF/UA per i lettori di schermo, ricavata dall'aspetto delle pagine. Va controllata da una persona.
pub fn tag(e: &mut Editor, shown: &Shown, title: &str, language: &str, declare: bool, job: &Job) -> Result<turbopdf_cos::tag::Outcome> {
    let mut parts = convert::structure(shown, job)?;
    e.run("Struttura", |tx| turbopdf_cos::tag::apply(tx, &mut parts, title, language, declare))
}

/// Titoli del documento come indice: nome, livello, pagina, altezza sulla pagina.
pub fn headings(shown: &Shown, job: &Job) -> Result<Vec<(String, u16, usize, Option<f32>)>> {
    let all: Vec<usize> = (0..shown.sizes.len()).collect();
    let flow = convert::read(shown, &all, "", false, job)?;
    let mut out: Vec<(String, u16, usize, Option<f32>)> = Vec::new();
    for (p, page) in flow.pages.iter().enumerate() {
        let geom = shown.text(p)?.geom;
        for b in &page.blocks {
            let turbopdf_convert::Kind::Heading(level, runs) = &b.kind else { continue };
            let t = turbopdf_convert::plain(runs).split_whitespace().collect::<Vec<_>>().join(" ");
            // un numero di pagina o una riga di testo grande non è un titolo
            if t.chars().filter(|c| c.is_alphabetic()).count() < 3 || t.chars().count() > 140 { continue }
            out.push((t, *level as u16, p, Some(geom.to_page(b.at.0, b.at.1).1)));
        }
    }
    // righe di un sommario e parole sparse di una figura: grandi come titoli, ma non lo sono
    let listed = |t: &str| t.split_whitespace().count() > 1 && t.split_whitespace().next_back().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit()));
    let label = |t: &str| !t.contains(' ') && !t.chars().any(|c| c.is_ascii_digit());
    let crowd = |f: &dyn Fn(&str) -> bool| -> std::collections::HashSet<usize> { let mut n = std::collections::HashMap::<usize, usize>::new(); out.iter().filter(|h| f(&h.0)).for_each(|h| *n.entry(h.2).or_default() += 1); n.into_iter().filter(|x| x.1 >= 3).map(|x| x.0).collect() };
    let (toc, art) = (crowd(&listed), crowd(&label));
    out.retain(|h| !(toc.contains(&h.2) && listed(&h.0)) && !(art.contains(&h.2) && label(&h.0)));
    // intestazioni ripetute su molte pagine
    let mut seen = std::collections::HashMap::<String, usize>::new();
    out.iter().for_each(|h| *seen.entry(h.0.to_lowercase()).or_default() += 1);
    out.retain(|h| seen[&h.0.to_lowercase()] <= 3);
    // i livelli partono da zero e scendono di uno alla volta
    let mut path: Vec<u16> = Vec::new();
    for h in &mut out {
        while path.last().is_some_and(|l| *l >= h.1) { path.pop(); }
        path.push(h.1);
        h.1 = path.len() as u16 - 1;
    }
    Ok(out)
}

/// Pagine senza alcun segno.
pub fn blank_pages(shown: &Shown, job: &Job) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    for p in 0..shown.sizes.len() {
        job.check()?;
        let im = shown.rgb(p, 40.0)?;
        let dark = im.pixels().filter(|p| p.0.iter().any(|c| *c < 235)).count();
        // qualche granello di uno scanner non conta
        if dark * 5000 < (im.width() * im.height()) as usize {
            out.push(p);
        }
    }
    Ok(out)
}

/// Applica un'operazione a un documento già aperto. `Split` non modifica: usa [`split`].
pub fn apply(op: &Op, e: &mut Editor, shown: &Shown, file: &str, job: &Job) -> Result<String> {
    let all: Vec<usize> = (0..shown.sizes.len()).collect();
    Ok(match op {
        Op::Compress(o) => format!("{} immagini ridotte", e.run("Comprimi", |tx| compress::run(tx, o, job))?),
        Op::Protect { open, owner, allow } => {
            e.protect(open, owner, *allow)?;
            "protetto con AES-256".into()
        }
        Op::Unprotect => {
            e.unprotect();
            "protezione tolta".into()
        }
        Op::Mark(m) => {
            e.run("Aggiungi a ogni pagina", |tx| overlay::apply(tx, &all, m, file))?;
            format!("{} pagine", all.len())
        }
        Op::Flatten => {
            let ids = e.page_ids();
            format!("{} elementi fissati", e.run("Appiattisci", |tx| ids.iter().map(|p| annot::flatten(tx, *p, true)).sum::<Result<usize>>())?)
        }
        Op::CleanMetadata => {
            e.run("Pulisci metadati", redact::metadata)?;
            "metadati tolti".into()
        }
        Op::Redact { terms, style } => {
            let marks = locate(shown, terms, job)?;
            let n: usize = marks.iter().map(|m| m.1.len()).sum();
            let pics = redact(e, shown, &marks, terms, style)?;
            if pics > 0 { format!("{n} punti censurati, {pics} pagine trasformate in immagine") } else { format!("{n} punti censurati") }
        }
        Op::DropBlank => {
            let b = blank_pages(shown, job)?;
            ensure!(b.len() < all.len(), "tutte le pagine sono vuote");
            if !b.is_empty() {
                e.run("Elimina pagine vuote", |tx| pages::delete(tx, &b))?;
            }
            format!("{} pagine vuote tolte", b.len())
        }
        Op::Ocr { language, editable } => {
            let (n, w) = convert::ocr(e, shown, &all, Some(language), *editable, false, job)?;
            if n == 0 { "tutte le pagine hanno già il testo".into() } else { format!("{n} pagine riconosciute, {w} parole") }
        }
        Op::Replace { find, with, options } => {
            let r = replace_all(e, find, with, *options, job)?;
            format!("{} sostituzioni{}", r.0, if r.1.is_empty() { String::new() } else { format!(". {}", r.1) })
        }
        Op::Steps(l) => {
            let mut notes = Vec::new();
            for (i, op) in l.iter().enumerate() {
                // ogni passo lavora sulle pagine lasciate dal precedente
                let now = if i == 0 { None } else { Some(Shown::bytes(&shown.pool, e.to_bytes()?)?) };
                notes.push(apply(op, e, now.as_ref().unwrap_or(shown), file, job)?);
            }
            notes.join("; ")
        }
        Op::PdfA => {
            let title = Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let notes = e.run("PDF/A", |tx| turbopdf_cos::pdfa::convert(tx, &title))?;
            format!("preparato secondo PDF/A-2b. {}", notes.join(" "))
        }
        Op::Split(_) | Op::Export(_) | Op::Import => bail!("questa operazione produce altri file"),
    })
}

pub fn split(e: &Editor, how: &Split, dir: &Path, stem: &str, job: &Job) -> Result<Vec<PathBuf>> {
    let ids = e.page_ids();
    let groups: Vec<(String, Vec<usize>)> = match how {
        Split::Every(n) => {
            ensure!(*n > 0, "servono almeno una pagina per file");
            pages::every(ids.len(), *n).into_iter().enumerate().map(|(i, g)| (format!("{stem} {:02}", i + 1), g)).collect()
        }
        Split::Outline => {
            let g = pages::by_outline(e.doc());
            ensure!(g.len() > 1, "il documento non ha segnalibri con cui dividerlo");
            g.into_iter().enumerate().map(|(i, (t, g))| (format!("{:02} {t}", i + 1), g)).collect()
        }
        Split::Ranges(s) => s.split(';').filter(|p| !p.trim().is_empty()).map(|p| Ok((format!("{stem} {}", p.trim()), turbopdf_core::range::pages(Some(p), ids.len())?))).collect::<Result<_>>()?,
    };
    ensure!(!groups.is_empty(), "nessun gruppo di pagine");
    job.set_total(groups.len());
    std::fs::create_dir_all(dir)?;
    let mut out = Vec::new();
    for (name, g) in groups {
        let list: Vec<_> = g.iter().map(|i| ids[*i]).collect();
        let mut part = pages::extract(e.doc(), &list)?;
        let to = free_name(dir, &name, "pdf");
        part.save(&to, SaveKind::Rewrite)?;
        out.push(to);
        job.step()?;
    }
    Ok(out)
}

/// Unisce PDF e immagini nell'ordine dato.
pub fn merge(files: &[(PathBuf, Option<String>)], job: &Job) -> Result<Editor> {
    ensure!(!files.is_empty(), "nessun file da unire");
    job.set_total(files.len());
    let mut e = Editor::blank();
    for (f, pw) in files {
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let label = || format!("{}", f.display());
        if is_picture(f) {
            let b = std::fs::read(f).with_context(label)?;
            e.run("Immagine", |tx| { let n = tx.pages().len(); overlay::picture_page(tx, n, &b, Some((595.0, 842.0))) }).with_context(label)?;
        } else {
            let src = Editor::open(f, pw.as_deref()).with_context(label)?;
            e.run("Unisci", |tx| { let n = tx.pages().len(); pages::import(tx, src.doc(), &src.page_ids(), n, Some(&name)) }).with_context(label)?;
        }
        job.step()?;
    }
    Ok(e)
}

pub fn is_picture(f: &Path) -> bool {
    f.extension().is_some_and(|e| ["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Un file dall'inizio alla fine. Restituisce i file scritti e una nota per l'utente.
pub fn file(pool: &Arc<Pool>, op: &Op, input: &Path, password: Option<&str>, dir: &Path, job: &Job) -> Result<(Vec<PathBuf>, String)> {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if let Op::Steps(l) = op {
        ensure!(!l.is_empty(), "nessuna operazione");
        ensure!(l[1..].iter().all(|o| !matches!(o, Op::Import)) && l[..l.len() - 1].iter().all(|o| !matches!(o, Op::Export(_) | Op::Split(_))), "la creazione va per prima, esportazione e divisione per ultime");
        // gli estremi cambiano tipo di file: i passi in mezzo lavorano su una copia che poi si toglie
        let work = dir.join(format!(".turbopdf-{}-{:x}", std::process::id(), input.as_os_str().len() ^ (job as *const Job as usize)));
        std::fs::create_dir_all(&work)?;
        let r = (|| {
            let (mut from, mut rest, mut notes) = (input.to_path_buf(), &l[..], Vec::new());
            let mut password = password;
            if let Some(Op::Import) = rest.first() {
                let (f, n) = file(pool, &Op::Import, &from, None, &work, job)?;
                (from, rest, password) = (f[0].clone(), &rest[1..], None);
                if !n.is_empty() { notes.push(n) }
            }
            let end = rest.last().filter(|o| matches!(o, Op::Export(_) | Op::Split(_)));
            let middle = &rest[..rest.len() - end.is_some() as usize];
            if !middle.is_empty() || end.is_none() {
                let mut e = Editor::open(&from, password)?;
                let shown = Shown::file(pool, &from, password)?;
                if !middle.is_empty() { notes.push(apply(&Op::Steps(middle.to_vec()), &mut e, &shown, &input.file_name().unwrap_or_default().to_string_lossy(), job)?) }
                let to = if end.is_some() { work.join(format!("{stem}.pdf")) } else { free_name(dir, &format!("{stem} - {}", op.suffix()), "pdf") };
                e.save(&to, SaveKind::Rewrite)?;
                (from, password) = (to, None);
            }
            let Some(end) = end else { return Ok((vec![from], notes.join("; "))) };
            let (files, n) = file(pool, end, &from, password, dir, job)?;
            notes.push(n);
            Ok((files, notes.join("; ")))
        })();
        let _ = std::fs::remove_dir_all(&work);
        return r;
    }
    if let Op::Import = op {
        std::fs::create_dir_all(dir)?;
        let to = free_name(dir, &stem, "pdf");
        let n = convert::import(input, &to)?;
        return Ok((vec![to], n.join(" ")));
    }
    if let Op::Export(f) = op {
        std::fs::create_dir_all(dir)?;
        let shown = Shown::file(pool, input, password)?;
        let (v, n) = convert::export(&shown, &(0..shown.sizes.len()).collect::<Vec<_>>(), *f, &free_name(dir, &stem, f.ext()), 150.0, job)?;
        return Ok((v, n.join(" ")));
    }
    let mut e = Editor::open(input, password)?;
    if let Op::Split(s) = op {
        let v = split(&e, s, dir, &stem, job)?;
        let n = v.len();
        return Ok((v, format!("{n} file")));
    }
    let shown = Shown::file(pool, input, password)?;
    let before = std::fs::metadata(input)?.len();
    let mut note = apply(op, &mut e, &shown, &input.file_name().unwrap_or_default().to_string_lossy(), job)?;
    std::fs::create_dir_all(dir)?;
    let to = free_name(dir, &format!("{stem} - {}", op.suffix()), "pdf");
    e.save(&to, SaveKind::Rewrite)?;
    if matches!(op, Op::Compress(_)) {
        let after = std::fs::metadata(&to)?.len();
        if after >= before {
            // peggiorare il file non è un servizio
            std::fs::copy(input, &to)?;
            note = "era già compatto: copiato com'era".into();
        } else {
            note = format!("{note}, da {} a {} KB", before / 1024, after / 1024);
        }
    }
    Ok((vec![to], note))
}

/// Molti file: un errore non ferma gli altri.
pub fn many(pool: &Arc<Pool>, op: &Op, inputs: &[PathBuf], dir: &Path, job: &Job, mut each: impl FnMut(&Path, &Result<(Vec<PathBuf>, String)>)) -> usize {
    let mut bad = 0;
    for f in inputs {
        if job.check().is_err() {
            break;
        }
        let r = file(pool, op, f, None, dir, &Job::default());
        bad += r.is_err() as usize;
        each(f, &r);
        let _ = job.step();
    }
    bad
}

/// Dati personali riconoscibili dalla forma. Sono proposte: chi censura decide.
pub fn locate_private(shown: &Shown, job: &Job) -> Result<Vec<(usize, Vec<Rect>)>> {
    let mut out = Vec::new();
    for p in 0..shown.sizes.len() {
        job.check()?;
        let t = shown.text(p)?;
        let mut rects = Vec::new();
        let mut i = 0;
        while i < t.chars.len() {
            // si guarda una parola alla volta, senza la punteggiatura ai bordi
            let a = i + t.chars[i..].iter().take_while(|c| c.c.is_whitespace()).count();
            let b = a + t.chars[a..].iter().take_while(|c| !c.c.is_whitespace()).count();
            if b > a {
                let edge = |c: char| !c.is_alphanumeric() && c != '+';
                let (mut x, mut y) = (a, b);
                while x < y && edge(t.chars[x].c) { x += 1 }
                while y > x && edge(t.chars[y - 1].c) { y -= 1 }
                let w: String = t.chars[x..y].iter().map(|c| c.c).collect();
                // IBAN e telefoni sono spesso scritti a gruppi
                let mut end = y;
                let mut long = w.clone();
                let mut k = y;
                while long.len() < 34 && k < t.chars.len() && t.chars[k].c == ' ' {
                    let n = t.chars[k + 1..].iter().take_while(|c| c.c.is_ascii_alphanumeric()).count();
                    if n == 0 { break }
                    long.extend(t.chars[k + 1..k + 1 + n].iter().map(|c| c.c));
                    k += 1 + n;
                    if is_iban(&long) || is_phone(&long) { end = k }
                }
                if end > y || is_private(&w) {
                    rects.extend(t.rects(x..end).into_iter().map(margin));
                    i = end;
                    continue;
                }
            }
            i = b.max(i + 1);
        }
        if !rects.is_empty() {
            out.push((p, rects));
        }
    }
    Ok(out)
}

fn is_private(w: &str) -> bool {
    let email = w.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@') && b.rsplit('.').next().is_some_and(|t| t.len() > 1 && t.chars().all(char::is_alphabetic)));
    email || is_iban(w) || is_tax_code(w) || is_phone(w)
}
fn is_iban(w: &str) -> bool {
    let b = w.as_bytes();
    if !(15..=34).contains(&b.len()) || !b.iter().all(u8::is_ascii_alphanumeric) || !b[..2].iter().all(u8::is_ascii_alphabetic) || !b[2..4].iter().all(u8::is_ascii_digit) {
        return false;
    }
    // resto della divisione per 97, come vuole la norma
    b[4..].iter().chain(&b[..4]).fold(0u32, |r, c| { let v = (*c as char).to_digit(36).unwrap(); (r * if v > 9 { 100 } else { 10 } + v) % 97 }) == 1
}
/// Codice fiscale italiano, carattere di controllo compreso.
fn is_tax_code(w: &str) -> bool {
    let b = w.to_ascii_uppercase().into_bytes();
    if b.len() != 16 || !b.iter().all(u8::is_ascii_alphanumeric) || !b[..6].iter().all(u8::is_ascii_alphabetic) {
        return false;
    }
    const ODD: [u32; 26] = [1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 2, 4, 18, 20, 11, 3, 6, 8, 12, 14, 16, 10, 22, 25, 24, 23];
    let sum: u32 = b[..15].iter().enumerate().map(|(i, c)| { let v = if c.is_ascii_digit() { c - b'0' } else { c - b'A' } as usize; if i % 2 == 0 { ODD[v] } else { v as u32 } }).sum();
    b[15] == b'A' + (sum % 26) as u8
}
fn is_phone(w: &str) -> bool {
    let d = w.chars().filter(char::is_ascii_digit).count();
    let intl = w.starts_with('+') && (9..=15).contains(&d);
    let local = (w.starts_with('3') || w.starts_with('0')) && (9..=11).contains(&d);
    w.chars().skip(1).all(|c| c.is_ascii_digit() || matches!(c, '-' | '/' | '.')) && !w.contains("..") && (intl || local && !w.contains('.') && !w.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn personal_data_is_recognised_by_its_check_digits() {
        assert!(is_iban("IT60X0542811101000000123456") && !is_iban("IT61X0542811101000000123456"));
        assert!(is_tax_code("RSSMRA85T10A562S") && !is_tax_code("RSSMRA85T10A562T"));
        assert!(is_private("anna.bianchi@example.it") && !is_private("a@b"));
        assert!(is_phone("+390612345678") && is_phone("3331234567") && !is_phone("2026") && !is_phone("01.02.2026"));
    }
    #[test]
    fn names_never_collide_nor_break() {
        let d = std::env::temp_dir().join(format!("tb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = free_name(&d, "a/b: c?", "pdf");
        std::fs::write(&a, "x").unwrap();
        assert_eq!(a.file_name().unwrap(), "a b  c.pdf");
        assert_eq!(free_name(&d, "a/b: c?", "pdf").file_name().unwrap(), "a b  c (2).pdf");
    }
}
