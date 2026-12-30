//! La tavola: da due a quattro documenti in vista insieme, anche viste diverse dello stesso.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::board::{self, Form, Side, Zone};
use turbopdf_core::session;

use crate::commands::Cmd;
use crate::doc::{Doc, Fit, Load};
use crate::i18n::t;
use crate::shell::entry;
use crate::tabs::TabDrag;
use crate::ui::press;
use crate::workspace::Workspace;

/// Resta legata alle sue schede: con un'altra davanti si nasconde, e poi torna.
pub struct Board {
    pub panes: Vec<Entity<Doc>>,
    pub form: Form,
    pub sizes: Vec<f32>,
    pub scroll: bool,
    pub zoom: bool,
    /// Altezza e ingrandimento di ognuna, per spostare le altre quanto quella che si muove.
    seen: Vec<(f32, f32)>,
    _subs: Vec<Subscription>,
}
/// Bordo fra due aree.
#[derive(Clone, Copy)]
struct Border(usize);
impl Render for Border {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div() }
}

impl Workspace {
    /// La tavola, se è in vista.
    /// La forma scelta, o quella che ci sta: due colonne strette diventano righe.
    pub(crate) fn form_now(&self, b: &Board) -> Form { turbopdf_core::adapt::form(self.plan().page, b.form, b.panes.len()) }
    pub(crate) fn board(&self) -> Option<&Board> {
        let d = self.front()?;
        self.table.as_ref().filter(|b| b.panes.contains(d) && self.grid.is_none() && !self.home && !self.presenting)
    }
    pub(crate) fn set_board(&mut self, panes: Vec<Entity<Doc>>, form: Form, sizes: Vec<f32>, cx: &mut Context<Self>) {
        cx.notify();
        if panes.len() < 2 { self.table = None; return }
        for d in &panes { self.rouse(d, true, cx) }
        let (scroll, zoom) = self.table.as_ref().map_or((false, false), |b| (b.scroll, b.zoom));
        let seen = panes.iter().map(|d| d.read(cx).height_at()).collect();
        let _subs = panes.iter().map(|d| cx.observe(d, Self::follow)).collect();
        self.table = Some(Board { panes, form, sizes, scroll, zoom, seen, _subs });
    }
    /// Una si è mossa: le altre la seguono della stessa distanza, o nella stessa proporzione.
    fn follow(&mut self, d: Entity<Doc>, cx: &mut Context<Self>) {
        let shown = self.board().is_some();
        let Some(b) = &mut self.table else { return };
        let Some(i) = b.panes.iter().position(|x| *x == d) else { return };
        let (now, free) = { let d = d.read(cx); (d.height_at(), d.fit == Fit::Free) };
        let was = std::mem::replace(&mut b.seen[i], now);
        if !shown || !d.read(cx).ready() || was.1 <= 0.0 { return }
        let zoomed = now.1 != was.1;
        // adattarsi alla finestra cambia l'ingrandimento, ma non l'ha scelto nessuno
        let (grow, move_by) = if zoomed { ((b.zoom && free).then(|| now.1 / was.1), 0.0) } else { (None, if b.scroll { now.0 - was.0 } else { 0.0 }) };
        if grow.is_none() && move_by.abs() < 0.01 { return }
        for k in (0..b.panes.len()).filter(|k| *k != i) {
            b.panes[k].update(cx, |o, cx| if o.ready() {
                let z = o.zoom;
                if let Some(g) = grow { o.set_zoom(z * g, None, cx) } else { o.scroll_by(0.0, move_by * z, cx) }
            });
            b.seen[k] = b.panes[k].read(cx).height_at();
        }
    }
    /// L'ultima scheda guardata che non è fra queste.
    pub(crate) fn last_other(&self, not: &[Entity<Doc>]) -> Option<Entity<Doc>> {
        let fine = |d: &&Entity<Doc>| !not.contains(d);
        self.visited.iter().rev().find_map(|x| self.docs.iter().filter(fine).find(|d| d.entity_id() == *x)).or_else(|| self.docs.iter().find(fine)).cloned()
    }
    /// Divide lo spazio in `n` aree. Le riempie con le schede guardate per ultime; se non bastano, con altre viste di quella in uso.
    pub(crate) fn areas(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.front().cloned() else { return };
        self.home = false;
        if self.grid.is_some() { self.set_mode(crate::tools::Mode::Read, cx) }
        let (mut panes, form) = self.board().map_or((vec![d.clone()], Form::Columns), |b| (b.panes.clone(), b.form));
        if panes.len() > n {
            panes.retain(|x| *x == d || { let k = x.entity_id(); self.visited.iter().rev().take(n).any(|v| *v == k) });
            while panes.len() > n { let i = panes.iter().rposition(|x| *x != d).unwrap_or(0); panes.remove(i); }
        }
        while panes.len() < n {
            let more = match self.last_other(&panes) { Some(o) => o, None => self.twin(&d, window, cx) };
            panes.push(more);
        }
        let form = if n > 2 && form != Form::Rows { Form::Grid } else { form };
        self.set_board(panes, form, Vec::new(), cx);
        if let Some(i) = self.index(&d) { self.activate(i, window, cx) }
    }
    pub(crate) fn reshape(&mut self, f: impl FnOnce(&mut Board), window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.board().is_some();
        match &mut self.table { Some(b) if shown => { f(b); cx.notify() } _ => self.say(t("Prima dividi lo spazio in più aree.", "Split the space into areas first."), window, cx) }
    }
    /// Toglie una scheda dalla tavola, senza chiuderla.
    pub(crate) fn take_off(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) {
        let Some(b) = &self.table else { return };
        let panes: Vec<_> = b.panes.iter().filter(|x| *x != d).cloned().collect();
        if panes.len() != b.panes.len() { let f = b.form; self.set_board(panes, f, Vec::new(), cx) }
    }
    /// Una scheda lasciata sulla pagina.
    pub(crate) fn drop_on(&mut self, d: Entity<Doc>, z: Zone, window: &mut Window, cx: &mut Context<Self>) {
        let (mut panes, mut form, mut sizes) = match self.board() { Some(b) => (b.panes.clone(), b.form, b.sizes.clone()), None => (self.front().cloned().into_iter().collect(), Form::Columns, Vec::new()) };
        match z {
            Zone::Over(k) if k < panes.len() => if let Some(j) = panes.iter().position(|x| *x == d) { panes.swap(j, k) } else { panes[k] = d.clone() },
            Zone::Over(_) => return,
            Zone::Beside(side) => {
                panes.retain(|x| *x != d);
                if panes.is_empty() { match self.last_other(std::slice::from_ref(&d)) { Some(o) => panes.push(o), None => return } }
                form = board::grown(form, panes.len(), side);
                if matches!(side, Side::Left | Side::Top) { panes.insert(0, d.clone()) } else { panes.push(d.clone()) }
                sizes.clear();
            }
        }
        self.set_board(panes, form, sizes, cx);
        if let Some(i) = self.index(&d) { self.activate(i, window, cx) }
    }
    pub(crate) fn board_of(&self) -> Option<session::Board> {
        let b = self.table.as_ref()?;
        Some(session::Board { tabs: b.panes.iter().map(|d| self.index(d)).collect::<Option<_>>()?, form: b.form, sizes: b.sizes.clone(), scroll: b.scroll, zoom: b.zoom })
    }
    /// Prima di mettere in ordine le schede: i numeri sono quelli del file.
    pub(crate) fn restore_board(&mut self, b: session::Board, cx: &mut Context<Self>) {
        let mut panes: Vec<Entity<Doc>> = Vec::new();
        for d in b.tabs.iter().filter_map(|i| self.docs.get(*i)) { if !panes.contains(d) && panes.len() < board::MAX { panes.push(d.clone()) } }
        self.set_board(panes, b.form, b.sizes, cx);
        if let Some(x) = &mut self.table { (x.scroll, x.zoom) = (b.scroll, b.zoom) }
    }

