//! Scrivere direttamente sulla pagina: paragrafi, testo nuovo, note, commenti e campi, con le scelte accanto al testo.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::Rect;
use turbopdf_cos::ObjectId;
use turbopdf_cos::annot::{Shape, Style as Pen};
use turbopdf_cos::edit::{self, Align, Restyle};

use crate::commands::Cmd;
use crate::doc::{Doc, DocEvent, Para};
use crate::i18n::t;
use crate::tools::Tool;
use crate::ui::{caption, press};
use crate::workspace::Workspace;

pub enum Kind {
    /// Un paragrafo che c'è già.
    Block { index: usize, old: Para },
    /// Testo nuovo nella pagina.
    New,
    /// Commento di testo libero.
    Free,
    Note { at: (f32, f32) },
    Comment { id: ObjectId, old: String },
    /// Campo di modulo su più righe.
    Field { name: String, old: String },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub family: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: [f32; 3],
    pub align: Align,
}

pub struct Writing {
    pub doc: Entity<Doc>,
    page: usize,
    rect: Rect,
    kind: Kind,
    input: Entity<TextareaState>,
    look: Look,
    was: Look,
    by: (f32, f32),
    width: Option<f32>,
    colour: Entity<ColorPickerState>,
    /// Presa: dove è cominciata, spostamento e larghezza di allora.
    from: Option<(Point<Pixels>, (f32, f32), f32)>,
    paper: Hsla,
    _subs: Vec<Subscription>,
}

/// Maniglia del riquadro: sposta o allarga.
#[derive(Clone, Copy, PartialEq)]
pub struct Grip {
    wide: bool,
}
impl Render for Grip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

const FAMILIES: [&str; 18] = ["Arial", "Calibri", "Cambria", "Candara", "Comic Sans MS", "Consolas", "Constantia", "Corbel", "Courier New", "Franklin Gothic Medium", "Garamond", "Georgia", "Palatino Linotype", "Segoe UI", "Tahoma", "Times New Roman", "Trebuchet MS", "Verdana"];

fn installed(cx: &App) -> std::rc::Rc<Vec<String>> {
    thread_local!(static ALL: std::cell::RefCell<Option<std::rc::Rc<Vec<String>>>> = const { std::cell::RefCell::new(None) });
    ALL.with_borrow_mut(|a| a.get_or_insert_with(|| std::rc::Rc::new(cx.text_system().all_font_names())).clone())
}
fn has(name: &str, cx: &App) -> bool {
    installed(cx).iter().any(|f| f.eq_ignore_ascii_case(name))
}
/// Con che cosa mostrare un carattere che sul PC può non esserci: uno dello stesso genere.
fn shown(family: &str, serif: bool, mono: bool, cx: &App) -> String {
    if has(family, cx) { family.into() } else if mono { "Consolas".into() } else if serif { "Times New Roman".into() } else { "Arial".into() }
}
fn rgba(c: [f32; 3]) -> Hsla {
    Rgba { r: c[0], g: c[1], b: c[2], a: 1.0 }.into()
}

