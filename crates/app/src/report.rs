//! Esito di un controllo nel pannello destro: cosa si è trovato, dove, e il rimedio accanto.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_batch::{Op, Shown};
use turbopdf_core::{FindOptions, Job};
use turbopdf_cos::extras::{self, Rule};
use turbopdf_cos::{Editor, ObjectId, tag};

use crate::doc::{Doc, DocEvent};
use crate::engine;
use crate::form::{self, Kind, check, info, text};
use crate::i18n::t;
use crate::ops::{Tool, current};
use crate::ui::{caption, row};
use crate::workspace::Workspace;

pub struct Report {
    pub title: &'static str,
    /// Controllo che lo ha prodotto: dopo una correzione si rifà.
    from: Tool,
    summary: String,
    list: Vec<Finding>,
}

#[derive(Clone, Default)]
struct Finding {
    /// Superato, non superato, oppure solo un'informazione.
    ok: Option<bool>,
    title: String,
    note: String,
    go: Option<(usize, Option<f32>)>,
    acts: Vec<(String, Do)>,
}

#[derive(Clone)]
enum Do {
    Tool(Tool),
    /// Titolo, lingua, ordine di tabulazione.
    Fix,
    Describe(ObjectId, String),
    Label(ObjectId),
    Swap(String, String),
    Drop(Vec<usize>),
}

