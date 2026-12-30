//! Pannello destro: ciò che serve per lo strumento o l'oggetto scelto, senza finestre da aprire.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_batch::convert::Format;

use crate::ai::Assistant;
use crate::commands::Cmd;
use crate::doc::Doc;
use crate::engine::settings;
use crate::grid::PageAct;
use crate::i18n::t;
use crate::ops::Tool as Op;
use crate::shell::spec;
use crate::tools::{Mode, Tool};
use crate::ui::{caption, choices, press, row};
use crate::workspace::Workspace;

pub const COLORS: [([f32; 3], (&str, &str)); 8] = [
    ([1.0, 0.85, 0.1], ("Giallo", "Yellow")), ([0.45, 0.86, 0.4], ("Verde", "Green")), ([0.35, 0.72, 1.0], ("Azzurro", "Light blue")), ([1.0, 0.5, 0.65], ("Rosa", "Pink")),
    ([1.0, 0.55, 0.1], ("Arancio", "Orange")), ([0.9, 0.15, 0.15], ("Rosso", "Red")), ([0.12, 0.3, 0.85], ("Blu", "Blue")), ([0.1, 0.1, 0.12], ("Nero", "Black")),
];
const DPI: [f32; 4] = [96.0, 150.0, 300.0, 600.0];

fn size_text(n: u64) -> String {
    let s = if n >= 1 << 20 { format!("{:.1} MB", n as f64 / 1048576.0) } else { format!("{} KB", n.div_ceil(1024)) };
    if t("i", "e") == "i" { s.replace('.', ",") } else { s }
}

impl Workspace {
    fn act(&self, c: Cmd, title: &'static str, note: impl Into<SharedString>, cx: &mut Context<Self>) -> Stateful<Div> {
        row(SharedString::from(format!("azione-{}", crate::bar::key(c))), spec(c).icon, title, note, false, self.hue(cx), cx).on_click(cx.listener(move |w, _, window, cx| w.run(c, window, cx)))
    }