    /// Dove cadrebbe la scheda che si trascina.
    pub(crate) fn carrying_over(&mut self, e: &DragMoveEvent<TabDrag>, cx: &mut Context<Self>) {
        let (p, b) = (e.event.position, e.bounds);
        let zone = (self.docs.len() > 1 && b.contains(&p)).then(|| {
            let at = ((p.x - b.left()) / b.size.width, (p.y - b.top()) / b.size.height);
            match self.board() { Some(b) => board::zone(self.form_now(b), b.panes.len(), &b.sizes, at), None => board::zone(Form::Columns, 1, &[], at) }
        });
        if let Some(c) = &mut self.carry { c.zone = zone }
        cx.notify();
    }
    pub(crate) fn drop_hint(&self, cx: &App) -> Option<Div> {
        let (_, [x, y, w, h]) = self.carry.as_ref()?.zone?;
        let c = cx.theme().primary;
        Some(div().absolute().left(relative(x)).top(relative(y)).w(relative(w)).h(relative(h)).bg(c.opacity(0.18)).border_2().border_color(c).rounded(px(10.)))
    }

    /// Le aree. `front` è il documento attivo già pronto, con ciò che si sta scrivendo.
    pub(crate) fn board_view(&self, front: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let Some(b) = self.board() else { return front };
        let (n, form, sizes) = (b.panes.len(), self.form_now(b), b.sizes.clone());
        let (frames, cuts) = board::frames(form, n, &sizes);
        let names = self.named(&b.panes, cx);
        let (accent, border, muted, bar) = (cx.theme().primary, cx.theme().border, cx.theme().muted_foreground, cx.theme().popover);
        let active = self.front().cloned();
        let panes = b.panes.clone();
        let mut front = Some(front);
        let mut all: Vec<AnyElement> = Vec::new();
        for (k, ((d, name), [x, y, w, h])) in panes.iter().zip(names).zip(frames).enumerate() {
            let on = active.as_ref() == Some(d);
            let (pick, off) = (d.clone(), d.clone());
            let head = h_flex().h(rems(2.1)).flex_shrink_0().px_1().gap_1().bg(bar).border_b_2().border_color(if on { accent } else { border })
                .child(press(("meta", k), name.clone(), Some(on), accent, cx).flex_1().min_w_0().px_1p5().rounded(px(7.)).text_sm().truncate().when(on, |e| e.font_weight(FontWeight::SEMIBOLD)).when(!on, |e| e.text_color(muted)).child(name)
                    .on_click(cx.listener(move |w, _, window, cx| if let Some(i) = w.index(&pick) { w.activate(i, window, cx) })))
                .when(k == 0, |h| h.children(self.board_buttons(cx)))
                .child(Button::new(("meta-via", k)).ghost().xsmall().icon(Icon::new(I::X)).accessibility_label(t("Togli dall'area", "Remove from the area")).tooltip(t("Togli dall'area: la scheda resta aperta", "Remove from the area: the tab stays open")).on_click(cx.listener(move |w, _, _, cx| w.take_off(&off, cx))));
            let page = if on { front.take().unwrap_or_else(|| div().into_any_element()) } else if !d.read(cx).ready() { self.waiting_page(d, cx) } else {
                let (menu, who) = (cx.weak_entity(), d.clone());
                // il clic la rende attiva, e poi agisce già lì
                use gpui_kit::component::menu::ContextMenuExt as _;
                div().size_full().child(d.clone()).capture_any_mouse_down(cx.listener(move |w, _, window, cx| if let Some(i) = w.index(&who) { w.activate(i, window, cx) }))
                    .id(("altra-area", k)).context_menu(move |m, _, cx| Self::page_menu(&menu, m, cx)).into_any_element()
            };
            all.push(v_flex().absolute().left(relative(x)).top(relative(y)).w(relative(w)).h(relative(h)).min_w_0().min_h_0().overflow_hidden().border_r_1().border_b_1().border_color(border).child(head).child(div().relative().flex_1().min_h_0().w_full().child(page)).into_any_element());
        }
        let set = move |w: &mut Self, k: usize, to: f32, cx: &mut Context<Self>| { if let Some(b) = &mut w.table { b.sizes = board::drag(form, b.panes.len(), &b.sizes, k, to) } cx.notify() };
        for (k, c) in cuts.into_iter().enumerate() {
            let at = if c.upright { c.at.0 } else { c.at.1 };
            all.push(div().id(("bordo-area", k)).role(Role::Splitter).aria_label(t("Bordo fra le aree", "Border between areas")).tab_index(0).absolute().left(relative(c.at.0)).top(relative(c.at.1)).occlude()
                .map(|e| if c.upright { e.h(relative(c.long)).w(px(7.)).ml(px(-4.)).cursor_col_resize() } else { e.w(relative(c.long)).h(px(7.)).mt(px(-4.)).cursor_row_resize() })
                .hover(move |s| s.bg(accent.opacity(0.4))).focus_visible(move |s| s.bg(accent.opacity(0.6)))
                .on_drag(Border(k), |b, _, _, cx| { let b = *b; cx.new(|_| b) })
                .on_click(cx.listener(|w, e: &ClickEvent, _, cx| if e.click_count() == 2 { if let Some(b) = &mut w.table { b.sizes.clear() } cx.notify() }))
                .on_key_down(cx.listener(move |w, e: &KeyDownEvent, _, cx| {
                    let by = match e.keystroke.key.as_str() { "left" | "up" => -0.03, "right" | "down" => 0.03, _ => return };
                    set(w, k, at + by, cx);
                    cx.stop_propagation();
                })).into_any_element());
        }
        div().relative().size_full().overflow_hidden().on_drag_move(cx.listener(move |w, e: &DragMoveEvent<Border>, _, cx| {
            let (k, p, b) = (e.drag(cx).0, e.event.position, e.bounds);
            let up = w.table.as_ref().is_some_and(|b| board::frames(form, b.panes.len(), &b.sizes).1.get(k).is_some_and(|c| c.upright));
            set(w, k, if up { (p.x - b.left()) / b.size.width } else { (p.y - b.top()) / b.size.height }, cx)
        })).children(all).into_any_element()
    }
    fn board_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(b) = self.board() else { return Vec::new() };
        let (scroll, zoom, ws) = (b.scroll, b.zoom, cx.entity());
        let one = |id: &'static str, icon: I, tip: &'static str, on: bool, c: Cmd, cx: &mut Context<Self>| Button::new(id).ghost().xsmall().icon(Icon::new(icon)).accessibility_label(tip).tooltip(tip).selected(on).on_click(cx.listener(move |w, _, window, cx| w.run(c, window, cx))).into_any_element();
        vec![
            one("meta-scorri", I::Link2, t("Scorrono insieme", "Scroll together"), scroll, Cmd::LinkScroll, cx),
            one("meta-zoom", I::ZoomIn, t("Si ingrandiscono insieme", "Zoom together"), zoom, Cmd::LinkZoom, cx),
            Button::new("meta-forma").ghost().xsmall().icon(Icon::new(I::LayoutGrid)).accessibility_label(t("Disposizione delle aree", "Area layout")).tooltip(t("Disposizione delle aree", "Area layout"))
                .dropdown_menu(move |m, _, cx| [Cmd::Shape(Form::Columns), Cmd::Shape(Form::Rows), Cmd::Shape(Form::Grid), Cmd::Areas(2), Cmd::Areas(3), Cmd::Areas(4), Cmd::Beside].into_iter().fold(m, |m, c| m.item(entry(&ws, c, None, cx)))).into_any_element(),
        ]
    }
    /// Una scheda che non ha ancora pagine: si apre, chiede la password, o dice perché non si apre.
    pub(crate) fn waiting_page(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let (name, load) = { let d = d.read(cx); (d.label(), d.load.clone()) };
        let (muted, again, shut) = (cx.theme().muted_foreground, d.clone(), d.clone());
        let retry = |label: &'static str, cx: &mut Context<Self>| Button::new("riprova").primary().label(label).on_click(cx.listener(move |w, _, window, cx| w.retry(&again, window, cx)));
        let body = v_flex().gap_3().items_center().max_w(rems(30.)).p_4();
        let body = match load {
            Load::Failed(why) => body.child(Icon::new(I::CircleAlert).size(rems(2.)).text_color(cx.theme().danger)).child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{name} {}", t("non si apre", "does not open")))).child(div().text_sm().text_color(muted).child(why))
                .child(h_flex().gap_2().child(retry(t("Riprova", "Try again"), cx)).child(Button::new("chiudi-guasta").outline().label(t("Chiudi la scheda", "Close the tab")).on_click(cx.listener(move |w, _, window, cx| if let Some(i) = w.index(&shut) { w.close_tab(i, window, cx) })))),
            Load::Locked => body.child(Icon::new(I::Lock).size(rems(2.)).text_color(muted)).child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{name} {}", t("è protetto", "is protected")))).child(retry(t("Inserisci la password", "Enter the password"), cx)),
            _ => body.child(Spinner::new()).child(div().text_sm().text_color(muted).child(format!("{} {name}…", t("Apro", "Opening")))),
        };
        div().size_full().flex().items_center().justify_center().child(body).into_any_element()
    }
}
