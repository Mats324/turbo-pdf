//! Le finestre fra loro e sullo schermo: disposizioni, monitor, sempre davanti, flottanti.
use std::collections::HashMap;

use gpui_kit::assets::IconName as I;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, WindowExt as _};
use gpui_kit::*;
use turbopdf_win::system;

use crate::doc::Doc;
use crate::i18n::t;
use crate::resume;
use crate::tabs::others;
use crate::workspace::{First, Workspace, open_window};

impl Workspace {
    pub(crate) fn merge_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = others(cx);
        if list.is_empty() { return self.say(t("C'è una sola finestra.", "There is only one window."), window, cx) }
        let (me, ws, front) = (window.window_handle(), cx.entity(), self.front().cloned());
        cx.defer(move |cx| {
            let (mut docs, mut kept) = (Vec::new(), 0);
            for (h, w) in list {
                let _ = h.update(cx, |_, window, cx| {
                    let busy = window.has_active_dialog(cx) || { let w = w.read(cx); !w.running.is_empty() || w.leaving };
                    // una domanda aperta o un lavoro in corso appartengono a quella finestra
                    if busy { kept += 1; return }
                    w.update(cx, |w, cx| docs.extend(w.hand_over(window, cx)));
                    window.remove_window();
                });
            }
            let _ = me.update(cx, |_, window, cx| ws.update(cx, |w, cx| {
                for d in docs { w.adopt_quietly(d, window, cx) }
                let i = front.and_then(|d| w.index(&d)).unwrap_or(0);
                w.activate(i, window, cx);
                if kept > 0 { w.say(t("Una finestra occupata è rimasta aperta: finisci lì, poi riprova.", "A busy window stayed open: finish there, then try again."), window, cx) }
            }));
        });
    }
    pub(crate) fn spread(&mut self, how: system::Spread, window: &mut Window, cx: &mut Context<Self>) {
        let mut list = vec![self.hwnd];
        list.extend(others(cx).iter().map(|w| w.1.read(cx).hwnd));
        if list.len() < 2 { return self.say(t("C'è una sola finestra. Trascina fuori una scheda per farne un'altra.", "There is only one window. Drag a tab out to make another."), window, cx) }
        // spostare una finestra le manda messaggi: fuori da ogni aggiornamento
        cx.spawn(async move |_, _| system::spread(&list, how)).detach();
    }
    pub(crate) fn next_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = resume::live(cx);
        let i = list.iter().position(|w| w.0 == window.window_handle()).unwrap_or(0);
        if list.len() < 2 { return self.say(t("C'è una sola finestra.", "There is only one window."), window, cx) }
        let h = list[(i + 1) % list.len()].0;
        cx.defer(move |cx| { let _ = h.update(cx, |_, window, _| window.activate_window()); });
    }
    pub(crate) fn next_monitor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = system::monitors().len();
        if n < 2 { return self.say(t("È collegato un solo schermo.", "Only one screen is connected."), window, cx) }
        let (me, to) = (self.hwnd, (system::monitor_of(self.hwnd) + 1) % n);
        cx.spawn(async move |_, _| system::to_monitor(me, to)).detach();
    }
    /// Gli schermi collegati, con la loro misura. Con uno solo non c'è scelta da offrire.
    pub(crate) fn monitor_menu(ws: &WeakEntity<Self>, m: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        let list = system::monitors();
        if list.len() < 2 { return m }
        let ws = ws.clone();
        m.submenu_with_icon(Some(Icon::new(I::Monitor)), t("Porta sullo schermo", "Move to screen"), window, cx, move |m, _, _| list.iter().enumerate().fold(m, |m, (i, s)| {
            let ws = ws.clone();
            m.item(PopupMenuItem::new(format!("{} · {} × {}", i + 1, s.area[2] - s.area[0], s.area[3] - s.area[1])).icon(Icon::new(I::Monitor)).on_click(move |_, _, cx| { let _ = ws.update(cx, |w, cx| { let me = w.hwnd; cx.spawn(async move |_, _| system::to_monitor(me, i)).detach() }); }))
        }))
    }
    /// Le finestre aperte: quella in uso ha il segno, le altre vengono davanti.
    pub(crate) fn windows_menu(m: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        let me = window.window_handle();
        let list: Vec<_> = resume::live(cx).into_iter().map(|(h, w)| (h, w.read(cx).title(cx))).collect();
        if list.len() < 2 { return m }
        m.submenu_with_icon(Some(Icon::new(I::AppWindow)), format!("{} ({})", t("Finestre aperte", "Open windows"), list.len()), window, cx, move |m, _, _| list.iter().fold(m, |m, (h, name)| {
            let h = *h;
            // fuori dall'aggiornamento della finestra del menu: può essere proprio quella
            m.item(PopupMenuItem::new(name.clone()).checked(h == me).on_click(move |_, _, cx| cx.defer(move |cx| { let _ = h.update(cx, |_, window, _| window.activate_window()); })))
        }))
    }
    /// Come si chiama questa finestra negli elenchi: la scheda in uso e quante altre ne ha, da salvare comprese.
    pub(crate) fn title(&self, cx: &App) -> String {
        let name = self.front().map_or("Home".to_string(), |d| d.read(cx).label());
        let (more, dirty) = (self.docs.len().saturating_sub(1), self.docs.iter().any(|d| d.read(cx).modified));
        format!("{name}{}{}", if more > 0 { format!(" (+{more})") } else { String::new() }, if dirty { t(" · da salvare", " · unsaved") } else { "" })
    }
    pub(crate) fn set_on_top(&mut self, on: bool, cx: &mut Context<Self>) {
        self.on_top = on;
        let me = self.hwnd;
        cx.spawn(async move |_, _| system::on_top(me, on)).detach();
        cx.notify();
    }
    /// Stacca la scheda in una finestra piccola che resta davanti: si legge lì e si lavora qui.
    pub(crate) fn float(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.index(&d) else { return };
        // l'unica scheda della finestra lascerebbe dietro di sé una finestra vuota: se ne stacca un'altra vista
        let d = if self.docs.len() == 1 { self.twin(&d, window, cx); 1 } else { i };
        let d = self.release(d, window, cx);
        cx.defer(move |cx| open_window(First::Float(d), cx));
    }
}

