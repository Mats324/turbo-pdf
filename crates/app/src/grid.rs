//! Griglia delle pagine: scegli, trascina, ruota, elimina.
use std::collections::BTreeSet;
use std::ops::Range;

use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_cos::pages;

use crate::doc::Doc;
use crate::i18n::t;

const CELL: f32 = 176.0;

/// Azioni sulle pagine scelte nella griglia, oppure sulla pagina che si legge.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PageAct {
    Left,
    Right,
    Duplicate,
    Delete,
    Extract,
    Insert,
    Blank,
    /// Spostare le pagine senza trascinare.
    Earlier,
    Later,
}
impl PageAct {
    pub const ALL: [Self; 9] = [Self::Left, Self::Right, Self::Earlier, Self::Later, Self::Duplicate, Self::Delete, Self::Extract, Self::Insert, Self::Blank];
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => t("Ruota le pagine a sinistra", "Rotate pages left"),
            Self::Right => t("Ruota le pagine a destra", "Rotate pages right"),
            Self::Duplicate => t("Duplica le pagine", "Duplicate pages"),
            Self::Delete => t("Elimina le pagine", "Delete pages"),
            Self::Extract => t("Estrai le pagine in un nuovo PDF…", "Extract pages to a new PDF…"),
            Self::Insert => t("Inserisci un file dopo la pagina…", "Insert a file after the page…"),
            Self::Blank => t("Inserisci una pagina vuota", "Insert a blank page"),
            Self::Earlier => t("Sposta le pagine indietro di una", "Move pages one place back"),
            Self::Later => t("Sposta le pagine avanti di una", "Move pages one place forward"),
        }
    }
    pub fn icon(self) -> I {
        match self {
            Self::Left => I::RotateCcw,
            Self::Right => I::RotateCw,
            Self::Duplicate => I::Copy,
            Self::Delete => I::Trash,
            Self::Extract => I::FileOutput,
            Self::Insert => I::FileInput,
            Self::Blank => I::FilePlus,
            Self::Earlier => I::ArrowLeft,
            Self::Later => I::ArrowRight,
        }
    }
}

#[derive(Clone)]
struct Dragged(Vec<usize>);

struct Ghost(usize);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().px_3().py_1().rounded(px(8.)).bg(cx.theme().primary).text_color(cx.theme().primary_foreground).child(format!("{} {}", self.0, if self.0 == 1 { t("pagina", "page") } else { t("pagine", "pages") }))
    }
}

pub struct Grid {
    pub doc: Entity<Doc>,
    pub chosen: BTreeSet<usize>,
    last: usize,
    width: Pixels,
    scroll: UniformListScrollHandle,
    _sub: Subscription,
}

/// La scelta è cambiata: il pannello delle proprietà la mostra.
pub struct Picked;
impl EventEmitter<Picked> for Grid {}

impl Grid {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&doc, |g, d, cx| {
            let n = d.read(cx).pages.len();
            g.chosen.retain(|p| *p < n);
            cx.notify();
        });
        Self { doc, chosen: BTreeSet::new(), last: 0, width: px(900.), scroll: UniformListScrollHandle::new(), _sub: sub }
    }
    fn pick(&mut self, i: usize, m: Modifiers, cx: &mut Context<Self>) {
        if m.shift {
            self.chosen.extend(self.last.min(i)..=self.last.max(i));
        } else if m.control {
            if !self.chosen.remove(&i) {
                self.chosen.insert(i);
            }
            self.last = i;
        } else {
            self.chosen = [i].into();
            self.last = i;
        }
        cx.emit(Picked);
        cx.notify();
    }
    fn drop_at(&mut self, from: &[usize], to: usize, cx: &mut Context<Self>) {
        let l = from.to_vec();
        let start = to - l.iter().filter(|p| **p < to).count();
        self.chosen = (start..start + l.len()).collect();
        self.doc.update(cx, |d, cx| d.apply(cx, move |e| e.run("Sposta pagine", |tx| pages::relocate(tx, &l, to)), |_, _, _| ()));
    }
}