/// Regole che chiedono una persona o un rimedio, spiegate in parole semplici.
fn rule(r: Rule) -> (&'static str, &'static str, Option<(&'static str, Do)>) {
    match r {
        Rule::Tagged => (t("Struttura per i lettori di schermo", "Structure for screen readers"), t("Senza, chi ascolta sente un testo senza titoli né ordine.", "Without it, listeners hear text with no headings or order."), Some((t("Crea la struttura", "Create the structure"), Do::Tool(Tool::Tag)))),
        Rule::Language => (t("Lingua dichiarata", "Language declared"), t("Serve a scegliere la pronuncia giusta.", "Needed to choose the right pronunciation."), Some((t("Imposta", "Set"), Do::Fix))),
        Rule::Title => (t("Titolo del documento", "Document title"), t("È la prima cosa che si sente aprendo il file.", "The first thing heard when opening the file."), Some((t("Imposta", "Set"), Do::Fix))),
        Rule::ShowTitle => (t("Titolo mostrato nella finestra", "Title shown in the window"), t("Al posto del nome del file.", "Instead of the file name."), Some((t("Correggi", "Fix"), Do::Fix))),
        Rule::Text => (t("Testo leggibile su ogni pagina", "Readable text on every page"), t("Una pagina che è solo un'immagine resta muta.", "A page that is only a picture stays silent."), Some((t("Riconosci il testo", "Recognise text"), Do::Tool(Tool::Ocr)))),
        Rule::Figures => (t("Figure con una descrizione", "Figures with a description"), t("Le trovi qui sotto, una per una.", "Listed below, one by one."), None),
        Rule::Fields => (t("Campi con un'etichetta", "Fields with a label"), t("Dice cosa scrivere in ogni campo.", "Tells what to write in each field."), None),
        Rule::TabOrder => (t("Ordine di tabulazione", "Tab order"), t("Il tasto Tab segue l'ordine di lettura.", "The Tab key follows the reading order."), Some((t("Correggi", "Fix"), Do::Fix))),
        Rule::Bookmarks => (t("Indice nei documenti lunghi", "Outline in long documents"), t("Permette di saltare al punto giusto.", "Lets people jump to the right place."), Some((t("Crea dai titoli", "Make from headings"), Do::Tool(Tool::AutoOutline)))),
        Rule::Reading => (t("Lettura consentita dalla protezione", "Reading allowed by the protection"), t("I permessi della password bloccano i lettori di schermo.", "The password permissions block screen readers."), None),
    }
}

impl Workspace {
    /// Esegue un controllo e ne mostra l'esito.
    pub fn check(&mut self, k: Tool, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal_right(cx);
        let (pool, ws, w) = (engine::pool(cx), cx.weak_entity(), window.window_handle());
        let lang = d.read(cx).properties.as_ref().map(|p| p.language.clone()).unwrap_or_default();
        d.update(cx, |d, cx| d.apply(cx, move |e| match k {
            Tool::Accessibility => Ok(accessibility(e)),
            Tool::Spelling => spelling(&current(&pool, e)?, &lang),
            _ => repeats(&current(&pool, e)?),
        }, move |_, r, cx| cx.defer(move |cx| { let _ = w.update(cx, |_, _, cx| { let _ = ws.update(cx, |w, cx| { w.reveal_right(cx); w.report = Some(r); cx.notify() }); }); })));
    }

    pub(crate) fn report_view(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hue(cx);
        let (good, bad, muted) = (cx.theme().success, cx.theme().danger, cx.theme().muted_foreground);
        let Some(r) = &self.report else { return div().into_any_element() };
        let from = r.from;
        let list = r.list.clone();
        let mut v = vec![div().text_sm().child(r.summary.clone()).into_any_element()];
        v.extend(list.into_iter().take(400).enumerate().map(|(i, f)| {
            let doc = d.clone();
            let go = f.go;
            // esito detto con icona e parola, non con il solo colore
            let (icon, ink, word) = match f.ok { Some(true) => (I::CircleCheck, good, t("Superato", "Passed")), Some(false) => (I::CircleAlert, bad, t("Da correggere", "To fix")), None => (I::ArrowRight, h, "") };
            let acts = f.acts.into_iter().enumerate().map(|(j, (label, what))| {
                let d = d.clone();
                Button::new(SharedString::from(format!("rimedio-{i}-{j}"))).outline().xsmall().label(label).on_click(cx.listener(move |w, _, window, cx| w.remedy(from, what.clone(), d.clone(), window, cx)))
            }).collect::<Vec<_>>();
            let head = if go.is_some() {
                row(("esito", i), icon, f.title, f.note, false, h, cx).on_click(move |_, _, cx| if let Some((p, y)) = go { doc.update(cx, |d, cx| d.jump(p, y, cx)) }).into_any_element()
            } else {
                h_flex().gap_2().items_start().px_1().child(div().pt_0p5().child(Icon::new(icon).small().text_color(ink))).child(v_flex().flex_1().min_w_0().child(div().text_sm().child(f.title)).child(div().text_xs().text_color(muted).child(if word.is_empty() { f.note } else if f.ok == Some(true) { word.to_string() } else { format!("{word}. {}", f.note) }))).into_any_element()
            };
            v_flex().gap_1().child(head).when(!acts.is_empty(), |e| e.child(h_flex().flex_wrap().gap_1().pl_2().children(acts))).into_any_element()
        }));
        v.push(div().pt_2().child(Button::new("ricontrolla").outline().small().icon(Icon::new(I::RefreshCw)).label(t("Ricontrolla", "Check again")).on_click(cx.listener({ let d = d.clone(); move |w, _, window, cx| w.check(from, d.clone(), window, cx) }))).into_any_element());
        if from == Tool::Accessibility { v.push(caption(t("Ordine di lettura, descrizioni e chiarezza li può giudicare solo una persona.", "Reading order, descriptions and clarity can only be judged by a person."), cx).into_any_element()) }
        div().id("esiti").size_full().overflow_y_scroll().child(v_flex().px_3().pb_4().gap_2().children(v)).into_any_element()
    }

    fn remedy(&mut self, from: Tool, what: Do, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        let again = move |ws: Entity<Self>, d: Entity<Doc>| move |cx: &mut App, window: AnyWindowHandle| cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| ws.update(cx, |w, cx| w.check(from, d, window, cx))); });
        let handle = window.window_handle();
        match what {
            Do::Tool(k) => self.tool(k, window, cx),
            Do::Fix => {
                let p = d.read(cx).properties.clone().unwrap_or_default();
                let (name, first, pool) = { let r = d.read(cx); (r.path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), r.pages[0], engine::pool(cx)) };
                let lang = if p.language.is_empty() { pool.text(first.doc, first.index).ok().and_then(|x| turbopdf_win::speech::guess(&x.all())).unwrap_or(t("it", "en")).to_string() } else { p.language };
                form::show(t("Titolo e lingua", "Title and language"), t("Applica", "Apply"), vec![text(t("Titolo", "Title"), if p.title.is_empty() { name } else { p.title }, ""), text(t("Lingua del testo", "Language of the text"), lang, "it-IT")], window, cx, move |v, _, cx| {
                    let (title, lang, f) = (v.text(0), v.text(1), again(ws.clone(), d.clone()));
                    if title.is_empty() || lang.is_empty() { return Err(t("Servono tutti e due.", "Both are needed.").into()) }
                    d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Accessibilità", |tx| { let mut p = extras::properties(tx.doc()); (p.title, p.language) = (title, lang); extras::set_properties(tx, &p)?; extras::fix_accessibility(tx, "", "") }), move |_, _, cx| f(cx, handle)));
                    Ok(())
                });
            }
            Do::Describe(id, old) => form::show(t("Descrivi la figura", "Describe the figure"), t("Salva", "Save"), vec![form::field("", Kind::Long(old)), info(t("Scrivi cosa direbbe la figura a chi non la vede, in una o due frasi. Non serve cominciare con «immagine di».", "Write what the figure tells someone who cannot see it, in one or two sentences. No need to start with “image of”."))], window, cx, move |v, _, cx| {
                let (s, f) = (v.raw(0), again(ws.clone(), d.clone()));
                if s.trim().is_empty() { return Err(t("Scrivi una descrizione.", "Write a description.").into()) }
                d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Descrizione", |tx| tag::describe(tx, id, &s)), move |_, _, cx| f(cx, handle)));
                Ok(())
            }),
            Do::Label(id) => form::show(t("Etichetta del campo", "Field label"), t("Salva", "Save"), vec![text(t("Cosa va scritto qui?", "What goes here?"), "", t("Data di nascita", "Date of birth"))], window, cx, move |v, _, cx| {
                let (s, f) = (v.text(0), again(ws.clone(), d.clone()));
                if s.is_empty() { return Err(t("Scrivi un'etichetta.", "Write a label.").into()) }
                d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Etichetta", |tx| tag::label_field(tx, id, &s)), move |_, _, cx| f(cx, handle)));
                Ok(())
            }),
            Do::Swap(a, b) => { self.on_doc_op(d.clone(), Op::Replace { find: a, with: b, options: FindOptions { case: true, whole_word: true } }, cx); again(ws, d)(cx, handle) }
            Do::Drop(l) => { d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Elimina pagine ripetute", |tx| turbopdf_cos::pages::delete(tx, &l)), |_, _, _| ())); again(ws, d)(cx, handle) }
        }
    }

    /// Dà al documento la struttura per i lettori di schermo, poi mostra cosa resta da fare.
    pub fn make_accessible(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let p = d.read(cx).properties.clone().unwrap_or_default();
        let (name, first, pool, ws, handle) = { let r = d.read(cx); (r.path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), r.pages[r.current_page()], engine::pool(cx), cx.entity(), window.window_handle()) };
        let lang = if p.language.is_empty() { pool.text(first.doc, first.index).ok().and_then(|x| turbopdf_win::speech::guess(&x.all())).unwrap_or(t("it", "en")).to_string() } else { p.language };
        form::show(t("Rendi il PDF accessibile", "Make the PDF accessible"), t("Crea la struttura", "Create the structure"), vec![
            info(t("turboPDF riconosce titoli, paragrafi, elenchi, tabelle e figure e li segna nel file secondo PDF/UA. L'aspetto delle pagine non cambia. Poi ti mostra ciò che richiede il tuo giudizio.", "turboPDF recognises headings, paragraphs, lists, tables and figures and marks them in the file following PDF/UA. The pages look the same. Then it shows what needs your judgement.")),
            text(t("Titolo", "Title"), if p.title.is_empty() { name } else { p.title }, ""), text(t("Lingua del testo", "Language of the text"), lang, "it-IT"),
            check(t("Dichiara nel file che segue PDF/UA: solo se lo controllerai fino in fondo", "Declare in the file that it follows PDF/UA: only if you will check it fully"), false),
        ], window, cx, move |v, _, cx| {
            let (title, lang, declare, pool, ws, d2) = (v.text(1), v.text(2), v.on(3), pool.clone(), ws.clone(), d.clone());
            if title.is_empty() || lang.is_empty() { return Err(t("Servono titolo e lingua.", "Title and language are needed.").into()) }
            d.update(cx, |d, cx| d.apply(cx, move |e| { let s = current(&pool, e)?; turbopdf_batch::tag(e, &s, &title, &lang, declare, &Job::default()) }, move |_, o, cx| {
                cx.emit(DocEvent::Toast(format!("{} {}{}", o.elements, t("elementi segnati.", "elements marked."), match o.undescribed { 0 => String::new(), 1 => t(" Una figura aspetta una descrizione.", " One figure needs a description.").to_string(), n => format!(" {n} {}", t("figure aspettano una descrizione.", "figures need a description.")) })));
                cx.defer(move |cx| { let _ = handle.update(cx, |_, window, cx| ws.update(cx, |w, cx| w.check(Tool::Accessibility, d2, window, cx))); });
            }));
            Ok(())
        });
    }
}