    pub(crate) fn assistant_panel(&mut self, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if settings(cx).ai_enabled { self.assistants.entry(d.entity_id()).or_insert_with(|| cx.new(|cx| Assistant::new(d.clone(), window, cx))).clone().into_any_element() } else { Self::assistant_off(cx) }
    }
    pub(crate) fn properties_title(&self, d: &Entity<Doc>, cx: &App) -> &'static str {
        self.report.as_ref().map_or_else(|| self.panel_title(d, cx), |r| r.title)
    }
    pub(crate) fn inspector(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let body = if self.report.is_some() {
            self.report_view(d, cx)
        } else if self.mode == Mode::Comment {
            let list = self.comments_panel(d, cx);
            // alto quanto i commenti, finché c'è posto
            let many = d.read(cx).comments.len();
            v_flex().size_full().child(v_flex().flex_shrink_0().px_3().pb_2().gap_1p5().children(self.pen_controls(d, cx)).child(caption(t("Commenti nel documento", "Comments in the document"), cx))).child(div().min_h_0().when(many > 0, |e| e.h(px(48. * many as f32 + 8.))).child(list)).into_any_element()
        } else {
            let list = match self.mode {
                Mode::Read | Mode::Comment => self.about(d, cx),
                Mode::Edit => self.for_edit(d, cx),
                Mode::Pages => self.for_pages(cx),
                Mode::Convert => self.for_convert(d, cx),
                Mode::Forms => self.for_forms(d, cx),
                Mode::Protect => self.for_protect(d, cx),
                Mode::Sign => self.for_sign(d, cx),
                Mode::Check => vec![
                    caption(t("Scegli un controllo: gli esiti compaiono qui, con il rimedio accanto.", "Choose a check: results appear here, with the fix next to them."), cx).into_any_element(),
                    self.act(Cmd::Op(Op::Accessibility), t("Accessibilità", "Accessibility"), t("Si può leggere senza vederlo?", "Can it be read without seeing it?"), cx).into_any_element(),
                    self.act(Cmd::Op(Op::Tag), t("Rendi accessibile", "Make accessible"), t("Crea la struttura PDF/UA", "Creates the PDF/UA structure"), cx).into_any_element(),
                    self.act(Cmd::Op(Op::Spelling), t("Ortografia", "Spelling"), t("Con i dizionari di Windows", "With the Windows dictionaries"), cx).into_any_element(),
                    self.act(Cmd::Op(Op::Duplicates), t("Ripetizioni", "Repeats"), t("Pagine doppie e frasi ripetute", "Duplicate pages and sentences"), cx).into_any_element(),
                ],
            };
            div().id("proprieta").size_full().overflow_y_scroll().child(v_flex().px_3().pb_4().gap_1p5().children(list)).into_any_element()
        };
        body
    }
    fn panel_title(&self, d: &Entity<Doc>, cx: &App) -> &'static str {
        let d = d.read(cx);
        match self.mode {
            Mode::Read => t("Documento", "Document"),
            Mode::Comment => if d.tool == Tool::Select { t("Commenti", "Comments") } else { d.tool.label() },
            Mode::Edit => if d.picture.is_some() { t("Immagine", "Image") } else { t("Modifica", "Edit") },
            m => m.label(),
        }
    }

    fn about(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let h = self.hue(cx);
        let (name, dir, pages, page, signed, locked, path) = { let d = d.read(cx); (d.name(), d.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), d.pages.len(), d.pages[d.current_page()].size, d.signed, d.locked, d.path.clone()) };
        // letta una volta per file aperto o salvato, non a ogni disegno
        let (bytes, kind) = { let d = d.read(cx); (d.bytes_on_disk(), d.kind) };
        let mm = |p: f32| (p * 25.4 / 72.0).round();
        vec![
            row("file", I::FileText, name, dir, false, h, cx).on_click(move |_, _, cx| cx.reveal_path(&path)).into_any_element(),
            caption(format!("{pages} {} · {} · {} × {} mm", if pages == 1 { t("pagina", "page") } else { t("pagine", "pages") }, size_text(bytes), mm(page.0), mm(page.1)), cx).into_any_element(),
        ].into_iter()
            .chain(kind.map(|k| div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{}: {}", t("Tipo probabile", "Likely type"), t(k.0, k.1))).into_any_element()))
            .chain(signed.then(|| self.act(Cmd::Op(Op::Verify), t("Firmato digitalmente", "Digitally signed"), t("Controlla le firme", "Check signatures"), cx).into_any_element()))
            .chain(locked.then(|| self.act(Cmd::Op(Op::Unprotect), t("Protetto da password", "Password protected"), t("Togli la password", "Remove password"), cx).into_any_element()))
            .chain([
                caption(t("Azioni rapide", "Quick actions"), cx).into_any_element(),
                self.act(Cmd::Op(Op::Export), t("Converti", "Convert"), "Word, Excel, PowerPoint…", cx).into_any_element(),
                self.act(Cmd::Op(Op::Compress), t("Comprimi", "Compress"), t("File più leggero", "Smaller file"), cx).into_any_element(),
                self.act(Cmd::Op(Op::Ocr), t("Riconosci il testo", "Recognise text"), t("Per scansioni e foto", "For scans and photos"), cx).into_any_element(),
                self.act(Cmd::Assistant, t("Chiedi all'assistente", "Ask the assistant"), t("Riassumi, spiega, traduci", "Summarise, explain, translate"), cx).into_any_element(),
            ]).collect()
    }

    fn pen_controls(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (tool, pen, stamp, scale) = { let d = d.read(cx); (d.tool, d.pen.clone(), d.stamp.clone(), d.per_point.clone()) };
        let mut v: Vec<AnyElement> = Vec::new();
        let picked = d.read(cx).selected.and_then(|(_, id)| d.read(cx).comments.iter().find(|c| c.1.id == id).map(|c| c.1.clone()));
        if tool == Tool::Select && picked.is_none() {
            v.push(div().text_sm().text_color(cx.theme().muted_foreground).child(t("Scegli uno strumento qui sopra. Con del testo selezionato, Evidenzia agisce subito.", "Choose a tool above. With text selected, Highlight applies at once.")).into_any_element());
            return v;
        }
        if let Some(c) = &picked {
            v.push(caption(if c.author.is_empty() { crate::shell::kind_label(&c.kind).to_string() } else { format!("{} · {}", crate::shell::kind_label(&c.kind), c.author) }, cx).into_any_element());
            if !c.contents.is_empty() { v.push(div().text_sm().child(c.contents.clone()).into_any_element()) }
            let (a, b, at) = (d.clone(), d.clone(), d.read(cx).selected.unwrap());
            v.push(h_flex().gap_1()
                .child(Button::new("scrivi-commento").outline().small().label(t("Scrivi…", "Write…")).on_click(move |_, _, cx| a.update(cx, |d, cx| d.edit_comment(at.0, at.1, cx))))
                .child(Button::new("elimina-commento").outline().small().label(t("Elimina", "Delete")).on_click(move |_, _, cx| b.update(cx, |d, cx| d.delete_selected(cx)))).into_any_element());
        }
        let (ring, line) = (cx.theme().foreground, cx.theme().border);
        v.push(caption(t("Colore", "Colour"), cx).into_any_element());
        v.push(h_flex().flex_wrap().gap_0p5().children(COLORS.into_iter().enumerate().map(|(i, (c, name))| {
            let (on, d) = (pen.color == c, d.clone());
            let fill: Hsla = Rgba { r: c[0], g: c[1], b: c[2], a: 1.0 }.into();
            // il segno di spunta distingue la scelta anche senza vedere i colori
            let mark = if c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11 > 0.5 { black() } else { white() };
            press(("colore", i), t(name.0, name.1), Some(on), ring, cx).size(rems(1.9)).rounded_full().p(px(1.)).child(div().size_full().rounded_full().bg(fill).border_1().border_color(line).flex().items_center().justify_center().when(on, |e| e.child(Icon::new(I::Check).xsmall().text_color(mark))))
                .on_click(move |_, _, cx| d.update(cx, |d, cx| { d.pen.color = c; d.restyle_selected(cx); cx.emit(crate::doc::DocEvent::Changed); }))
        })).into_any_element());
        let slide = |name: &'static str, value: String, s: Slider, cx: &App| v_flex().gap_1().child(h_flex().justify_between().child(caption(name, cx)).child(caption(value, cx))).child(div().px_2().child(s.accessibility_label(name))).into_any_element();
        if matches!(tool, Tool::Ink | Tool::Square | Tool::Circle | Tool::Line | Tool::Arrow | Tool::Distance | Tool::Area) {
            v.push(slide(t("Spessore", "Thickness"), format!("{} pt", pen.width).replace('.', ","), Slider::new(&self.width), cx));
        }
        if !matches!(tool, Tool::Note | Tool::Stamp) {
            v.push(slide(t("Opacità", "Opacity"), format!("{:.0}%", pen.opacity * 100.0), Slider::new(&self.opacity), cx));
        }
        if tool == Tool::Stamp { v.push(self.act(Cmd::StampText, t("Testo del timbro", "Stamp text"), stamp, cx).into_any_element()) }
        if matches!(tool, Tool::Distance | Tool::Area) { v.push(self.act(Cmd::MeasureScale, t("Scala", "Scale"), format!("1 cm = {:.2} {}", scale.0 * 72.0 / 2.54, scale.1), cx).into_any_element()) }
        v
    }

    fn for_edit(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(v) = self.writing_panel(cx) { return v }
        if d.read(cx).picture.is_some() {
            return vec![
                caption(t("Trascina per spostare, dall'angolo per ridimensionare.", "Drag to move, from the corner to resize."), cx).into_any_element(),
                self.act(Cmd::Op(Op::SwapPicture), t("Sostituisci", "Replace"), t("Con un altro file", "With another file"), cx).into_any_element(),
                self.act(Cmd::Op(Op::TurnPicture), t("Ruota", "Rotate"), "90°", cx).into_any_element(),
                self.act(Cmd::Op(Op::SavePicture), t("Salva come file", "Save as file"), "PNG", cx).into_any_element(),
                self.act(Cmd::Delete, t("Elimina", "Delete"), "", cx).into_any_element(),
            ];
        }
        vec![
            caption(match d.read(cx).tool {
                Tool::Content => t("Fai clic su un paragrafo e scrivi direttamente sulla pagina; su un'immagine per spostarla.", "Click a paragraph and type right on the page; an image to move it."),
                Tool::Crop => t("Trascina sulla pagina la parte da tenere.", "Drag over the part of the page to keep."),
                _ => t("Fai clic o trascina sulla pagina dove vuoi metterlo.", "Click or drag on the page where you want it."),
            }, cx).into_any_element(),
            caption(t("Su tutte le pagine", "On all pages"), cx).into_any_element(),
            self.act(Cmd::Op(Op::Watermark), t("Filigrana", "Watermark"), t("Testo dietro o sopra", "Text behind or above"), cx).into_any_element(),
            self.act(Cmd::Op(Op::Lines), t("Intestazione e numeri", "Header and numbers"), t("In alto e in basso", "Top and bottom"), cx).into_any_element(),
            self.act(Cmd::Op(Op::Background), t("Colore di sfondo", "Background colour"), "", cx).into_any_element(),
        ]
    }

    fn for_pages(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let n = self.chosen(cx).len();
        let mut v = vec![caption(if n == 0 { t("Scegli una o più pagine: le azioni valgono per quelle.", "Choose one or more pages: actions apply to those.").to_string() } else { format!("{n} {}", if n == 1 { t("pagina scelta", "page selected") } else { t("pagine scelte", "pages selected") }) }, cx).into_any_element()];
        if n > 0 {
            v.extend([(PageAct::Right, t("Ruota", "Rotate")), (PageAct::Duplicate, t("Duplica", "Duplicate")), (PageAct::Extract, t("Estrai in un nuovo PDF", "Extract to a new PDF")), (PageAct::Delete, t("Elimina", "Delete"))].map(|(a, s)| self.act(Cmd::Page(a), s, "", cx).into_any_element()));
        }
        v.push(caption(t("Tutto il documento", "Whole document"), cx).into_any_element());
        v.push(self.act(Cmd::Op(Op::Merge), t("Unisci con altri file", "Merge with other files"), "", cx).into_any_element());
        v.push(self.act(Cmd::Op(Op::Split), t("Dividi", "Split"), t("Per pagine, parti o segnalibri", "By pages, parts or bookmarks"), cx).into_any_element());
        v
    }

    fn for_convert(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let h = self.hue(cx);
        let now = self.export.format;
        let mut v = vec![caption(t("Formato", "Format"), cx).into_any_element()];
        let mut about = "";
        let cells = Format::ALL.iter().enumerate().map(|(i, f)| {
            let (icon, note) = match f.0 {
                Format::Docx => (I::FileText, t("Testo modificabile", "Editable text")),
                Format::Xlsx => (I::Table, t("Le tabelle in fogli", "Tables in sheets")),
                Format::Pptx => (I::Presentation, t("Una pagina per slide", "One page per slide")),
                Format::Md | Format::Html => (I::Code, t("Per il web", "For the web")),
                Format::Txt => (I::Type, t("Solo parole", "Words only")),
                Format::Epub => (I::BookOpen, t("Per lettori di libri", "For e-readers")),
                Format::Csv => (I::Table, t("Tabelle come testo", "Tables as text")),
                Format::Png | Format::Jpg | Format::Tiff => (I::Image, t("Una figura per pagina", "One picture per page")),
            };
            let on = i == now;
            if on { about = note }
            press(("formato", i), format!("{}: {note}", f.2), Some(on), h, cx).min_w_0().flex().flex_col().items_center().gap_1().py_2().rounded(rems(0.6)).bg(cx.theme().muted).when(on, |e| e.border_color(h).bg(h.opacity(0.12)).font_weight(FontWeight::SEMIBOLD))
                .child(Icon::new(icon).text_color(h)).child(div().text_xs().whitespace_nowrap().child(f.2)).on_click(cx.listener(move |w, _, _, cx| { w.export.format = i; cx.notify() }))
        }).collect::<Vec<_>>();
        v.push(div().grid().grid_cols(3).gap_1p5().children(cells).into_any_element());
        v.push(caption(about, cx).into_any_element());
        v.push(caption(t("Pagine", "Pages"), cx).into_any_element());
        v.push(Input::new(&self.export.pages).small().into_any_element());
        let (f, _, name) = Format::ALL[now];
        if matches!(f, Format::Png | Format::Jpg | Format::Tiff) {
            let ws = cx.entity().downgrade();
            v.push(caption(t("Risoluzione (dpi)", "Resolution (dpi)"), cx).into_any_element());
            v.push(choices("dpi", &["96", "150", "300", "600"], self.export.dpi, cx, move |i, _, cx| { let _ = ws.update(cx, |w, cx| { w.export.dpi = i; cx.notify() }); }).into_any_element());
        }
        if !self.export.error.is_empty() { v.push(div().text_sm().text_color(cx.theme().danger).child(self.export.error.clone()).into_any_element()) }
        let d = d.clone();
        v.push(div().pt_2().child(Button::new("esporta").primary().w_full().label(format!("{} {name}", t("Esporta in", "Export to"))).on_click(cx.listener(move |w, _, window, cx| {
            let which = w.export.pages.read(cx).value().to_string();
            w.export.error = w.export_as(d.clone(), f, &which, DPI[w.export.dpi], window, cx).err().unwrap_or_default();
            cx.notify();
        }))).into_any_element());
        v
    }

    fn for_forms(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let h = self.hue(cx);
        let list: Vec<_> = d.read(cx).fields.iter().take(300).map(|f| (if f.label.is_empty() { f.name.clone() } else { f.label.clone() }, f.value.clone(), f.required, f.widgets.first().map(|w| (w.page, w.rect.t)))).collect();
        if list.is_empty() {
            return vec![
                caption(t("Nessun campo in questo documento.", "No fields in this document."), cx).into_any_element(),
                self.act(Cmd::Op(Op::DetectFields), t("Trova i campi", "Find fields"), t("Li crea dalle righe e caselle vuote", "Creates them from blank lines and boxes"), cx).into_any_element(),
                self.act(Cmd::Tool(Tool::FieldText), t("Disegna un campo", "Draw a field"), t("Trascina sulla pagina", "Drag on the page"), cx).into_any_element(),
            ];
        }
        let left = list.iter().filter(|f| f.2 && f.1.is_empty()).count();
        let mut v = vec![caption(format!("{} {}{}", list.len(), t("campi", "fields"), if left > 0 { format!(", {left} {}", t("obbligatori da compilare", "required still empty")) } else { String::new() }), cx).into_any_element()];
        v.extend(list.into_iter().enumerate().map(|(i, (name, value, required, at))| {
            let d = d.clone();
            let icon = if required && value.is_empty() { I::CircleAlert } else if value.is_empty() || value == "Off" { I::Square } else { I::SquareCheck };
            row(("campo", i), icon, name, value, false, h, cx).on_click(move |_, _, cx| if let Some((p, y)) = at { d.update(cx, |d, cx| d.jump(p, Some(y + 60.0), cx)) }).into_any_element()
        }));
        v
    }

    fn for_protect(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (marks, locked) = { let d = d.read(cx); (d.marks.clone(), d.locked) };
        let h = self.hue(cx);
        let mut v = vec![caption(t("Accesso", "Access"), cx).into_any_element()];
        v.push(if locked { self.act(Cmd::Op(Op::Unprotect), t("Togli la password", "Remove password"), t("Ora è protetto", "Now protected"), cx) } else { self.act(Cmd::Op(Op::Protect), t("Imposta una password", "Set a password"), t("Ora si apre liberamente", "Now opens freely"), cx) }.into_any_element());
        v.push(caption(t("Censura", "Redaction"), cx).into_any_element());
        if marks.is_empty() {
            v.push(self.act(Cmd::Op(Op::RedactTerms), t("Cerca e censura", "Find and redact"), t("Parole, email, IBAN, telefoni", "Words, emails, IBANs, phones"), cx).into_any_element());
            v.push(self.act(Cmd::Tool(Tool::RedactArea), t("Segna un'area", "Mark an area"), t("Trascina sulla pagina", "Drag on the page"), cx).into_any_element());
        } else {
            v.push(div().text_sm().child(t("Segnati, il contenuto c'è ancora: controllali, togli quelli sbagliati e applica.", "Marked, the content is still there: check them, remove the wrong ones, then apply.")).into_any_element());
            v.extend(marks.iter().take(200).enumerate().map(|(i, (p, r))| {
                let (d, off, p, y) = (d.clone(), d.clone(), *p, r.t);
                let label = t("Togli questo segno", "Remove this mark");
                h_flex().w_full().gap_1().child(div().flex_1().min_w_0().child(row(("segno", i), I::SquareDashed, format!("{} {}", t("Punto", "Mark"), i + 1), format!("{} {}", t("p.", "p."), p + 1), false, h, cx).on_click(cx.listener(move |w, _, window, cx| { d.update(cx, |d, cx| { d.jump(p, Some(y + 60.0), cx); d.marked = Some(i) }); w.refocus(window, cx) }))))
                    .child(Button::new(("segno-via", i)).ghost().small().icon(Icon::new(I::X)).accessibility_label(label).tooltip(label).on_click(cx.listener(move |w, _, window, cx| { off.update(cx, |d, cx| d.unmark(i, cx)); w.refocus(window, cx) }))).into_any_element()
            }));
            let all = d.clone();
            v.push(Button::new("segni-via").outline().small().w_full().icon(Icon::new(I::ListX)).label(t("Togli tutti i segni", "Remove all marks")).on_click(cx.listener(move |w, _, window, cx| { all.update(cx, |d, cx| d.set_marks(Vec::new(), cx)); w.refocus(window, cx) })).into_any_element());
            v.push(div().pt_2().child(Button::new("applica-censura").danger().w_full().label(format!("{} ({})", t("Applica la censura", "Apply redaction"), marks.len())).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Op(Op::ApplyRedaction), window, cx)))).into_any_element());
        }
        v.push(caption(t("Prima di condividere", "Before sharing"), cx).into_any_element());
        v.push(self.act(Cmd::Op(Op::CleanMetadata), t("Pulisci i metadati", "Clean metadata"), t("Autore, date, programma usato", "Author, dates, software used"), cx).into_any_element());
        v
    }

    fn for_sign(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (signed, ready) = { let d = d.read(cx); (d.signed, d.signature.is_some()) };
        let mut v = vec![caption(t("La tua firma", "Your signature"), cx).into_any_element()];
        if ready { v.push(self.act(Cmd::Tool(Tool::Signature), t("Metti la firma", "Place signature"), t("Poi fai clic sulla pagina", "Then click on the page"), cx).into_any_element()) }
        v.extend([
            self.act(Cmd::MakeSignature, if ready { t("Cambia la firma", "Change signature") } else { t("Crea la firma", "Create signature") }, t("Disegnata, scritta o da immagine", "Drawn, typed or from an image"), cx).into_any_element(),
            caption(t("Firma digitale", "Digital signature"), cx).into_any_element(),
            self.act(Cmd::Tool(Tool::CertArea), t("Firma con certificato", "Sign with a certificate"), t("Trascina dove metterla", "Drag where it goes"), cx).into_any_element(),
            self.act(Cmd::Op(Op::Verify), t("Verifica le firme", "Check signatures"), if signed { t("Questo documento è firmato", "This document is signed") } else { t("Nessuna firma trovata finora", "No signature found so far") }, cx).into_any_element(),
        ]);
        v
    }
}
