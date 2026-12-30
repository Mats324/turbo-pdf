//! Disegno della finestra: titolo, colonna delle aree, barra dei comandi, pannelli, stato.
use std::ops::Range;

use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::FindOptions;
use turbopdf_core::settings::{Density, Layout, Material};

use crate::bar;
use crate::commands::{self, Cmd, Run, Spec};
use crate::doc::{Doc, Load};
use crate::engine::settings;
use crate::grid::PageAct;
use crate::i18n::t;
use crate::ops::Tool as Op;
use crate::tools::{Mode, Tool};
use crate::tabs::{Ghost, TITLE, TabDrag};
use crate::ui::{self, Tile, hue, press};
use crate::workspace::Workspace;
use turbopdf_core::adapt::{self, Side, Title};
use turbopdf_core::dock::{Edge, Panel};

/// Bordo che si trascina per allargare un pannello.
#[derive(Clone, Copy, PartialEq)]
struct Border(Edge);
impl Render for Border {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub const LEFT: Range<f32> = 150.0..420.0;
pub const RIGHT: Range<f32> = 230.0..520.0;
pub const BOTTOM: Range<f32> = 130.0..620.0;
/// Raggio dei pannelli di vetro.
const R: Pixels = px(16.);
/// Spazio fra la barra del titolo e i pannelli.
pub const PAD: Pixels = px(8.);

/// Voce di menu che esegue un comando, con icona e scorciatoia prese dall'elenco comune.
pub fn entry(ws: &Entity<Workspace>, c: Cmd, label: Option<&'static str>, cx: &App) -> PopupMenuItem {
    let s = spec(c);
    let ws = ws.downgrade();
    let _ = cx;
    PopupMenuItem::new(label.unwrap_or(s.label)).icon(Icon::new(s.icon)).on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| w.run(c, window, cx)); })
}
pub fn spec(c: Cmd) -> Spec {
    commands::list().iter().find(|s| s.cmd == c).cloned().unwrap_or(Spec { cmd: c, label: "", icon: I::Circle, key: String::new(), needs_doc: true })
}
/// «ctrl-shift-g» come lo si legge sulla tastiera.
pub fn keys(k: &str) -> String {
    // «ctrl--» è Ctrl e il tasto meno
    let (head, minus) = match k.strip_suffix("--") { Some(h) => (h, true), None => (k, false) };
    head.split('-').chain(minus.then_some("−")).map(|p| match p { "ctrl" => "Ctrl".into(), "shift" => t("Maiusc", "Shift").into(), "alt" => "Alt".into(), "left" => "←".into(), "right" => "→".into(), "up" => "↑".into(), "down" => "↓".into(), "delete" => t("Canc", "Del").into(), "space" => t("Spazio", "Space").into(), p => p.to_uppercase() }).collect::<Vec<String>>().join("+")
}
pub fn tip(s: &Spec) -> SharedString {
    if s.key.is_empty() { s.label.into() } else { format!("{} ({})", s.label, keys(&s.key)).into() }
}

impl Workspace {
    pub(crate) fn hue(&self, cx: &App) -> Hsla {
        hue(self.mode, cx.theme().is_dark())
    }
    fn glass(&self) -> bool {
        self.material == Material::Glass
    }
    /// Fondo di un pannello: colore pieno, oppure vetro con le pagine sfocate dietro.
    pub(crate) fn surface(&self, over: Option<&Entity<Doc>>, cx: &App) -> Div {
        self.pane(over, R, cx)
    }
    fn pane(&self, over: Option<&Entity<Doc>>, r: Pixels, cx: &App) -> Div {
        let th = cx.theme();
        // sotto due schede affiancate non passa una pagina sola: niente da sfocare
        let over = over.filter(|_| self.board().is_none());
        if !self.glass() {
            return div().relative().rounded(r).border_1().border_color(th.border).bg(th.background).shadow_md().occlude();
        }
        let dark = th.is_dark();
        let (desk, tint) = (ui::desk(dark), if dark { rgb(0x1c212b) } else { rgb(0xfafbfe) });
        let (rim, holes, doc) = (white().opacity(if dark { 0.16 } else { 0.75 }), self.holes.clone(), over.cloned());
        div().relative().rounded(r).shadow_md().occlude().child(canvas(
            move |b, _, _| holes.borrow_mut().extend(ui::rounded_hole(b, r)),
            move |b, _, window, cx| {
                if let Some(d) = &doc { d.read(cx).paint_frost(b, r, window) } else { window.paint_quad(quad(b, r, desk.opacity(0.4), px(0.), rim, BorderStyle::Solid)) }
                // la tinta garantisce il contrasto anche sopra una pagina del tono opposto
                window.paint_quad(quad(b, r, tint.opacity(0.8), px(1.), rim, BorderStyle::Solid));
            },
        ).absolute().inset_0())
    }

    fn tool_button(id: impl Into<ElementId>, c: Cmd, cx: &mut Context<Self>) -> Button {
        let s = spec(c);
        let b = Button::new(id).ghost();
        let b = if ui::style().density == Density::Large { b } else { b.small() };
        b.icon(Icon::new(s.icon.clone())).accessibility_label(s.label).tooltip(tip(&s)).on_click(cx.listener(move |w, _, window, cx| w.run(c, window, cx)))
    }