fn accessibility(e: &Editor) -> Report {
    let l = extras::accessibility(e.doc());
    let good = l.iter().filter(|c| c.ok).count();
    let mut list: Vec<Finding> = l.iter().map(|c| { let (title, note, act) = rule(c.rule); Finding { ok: Some(c.ok), title: if c.count > 1 { format!("{title} ({})", c.count) } else { title.into() }, note: note.into(), acts: if c.ok { vec![] } else { act.map(|(s, d)| (s.to_string(), d)).into_iter().collect() }, ..Finding::default() } }).collect();
    // prima ciò che va corretto
    list.sort_by_key(|f| f.ok);
    for (i, f) in tag::figures(e.doc()).into_iter().enumerate() {
        list.push(Finding { title: format!("{} {}{}", t("Figura", "Figure"), i + 1, f.page.map_or(String::new(), |p| format!(", {} {}", t("p.", "p."), p + 1))), note: if f.alt.is_empty() { t("Senza descrizione", "No description").into() } else { f.alt.clone() }, go: f.page.map(|p| (p, f.rect.map(|r| r.t + 30.0))), acts: vec![(if f.alt.is_empty() { t("Descrivi…", "Describe…") } else { t("Cambia…", "Change…") }.to_string(), Do::Describe(f.id, f.alt))], ok: None });
    }
    for f in e.fields().into_iter().filter(|f| f.label.trim().is_empty()).take(200) {
        list.push(Finding { title: format!("{} «{}»", t("Campo", "Field"), f.name), note: t("Senza etichetta", "No label").into(), go: f.widgets.first().map(|w| (w.page, Some(w.rect.t + 60.0))), acts: vec![(t("Etichetta…", "Label…").to_string(), Do::Label(f.id))], ok: None });
    }
    // come lo sente chi ascolta: è l'unico modo per giudicare l'ordine
    let heard = tag::read(e.doc(), 120);
    if heard.len() > 1 {
        list.push(Finding { title: t("Come lo sente chi ascolta", "How a listener hears it").into(), note: t("L'inizio del documento, nell'ordine di lettura.", "The start of the document, in reading order.").into(), ..Finding::default() });
        list.extend(heard.into_iter().filter(|h| !h.text.trim().is_empty()).map(|h| Finding { title: h.text.chars().take(90).collect(), note: role(&h.role).into(), go: h.page.map(|p| (p, None)), ..Finding::default() }));
    }
    Report { title: t("Accessibilità", "Accessibility"), from: Tool::Accessibility, summary: format!("{good} {} {}.", t("controlli superati su", "checks passed of"), l.len()), list }
}

