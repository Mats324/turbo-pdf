//! Comandi che chiedono qualche scelta e poi lavorano sul documento o su molti file.
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use turbopdf_batch::{self as batch, Op, Shown, Split};
use turbopdf_core::{Job, range};
use turbopdf_cos::overlay::{Mark, Place};
use turbopdf_cos::redact::Style;
use turbopdf_cos::secure::Allow;
use turbopdf_cos::{Editor, SaveKind, compress, pages};
use turbopdf_render::Pool;

use crate::doc::Doc;
use crate::engine;
use crate::form::{self, Kind, check, choice, field, info, text};
use crate::i18n::t;
use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Merge,
    Split,
    Extract,
    Compress,
    Protect,
    Unprotect,
    Watermark,
    Lines,
    Bates,
    Background,
    RemoveMarks,
    ApplyRedaction,
    RedactTerms,
    CleanMetadata,
    Flatten,
    DropBlank,
    Resize,
    NUp,
    Batch,
    ExportFields,
    ImportFields,
    Export,
    Create,
    Ocr,
    PdfA,
    Compare,
    DetectFields,
    Verify,
    Replace,
    Properties,
    Accessibility,
    AutoOutline,
    Tag,
    Spelling,
    Duplicates,
    Attach,
    CommentList,
    SwapPicture,
    TurnPicture,
    SavePicture,
}

/// Lavoro in corso, mostrato con avanzamento e annullamento.
pub struct Running {
    pub label: String,
    pub job: Job,
    id: usize,
}

pub type Done = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + Send>;

/// Seguito di un lavoro, con i tipi già noti al compilatore.
pub fn done(f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + Send + 'static) -> Option<Done> {
    Some(Box::new(f))
}