    // ---- titolo ----

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let th = cx.theme();
        let (accent, ink, sur, muted, border) = (th.primary, th.primary_foreground, th.background, th.muted_foreground, th.border);
        let plan = self.plan();
        let (wide, few) = (plan.title == Title::Wide, matches!(plan.title, Title::Few | Title::Least));
        let least = plan.title == Title::Least;
        let ws = cx.entity();
        let names = self.named(&self.docs, cx);
        let (slot, count) = (self.carry.as_ref().and_then(|c| c.slot), self.docs.len());
        let mates = self.board().map(|b| b.panes.clone());
        let stars = settings(cx).favourites.clone();
        let tabs = self.docs.iter().zip(names).enumerate().map(|(i, (d, name))| {
            let (dirty, pinned, on, temp, saving, load) = { let r = d.read(cx); (r.modified, r.pinned, i == self.active && !self.home, r.temp, r.saving, r.load.clone()) };
            let star = stars.contains(&d.read(cx).path);
            let doc2 = d.clone();
            let state = match &load { Load::Failed(_) => Some(t("non si apre", "does not open")), Load::Locked => Some(t("serve la password", "password needed")), Load::Loading => Some(t("si apre", "opening")), _ if saving => Some(t("salvataggio", "saving")), _ => None };
            let danger = cx.theme().danger;
            let mate = mates.as_ref().is_some_and(|m| m.contains(d));
            let hint: SharedString = d.read(cx).path.to_string_lossy().into_owned().into();
            let (ws, doc, ghost) = (ws.downgrade(), d.clone(), SharedString::from(name.clone()));
            let said = [Some(name.clone()), dirty.then(|| t("da salvare", "unsaved").into()), pinned.then(|| t("bloccata", "pinned").into()), mate.then(|| t("in vista con altre", "shown with others").into()), star.then(|| t("preferita", "favourite").into()), temp.then(|| t("temporanea", "temporary").into()), state.map(Into::into)].into_iter().flatten().collect::<Vec<String>>().join(", ");
            // dove cadrà la scheda che si trascina
            let mark = |right: bool| div().absolute().top_0().bottom_0().w(px(3.)).rounded_full().bg(accent).map(|e| if right { e.right(px(-3.)) } else { e.left(px(-3.)) });
            press(("scheda", i), said, None, accent, cx)
                .role(Role::Tab).aria_selected(on)
                // senza questo Windows legge il clic come «sposta la finestra» e la scheda non risponde
                .occlude()
                .relative().h(px(32.)).max_w(rems(if pinned { 9. } else { 15. })).min_w(rems(if pinned { 4.5 } else if few { 6. } else { 8. })).flex().items_center().gap_1p5().pl_2p5().pr_1().rounded(px(9.)).text_sm()
                .when(on, |e| e.bg(sur).shadow_xs()).when(!on, |e| e.text_color(muted))
                .when(mate, |e| e.border_color(accent.opacity(0.55)))
                .when(self.carry.as_ref().is_some_and(|c| c.doc == *d), |e| e.opacity(0.45))
                .when(slot == Some(i), |e| e.child(mark(false))).when(slot == Some(count) && i + 1 == count, |e| e.child(mark(true)))
                .when(pinned, |e| e.child(Icon::new(I::Pin).xsmall().flex_shrink_0()))
                .when(star && !pinned, |e| e.child(Icon::new(I::Star).xsmall().flex_shrink_0()))
                .when(temp, |e| e.italic())
                .map(|e| match &load {
                    Load::Failed(_) => e.child(Icon::new(I::CircleAlert).xsmall().text_color(danger).flex_shrink_0()),
                    Load::Locked => e.child(Icon::new(I::Lock).xsmall().flex_shrink_0()),
                    Load::Loading => e.child(Spinner::new().xsmall()),
                    // chi dorme è un po' più tenue: si apre al primo clic
                    Load::Asleep => e.opacity(0.75),
                    Load::Ready => e,
                })
                .when(saving, |e| e.child(Spinner::new().xsmall()))
                .when(dirty && !saving, |e| e.child(div().size(px(7.)).rounded_full().bg(accent).flex_shrink_0()))
                .child(div().flex_1().min_w_0().truncate().when(pinned, |e| e.pr_1p5()).child(name))
                .when(!pinned, |e| e.child(Button::new(("chiudi", i)).ghost().xsmall().icon(Icon::new(I::X)).accessibility_label(t("Chiudi scheda", "Close tab")).on_click(cx.listener(move |w, _, window, cx| { cx.stop_propagation(); w.close_tab(i, window, cx) }))))
                .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |w, _, window, cx| if !pinned { w.close_tab(i, window, cx) }))
                .on_click(cx.listener(move |w, e: &ClickEvent, window, cx| { if e.click_count() == 2 { doc2.update(cx, |d, _| d.temp = false) } w.activate(i, window, cx) }))
                .on_drag(TabDrag(d.clone()), move |_, _, _, cx| { let g = ghost.clone(); cx.new(|_| Ghost(g)) })
                .context_menu(move |m, window, cx| Self::tab_menu(&ws, &doc, m, window, cx))
        }).collect::<Vec<_>>();
        let doc = self.doc().filter(|_| !self.home);
        let (undo, redo, modified) = doc.as_ref().map_or((false, false, false), |d| { let d = d.read(cx); (d.can_undo(), d.can_redo(), d.modified) });
        let look = cx.entity();
        TitleBar::new().bg(transparent_black()).border_color(transparent_black()).h(TITLE).child(
            h_flex().size_full().min_w_0().gap_2().items_center()
                .when(!plan.rail && !self.compact, |h| h.child(self.areas_button(cx)))
                .when(plan.rail || self.compact, |h| h.child(div().size(px(26.)).rounded(px(8.)).bg(accent).flex().items_center().justify_center().flex_shrink_0().child(Icon::new(I::Zap).small().text_color(ink))))
                .when(wide || self.docs.is_empty(), |h| h.child(div().font_weight(FontWeight::SEMIBOLD).pr_1().child("turboPDF")))
                .child(h_flex().id("schede").role(Role::TabList).aria_label(t("Documenti aperti", "Open documents")).min_w_0().overflow_x_scroll().track_scroll(&self.strip).gap_1().children(tabs))
                // fuori dalla parte che scorre: con molte schede devono restare in vista
                .child(h_flex().occlude().flex_shrink_0().when(!least, |h| h.child(Self::tool_button("apri", Cmd::Open, cx).icon(Icon::new(I::Plus)).when(self.docs.is_empty(), |b| b.label(t("Apri", "Open")))))
                    .child(Button::new("schede-menu").ghost().small().icon(Icon::new(I::ChevronDown)).accessibility_label(t("Schede e finestre", "Tabs and windows")).tooltip(t("Schede e finestre", "Tabs and windows")).dropdown_menu({ let ws = cx.weak_entity(); move |m, window, cx| Self::tabs_menu(&ws, m, window, cx) }))),
        ).child(
            h_flex().occlude().ml_2().mr_1().gap_1().flex_shrink_0()
                .when(wide, |h| h.child(
                    press("comandi", t("Cerca un comando", "Find a command"), None, accent, cx).h(px(32.)).w(rems(15.)).px_2p5().flex().items_center().gap_2().rounded(px(9.)).bg(sur).border_1().border_color(border).text_sm().text_color(muted)
                        .child(Icon::new(I::Search).small()).child(div().flex_1().child(t("Cerca un comando", "Find a command"))).child(div().px_1p5().rounded(px(5.)).bg(cx.theme().muted).text_xs().child("Ctrl K"))
                        .on_click(cx.listener(|w, _, window, cx| w.palette(window, cx)))))
                .when(!wide && !least, |h| h.child(Button::new("comandi-icona").ghost().small().icon(Icon::new(I::Search)).accessibility_label(t("Cerca un comando", "Find a command")).tooltip(t("Cerca un comando (Ctrl+K)", "Find a command (Ctrl+K)")).on_click(cx.listener(|w, _, window, cx| w.palette(window, cx)))))
                .when(!few, |h| h.child(Popover::new("aspetto").anchor(Anchor::TopRight).trigger(Button::new("aspetto-apri").ghost().small().icon(Icon::new(I::Palette)).accessibility_label(t("Aspetto", "Look")).tooltip(t("Aspetto: vetro, tema, testi", "Look: glass, theme, text size")))
                    .content(move |_, _, cx| Self::look_panel(&look, cx))))
                .when(doc.is_some(), |h| h
                    .when(!least, |h| h.child(Self::tool_button("annulla", Cmd::Undo, cx).disabled(!undo)))
                    .when(!few, |h| h.child(Self::tool_button("ripeti", Cmd::Redo, cx).disabled(!redo)).child(Self::tool_button("stampa", Cmd::Print, cx)))
                    .child(Button::new("salva").primary().small().icon(Icon::new(I::Save)).when(wide, |b| b.label(t("Salva", "Save"))).accessibility_label(t("Salva", "Save")).tooltip(if modified { t("Salva (Ctrl+S)", "Save (Ctrl+S)") } else { t("Nessuna modifica da salvare", "Nothing to save") }).disabled(!modified).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Save, window, cx)))))
                // in poco spazio ciò che si usa meno sta qui, non sparisce
                .when(few, |h| h.child(Button::new("titolo-altro").ghost().small().icon(Icon::new(I::Ellipsis)).accessibility_label(t("Altro", "More")).tooltip(t("Altro", "More")).dropdown_menu({
                    let (ws, any) = (cx.entity(), doc.is_some());
                    move |m, _, cx| {
                        let m = if least { m.item(entry(&ws, Cmd::Open, None, cx)).item(entry(&ws, Cmd::Palette, None, cx)).separator() } else { m };
                        let m = if least && any { m.item(entry(&ws, Cmd::Undo, None, cx).disabled(!undo)) } else { m };
                        let m = if any { m.item(entry(&ws, Cmd::Redo, None, cx).disabled(!redo)).item(entry(&ws, Cmd::Print, None, cx)).separator() } else { m };
                        m.item(entry(&ws, Cmd::Look, None, cx)).item(entry(&ws, Cmd::Customise, None, cx))
                    }
                }))),
        )
    }
    /// La colonna quando non c'è posto: le stesse voci, in un menu.
    fn areas_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (ws, areas, now, home, custom) = (cx.entity(), bar::areas(&self.layout), self.mode, self.home, self.custom);
        let label = t("Aree di lavoro", "Work areas");
        div().occlude().flex_shrink_0().child(Button::new("aree-menu").ghost().small().icon(Icon::new(if home { I::House } else { now.icon() })).accessibility_label(label).tooltip(label).dropdown_menu(move |m, window, cx| {
            let m = m.scrollable(true).max_h(window.viewport_size().height * 0.8).item(entry(&ws, Cmd::Home, None, cx).checked(home && !custom)).separator();
            areas.iter().fold(m, |m, a| m.item(entry(&ws, Cmd::Mode(*a), Some(a.label()), cx).checked(!home && *a == now))).separator()
                .item(entry(&ws, Cmd::Customise, None, cx).checked(home && custom)).item(entry(&ws, Cmd::Assistant, None, cx))
        }))
    }

    // ---- colonna delle aree ----

    /// Larghezza che la colonna occupa davvero: aperta, passa sopra il documento senza spostarlo.
    pub(crate) fn rail_width(&self) -> Rems {
        rems(if self.layout.labels { 9.0 } else { 3.4 })
    }
    fn rail(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let (muted, border, ink) = (cx.theme().muted_foreground, cx.theme().border, cx.theme().foreground);
        let areas = bar::areas(&self.layout);
        let fixed = self.layout.labels;
        let whole: SharedString = "colonna".into();
        ui::set_glow(&whole, self.rail_open || self.zones[0].contains_focused(window, cx));
        let open = if fixed { 1.0 } else { ui::glow(&whole, window, cx) };
        let view = window.current_view();
        // undici voci devono starci anche in una finestra bassa
        let high = (window.viewport_size().height / window.rem_size() - 6.0) / (areas.len() as f32 + 3.6);
        let row = high.clamp(1.9, 2.55 * ui::room());
        let item = |id: &'static str, icon: I, label: &'static str, key: String, on: bool, h: Hsla, window: &mut Window, cx: &App| {
            let k: SharedString = format!("area-{id}").into();
            let g = ui::glow(&k, window, cx);
            let c = if on || g > 0.4 { h } else { muted };
            press(id, if key.is_empty() { label.to_string() } else { format!("{label} ({})", keys(&key)) }, Some(on), h, cx).relative().w_full().h(rems(row)).flex().items_center().rounded(rems(0.7)).overflow_hidden()
                .bg(h.opacity(if on { 0.16 } else { 0.0 } + 0.10 * g))
                .child(div().w(rems(2.55)).flex_shrink_0().flex().justify_center().child(Icon::new(icon).size(rems(1.15 + 0.4 * g)).text_color(c)))
                .when(open > 0.05, |e| e.child(div().flex_1().min_w_0().opacity(open).whitespace_nowrap().text_size(rems(0.9 + 0.08 * g)).text_color(if on { h } else { ink }).when(on || g > 0.4, |e| e.font_weight(FontWeight::SEMIBOLD)).child(label))
                    .child(div().pr_2().opacity(open * g).text_xs().text_color(muted).child(keys(&key))))
                .on_hover(move |on, _, cx| if ui::set_glow(&k, *on) { cx.notify(view) })
        };
        let line = || div().h(px(1.)).mx_2().my_1().flex_shrink_0().bg(border);
        let blue = hue(Mode::Read, dark);
        let doc = self.doc().filter(|_| !self.home);
        let list = areas.into_iter().map(|m| {
            let ws = cx.weak_entity();
            item(m.label(), m.icon(), m.label(), spec(Cmd::Mode(m)).key, !self.home && m == self.mode && !self.showing(Panel::Assistant), hue(m, dark), window, cx).on_click(cx.listener(move |w, _, window, cx| w.run(Cmd::Mode(m), window, cx)))
                .context_menu(move |menu, _, _| {
                    let act = |label: &'static str, icon: I, f: fn(&mut Layout, &str)| { let ws = ws.clone(); PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, _, cx| { let _ = ws.update(cx, |w, cx| w.arrange(|l| { let v: Vec<String> = bar::areas(l).into_iter().map(|m| bar::key(Cmd::Mode(m))).collect(); l.areas = v; f(l, &bar::key(Cmd::Mode(m))) }, cx)); }) };
                    let all = ws.clone();
                    menu.item(act(t("Sposta su", "Move up"), I::ArrowUp, |l, k| bar::shift(&mut l.areas, k, -1))).item(act(t("Sposta giù", "Move down"), I::ArrowDown, |l, k| bar::shift(&mut l.areas, k, 1)))
                        .item(act(t("Nascondi l'area", "Hide area"), I::EyeOff, |l, k| if l.areas.len() > 1 { l.areas.retain(|a| a != k) })).separator()
                        .item(PopupMenuItem::new(t("Personalizza…", "Customise…")).icon(Icon::new(I::SlidersHorizontal)).on_click(move |_, window, cx| { let _ = all.update(cx, |w, cx| w.run(Cmd::Customise, window, cx)); }))
                })
        }).collect::<Vec<_>>();
        let home = item("home", I::House, "Home", spec(Cmd::Home).key, self.home && !self.custom, blue, window, cx).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Home, window, cx)));
        let custom = item("personalizza", I::SlidersHorizontal, t("Personalizza", "Customise"), spec(Cmd::Customise).key, self.home && self.custom, blue, window, cx).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Customise, window, cx)));
        let ask = item("assistente", I::Sparkles, t("Assistente", "Assistant"), spec(Cmd::Assistant).key, self.showing(Panel::Assistant) && !self.home, blue, window, cx).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Assistant, window, cx)));
        let body = v_flex().id("aree").role(Role::Navigation).aria_label(t("Aree di lavoro", "Work areas")).track_focus(&self.zones[0]).w_full().min_h_0().overflow_y_scroll().p(rems(0.4)).gap(px(1.))
            .child(home).child(line()).children(list).child(line()).child(custom).child(ask)
            // un attimo di attesa: attraversare la colonna per andare altrove non deve aprirla
            .on_hover(cx.listener(|w, on: &bool, window, cx| {
                w.rail_over = *on;
                if !*on { w.rail_open = false; return cx.notify() }
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(140)).await;
                    let _ = this.update(cx, |w, cx| if w.rail_over && !w.rail_open { w.rail_open = true; cx.notify() });
                }).detach();
            }));
        let (w, full) = (self.rail_width(), rems(3.4 + (12.5 - 3.4) * open));
        let base = div().relative().w(w).h_full().flex_shrink_0();
        // sospesa, alta quanto le sue voci
        let sheet = self.surface(doc.as_ref(), cx).absolute().top_0().left_0().max_h_full().flex().flex_col().child(body);
        if fixed { return base.child(sheet.w_full()) }
        base.child(deferred(sheet.w(full).when(open > 0.02, |e| e.shadow_lg())).with_priority(1))
    }

    // ---- barra dei comandi ----

    fn tool_bar(&self, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let h = self.hue(cx);
        let (border, danger) = (cx.theme().border, cx.theme().danger);
        let specs = commands::list();
        let (tool, marks, two, night, fit, picking) = { let d = d.read(cx); (d.tool, d.marks.len(), d.two_up, d.night, d.fit, self.grid.is_some()) };
        let on = |c: Cmd| match c {
            Cmd::Tool(k) => k == tool && !picking,
            Cmd::TwoUp => two,
            Cmd::Night => night,
            Cmd::FitWidth => fit == crate::doc::Fit::Width,
            Cmd::FitPage => fit == crate::doc::Fit::Page,
            Cmd::Op(Op::Export) => true,
            Cmd::ReadAloud => self.reading.is_some(),
            _ => false,
        };
        let shown = bar::shown(self.mode, &self.layout);
        // una riga sola, sempre: prima cedono i nomi, poi un po' di spazio, poi gli ultimi comandi vanno nel menu
        let plan = self.plan();
        let rem = f32::from(window.rem_size());
        let px_ = |v: f32| v / rem;
        let corners = [(plan.left, Edge::Left), (plan.right, Edge::Right)].into_iter().filter(|x| x.0 == Side::Corner).map(|x| x.1).collect::<Vec<_>>();
        let room = plan.page - 1.0 - (1.25 + px_(6.0)) - corners.len() as f32 * (2.1 + px_(16.0));
        let more = 2.0;
        let sep = 0.5 + px_(1.0);
        let named: Vec<Vec<f32>> = if self.layout.labels {
            let mut style = window.text_style();
            style.font_weight = FontWeight::SEMIBOLD;
            shown.iter().map(|g| g.iter().map(|i| (px_(f32::from(window.text_system().shape_line(i.1.into(), px(rem * 0.75), &[style.to_run(i.1.len())], None).width)) + 0.6 + px_(2.0)).max(3.7 * ui::room())).collect()).collect()
        } else { Vec::new() };
        // lo strumento in uso e «Applica» restano sempre in vista
        let keep: Vec<usize> = shown.iter().flatten().enumerate().filter(|(_, i)| matches!(i.0, Cmd::Tool(_)) && on(i.0) || i.0 == Cmd::Op(Op::ApplyRedaction) && marks > 0).map(|x| x.0).collect();
        let whole = |v: &[Vec<f32>]| adapt::bar(room - more, v, sep, 0.0, &keep).iter().all(|x| *x);
        let names = self.layout.labels && whole(&named);
        let tiles = |side: f32| shown.iter().map(|g| vec![side; g.len()]).collect::<Vec<_>>();
        let full = 2.5 * ui::room();
        // per il tocco i bersagli non si stringono
        let side = if names || ui::style().density == Density::Large || whole(&tiles(full)) { full } else { full * 0.88 };
        let seen = if names { vec![true; shown.iter().flatten().count()] } else { adapt::bar(room - more, &tiles(side), sep, 0.0, &keep) };
        let mut seen = seen.into_iter();
        let mut hidden: Vec<Vec<bar::Item>> = Vec::new();
        let shown = shown.into_iter().filter_map(|g| {
            let (a, b): (Vec<_>, Vec<_>) = g.into_iter().partition(|_| seen.next().unwrap_or(true));
            if !b.is_empty() { hidden.push(b) }
            (!a.is_empty()).then_some(a)
        }).collect::<Vec<_>>();
        let last = shown.len().saturating_sub(1);
        let (ws, mode) = (cx.entity(), self.mode);
        let groups = shown.into_iter().enumerate().map(|(gi, g)| {
            h_flex().flex_shrink_0().when(gi != last, |e| e.pr_1().mr_1().border_r_1().border_color(border)).children(g.into_iter().map(|(c, label)| {
                let s = specs.iter().find(|s| s.cmd == c);
                let apply = c == Cmd::Op(Op::ApplyRedaction) && marks > 0;
                let label: SharedString = if apply { format!("{label} ({marks})").into() } else { label.into() };
                let ws = ws.downgrade();
                Tile { icon: s.map_or(I::Circle, |s| s.icon.clone()), tip: s.map_or(label.clone(), tip), key: s.map_or(String::new(), |s| keys(&s.key)), label, names, side, on: on(c), hue: if apply { danger } else { h } }.draw(SharedString::from(bar::key(c)), window, cx)
                    .on_click(cx.listener(move |w, _, window, cx| w.press_tool(c, window, cx)))
                    .context_menu(move |m, _, _| {
                        let act = |label: &'static str, icon: I, f: fn(&mut Vec<String>, &str)| { let ws = ws.clone(); PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, _, cx| { let _ = ws.update(cx, |w, cx| w.change_bar(mode, |v| f(v, &bar::key(c)), cx)); }) };
                        m.item(act(t("Sposta a sinistra", "Move left"), I::ArrowLeft, |v, k| bar::shift(v, k, -1))).item(act(t("Sposta a destra", "Move right"), I::ArrowRight, |v, k| bar::shift(v, k, 1))).separator()
                            .item(act(t("Togli dalla barra", "Remove from bar"), I::EyeOff, |v, k| v.retain(|x| x != k)))
                    })
            }).collect::<Vec<_>>())
        }).collect::<Vec<_>>();
        let menu = cx.entity().downgrade();
        let on_bar = bar::flat(mode, &self.layout);
        let all_names = self.layout.labels;
        // larga quanto i comandi che contiene
        let body = h_flex().px_1().py(px(3.)).gap_1().items_center()
            .child(h_flex().id("barra").role(Role::Toolbar).aria_label(mode.label()).track_focus(&self.zones[1]).map(Self::ring(cx)).flex_shrink_0().children(groups))
            .when(!hidden.is_empty(), |b| b.child(Self::more_button(cx.entity(), hidden.clone(), hidden.iter().flatten().map(|i| on(i.0)).collect())))
            .when(hidden.is_empty(), |b| b.child(Button::new("barra-scelte").ghost().small().icon(Icon::new(I::SlidersHorizontal)).accessibility_label(t("Personalizza la barra", "Customise the bar")).tooltip(t("Personalizza la barra", "Customise the bar")).dropdown_menu(move |m, _, _| {
                let m = bar::groups(mode).into_iter().flatten().fold(m, |m, (c, label)| {
                    let (k, ws) = (bar::key(c), menu.clone());
                    m.item(PopupMenuItem::new(label).checked(on_bar.contains(&k)).on_click(move |_, _, cx| { let k = k.clone(); let _ = ws.update(cx, |w, cx| w.change_bar(mode, |v| if v.contains(&k) { v.retain(|h| *h != k) } else { v.push(k) }, cx)); }))
                });
                let (a, b, add, back) = (menu.clone(), menu.clone(), menu.clone(), menu.clone());
                let m = m.separator().item(PopupMenuItem::new(t("Aggiungi un altro comando…", "Add another command…")).icon(Icon::new(I::Plus)).on_click(move |_, window, cx| { let _ = add.update(cx, |w, cx| w.add_to_bar(mode, window, cx)); }))
                    .item(PopupMenuItem::new(t("Riporta com'era questa barra", "Reset this bar")).icon(Icon::new(I::RotateCcw)).on_click(move |_, _, cx| { let _ = back.update(cx, |w, cx| w.arrange(|l| { l.bars.remove(&bar::key(Cmd::Mode(mode))); }, cx)); }));
                m.separator().item(PopupMenuItem::new(t("Nomi sempre visibili", "Names always visible")).checked(all_names).on_click(move |_, window, cx| { let _ = a.update(cx, |w, cx| w.run(Cmd::Names, window, cx)); }))
                    .item(PopupMenuItem::new(t("Ripristina la disposizione", "Reset the layout")).icon(Icon::new(I::RotateCcw)).on_click(move |_, window, cx| { let _ = b.update(cx, |w, cx| w.run(Cmd::ResetLayout, window, cx)); }))
            })));
        let pill = if self.glass() { self.surface(Some(d).filter(|_| self.grid.is_none()), cx) } else { div().occlude().rounded(R).border_1().border_color(border).bg(cx.theme().popover).shadow_md() };
        let corner = |e: Edge, cx: &mut Context<Self>| corners.contains(&e).then(|| self.corner_view(e, side, cx));
        let (before, after) = (corner(Edge::Left, cx), corner(Edge::Right, cx));
        h_flex().w_full().flex_shrink_0().justify_center().gap_2().when(corners.is_empty(), |e| e.px_2()).children(before).child(h_flex().flex_1().min_w_0().justify_center().child(pill.child(body))).children(after)
    }
    /// I comandi che non stanno sulla barra, con nome, tasti e segno se sono in uso.
    fn more_button(ws: Entity<Self>, hidden: Vec<Vec<bar::Item>>, on: Vec<bool>) -> impl IntoElement {
        let label = t("Altri comandi", "More commands");
        Button::new("barra-altri").ghost().small().icon(Icon::new(I::Ellipsis)).accessibility_label(label).tooltip(label).dropdown_menu(move |m, window, cx| {
            let mut on = on.iter();
            let m = hidden.iter().fold(m.scrollable(true).max_h(window.viewport_size().height * 0.7), |m, g| g.iter().fold(m, |m, (c, _)| {
                let (c, w) = (*c, ws.downgrade());
                let s = spec(c);
                m.item(PopupMenuItem::new(tip(&s)).icon(Icon::new(s.icon)).checked(*on.next().unwrap_or(&false)).on_click(move |_, window, cx| { let _ = w.update(cx, |w, cx| w.press_tool(c, window, cx)); }))
            }).separator());
            m.item(entry(&ws, Cmd::Customise, Some(t("Personalizza la barra…", "Customise the bar…")), cx))
        })
    }

    // ---- pannelli ----

    /// Si trascina, si sposta con le frecce, con un doppio clic torna com'era.
    pub(crate) fn edge(&self, e: Edge, cx: &mut Context<Self>) -> impl IntoElement {
        let h = cx.theme().primary;
        let flat = e == Edge::Bottom;
        div().id(("bordo", e as usize)).role(Role::Splitter).aria_label(t("Larghezza del pannello", "Panel width")).tab_index(0).absolute().occlude().rounded_full()
            // sta nello spazio fra il pannello e la pagina
            .map(|d| match e { Edge::Left => d.right(px(-7.)).top_0().bottom_0().w(px(6.)).cursor_col_resize(), Edge::Right => d.left(px(-7.)).top_0().bottom_0().w(px(6.)).cursor_col_resize(), Edge::Bottom => d.top(px(-7.)).left_0().right_0().h(px(6.)).cursor_row_resize() })
            .hover(move |s| s.bg(h.opacity(0.25))).focus_visible(move |s| s.bg(h.opacity(0.45)))
            .on_drag(Border(e), |e, _, _, cx| { let e = *e; cx.new(|_| e) })
            .on_click(cx.listener(move |w, c: &ClickEvent, _, cx| if c.click_count() == 2 { let d = Layout::default(); w.arrange(|l| match e { Edge::Left => l.left_width = d.left_width, Edge::Right => l.right_width = d.right_width, Edge::Bottom => l.bottom_height = d.bottom_height }, cx) }))
            .on_key_down(cx.listener(move |w, k: &KeyDownEvent, _, cx| {
                let by = match (k.keystroke.key.as_str(), flat) { ("left", false) | ("down", true) => -16.0, ("right", false) | ("up", true) => 16.0, _ => return };
                w.arrange(|l| match e {
                    Edge::Left => l.left_width = (l.left_width + by).clamp(LEFT.start, LEFT.end),
                    Edge::Right => l.right_width = (l.right_width - by).clamp(RIGHT.start, RIGHT.end),
                    Edge::Bottom => l.bottom_height = (l.bottom_height + by).clamp(BOTTOM.start, BOTTOM.end),
                }, cx);
                cx.stop_propagation();
            }))
    }

    // ---- stato ----

    fn status(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> impl IntoElement {
        let (pages, page, zoom) = { let d = d.read(cx); (d.pages.len(), d.current_page() + 1, (d.zoom * 72.0 / 96.0 * 100.0).round()) };
        let (first, last) = d.read(cx).ends();
        let ws = cx.entity();
        // in pochissimo spazio restano pagina e ingrandimento
        let full = self.plan().page >= 18.0;
        let body = h_flex().p_0p5().gap_0p5()
            .when(full, |b| b.child(Button::new("su").ghost().small().icon(Icon::new(I::ChevronUp)).accessibility_label(t("Pagina precedente", "Previous page")).tooltip(t("Pagina precedente", "Previous page")).disabled(first).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Left, window, cx)))))
            .child(Button::new("pagina").ghost().small().label(format!("{page} / {pages}")).tooltip(t("Vai alla pagina (Ctrl+G)", "Go to page (Ctrl+G)")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::GoTo, window, cx))))
            .when(full, |b| b.child(Button::new("giu").ghost().small().icon(Icon::new(I::ChevronDown)).accessibility_label(t("Pagina successiva", "Next page")).tooltip(t("Pagina successiva", "Next page")).disabled(last).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Right, window, cx)))))
            .child(div().w(px(1.)).h(px(18.)).mx_1().bg(cx.theme().border))
            .when(full, |b| b.child(Self::tool_button("meno", Cmd::ZoomOut, cx).icon(Icon::new(I::Minus))))
            .child(Button::new("zoom").ghost().small().label(format!("{zoom}%")).tooltip(t("Ingrandimento", "Zoom")).dropdown_menu(move |m, _, cx| {
                [Cmd::FitWidth, Cmd::FitPage, Cmd::ZoomActual, Cmd::TwoUp, Cmd::TurnView, Cmd::Night].into_iter().fold(m, |m, c| m.item(entry(&ws, c, None, cx)))
            }))
            .when(full, |b| b.child(Self::tool_button("piu", Cmd::ZoomIn, cx).icon(Icon::new(I::Plus))));
        let r = px(12.);
        if self.glass() { self.pane(Some(d), r, cx).child(body) } else { div().occlude().rounded(r).border_1().border_color(cx.theme().border).bg(cx.theme().popover).shadow_md().child(body) }
    }

    // ---- menu sul documento ----

    pub(crate) fn page_menu(ws: &WeakEntity<Self>, m: PopupMenu, cx: &App) -> PopupMenu {
        let Some(ws) = ws.upgrade() else { return m };
        let w = ws.read(cx);
        let Some(d) = w.doc() else { return m };
        let r = d.read(cx);
        let add = |m: PopupMenu, l: &[(Cmd, Option<&'static str>)]| l.iter().fold(m, |m, (c, s)| m.item(entry(&ws, *c, *s, cx)));
        if let Some(i) = r.marked {
            let (a, b) = (d.clone(), d.clone());
            return m.item(PopupMenuItem::new(t("Togli questo segno", "Remove this mark")).icon(Icon::new(I::X)).on_click(move |_, _, cx| a.update(cx, |d, cx| d.unmark(i, cx))))
                .item(PopupMenuItem::new(t("Togli tutti i segni", "Remove all marks")).icon(Icon::new(I::ListX)).on_click(move |_, _, cx| b.update(cx, |d, cx| d.set_marks(Vec::new(), cx)))).separator()
                .item(entry(&ws, Cmd::Op(Op::ApplyRedaction), None, cx));
        }
        if let Some((page, id)) = r.selected {
            let (a, b) = (d.clone(), d.clone());
            return m.item(PopupMenuItem::new(t("Modifica il commento", "Edit comment")).icon(Icon::new(I::SquarePen)).on_click(move |_, _, cx| a.update(cx, |d, cx| d.edit_comment(page, id, cx))))
                .item(PopupMenuItem::new(t("Elimina", "Delete")).icon(Icon::new(I::Trash)).on_click(move |_, _, cx| b.update(cx, |d, cx| d.delete_selected(cx))));
        }
        if r.picture.is_some() {
            return add(m, &[(Cmd::Op(Op::SwapPicture), Some(t("Sostituisci…", "Replace…"))), (Cmd::Op(Op::TurnPicture), Some(t("Ruota", "Rotate"))), (Cmd::Op(Op::SavePicture), Some(t("Salva come file…", "Save as file…"))), (Cmd::Delete, Some(t("Elimina", "Delete")))]);
        }
        if r.selected_text().is_some() {
            let m = add(m, &[(Cmd::Copy, None)]).separator();
            let m = add(m, &[(Cmd::Tool(Tool::Highlight), None), (Cmd::Tool(Tool::Underline), None), (Cmd::Tool(Tool::Strike), None)]).separator();
            return add(m, &[(Cmd::Find, Some(t("Cerca nel documento", "Find in document"))), (Cmd::Tool(Tool::RedactText), Some(t("Segna da censurare", "Mark for redaction"))), (Cmd::Assistant, Some(t("Chiedi all'assistente", "Ask the assistant")))]);
        }
        let note = d.clone();
        let m = m.item(PopupMenuItem::new(t("Aggiungi una nota qui", "Add a note here")).icon(Icon::new(I::MessageSquare)).on_click(move |_, _, cx| note.update(cx, |d, cx| { d.load_editor(cx); d.note_here(cx) })));
        let m = add(m, &[(Cmd::SelectPage, None)]).separator();
        let m = add(m, &[(Cmd::Page(PageAct::Right), Some(t("Ruota la pagina", "Rotate page"))), (Cmd::Page(PageAct::Extract), Some(t("Estrai la pagina…", "Extract page…"))), (Cmd::Page(PageAct::Delete), Some(t("Elimina la pagina", "Delete page")))]).separator();
        add(m, &[(Cmd::FitWidth, None), (Cmd::FitPage, None), (Cmd::Print, None)])
    }

    pub(crate) fn empty(s: &'static str, cx: &App) -> AnyElement {
        div().p_4().text_sm().text_color(cx.theme().muted_foreground).child(s).into_any_element()
    }
    pub(crate) fn thumbs_panel(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> impl IntoElement {
        let (n, cur) = { let d = d.read(cx); (d.pages.len(), d.current_page()) };
        // l'elenco segue la pagina che si legge, ma non se lo si sta scorrendo
        if self.thumb_at.replace(cur) != cur {
            self.thumbs.scroll_to_item(cur, ScrollStrategy::Nearest);
        }
        let (d, ws) = (d.clone(), cx.weak_entity());
        uniform_list("miniature", n, move |r: Range<usize>, _, cx| {
            let (accent, border, muted) = (cx.theme().primary, cx.theme().border, cx.theme().muted_foreground);
            if d.read(cx).thumbs != r {
                let d = d.clone();
                let r = r.clone();
                cx.defer(move |cx| d.update(cx, |d, cx| { d.thumbs = r; cx.notify(); }));
            }
            let cur = d.read(cx).current_page();
            r.map(|i| {
                let doc = d.read(cx);
                let s = doc.pages[i].size;
                let s = if doc.turn % 2 == 0 { s } else { (s.1, s.0) };
                let k = 150.0 / s.0.max(s.1);
                let img = doc.thumb(i);
                let d = d.clone();
                v_flex().id(("miniatura", i)).h(px(186.)).w_full().items_center().justify_center().gap_1().cursor_pointer()
                    .child(div().w(px(s.0 * k)).h(px(s.1 * k)).bg(white()).border_2().rounded(px(3.)).border_color(if i == cur { accent } else { border }).when_some(img, |e, i| e.child(gpui_kit::img(i).size_full())))
                    .child(div().text_xs().text_color(if i == cur { accent } else { muted }).child(format!("{}", i + 1)))
                    .on_click(move |_, _, cx| d.update(cx, |d, cx| d.jump(i, None, cx)))
                    .context_menu({ let ws = ws.clone(); move |m, _, _| PageAct::ALL.into_iter().fold(m, |m, a| {
                        let ws = ws.clone();
                        m.item(PopupMenuItem::new(a.label()).icon(Icon::new(a.icon())).on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| w.page_act(a, vec![i], window, cx)); }))
                    }) })
            }).collect::<Vec<_>>()
        }).track_scroll(&self.thumbs).size_full()
    }
    pub(crate) fn outline_panel(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let n = d.read(cx).outline.len();
        let tools = h_flex().px_2().pb_1().gap_1()
            .child(Button::new("segna").outline().small().icon(Icon::new(I::BookmarkPlus)).label(t("Aggiungi", "Add")).tooltip(t("Segnalibro sulla pagina che leggi (Ctrl+D)", "Bookmark the page you are reading (Ctrl+D)")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::AddBookmark, window, cx))));
        if n == 0 {
            return v_flex().pb_3().child(Self::empty(t("Questo documento non ha un indice.", "This document has no outline."), cx)).child(tools).child(h_flex().px_2().child(Button::new("dai-titoli").outline().small().icon(Icon::new(I::ListTree)).label(t("Crealo dai titoli", "Make from headings")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Op(Op::AutoOutline), window, cx))))).into_any_element();
        }
        let (d, ws) = (d.clone(), cx.weak_entity());
        v_flex().size_full().child(tools).child(uniform_list("indice", n, move |r: Range<usize>, _, cx| {
            let (hover, muted) = (cx.theme().list_hover, cx.theme().muted_foreground);
            r.filter(|i| *i < d.read(cx).outline.len()).map(|i| {
                let o = d.read(cx).outline[i].clone();
                let (d, menu, ws) = (d.clone(), d.clone(), ws.clone());
                h_flex().id(("voce", i)).role(Role::TreeItem).aria_label(o.title.clone()).aria_level(o.level as usize + 1).w_full().h(rems(1.75)).pl(px(12. + 12. * o.level.min(8) as f32)).pr_2().gap_2().text_sm().hover(move |s| s.bg(hover))
                    .child(div().flex_1().min_w_0().truncate().child(o.title)).when_some(o.page, |e, p| e.child(div().text_xs().text_color(muted).child(format!("{}", p + 1))))
                    .on_click(move |_, _, cx| if let Some(p) = o.page { d.update(cx, |d, cx| d.jump(p as usize, o.y, cx)) })
                    .context_menu(move |m, _, _| {
                        let (a, b, c, d1, d2, d3) = (ws.clone(), ws.clone(), ws.clone(), menu.clone(), menu.clone(), menu.clone());
                        m.item(PopupMenuItem::new(t("Rinomina…", "Rename…")).icon(Icon::new(I::SquarePen)).on_click(move |_, window, cx| { let _ = a.update(cx, |w, cx| w.rename_bookmark(d1.clone(), i, window, cx)); }))
                            .item(PopupMenuItem::new(t("Aggiungi sotto…", "Add below…")).icon(Icon::new(I::BookmarkPlus)).on_click(move |_, window, cx| { let _ = b.update(cx, |w, cx| w.bookmark(d2.clone(), Some(i), window, cx)); }))
                            .item(PopupMenuItem::new(t("Elimina con le sotto-voci", "Delete with sub-entries")).icon(Icon::new(I::Trash)).on_click(move |_, _, cx| { let _ = c.update(cx, |_, cx| d3.update(cx, |d, cx| d.apply(cx, move |e| e.run("Elimina segnalibro", |tx| { let id = turbopdf_cos::extras::outline(tx.doc()).get(i).map(|b| b.id).ok_or_else(|| anyhow::anyhow!("segnalibro"))?; turbopdf_cos::extras::remove_bookmark(tx, id) }), |_, _, _| ()))); }))
                    })
            }).collect::<Vec<_>>()
        }).flex_1()).into_any_element()
    }
    pub(crate) fn extras_panel(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hue(cx);
        let (files, layers, ready) = { let d = d.read(cx); (d.attachments.clone(), d.layers.clone(), d.properties.is_some()) };
        let mut v: Vec<AnyElement> = vec![ui::caption(t("Allegati", "Attachments"), cx).into_any_element()];
        if !ready { v.push(div().text_sm().child(t("Leggo il documento…", "Reading the document…")).into_any_element()) }
        for (i, a) in files.into_iter().enumerate() {
            let (save, del, data, name) = (d.clone(), d.clone(), a.data, a.name.clone());
            let ws = cx.weak_entity();
            v.push(ui::row(("allegato", i), I::File, a.name, if a.note.is_empty() { format!("{} KB", a.size.div_ceil(1024)) } else { a.note }, false, h, cx)
                .on_click(cx.listener(move |_, _, window, cx| Self::save_attachment(save.clone(), data, name.clone(), window, cx)))
                .context_menu(move |m, _, _| {
                    let (ws, del) = (ws.clone(), del.clone());
                    m.item(PopupMenuItem::new(t("Togli dal documento", "Remove from document")).icon(Icon::new(I::Trash)).on_click(move |_, _, cx| { let _ = ws.update(cx, |_, cx| del.update(cx, |d, cx| d.apply(cx, move |e| e.run("Togli allegato", |tx| turbopdf_cos::extras::detach(tx, data)), |_, _, _| ()))); }))
                }).into_any_element());
        }
        v.push(Button::new("allega").outline().small().icon(Icon::new(I::Plus)).label(t("Allega un file", "Attach a file")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Op(Op::Attach), window, cx))).into_any_element());
        if !layers.is_empty() {
            v.push(ui::caption(t("Livelli", "Layers"), cx).into_any_element());
            v.extend(layers.into_iter().enumerate().map(|(i, l)| {
                let (d, id, on) = (d.clone(), l.id, l.on);
                ui::row(("livello", i), if on { I::Eye } else { I::EyeOff }, l.name, if on { t("Visibile", "Visible") } else { t("Nascosto", "Hidden") }, false, h, cx).aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .on_click(move |_, _, cx| d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Livelli", |tx| turbopdf_cos::extras::show_layer(tx, id, !on)), |_, _, _| ()))).into_any_element()
            }));
        }
        div().id("allegati").size_full().overflow_y_scroll().child(v_flex().px_2().pb_3().gap_1p5().children(v)).into_any_element()
    }
    /// Un allegato può essere un programma: si salva dove si sceglie, non si apre mai da qui.
    fn save_attachment(d: Entity<Doc>, data: turbopdf_cos::ObjectId, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let (dir, edit) = { let d = d.read(cx); (d.path.parent().map(std::path::PathBuf::from).unwrap_or_default(), d.edit.clone()) };
        let safe: String = name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { ' ' } else { c }).collect();
        let rx = cx.prompt_for_new_path(&dir, Some(safe.trim()));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(to))) = rx.await else { return };
            let _ = this.update_in(cx, |w, window, cx| w.work(t("Salvo l'allegato", "Saving attachment"), window, cx, move |_| {
                let (b, _) = futures::executor::block_on(edit.run(move |e| turbopdf_cos::extras::attachment_bytes(e.doc(), data)))??;
                turbopdf_core::store::write(&to, &b)?;
                turbopdf_win::system::from_outside(&to);
                Ok((t("Allegato salvato", "Attachment saved").into(), None))
            }));
        }).detach();
    }
    pub(crate) fn comments_panel(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let n = d.read(cx).comments.len();
        if n == 0 {
            return Self::empty(if d.read(cx).busy > 0 { t("Carico i commenti…", "Loading comments…") } else { t("Nessun commento.", "No comments.") }, cx);
        }
        let d = d.clone();
        uniform_list("commenti", n, move |r: Range<usize>, _, cx| {
            let (hover, muted) = (cx.theme().list_hover, cx.theme().muted_foreground);
            r.map(|i| {
                let doc = d.read(cx);
                let (page, c) = &doc.comments[i];
                let (page, id, y) = (*page as usize, c.id, c.rect.t);
                let [r, g, b] = c.color;
                let title = if c.contents.is_empty() { kind_label(&c.kind).to_string() } else { c.contents.replace('\n', " ") };
                let sub = format!("{} {} · {}", t("p.", "p."), page + 1, format!("{} {}", c.author, c.date).trim());
                let d = d.clone();
                h_flex().id(("commento", i)).h(px(48.)).px_3().gap_2().cursor_pointer().hover(move |s| s.bg(hover))
                    .child(div().size(px(10.)).rounded_full().flex_shrink_0().bg(Rgba { r, g, b, a: 1.0 }))
                    .child(v_flex().min_w_0().child(div().text_sm().truncate().child(title)).child(div().text_xs().text_color(muted).truncate().child(sub)))
                    .on_click(move |e, _, cx| d.update(cx, |d, cx| {
                        d.selected = Some((page, id));
                        d.jump(page, Some(y + 60.0), cx);
                        if e.click_count() == 2 { d.edit_comment(page, id, cx) }
                    }))
            }).collect::<Vec<_>>()
        }).size_full().into_any_element()
    }
    pub(crate) fn search_panel(&self, d: &Entity<Doc>, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &d.read(cx).search;
        let (n, cur, running) = (s.hits.len(), s.current, s.running);
        let status = if s.query.trim().is_empty() { String::new() } else if n == 0 { if running { t("Cerco…", "Searching…").into() } else { t("Nessun risultato", "No results").into() } } else { format!("{} {} {n}{}", cur.map_or(0, |c| c + 1), t("di", "of"), if running { "…" } else { "" }) };
        let (o, doc) = (self.find_options, d.clone());
        let toggle = |id: &'static str, icon: I, tip: &'static str, on: bool, f: fn(&mut FindOptions), cx: &mut Context<Self>| Button::new(id).ghost().xsmall().icon(Icon::new(icon)).tooltip(tip).selected(on).on_click(cx.listener(move |w, _, _, cx| { f(&mut w.find_options); w.search(cx); }));
        v_flex().size_full().gap_2()
            .child(v_flex().px_3().gap_2().child(Input::new(&self.query).cleanable(true)).child(
                h_flex().gap_1()
                    .child(toggle("maiuscole", I::CaseSensitive, t("Distingui maiuscole", "Match case"), o.case, |o| o.case = !o.case, cx))
                    .child(toggle("intera", I::WholeWord, t("Parola intera", "Whole word"), o.whole_word, |o| o.whole_word = !o.whole_word, cx))
                    .child(div().flex_1().text_xs().text_color(cx.theme().muted_foreground).child(status))
                    .child(Button::new("prec").ghost().small().icon(Icon::new(I::ChevronUp)).accessibility_label(t("Precedente", "Previous")).tooltip(t("Precedente (Maiusc+F3)", "Previous (Shift+F3)")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::FindPrev, window, cx))))
                    .child(Button::new("succ").ghost().small().icon(Icon::new(I::ChevronDown)).accessibility_label(t("Successivo", "Next")).tooltip(t("Successivo (F3)", "Next (F3)")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::FindNext, window, cx)))),
            ))
            .child(uniform_list("risultati", n, move |r: Range<usize>, _, cx| {
                let (hover, muted, active) = (cx.theme().list_hover, cx.theme().muted_foreground, cx.theme().list_active);
                r.map(|i| {
                    let h = &doc.read(cx).search.hits[i];
                    let (page, ctx) = (h.page, h.context.clone());
                    let d = doc.clone();
                    v_flex().id(("trovato", i)).h(px(46.)).px_3().justify_center().cursor_pointer().when(cur == Some(i), |e| e.bg(active)).hover(move |s| s.bg(hover))
                        .child(div().text_sm().truncate().child(ctx)).child(div().text_xs().text_color(muted).child(format!("{} {}", t("p.", "p."), page + 1)))
                        .on_click(move |_, _, cx| d.update(cx, |d, cx| d.pick_hit(i, cx)))
                }).collect::<Vec<_>>()
            }).track_scroll(&self.hits).flex_1())
    }
}