fn role(r: &str) -> &'static str {
    match r {
        "H1" => t("Titolo di livello 1", "Heading level 1"), "H2" => t("Titolo di livello 2", "Heading level 2"), "H3" => t("Titolo di livello 3", "Heading level 3"), "H4" | "H5" | "H6" | "H" => t("Titolo", "Heading"),
        "P" => t("Paragrafo", "Paragraph"), "LBody" | "LI" | "Lbl" => t("Voce di elenco", "List item"), "TH" => t("Intestazione di colonna", "Column header"), "TD" => t("Cella", "Cell"), "Figure" => t("Figura", "Figure"), "Link" => t("Collegamento", "Link"), "Code" => t("Codice", "Code"), "Form" => t("Campo", "Field"),
        _ => t("Testo", "Text"),
    }
}

fn spelling(s: &Shown, declared: &str) -> anyhow::Result<Report> {
    let pages = (0..s.sizes.len()).map(|p| Ok(s.text(p)?.all())).collect::<anyhow::Result<Vec<_>>>()?;
    let all = pages.join("\n");
    let lang = if declared.len() >= 2 { declared.to_string() } else { turbopdf_win::speech::guess(&all).unwrap_or("it").to_string() };
    let sp = turbopdf_win::spell::Speller::new(&lang)?;
    let mut found: Vec<(String, usize, usize)> = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        // le parole spezzate a fine riga tornano intere, o sarebbero tutte sbagliate
        let whole = p.replace(['\u{2}', '\u{ad}', '\u{fffe}'], "-").replace("-\r\n", "").replace("-\n", "");
        for (w, n) in sp.unknown(&whole)? {
            if !turbopdf_win::spell::worth(&w) { continue }
            match found.iter_mut().find(|f| f.0 == w) { Some(f) => f.1 += n, None => found.push((w, n, i)) }
        }
    }
    let total = found.len();
    let list = found.into_iter().take(200).map(|(w, n, p)| {
        let acts = sp.suggest(&w, 3).into_iter().map(|b| (b.clone(), Do::Swap(w.clone(), b))).collect();
        Finding { title: w, note: format!("{} {}{}", t("p.", "p."), p + 1, if n > 1 { format!(", {n} {}", t("volte", "times")) } else { String::new() }), go: Some((p, None)), acts, ok: None }
    }).collect();
    Ok(Report { title: t("Ortografia", "Spelling"), from: Tool::Spelling, summary: if total == 0 { t("Nessuna parola sconosciuta.", "No unknown words.").into() } else { format!("{total} {} ({lang}). {}", t("parole sconosciute", "unknown words"), t("Un clic sul suggerimento la sostituisce ovunque; si può annullare. Nomi propri e sigle non sono segnalati.", "A click on a suggestion replaces it everywhere; it can be undone. Names and acronyms are not reported.")) }, list })
}