impl Workspace {
    /// Esegue un lavoro lungo fuori dall'interfaccia; il risultato è il messaggio da mostrare.
    pub fn work(&mut self, label: impl Into<String>, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&Job) -> anyhow::Result<(String, Option<Done>)> + Send + 'static) {
        self.next_job += 1;
        let (id, job) = (self.next_job, Job::default());
        self.running.push(Running { label: label.into(), job: job.clone(), id });
        let work = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&job))).unwrap_or_else(|_| Err(anyhow::anyhow!("{}", t("Il lavoro si è interrotto. I documenti aperti non sono cambiati.", "The job stopped. Open documents have not changed.")))) });
        cx.spawn_in(window, async move |this, cx| {
            let r = work.await;
            let _ = this.update_in(cx, |w, window, cx| {
                w.running.retain(|r| r.id != id);
                match r {
                    Ok((s, then)) => {
                        window.push_notification(Notification::success(s), cx);
                        if let Some(f) = then { f(w, window, cx) }
                    }
                    Err(e) if e.is::<turbopdf_core::job::Cancelled>() => window.push_notification(Notification::info(t("Annullato", "Cancelled")), cx),
                    Err(e) => window.push_notification(Notification::error(format!("{e:#}")).title(t("Non è riuscito", "It didn't work")), cx),
                }
                cx.notify();
            });
        })
        .detach();
        // l'avanzamento si rilegge finché c'è lavoro
        if self.running.len() == 1 {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                    if !this.update(cx, |w, cx| { cx.notify(); !w.running.is_empty() }).unwrap_or(false) { break }
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// Applica un'operazione al documento aperto, usando le pagine com'è ora e non com'era su disco.
    pub fn on_doc_op(&mut self, d: Entity<Doc>, op: Op, cx: &mut Context<Self>) {
        let pool = engine::pool(cx);
        d.update(cx, |d, cx| {
            let name = d.name();
            d.apply(cx, move |e| {
                let shown = current(&pool, e)?;
                batch::apply(&op, e, &shown, &name, &Job::default())
            }, |_, note, cx| cx.emit(crate::doc::DocEvent::Toast(note)));
        });
    }

    pub fn tool(&mut self, k: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        let doc = self.doc();
        match k {
            Tool::Merge => {
                let list = doc.map(|d| vec![d.read(cx).path.clone()]).unwrap_or_default();
                self.merge_dialog(list, window, cx);
                return;
            }
            Tool::Batch => return self.batch_dialog(window, cx),
            Tool::Export if doc.is_some() => {
                self.set_mode(crate::tools::Mode::Convert, cx);
                self.reveal_right(cx);
                return;
            }
            Tool::Create => return self.create(window, cx),
            _ => {}
        }
        let Some(d) = doc else { return };
        let n = d.read(cx).pages.len();
        let simple = |op: Op, ws: Entity<Self>, d: Entity<Doc>, cx: &mut App| ws.update(cx, |w, cx| w.on_doc_op(d, op, cx));
        match k {
            Tool::RemoveMarks => d.update(cx, |d, cx| d.apply(cx, |e| e.run("Togli filigrane e righe", turbopdf_cos::overlay::remove), |_, n, cx| cx.emit(crate::doc::DocEvent::Toast(if n == 0 { t("Non c'è nulla aggiunto da turboPDF", "Nothing here was added by turboPDF").into() } else { t("Aggiunte tolte", "Additions removed").into() })))),
            Tool::Flatten => self.on_doc_op(d, Op::Flatten, cx),
            Tool::CleanMetadata => self.on_doc_op(d, Op::CleanMetadata, cx),
            Tool::DropBlank => self.on_doc_op(d, Op::DropBlank, cx),
            Tool::Unprotect => self.on_doc_op(d, Op::Unprotect, cx),
            Tool::Compress => form::show(t("Comprimi", "Compress"), t("Comprimi", "Compress"), vec![choice(t("Quanto", "How much"), &[t("Leggera: qualità quasi invariata", "Light: almost no quality loss"), t("Media: buona per schermo e posta", "Medium: good for screen and email"), t("Forte: file più piccolo possibile", "Strong: smallest file")], 1)], window, cx, move |v, _, cx| {
                simple(Op::Compress([compress::Options::LIGHT, compress::Options::MEDIUM, compress::Options::STRONG][v.index(0)]), ws.clone(), d.clone(), cx);
                Ok(())
            }),
            Tool::Protect => form::show(t("Proteggi con password", "Protect with password"), t("Proteggi", "Protect"), vec![
                field(t("Password per aprire", "Password to open"), Kind::Password),
                field(t("Password del proprietario (facoltativa)", "Owner password (optional)"), Kind::Password),
                check(t("Consenti la stampa", "Allow printing"), true), check(t("Consenti di copiare il testo", "Allow copying text"), true), check(t("Consenti modifiche", "Allow editing"), true), check(t("Consenti commenti e moduli", "Allow comments and forms"), true),
                info(t("Solo la password per aprire protegge il contenuto, con AES-256. I divieti sono richieste che i programmi possono ignorare. Una password persa non si recupera.", "Only the password to open protects the content, with AES-256. Restrictions are requests that programs may ignore. A lost password cannot be recovered.")),
            ], window, cx, move |v, _, cx| {
                let (open, owner) = (v.raw(0), v.raw(1));
                if open.is_empty() && owner.is_empty() { return Err(t("Scrivi almeno una password.", "Enter at least one password.").into()) }
                simple(Op::Protect { open, owner, allow: Allow { print: v.on(2), copy: v.on(3), edit: v.on(4), comment: v.on(5) } }, ws.clone(), d.clone(), cx);
                Ok(())
            }),
            Tool::Watermark => form::show(t("Filigrana", "Watermark"), t("Aggiungi", "Add"), vec![
                text(t("Testo", "Text"), t("BOZZA", "DRAFT"), ""), field(t("oppure un'immagine", "or an image"), Kind::Files { list: vec![], multiple: false, folder: false }),
                choice(t("Inclinazione", "Angle"), &[t("Diagonale", "Diagonal"), t("Orizzontale", "Horizontal")], 0), text(t("Opacità, da 5 a 100", "Opacity, 5 to 100"), "25", ""), check(t("Sotto il contenuto", "Behind the content"), false),
            ], window, cx, move |v, _, cx| {
                let o = v.num(3).filter(|o| (5.0..=100.0).contains(o)).ok_or(t("L'opacità va da 5 a 100.", "Opacity goes from 5 to 100."))?;
                let picture = v.files(1).first().map(|f| image::open(f).map(|i| { let i = i.thumbnail(2000, 2000).to_rgba8(); (i.width(), i.height(), i.into_raw()) })).transpose().map_err(|e| e.to_string())?;
                simple(Op::Mark(Mark::Watermark { text: v.text(0), picture, color: [0.45; 3], opacity: o / 100.0, angle: if v.index(2) == 0 { 45.0 } else { 0.0 }, under: v.on(4) }), ws.clone(), d.clone(), cx);
                Ok(())
            }),
            Tool::Lines | Tool::Bates => {
                let bates = k == Tool::Bates;
                form::show(if bates { t("Numerazione Bates", "Bates numbering") } else { t("Intestazione, piè di pagina, numeri", "Header, footer, page numbers") }, t("Aggiungi", "Add"), vec![
                    text(t("Testo", "Text"), if bates { "{bates}" } else { t("{pagina} / {totale}", "{page} / {total}") }, ""),
                    info(t("Puoi usare {pagina}, {totale}, {data}, {file} e {bates}.", "You can use {page}, {total}, {date}, {file} and {bates}.")),
                    choice(t("Dove", "Where"), &[t("In alto a sinistra", "Top left"), t("In alto al centro", "Top centre"), t("In alto a destra", "Top right"), t("In basso a sinistra", "Bottom left"), t("In basso al centro", "Bottom centre"), t("In basso a destra", "Bottom right")], if bates { 5 } else { 4 }),
                    text(t("Corpo", "Size"), "9", ""), text(t("Bates: primo numero", "Bates: first number"), "1", ""), text(t("Bates: cifre", "Bates: digits"), "6", ""),
                ], window, cx, move |v, _, cx| {
                    let bad = || t("Controlla i numeri.", "Check the numbers.").to_string();
                    let place = [Place::TopLeft, Place::Top, Place::TopRight, Place::BottomLeft, Place::Bottom, Place::BottomRight][v.index(2)];
                    let (size, first, digits) = (v.num(3).filter(|s| (3.0..=72.0).contains(s)).ok_or_else(bad)?, v.text(4).parse().map_err(|_| bad())?, v.text(5).parse::<usize>().ok().filter(|d| *d <= 12).ok_or_else(bad)?);
                    simple(Op::Mark(Mark::Line { text: v.text(0), place, size, color: [0.15; 3], margin: 24.0, first, digits }), ws.clone(), d.clone(), cx);
                    Ok(())
                });
            }
            Tool::Background => form::show(t("Colore di sfondo", "Background colour"), t("Applica", "Apply"), vec![choice("", &[t("Avorio", "Ivory"), t("Grigio chiaro", "Light grey"), t("Azzurro chiaro", "Light blue"), t("Verde chiaro", "Light green")], 0)], window, cx, move |v, _, cx| {
                simple(Op::Mark(Mark::Background([[1.0, 0.98, 0.92], [0.94; 3], [0.92, 0.96, 1.0], [0.93, 0.98, 0.93]][v.index(0)])), ws.clone(), d.clone(), cx);
                Ok(())
            }),
            Tool::ApplyRedaction => {
                let marks = d.read(cx).marks.clone();
                if marks.is_empty() {
                    window.push_notification(Notification::info(t("Segna prima il testo o le aree da censurare.", "Mark the text or areas to redact first.")), cx);
                    return;
                }
                form::show(t("Applica la censura", "Apply redaction"), t("Censura", "Redact"), vec![info(format!("{} {}", marks.len(), t("aree. Testo e immagini sotto i riquadri saranno tolti dal file, non coperti. Dopo il salvataggio non si torna indietro.", "areas. Text and images under the boxes will be removed from the file, not covered. After saving this cannot be undone."))), text(t("Scritta sui riquadri (facoltativa)", "Text on the boxes (optional)"), "", "OMISSIS")], window, cx, move |v, _, cx| {
                    let mut by: std::collections::BTreeMap<usize, Vec<_>> = Default::default();
                    marks.iter().for_each(|(p, r)| by.entry(*p).or_default().push(*r));
                    let (marks, style, pool) = (by.into_iter().collect::<Vec<_>>(), Style { label: v.text(1), ..Style::default() }, engine::pool(cx));
                    d.update(cx, |d, cx| d.apply(cx, move |e| { let s = current(&pool, e)?; batch::redact(e, &s, &marks, &[], &style) }, |d, n, cx| {
                        d.drop_marks();
                        cx.emit(crate::doc::DocEvent::Toast(if n == 0 { t("Censura applicata e verificata", "Redaction applied and verified").into() } else { format!("{} {n}", t("Censura applicata. Pagine trasformate in immagine:", "Redaction applied. Pages turned into pictures:")) }));
                    }));
                    Ok(())
                });
            }
            Tool::RedactTerms => form::show(t("Cerca e censura", "Find and redact"), t("Segna", "Mark"), vec![text(t("Parole, separate da punto e virgola", "Words, separated by semicolons"), "", "Mario Rossi; IT60X0542811101"), check(t("Segna anche email, IBAN, codici fiscali e telefoni", "Also mark emails, IBANs, Italian tax codes and phone numbers"), false), info(t("I punti trovati vengono solo segnati: controllali prima di applicare.", "Matches are only marked: check them before applying."))], window, cx, move |v, _, cx| {
                let terms: Vec<String> = v.text(0).split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                let auto = v.on(1);
                if terms.is_empty() && !auto { return Err(t("Scrivi almeno una parola.", "Enter at least one word.").into()) }
                let pool = engine::pool(cx);
                ws.update(cx, |w, cx| w.set_mode(crate::tools::Mode::Protect, cx));
                d.update(cx, |d, cx| d.apply(cx, move |e| { let s = current(&pool, e)?; let mut m = batch::locate(&s, &terms, &Job::default())?; if auto { m.extend(batch::locate_private(&s, &Job::default())?) } Ok(m) }, |d, m, cx| {
                    let n = d.add_marks(m.into_iter().flat_map(|(p, r)| r.into_iter().map(move |r| (p, r))), cx);
                    cx.emit(crate::doc::DocEvent::Toast(format!("{n} {}", t("punti segnati", "places marked"))));
                }));
                Ok(())
            }),
            Tool::Resize => form::show(t("Misura delle pagine", "Page size"), t("Applica", "Apply"), vec![choice("", &["A4", "A3", "A5", "Letter"], 0), text(t("Pagine", "Pages"), "", t("tutte, oppure 1-3,8", "all, or 1-3,8"))], window, cx, move |v, _, cx| {
                let l = range::pages(Some(&v.text(1)), n).map_err(|e| e.to_string())?;
                let s = [(595.0, 842.0), (842.0, 1191.0), (420.0, 595.0), (612.0, 792.0)][v.index(0)];
                d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Misura pagine", |tx| pages::resize(tx, &l, s)), |_, _, _| ()));
                Ok(())
            }),
            Tool::NUp => form::show(t("Più pagine per foglio", "Several pages per sheet"), t("Applica", "Apply"), vec![choice("", &["2", "4", "6", "9"], 1)], window, cx, move |v, _, cx| {
                let (c, r, s) = [(2, 1, (842.0, 595.0)), (2, 2, (595.0, 842.0)), (3, 2, (842.0, 595.0)), (3, 3, (595.0, 842.0))][v.index(0)];
                d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Più pagine per foglio", |tx| pages::n_up(tx, c, r, s)), |_, _, _| ()));
                Ok(())
            }),
            Tool::Split => {
                let dir = d.read(cx).path.parent().map(PathBuf::from).unwrap_or_default();
                form::show(t("Dividi", "Split"), t("Dividi", "Split"), vec![choice(t("Come", "How"), &[t("Ogni tante pagine", "Every few pages"), t("A ogni segnalibro principale", "At each main bookmark"), t("Gruppi scelti", "Chosen groups")], 0), text(t("Pagine per file", "Pages per file"), "1", ""), text(t("Gruppi, separati da punto e virgola", "Groups, separated by semicolons"), "", "1-3; 4-"), field(t("Cartella", "Folder"), Kind::Files { list: vec![dir], multiple: false, folder: true })], window, cx, move |v, window, cx| {
                    let how = match v.index(0) {
                        0 => Split::Every(v.text(1).parse().ok().filter(|n| *n > 0).ok_or(t("Scrivi quante pagine per file.", "Enter pages per file."))?),
                        1 => Split::Outline,
                        _ => Split::Ranges(v.text(2)),
                    };
                    let dir = v.files(3).into_iter().next().ok_or(t("Scegli una cartella.", "Choose a folder."))?;
                    let stem = d.read(cx).path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let edit = d.read(cx).edit.clone();
                    ws.update(cx, |w, cx| w.work(t("Divido", "Splitting"), window, cx, move |job| {
                        let j = job.clone();
                        let show = dir.clone();
                        let (v, _) = futures::executor::block_on(edit.run(move |e| batch::split(e, &how, &dir, &stem, &j)))??;
                        Ok((format!("{} {}", v.len(), t("file creati", "files created")), done(move |_, _, cx| cx.reveal_path(v.first().unwrap_or(&show)))))
                    }));
                    Ok(())
                });
            }
            Tool::Extract => form::show(t("Estrai pagine", "Extract pages"), t("Estrai", "Extract"), vec![text(t("Pagine", "Pages"), "", "1-3,8")], window, cx, move |v, window, cx| {
                let l = range::pages(Some(&v.text(0)), n).map_err(|e| e.to_string())?;
                ws.update(cx, |w, cx| w.extract(d.clone(), l, window, cx));
                Ok(())
            }),
            Tool::ExportFields => {
                let fields = d.read(cx).fields.clone();
                if fields.is_empty() {
                    window.push_notification(Notification::info(t("Questo documento non ha campi.", "This document has no fields.")), cx);
                    return;
                }
                let (dir, name) = { let p = &d.read(cx).path; (p.parent().map(PathBuf::from).unwrap_or_default(), p.with_extension("csv").file_name().unwrap_or_default().to_string_lossy().into_owned()) };
                let rx = cx.prompt_for_new_path(&dir, Some(&name));
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(Ok(Some(p))) = rx.await {
                        let rows: Vec<Vec<String>> = fields.into_iter().map(|f| vec![f.name, f.value]).collect();
                        // il segno iniziale fa riconoscere gli accenti a Excel
                        let r = turbopdf_core::store::write(&p, format!("\u{feff}{}", turbopdf_core::csv::write(&rows)).as_bytes());
                        let _ = this.update_in(cx, |_, window, cx| window.push_notification(match r { Ok(()) => Notification::success(t("Dati esportati", "Data exported")), Err(e) => Notification::error(e.to_string()) }, cx));
                    }
                }).detach();
            }
            Tool::ImportFields => {
                let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                cx.spawn_in(window, async move |_, cx| {
                    if let Ok(Ok(Some(p))) = rx.await {
                        d.update(cx, |d, cx| d.apply(cx, move |e| {
                            let s = std::fs::read_to_string(&p[0]).context("il file CSV non si legge")?;
                            let v: Vec<_> = turbopdf_core::csv::parse(&s).into_iter().filter(|r| r.len() >= 2).map(|mut r| (std::mem::take(&mut r[0]), std::mem::take(&mut r[1]))).collect();
                            let n = v.len();
                            Ok((n, e.fill(&v)?))
                        }, |_, (n, lost), cx| cx.emit(crate::doc::DocEvent::Toast(format!("{} {}{}", n - lost.len(), t("campi compilati", "fields filled"), if lost.is_empty() { String::new() } else { format!(", {} {}", lost.len(), t("non trovati", "not found")) })))));
                    }
                }).detach();
            }
            Tool::Ocr => self.ocr(d, window, cx),
            Tool::PdfA => self.on_doc_op(d, Op::PdfA, cx),
            Tool::Compare => {
                let a = d.read(cx).path.clone();
                let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                let pool = engine::pool(cx);
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(p))) = rx.await else { return };
                    let b = p[0].clone();
                    let _ = this.update_in(cx, |w, window, cx| w.work(t("Confronto", "Comparing"), window, cx, move |job| {
                        // il documento aperto è il vecchio, quello scelto il nuovo
                        let mut c = batch::convert::compare(&pool, &a, &b, job)?;
                        if c.removed + c.added == 0 { return Ok((t("I due documenti hanno lo stesso testo", "Both documents have the same text").into(), None)) }
                        let to = batch::free_name(&crate::recover::scratch()?, &format!("{} - {}", t("Confronto", "Comparison"), b.file_stem().unwrap_or_default().to_string_lossy()), "pdf");
                        c.report.save(&to, SaveKind::Rewrite)?;
                        Ok((format!("{} {} · {} {}", c.removed, t("parole tolte", "words removed"), c.added, t("aggiunte", "added")), done(move |w, window, cx| w.open_path(to, window, cx))))
                    }));
                }).detach();
            }
            Tool::DetectFields => {
                let pool = engine::pool(cx);
                d.update(cx, |d, cx| d.apply(cx, move |e| {
                    let s = current(&pool, e)?;
                    let taken: Vec<String> = e.fields().into_iter().map(|f| f.name).collect();
                    let v = batch::convert::detect_fields(&s, &taken, &Job::default())?;
                    if !v.is_empty() { e.run("Trova campi", |tx| v.iter().try_for_each(|f| turbopdf_cos::field::create(tx, f).map(|_| ())))? }
                    Ok(v.len())
                }, |_, n, cx| cx.emit(crate::doc::DocEvent::Toast(format!("{n} {}", t("campi trovati: controllali", "fields found: please check them"))))));
            }
            Tool::Verify => {
                let p = d.read(cx).path.clone();
                self.work(t("Verifico le firme", "Checking signatures"), window, cx, move |_| {
                    let v = turbopdf_sign::verify(&std::fs::read(p)?)?;
                    if v.is_empty() { return Ok((t("Nessuna firma digitale in questo file", "No digital signatures in this file").into(), None)) }
                    let n = v.len();
                    Ok((format!("{n} {}", t("firme controllate", "signatures checked")), done(move |_, window, cx| form::show(t("Firme digitali", "Digital signatures"), t("Chiudi", "Close"), v.iter().map(|s| info(explain(s))).collect(), window, cx, |_, _, _| Ok(())))))
                });
            }
            Tool::TurnPicture => d.update(cx, |d, cx| d.change_picture(turbopdf_cos::edit::PictureEdit::Turn(1), cx)),
            Tool::SwapPicture => {
                let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                cx.spawn_in(window, async move |_, cx| {
                    let Ok(Ok(Some(p))) = rx.await else { return };
                    d.update(cx, |d, cx| match image::open(&p[0]) {
                        Ok(i) => { let i = i.to_rgba8(); d.change_picture(turbopdf_cos::edit::PictureEdit::Swap { w: i.width(), h: i.height(), rgba: i.into_raw() }, cx) }
                        Err(e) => cx.emit(crate::doc::DocEvent::Error(e.to_string())),
                    });
                }).detach();
            }
            Tool::SavePicture => {
                let Some((page, r)) = d.read(cx).picture_at_work() else { return };
                let (pool, dir) = (engine::pool(cx), d.read(cx).path.parent().map(PathBuf::from).unwrap_or_default());
                let rx = cx.prompt_for_new_path(&dir, Some("figura.png"));
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(to))) = rx.await else { return };
                    let _ = this.update_in(cx, |w, window, cx| w.work(t("Salvo l'immagine", "Saving image"), window, cx, move |_| {
                        // quella che combacia meglio con il riquadro scelto
                        let o = pool.objects(page.doc, page.index, true)?;
                        let far = |q: &turbopdf_core::Rect| (q.l - r.l).abs() + (q.b - r.b).abs() + (q.r - r.r).abs() + (q.t - r.t).abs();
                        let im = o.pictures.into_iter().min_by(|a, b| far(&a.rect).total_cmp(&far(&b.rect))).context("immagine non leggibile")?;
                        image::RgbaImage::from_raw(im.w, im.h, im.rgba).context("immagine")?.save(&to)?;
                        Ok((t("Immagine salvata", "Image saved").into(), None))
                    }));
                }).detach();
            }
            Tool::Replace => form::show(t("Cerca e sostituisci", "Find and replace"), t("Sostituisci tutto", "Replace all"), vec![
                text(t("Cerca", "Find"), d.read(cx).selected_text().filter(|s| s.len() < 80 && !s.contains('\n')).unwrap_or_default(), ""), field(t("Sostituisci con", "Replace with"), Kind::Text { value: String::new(), hint: t("Vuoto: toglie le parole", "Empty: removes the words") }),
                check(t("Distingui maiuscole", "Match case"), false), check(t("Solo parole intere", "Whole words only"), true),
                info(t("Cambia il testo delle pagine, paragrafo per paragrafo. Si può annullare.", "Changes the page text, paragraph by paragraph. It can be undone.")),
            ], window, cx, move |v, _, cx| {
                let find = v.raw(0);
                if find.trim().is_empty() { return Err(t("Scrivi cosa cercare.", "Write what to find.").into()) }
                simple(Op::Replace { find, with: v.raw(1), options: turbopdf_core::FindOptions { case: v.on(2), whole_word: v.on(3) } }, ws.clone(), d.clone(), cx);
                Ok(())
            }),
            Tool::Properties => {
                let Some(p) = d.read(cx).properties.clone() else {
                    // si leggono dal documento in modifica, che si carica solo adesso
                    let w = window.window_handle();
                    return d.update(cx, |d, cx| d.apply(cx, |_| Ok(()), move |_, _, cx| cx.defer(move |cx| { let _ = w.update(cx, |_, window, cx| ws.update(cx, |w, cx| w.tool(k, window, cx))); })));
                };
                form::show(t("Proprietà del documento", "Document properties"), t("Salva", "Save"), vec![
                    text(t("Titolo", "Title"), p.title.clone(), ""), text(t("Autore", "Author"), p.author.clone(), ""), text(t("Oggetto", "Subject"), p.subject.clone(), ""), text(t("Parole chiave", "Keywords"), p.keywords.clone(), ""), text(t("Lingua", "Language"), p.language.clone(), "it-IT"),
                    info(format!("{}: {}\n{}: {} · {}: {}\nPDF {}", t("Programma", "Program"), if p.program.is_empty() { "—" } else { &p.program }, t("Creato", "Created"), p.created, t("modificato", "changed"), p.changed, p.version)),
                ], window, cx, move |v, _, cx| {
                    let new = turbopdf_cos::extras::Properties { title: v.text(0), author: v.text(1), subject: v.text(2), keywords: v.text(3), language: v.text(4), ..p.clone() };
                    let l = new.language.as_str();
                    if !l.is_empty() && !(l.len() >= 2 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) { return Err(t("La lingua si scrive come it-IT o en.", "Write the language like en-GB or it.").into()) }
                    if new != p { d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Proprietà", |tx| turbopdf_cos::extras::set_properties(tx, &new)), |_, _, _| ())) }
                    Ok(())
                })
            }
            Tool::Accessibility | Tool::Spelling | Tool::Duplicates => self.check(k, d, window, cx),
            Tool::Tag => self.make_accessible(d, window, cx),
            Tool::AutoOutline => {
                let pool = engine::pool(cx);
                d.update(cx, |d, cx| d.apply(cx, move |e| {
                    let l = batch::headings(&current(&pool, e)?, &Job::default())?;
                    anyhow::ensure!(!l.is_empty(), "{}", t("Non ho riconosciuto titoli in questo documento", "No headings were recognised in this document"));
                    e.run("Indice dai titoli", |tx| turbopdf_cos::extras::set_outline(tx, &l))?;
                    Ok(l.len())
                }, |_, n, cx| cx.emit(crate::doc::DocEvent::Toast(format!("{n} {}", t("voci nell'indice: controllale", "entries in the outline: please check them"))))));
                self.show_panel(turbopdf_core::dock::Panel::Outline, window, cx);
            }
            Tool::Attach => {
                let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(files))) = rx.await else { return };
                    let _ = this.update_in(cx, |w, window, cx| {
                        w.show_panel(turbopdf_core::dock::Panel::Extras, window, cx);
                        d.update(cx, |d, cx| d.apply(cx, move |e| {
                            let all = files.iter().map(|f| Ok((f.file_name().unwrap_or_default().to_string_lossy().into_owned(), std::fs::read(f)?))).collect::<anyhow::Result<Vec<_>>>()?;
                            e.run("Allega", |tx| all.into_iter().try_for_each(|(n, b)| turbopdf_cos::extras::attach(tx, &n, b, "")))
                        }, |_, _, _| ()));
                    });
                }).detach();
            }
            Tool::CommentList => {
                let (list, dir, stem) = { let d = d.read(cx); (d.comments.clone(), d.path.parent().map(PathBuf::from).unwrap_or_default(), d.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()) };
                if list.is_empty() { return window.push_notification(Notification::info(t("Nessun commento in questo documento", "No comments in this document")), cx) }
                let rx = cx.prompt_for_new_path(&dir, Some(&format!("{stem} - {}.csv", t("commenti", "comments"))));
                cx.spawn_in(window, async move |_, cx| {
                    let Ok(Ok(Some(p))) = rx.await else { return };
                    // Excel in Europa vuole il punto e virgola e la firma iniziale per gli accenti; un testo che comincia per = non deve diventare una formula
                    let q = |s: &str| format!("\"{}{}\"", if s.starts_with(['=', '+', '-', '@']) { "'" } else { "" }, s.replace('"', "\"\""));
                    let mut s = format!("\u{feff}{}\r\n", [t("Pagina", "Page"), t("Tipo", "Kind"), t("Autore", "Author"), t("Data", "Date"), t("Testo", "Text")].map(q).join(";"));
                    for (page, c) in &list { s += &[(page + 1).to_string(), q(crate::shell::kind_label(&c.kind)), q(&c.author), q(&c.date), q(&c.contents)].join(";"); s += "\r\n"; }
                    let r = turbopdf_core::store::write(&p, s.as_ref());
                    let _ = cx.update(|window, cx| match r { Ok(()) => cx.reveal_path(&p), Err(e) => window.push_notification(Notification::error(e.to_string()), cx) });
                }).detach();
            }
            Tool::Merge | Tool::Batch | Tool::Create | Tool::Export => {}
        }
    }

    pub fn extract(&mut self, d: Entity<Doc>, l: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let (dir, name, edit) = { let d = d.read(cx); (d.path.parent().map(PathBuf::from).unwrap_or_default(), format!("{} - {}.pdf", d.path.file_stem().unwrap_or_default().to_string_lossy(), t("estratto", "extract")), d.edit.clone()) };
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            if !this.update_in(cx, |w, window, cx| w.may_write(&p, None, window, cx)).unwrap_or(false) { return }
            let _ = this.update_in(cx, |w, window, cx| w.work(t("Estraggo", "Extracting"), window, cx, move |_| {
                let to = p.clone();
                futures::executor::block_on(edit.run(move |e| { let ids = e.page_ids(); let ids: Vec<_> = l.iter().map(|i| ids[*i]).collect(); pages::extract(e.doc(), &ids)?.save(&to, SaveKind::Rewrite) }))??;
                Ok((t("Pagine estratte", "Pages extracted").into(), done(move |w, window, cx| w.open_path(p, window, cx))))
            }));
        })
        .detach();
    }

    /// Esporta con le scelte del pannello: formato, pagine e risoluzione.
    pub fn export_as(&mut self, d: Entity<Doc>, f: batch::convert::Format, which: &str, dpi: f32, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let l = range::pages(Some(which.trim()), d.read(cx).pages.len()).map_err(|e| e.to_string())?;
        let (path, edit, pool) = { let d = d.read(cx); (d.path.clone(), d.edit.clone(), engine::pool(cx)) };
        let name = path.with_extension(f.ext()).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let rx = cx.prompt_for_new_path(path.parent().unwrap_or(&path), Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(to))) = rx.await else { return };
            if !this.update_in(cx, |w, window, cx| w.may_write(&to, None, window, cx)).unwrap_or(false) { return }
            let _ = this.update_in(cx, |w, window, cx| w.work(t("Esporto", "Exporting"), window, cx, move |job| {
                let (bytes, _) = futures::executor::block_on(edit.run(|e| e.to_bytes()))??;
                let (files, notes) = batch::convert::export(&Shown::bytes(&pool, bytes)?, &l, f, &to, dpi, job)?;
                Ok((format!("{} {}", t("Esportato.", "Exported."), notes.join(" ")), done(move |_, _, cx| if let Some(f) = files.first() { cx.reveal_path(f) })))
            }));
        }).detach();
        Ok(())
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            let _ = this.update_in(cx, |w, window, cx| w.create_from(p, window, cx));
        }).detach();
    }
    /// Crea un PDF accanto a ogni file, senza sovrascrivere nulla, e lo apre.
    pub fn create_from(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.work(t("Creo il PDF", "Creating PDF"), window, cx, move |job| {
            job.set_total(files.len());
            let (mut made, mut notes) = (Vec::new(), Vec::new());
            for f in &files {
                let to = batch::free_name(f.parent().unwrap_or(f), &f.file_stem().unwrap_or_default().to_string_lossy(), "pdf");
                notes.extend(batch::convert::import(f, &to).with_context(|| f.file_name().unwrap_or_default().to_string_lossy().into_owned())?);
                made.push(to);
                job.step()?;
            }
            notes.dedup();
            Ok((format!("{} {}", t("PDF creato.", "PDF created."), notes.join(" ")), done(move |w, window, cx| made.into_iter().for_each(|p| w.open_path(p, window, cx)))))
        });
    }

    fn ocr(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        use turbopdf_ocr::Engine as _;
        let langs = turbopdf_ocr::Windows.languages().unwrap_or_default();
        if langs.is_empty() {
            window.push_notification(Notification::error(t("Windows non ha nessuna lingua con il riconoscimento del testo: aggiungila in Impostazioni › Lingua.", "Windows has no language with text recognition: add one in Settings › Language.")), cx);
            return;
        }
        let names: Vec<&str> = langs.iter().map(|l| l.1.as_str()).collect();
        let n = d.read(cx).pages.len();
        form::show(t("Riconosci il testo", "Recognise text"), t("Riconosci", "Recognise"), vec![
            choice(t("Lingua del documento", "Document language"), &names, 0),
            choice(t("Risultato", "Result"), &[t("Ricercabile: la pagina resta identica", "Searchable: the page looks the same"), t("Modificabile: il testo sostituisce la scansione", "Editable: text replaces the scan")], 0),
            text(t("Pagine", "Pages"), "", t("tutte, oppure 1-3,8", "all, or 1-3,8")), check(t("Anche le pagine che hanno già testo", "Also pages that already have text"), false),
        ], window, cx, move |v, _, cx| {
            let l = range::pages(Some(&v.text(2)), n).map_err(|e| e.to_string())?;
            let (lang, editable, force, pool) = (langs[v.index(0)].0.clone(), v.index(1) == 1, v.on(3), engine::pool(cx));
            d.update(cx, |d, cx| d.apply(cx, move |e| { let s = current(&pool, e)?; batch::convert::ocr(e, &s, &l, Some(&lang), editable, force, &Job::default()) }, |_, (p, w), cx| cx.emit(crate::doc::DocEvent::Toast(if p == 0 { t("Queste pagine hanno già il testo", "These pages already have text").into() } else { format!("{p} {}, {w} {}", t("pagine riconosciute", "pages recognised"), t("parole", "words")) }))));
            Ok(())
        });
    }

    /// Firma con certificato nel riquadro scelto, su un file nuovo.
    pub fn sign_dialog(&mut self, d: Entity<Doc>, page: usize, rect: turbopdf_core::Rect, window: &mut Window, cx: &mut Context<Self>) {
        let certs = turbopdf_sign::list().unwrap_or_default();
        let mut names: Vec<String> = certs.iter().map(|c| format!("{} · {} {}{}", c.subject, t("scade il", "expires"), c.until, if c.expired { t(" (scaduto)", " (expired)") } else { "" })).collect();
        names.push(t("Da un file .pfx o .p12", "From a .pfx or .p12 file").into());
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let ws = cx.entity();
        form::show(t("Firma con certificato", "Sign with a certificate"), t("Firma", "Sign"), vec![
            choice(t("Certificato", "Certificate"), &refs, 0), field(t("File .pfx", ".pfx file"), Kind::Files { list: vec![], multiple: false, folder: false }), field(t("Password del file .pfx", ".pfx file password"), Kind::Password),
            text(t("Motivo (facoltativo)", "Reason (optional)"), "", ""), text(t("Luogo (facoltativo)", "Place (optional)"), "", ""),
            text(t("Servizio di marca temporale (facoltativo, usa la rete)", "Timestamp service (optional, uses the network)"), "", "http://…"), check(t("Vieta modifiche successive", "Forbid later changes"), false),
        ], window, cx, move |v, window, cx| {
            let cert = match certs.get(v.index(0)) {
                Some(c) => c.clone(),
                None => turbopdf_sign::from_file(v.files(1).first().ok_or(t("Scegli il file .pfx.", "Choose the .pfx file."))?, &v.raw(2)).map_err(|e| format!("{e:#}"))?,
            };
            if d.read(cx).rewrites { return Err(t("Salva prima il documento: le ultime modifiche richiedono di riscriverlo.", "Save the document first: the latest changes require rewriting it.").into()) }
            let (reason, place, tsa, lock) = (v.text(3), v.text(4), v.text(5), v.on(6));
            let (path, edit) = { let d = d.read(cx); (d.path.clone(), d.edit.clone()) };
            let name = format!("{} - {}.pdf", path.file_stem().unwrap_or_default().to_string_lossy(), t("firmato", "signed"));
            ws.update(cx, |_, cx| {
                let rx = cx.prompt_for_new_path(path.parent().unwrap_or(&path), Some(&name));
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(to))) = rx.await else { return };
                    if !this.update_in(cx, |w, window, cx| w.may_write(&to, None, window, cx)).unwrap_or(false) { return }
                    let _ = this.update_in(cx, |w, window, cx| w.work(t("Firmo", "Signing"), window, cx, move |_| {
                        let out = to.clone();
                        futures::executor::block_on(edit.run(move |e| turbopdf_sign::sign(e, &turbopdf_sign::Request { cert: &cert, page, rect: Some(rect), field: None, reason: &reason, place: &place, timestamp: Some(tsa.as_str()).filter(|t| !t.is_empty()), certify: (lock && !e.is_signed()).then_some(1) }, &out)))??;
                        Ok((t("Firma applicata e verificata", "Signature applied and verified").into(), done(move |w, window, cx| w.open_path(to, window, cx))))
                    }));
                }).detach();
            });
            Ok(())
        });
    }

    pub fn merge_dialog(&mut self, list: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        form::show(t("Unisci file", "Merge files"), t("Unisci", "Merge"), vec![field(t("PDF e immagini, nell'ordine in cui li vuoi", "PDFs and images, in the order you want"), Kind::Files { list, multiple: true, folder: false })], window, cx, move |v, window, cx| {
            let files = v.files(0);
            if files.len() < 2 { return Err(t("Aggiungi almeno due file.", "Add at least two files.").into()) }
            let dir = files[0].parent().map(PathBuf::from).unwrap_or_default();
            ws.update(cx, |_, cx| {
                let rx = cx.prompt_for_new_path(&dir, Some(t("Uniti.pdf", "Merged.pdf")));
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(p))) = rx.await else { return };
                    if !this.update_in(cx, |w, window, cx| w.may_write(&p, None, window, cx)).unwrap_or(false) { return }
                    let _ = this.update_in(cx, |w, window, cx| w.work(t("Unisco", "Merging"), window, cx, move |job| {
                        let files: Vec<_> = files.into_iter().map(|f| (f, None)).collect();
                        batch::merge(&files, job)?.save(&p, SaveKind::Rewrite)?;
                        Ok((format!("{} {}", files.len(), t("file uniti", "files merged")), done(move |w, window, cx| w.open_path(p, window, cx))))
                    }));
                })
                .detach();
            });
            Ok(())
        });
    }

    pub fn insert_file(&mut self, d: Entity<Doc>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(files))) = rx.await else { return };
            d.update(cx, |d, cx| d.apply(cx, move |e| {
                let src = batch::merge(&files.into_iter().map(|f| (f, None)).collect::<Vec<_>>(), &Job::default())?;
                e.run("Inserisci file", |tx| pages::import(tx, src.doc(), &src.page_ids(), at, None).map(|_| ()))
            }, |_, _, _| ()));
        })
        .detach();
    }

    fn batch_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        let ops: Vec<(&'static str, Op)> = batch_ops();
        let names: Vec<&str> = ops.iter().map(|o| o.0).collect();
        let then: Vec<&str> = std::iter::once(t("Niente altro", "Nothing else")).chain(names.iter().copied()).collect();
        form::show(t("Elabora molti file", "Process many files"), t("Avvia", "Start"), vec![field(t("File", "Files"), Kind::Files { list: vec![], multiple: true, folder: false }), choice(t("Operazione", "Operation"), &names, 0), choice(t("Poi", "Then"), &then, 0), choice(t("E infine", "And finally"), &then, 0), text(t("Testo: password, filigrana o parole da censurare", "Text: password, watermark or words to redact"), "", ""), field(t("Cartella dei risultati", "Results folder"), Kind::Files { list: vec![], multiple: false, folder: true })], window, cx, move |v, window, cx| {
            let files = v.files(0);
            let dir = v.files(5).into_iter().next().ok_or(t("Scegli la cartella dei risultati.", "Choose the results folder."))?;
            if files.is_empty() { return Err(t("Aggiungi almeno un file.", "Add at least one file.").into()) }
            let s = v.text(4);
            let mut list: Vec<Op> = [Some(v.index(1)), v.index(2).checked_sub(1), v.index(3).checked_sub(1)].into_iter().flatten().map(|i| ops[i].1.clone()).collect();
            if list.iter().filter(|o| matches!(o, Op::Protect { .. } | Op::Mark(_) | Op::Redact { .. })).count() > 1 { return Err(t("Password, filigrana e censura usano lo stesso testo: sceglile una alla volta.", "Password, watermark and redaction use the same text: choose one at a time.").into()) }
            if list[1..].iter().any(|o| matches!(o, Op::Import)) || list[..list.len() - 1].iter().any(|o| matches!(o, Op::Export(_) | Op::Protect { .. })) { return Err(t("«Crea PDF» va per prima; esportazioni e password vanno per ultime.", "“Create PDFs” goes first; exports and passwords go last.").into()) }
            for op in &mut list {
                match op {
                    Op::Protect { open, .. } => *open = s.clone(),
                    Op::Mark(Mark::Watermark { text, .. }) => *text = s.clone(),
                    Op::Redact { terms, .. } => *terms = s.split(';').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
                    _ => continue,
                }
                if s.is_empty() { return Err(t("Questa operazione vuole un testo.", "This operation needs a text.").into()) }
            }
            let op = if list.len() == 1 { list.remove(0) } else { Op::Steps(list) };
            let pool = engine::pool(cx);
            ws.update(cx, |w, cx| w.work(t("Elaboro i file", "Processing files"), window, cx, move |job| {
                job.set_total(files.len());
                let mut errors = Vec::new();
                batch::many(&pool, &op, &files, &dir, job, |f, r| if let Err(e) = r { errors.push(format!("{}: {e:#}", f.file_name().unwrap_or_default().to_string_lossy())) });
                job.check()?;
                let ok = files.len() - errors.len();
                anyhow::ensure!(ok > 0, "{}", errors.join("\n"));
                let msg = if errors.is_empty() { format!("{ok} {}", t("file pronti", "files ready")) } else { format!("{ok} {}\n{}", t("file pronti. Non riusciti:", "files ready. Failed:"), errors.join("\n")) };
                Ok((msg, done(move |_, _, cx| cx.reveal_path(&dir))))
            }));
            Ok(())
        });
    }
}