impl Workspace {
    /// Contorno della zona raggiunta con F6: chi usa la tastiera deve vedere dove si trova.
    pub(crate) fn ring(cx: &App) -> impl FnOnce(Stateful<Div>) -> Stateful<Div> + use<> {
        let c = cx.theme().primary;
        move |e| e.rounded(px(10.)).border_1().border_color(transparent_black()).focus_visible(move |s| s.border_color(c))
    }
    /// Dalla barra si torna al documento: i tasti dello strumento scelto devono rispondere subito.
    fn press_tool(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        self.run(c, window, cx);
        if !matches!(c, Cmd::Find | Cmd::Assistant) && self.writing.is_none() && !window.has_active_dialog(cx) { self.refocus(window, cx) }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = std::time::Instant::now();
        window.on_next_frame(move |_, _| crate::ui::timing(started));
        let (size, rem) = (window.viewport_size(), f32::from(window.rem_size()));
        // con la finestra più stretta la scheda in uso resta in vista
        if self.view.0 != f32::from(size.width) / rem && !self.home {
            let (strip, i) = (self.strip.clone(), self.active);
            window.on_next_frame(move |window, _| { strip.scroll_to_item(i); window.refresh() });
        }
        self.view = (f32::from(size.width) / rem, f32::from(size.height) / rem, rem);
        // un cassetto che ha trovato posto accanto alla pagina non è più un cassetto
        if self.peeking.is_some_and(|e| !self.drawer(e)) { self.peeking = None }
        // chi aveva il fuoco può sparire (menu, finestre, pannelli): se dopo un altro fotogramma nessuno lo ha preso, torna al documento
        if self.lost_focus(window, cx) {
            let w = cx.weak_entity();
            window.on_next_frame(move |window, cx| { let _ = w.update(cx, |w, cx| if w.lost_focus(window, cx) { w.refocus(window, cx) }); });
        }
        let th = cx.theme();
        let dark = th.is_dark();
        let wash = match self.material {
            _ if self.tint.is_some() => { let t = self.tint.unwrap(); if self.material == Material::Solid { t.opacity(1.0) } else { t.opacity(t.a.max(0.45)) } }
            Material::Solid => th.sidebar,
            Material::Mica => th.sidebar.opacity(0.66),
            Material::Glass => th.sidebar.opacity(if dark { 0.55 } else { 0.5 }),
        };
        let root = div().id("turbo").key_context("Turbo").track_focus(&self.focus).size_full().bg(wash).text_color(th.foreground)
            .on_action(cx.listener(|w, a: &Run, window, cx| w.run(a.0, window, cx)))
            .on_drag_move(cx.listener(|w, _: &DragMoveEvent<ExternalPaths>, _, cx| if !w.dropping { w.dropping = true; cx.notify(); }))
            .on_drop(cx.listener(|w, p: &ExternalPaths, window, cx| { w.dropping = false; w.open_paths(p.paths().to_vec(), window, cx); }))
            .on_drag_move(cx.listener(|w, e: &DragMoveEvent<Border>, window, cx| {
                let (p, full, gap) = (e.event.position, window.viewport_size(), 8.0);
                let rail = f32::from(w.rail_width().to_pixels(window.rem_size()));
                // si scrive su disco solo alla fine
                match e.drag(cx).0 {
                    Edge::Right => w.layout.right_width = (f32::from(full.width - p.x) - gap).clamp(RIGHT.start, RIGHT.end),
                    Edge::Left => w.layout.left_width = (f32::from(p.x) - rail - 2.0 * gap).clamp(LEFT.start, LEFT.end),
                    Edge::Bottom => w.layout.bottom_height = (f32::from(full.height - p.y) - gap).clamp(BOTTOM.start, BOTTOM.end),
                }
                cx.notify();
            }))
            .on_drop(cx.listener(|w, _: &Border, _, cx| w.arrange(|_| (), cx)))
            .on_drag_move(cx.listener(|w, e: &DragMoveEvent<crate::write::Grip>, _, cx| { let g = *e.drag(cx); w.grip(g, e.event.position, cx) }))
            .on_drop(cx.listener(|w, _: &crate::write::Grip, _, cx| w.grip_done(cx)))
            .on_drag_move(cx.listener(|w, e: &DragMoveEvent<TabDrag>, window, cx| w.carrying(e, window, cx)))
            // il rilascio conta anche fuori dalla finestra, dove nessun elemento lo riceve. Sempre in ascolto: acceso solo durante il trascinamento, arriverebbe un fotogramma tardi
            .map(|e| { let ws = cx.weak_entity(); e.child(canvas(|_, _, _| (), move |_, _, window, _| window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| if phase == DispatchPhase::Capture && e.button == MouseButton::Left { let _ = ws.update(cx, |w, cx| { w.land_panel(cx); w.land(e.position, window, cx) }); })).absolute().size_0()) });
        if self.presenting && let Some(d) = self.doc() {
            self.free.set(None);
            d.update(cx, |d, _| { d.free = self.free.clone(); d.clear = false; d.slim = true });
            self.holes.borrow_mut().clear();
            return root.bg(black()).child(d);
        }
        let glass = self.glass();
        let title = self.title_bar(cx).into_any_element();
        let late = self.front().filter(|_| !self.home && self.doc().is_none()).cloned();
        let Some(d) = self.doc().filter(|_| !self.home) else {
            self.holes.borrow_mut().clear();
            let rail = self.plan().rail.then(|| self.rail(window, cx).into_any_element());
            let home = if let Some(d) = late { self.waiting_page(&d, cx) } else if self.custom { self.custom_page(window, cx) } else { self.home_page(window, cx) };
            let page = self.surface(None, cx).flex_1().min_w_0().h_full().child(home);
            return root.child(v_flex().size_full().child(title).child(h_flex().flex_1().min_h_0().items_stretch().gap_2().px_2().pb_2().pt(PAD).children(rail).child(page)));
        };
        let plan = self.plan();
        // la finestra essenziale lascia tutto lo spazio alla pagina
        let bare = self.compact;
        let rail = plan.rail.then(|| self.rail(window, cx).into_any_element());
        let bar = (!bare).then(|| self.tool_bar(&d, window, cx).into_any_element());
        // un lato chiuso, nascosto o senza posto lascia sempre un richiamo: da lì si riapre
        let mut side = |e: Edge, s: Side, window: &mut Window, cx: &mut Context<Self>| match s {
            Side::Beside(_) => Some(self.side_view(e, &d, window, cx)),
            Side::Strip => Some(self.strip_view(e, cx)),
            Side::Corner | Side::Gone => None,
        };
        let left = side(Edge::Left, plan.left, window, cx);
        let right = side(Edge::Right, plan.right, window, cx);
        let low = self.layout.bottom && !bare && !self.layout.dock.bottom.hide && !self.layout.dock.bottom.panels.is_empty();
        let mut bottom: Vec<AnyElement> = if low { vec![self.side_view(Edge::Bottom, &d, window, cx)] } else { Vec::new() };
        if !bare && !low && !self.layout.dock.bottom.panels.is_empty() { bottom.push(self.strip_view(Edge::Bottom, cx)) }
        if !self.showing(Panel::Pages) && self.grid.is_none() { d.update(cx, |d, _| d.thumbs = 0..0) }
        let pair = self.board().map(|b| b.panes.clone());
        let under = self.grid.is_none() && pair.is_none();
        if !under { self.free.set(None) }
        if let Some(two) = &pair {
            // ognuna occupa la sua area: niente pagine sotto i pannelli
            self.holes.borrow_mut().clear();
            for x in two { x.update(cx, |x, _| { (x.free, x.holes, x.clear, x.slim) = (Default::default(), Default::default(), glass, false) }); if *x != d { x.update(cx, |x, _| x.thumbs = 0..0) } }
        } else {
            d.update(cx, |d, _| { d.free = self.free.clone(); d.holes = self.holes.clone(); d.clear = glass; d.slim = false });
        }
        let typing = self.typing.as_ref().map(|(d, _, b, i)| {
            let o = d.read(cx).origin();
            div().absolute().left(b.left() - o.x).top(b.top() - o.y).w(b.size.width.max(px(60.))).h(b.size.height.max(px(24.))).bg(cx.theme().popover).occlude().child(Input::new(i).small().h_full())
        });
        let jobs = self.running.iter().map(|r| {
            let ((done, total), job) = (r.job.progress(), r.job.clone());
            h_flex().px_3().py_2().gap_3().rounded(px(12.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).shadow_lg().child(Spinner::new().small()).child(div().text_sm().child(if total > 1 { format!("{} {}/{total}", r.label, done.min(total)) } else { r.label.clone() }))
                .child(Button::new(SharedString::from(format!("stop-{}", r.label))).ghost().xsmall().label(t("Annulla", "Cancel")).on_click(move |_, _, _| job.cancel()))
        }).collect::<Vec<_>>();
        let busy = d.read(cx).busy > 0 && self.running.is_empty() && self.fading.is_none();
        let writing = self.writing_view(&d, window, cx);
        let quick = self.quick_bar(&d, window, cx);
        let menu = cx.weak_entity();
        let pages = {
            let d = d.clone();
            move |inside: Div| inside.child(d).children(typing).children(writing).children(quick).id("documento").context_menu(move |m, _, cx| Self::page_menu(&menu, m, cx))
        };
        let hint = self.drop_hint(cx);
        let float = v_flex().absolute().top(px(12.)).right(px(16.)).gap_2().items_end().children(jobs).when(busy, |v| v.child(h_flex().px_3().py_1p5().gap_2().rounded(px(12.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).shadow_md().text_sm().child(Spinner::new().small()).child(t("Un momento…", "One moment…"))));
        let status = self.grid.is_none().then(|| div().absolute().bottom(px(12.)).right(px(16.)).child(self.status(&d, cx)));
        let middle = div().relative().flex_1().min_w_0().h_full().on_drag_move(cx.listener(|w, e: &DragMoveEvent<TabDrag>, _, cx| w.carrying_over(e, cx)));
        let (back, middle) = if under {
            let free = self.free.clone();
            (Some(pages(div().absolute().inset_0())), middle.child(canvas(move |b, window, _| if free.get() != Some(b) { free.set(Some(b)); window.on_next_frame(|window, _| window.refresh()) }, |_, _, _, _| ()).absolute().size_full()))
        } else {
            (None, match &self.grid { Some(g) => middle.child(g.clone()), None => { let front = pages(div().size_full()).into_any_element(); middle.child(self.board_view(front, cx)) } })
        };
        // tutto è sospeso sopra il piano delle pagine, e ognuno è alto quanto gli serve
        let centre = v_flex().flex_1().min_w_0().h_full().gap_2().children(bar).child(middle.w_full().min_h_0().children(hint).child(float).children(status)).children(bottom);
        let content = div().relative().flex_1().min_h_0().bg(ui::desk(dark).opacity(if glass { 0.3 } else { 1.0 })).children(back)
            .child(h_flex().absolute().inset_0().items_start().gap_2().px_2().pb_2().pt(PAD).children(rail).children(left).child(centre).children(right));
        let welcome = (!crate::engine::settings(cx).welcomed).then(|| self.welcome_card(cx));
        ui::built(started);
        let above = self.overlays(&d, window, cx);
        let field = self.dock_field(content, cx).children(above);
        root.child(v_flex().size_full().child(title).child(field)).children(welcome)
    }
}

pub fn kind_label(k: &str) -> &'static str {
    match k {
        "Highlight" => t("Evidenziazione", "Highlight"),
        "Underline" | "Squiggly" => t("Sottolineatura", "Underline"),
        "StrikeOut" => t("Testo barrato", "Strikethrough"),
        "Ink" => t("Disegno", "Drawing"),
        "Square" => t("Rettangolo", "Rectangle"),
        "Circle" => t("Ellisse", "Ellipse"),
        "Line" => t("Linea", "Line"),
        "Stamp" => t("Timbro", "Stamp"),
        "Polygon" => t("Area", "Area"),
        _ => t("Nota", "Note"),
    }
}