fn repeats(s: &Shown) -> anyhow::Result<Report> {
    let r = turbopdf_batch::insight::repeats(s, &Job::default())?;
    let mut list = Vec::new();
    if r.pages.len() > 1 { list.push(Finding { title: format!("{} {}", r.pages.len(), t("pagine ripetute", "repeated pages")), note: t("Ne resta una copia di ciascuna.", "One copy of each stays.").into(), acts: vec![(t("Elimina i doppioni", "Delete the copies").into(), Do::Drop(r.pages.iter().map(|p| p.0).collect()))], ..Finding::default() }) }
    list.extend(r.pages.iter().map(|(a, b)| Finding { title: format!("{} {}", t("Pagina", "Page"), a + 1), note: format!("{} {}", t("Uguale alla pagina", "Same as page"), b + 1), go: Some((*a, None)), acts: vec![(t("Elimina", "Delete").into(), Do::Drop(vec![*a]))], ok: None }));
    list.extend(r.texts.iter().take(200).map(|(s, p)| Finding { title: s.chars().take(110).collect(), note: format!("{} {}", t("Alle pagine", "On pages"), p.iter().map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(", ")), go: Some((p[1], None)), ..Finding::default() }));
    let summary = if list.is_empty() { t("Nessuna ripetizione trovata.", "No repeats found.").to_string() } else { format!("{} {}, {} {}.", r.pages.len(), t("pagine doppie", "duplicate pages"), r.texts.len(), t("frasi ripetute", "repeated sentences")) };
    Ok(Report { title: t("Ripetizioni", "Repeats"), from: Tool::Duplicates, summary, list })
}