fn explain(s: &turbopdf_sign::Status) -> String {
    use turbopdf_sign::Trust::*;
    let whole = match (s.intact, s.covers_all) {
        (false, _) => t("NON VALIDA: il documento è stato alterato dopo la firma.", "NOT VALID: the document was altered after signing."),
        (true, true) => t("Integra: nulla è cambiato dopo la firma.", "Intact: nothing changed after signing."),
        (true, false) => t("Integra, ma dopo la firma è stato aggiunto qualcosa.", "Intact, but something was added after signing."),
    };
    let trust = match s.trust {
        Trusted => t("Il certificato è riconosciuto da Windows.", "The certificate is trusted by Windows."),
        UnknownIssuer => t("Windows non conosce chi ha emesso il certificato: l'identità non è confermata.", "Windows does not know the certificate issuer: identity is not confirmed."),
        Expired => t("Il certificato è scaduto.", "The certificate has expired."),
        Revoked => t("Il certificato è stato revocato.", "The certificate has been revoked."),
        Invalid => t("Il certificato non è valido.", "The certificate is not valid."),
    };
    format!("{} · {}{}\n{whole}\n{trust}", s.signer, s.date, if s.timestamped { t(" con marca temporale", " with timestamp") } else { "" })
}

fn batch_ops() -> Vec<(&'static str, Op)> {
    vec![
        (t("Comprimi", "Compress"), Op::Compress(compress::Options::MEDIUM)),
        (t("Proteggi con password", "Protect with password"), Op::Protect { open: String::new(), owner: String::new(), allow: Allow { print: true, copy: true, edit: true, comment: true } }),
        (t("Aggiungi filigrana", "Add watermark"), Op::Mark(Mark::Watermark { text: String::new(), picture: None, color: [0.45; 3], opacity: 0.25, angle: 45.0, under: false })),
        (t("Censura parole", "Redact words"), Op::Redact { terms: vec![], style: Style::default() }),
        (t("Pulisci metadati", "Clean metadata"), Op::CleanMetadata),
        (t("Appiattisci commenti e moduli", "Flatten comments and forms"), Op::Flatten),
        (t("Togli pagine vuote", "Remove blank pages"), Op::DropBlank),
        (t("Riconosci testo (OCR)", "Recognise text (OCR)"), Op::Ocr { language: String::new(), editable: false }),
        (t("Prepara per l'archivio (PDF/A)", "Prepare for archiving (PDF/A)"), Op::PdfA),
        (t("Esporta in Word", "Export to Word"), Op::Export(batch::convert::Format::Docx)),
        (t("Esporta tabelle in Excel", "Export tables to Excel"), Op::Export(batch::convert::Format::Xlsx)),
        (t("Esporta in Markdown", "Export to Markdown"), Op::Export(batch::convert::Format::Md)),
        (t("Crea PDF da Office, immagini o testo", "Create PDFs from Office, images or text"), Op::Import),
    ]
}

/// Il documento com'è adesso, modifiche comprese, pronto per essere letto e disegnato.
pub fn current(pool: &Arc<Pool>, e: &Editor) -> anyhow::Result<Shown> {
    Shown::bytes(pool, e.to_bytes()?)
}