/// Le finestre com'erano con ogni insieme di schermi. Staccando un monitor si recupera ciò che resta fuori; ricollegandolo ognuna torna al suo posto.
#[derive(Default)]
pub struct Screens {
    now: Vec<[i32; 4]>,
    places: HashMap<Vec<[i32; 4]>, HashMap<isize, [i32; 4]>>,
}
impl Screens {
    /// Un giro di controllo: dà le finestre da spostare, e dove. Senza posto: va solo riportata in vista.
    pub fn check(&mut self, screens: Vec<[i32; 4]>, windows: &[(isize, [i32; 4])]) -> Vec<(isize, Option<[i32; 4]>)> {
        if screens.is_empty() { return Vec::new() }
        let first = self.now.is_empty();
        if first || screens == self.now {
            if self.places.len() > 8 { self.places.retain(|k, _| *k == screens) }
            self.places.insert(screens.clone(), windows.iter().copied().collect());
            self.now = screens;
            return Vec::new();
        }
        let known = self.places.get(&screens);
        let out = windows.iter().map(|(h, _)| (*h, known.and_then(|k| k.get(h)).copied())).collect();
        self.now = screens;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Screens;
    #[test]
    fn unplugging_a_screen_and_plugging_it_back() {
        let (a, b) = ([0, 0, 1920, 1080], [1920, 0, 3840, 1080]);
        let mut s = Screens::default();
        assert!(s.check(vec![a, b], &[(1, [10, 10, 500, 500]), (2, [2000, 10, 2500, 500])]).is_empty());
        // Windows può averne già spostata qualcuna: conta com'erano prima
        assert_eq!(s.check(vec![a], &[(1, [10, 10, 500, 500]), (2, [0, 0, 500, 500])]), [(1, None), (2, None)]);
        assert!(s.check(vec![a], &[(1, [10, 10, 500, 500]), (2, [50, 50, 500, 500])]).is_empty());
        assert_eq!(s.check(vec![a, b], &[(1, [0, 0, 1, 1]), (2, [0, 0, 1, 1]), (3, [0, 0, 1, 1])]), [(1, Some([10, 10, 500, 500])), (2, Some([2000, 10, 2500, 500])), (3, None)]);
        assert!(s.check(vec![], &[]).is_empty());
    }
}
