//! Ambienti di lavoro: finestre, schede, aree e pannelli con un nome. Senza documenti sono una disposizione, che si applica a ciò che è aperto.
use std::time::Duration;

use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::board::Form;
use turbopdf_core::dock::{Edge, Panel, Place, Target};
use turbopdf_core::session::{Board, Win};
use turbopdf_core::settings::{Layout, Space};

use crate::engine::{Engine, settings, update_settings};
use crate::form::{self, choice, info, text};
use crate::i18n::t;
use crate::resume;
use crate::start::Request;
use crate::tabs::{After, leave};
use crate::tools::Mode;
use crate::workspace::{First, Workspace, open_window};

/// Punti di partenza per mestieri diversi.
fn models() -> [(&'static str, &'static str, Win); 5] {
    let of = |m: Mode, f: &dyn Fn(&mut Layout), board: Option<(usize, Form)>| {
        let mut l = Layout::default();
        f(&mut l);
        Win { mode: Mode::ALL.iter().position(|x| *x == m).unwrap_or(0), layout: Some(l), board: board.map(|(n, form)| Board { tabs: (0..n).collect(), form, scroll: true, ..Board::default() }), ..Win::default() }
    };
    let show = |l: &mut Layout, p: Panel| { l.dock.show(p); };
    [
        (t("Lettura", "Reading"), t("La pagina e l'indice, il resto si richiama dalle icone", "The page and the outline; the rest comes from icons"), of(Mode::Read, &|l| { show(l, Panel::Outline); l.right = false; l.dock.right.hide = true }, None)),
        (t("Revisione", "Review"), t("Commenti a destra, miniature a sinistra", "Comments on the right, thumbnails on the left"), of(Mode::Comment, &|_| (), None)),
        (t("Redazione", "Editing"), t("Strumenti di modifica, ricerca in basso", "Editing tools, search at the bottom"), of(Mode::Edit, &|l| { l.dock.move_to(Panel::Search, Target::To(Place::Side(Edge::Bottom))); l.bottom = true }, None)),
        (t("Confronto", "Comparison"), t("Due aree che scorrono insieme, senza pannelli", "Two areas scrolling together, no panels"), of(Mode::Read, &|l| (l.left, l.right) = (false, false), Some((2, Form::Columns)))),
        (t("Archivio", "Archive"), t("Conversione, controlli e proprietà", "Conversion, checks and properties"), of(Mode::Convert, &|l| l.left = false, None)),
    ]
}
/// Un nome libero: «Pratica», poi «Pratica 2».
pub fn free_name(want: &str, taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|x| x.to_lowercase() == n.to_lowercase());
    if !used(want) { return want.into() }
    (2..).map(|i| format!("{want} {i}")).find(|n| !used(n)).unwrap_or_default()
}
fn names(cx: &App) -> Vec<String> {
    settings(cx).spaces.iter().map(|s| s.name.clone()).collect()
}
/// Com'è adesso, senza il lavoro in corso: quello appartiene ai documenti.
fn now(cx: &mut App) -> Vec<Win> {
    let mut v = resume::capture(cx);
    for w in &mut v { for t in &mut w.tabs { t.draft = None; t.marks.clear() } }
    v
}
/// L'ambiente in uso si aggiorna da solo quando lo si lascia.
pub fn keep_current(cx: &mut App) {
    let Some(name) = cx.global::<Engine>().session.space.clone() else { return };
    let wins = now(cx);
    if wins.iter().all(|w| w.tabs.is_empty()) { return }
    update_settings(cx, |s| if let Some(x) = s.spaces.iter_mut().find(|x| x.name == name) { x.wins = wins });
}

