//! Schede e finestre: ordine, blocco, chiusure e riaperture, due schede affiancate, passaggi fra finestre, gruppi salvati.
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as I;
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, WindowExt as _, h_flex};
use gpui_kit::*;
use turbopdf_core::board::{Form, Frame, Zone};
use turbopdf_core::session::{Closed, Tab, Win, note_closed, slot};
use turbopdf_win::system;

use crate::commands::Cmd;
use crate::doc::Doc;
use crate::engine::{Engine, settings, update_settings};
use crate::form::{self, choice, info, text};
use crate::i18n::t;
use crate::resume;
use crate::shell::entry;
use crate::start::Request;
use crate::workspace::{First, Workspace, open_window};

/// Dopo quanto una scheda che non si guarda restituisce i tasselli; il triplo, o trenta volte tanto, per dormire.
const REST: std::time::Duration = std::time::Duration::from_secs(20);
/// Tasselli che tutte le schede nascoste di una finestra possono tenere insieme: oltre, si restituiscono senza aspettare.
const HIDDEN: usize = 256 << 20;
/// Schede guardate da poco che restano pronte più a lungo.
const WARM: usize = 6;
/// Altezza della barra del titolo: lasciare una scheda qui la riordina.
pub const TITLE: Pixels = px(46.);

/// Scheda che si sta trascinando, e dove finirebbe.
pub struct Carry {
    pub doc: Entity<Doc>,
    pub slot: Option<usize>,
    /// Sulla pagina: che cosa succede, e quale parte illuminare.
    pub zone: Option<(Zone, Frame)>,
}
#[derive(Clone)]
pub struct TabDrag(pub Entity<Doc>);
/// Ciò che segue il puntatore.
pub struct Ghost(pub SharedString);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = cx.theme();
        h_flex().h(px(32.)).max_w(rems(15.)).px_2p5().gap_1p5().rounded(px(9.)).bg(th.popover).border_1().border_color(th.primary).shadow_lg().text_sm().text_color(th.foreground)
            .child(Icon::new(I::FileText).small()).child(div().min_w_0().truncate().child(self.0.clone()))
    }
}
/// Finestre aperte tranne questa.
pub fn others(cx: &Context<Workspace>) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    let me = cx.entity_id();
    resume::live(cx).into_iter().filter(|w| w.1.entity_id() != me).collect()
}
/// Documenti con modifiche che, chiudendo queste schede, si perderebbero: uno per documento. Se un'altra vista resta aperta non si perde nulla.
pub fn unsaved(list: &[Entity<Doc>], cx: &App) -> Vec<Entity<Doc>> {
    let mut out: Vec<Entity<Doc>> = Vec::new();
    for d in list.iter().filter(|d| d.read(cx).modified) {
        let twins = d.read(cx).twins();
        if twins.iter().all(|x| list.contains(x)) && !twins.iter().any(|x| out.contains(x)) { out.push(d.clone()) }
    }
    out
}
fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl Workspace {
    pub(crate) fn index(&self, d: &Entity<Doc>) -> Option<usize> {
        self.docs.iter().position(|x| x == d)
    }
    pub(crate) fn say(&self, s: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notification(Notification::info(s), cx);
    }
    /// Vuota e senza schede in arrivo: ciò che si apre può stare qui.
    pub(crate) fn vacant(&self) -> bool {
        self.docs.is_empty()
    }
    /// Il file è già in una scheda, qui o altrove.
    pub(crate) fn already_open(&self, path: &Path, cx: &Context<Self>) -> bool {
        self.docs.iter().any(|d| d.read(cx).path == path) || others(cx).iter().any(|w| w.1.read(cx).docs.iter().any(|d| d.read(cx).path == path))
    }

    /// Si può scrivere qui? Non sopra un file aperto in un'altra scheda: resterebbe in vista il contenuto vecchio, e salvandola si cancellerebbe quello nuovo.
    pub(crate) fn may_write(&self, to: &Path, own: Option<&Path>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let same = |p: &Path| p.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
        let taken = !own.is_some_and(same) && (self.docs.iter().any(|d| same(&d.read(cx).path)) || others(cx).iter().any(|w| w.1.read(cx).docs.iter().any(|d| same(&d.read(cx).path))));
        if taken { window.push_notification(Notification::error(format!("«{}» {}", to.file_name().unwrap_or_default().to_string_lossy(), t("è aperto in una scheda: non l'ho toccato. Chiudila o scegli un altro nome.", "is open in a tab, so it was left alone. Close it or choose another name."))), cx) }
        !taken
    }

    // ---- ordine ----

    fn reorder(&mut self, f: impl FnOnce(&mut Vec<Entity<Doc>>)) {
        let front = self.front().cloned();
        f(&mut self.docs);
        if let Some(i) = front.and_then(|d| self.index(&d)) { self.active = i }
        self.strip.scroll_to_item(self.active);
    }
    /// Dove metterne una nuova.
    pub(crate) fn place_for(&self, pinned: bool, cx: &App) -> usize {
        let pins: Vec<bool> = self.docs.iter().map(|d| d.read(cx).pinned).collect();
        slot(&pins, pinned, if settings(cx).tabs.beside && !pins.is_empty() { self.active + 1 } else { pins.len() })
    }
    /// Porta una scheda prima di quella che ora sta in `to`.
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.docs.len() { return }
        let pins: Vec<bool> = self.docs.iter().enumerate().filter(|(i, _)| *i != from).map(|(_, d)| d.read(cx).pinned).collect();
        let to = slot(&pins, self.docs[from].read(cx).pinned, if to > from { to - 1 } else { to });
        self.reorder(|v| { let d = v.remove(from); v.insert(to, d) });
        cx.notify();
    }
    /// Rimette la scheda in uso al posto che aveva prima di chiuderla.
    pub(crate) fn move_back(&mut self, at: usize, cx: &mut Context<Self>) {
        let from = self.active;
        self.move_tab(from, if at > from { at + 1 } else { at }, cx);
    }
    pub(crate) fn sort_pins(&mut self, cx: &App) {
        self.reorder(|v| v.sort_by_key(|d| !d.read(cx).pinned));
    }
    pub(crate) fn pin(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) {
        d.update(cx, |d, _| d.pinned = !d.pinned);
        self.sort_pins(cx);
        cx.notify();
    }
    fn slot_at(&self, x: Pixels) -> usize {
        let off = self.strip.offset().x;
        (0..self.docs.len()).filter(|i| self.strip.bounds_for_item(*i).is_some_and(|b| b.center().x + off < x)).count()
    }

    // ---- trascinamento ----

    pub(crate) fn carrying(&mut self, e: &DragMoveEvent<TabDrag>, window: &mut Window, cx: &mut Context<Self>) {
        let (doc, at) = (e.drag(cx).0.clone(), e.event.position);
        let size = window.viewport_size();
        let over = at.y >= px(0.) && at.y < TITLE && at.x >= px(0.) && at.x < size.width;
        if over {
            // le schede fuori vista si raggiungono fermandosi sul bordo
            let (b, max) = (self.strip.bounds(), self.strip.max_offset().x);
            let by = if at.x < b.left() + px(24.) { px(14.) } else if at.x > b.right() - px(24.) { px(-14.) } else { px(0.) };
            if by != px(0.) { let o = self.strip.offset(); self.strip.set_offset(point((o.x + by).clamp(-max.abs(), px(0.)), o.y)) }
        }
        let slot = over.then(|| self.slot_at(at.x));
        let zone = self.carry.as_ref().and_then(|c| c.zone).filter(|_| !over);
        self.carry = Some(Carry { doc, slot, zone });
        cx.notify();
    }
    pub(crate) fn land(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.carry.take() else { return };
        cx.notify();
        let Some(i) = self.index(&c.doc) else { return };
        if Bounds::new(Point::default(), window.viewport_size()).contains(&at) {
            if let Some(s) = c.slot { self.move_tab(i, s, cx) } else if let Some((z, _)) = c.zone { self.drop_on(c.doc, z, window, cx) }
            return;
        }
        let k = window.scale_factor();
        let (x, y) = system::to_screen(self.hwnd, (f32::from(at.x) * k) as i32, (f32::from(at.y) * k) as i32);
        let under = system::window_at(x, y);
        if under == self.hwnd { return }
        if let Some((h, w)) = others(cx).into_iter().find(|w| w.1.read(cx).hwnd == under) {
            return self.send(i, h, w, Some(system::to_client(under, x, y).0), window, cx);
        }
        // il puntatore resta sulla scheda che si è portata fuori
        let (dx, dy) = ((120.0 * k) as i32, (22.0 * k) as i32);
        if self.docs.len() == 1 {
            let me = self.hwnd;
            // spostarla manda messaggi alla finestra: fuori da ogni aggiornamento
            return cx.spawn(async move |_, _| system::move_to(me, x - dx, y - dy)).detach();
        }
        let d = self.release(i, window, cx);
        let origin = point(px((x - dx) as f32 / k), px((y - dy) as f32 / k));
        cx.defer(move |cx| open_window(First::Tab(d, Some(origin)), cx));
    }

    // ---- fra una finestra e l'altra ----

    /// Passa una scheda a un'altra finestra. Se era l'ultima, questa si chiude.
    pub(crate) fn send(&mut self, i: usize, to: AnyWindowHandle, ws: Entity<Self>, x: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.docs.len() { return }
        let d = self.release(i, window, cx);
        let (me, empty) = (window.window_handle(), self.vacant() && self.running.is_empty());
        cx.defer(move |cx| {
            let r = to.update(cx, |_, window, cx| {
                let x = x.map(|x| px(x as f32 / window.scale_factor()));
                ws.update(cx, |w, cx| {
                    let at = x.map(|x| w.slot_at(x));
                    w.adopt(d.clone(), window, cx);
                    if let Some(at) = at { let from = w.active; w.move_tab(from, if at > from { at + 1 } else { at }, cx) }
                });
                window.activate_window();
            });
            // la finestra si è chiusa nel frattempo: il documento ne ha una sua
            if r.is_err() { return open_window(First::Tab(d, None), cx) }
            if empty { let _ = me.update(cx, |_, window, _| window.remove_window()); }
        });
    }

    // ---- la scheda ----

    /// Un'altra vista dello stesso documento, accanto. Modifiche e salvataggio sono in comune.
    pub(crate) fn twin(&mut self, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> Entity<Doc> {
        let tab = Tab { draft: None, marks: Vec::new(), pinned: false, temp: false, ..d.read(cx).tab() };
        let new = cx.new(|cx| Doc::asleep(tab.path.clone(), Some(tab), cx));
        let at = self.index(d).map_or(self.docs.len(), |i| i + 1);
        self.enlist(at, new.clone(), window, cx);
        self.sort_pins(cx);
        new
    }
    fn rename(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let (now, file) = { let d = d.read(cx); (d.label(), d.name()) };
        let ws = cx.entity();
        form::show(t("Nome della scheda", "Tab name"), t("Rinomina", "Rename"), vec![text("", now, ""), info(format!("{} «{file}». {}", t("Il file si chiama sempre", "The file is still called"), t("Lascia vuoto per tornare a quel nome.", "Leave empty to go back to that name.")))], window, cx, move |v, window, cx| {
            let name: String = v.text(0).chars().take(80).collect();
            d.update(cx, |d, _| d.title = (!name.is_empty() && name != d.name()).then_some(name));
            ws.update(cx, |w, cx| { if let Some(d) = w.front().filter(|_| !w.home) { window.set_window_title(&format!("{} - turboPDF", d.read(cx).label())) } cx.notify() });
            Ok(())
        });
    }
    fn favourite(&mut self, d: &Entity<Doc>, cx: &mut Context<Self>) {
        let p = d.read(cx).path.clone();
        update_settings(cx, |s| if s.favourites.contains(&p) { s.favourites.retain(|x| *x != p) } else { s.favourites.push(p) });
        cx.notify();
    }
    /// Apre un documento che lascia il posto al successivo, se così si è scelto.
    pub(crate) fn peek(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.docs.iter().find(|d| { let d = d.read(cx); d.temp && !d.modified && d.marks.is_empty() && d.busy == 0 && d.path != path }).cloned();
        let known = self.already_open(&path, cx);
        self.open_paths(vec![path.clone()], window, cx);
        if !settings(cx).tabs.preview || known { return }
        let Some(d) = self.docs.iter().find(|d| d.read(cx).path == path).cloned() else { return };
        d.update(cx, |d, _| d.temp = true);
        if let Some(old) = old { self.drop_doc(&old, window, cx) }
    }

    // ---- memoria ----

    /// Le schede che non si guardano restituiscono prima i tasselli, poi tutto. Tornano dov'erano appena le si apre.
    pub(crate) fn economise(&mut self, cx: &mut Context<Self>) {
        let shown: Vec<EntityId> = self.board().map(|b| b.panes.iter().map(|d| d.entity_id()).collect()).unwrap_or_else(|| self.front().map(|d| d.entity_id()).into_iter().collect());
        for d in self.docs.iter().filter(|d| shown.contains(&d.entity_id())) { d.update(cx, |d, _| d.share_with(shown.len())) }
        if settings(cx).tabs.keep || !self.running.is_empty() { return }
        let full = self.docs.iter().filter(|d| !shown.contains(&d.entity_id())).map(|d| d.read(cx).weight()).sum::<usize>() > HIDDEN;
        for d in self.docs.clone() {
            let id = d.entity_id();
            if shown.contains(&id) || !d.read(cx).ready() { continue }
            let idle = d.read(cx).seen.elapsed();
            let rank = self.visited.iter().rev().position(|v| *v == id).unwrap_or(usize::MAX);
            let long = idle > REST * 30 || idle > REST * 3 && rank > WARM;
            let used = self.assistants.contains_key(&id) || self.reading.as_ref().is_some_and(|r| r.1 == id) || self.table.as_ref().is_some_and(|b| b.panes.contains(&d));
            if long && !used && d.read(cx).may_sleep() {
                d.update(cx, |d, cx| d.sleep(cx));
                self.dozing.insert(id);
                cx.notify();
            } else if full || idle > REST { d.update(cx, |d, cx| d.rest(cx)) }
        }
    }

    // ---- chiudere e riaprire ----

    pub(crate) fn note_closed(&self, at: usize, d: &Entity<Doc>, cx: &mut Context<Self>) {
        let mut tab = d.read(cx).tab();
        // la copia di recupero si sta togliendo proprio adesso
        tab.draft = None;
        note_closed(&mut cx.global_mut::<Engine>().session.closed, Closed { whole: false, at, win: Win { tabs: vec![tab], ..Win::default() } });
    }
    /// Le schede da chiudere insieme: mai le bloccate, salvo chiederle tutte.
    pub(crate) fn group(&self, keep: impl Fn(usize) -> bool, cx: &App) -> Vec<Entity<Doc>> {
        self.docs.iter().enumerate().filter(|(i, d)| !keep(*i) && !d.read(cx).pinned).map(|x| x.1.clone()).collect()
    }
    /// Una domanda sola per tutte, qualunque sia il loro numero.
    pub(crate) fn close_many(&mut self, list: Vec<Entity<Doc>>, window: &mut Window, cx: &mut Context<Self>) {
        if list.is_empty() { return self.say(t("Non c'è nulla da chiudere: le schede bloccate restano.", "Nothing to close: pinned tabs stay."), window, cx) }
        self.commit_field(cx);
        self.when_idle(list.clone(), window, cx, move |w, window, cx| {
            let dirty = unsaved(&list, cx);
            let (left, clean): (Vec<_>, Vec<_>) = list.into_iter().partition(|d| !d.read(cx).marks.is_empty() || dirty.contains(d));
            for d in clean { w.drop_doc(&d, window, cx) }
            if left.len() < 2 { if let Some(d) = left.into_iter().next() { w.close_doc(d, window, cx) } return }
            let names = left.iter().map(|d| { let d = d.read(cx); format!("{}{}", d.name(), if d.marks.is_empty() { "" } else { t(" (aree segnate ma non censurate: il contenuto c'è ancora)", " (areas marked but not redacted: the content is still there)") }) }).collect::<Vec<_>>().join("\n");
            let ws = cx.entity();
            form::show(t("Chiudere queste schede?", "Close these tabs?"), t("Continua", "Continue"), vec![
                info(names),
                choice("", &[t("Salva e chiudi", "Save and close"), t("Chiudi senza salvare: le modifiche si perdono", "Close without saving: the changes are lost"), t("Lasciale aperte", "Keep them open")], 0),
            ], window, cx, move |v, window, cx| {
                let left = left.clone();
                ws.update(cx, |w, cx| match v.index(1) {
                    0 => w.save_and_close(left, window, cx),
                    1 => for d in left { w.drop_doc(&d, window, cx) },
                    _ => {}
                });
                Ok(())
            });
        });
    }
    /// Una alla volta; se una non si salva ci si ferma, e le altre restano.
    fn save_and_close(&mut self, mut list: Vec<Entity<Doc>>, window: &mut Window, cx: &mut Context<Self>) {
        if list.is_empty() { return }
        let d = list.remove(0);
        if !d.read(cx).modified { self.drop_doc(&d, window, cx); return self.save_and_close(list, window, cx) }
        self.save_then(d.clone(), window, cx, move |w, window, cx| { w.drop_doc(&d, window, cx); w.save_and_close(list, window, cx) });
    }
    pub(crate) fn reopen(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let list = &mut cx.global_mut::<Engine>().session.closed;
        if i >= list.len() { return self.say(t("Non ci sono schede chiuse da riaprire.", "There are no closed tabs to reopen."), window, cx) }
        let c = list.remove(i);
        if c.whole { return self.open_group(c.win, window, cx) }
        let Some(tab) = c.win.tabs.into_iter().next() else { return };
        self.open_back(tab, c.at, window, cx);
    }
    /// Un insieme di schede: qui se la finestra è vuota, altrimenti in una nuova.
    fn open_group(&mut self, mut win: Win, window: &mut Window, cx: &mut Context<Self>) {
        let first = win.tabs.first().map(|t| t.path.clone());
        win.keep(|t| !self.already_open(&t.path, cx));
        if win.tabs.is_empty() { if let Some(p) = first { self.open_path(p, window, cx) } return }
        win.active = win.active.or(Some(0));
        if self.vacant() { return self.back(win, Request::default(), window, cx) }
        cx.defer(move |cx| open_window(First::Back(win, Request::default()), cx));
    }

    // ---- elenchi ----

    pub(crate) fn named(&self, list: &[Entity<Doc>], cx: &App) -> Vec<String> {
        let mut v = turbopdf_core::session::labels(&list.iter().map(|d| d.read(cx).path.as_path()).collect::<Vec<_>>());
        for (n, d) in v.iter_mut().zip(list) { if let Some(s) = &d.read(cx).title { *n = s.clone() } }
        // due viste dello stesso documento si distinguono dal numero
        for i in 1..v.len() { let k = list[..i].iter().filter(|x| x.read(cx).path == list[i].read(cx).path).count(); if k > 0 && list[i].read(cx).title.is_none() { v[i] = format!("{} · {}", v[i], k + 1) } }
        v
    }
    /// Elenco in cui si scrive per trovare.
    fn pick(&mut self, hint: &'static str, rows: Vec<(String, I)>, window: &mut Window, cx: &mut Context<Self>, then: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static) {
        let state = cx.new(|cx| CommandState::new(window, cx));
        let (rows, then, ws, st) = (std::rc::Rc::new(rows), std::rc::Rc::new(then), cx.entity(), state.clone());
        window.open_dialog(cx, move |d, window, cx| {
            let (then, ws) = (then.clone(), ws.clone());
            let items = rows.iter().map(|(n, i)| CommandItem::new().label(n.clone()).icon(Icon::new(i.clone())));
            d.bg(cx.theme().popover).close_button(false).w(rems(36.).to_pixels(window.rem_size()).min(window.viewport_size().width - px(32.))).p_0().child(Command::new(&st).items(items).placeholder(hint).max_h(px(420.)).on_confirm(move |ix, window, cx| {
                window.close_dialog(cx);
                let (then, ws, i) = (then.clone(), ws.clone(), ix.row);
                window.defer(cx, move |window, cx| ws.update(cx, |w, cx| then(w, i, window, cx)));
            }))
        });
        window.defer(cx, move |window, cx| state.update(cx, |s, cx| s.focus(window, cx)));
    }
    /// Tutte le schede di tutte le finestre, poi ciò che si è chiuso.
    fn tabs_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        enum To { Here(Entity<Doc>), There(AnyWindowHandle, Entity<Workspace>, Entity<Doc>), Star(PathBuf), Closed(Closed) }
        let mut to: Vec<To> = self.docs.iter().cloned().map(To::Here).collect();
        let away = others(cx);
        for (h, w) in &away { to.extend(w.read(cx).docs.iter().map(|d| To::There(*h, w.clone(), d.clone()))) }
        let docs: Vec<_> = to.iter().filter_map(|x| match x { To::Here(d) | To::There(_, _, d) => Some(d.clone()), _ => None }).collect();
        let mut rows: Vec<(String, I)> = self.named(&docs, cx).into_iter().zip(&docs).enumerate().map(|(i, (n, d))| {
            let d = d.read(cx);
            (format!("{n}{}{}", if d.modified { t(" · da salvare", " · unsaved") } else { "" }, if i >= self.docs.len() { t(" · altra finestra", " · other window") } else { "" }), if d.pinned { I::Pin } else { I::FileText })
        }).collect();
        for p in settings(cx).favourites.iter().filter(|p| !docs.iter().any(|d| d.read(cx).path == **p)) { rows.push((format!("{} · {}", file_name(p), t("preferito", "favourite")), I::Star)); to.push(To::Star(p.clone())) }
        for c in cx.global::<Engine>().session.closed.iter().rev() { rows.push((format!("{} · {}", closed_name(c), t("chiusa", "closed")), I::RotateCcw)); to.push(To::Closed(c.clone())) }
        if rows.is_empty() { return self.say(t("Non ci sono schede aperte.", "There are no open tabs."), window, cx) }
        self.pick(t("Cerca fra le schede, anche chiuse", "Search tabs, closed ones too"), rows, window, cx, move |w, i, window, cx| match &to[i] {
            To::Here(d) => if let Some(i) = w.index(d) { w.activate(i, window, cx) },
            To::There(h, ws, d) => {
                let (h, ws, d) = (*h, ws.clone(), d.clone());
                cx.defer(move |cx| { let _ = h.update(cx, |_, window, cx| { window.activate_window(); ws.update(cx, |w, cx| if let Some(i) = w.index(&d) { w.activate(i, window, cx) }) }); });
            }
            To::Closed(c) => if let Some(i) = cx.global::<Engine>().session.closed.iter().position(|x| x == c) { w.reopen(i, window, cx) },
            To::Star(p) => w.open_paths(vec![p.clone()], window, cx),
        });
    }
    /// Menu delle schede: tutto ciò che riguarda schede e finestre, in un posto solo.
    pub(crate) fn tabs_menu(ws: &WeakEntity<Self>, m: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        let Some(w) = ws.upgrade() else { return m };
        let some = !w.read(cx).docs.is_empty();
        let many = resume::live(cx).len() > 1;
        let add = |m: PopupMenu, l: &[Cmd], cx: &App| l.iter().fold(m, |m, c| m.item(entry(&w, *c, None, cx)));
        let m = add(m, &[Cmd::Tabs, Cmd::Reopen], cx);
        let closed: Vec<(usize, String)> = cx.global::<Engine>().session.closed.iter().enumerate().rev().take(12).map(|(i, c)| (i, closed_name(c))).collect();
        let m = if closed.is_empty() { m } else {
            let ws = ws.clone();
            m.submenu(t("Chiuse di recente", "Recently closed"), window, cx, move |m, _, _| closed.iter().fold(m, |m, (i, n)| { let (ws, i) = (ws.clone(), *i); m.item(PopupMenuItem::new(n.clone()).icon(Icon::new(I::RotateCcw)).on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| w.reopen(i, window, cx)); })) }))
        }.separator();
        let stars = settings(cx).favourites.clone();
        let m = if stars.is_empty() { m } else {
            let ws = ws.clone();
            m.submenu_with_icon(Some(Icon::new(I::Star)), t("Preferiti", "Favourites"), window, cx, move |m, _, _| stars.iter().fold(m, |m, p| { let (ws, p) = (ws.clone(), p.clone()); m.item(PopupMenuItem::new(file_name(&p)).icon(Icon::new(I::Star)).on_click(move |_, window, cx| { let p = p.clone(); let _ = ws.update(cx, |w, cx| w.open_paths(vec![p], window, cx)); })) }))
        };
        let group = |m: PopupMenu, icon: I, name: &'static str, l: &'static [Cmd], window: &mut Window, cx: &mut Context<PopupMenu>| { let w = w.clone(); m.submenu_with_icon(Some(Icon::new(icon)), name, window, cx, move |m, _, cx| l.iter().fold(m, |m, c| m.item(entry(&w, *c, None, cx)))) };
        let m = if some { group(m, I::LayoutGrid, t("Dividi lo spazio", "Split the space"), &[Cmd::Beside, Cmd::Areas(3), Cmd::Areas(4), Cmd::Shape(Form::Columns), Cmd::Shape(Form::Rows), Cmd::Shape(Form::Grid), Cmd::LinkScroll, Cmd::LinkZoom], window, cx) } else { m };
        let m = group(m, I::AppWindow, t("Finestre", "Windows"), if many { &[Cmd::NewWindow, Cmd::Float, Cmd::OnTop, Cmd::NextWindow, Cmd::NextMonitor, Cmd::TileWindows, Cmd::TileColumns, Cmd::TileRows, Cmd::Cascade, Cmd::MergeWindows] } else { &[Cmd::NewWindow, Cmd::Float, Cmd::OnTop, Cmd::NextMonitor] }, window, cx);
        let m = Self::windows_menu(m, window, cx);
        let m = Self::monitor_menu(ws, m, window, cx).separator();
        let m = add(m, &[Cmd::Spaces], cx);
        let here = cx.global::<Engine>().session.space.clone();
        let spaces: Vec<String> = settings(cx).spaces.iter().map(|s| s.name.clone()).collect();
        let m = if spaces.is_empty() { add(m, &[Cmd::SaveSpace], cx) } else {
            let ws = ws.clone();
            m.submenu_with_icon(Some(Icon::new(I::FolderHeart)), t("Passa all'ambiente", "Switch workspace"), window, cx, move |m, _, _| spaces.iter().fold(m, |m, n| { let (ws, name) = (ws.clone(), n.clone()); m.item(PopupMenuItem::new(n.clone()).checked(here.as_ref() == Some(n)).on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| w.apply_space(&name, window, cx)); })) }))
        }.separator();
        let m = if some { add(m, &[Cmd::CloseAll], cx) } else { m };
        add(m, &[Cmd::Quit], cx)
    }
    /// Menu di una scheda.
    pub(crate) fn tab_menu(ws: &WeakEntity<Self>, d: &Entity<Doc>, m: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        let Some(me) = ws.upgrade() else { return m };
        let (pinned, temp, n) = (d.read(cx).pinned, d.read(cx).temp, me.read(cx).docs.len());
        let star = settings(cx).favourites.contains(&d.read(cx).path);
        let act = |label: &'static str, icon: I, f: fn(&mut Workspace, Entity<Doc>, &mut Window, &mut Context<Workspace>)| {
            let (ws, d) = (ws.clone(), d.clone());
            PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| f(w, d.clone(), window, cx)); })
        };
        let m = m.item(act(if pinned { t("Sblocca", "Unpin") } else { t("Blocca all'inizio", "Pin to the start") }, if pinned { I::PinOff } else { I::Pin }, |w, d, _, cx| w.pin(&d, cx)))
            .item(act(if star { t("Togli dai preferiti", "Remove from favourites") } else { t("Aggiungi ai preferiti", "Add to favourites") }, if star { I::StarOff } else { I::Star }, |w, d, _, cx| w.favourite(&d, cx)))
            .item(act(t("Rinomina la scheda…", "Rename the tab…"), I::SquarePen, |w, d, window, cx| w.rename(d, window, cx)))
            .item(act(t("Duplica: un'altra vista dello stesso PDF", "Duplicate: another view of the same PDF"), I::CopyPlus, |w, d, window, cx| { let n = w.twin(&d, window, cx); if let Some(i) = w.index(&n) { w.activate(i, window, cx) } }));
        let m = if temp { m.item(act(t("Tieni aperta", "Keep open"), I::Check, |_, d, _, cx| { d.update(cx, |d, _| d.temp = false); cx.notify() })) } else { m };
        let m = m.item(act(t("Affianca a quella in vista", "Put beside the current one"), I::Columns2, |w, d, window, cx| w.drop_on(d, Zone::Beside(turbopdf_core::board::Side::Right), window, cx)))
            .separator()
            .item(act(t("Finestra flottante, sempre davanti", "Floating window, always on top"), I::PictureInPicture2, |w, d, window, cx| w.float(d, window, cx)))
            .item(act(t("Sposta in una nuova finestra", "Move to a new window"), I::ExternalLink, |w, d, window, cx| if let Some(i) = w.index(&d) { w.to_new_window(i, window, cx) }));
        let list: Vec<_> = resume::live(cx).into_iter().filter(|w| w.1 != me).map(|(h, w)| (h, w.clone(), w.read(cx).title(cx))).collect();
        let m = if list.is_empty() { m } else {
            let (ws, d) = (ws.clone(), d.clone());
            m.submenu(t("Sposta nella finestra di", "Move to the window with"), window, cx, move |m, _, _| list.iter().fold(m, |m, (h, to, name)| {
                let (ws, d, h, to) = (ws.clone(), d.clone(), *h, to.clone());
                m.item(PopupMenuItem::new(name.clone()).icon(Icon::new(I::AppWindow)).on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| if let Some(i) = w.index(&d) { w.send(i, h, to.clone(), None, window, cx) }); }))
            }))
        }.separator();
        let m = m.item(act(t("Chiudi", "Close"), I::X, |w, d, window, cx| if let Some(i) = w.index(&d) { w.close_tab(i, window, cx) }));
        let m = if n < 2 { m } else {
            m.item(act(t("Chiudi le altre", "Close others"), I::CopyX, |w, d, window, cx| { let i = w.index(&d); let l = w.group(|k| Some(k) == i, cx); w.close_many(l, window, cx) }))
                .item(act(t("Chiudi quelle a sinistra", "Close those to the left"), I::ArrowLeftToLine, |w, d, window, cx| { let i = w.index(&d).unwrap_or(0); let l = w.group(|k| k >= i, cx); w.close_many(l, window, cx) }))
                .item(act(t("Chiudi quelle a destra", "Close those to the right"), I::ArrowRightToLine, |w, d, window, cx| { let i = w.index(&d).unwrap_or(0); let l = w.group(|k| k <= i, cx); w.close_many(l, window, cx) }))
                .item(act(t("Chiudi quelle senza modifiche", "Close those without changes"), I::ListX, |w, _, window, cx| { let l = w.group(|_| false, cx).into_iter().filter(|d| { let d = d.read(cx); !d.modified && d.marks.is_empty() && d.busy == 0 }).collect(); w.close_many(l, window, cx) }))
        };
        m.separator()
            .item(act(t("Mostra nella cartella", "Show in folder"), I::FolderOpen, |_, d, _, cx| { let p = d.read(cx).path.clone(); cx.reveal_path(&p) }))
            .item(act(t("Copia il percorso", "Copy path"), I::Copy, |_, d, _, cx| { let p = d.read(cx).path.to_string_lossy().into_owned(); cx.write_to_clipboard(ClipboardItem::new_string(p)) }))
    }

    /// Comandi di schede e finestre. Falso: non è uno di questi.
    pub(crate) fn run_tabs(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (d, n) = (self.front().cloned(), self.docs.len());
        match c {
            Cmd::CloseTab => if d.as_ref().is_some_and(|d| d.read(cx).pinned) { self.say(t("Questa scheda è bloccata. Per chiuderla, sbloccala.", "This tab is pinned. Unpin it to close it."), window, cx) } else { self.close_tab(self.active, window, cx) },
            Cmd::NextTab => if n > 0 { self.activate((self.active + 1) % n, window, cx) },
            Cmd::PrevTab => if n > 0 { self.activate((self.active + n - 1) % n, window, cx) },
            Cmd::Duplicate => if let Some(d) = d { let x = self.twin(&d, window, cx); if let Some(i) = self.index(&x) { self.activate(i, window, cx) } },
            Cmd::Rename => if let Some(d) = d { self.rename(d, window, cx) },
            Cmd::Favourite => if let Some(d) = d { self.favourite(&d, cx) },
            Cmd::CloseLeft => { let i = self.active; let l = self.group(|k| k >= i, cx); self.close_many(l, window, cx) }
            Cmd::CloseRight => { let i = self.active; let l = self.group(|k| k <= i, cx); self.close_many(l, window, cx) }
            Cmd::Tabs => self.tabs_dialog(window, cx),
            Cmd::Reopen => { let i = cx.global::<Engine>().session.closed.len().wrapping_sub(1); self.reopen(i, window, cx) }
            Cmd::PinTab => if let Some(d) = d { self.pin(&d, cx) },
            Cmd::LastTab => if let Some(i) = d.and_then(|d| if self.home { Some(d) } else { self.last_other(&[d]) }).and_then(|d| self.index(&d)) { self.activate(i, window, cx) },
            Cmd::TabLeft => if self.active > 0 { self.move_tab(self.active, self.active - 1, cx) },
            Cmd::TabRight => if self.active + 1 < n { self.move_tab(self.active, self.active + 2, cx) },
            Cmd::CloseOthers => { let i = self.active; let l = self.group(|k| k == i, cx); self.close_many(l, window, cx) }
            Cmd::CloseAll => { let l = self.group(|_| false, cx); self.close_many(l, window, cx) }
            Cmd::Beside => if self.board().is_some() { self.table = None; cx.notify() } else { self.areas(2, window, cx) },
            Cmd::Areas(k) => self.areas(k as usize, window, cx),
            Cmd::Shape(f) => { if self.board().is_none() { self.areas(2, window, cx) } self.reshape(|b| { b.form = f; b.sizes.clear() }, window, cx) }
            Cmd::LinkScroll => self.reshape(|b| b.scroll = !b.scroll, window, cx),
            Cmd::LinkZoom => self.reshape(|b| b.zoom = !b.zoom, window, cx),
            Cmd::NextWindow => self.next_window(window, cx),
            Cmd::TileWindows => self.spread(system::Spread::Grid, window, cx),
            Cmd::TileColumns => self.spread(system::Spread::Columns, window, cx),
            Cmd::TileRows => self.spread(system::Spread::Rows, window, cx),
            Cmd::Cascade => self.spread(system::Spread::Cascade, window, cx),
            Cmd::NextMonitor => self.next_monitor(window, cx),
            Cmd::OnTop => { let on = !self.on_top; self.set_on_top(on, cx); self.say(if on { t("La finestra resta davanti alle altre.", "The window stays on top.") } else { t("La finestra non resta più davanti.", "The window no longer stays on top.") }, window, cx) }
            Cmd::Float => if let Some(d) = d { self.float(d, window, cx) },
            Cmd::MergeWindows => self.merge_windows(window, cx),
            Cmd::SaveSpace => self.save_space(window, cx),
            Cmd::Spaces => self.spaces_dialog(window, cx),
            Cmd::Quit => { let ws = cx.entity(); window.defer(cx, move |window, cx| leave(ws, After::Quit, window, cx)) }
            _ => return false,
        }
        true
    }
}

