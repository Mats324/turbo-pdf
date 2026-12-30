//! Pannelli ai lati, in basso o staccati: disegno, trascinamento, scomparsa.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::adapt::{self, Need, Plan, Side, Want};
use turbopdf_core::dock::{self, Edge, Panel, Place, Target};

use crate::doc::Doc;
use crate::i18n::t;
use crate::shell::{BOTTOM, LEFT, PAD, RIGHT};
use crate::tabs::Ghost;
use crate::ui::{heading, press};
use crate::workspace::Workspace;

#[derive(Clone, Copy)]
pub struct PanelDrag(pub Panel);
/// Un gruppo staccato che si sposta o si allarga.
#[derive(Clone, Copy)]
struct Slide { which: usize, size: bool }
impl Render for Slide {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div() }
}

pub fn name(p: Panel) -> &'static str {
    match p {
        Panel::Pages => t("Miniature", "Thumbnails"),
        Panel::Outline => t("Indice", "Outline"),
        Panel::Search => t("Cerca", "Find"),
        Panel::Extras => t("Allegati e livelli", "Attachments and layers"),
        Panel::Properties => t("Proprietà", "Properties"),
        Panel::Assistant => t("Assistente", "Assistant"),
    }
}
/// Il fondo di un pannello di lato che si trascina: ne decide l'altezza.
#[derive(Clone, Copy)]
struct Deep(Edge);
impl Render for Deep {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div() }
}
/// L'altezza più piccola che si può scegliere per un pannello di lato.
const LOW: f32 = 160.0;

fn icon(p: Panel) -> I {
    match p { Panel::Pages => I::GalleryVertical, Panel::Outline => I::ListTree, Panel::Search => I::Search, Panel::Extras => I::Paperclip, Panel::Properties => I::SlidersHorizontal, Panel::Assistant => I::Sparkles }
}
fn zone(p: Place) -> usize {
    match p { Place::Side(Edge::Left) => 2, Place::Side(Edge::Right) => 3, Place::Side(Edge::Bottom) => 4, Place::Float(_) => 5 }
}