impl Workspace {
    fn begin(&mut self, d: Entity<Doc>, page: usize, rect: Rect, kind: Kind, text: String, look: Look, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_field(cx);
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 400).default_value(text));
        let colour = cx.new(|cx| ColorPickerState::new(window, cx).default_value(rgba(look.color)));
        let subs = vec![
            cx.subscribe(&input, |_: &mut Self, _, e: &InputEvent, cx| if matches!(e, InputEvent::Change) { cx.notify() }),
            cx.subscribe(&colour, |w: &mut Self, _, e: &ColorPickerEvent, cx| if let ColorPickerEvent::Change(Some(c)) = e { let c = c.to_rgb(); w.dress(|l| l.color = [c.r, c.g, c.b], cx) }),
        ];
        let paper = if matches!(kind, Kind::Block { .. } | Kind::Field { .. }) { d.read(cx).paper(page, &rect) } else { white().opacity(0.0) };
        d.update(cx, |d, cx| { d.writing = true; cx.notify() });
        let focus = input.clone();
        window.defer(cx, move |window, cx| focus.update(cx, |s, cx| s.focus(window, cx)));
        self.writing = Some(Writing { doc: d, page, rect, kind, input, was: look.clone(), look, by: (0.0, 0.0), width: None, colour, from: None, paper, _subs: subs });
        cx.notify();
    }
    pub(crate) fn write_block(&mut self, d: Entity<Doc>, page: usize, index: usize, p: Para, window: &mut Window, cx: &mut Context<Self>) {
        let look = Look { family: p.family.clone(), size: p.size, bold: p.bold, italic: p.italic, color: p.color, align: p.align };
        let warm = d.clone();
        self.begin(d, page, p.rect, Kind::Block { index, old: p.clone() }, p.text, look, window, cx);
        // mentre si scrive si preparano i caratteri: la conferma sarà immediata
        if let Some(id) = warm.read(cx).pages[page].id { let _ = warm.read(cx).edit.look(move |e| e.warm(id)); }
    }
    pub(crate) fn write_new(&mut self, d: Entity<Doc>, page: usize, rect: Rect, window: &mut Window, cx: &mut Context<Self>) {
        let look = self.last_look.clone();
        self.begin(d, page, rect, Kind::New, String::new(), look, window, cx);
    }
    pub(crate) fn write_free(&mut self, d: Entity<Doc>, page: usize, rect: Rect, window: &mut Window, cx: &mut Context<Self>) {
        let look = Look { family: "Arial".into(), size: 12.0, bold: false, italic: false, color: d.read(cx).pen.color, align: Align::Left };
        self.begin(d, page, rect, Kind::Free, String::new(), look, window, cx);
    }
    fn plain() -> Look {
        Look { family: "Arial".into(), size: 11.0, bold: false, italic: false, color: [0.0; 3], align: Align::Left }
    }
    pub(crate) fn write_note(&mut self, d: Entity<Doc>, page: usize, at: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        self.begin(d, page, Rect { l: at.0, b: at.1 - 1.0, r: at.0 + 1.0, t: at.1 }, Kind::Note { at }, String::new(), Self::plain(), window, cx);
    }
    pub(crate) fn write_comment(&mut self, d: Entity<Doc>, page: usize, id: ObjectId, old: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rect) = d.read(cx).comments.iter().find(|c| c.1.id == id).map(|c| c.1.rect) else { return };
        self.begin(d, page, rect, Kind::Comment { id, old: old.clone() }, old, Self::plain(), window, cx);
    }
    pub(crate) fn write_field(&mut self, d: Entity<Doc>, page: usize, rect: Rect, name: String, old: String, window: &mut Window, cx: &mut Context<Self>) {
        self.begin(d, page, rect, Kind::Field { name, old: old.clone() }, old, Self::plain(), window, cx);
    }

    pub(crate) fn dress(&mut self, f: impl FnOnce(&mut Look), cx: &mut Context<Self>) {
        if let Some(w) = &mut self.writing { f(&mut w.look); w.look.size = w.look.size.clamp(2.0, 400.0); cx.notify() }
    }
    /// Lascia perdere ciò che si è scritto.
    pub(crate) fn drop_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(w) = self.writing.take() { w.doc.update(cx, |d, cx| { d.writing = false; cx.notify() }); self.refocus(window, cx); cx.notify() }
    }
    /// Conferma. Vero se il documento cambia.
    pub(crate) fn commit_writing(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(w) = self.writing.take() else { return false };
        cx.notify();
        let s = w.input.read(cx).value().to_string();
        let (d, page, look, was) = (w.doc.clone(), w.page, w.look.clone(), w.was.clone());
        d.update(cx, |d, cx| { d.writing = false; cx.notify() });
        let done = match &w.kind {
            Kind::Block { index, old } => {
                let (index, old) = (*index, old.clone());
                let moved = w.by.0.hypot(w.by.1) > 0.3;
                if s == old.text && look == was && !moved && w.width.is_none() { return false }
                let style = Restyle {
                    size: ((look.size - was.size).abs() > 0.05).then_some(look.size), color: (look.color != was.color).then_some(look.color), family: (look.family != was.family).then_some(look.family.clone()),
                    bold: (look.bold != was.bold).then_some(look.bold), italic: (look.italic != was.italic).then_some(look.italic), align: (look.align != was.align).then_some(look.align),
                    shift: moved.then_some(w.by), width: w.width,
                };
                d.update(cx, |d, cx| d.apply(cx, move |e| {
                    let p = e.page_id(page)?;
                    let index = Doc::find_para(e, p, index, &old.text)?;
                    if s.trim().is_empty() { e.run("Elimina paragrafo", |tx| edit::delete(tx, p, index))?; return Ok(None) }
                    e.run("Modifica testo", |tx| edit::replace(tx, p, index, &s, &style)).map(Some)
                }, |_, r, cx| {
                    let Some(r) = r else { return };
                    let mut n = Vec::new();
                    if r.overlaps { n.push(t("Il testo nuovo copre ciò che segue: accorcialo, spostalo o riduci il corpo.", "The new text covers what follows: shorten it, move it or reduce the size.").to_string()) }
                    if r.shrunk > 0 { n.push(format!("{} {}%.", t("Corpo ridotto del", "Size reduced by"), r.shrunk)) }
                    if !r.substituted.is_empty() { n.push(format!("{} {}", t("Scritti con un font simile:", "Written with a similar font:"), r.substituted)) }
                    if r.loose_rules { n.push(t("Le sottolineature disegnate a parte non si sono spostate.", "Separately drawn underlines did not move.").into()) }
                    if !n.is_empty() { cx.emit(DocEvent::Toast(n.join(" "))) }
                }));
                true
            }
            Kind::New | Kind::Free if s.trim().is_empty() => false,
            Kind::New => {
                let mut rect = w.rect.shift(w.by.0, w.by.1);
                if let Some(x) = w.width { rect.r = rect.l + x }
                self.last_look = look.clone();
                d.update(cx, |d, cx| {
                    d.tool = Tool::Content;
                    d.apply(cx, move |e| {
                        let p = e.page_id(page)?;
                        let font = turbopdf_cos::font::Look { family: look.family, bold: look.bold, italic: look.italic, ..Default::default() };
                        e.run("Aggiungi testo", |tx| edit::insert(tx, p, rect, &s, &font, look.size, look.color, look.align))
                    }, |_, _, _| ())
                });
                true
            }
            Kind::Free => {
                let mut rect = w.rect.shift(w.by.0, w.by.1);
                if let Some(x) = w.width { rect.r = rect.l + x }
                // alto quanto il testo scritto
                let z = d.read(cx).zoom;
                let high = w.input.read(cx).text_bounds().map_or(0.0, |b| f32::from(b.size.height) / z) + 8.0;
                rect.b = rect.b.min(rect.t - high);
                let pen = Pen { color: look.color, ..d.read(cx).pen.clone() };
                let author = crate::engine::settings(cx).author.clone();
                d.update(cx, |d, cx| d.apply(cx, move |e| { let p = e.page_id(page)?; e.annotate(p, &Shape::FreeText { rect, size: look.size, family: look.family }, &pen, &s, &author) }, move |d, id, _| { d.selected = Some((page, id)); d.tool = Tool::Select }));
                true
            }
            Kind::Note { at } => {
                if s.trim().is_empty() { return false }
                let at = *at;
                d.update(cx, |d, cx| d.annotate(page, Shape::Note(at.0, at.1), s, cx));
                return true;
            }
            Kind::Comment { id, old } => {
                if s == *old { return false }
                let id = *id;
                d.update(cx, |d, cx| d.apply(cx, move |e| { let p = e.page_id(page)?; e.run("Modifica commento", |tx| turbopdf_cos::annot::set_contents(tx, p, id, &s)) }, |_, _, _| ()));
                return true;
            }
            Kind::Field { name, old } => {
                if s == *old { return false }
                let name = name.clone();
                d.update(cx, |d, cx| d.set_field(name, s, cx));
                true
            }
        };
        if done {
            // resta in vista finché la pagina nuova non è disegnata: niente lampo del testo di prima
            self.fading = Some(w);
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
                    if !d.read_with(cx, |d, _| d.busy > 0) { break }
                }
                cx.background_executor().timer(std::time::Duration::from_millis(180)).await;
                let _ = this.update(cx, |w, cx| { w.fading = None; cx.notify() });
            }).detach();
        }
        done
    }
    pub(crate) fn grip(&mut self, g: Grip, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(w) = &mut self.writing else { return };
        let z = w.doc.read(cx).zoom;
        let now = w.width.unwrap_or(w.rect.w());
        let (from, by, wide) = *w.from.get_or_insert((at, w.by, now));
        let (dx, dy) = (f32::from(at.x - from.x) / z, f32::from(at.y - from.y) / z);
        if g.wide { w.width = Some((wide + dx).max(w.look.size * 1.5)) } else { w.by = (by.0 + dx, by.1 - dy) }
        cx.notify();
    }
    pub(crate) fn grip_done(&mut self, cx: &mut Context<Self>) {
        if let Some(w) = &mut self.writing { w.from = None; cx.notify() }
    }

    /// Il riquadro in cui si scrive e la sua barra, nelle coordinate del documento `d`.
    pub(crate) fn writing_view(&self, d: &Entity<Doc>, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(w) = self.fading.as_ref().filter(|w| w.doc == *d) { out.extend(Self::sheet(w, false, cx)) }
        let Some(w) = self.writing.as_ref().filter(|w| w.doc == *d) else { return out };
        match &w.kind {
            Kind::Note { .. } | Kind::Comment { .. } => out.extend(self.card(w, window, cx)),
            k => {
                let bar = !matches!(k, Kind::Field { .. });
                out.extend(Self::sheet(w, true, cx));
                if bar { out.extend(self.format_bar(w, window, cx)) }
            }
        }
        out
    }
    /// Riquadro sulla finestra, senza origine del documento.
    fn place(w: &Writing, cx: &App) -> Option<Bounds<Pixels>> {
        let d = w.doc.read(cx);
        let mut r = w.rect.shift(w.by.0, w.by.1);
        if let Some(x) = w.width { r.r = r.l + x }
        let b = d.on_screen(w.page, &r)?;
        Some(Bounds::new(b.origin - d.origin(), b.size))
    }
    fn sheet(w: &Writing, live: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = Self::place(w, cx)?;
        let z = w.doc.read(cx).zoom;
        let accent = cx.theme().primary;
        let (family, leading, wide, level) = match &w.kind {
            Kind::Block { old, .. } => (shown(&w.look.family, old.serif, old.mono, cx), old.leading * w.look.size / old.size, w.width.unwrap_or(if old.lines == 1 { old.room } else { old.rect.w() * 1.03 }), old.level),
            _ => (shown(&w.look.family, false, false, cx), w.look.size * 1.25, w.width.unwrap_or(w.rect.w()), true),
        };
        let line = px((leading * z).max(6.0));
        // la prima riga cade dov'era: metà dell'interlinea sta sopra le lettere
        let top = match &w.kind { Kind::Block { old, .. } => { let h = old.rect.h() - (old.lines - 1) as f32 * old.leading; b.top() + px((h / 2.0 - leading / 2.0) * z) } _ => b.top() };
        let field = matches!(w.kind, Kind::Field { .. });
        let fixed = !level || field;
        let align = w.look.align;
        let body = div().relative().key_context("Write").w(px(wide * z)).when(field, |e| e.h(b.size.height)).min_h(line).bg(if live && w.paper.a < 0.1 { white().opacity(0.92) } else { w.paper })
            // la casella ha 4 pixel di margine ai lati: si tolgono, o il testo si sposterebbe appena lo si tocca
            .child(div().mx(px(-4.)).child(Textarea::new(&w.input).xsmall().appearance(false).bordered(false).text_size(px(w.look.size * z)).line_height(line).font_family(family).text_color(rgba(w.look.color))
                .when(w.look.bold, |e| e.font_weight(FontWeight::BOLD)).when(w.look.italic, |e| e.italic())
                .when(align == Align::Center, |e| e.text_center()).when(align == Align::Right, |e| e.text_right())
                .aria_label(t("Testo sulla pagina", "Text on the page"))))
            .when(live, |e| e.child(div().absolute().inset(px(-5.)).border_1().border_color(accent).rounded(px(3.))))
            .when(live && !fixed, |e| e
                .child(div().id("sposta-testo").absolute().top(px(-15.)).left_0().right_0().flex().justify_center().child(
                    div().id("presa").px_1p5().h(px(16.)).flex().items_center().rounded_full().bg(accent).cursor_grab().occlude().role(Role::Button).aria_label(t("Sposta il testo", "Move the text")).child(Icon::new(I::GripHorizontal).size(px(12.)).text_color(cx.theme().primary_foreground)).on_drag(Grip { wide: false }, |g, _, _, cx| { let g = *g; cx.new(|_| g) })))
                .child(div().id("allarga-testo").absolute().top_0().bottom_0().right(px(-10.)).w(px(10.)).flex().items_center().cursor_col_resize().occlude().role(Role::Button).aria_label(t("Larghezza del testo", "Text width")).child(div().w(px(10.)).h(px(22.)).rounded_full().bg(accent).border_2().border_color(white())).on_drag(Grip { wide: true }, |g, _, _, cx| { let g = *g; cx.new(|_| g) })));
        Some(div().absolute().left(b.left()).top(top).when(live, |e| e.block_mouse_except_scroll()).child(body).into_any_element())
    }
    fn format_bar(&self, w: &Writing, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = Self::place(w, cx)?;
        let (view, o) = { let d = w.doc.read(cx); (d.view(), d.origin()) };
        let (left, right, top, bottom) = (view.left() - o.x + px(8.), view.right() - o.x - px(8.), view.top() - o.y + px(8.), view.bottom() - o.y - px(8.));
        let wide = (rems(37.).to_pixels(window.rem_size())).min(right - left);
        let high = w.input.read(cx).text_bounds().map_or(b.size.height, |t| t.size.height);
        let x = b.left().min(right - wide).max(left);
        // sopra il testo; se non ci sta, sotto
        let y = if b.top() - px(68.) >= top { b.top() - px(68.) } else { (b.top() + high + px(18.)).min(bottom - px(48.)) };
        Some(div().absolute().left(x).top(y).child(self.format_tools(w, cx).rounded(px(12.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).shadow_lg().px_1p5().py_1().max_w(wide)).occlude().into_any_element())
    }
    /// Scelte d'aspetto per ciò che si scrive.
    fn format_tools(&self, w: &Writing, cx: &mut Context<Self>) -> Div {
        let l = &w.look;
        let free = matches!(w.kind, Kind::Free);
        let ws = cx.weak_entity();
        let known: Vec<String> = FAMILIES.iter().filter(|f| has(f, cx)).map(|f| f.to_string()).collect();
        let (now, orig) = (l.family.clone(), w.was.family.clone());
        let line = cx.theme().border;
        let sep = move || div().w(px(1.)).h(px(20.)).mx_0p5().bg(line);
        let id = |s: &str| SharedString::from(format!("testo-{s}"));
        let icon = |s: &str, i: I, tip: &'static str, on: bool| Button::new(id(s)).ghost().small().icon(Icon::new(i)).tooltip(tip).accessibility_label(tip).selected(on);
        let family = Button::new(id("carattere")).ghost().small().dropdown_caret(true).label(if now.is_empty() { t("Carattere", "Font").to_string() } else { now.clone() }).tooltip(t("Carattere", "Font")).max_w(rems(10.)).dropdown_menu(move |m, _, _| {
            let names = std::iter::once(orig.clone()).filter(|o| !o.is_empty() && !known.contains(o)).chain(known.iter().cloned());
            names.fold(m.scrollable(true).max_h(px(320.)), |m, f| {
                let (ws, pick, on) = (ws.clone(), f.clone(), f == now);
                m.item(PopupMenuItem::new(f).checked(on).on_click(move |_, _, cx| { let pick = pick.clone(); let _ = ws.update(cx, |w, cx| w.dress(|l| l.family = pick, cx)); }))
            })
        });
        let step = if l.size < 14.0 { 0.5 } else { 1.0 };
        let sizes = cx.weak_entity();
        let size = h_flex()
            .child(icon("meno", I::Minus, t("Più piccolo", "Smaller"), false).on_click(cx.listener(move |w, _, _, cx| w.dress(|l| l.size -= step, cx))))
            .child(Button::new(id("corpo")).ghost().small().label(format!("{:.1}", l.size).trim_end_matches(".0").replace('.', ",")).tooltip(t("Corpo", "Size")).dropdown_menu(move |m, _, _| [6, 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72].into_iter().fold(m.scrollable(true).max_h(px(320.)), |m, s| {
                let ws = sizes.clone();
                m.item(PopupMenuItem::new(s.to_string()).on_click(move |_, _, cx| { let _ = ws.update(cx, |w, cx| w.dress(|l| l.size = s as f32, cx)); }))
            })))
            .child(icon("piu", I::Plus, t("Più grande", "Larger"), false).on_click(cx.listener(move |w, _, _, cx| w.dress(|l| l.size += step, cx))));
        let align = |s: &'static str, a: Align, i: I, tip: &'static str, cx: &mut Context<Self>| icon(s, i, tip, l.align == a).on_click(cx.listener(move |w, _, _, cx| w.dress(|l| l.align = a, cx)));
        let mut e = h_flex().flex_wrap().gap_0p5().items_center().child(family).child(sep()).child(size).child(sep());
        if !free {
            e = e.child(icon("grassetto", I::Bold, t("Grassetto (Ctrl+B)", "Bold (Ctrl+B)"), l.bold).on_click(cx.listener(|w, _, _, cx| w.dress(|l| l.bold = !l.bold, cx))))
                .child(icon("corsivo", I::Italic, t("Corsivo (Ctrl+I)", "Italic (Ctrl+I)"), l.italic).on_click(cx.listener(|w, _, _, cx| w.dress(|l| l.italic = !l.italic, cx)))).child(sep());
        }
        e = e.child(ColorPicker::new(&w.colour).small().accessibility_label(t("Colore del testo", "Text colour"))).child(sep());
        if !free {
            e = e.child(align("sinistra", Align::Left, I::TextAlignStart, t("A sinistra", "Left"), cx)).child(align("centro", Align::Center, I::TextAlignCenter, t("Al centro", "Centre"), cx)).child(align("destra", Align::Right, I::TextAlignEnd, t("A destra", "Right"), cx))
                .when(matches!(w.kind, Kind::Block { .. }), |e| e.child(align("pieno", Align::Justify, I::TextAlignJustify, t("Giustificato", "Justified"), cx))).child(sep());
        }
        let gone = matches!(w.kind, Kind::Block { .. });
        e.when(gone, |e| e.child(icon("elimina", I::Trash, t("Elimina il paragrafo", "Delete the paragraph"), false).on_click(cx.listener(|w, _, window, cx| {
            if let Some(x) = &w.writing { x.input.clone().update(cx, |s, cx| s.set_value("", window, cx)) }
            w.commit_field(cx); w.refocus(window, cx);
        }))))
            .child(icon("lascia", I::X, t("Lascia com'era", "Leave as it was"), false).on_click(cx.listener(|w, _, window, cx| w.drop_writing(window, cx))))
            .child(Button::new(id("fatto")).primary().small().icon(Icon::new(I::Check)).tooltip(t("Conferma (Esc)", "Done (Esc)")).accessibility_label(t("Conferma", "Done")).on_click(cx.listener(|w, _, window, cx| { w.commit_field(cx); w.refocus(window, cx) })))
    }
    /// Nel pannello delle proprietà, mentre si scrive: come ci si muove. Le scelte d'aspetto stanno accanto al testo.
    pub(crate) fn writing_panel(&self, cx: &mut Context<Self>) -> Option<Vec<AnyElement>> {
        self.writing.as_ref().filter(|w| matches!(w.kind, Kind::Block { .. } | Kind::New | Kind::Free))?;
        let line = |i: I, a: &'static str, b: &'static str, cx: &App| h_flex().gap_2().items_start().text_sm().child(Icon::new(i).small().text_color(cx.theme().primary)).child(v_flex().flex_1().min_w_0().child(a).child(div().text_xs().text_color(cx.theme().muted_foreground).child(b))).into_any_element();
        Some(vec![
            caption(t("Stai scrivendo sulla pagina", "You are typing on the page"), cx).into_any_element(),
            line(I::GripHorizontal, t("Sposta", "Move"), t("Trascina la presa sopra il testo", "Drag the grip above the text"), cx),
            line(I::MoveHorizontal, t("Allarga", "Widen"), t("Trascina la presa a destra", "Drag the grip on the right"), cx),
            line(I::Bold, t("Aspetto", "Look"), "Ctrl+B, Ctrl+I", cx),
            line(I::Check, t("Conferma", "Done"), t("Esc, Ctrl+Invio o un clic fuori", "Esc, Ctrl+Enter or a click outside"), cx),
        ])
    }
    fn card(&self, w: &Writing, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = Self::place(w, cx)?;
        let (view, o) = { let d = w.doc.read(cx); (d.view(), d.origin()) };
        let (wide, high) = (rems(17.).to_pixels(window.rem_size()), rems(11.).to_pixels(window.rem_size()));
        let x = (b.right() + px(12.)).min(view.right() - o.x - wide - px(8.)).max(view.left() - o.x + px(8.));
        let y = b.top().min(view.bottom() - o.y - high - px(8.)).max(view.top() - o.y + px(8.));
        let old = matches!(w.kind, Kind::Comment { .. });
        let author = crate::engine::settings(cx).author.clone();
        Some(div().absolute().left(x).top(y).occlude().child(v_flex().key_context("Write").w(wide).p_2p5().gap_2().rounded(px(14.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).shadow_lg()
            .child(h_flex().gap_2().child(Icon::new(I::MessageSquare).small().text_color(cx.theme().primary)).child(div().flex_1().min_w_0().truncate().text_sm().font_weight(FontWeight::SEMIBOLD).child(if author.is_empty() { t("Nota", "Note").to_string() } else { author }))
                .when(old, |h| h.child(Button::new("nota-elimina").ghost().xsmall().icon(Icon::new(I::Trash)).tooltip(t("Elimina il commento", "Delete the comment")).accessibility_label(t("Elimina il commento", "Delete the comment")).on_click(cx.listener(|w, _, window, cx| {
                    if let Some(Writing { doc, page, kind: Kind::Comment { id, .. }, .. }) = &w.writing { let (d, at) = (doc.clone(), (*page, *id)); d.update(cx, |d, cx| { d.selected = Some(at); d.delete_selected(cx) }) }
                    w.drop_writing(window, cx);
                })))))
            .child(div().max_h(px(220.)).child(Textarea::new(&w.input).appearance(false).bordered(false).p_0().text_sm().min_h(rems(4.)).max_h(px(220.)).aria_label(t("Testo del commento", "Comment text"))))
            .child(h_flex().justify_end().gap_1().child(Button::new("nota-lascia").ghost().small().label(t("Annulla", "Cancel")).on_click(cx.listener(|w, _, window, cx| w.drop_writing(window, cx)))).child(Button::new("nota-fatto").primary().small().label(t("Fatto", "Done")).on_click(cx.listener(|w, _, window, cx| { w.commit_field(cx); w.refocus(window, cx) })))))
            .into_any_element())
    }

    /// Barretta accanto a ciò che si è scelto: le azioni più probabili a portata di puntatore.
    pub(crate) fn quick_bar(&self, d: &Entity<Doc>, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.writing.is_some() || self.typing.is_some() { return None }
        let (text, note, mark, view, o, pen) = { let d = d.read(cx); (d.selection_box(), d.selected_box(), d.marked_box(), d.view(), d.origin(), d.pen.color) };
        let b = mark.or(text).or(note)?;
        let mut e = h_flex().gap_0p5().items_center().px_1().py_0p5().rounded(px(12.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).shadow_lg();
        let act = |id: &'static str, c: Cmd, i: I, tip: &'static str, cx: &mut Context<Self>| Button::new(id).ghost().small().icon(Icon::new(i)).tooltip(tip).accessibility_label(tip).on_click(cx.listener(move |w, _, window, cx| {
            // sul testo scelto lo strumento agisce una volta, poi si torna a scegliere
            w.run(c, window, cx);
            if matches!(c, Cmd::Tool(k) if k.marks_text()) && let Some(d) = w.doc() { d.update(cx, |d, cx| { d.tool = Tool::Select; cx.notify() }) }
            if !matches!(c, Cmd::Find | Cmd::Assistant) { w.refocus(window, cx) }
        }));
        let wide = if mark.is_some() {
            let label = t("Togli il segno", "Remove mark");
            e = e.child(act("segno-togli", Cmd::Delete, I::X, t("Togli il segno (Canc): il testo non sarà censurato", "Remove the mark (Del): the text will not be redacted"), cx).label(label));
            9.0
        } else if text.is_some() {
            e = e.child(act("sel-evidenzia", Cmd::Tool(Tool::Highlight), I::Highlighter, t("Evidenzia", "Highlight"), cx)).child(act("sel-sottolinea", Cmd::Tool(Tool::Underline), I::Underline, t("Sottolinea", "Underline"), cx)).child(act("sel-barra", Cmd::Tool(Tool::Strike), I::Strikethrough, t("Barra", "Strike through"), cx))
                .child(act("sel-copia", Cmd::Copy, I::Copy, t("Copia (Ctrl+C)", "Copy (Ctrl+C)"), cx)).child(act("sel-cerca", Cmd::Find, I::Search, t("Cerca nel documento", "Find in document"), cx)).child(act("sel-censura", Cmd::Tool(Tool::RedactText), I::SquareDashed, t("Segna da censurare", "Mark for redaction"), cx)).child(act("sel-chiedi", Cmd::Assistant, I::Sparkles, t("Chiedi all'assistente", "Ask the assistant"), cx));
            15.5
        } else {
            let ring = cx.theme().foreground;
            for (i, (c, name)) in crate::inspect::COLORS.into_iter().enumerate().take(6) {
                let d = d.clone();
                e = e.child(press(("tinta", i), t(name.0, name.1), Some(pen == c), ring, cx).size(rems(1.5)).rounded_full().p(px(1.)).child(div().size_full().rounded_full().bg(rgba(c))).on_click(move |_, _, cx| d.update(cx, |d, cx| { d.pen.color = c; d.restyle_selected(cx); cx.emit(DocEvent::Changed) })));
            }
            let (a, at) = (d.clone(), d.read(cx).selected?);
            e = e.child(Button::new("com-scrivi").ghost().small().icon(Icon::new(I::SquarePen)).tooltip(t("Scrivi", "Write")).accessibility_label(t("Scrivi", "Write")).on_click(move |_, _, cx| a.update(cx, |d, cx| d.edit_comment(at.0, at.1, cx))))
                .child(act("com-elimina", Cmd::Delete, I::Trash, t("Elimina (Canc)", "Delete (Del)"), cx));
            14.5
        };
        let wide = rems(wide).to_pixels(window.rem_size());
        let x = (b.center().x - o.x - wide / 2.0).min(view.right() - o.x - wide - px(8.)).max(view.left() - o.x + px(8.));
        let up = b.top() - o.y - px(48.);
        let y = if up > view.top() - o.y + px(4.) { up } else { (b.bottom() - o.y + px(10.)).min(view.bottom() - o.y - px(56.)) };
        Some(div().absolute().left(x).top(y).occlude().child(e).into_any_element())
    }
}