impl Workspace {
    pub(crate) fn apply_space(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = settings(cx).spaces.iter().find(|s| s.name == name).cloned() else { return };
        if s.wins.iter().all(|w| w.tabs.is_empty()) { return self.apply_layout(s.wins.into_iter().next().unwrap_or_default(), window, cx) }
        let (ws, name) = (cx.entity(), name.to_string());
        if self.docs.is_empty() && crate::tabs::others(cx).is_empty() {
            // nulla da chiudere: la prima finestra è questa
            let mut wins = s.wins;
            let first = wins.remove(0);
            cx.global_mut::<Engine>().session.space = Some(name);
            self.back(first, Request::default(), window, cx);
            return cx.defer(move |cx| for w in wins { open_window(First::Back(w, Request::default()), cx) });
        }
        window.defer(cx, move |window, cx| leave(ws, After::Space(name), window, cx));
    }
    /// Solo la disposizione: i documenti restano quelli.
    fn apply_layout(&mut self, w: Win, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(l) = w.layout { self.peeking = None; self.arrange(|x| *x = Layout { bars: x.bars.clone(), areas: x.areas.clone(), labels: x.labels, ..l }, cx) }
        self.table = None;
        self.set_mode(resume::mode(w.mode), cx);
        if let Some(b) = w.board && !self.docs.is_empty() {
            self.areas(b.tabs.len().clamp(2, 4), window, cx);
            if let Some(x) = &mut self.table { (x.form, x.scroll, x.zoom, x.sizes) = (b.form, b.scroll, b.zoom, b.sizes) }
        }
        cx.notify();
    }
    pub(crate) fn save_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let some = !self.docs.is_empty();
        let mut fields = vec![text(t("Nome", "Name"), "", t("Pratica Rossi", "Smith case"))];
        if some { fields.push(choice(t("Che cosa ricordare", "What to remember"), &[t("Finestre, documenti aperti e disposizione", "Windows, open documents and layout"), t("Solo la disposizione, da usare con qualunque documento", "Only the layout, for any document")], 0)) }
        fields.push(info(t("I documenti non vengono copiati: si ricorda dove sono e a che punto li leggevi.", "Documents are not copied: only where they are and where you were reading.")));
        form::show(t("Nuovo ambiente di lavoro", "New workspace"), t("Salva", "Save"), fields, window, cx, move |v, window, cx| {
            let name: String = v.text(0).chars().take(60).collect();
            if name.is_empty() { return Err(t("Scrivi un nome.", "Enter a name.").into()) }
            if names(cx).iter().any(|n| n.to_lowercase() == name.to_lowercase()) { return Err(t("Esiste già. Scegli un altro nome, o aggiorna quello dall'elenco.", "It already exists. Choose another name, or update it from the list.").into()) }
            let (only, me) = (!some || v.index(1) == 1, window.window_handle());
            window.push_notification(Notification::success(format!("«{name}» {}", t("salvato", "saved"))), cx);
            // la fotografia vuole tutte le finestre libere, anche questa
            cx.defer(move |cx| {
                let mut wins = now(cx);
                if only {
                    let i = resume::live(cx).iter().position(|w| w.0 == me).unwrap_or(0);
                    let mut w = if i < wins.len() { wins.swap_remove(i) } else { Win::default() };
                    (w.tabs, w.active) = (Vec::new(), None);
                    wins = vec![w];
                }
                if !only { cx.global_mut::<Engine>().session.space = Some(name.clone()) }
                update_settings(cx, |s| s.spaces.push(Space { name, wins }));
            });
            Ok(())
        });
    }
    fn space_act(&mut self, name: String, what: usize, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            0 => { window.close_all_dialogs(cx); let ws = cx.entity(); window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.apply_space(&name, window, cx))) }
            1 => {
                cx.defer(move |cx| { let wins = now(cx); update_settings(cx, |s| if let Some(x) = s.spaces.iter_mut().find(|x| x.name == name) { x.wins = if x.wins.iter().all(|w| w.tabs.is_empty()) { wins.into_iter().take(1).map(|mut w| { (w.tabs, w.active) = (Vec::new(), None); w }).collect() } else { wins } }); cx.refresh_windows() });
                window.push_notification(Notification::success(t("Ambiente aggiornato", "Workspace updated")), cx);
            }
            2 => {
                let new = free_name(&format!("{name} ({})", t("copia", "copy")), &names(cx));
                update_settings(cx, |s| if let Some(i) = s.spaces.iter().position(|x| x.name == name) { let mut x = s.spaces[i].clone(); x.name = new; s.spaces.insert(i + 1, x) });
            }
            3 => form::show(t("Rinomina l'ambiente", "Rename the workspace"), t("Rinomina", "Rename"), vec![text("", name.clone(), "")], window, cx, move |v, _, cx| {
                let new: String = v.text(0).chars().take(60).collect();
                if new.is_empty() { return Err(t("Scrivi un nome.", "Enter a name.").into()) }
                if names(cx).iter().any(|n| *n != name && n.to_lowercase() == new.to_lowercase()) { return Err(t("Esiste già.", "It already exists.").into()) }
                let e = cx.global_mut::<Engine>();
                if e.session.space.as_deref() == Some(&name) { e.session.space = Some(new.clone()) }
                update_settings(cx, |s| if let Some(x) = s.spaces.iter_mut().find(|x| x.name == name) { x.name = new });
                Ok(())
            }),
            _ => form::show(format!("{} «{name}»?", t("Eliminare l'ambiente", "Delete the workspace")), t("Elimina", "Delete"), vec![info(t("I documenti e le finestre aperte non si toccano.", "Documents and open windows are not touched."))], window, cx, move |_, _, cx| {
                let e = cx.global_mut::<Engine>();
                if e.session.space.as_deref() == Some(&name) { e.session.space = None }
                update_settings(cx, |s| s.spaces.retain(|x| x.name != name));
                Ok(())
            }),
        }
        cx.notify();
    }
    /// L'elenco degli ambienti, con tutto ciò che ci si può fare, e i modelli da cui partire.
    pub(crate) fn spaces_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        window.open_dialog(cx, move |d, window, cx| {
            let wide = rems(38.).to_pixels(window.rem_size()).min(window.viewport_size().width - px(32.));
            let (muted, card, accent) = (cx.theme().muted_foreground, cx.theme().muted, cx.theme().primary);
            let list = settings(cx).spaces.clone();
            let here = cx.global::<Engine>().session.space.clone();
            let act = |name: &str, k: usize| { let (ws, name) = (ws.clone(), name.to_string()); move |_: &ClickEvent, window: &mut Window, cx: &mut App| ws.update(cx, |w, cx| w.space_act(name.clone(), k, window, cx)) };
            let rows = list.iter().enumerate().map(|(i, s)| {
                let n: usize = s.wins.iter().map(|w| w.tabs.len()).sum();
                let on = here.as_ref() == Some(&s.name);
                let note = if n == 0 { t("Solo disposizione", "Layout only").to_string() } else { format!("{} {}, {n} {}", s.wins.len(), if s.wins.len() == 1 { t("finestra", "window") } else { t("finestre", "windows") }, if n == 1 { t("documento", "document") } else { t("documenti", "documents") }) };
                let (ws, name) = (ws.clone(), s.name.clone());
                h_flex().gap_2().px_3().py_2().rounded(rems(0.6)).bg(card).when(on, |e| e.border_1().border_color(accent))
                    .child(v_flex().flex_1().min_w_0().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(s.name.clone())).child(div().text_xs().text_color(muted).child(if on { format!("{note} · {}", t("in uso", "in use")) } else { note })))
                    .child(Button::new(("ambiente-apri", i)).outline().small().label(if n == 0 { t("Applica", "Apply") } else { t("Apri", "Open") }).on_click(act(&s.name, 0)))
                    .child(Button::new(("ambiente-altro", i)).ghost().small().icon(Icon::new(I::Ellipsis)).accessibility_label(format!("{}: {}", s.name, t("altre azioni", "more actions"))).dropdown_menu(move |m, _, _| {
                        [(1, t("Aggiorna com'è adesso", "Update to the current state"), I::RefreshCw), (2, t("Duplica", "Duplicate"), I::CopyPlus), (3, t("Rinomina…", "Rename…"), I::SquarePen), (4, t("Elimina…", "Delete…"), I::Trash)].into_iter().fold(m, |m, (k, label, icon)| {
                            let (ws, name) = (ws.clone(), name.clone());
                            m.item(PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(move |_, window, cx| ws.update(cx, |w, cx| w.space_act(name.clone(), k, window, cx))))
                        })
                    }))
            }).collect::<Vec<_>>();
            let models = models().into_iter().enumerate().map(|(i, (name, note, win))| {
                let ws = ws.clone();
                h_flex().gap_2().px_3().py_1().child(v_flex().flex_1().min_w_0().child(div().text_sm().child(name)).child(div().text_xs().text_color(muted).child(note)))
                    .child(Button::new(("modello", i)).ghost().small().icon(Icon::new(I::Plus)).label(t("Aggiungi", "Add")).on_click(move |_, _, cx| {
                        let (n, win) = (free_name(name, &names(cx)), win.clone());
                        update_settings(cx, |s| s.spaces.push(Space { name: n, wins: vec![win] }));
                        ws.update(cx, |_, cx| cx.notify());
                    }))
            }).collect::<Vec<_>>();
            let save = ws.clone();
            d.bg(cx.theme().popover).w(wide).title(t("Ambienti di lavoro", "Workspaces")).child(v_flex().id("ambienti").max_h(window.viewport_size().height * 0.65).overflow_y_scroll().gap_2()
                .when(list.is_empty(), |v| v.child(div().text_sm().text_color(muted).child(t("Un ambiente ricorda finestre, schede, aree e pannelli. Salva quello di adesso, o parti da un modello.", "A workspace remembers windows, tabs, areas and panels. Save the current one, or start from a model."))))
                .children(rows)
                .child(Button::new("ambiente-nuovo").primary().small().icon(Icon::new(I::Plus)).label(t("Salva quello di adesso…", "Save the current one…")).on_click(move |_, window, cx| { window.close_dialog(cx); let ws = save.clone(); window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.save_space(window, cx))) }))
                .child(div().pt_2().text_xs().text_color(muted).child(t("Modelli", "Models"))).children(models))
        });
    }
}