impl Workspace {
    pub(crate) fn is_open(&self, e: Edge) -> bool {
        match e { Edge::Left => self.layout.left, Edge::Right => self.layout.right, Edge::Bottom => self.layout.bottom }
    }
    /// Che cosa ci sta in questa finestra, adesso. Le regole sono in `core/adapt.rs`: nessun altro decide per larghezza.
    pub(crate) fn plan(&self) -> Plan {
        let (width, height, rem) = self.view;
        let want = |e: Edge| {
            let g = self.layout.dock.side(e);
            let (least, width) = if e == Edge::Left { (12.4, self.layout.left_width.clamp(LEFT.start, LEFT.end)) } else { (14.5, self.layout.right_width.clamp(RIGHT.start, RIGHT.end)) };
            // con testi più grandi serve più spazio, qualunque misura si sia scelta
            Want { any: !g.panels.is_empty() && (e != Edge::Left || self.grid.is_none()), open: self.is_open(e) && !g.hide, width: (width / rem).max(least), least }
        };
        adapt::plan(&Need { width, height, gap: f32::from(PAD) / rem, rail: self.rail_width().0, left: want(Edge::Left), right: want(Edge::Right), last_right: self.last_right, bare: self.compact })
    }
    /// Questo lato si apre sopra la pagina, non accanto.
    pub(crate) fn drawer(&self, e: Edge) -> bool {
        let p = self.plan();
        match e { Edge::Left => !matches!(p.left, Side::Beside(_)), Edge::Right => !matches!(p.right, Side::Beside(_)), Edge::Bottom => self.compact || self.layout.dock.bottom.hide }
    }
    /// Questo lato si vede adesso, accanto o sopra.
    pub(crate) fn visible(&self, e: Edge) -> bool {
        !self.layout.dock.side(e).panels.is_empty() && (e != Edge::Left || self.grid.is_none()) && if self.drawer(e) { self.peeking == Some(e) } else { e != Edge::Bottom || self.layout.bottom }
    }
    /// Apre un lato: accanto se c'è posto, altrimenti sopra la pagina.
    pub(crate) fn open_side(&mut self, e: Edge, cx: &mut Context<Self>) {
        self.peeking = None;
        if e != Edge::Bottom { self.last_right = e == Edge::Right }
        if !self.layout.dock.side(e).hide && !self.compact { self.set_open(e, true, cx) }
        if self.drawer(e) { self.peeking = Some(e) }
        cx.notify();
    }
    pub(crate) fn fold_side(&mut self, e: Edge, cx: &mut Context<Self>) {
        if self.drawer(e) { if self.peeking == Some(e) { self.peeking = None } cx.notify() } else { self.set_open(e, false, cx) }
    }
    pub(crate) fn toggle_side(&mut self, e: Edge, cx: &mut Context<Self>) {
        if self.visible(e) { self.fold_side(e, cx) } else { self.open_side(e, cx) }
    }
    /// Il clic che ha appena chiuso il cassetto era sul suo stesso richiamo.
    fn just_folded(&mut self, e: Edge) -> bool {
        self.folded.take().is_some_and(|(x, at)| x == e && at.elapsed().as_millis() < 500)
    }
    pub(crate) fn set_open(&mut self, e: Edge, on: bool, cx: &mut Context<Self>) {
        self.arrange(|l| match e { Edge::Left => l.left = on, Edge::Right => l.right = on, Edge::Bottom => l.bottom = on }, cx)
    }
    /// Il pannello si vede adesso.
    pub(crate) fn showing(&self, p: Panel) -> bool {
        let Some(at) = self.layout.dock.find(p) else { return false };
        let (g, open) = match at { Place::Side(e) => (self.layout.dock.side(e), self.visible(e)), Place::Float(i) => (&self.layout.dock.floats[i].group, true) };
        open && g.panels.get(g.front) == Some(&p)
    }
    /// Porta davanti un pannello, dovunque sia, aprendo ciò che lo contiene.
    pub(crate) fn reveal(&mut self, p: Panel, cx: &mut Context<Self>) {
        let mut at = None;
        self.arrange(|l| at = l.dock.show(p), cx);
        if let Some(Place::Side(e)) = at && !self.visible(e) { self.open_side(e, cx) }
        if p == Panel::Extras && let Some(d) = self.doc() { d.update(cx, |d, cx| d.load_editor(cx)) }
        self.home = false;
        cx.notify();
    }
    /// Se l'assistente copre le proprietà, tornano loro.
    pub(crate) fn uncover(&mut self, cx: &mut Context<Self>) {
        if self.showing(Panel::Assistant) && self.layout.dock.find(Panel::Assistant) == self.layout.dock.find(Panel::Properties) { self.arrange(|l| { l.dock.show(Panel::Properties); }, cx) }
    }
    pub(crate) fn move_panel(&mut self, p: Panel, to: Target, cx: &mut Context<Self>) {
        self.peeking = None;
        self.arrange(|l| l.dock.move_to(p, to), cx);
        if let Target::To(Place::Side(e)) = to && !self.layout.dock.side(e).hide { self.open_side(e, cx) }
    }