impl Render for Grid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cols = ((f32::from(self.width) - 24.0) / CELL).floor().max(1.0) as usize;
        let n = self.doc.read(cx).pages.len();
        let this = cx.entity();
        let (me, sized) = (this.clone(), this.clone());
        let chosen = self.chosen.len();
        v_flex().size_full()
            .child(h_flex().px_3().h(rems(2.4)).gap_2().text_sm().text_color(cx.theme().muted_foreground)
                .child(div().flex_1().min_w_0().truncate().child(if chosen == 0 { t("Trascina per spostare. Ctrl o Maiusc per sceglierne più d'una.", "Drag to move. Ctrl or Shift to choose several.").to_string() } else { format!("{chosen} {}", if chosen == 1 { t("pagina scelta", "page selected") } else { t("pagine scelte", "pages selected") }) }))
                .child(Button::new("tutte").ghost().small().icon(Icon::new(I::ListChecks)).label(t("Scegli tutte", "Select all")).on_click(cx.listener(|g, _, _, cx| { g.chosen = (0..g.doc.read(cx).pages.len()).collect(); cx.emit(Picked); cx.notify(); }))))
            .child(div().relative().flex_1().min_h_0()
                .child(canvas(move |b, _, cx| sized.update(cx, |g, cx| if g.width != b.size.width { g.width = b.size.width; cx.notify(); }), |_, _, _, _| ()).absolute().size_full())
                .child(uniform_list("griglia", n.div_ceil(cols), move |r: Range<usize>, _, cx| {
                    let (doc, chosen) = { let g = me.read(cx); (g.doc.clone(), g.chosen.clone()) };
                    let range = r.start * cols..(r.end * cols).min(n);
                    if doc.read(cx).thumbs != range {
                        let (doc, range) = (doc.clone(), range.clone());
                        cx.defer(move |cx| doc.update(cx, |d, cx| { d.thumbs = range; d.request_thumbs(); cx.notify(); }));
                    }
                    let (accent, border, muted) = (cx.theme().primary, cx.theme().border, cx.theme().muted_foreground);
                    r.map(|row| h_flex().h(px(CELL + 34.)).px_3().children((row * cols..((row + 1) * cols).min(n)).map(|i| {
                        let d = doc.read(cx);
                        let s = d.pages[i].size;
                        let k = (CELL - 26.0) / s.0.max(s.1);
                        let (img, on) = (d.thumb(i), chosen.contains(&i));
                        let what = Dragged(if on { chosen.iter().copied().collect() } else { vec![i] });
                        let (click, drop) = (me.clone(), me.clone());
                        v_flex().id(("cella", i)).w(px(CELL)).h_full().items_center().justify_center().gap_1().cursor_pointer()
                            .border_l_2().border_color(transparent_black())
                            .drag_over::<Dragged>(move |s, _, _, _| s.border_color(accent))
                            .child(div().w(px(s.0 * k)).h(px(s.1 * k)).bg(white()).border_2().border_color(if on { accent } else { border }).when_some(img, |e, im| e.child(gpui_kit::img(im).size_full())))
                            .child(div().px_2().rounded(px(6.)).text_xs().when(on, |e| e.bg(accent).text_color(cx.theme().primary_foreground)).when(!on, |e| e.text_color(muted)).child(format!("{}", i + 1)))
                            .on_click(move |e, _, cx| { let m = e.modifiers(); click.update(cx, |g, cx| g.pick(i, m, cx)) })
                            .on_drag(what, |w, _, _, cx| cx.new(|_| Ghost(w.0.len())))
                            .on_drop(move |w: &Dragged, _, cx| { let l = w.0.clone(); drop.update(cx, |g, cx| g.drop_at(&l, i, cx)) })
                    }))).collect::<Vec<_>>()
                }).track_scroll(&self.scroll).size_full()))
    }
}