fn closed_name(c: &Closed) -> String {
    let name = c.win.active.and_then(|i| c.win.tabs.get(i)).or(c.win.tabs.first()).map(|t| file_name(&t.path)).unwrap_or_default();
    if c.whole { format!("{} {}, {name}", t("Finestra con", "Window with"), match c.win.tabs.len() { 1 => t("una scheda", "one tab").to_string(), n => format!("{n} {}", t("schede", "tabs")) }) } else { name }
}

// ---- chiudere tutto ----

/// Che cosa fare quando ogni documento è al sicuro.
#[derive(Clone)]
pub enum After {
    /// Al prossimo avvio tornano tutte le finestre. Chiudendole una alla volta tornerebbe solo l'ultima.
    Quit,
    Space(String),
}
impl After {
    fn go(self, cx: &mut App) {
        match self { Self::Quit => resume::goodbye(cx), Self::Space(n) => crate::spaces::enter(n, cx) }
    }
}
/// Lascia tutte le finestre insieme, con una domanda sola se c'è lavoro da salvare.
pub fn leave(ws: Entity<Workspace>, after: After, window: &mut Window, cx: &mut App) {
    let mut docs = Vec::new();
    for (_, w) in resume::live(cx) { w.update(cx, |w, cx| { w.commit_field(cx); docs.extend(w.docs.iter().cloned()) }) }
    ws.update(cx, |w, cx| w.when_idle(docs, window, cx, |_, _, cx| { let ws = cx.entity(); cx.defer(move |cx| ask_leave(ws, after, cx)) }));
}
fn ask_leave(ws: Entity<Workspace>, after: After, cx: &mut App) {
    let all = resume::live(cx);
    let docs: Vec<_> = all.iter().flat_map(|w| w.1.read(cx).docs.clone()).collect();
    let dirty: Vec<_> = unsaved(&docs, cx).into_iter().filter_map(|d| all.iter().find(|w| w.1.read(cx).docs.contains(&d)).map(|(h, w)| (*h, w.clone(), d))).collect();
    let jobs: Vec<String> = all.iter().flat_map(|w| w.1.read(cx).running.iter().map(|r| r.label.clone()).collect::<Vec<_>>()).collect();
    if dirty.is_empty() && jobs.is_empty() { return after.go(cx) }
    let quit = matches!(after, After::Quit);
    let Some((h, _)) = all.into_iter().find(|w| w.1 == ws) else { return };
    let mut fields = Vec::new();
    if !jobs.is_empty() { fields.push(info(format!("{} {}", t("Lavori in corso, che si interromperanno:", "Jobs in progress, which will stop:"), jobs.join(", ")))) }
    let k = fields.len() + 1;
    if !dirty.is_empty() {
        fields.push(info(format!("{}\n{}", t("Modifiche non salvate in:", "Unsaved changes in:"), dirty.iter().map(|d| d.2.read(cx).name()).collect::<Vec<_>>().join("\n"))));
        fields.push(if quit { choice("", &[t("Salva tutto e chiudi", "Save all and close"), t("Chiudi e riprendi la prossima volta: i file non cambiano", "Close and continue next time: the files do not change"), t("Chiudi senza salvare: le modifiche si perdono", "Close without saving: the changes are lost")], 0) } else { choice("", &[t("Salva tutto e passa all'altro ambiente", "Save all and switch workspace"), t("Passa senza salvare: le modifiche si perdono", "Switch without saving: the changes are lost")], 0) });
    }
    let _ = h.update(cx, |_, window, cx| form::show(if quit { t("Chiudere tutte le finestre?", "Close all windows?") } else { t("Cambiare ambiente di lavoro?", "Switch workspace?") }, t("Continua", "Continue"), fields, window, cx, move |v, window, cx| {
        let (dirty, after) = (dirty.clone(), after.clone());
        match if dirty.is_empty() || !quit && v.index(k) == 1 { 2 } else { v.index(k) } {
            0 => cx.defer(move |cx| save_all(dirty, after, cx)),
            1 => {
                let copies: Vec<_> = dirty.iter().map(|d| d.2.update(cx, |d, cx| d.keep_draft(cx))).collect();
                window.spawn(cx, async move |cx| {
                    let mut bad = None;
                    for c in copies { if let Err(e) = c.await.unwrap_or_else(|_| Err(anyhow::anyhow!("copia interrotta"))) { bad = Some(e) } }
                    let _ = cx.update(|window, cx| match bad {
                        Some(e) => window.push_notification(Notification::error(format!("{e:#}")).title(t("Non chiudo: la copia non si scrive", "Not closing: the copy cannot be written")), cx),
                        None => cx.defer(move |cx| after.go(cx)),
                    });
                }).detach();
            }
            _ => { for d in &dirty { d.2.update(cx, |d, _| d.draft.forget()) } cx.defer(move |cx| after.go(cx)) }
        }
        Ok(())
    }));
}
/// Se una non si salva ci si ferma: nessuna finestra si chiude.
fn save_all(mut list: Vec<(AnyWindowHandle, Entity<Workspace>, Entity<Doc>)>, after: After, cx: &mut App) {
    if list.is_empty() { return after.go(cx) }
    let (h, w, d) = list.remove(0);
    let _ = h.update(cx, |_, window, cx| {
        // questa farà una domanda sulla firma: va vista
        if { let d = d.read(cx); d.signed && d.rewrites } { window.activate_window() }
        w.update(cx, |w, cx| {
            if let Some(i) = w.index(&d) { w.activate(i, window, cx) }
            w.save_then(d, window, cx, move |_, _, cx| cx.defer(move |cx| save_all(list, after, cx)))
        })
    });
}
