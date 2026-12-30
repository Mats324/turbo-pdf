//! «Personalizza»: ogni scelta in una pagina sola, applicata subito e reversibile una per una.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::input::Input;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::settings::{Density, Layout, Palette, Settings, Theme as Look};

use crate::bar;
use crate::commands::{self, Cmd};
use crate::engine::{settings, update_settings};
use crate::form::{self, info};
use crate::home::SIZES;
use crate::i18n::t;
use crate::shell::{keys, spec};
use crate::tools::Mode;
use crate::ui::{ACCENTS, caption, choices, hue, press};
use crate::workspace::Workspace;

impl Workspace {
    /// Cambia la barra di un'area, partendo da com'è adesso.
    pub(crate) fn change_bar(&mut self, m: Mode, f: impl FnOnce(&mut Vec<String>), cx: &mut Context<Self>) {
        let mut v = bar::flat(m, &self.layout);
        f(&mut v);
        self.arrange(|l| { l.bars.insert(bar::key(Cmd::Mode(m)), v); }, cx);
    }
    /// Qualunque comando può stare in qualunque barra.
    pub(crate) fn add_to_bar(&mut self, m: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| CommandState::new(window, cx));
        let now = bar::flat(m, &self.layout);
        let specs: std::rc::Rc<Vec<_>> = std::rc::Rc::new(commands::all().into_iter().filter(|s| !now.contains(&bar::key(s.cmd))).collect());
        let (ws, st) = (cx.entity(), state.clone());
        window.open_dialog(cx, move |d, _, cx| {
            let (specs2, ws) = (specs.clone(), ws.clone());
            d.bg(cx.theme().popover).close_button(false).w(px(560.)).p_0().child(Command::new(&st).items(specs.iter().map(|s| CommandItem::new().label(s.label).icon(Icon::new(s.icon.clone())))).placeholder(t("Quale comando aggiungo?", "Which command to add?")).max_h(px(380.)).on_confirm(move |ix, window, cx| {
                let Some(c) = specs2.get(ix.row).map(|s| s.cmd) else { return };
                window.close_dialog(cx);
                ws.update(cx, |w, cx| w.change_bar(m, |v| v.push(bar::key(c)), cx));
            }))
        });
        window.defer(cx, move |window, cx| state.update(cx, |s, cx| s.focus(window, cx)));
    }

    /// Aspetta i prossimi tasti e li dà al comando. Esc rinuncia, Canc toglie la scorciatoia.
    fn capture(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.weak_entity();
        let me = window.window_handle();
        let sub = cx.intercept_keystrokes(move |e, window, cx| {
            if window.window_handle() != me { return }
            let k = &e.keystroke;
            // i soli modificatori non bastano: si aspetta il tasto
            if matches!(k.key.as_str(), "control" | "shift" | "alt" | "platform" | "function" | "ctrl" | "") { return }
            cx.stop_propagation();
            let s = format!("{}{}{}{}", if k.modifiers.control { "ctrl-" } else { "" }, if k.modifiers.alt { "alt-" } else { "" }, if k.modifiers.shift { "shift-" } else { "" }, k.key);
            let _ = ws.update(cx, |w, cx| w.captured(c, &s, window, cx));
        });
        self.keys_note.clear();
        self.capturing = Some((c, sub));
        cx.notify();
    }
    fn captured(&mut self, c: Cmd, s: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.capturing = None;
        let norm = |k: &str| { let mut v: Vec<&str> = k.split('-').collect(); v.sort(); v.join("-") };
        match s {
            "escape" => {}
            "delete" | "backspace" => self.set_key(c, "", window, cx),
            // una lettera da sola scatterebbe mentre si scrive; Tab e Invio servono a muoversi
            s if !s.contains('-') && !s.starts_with('f') || s == "f" || s.starts_with("shift-") && s.len() == 7 => self.keys_note = t("Aggiungi Ctrl o Alt, oppure usa un tasto funzione.", "Add Ctrl or Alt, or use a function key.").into(),
            "alt-f4" | "ctrl-alt-delete" => self.keys_note = t("Questi tasti sono di Windows.", "These keys belong to Windows.").into(),
            s if !commands::valid(s) => self.keys_note = t("Questa combinazione non è utilizzabile.", "This combination cannot be used.").into(),
            s => match commands::list().iter().find(|x| x.cmd != c && norm(&x.key) == norm(s)) {
                Some(o) => self.keys_note = format!("{} {} «{}». {}", keys(s), t("è già di", "already belongs to"), o.label, t("Scegline un'altra o togli prima quella.", "Choose another or remove that one first.")),
                None => self.set_key(c, s, window, cx),
            },
        }
        cx.notify();
    }
    fn set_key(&mut self, c: Cmd, k: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (name, k) = (bar::key(c), k.to_string());
        self.keys_note = if k.is_empty() { format!("«{}»: {}", spec(c).label, t("scorciatoia tolta", "shortcut removed")) } else { format!("«{}»: {}", spec(c).label, keys(&k)) };
        self.restyle(|s| { s.keys.insert(name, k); }, window, cx);
    }

    pub(crate) fn save_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = settings(cx).profile();
        let dir = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join("Documents");
        let rx = cx.prompt_for_new_path(&dir, Some(t("Aspetto turboPDF.json", "turboPDF look.json")));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            let r = serde_json::to_vec_pretty(&v).map_err(anyhow::Error::from).and_then(|b| turbopdf_core::store::write(&p, &b));
            let _ = cx.update(|window, cx| window.push_notification(match r { Ok(()) => Notification::success(t("Profilo salvato", "Profile saved")), Err(e) => Notification::error(format!("{e:#}")) }, cx));
        }).detach();
    }
    pub(crate) fn load_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            let r = std::fs::read(&p[0]).map_err(anyhow::Error::from).and_then(|b| Ok(serde_json::from_slice::<serde_json::Value>(&b)?));
            let _ = this.update_in(cx, |w, window, cx| {
                let mut s = settings(cx).clone();
                match r.and_then(|v| s.adopt(&v)) {
                    Ok(()) => { w.restyle(|x| *x = s, window, cx); window.push_notification(Notification::success(t("Profilo applicato", "Profile applied")), cx) }
                    Err(e) => window.push_notification(Notification::error(format!("{}: {e:#}", t("Questo profilo non si può usare", "This profile cannot be used"))), cx),
                }
            });
        }).detach();
    }

    /// F1: che cosa fa ogni comando dell'area, con i suoi tasti.
    pub(crate) fn help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.mode;
        let lines = bar::shown(m, &self.layout).into_iter().flatten().map(|(c, short)| { let s = spec(c); format!("{short}: {}{}", s.label.trim_end_matches('…'), if s.key.is_empty() { String::new() } else { format!("  [{}]", keys(&s.key)) }) }).collect::<Vec<_>>().join("\n");
        form::show(format!("{}: {}", t("Aiuto", "Help"), m.label()), t("Chiudi", "Close"), vec![
            info(lines),
            info(t("Senza mouse: F6 passa da una zona all'altra, Tab fra i comandi, Invio li avvia. Con uno strumento attivo, Invio mette l'oggetto sulla pagina; le frecce lo spostano, Maiusc e frecce lo ridimensionano.", "Without a mouse: F6 moves between areas, Tab between commands, Enter starts them. With a tool active, Enter puts the object on the page; arrows move it, Shift and arrows resize it.")),
        ], window, cx, |_, _, _| Ok(()));
    }

    fn section(title: &'static str, note: &'static str, changed: bool, reset: impl Fn(&mut Settings) + Clone + 'static, body: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        v_flex().w_full().p_4().gap_2().rounded(px(14.)).border_1().border_color(cx.theme().border)
            .child(h_flex().gap_2().child(v_flex().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_sm().text_color(cx.theme().muted_foreground).child(note)))
                .when(changed, |h| h.child(Button::new(SharedString::from(format!("torna-{title}"))).ghost().small().icon(Icon::new(I::RotateCcw)).label(t("Com'era", "Reset")).on_click(cx.listener(move |w, _, window, cx| { let f = reset.clone(); w.restyle(move |s| f(s), window, cx) })))))
            .children(body).into_any_element()
    }

    pub(crate) fn custom_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let s = settings(cx).clone();
        let d = Settings::default();
        let dark = cx.theme().is_dark();
        let (muted, border, accent) = (cx.theme().muted_foreground, cx.theme().border, cx.theme().primary);
        let ws = cx.entity();
        let set = |f: fn(&mut Settings, usize)| { let ws = ws.downgrade(); move |i: usize, window: &mut Window, cx: &mut App| { let _ = ws.update(cx, |w, cx| w.restyle(|s| f(s, i), window, cx)); } };
        let toggle = |id: &'static str, label: &'static str, on: bool, f: fn(&mut Settings, bool), cx: &mut Context<Self>| h_flex().justify_between().gap_3().child(div().text_sm().flex_1().min_w_0().child(label)).child(Switch::new(id).checked(on).accessibility_label(label).on_click(cx.listener(move |w, on: &bool, window, cx| { let on = *on; w.restyle(move |s| f(s, on), window, cx) }))).into_any_element();

        let swatches = h_flex().flex_wrap().gap_2().children(ACCENTS.iter().enumerate().map(|(i, a)| {
            let on = i == s.accent;
            let name = t(a.0.0, a.0.1);
            let fill: Hsla = rgb(if dark { a.2 } else { a.1 }).into();
            press(("accento", i), name, Some(on), accent, cx).flex().items_center().gap_2().px_2().py_1().rounded(px(9.)).text_sm().when(on, |e| e.border_color(fill))
                .child(div().size(rems(1.2)).rounded_full().bg(fill).flex().items_center().justify_center().when(on, |e| e.child(Icon::new(I::Check).xsmall().text_color(if dark { black() } else { white() })))).child(name)
                .on_click(cx.listener(move |w, _, window, cx| w.restyle(|s| s.accent = i, window, cx)))
        }).collect::<Vec<_>>());
        let sample = h_flex().flex_wrap().gap_2().children(Mode::ALL.map(|m| h_flex().gap_1().text_sm().text_color(hue(m, dark)).child(Icon::new(m.icon()).small()).child(m.label())));

        let looks = Self::section(t("Aspetto", "Look"), t("Fondo della finestra e tema.", "Window background and theme."), s.theme != d.theme || s.material != d.material, |s| { let d = Settings::default(); (s.theme, s.material) = (d.theme, d.material) }, vec![
            Self::look_cards(&ws, cx).into_any_element(),
            choices("p-tema", &[t("Come Windows", "Follow Windows"), t("Chiaro", "Light"), t("Scuro", "Dark")], s.theme as usize, cx, set(|s, i| s.theme = [Look::System, Look::Light, Look::Dark][i])).into_any_element(),
        ], cx);
        let colours = Self::section(t("Colori", "Colours"), t("Nessuna informazione dipende dal solo colore: puoi scegliere liberamente.", "No information depends on colour alone: choose freely."), s.contrast || s.palette != d.palette || s.accent != d.accent, |s| { let d = Settings::default(); (s.contrast, s.palette, s.accent) = (false, d.palette, d.accent) }, vec![
            toggle("p-contrasto", t("Alto contrasto: bianco e nero pieni, bordi visibili (automatico se attivo in Windows)", "High contrast: full black and white, visible borders (automatic if on in Windows)"), s.contrast, |s, on| s.contrast = on, cx),
            caption(t("Colore delle azioni", "Action colour"), cx).into_any_element(), swatches.into_any_element(),
            caption(t("Colori delle aree", "Area colours"), cx).into_any_element(),
            choices("p-tavolozza", &[t("Uno per area", "One per area"), t("Adatti al daltonismo", "Colour-blind safe"), t("Uno solo", "Single")], s.palette as usize, cx, set(|s, i| s.palette = [Palette::Areas, Palette::Safe, Palette::Plain][i])).into_any_element(),
            sample.into_any_element(),
        ], cx);
        let sizes = Self::section(t("Testi, spazi e movimento", "Text, space and motion"), t("Tutto si ingrandisce insieme, senza perdere comandi.", "Everything grows together, without losing commands."), s.text_size != d.text_size || s.density != d.density || s.still || s.layout.labels, |s| { let d = Settings::default(); (s.text_size, s.density, s.still, s.layout.labels) = (d.text_size, d.density, false, false) }, vec![
            caption(t("Grandezza dei testi, in %", "Text size, in %"), cx).into_any_element(),
            choices("p-testi", &["90", "100", "115", "130", "160", "200"], SIZES.iter().position(|x| *x == s.text_size).unwrap_or(1), cx, set(|s, i| s.text_size = SIZES[i])).into_any_element(),
            caption(t("Dimensione dei comandi", "Command size"), cx).into_any_element(),
            choices("p-spazi", &[t("Compatti", "Compact"), t("Normali", "Normal"), t("Grandi, per il tocco", "Large, for touch")], s.density as usize, cx, set(|s, i| s.density = [Density::Compact, Density::Normal, Density::Large][i])).into_any_element(),
            toggle("p-nomi", t("Nomi sempre visibili accanto alle icone", "Names always visible next to icons"), s.layout.labels, |s, on| s.layout.labels = on, cx),
            toggle("p-fermo", t("Niente animazioni", "No animations"), s.still, |s, on| s.still = on, cx),
        ], cx);

        // aree e barre
        let shown = bar::areas(&self.layout);
        let hidden: Vec<Mode> = Mode::ALL.into_iter().filter(|m| !shown.contains(m)).collect();
        let step = |id: SharedString, icon: I, name: &'static str, cx: &mut Context<Self>, f: Box<dyn Fn(&mut Layout)>| Button::new(id).ghost().xsmall().icon(Icon::new(icon)).accessibility_label(name).tooltip(name).on_click(cx.listener(move |w, _, _, cx| w.arrange(|l| f(l), cx)));
        let full = |l: &Layout| -> Vec<String> { bar::areas(l).into_iter().map(|m| bar::key(Cmd::Mode(m))).collect() };
        let mut list: Vec<AnyElement> = Vec::new();
        for m in shown.iter().copied() {
            let k = bar::key(Cmd::Mode(m));
            let (up, down, off) = (k.clone(), k.clone(), k.clone());
            let n = bar::shown(m, &self.layout).iter().map(Vec::len).sum::<usize>();
            list.push(h_flex().gap_2().py_1().border_b_1().border_color(border)
                .child(Icon::new(m.icon()).small().text_color(hue(m, dark))).child(div().w(rems(6.)).text_sm().child(m.label()))
                .child(div().flex_1().min_w_0().text_xs().text_color(muted).truncate().child(format!("{n} {}", t("comandi", "commands"))))
                .child(step(format!("su-{k}").into(), I::ArrowUp, t("Sposta su", "Move up"), cx, Box::new(move |l| { l.areas = full(l); bar::shift(&mut l.areas, &up, -1) })))
                .child(step(format!("giu-{k}").into(), I::ArrowDown, t("Sposta giù", "Move down"), cx, Box::new(move |l| { l.areas = full(l); bar::shift(&mut l.areas, &down, 1) })))
                .child(step(format!("via-{k}").into(), I::EyeOff, t("Nascondi", "Hide"), cx, Box::new(move |l| { l.areas = full(l); if l.areas.len() > 1 { l.areas.retain(|a| *a != off) } })))
                .child(Button::new(SharedString::from(format!("piu-{k}"))).ghost().xsmall().icon(Icon::new(I::Plus)).label(t("Comando", "Command")).on_click(cx.listener(move |w, _, window, cx| w.add_to_bar(m, window, cx)))).into_any_element());
        }
        for m in hidden {
            let k = bar::key(Cmd::Mode(m));
            list.push(h_flex().gap_2().py_1().child(Icon::new(m.icon()).small().text_color(muted)).child(div().flex_1().text_sm().text_color(muted).child(format!("{} ({})", m.label(), t("nascosta", "hidden")))).child(step(format!("mostra-{k}").into(), I::Eye, t("Mostra", "Show"), cx, Box::new(move |l| { l.areas = full(l); l.areas.push(k.clone()) }))).into_any_element());
        }
        list.push(div().text_sm().text_color(muted).child(t("Nella barra: tasto destro su un comando per spostarlo o toglierlo. I pannelli si allargano dal bordo, anche con le frecce.", "In the bar: right-click a command to move or remove it. Panels resize from their edge, also with the arrow keys.")).into_any_element());
        let places = Self::section(t("Aree, barre e pannelli", "Areas, bars and panels"), t("Tieni solo ciò che usi, nell'ordine che preferisci.", "Keep only what you use, in the order you like."), self.layout != Layout::default(), |s| s.layout = Layout::default(), list, cx);

        // scorciatoie
        let q = self.keys_query.read(cx).value().to_lowercase();
        let waiting = self.capturing.as_ref().map(|c| c.0);
        let all = commands::list();
        let rows: Vec<AnyElement> = all.iter().filter(|x| !x.label.is_empty() && (if q.is_empty() { !x.key.is_empty() || waiting == Some(x.cmd) || s.keys.contains_key(&bar::key(x.cmd)) } else { x.label.to_lowercase().contains(&q) || keys(&x.key).to_lowercase().contains(&q) })).take(80).map(|x| {
            let (c, k) = (x.cmd, bar::key(x.cmd));
            let mine = s.keys.contains_key(&k);
            h_flex().gap_2().py_0p5().border_b_1().border_color(border).child(Icon::new(x.icon.clone()).small().text_color(muted)).child(div().flex_1().min_w_0().text_sm().truncate().child(x.label))
                .child(Button::new(SharedString::from(format!("tasti-{k}"))).outline().small().label(if waiting == Some(c) { t("Premi i tasti…", "Press the keys…").to_string() } else if x.key.is_empty() { t("Nessuna", "None").into() } else { keys(&x.key) }).accessibility_label(format!("{}: {}", x.label, t("cambia scorciatoia", "change shortcut"))).on_click(cx.listener(move |w, _, window, cx| w.capture(c, window, cx))))
                .when(mine, |h| h.child(Button::new(SharedString::from(format!("prima-{k}"))).ghost().xsmall().icon(Icon::new(I::RotateCcw)).accessibility_label(t("Riporta com'era", "Reset")).tooltip(t("Riporta com'era", "Reset")).on_click(cx.listener(move |w, _, window, cx| { let k = k.clone(); w.restyle(move |s| { s.keys.remove(&k); }, window, cx) })))).into_any_element()
        }).collect();
        let mut body = vec![Input::new(&self.keys_query).cleanable(true).into_any_element()];
        if waiting.is_some() { body.push(div().text_sm().child(t("Premi la nuova combinazione. Esc rinuncia, Canc toglie la scorciatoia.", "Press the new combination. Esc cancels, Delete removes the shortcut.")).into_any_element()) }
        if !self.keys_note.is_empty() { body.push(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(self.keys_note.clone()).into_any_element()) }
        body.extend(rows);
        let shortcuts = Self::section(t("Scorciatoie", "Shortcuts"), t("Cerca un comando qualsiasi per dargli i tuoi tasti.", "Find any command to give it your own keys."), !s.keys.is_empty(), |s| s.keys.clear(), body, cx);

        let profile = Self::section(t("Profilo", "Profile"), t("Porta il tuo aspetto su un altro PC. Non contiene documenti, nomi o chiavi.", "Take your look to another PC. It holds no documents, names or keys."), false, |_| (), vec![
            h_flex().flex_wrap().gap_2()
                .child(Button::new("p-salva").outline().small().icon(Icon::new(I::Download)).label(t("Salva…", "Save…")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::SaveProfile, window, cx))))
                .child(Button::new("p-carica").outline().small().icon(Icon::new(I::Upload)).label(t("Carica…", "Load…")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::LoadProfile, window, cx))))
                .child(Button::new("p-lingua").outline().small().icon(Icon::new(I::Languages)).label(t("Lingua e nome…", "Language and name…")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Settings, window, cx))))
                .child(Button::new("p-tutto").ghost().small().icon(Icon::new(I::RotateCcw)).label(t("Riporta tutto com'era", "Reset everything")).on_click(cx.listener(|w, _, window, cx| w.reset_all(window, cx)))).into_any_element(),
        ], cx);
        let start = Self::section(t("Avvio e recupero", "Start and recovery"), t("Le modifiche non salvate tornano sempre, anche dopo un blocco o uno spegnimento.", "Unsaved changes always come back, even after a crash or a shutdown."), !s.resume || s.private, |s| (s.resume, s.private) = (true, false), vec![
            toggle("p-riprendi", t("All'avvio riapri finestre e schede dell'ultima volta", "On start reopen last time's windows and tabs"), s.resume, |s, on| s.resume = on, cx),
            toggle("p-privato", t("Non ricordare i documenti: niente recenti, schede e chiusure sul disco. Il lavoro non salvato torna lo stesso", "Do not remember documents: no recent files, tabs or closed list on disk. Unsaved work still comes back"), s.private, |s, on| s.private = on, cx),
        ], cx);
        let tabs = Self::section(t("Schede e finestre", "Tabs and windows"), t("Trascina una scheda per riordinarla, sulla pagina per affiancarla, fuori per farne una finestra.", "Drag a tab to reorder it, onto the page to put it beside, outside to make a window."), s.tabs != Default::default(), |s| s.tabs = Default::default(), vec![
            toggle("p-accanto", t("Apri i documenti accanto alla scheda in uso", "Open documents next to the current tab"), s.tabs.beside, |s, on| s.tabs.beside = on, cx),
            toggle("p-passaggio", t("I recenti si aprono in una scheda temporanea, che il successivo sostituisce", "Recent files open in a temporary tab, replaced by the next one"), s.tabs.preview, |s, on| s.tabs.preview = on, cx),
            toggle("p-memoria", t("Tieni in memoria anche le schede che non guardi: più pronte, più RAM", "Keep tabs you are not viewing in memory: quicker, more RAM"), s.tabs.keep, |s, on| s.tabs.keep = on, cx),
            toggle("p-finestre", t("Apri ogni documento in una sua finestra", "Open each document in its own window"), s.tabs.windows, |s, on| s.tabs.windows = on, cx),
        ], cx);
        let wide = window.viewport_size().width / window.rem_size() > 72.0;
        let (left, right) = (v_flex().flex_1().min_w_0().gap_3().child(looks).child(colours).child(sizes), v_flex().flex_1().min_w_0().gap_3().child(places).child(tabs).child(start).child(profile));
        div().id("personalizza-pagina").size_full().overflow_y_scroll().child(v_flex().w_full().max_w(rems(84.)).mx_auto().map(|e| if window.viewport_size().width / window.rem_size() > 48.0 { e.px_8().py_6() } else { e.px_4().py_4() }).gap_4()
            .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(t("Personalizza", "Customise")))
            .child(if wide { h_flex().items_start().gap_3().child(left).child(right) } else { v_flex().gap_3().child(left).child(right) })
            .child(shortcuts)).into_any_element()
    }

    fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        form::show(t("Riportare tutto com'era?", "Reset everything?"), t("Riporta com'era", "Reset"), vec![info(t("Aspetto, colori, testi, barre e scorciatoie tornano quelli di partenza. Documenti e file recenti non cambiano. Se vuoi conservarli, salva prima il profilo.", "Look, colours, text, bars and shortcuts go back to the start. Documents and recent files do not change. To keep them, save the profile first."))], window, cx, move |_, window, cx| {
            let p = Settings { welcomed: true, ..Settings::default() }.profile();
            update_settings(cx, |_| ());
            ws.update(cx, |w, cx| w.restyle(|s| { let _ = s.adopt(&p); }, window, cx));
            Ok(())
        });
    }
}