    fn panel_body(&mut self, p: Panel, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match p {
            Panel::Pages => self.thumbs_panel(d, cx).into_any_element(),
            Panel::Outline => self.outline_panel(d, cx),
            Panel::Search => self.search_panel(d, cx).into_any_element(),
            Panel::Extras => {
                // può trovarsi davanti senza che nessuno l'abbia aperto, spostando gli altri
                if { let d = d.read(cx); d.properties.is_none() && d.busy == 0 } { let d = d.clone(); cx.defer(move |cx| d.update(cx, |d, cx| d.load_editor(cx))) }
                self.extras_panel(d, cx)
            }
            Panel::Properties => self.inspector(d, cx),
            Panel::Assistant => self.assistant_panel(d, window, cx),
        }
    }
    /// Quanto è alto ciò che il pannello contiene, per gli elenchi che da soli non lo sanno dire.
    fn natural(&self, p: Panel, d: &Entity<Doc>, rem: Pixels, cx: &App) -> Option<Pixels> {
        let d = d.read(cx);
        match p {
            Panel::Pages => Some(px(186. * d.pages.len() as f32)),
            Panel::Outline if !d.outline.is_empty() => Some(rem * (1.75 * d.outline.len() as f32 + 2.8)),
            Panel::Search => Some(rem * 5.5 + px(46. * d.search.hits.len() as f32)),
            Panel::Assistant => Some(rem * 40.),
            _ => None,
        }
    }
    /// Un gruppo: le icone dei suoi pannelli, il nome di quello davanti, le azioni.
    fn group_view(&mut self, at: Place, fit: bool, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(g) = self.layout.dock.group_mut(at).cloned() else { return div().into_any_element() };
        let Some(front) = g.panels.get(g.front).copied() else { return div().into_any_element() };
        let h = self.hue(cx);
        let title = if front == Panel::Properties { self.properties_title(d, cx) } else { name(front) };
        let icons = g.panels.iter().map(|p| {
            let (p, on) = (*p, *p == front);
            press(("pannello", p as usize), name(p), Some(on), h, cx).size(rems(1.85)).flex_shrink_0().flex().items_center().justify_center().rounded(rems(0.5)).when(on, |e| e.bg(h.opacity(0.14)))
                .child(Icon::new(icon(p)).small().when(on, |i| i.text_color(h)))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(name(p)).build(window, cx))
                .on_click(cx.listener(move |w, _, window, cx| w.show_panel(p, window, cx)))
                .on_drag(PanelDrag(p), move |_, _, _, cx| cx.new(|_| Ghost(name(p).into())))
        }).collect::<Vec<_>>();
        let ws = cx.weak_entity();
        let hidden = g.hide;
        let menu = Button::new(("pannello-menu", zone(at))).ghost().xsmall().icon(Icon::new(I::Ellipsis)).accessibility_label(t("Sposta o nascondi il pannello", "Move or hide the panel")).tooltip(t("Sposta o nascondi il pannello", "Move or hide the panel")).dropdown_menu(move |m, _, _| {
            let to = |label: &'static str, i: I, to: Target| { let ws = ws.clone(); PopupMenuItem::new(label).icon(Icon::new(i)).on_click(move |_, _, cx| { let _ = ws.update(cx, |w, cx| w.move_panel(front, to, cx)); }) };
            let side = |e| Target::To(Place::Side(e));
            let mut m = m;
            for (e, label, i) in [(Edge::Left, t("Porta a sinistra", "Move to the left"), I::PanelLeft), (Edge::Right, t("Porta a destra", "Move to the right"), I::PanelRight), (Edge::Bottom, t("Porta in basso", "Move to the bottom"), I::PanelBottom)] { if at != Place::Side(e) { m = m.item(to(label, i, side(e))) } }
            if !matches!(at, Place::Float(_)) { m = m.item(to(t("Stacca", "Detach"), I::PictureInPicture2, Target::Free(120.0, 90.0))) }
            let (a, b) = (ws.clone(), ws.clone());
            if let Place::Side(e) = at { m = m.separator().item(PopupMenuItem::new(t("Nascondi da solo: restano le icone", "Hide by itself: icons stay")).checked(hidden).on_click(move |_, _, cx| { let _ = a.update(cx, |w, cx| { w.peeking = None; w.arrange(|l| { let g = l.dock.side_mut(e); g.hide = !g.hide }, cx) }); })) }
            m.separator().item(PopupMenuItem::new(t("Rimetti i pannelli com'erano", "Put the panels back")).icon(Icon::new(I::RotateCcw)).on_click(move |_, _, cx| { let _ = b.update(cx, |w, cx| { w.peeking = None; w.arrange(|l| l.dock = Default::default(), cx) }); }))
        });
        // ai lati si riduce alle icone, da cui si riapre
        let (fold, shut) = match at { Place::Side(Edge::Left) => (I::PanelLeftClose, t("Comprimi il pannello", "Collapse panel")), Place::Side(Edge::Right) => (I::PanelRightClose, t("Comprimi il pannello", "Collapse panel")), Place::Side(Edge::Bottom) => (I::ChevronDown, t("Comprimi il pannello", "Collapse panel")), Place::Float(_) => (I::X, t("Chiudi il pannello", "Close panel")) };
        let close = Button::new(("pannello-chiudi", zone(at))).ghost().xsmall().icon(Icon::new(fold)).accessibility_label(shut).tooltip(shut).on_click(cx.listener(move |w, _, _, cx| w.close_group(at, front, cx)));
        let bar = h_flex().id(("pannello-testa", zone(at))).pl_1p5().pr_1().h(rems(2.6)).gap_0p5().flex_shrink_0()
            .when(g.panels.len() > 1, |e| e.children(icons))
            // con molte icone in poco spazio il nome si ridurrebbe a due puntini: lo dicono le icone
            .child(div().flex_1().min_w_0().when(g.panels.len() < 3 || matches!(at, Place::Side(Edge::Bottom)), |e| e.px_1p5().child(heading_text(title).truncate())));
        // un pannello solo non ha icone: si trascina dal nome
        let bar = if g.panels.len() == 1 && matches!(at, Place::Side(_)) { bar.cursor_grab().on_drag(PanelDrag(front), move |_, _, _, cx| cx.new(|_| Ghost(name(front).into()))) } else { bar };
        let bar = if let Place::Float(i) = at { bar.cursor_grab().on_drag(Slide { which: i, size: false }, |s, _, _, cx| { let s = *s; cx.new(|_| s) }).on_mouse_down(MouseButton::Left, cx.listener(|w, e: &MouseDownEvent, _, _| w.pressed = e.position)) } else { bar };
        let body = self.panel_body(front, d, window, cx);
        let tall = self.natural(front, d, window.rem_size(), cx);
        let body = if fit { v_flex().min_h_0().when_some(tall, |e, h| e.h(h)).child(body) } else { div().flex_1().min_h_0().child(body) };
        v_flex().id(("pannello-gruppo", zone(at))).role(Role::Region).aria_label(title).track_focus(&self.zones[zone(at).min(4)]).map(Self::ring(cx)).map(|e| if fit { e.w_full().min_h_0() } else { e.size_full() })
            .child(bar.child(menu).child(close)).child(body).into_any_element()
    }
    fn close_group(&mut self, at: Place, front: Panel, cx: &mut Context<Self>) {
        // l'esito di un controllo si chiude prima del pannello che lo mostra
        if front == Panel::Properties && self.report.take().is_some() { return cx.notify() }
        match at {
            Place::Side(e) => self.fold_side(e, cx),
            // un gruppo staccato torna al suo lato, chiuso: chiuderlo non deve far sparire i pannelli
            Place::Float(i) => {
                let list = self.layout.dock.floats.get(i).map(|f| f.group.panels.clone()).unwrap_or_default();
                let home = dock::Dock::default();
                self.arrange(|l| for p in list { l.dock.move_to(p, Target::To(Place::Side(if home.left.panels.contains(&p) { Edge::Left } else { Edge::Right }))) }, cx);
            }
        }
    }

    /// Un lato aperto, con il bordo che si trascina.
    pub(crate) fn side_view(&mut self, e: Edge, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let edge = self.edge(e, cx).into_any_element();
        let font = cx.theme().font_size;
        let size = match e {
            Edge::Left | Edge::Right => self.side_width(e),
            Edge::Bottom => px(self.layout.bottom_height.clamp(BOTTOM.start, BOTTOM.end)).max(font * 9.0).min(window.viewport_size().height * 0.45),
        };
        if e == Edge::Bottom {
            let body = self.group_view(Place::Side(e), false, d, window, cx);
            return self.surface(Some(d), cx).flex_shrink_0().w_full().h(size).child(body).child(edge).into_any_element();
        }
        let own = if e == Edge::Left { self.layout.left_height } else { self.layout.right_height };
        let g = self.layout.dock.side(e);
        // le miniature sono quasi sempre più di quante ne stiano: senza una misura scelta lasciano libero il fondo
        let most = if own == 0.0 && g.panels.get(g.front) == Some(&Panel::Pages) { 0.72 } else { 1.0 };
        let body = self.group_view(Place::Side(e), own == 0.0, d, window, cx);
        let deep = self.deep(e, cx).into_any_element();
        self.surface(Some(d), cx).flex_shrink_0().flex().flex_col().w(size).max_h(relative(most)).when(own > 0.0, |p| p.h(px(own.max(LOW)))).child(body).child(edge).child(deep).into_any_element()
    }
    /// Quanto è largo un lato: quello che gli concede lo spazio, o in un cassetto quello scelto, senza uscire dalla finestra.
    fn side_width(&self, e: Edge) -> Pixels {
        let (p, (width, _, rem)) = (self.plan(), self.view);
        let own = match if e == Edge::Left { p.left } else { p.right } {
            Side::Beside(w) => w,
            _ => {
                let w = if e == Edge::Left { (self.layout.left_width.clamp(LEFT.start, LEFT.end) / rem).max(15.0) } else { (self.layout.right_width.clamp(RIGHT.start, RIGHT.end) / rem).max(17.5) };
                w.min(width - 1.5 - if p.rail { self.rail_width().0 + 0.5 } else { 0.0 })
            }
        };
        px(own * rem)
    }
    fn set_depth(&mut self, e: Edge, h: f32) {
        let h = if h > 0.0 { h.clamp(LOW, (self.field.get().1 - 16.0).max(LOW)) } else { 0.0 };
        if e == Edge::Left { self.layout.left_height = h } else { self.layout.right_height = h }
    }
    /// Il fondo di un pannello: si trascina per scegliere l'altezza, con un doppio clic torna quella che serve.
    fn deep(&self, e: Edge, cx: &mut Context<Self>) -> impl IntoElement {
        let h = cx.theme().primary;
        div().id(("fondo", e as usize)).role(Role::Splitter).aria_label(t("Altezza del pannello", "Panel height")).tab_index(0).absolute().occlude().left(px(14.)).right(px(14.)).bottom(px(-4.)).h(px(7.)).rounded_full().cursor_row_resize()
            .hover(move |s| s.bg(h.opacity(0.25))).focus_visible(move |s| s.bg(h.opacity(0.45)))
            .on_drag(Deep(e), |e, _, _, cx| { let e = *e; cx.new(|_| e) })
            .on_click(cx.listener(move |w, c: &ClickEvent, _, cx| if c.click_count() == 2 { w.set_depth(e, 0.0); w.arrange(|_| (), cx) }))
            .on_key_down(cx.listener(move |w, k: &KeyDownEvent, _, cx| {
                let by = match k.keystroke.key.as_str() { "up" => -24.0, "down" => 24.0, _ => return };
                let now = if e == Edge::Left { w.layout.left_height } else { w.layout.right_height };
                let now = if now > 0.0 { now } else { w.field.get().1 * 0.72 };
                w.set_depth(e, now + by);
                w.arrange(|_| (), cx);
                cx.stop_propagation();
            }))
    }
    /// Le icone di un lato chiuso o che si nasconde da solo.
    pub(crate) fn strip_view(&self, e: Edge, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hue(cx);
        let g = self.layout.dock.side(e).clone();
        let cells = g.panels.iter().map(|p| {
            let (p, on) = (*p, self.peeking == Some(e) && g.panels.get(g.front) == Some(p));
            press(("richiamo", p as usize), name(p), Some(on), h, cx).size(rems(2.1)).flex().items_center().justify_center().rounded(rems(0.6)).child(Icon::new(icon(p)).small().when(on, |i| i.text_color(h)))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(name(p)).build(window, cx))
                .on_click(cx.listener(move |w, _, window, cx| { let same = { let g = w.layout.dock.side(e); g.panels.get(g.front) == Some(&p) }; if w.just_folded(e) && same { return } w.show_panel(p, window, cx) }))
                .on_drag(PanelDrag(p), move |_, _, _, cx| cx.new(|_| Ghost(name(p).into())))
        }).collect::<Vec<_>>();
        let (label, image) = (t("Apri il pannello", "Open panel"), match e { Edge::Left => I::PanelLeftOpen, Edge::Right => I::PanelRightOpen, Edge::Bottom => I::ChevronUp });
        let open = press(("riapri", e as usize), label, None, h, cx).size(rems(2.1)).flex().items_center().justify_center().rounded(rems(0.6)).child(Icon::new(image).small())
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx))
            .on_click(cx.listener(move |w, _, _, cx| {
                if w.just_folded(e) { return }
                w.arrange(|l| l.dock.side_mut(e).hide = false, cx);
                w.open_side(e, cx);
            }));
        let base = self.surface(self.doc().as_ref(), cx).flex_shrink_0();
        match e {
            Edge::Bottom => h_flex().w_full().flex_shrink_0().justify_center().child(base.child(h_flex().p_1().gap_1().child(open).children(cells))),
            _ => base.child(v_flex().p_1().gap_1().child(open).children(cells)),
        }.into_any_element()
    }
    /// Il richiamo di un lato quando non c'è posto nemmeno per la fila di icone: sta in fondo alla barra.
    pub(crate) fn corner_view(&self, e: Edge, side: f32, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hue(cx);
        let g = self.layout.dock.side(e);
        let Some(front) = g.panels.get(g.front).copied() else { return div().into_any_element() };
        let (label, on) = (if e == Edge::Left { t("Pannello sinistro", "Left panel") } else { t("Pannello destro", "Right panel") }, self.peeking == Some(e));
        self.surface(self.doc().as_ref().filter(|_| self.grid.is_none()), cx).flex_shrink_0().p(px(3.)).child(
            press(("angolo", e as usize), label, Some(on), h, cx).w(rems(2.1)).h(rems(side)).flex().items_center().justify_center().rounded(rems(0.7)).when(on, |e| e.bg(h.opacity(0.14))).child(Icon::new(icon(front)).small().text_color(h))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx))
                .on_click(cx.listener(move |w, _, _, cx| if !w.just_folded(e) { w.toggle_side(e, cx) }))).into_any_element()
    }
    /// Ciò che sta sopra lo spazio di lavoro: il lato richiamato, i gruppi staccati, le guide.
    pub(crate) fn overlays(&mut self, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut v = Vec::new();
        let (border, accent, sheet) = (cx.theme().border, cx.theme().primary, cx.theme().popover);
        if let Some(e) = self.peeking.filter(|e| self.drawer(*e) && self.visible(*e)) {
            let body = self.group_view(Place::Side(e), e != Edge::Bottom, d, window, cx);
            let rem = window.rem_size();
            let plan = self.plan();
            // accanto alla fila di icone; se il richiamo sta nella barra, sotto la barra
            let below = [plan.left, plan.right].contains(&Side::Corner);
            let gap = if below || self.compact { PAD } else { rem * adapt::STRIP + PAD * 2. };
            let top = if below { rem * (2.5 * crate::ui::room()) + PAD * 3. } else { PAD };
            let rail = if plan.rail { self.rail_width().to_pixels(rem) + PAD } else { px(0.) };
            let card = div().id("richiamato").absolute().occlude().flex().flex_col().max_h((px(self.field.get().1) - top - PAD).max(px(LOW))).bg(sheet).border_1().border_color(border).shadow_lg().rounded(px(12.)).child(body)
                .on_mouse_down_out(cx.listener(move |w, _, _, cx| { w.peeking = None; w.folded = Some((e, std::time::Instant::now())); cx.notify() }));
            v.push(match e {
                Edge::Left => card.top(top).left(rail + gap).w(self.side_width(e)),
                Edge::Right => card.top(top).right(gap).w(self.side_width(e)),
                Edge::Bottom => card.left(rail + px(8.)).right(px(8.)).bottom(gap).h(px(self.layout.bottom_height.clamp(BOTTOM.start, BOTTOM.end)).min(px(self.field.get().1 * 0.6))),
            }.into_any_element());
        }
        let area = self.field.get();
        for i in 0..if self.compact { 0 } else { self.layout.dock.floats.len() } {
            let [x, y, w, h] = dock::inside(self.layout.dock.floats[i].at, area);
            let body = self.group_view(Place::Float(i), false, d, window, cx);
            v.push(div().id(("staccato", i)).absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).occlude().bg(sheet).border_1().border_color(border).shadow_lg().rounded(px(12.)).overflow_hidden().child(body)
                .child(div().id(("staccato-angolo", i)).role(Role::Splitter).aria_label(t("Grandezza del pannello", "Panel size")).tab_index(0).absolute().right_0().bottom_0().size(px(16.)).cursor_nwse_resize().child(div().absolute().right(px(4.)).bottom(px(4.)).size(px(7.)).border_r_2().border_b_2().border_color(border))
                    .focus_visible(move |s| s.bg(accent.opacity(0.4)))
                    .on_drag(Slide { which: i, size: true }, |s, _, _, cx| { let s = *s; cx.new(|_| s) })
                    .on_key_down(cx.listener(move |w, e: &KeyDownEvent, _, cx| {
                        // con Maiusc si ridimensiona, senza si sposta
                        let (dx, dy) = match e.keystroke.key.as_str() { "left" => (-16.0, 0.0), "right" => (16.0, 0.0), "up" => (0.0, -16.0), "down" => (0.0, 16.0), _ => return };
                        let k = if e.keystroke.modifiers.shift { 2 } else { 0 };
                        let area = w.field.get();
                        w.arrange(|l| if let Some(f) = l.dock.floats.get_mut(i) { f.at[k] += dx; f.at[k + 1] += dy; f.at = dock::inside(f.at, area) }, cx);
                        cx.stop_propagation();
                    }))).into_any_element());
        }
        if let Some((_, to)) = self.docking {
            // le mete possibili si vedono tutte; quella scelta è piena
            for e in Edge::ALL {
                let on = to == Target::To(Place::Side(e));
                let r = div().absolute().rounded(px(10.)).border_2().border_dashed().border_color(accent.opacity(if on { 1.0 } else { 0.45 })).bg(accent.opacity(if on { 0.25 } else { 0.06 })).flex().items_center().justify_center()
                    .child(Icon::new(match e { Edge::Left => I::PanelLeft, Edge::Right => I::PanelRight, Edge::Bottom => I::PanelBottom }).text_color(accent));
                v.push(match e { Edge::Left => r.left(px(6.)).top(px(6.)).bottom(px(6.)).w(relative(0.13)), Edge::Right => r.right(px(6.)).top(px(6.)).bottom(px(6.)).w(relative(0.13)), Edge::Bottom => r.left(relative(0.15)).right(relative(0.15)).bottom(px(6.)).h(relative(0.13)) }.into_any_element());
            }
            let r = match to {
                Target::Free(x, y) => Some([x, y, dock::FLOAT[0], dock::FLOAT[1]]),
                Target::To(Place::Float(i)) => self.layout.dock.floats.get(i).map(|f| dock::inside(f.at, area)),
                _ => None,
            };
            if let Some([x, y, w, h]) = r { v.push(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).rounded(px(12.)).border_2().border_color(accent).bg(accent.opacity(0.16)).into_any_element()) }
        }
        v
    }
    /// Lo spazio di lavoro sente i pannelli che ci passano sopra.
    pub(crate) fn dock_field(&self, content: Div, cx: &mut Context<Self>) -> Div {
        let field = self.field.clone();
        let at = |p: Point<Pixels>, b: Bounds<Pixels>| (f32::from(p.x - b.left()), f32::from(p.y - b.top()));
        div().relative().flex_1().min_h_0().w_full().flex().flex_col()
            .child(canvas(move |b, _, _| field.set((b.size.width.into(), b.size.height.into())), |_, _, _, _| ()).absolute().size_full())
            .on_drag_move(cx.listener(move |w, e: &DragMoveEvent<PanelDrag>, _, cx| {
                w.docking = Some((e.drag(cx).0, dock::target(at(e.event.position, e.bounds), w.field.get(), &w.layout.dock.floats)));
                cx.notify();
            }))
            .on_drag_move(cx.listener(move |w, e: &DragMoveEvent<Deep>, _, cx| { let side = e.drag(cx).0; w.set_depth(side, (at(e.event.position, e.bounds).1 - 8.0).max(1.0)); cx.notify() }))
            .on_drop(cx.listener(|w, _: &Deep, _, cx| w.arrange(|_| (), cx)))
            .on_drag_move(cx.listener(move |w, e: &DragMoveEvent<Slide>, _, cx| {
                let s = *e.drag(cx);
                let (p, area) = (at(e.event.position, e.bounds), w.field.get());
                let Some(f) = w.layout.dock.floats.get_mut(s.which) else { return };
                if s.size { f.at[2] = p.0 - f.at[0]; f.at[3] = p.1 - f.at[1] } else { let from = at(w.pressed, e.bounds); let g = *w.sliding.get_or_insert((from.0 - f.at[0], from.1 - f.at[1])); (f.at[0], f.at[1]) = (p.0 - g.0, p.1 - g.1) }
                f.at = dock::inside(f.at, area);
                cx.notify();
            }))
            .on_drop(cx.listener(|w, _: &Slide, _, cx| { w.sliding = None; w.arrange(|_| (), cx) }))
            .child(content)
    }
    /// Un pannello lasciato: dove dicevano le guide.
    pub(crate) fn land_panel(&mut self, cx: &mut Context<Self>) {
        self.sliding = None;
        if let Some((p, to)) = self.docking.take() { self.move_panel(p, to, cx) }
    }
}
fn heading_text(s: &'static str) -> Div {
    heading(s).text_sm()
}