/// Le finestre di adesso sono al sicuro: si aprono quelle dell'ambiente e poi si chiudono queste.
pub fn enter(name: String, cx: &mut App) {
    keep_current(cx);
    let Some(s) = settings(cx).spaces.iter().find(|s| s.name == name).cloned() else { return };
    let old = resume::live(cx);
    for (_, w) in &old { w.update(cx, |w, cx| { w.running.iter().for_each(|r| r.job.cancel()); for d in w.docs.clone() { w.remember_place(&d, cx) } }) }
    cx.global_mut::<Engine>().session.space = Some(name);
    let (n, before) = (s.wins.len(), old.len());
    for w in s.wins { open_window(First::Back(w, Request::default()), cx) }
    // se si chiudessero prima, il programma resterebbe senza finestre e uscirebbe
    cx.spawn(async move |cx| {
        for _ in 0..100 {
            if cx.update(|cx| resume::live(cx).len()) >= before + n { break }
            cx.background_executor().timer(Duration::from_millis(50)).await;
        }
        cx.update(|cx| if resume::live(cx).len() > before { for (h, _) in old { let _ = h.update(cx, |_, window, _| window.remove_window()); } });
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::{free_name, models};
    #[test]
    fn names_stay_unique_and_models_are_usable() {
        let taken = vec!["Pratica".to_string(), "pratica 2".into()];
        assert_eq!((free_name("Pratica", &taken), free_name("Altro", &taken)), ("Pratica 3".into(), "Altro".into()));
        for (n, _, w) in models() {
            let mut l = w.layout.clone().unwrap();
            let before = l.dock.clone();
            l.dock.tidy();
            assert!(l.dock == before && w.tabs.is_empty(), "{n}");
        }
    }
}
