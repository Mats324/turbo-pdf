//! Finestra principale: documenti aperti, comandi, finestre di dialogo. Il disegno sta in `shell`, `inspect` e `home`.
use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, Theme, ThemeMode, TitleBar, WindowExt as _};
use gpui_kit::*;
use turbopdf_core::FindOptions;
use turbopdf_core::dock::{self, Edge, Panel};
use turbopdf_core::session::{Tab, Win};
use turbopdf_core::settings::{Layout, Material, Theme as Look};
use turbopdf_cos::annot::{Shape, Style as Pen};

use crate::ai::Assistant;
use crate::commands::{self, Cmd};
use crate::doc::{Doc, DocEvent, Fit, Load};
use crate::engine::{self, settings, update_settings};
use crate::grid::{Grid, PageAct, Picked};
use crate::ops::Running;
use crate::form::{self, check, choice, info, text};
use crate::i18n::t;
use crate::sign_pad::SignPad;
use crate::start::Request;
use crate::tools::{Mode, Tool};

pub struct Workspace {
    pub docs: Vec<Entity<Doc>>,
    pub active: usize,
    /// Lato che si nasconde da solo, aperto adesso sopra la pagina.
    pub(crate) peeking: Option<Edge>,
    /// Appena richiuso da un clic fuori: se quel clic era sul suo richiamo, non deve riaprirlo.
    pub(crate) folded: Option<(Edge, std::time::Instant)>,
    /// Larghezza, altezza e rem dell'ultimo disegno: da qui si decide che cosa ci sta.
    pub(crate) view: (f32, f32, f32),
    /// Pannello che si trascina, e dove finirebbe.
    pub(crate) docking: Option<(Panel, dock::Target)>,
    /// Distanza fra il puntatore e l'angolo del pannello che si sposta, e dove si è premuto.
    pub(crate) sliding: Option<(f32, f32)>,
    pub(crate) pressed: Point<Pixels>,
    /// Grandezza dello spazio di lavoro, misurata a ogni disegno.
    pub(crate) field: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    pub mode: Mode,
    pub(crate) home: bool,
    /// Al posto della Home, la pagina «Personalizza».
    pub(crate) custom: bool,
    pub(crate) keys_query: Entity<InputState>,
    /// Comando che aspetta i nuovi tasti, con l'ascolto che li prende prima di tutti.
    pub(crate) capturing: Option<(Cmd, Subscription)>,
    pub(crate) keys_note: String,
    /// Esito di un controllo sul documento, nel pannello destro.
    pub(crate) report: Option<crate::report::Report>,
    pub(crate) focus: FocusHandle,
    /// Aree raggiungibili con F6: colonna, barra, pannelli a sinistra, a destra e in basso.
    pub(crate) zones: [FocusHandle; 5],
    pub(crate) query: Entity<InputState>,
    pub(crate) find_options: FindOptions,
    pub(crate) thumbs: UniformListScrollHandle,
    pub(crate) thumb_at: std::cell::Cell<usize>,
    pub(crate) hits: UniformListScrollHandle,
    pub(crate) presenting: bool,
    pub(crate) material: Material,
    pub(crate) hwnd: isize,
    pub(crate) dropping: bool,
    pub(crate) layout: Layout,
    /// Sotto una certa larghezza resta un solo pannello: quello aperto per ultimo.
    pub(crate) last_right: bool,
    pub(crate) free: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    pub(crate) holes: std::rc::Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    pub(crate) export: Export,
    pub(crate) width: Entity<SliderState>,
    pub(crate) opacity: Entity<SliderState>,
    /// Lettura ad alta voce in corso: lasciarla la ferma.
    pub(crate) reading: Option<(turbopdf_win::speech::Reader, EntityId)>,
    /// Schede senza pagine: dormono, si aprono o non si sono aperte.
    pub(crate) dozing: std::collections::HashSet<EntityId>,
    /// Aperte adesso dall'utente, e non ancora arrivate.
    fresh: std::collections::HashSet<EntityId>,
    /// Si sta aspettando la fine di un'operazione per chiudere.
    pub(crate) leaving: bool,
    pub(crate) previews: HashMap<PathBuf, Option<std::sync::Arc<RenderImage>>>,
    pub running: Vec<Running>,
    pub next_job: usize,
    pub(crate) grid: Option<Entity<Grid>>,
    /// Un assistente per documento: la conversazione segue la scheda.
    pub(crate) assistants: HashMap<EntityId, Entity<Assistant>>,
    /// Comandi scelti prima del documento, da avviare quando è pronto.
    pending: HashMap<PathBuf, Cmd>,
    looked: Option<std::time::SystemTime>,
    pub(crate) tint: Option<Hsla>,
    /// Campo in compilazione: documento, indice, riquadro e casella di testo.
    pub(crate) typing: Option<(Entity<Doc>, usize, Bounds<Pixels>, Entity<InputState>)>,
    /// Ciò che si sta scrivendo sulla pagina, e ciò che si è appena confermato, finché non è disegnato.
    pub(crate) writing: Option<crate::write::Writing>,
    pub(crate) fading: Option<crate::write::Writing>,
    pub(crate) last_look: crate::write::Look,
    /// La colonna si allarga quando il puntatore ci sta sopra.
    pub(crate) rail_open: bool,
    pub(crate) rail_over: bool,
    /// Una scheda può passare a un'altra finestra: il suo ascolto se ne va con lei.
    listening: HashMap<EntityId, Subscription>,
    pub(crate) table: Option<crate::board::Board>,
    /// Sempre davanti alle altre finestre, e ridotta all'essenziale.
    pub(crate) on_top: bool,
    pub(crate) compact: bool,
    pub(crate) carry: Option<crate::tabs::Carry>,
    pub(crate) strip: ScrollHandle,
    /// Schede nell'ordine in cui si sono guardate, l'ultima in fondo.
    pub(crate) visited: Vec<EntityId>,
    pub(crate) _subs: Vec<Subscription>,
}

/// Scelte per l'esportazione, tenute fra un file e l'altro.
pub struct Export {
    pub format: usize,
    pub pages: Entity<InputState>,
    pub dpi: usize,
    pub error: String,
}

/// Con che cosa si apre una finestra.
pub enum First {
    Asked(Request),
    /// Una finestra dell'ultima volta, con ciò che è stato chiesto adesso.
    Back(Win, Request),
    /// Gli ultimi avvii si sono interrotti: prima si chiede.
    Trouble(Vec<Win>, Request),
    /// Una scheda staccata, con l'angolo della finestra se la si è lasciata in un punto.
    Tab(Entity<Doc>, Option<Point<Pixels>>),
    /// Una scheda in una finestra piccola, sempre davanti.
    Float(Entity<Doc>),
}

/// Richiesta di un'altra copia del programma: va alla finestra in uso.
pub fn deliver(r: Request, cx: &mut App) {
    let front = cx.active_window();
    let list = &cx.global::<engine::Engine>().windows;
    let Some((h, w)) = list.iter().find(|w| Some(w.0) == front).or(list.last()).cloned() else { return };
    let _ = h.update(cx, |_, window, cx| { window.activate_window(); let _ = w.update(cx, |w, cx| w.serve(r, window, cx)); });
}

fn hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Un po' più in basso e a destra della finestra in uso: esattamente sopra, sembrerebbe che non si sia aperto nulla.
fn beside_last(cx: &mut App) -> Option<WindowBounds> {
    let front = cx.active_window();
    let list = &cx.global::<engine::Engine>().windows;
    let h = list.iter().filter(|w| w.1.upgrade().is_some()).map(|w| w.0).filter(|h| Some(*h) == front).chain(list.last().map(|w| w.0)).next()?;
    let WindowBounds::Windowed(b) = h.update(cx, |_, window, _| window.window_bounds()).ok()? else { return None };
    let [x, y, w, h] = [b.origin.x + px(32.), b.origin.y + px(32.), b.size.width, b.size.height].map(f32::from);
    crate::resume::placed(&Win { bounds: [x, y, w, h], ..Win::default() }, cx)
}

pub fn open_window(first: First, cx: &mut App) {
    let place = match &first {
        First::Back(w, _) => crate::resume::placed(w, cx),
        First::Float(_) => beside_last(cx).map(|b| WindowBounds::Windowed(Bounds::new(b.get_bounds().origin, size(px(720.), px(620.))))),
        First::Tab(_, Some(p)) => Some(WindowBounds::Windowed(Bounds::new(*p, size(px(1100.), px(800.))))),
        _ => None,
    }.or_else(|| beside_last(cx));
    let options = WindowOptions {
        titlebar: Some(TitleBar::title_bar_options()),
        window_bounds: Some(place.unwrap_or_else(|| WindowBounds::centered(None, size(px(1360.), px(880.)), cx))),
        window_min_size: Some(size(px(480.), px(400.))),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        window.set_window_title("turboPDF");
        let ws = cx.new(|cx| Workspace::new(window, cx));
        let w = ws.downgrade();
        window.on_window_should_close(cx, move |window, cx| w.update(cx, |w, cx| w.may_close(window, cx)).unwrap_or(true));
        let entry = (window.window_handle(), ws.downgrade());
        let open = &mut cx.global_mut::<engine::Engine>().windows;
        open.retain(|w| w.1.upgrade().is_some());
        open.push(entry);
        ws.update(cx, |w, cx| {
            w.apply_look(window, cx);
            match first {
                // avvisi e finestre di dialogo vogliono la finestra già pronta: qui la si sta ancora costruendo
                First::Asked(r) => { let ws = cx.entity(); window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.serve(r, window, cx))) }
                First::Back(win, r) => {
                    let ws = cx.entity();
                    window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.back(win, r, window, cx)))
                }
                First::Trouble(wins, r) => window.defer(cx, move |window, cx| crate::resume::ask(wins, r, window, cx)),
                First::Tab(d, _) => { let ws = cx.entity(); window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.adopt(d, window, cx))) }
                First::Float(d) => {
                    (w.compact, w.layout.left, w.layout.right) = (true, false, false);
                    w.set_on_top(true, cx);
                    let ws = cx.entity();
                    window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.adopt(d, window, cx)));
                }
            }
        });
        let later = cx.to_async();
        turbopdf_win::system::on_session_end(hwnd(window), move || { later.update(crate::resume::emergency); });
        // rustyfiles riscrive il file quando cambia aspetto
        if crate::look::path().is_some() {
            let w = ws.downgrade();
            window.spawn(cx, async move |cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                    let now = cx.background_executor().spawn(async { crate::look::stamp() }).await;
                    let r = cx.update(|window, cx| w.update(cx, |w, cx| if w.looked != now { w.apply_look(window, cx) }));
                    if !matches!(r, Ok(Ok(()))) { break }
                }
            }).detach();
        }
        window.focus(&ws.read(cx).focus.clone(), cx);
        ws
    })
    .detach_and_log_err(cx);
}

impl Workspace {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Cerca nel documento", "Find in document")));
        let subs = vec![
            cx.subscribe_in(&query, window, |w: &mut Self, _, e: &InputEvent, _, cx| match e {
                InputEvent::Change => w.search(cx),
                InputEvent::PressEnter { shift, .. } => {
                    let by = if *shift { -1 } else { 1 };
                    if let Some(d) = w.doc() { d.update(cx, |d, cx| d.step_hit(by, cx)) }
                }
                _ => {}
            }),
            cx.observe_window_appearance(window, |w, window, cx| w.apply_look(window, cx)),
        ];
        let slider = |a: f32, b: f32, step: f32, v: f32, cx: &mut Context<Self>| cx.new(|_| SliderState::new().min(a).max(b).step(step).default_value(v));
        let (width, opacity) = (slider(0.5, 12.0, 0.5, 1.5, cx), slider(10.0, 100.0, 5.0, 100.0, cx));
        let mut subs = subs;
        let keys_query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Cerca un comando", "Find a command")));
        subs.push(cx.subscribe(&keys_query, |_: &mut Self, _, e: &InputEvent, cx| if matches!(e, InputEvent::Change) { cx.notify() }));
        subs.push(cx.subscribe(&width, |w: &mut Self, _, e: &SliderEvent, cx| if let SliderEvent::Change(v) = e { w.pen(|p| p.width = v.start(), cx) }));
        subs.push(cx.subscribe(&opacity, |w: &mut Self, _, e: &SliderEvent, cx| if let SliderEvent::Change(v) = e { w.pen(|p| p.opacity = v.start() / 100.0, cx) }));
        let export = Export { format: 0, pages: cx.new(|cx| InputState::new(window, cx).placeholder(t("Tutte, oppure 1-3,8", "All, or 1-3,8"))), dpi: 1, error: String::new() };
        subs.push(cx.subscribe(&export.pages, |w: &mut Self, _, e: &InputEvent, cx| if matches!(e, InputEvent::Change) { w.export.error.clear(); cx.notify() }));
        Self {
            docs: Vec::new(), active: 0, peeking: None, folded: None, view: (85.0, 55.0, 16.0), docking: None, sliding: None, pressed: Point::default(), field: Default::default(), mode: Mode::Read, home: true, custom: false, keys_query, capturing: None, keys_note: String::new(), report: None, focus: cx.focus_handle(), zones: std::array::from_fn(|_| cx.focus_handle()), query, find_options: FindOptions::default(), thumbs: UniformListScrollHandle::new(), thumb_at: std::cell::Cell::new(0), hits: UniformListScrollHandle::new(),
            presenting: false, material: Material::Solid, hwnd: hwnd(window), dropping: false, layout: { let mut l = settings(cx).layout.clone(); l.dock.tidy(); l }, last_right: false, free: Default::default(), holes: Default::default(), export, width, opacity, reading: None, dozing: Default::default(), fresh: Default::default(), leaving: false, previews: HashMap::new(), running: Vec::new(), next_job: 0, grid: None, assistants: HashMap::new(), pending: HashMap::new(), looked: None, tint: None, typing: None, writing: None, fading: None, last_look: crate::write::Look { family: "Arial".into(), size: 12.0, bold: false, italic: false, color: [0.0; 3], align: turbopdf_cos::edit::Align::Left }, rail_open: false, rail_over: false, listening: HashMap::new(), table: None, on_top: false, compact: false, carry: None, strip: ScrollHandle::new(), visited: Vec::new(), _subs: subs,
        }
    }
    /// La scheda in uso, anche se non ha ancora pagine.
    pub fn front(&self) -> Option<&Entity<Doc>> {
        self.docs.get(self.active)
    }
    /// Il documento in uso, se è pronto.
    pub fn doc(&self) -> Option<Entity<Doc>> {
        self.front().filter(|d| !self.dozing.contains(&d.entity_id())).cloned()
    }

    /// Apre ciò che è stato chiesto dalla riga di comando, dal tasto destro o da un'altra copia del programma.
    fn serve(&mut self, r: Request, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ops::Tool as Op;
        match r.tool() {
            Some(Op::Merge) => self.merge_dialog(r.files, window, cx),
            Some(Op::Create) if !r.files.is_empty() => self.create_from(r.files, window, cx),
            k => {
                for f in &r.files {
                    if let Some(k) = k { self.pending.insert(f.clone(), Cmd::Op(k)); }
                }
                self.open_paths(r.files, window, cx);
            }
        }
    }
    pub(crate) fn run_pending(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.pending.remove(path) { self.run(c, window, cx) }
    }

    /// Tema e materiale. Il vetro ripiega su Mica, Mica su un colore pieno.
    pub fn apply_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = settings(cx).clone();
        let host = crate::look::load();
        self.looked = crate::look::stamp();
        if let Some(h) = &host { crate::i18n::set_english(!h.italian) }
        let dark = match s.theme {
            _ if host.is_some() => host.as_ref().is_some_and(|h| h.dark),
            Look::System => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
            Look::Light => false,
            Look::Dark => true,
        };
        Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, Some(window), cx);
        // cornice e Mica devono seguire l'app, non Windows, o il testo finisce su fondo dello stesso tono
        gpui_platform_windows::set_frame_dark(Some(dark));
        // il contrasto elevato di Windows vale più di ogni scelta fatta qui
        let contrast = s.contrast || turbopdf_win::system::high_contrast();
        crate::ui::set_style(crate::ui::Style { palette: s.palette, contrast, density: s.density, accent: s.accent });
        cx.set_reduce_motion(s.still || turbopdf_win::system::wants_stillness());
        commands::rebind(&s.keys, cx);
        let accent = crate::ui::accent(dark);
        let th = Theme::global_mut(cx);
        let pick = |l: u32, d: u32| -> Hsla { rgb(if dark { d } else { l }).into() };
        th.background = pick(0xffffff, 0x20242d);
        th.sidebar = pick(0xf3f5f9, 0x171a21);
        th.muted = pick(0xeceff5, 0x2a2f3a);
        th.border = pick(0xdfe3ec, 0x333947);
        th.foreground = pick(0x1b1f2a, 0xeef1f7);
        th.muted_foreground = pick(0x5d6578, 0xa3abbd);
        th.popover = pick(0xffffff, 0x262b35);
        th.list_hover = pick(0xeceff5, 0x2a2f3a);
        if contrast {
            let (ink, sheet): (Hsla, Hsla) = if dark { (white(), black()) } else { (black(), white()) };
            (th.background, th.sidebar, th.popover) = (sheet, sheet, sheet);
            (th.foreground, th.muted_foreground, th.border, th.popover_foreground, th.input) = (ink, ink, ink, ink, ink);
            (th.muted, th.list_hover) = (pick(0xe6e6e6, 0x262626), pick(0xd0d0d0, 0x3a3a3a));
        }
        // in alto coprirebbero la barra dei comandi per qualche secondo dopo ogni azione
        th.notification.placement = Anchor::BottomCenter;
        th.notification.margins.bottom = px(64.);
        th.font_size = px(16.0 * s.text_size.clamp(80, 200) as f32 / 100.0);
        (th.primary, th.primary_hover, th.ring) = (accent, accent.opacity(0.9), accent);
        th.primary_foreground = if dark { rgb(0x10131a).into() } else { white() };
        (th.slider_bar, th.tokens.slider_bar) = (accent, accent.into());
        th.tokens.primary = accent.into();
        (th.button_primary, th.button_primary_hover, th.button_primary_active, th.button_primary_foreground) = (accent, accent.opacity(0.88), accent.opacity(0.78), th.primary_foreground);
        (th.tokens.button_primary, th.tokens.button_primary_hover, th.tokens.button_primary_active) = (accent.into(), accent.opacity(0.88).into(), accent.opacity(0.78).into());
        th.tokens.primary_foreground = th.primary_foreground.into();
        self.tint = None;
        if let Some(h) = &host {
            if let Some(c) = h.accent { (th.primary, th.primary_hover, th.ring, th.tokens.primary) = (c, c.opacity(0.9), c, c.into()) }
            if let Some(c) = h.accent_text { (th.primary_foreground, th.tokens.primary_foreground) = (c, c.into()) }
            if let Some(c) = h.text { th.foreground = c }
            if let Some(c) = h.muted { th.muted_foreground = c }
            if let Some(c) = h.border { th.border = c }
            if let Some(c) = h.danger { th.danger = c }
            // finestre e menu stanno sopra le pagine: mai trasparenti
            if let Some(c) = h.card { th.popover = c.opacity(1.0) }
            if let Some(f) = &h.font { th.font_family = f.clone() }
            th.font_size = px(16.0 * h.text_percent / 100.0);
            self.tint = h.window;
            if let Some([frost, tint, refraction, saturation]) = h.glass { rf_glass::set_look(rf_glass::LookParams { frost, tint, refraction, saturation }) }
        }
        let mut m = if !contrast && turbopdf_win::system::allows_transparency() { host.as_ref().map_or(s.material, |h| h.material) } else { Material::Solid };
        if self.material == Material::Glass && m != Material::Glass {
            rf_glass::detach(self.hwnd);
        }
        if m == Material::Glass {
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            if rf_glass::attach(self.hwnd, dark) {
                rf_glass::set_dark(self.hwnd, dark);
                let h = self.hwnd;
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(700)).await;
                    if let rf_glass::GlassState::Failed(why) = rf_glass::state(h) {
                        log::warn!("vetro non disponibile: {why}");
                        let _ = this.update_in(cx, |w, window, cx| w.fall_back(window, cx));
                    }
                })
                .detach();
            } else {
                m = Material::Mica;
            }
        }
        if m == Material::Mica {
            window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
        } else if m == Material::Solid {
            window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        }
        if m != Material::Solid {
            Theme::global_mut(cx).tokens.background = transparent_black().into();
        }
        self.material = m;
        cx.refresh_windows();
    }
    /// Cambia le preferenze d'aspetto e le applica subito, qui e nelle altre finestre.
    pub fn restyle(&mut self, f: impl FnOnce(&mut turbopdf_core::settings::Settings), window: &mut Window, cx: &mut Context<Self>) {
        let before = settings(cx).layout.clone();
        update_settings(cx, f);
        // la disposizione è di ogni finestra: cambia ovunque solo se è quella che si è scelto di cambiare
        let layout = Some(settings(cx).layout.clone()).filter(|l| *l != before);
        if let Some(l) = &layout { self.layout = l.clone() }
        self.apply_look(window, cx);
        let me = window.window_handle();
        let others: Vec<_> = cx.global::<engine::Engine>().windows.iter().filter(|w| w.0 != me).cloned().collect();
        cx.defer(move |cx| for (h, w) in others { let layout = layout.clone(); let _ = h.update(cx, |_, window, cx| { let _ = w.update(cx, |w, cx| { if let Some(l) = layout { w.layout = l } w.apply_look(window, cx) }); }); });
        cx.notify();
    }
    /// Cambia la disposizione e la ricorda.
    pub fn arrange(&mut self, f: impl FnOnce(&mut Layout), cx: &mut Context<Self>) {
        f(&mut self.layout);
        let l = self.layout.clone();
        update_settings(cx, |s| s.layout = l);
        cx.notify();
    }
    fn pen(&mut self, f: impl FnOnce(&mut Pen), cx: &mut Context<Self>) {
        if let Some(d) = self.doc() { d.update(cx, |d, cx| { f(&mut d.pen); cx.notify() }) }
    }
    fn fall_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.material = Material::Mica;
        window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
        cx.notify();
    }

    // ---- file ----

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.docs.iter().position(|d| d.read(cx).path == path) {
            self.activate(i, window, cx);
            if self.doc().is_some() { self.run_pending(&path, window, cx) }
            return;
        }
        // già in un'altra finestra: si va lì. Una seconda vista si chiede, non capita
        if let Some((h, w)) = crate::tabs::others(cx).into_iter().find(|w| w.1.read(cx).docs.iter().any(|d| d.read(cx).path == path)) {
            let then = self.pending.remove(&path);
            cx.defer(move |cx| { let _ = h.update(cx, |_, window, cx| { window.activate_window(); w.update(cx, |w, cx| { if let Some(c) = then { w.pending.insert(path.clone(), c); } w.open_path(path, window, cx) }); }); });
            return;
        }
        let d = cx.new(|cx| Doc::asleep(path, None, cx));
        self.fresh.insert(d.entity_id());
        self.adopt(d, window, cx);
    }
    /// Un documento già aperto in qualunque finestra, di cui fare un'altra vista.
    fn lead(&self, d: &Entity<Doc>, cx: &Context<Self>) -> Option<Entity<Doc>> {
        let path = d.read(cx).path.clone();
        let fits = |x: &&Entity<Doc>| *x != d && { let x = x.read(cx); x.path == path && matches!(x.load, Load::Ready | Load::Loading) };
        self.docs.iter().find(fits).cloned().or_else(|| crate::tabs::others(cx).iter().find_map(|w| w.1.read(cx).docs.iter().find(fits).cloned()))
    }
    /// Carica una scheda che dorme. `quiet`: non l'ha chiesto nessuno, quindi niente domande.
    pub(crate) fn rouse(&mut self, d: &Entity<Doc>, quiet: bool, cx: &mut Context<Self>) {
        if d.read(cx).load != Load::Asleep { return }
        let lead = self.lead(d, cx);
        d.update(cx, |d, cx| { d.quiet = quiet; d.wake(None, lead, cx) });
    }
    pub(crate) fn retry(&mut self, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        if d.read(cx).load == Load::Locked { return self.ask_password(d.clone(), false, false, window, cx) }
        let lead = self.lead(d, cx);
        d.update(cx, |d, cx| { d.quiet = false; d.wake(None, lead, cx) });
    }
    fn ask_password(&mut self, d: Entity<Doc>, lost: bool, wrong: bool, window: &mut Window, cx: &mut Context<Self>) {
        let msg = if wrong { t("La password non è giusta. Riprova.", "Wrong password. Try again.") } else if lost { t("Ci sono modifiche non salvate, protette dalla stessa password. Se la rimandi, restano al sicuro.", "There are unsaved changes, protected by the same password. If you put it off, they stay safe.") } else { t("Questo PDF è protetto.", "This PDF is protected.") };
        form::show(d.read(cx).name(), t("Apri", "Open"), vec![info(msg), form::field(t("Password", "Password"), form::Kind::Password)], window, cx, move |v, _, cx| {
            d.update(cx, |d, cx| { d.quiet = false; d.wake(Some(v.raw(1)), None, cx) });
            Ok(())
        });
    }
    /// Com'è andata l'apertura di una scheda.
    fn on_load(&mut self, d: &Entity<Doc>, e: &DocEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (id, path, name) = { let d = d.read(cx); (d.me(), d.path.clone(), d.name()) };
        match e {
            DocEvent::Loaded => {
                self.dozing.remove(&id);
                let i = self.index(d);
                if i == Some(self.active) && !self.home { self.activate(self.active, window, cx) }
                if self.fresh.remove(&id) {
                    if d.read(cx).modified { window.push_notification(Notification::info(t("C'erano modifiche non salvate: le ho riprese. Per tenerle, salva.", "There were unsaved changes: they are back. Save to keep them.")).title(t("Lavoro recuperato", "Work recovered")), cx) }
                    let (page, zoom) = settings(cx).recent.iter().find(|r| r.path == path).map_or((0, 0.0), |r| (r.page, r.zoom));
                    update_settings(cx, |s| s.remember(&path, page, zoom));
                }
                if self.pending.contains_key(&path) && let Some(i) = i { self.activate(i, window, cx); self.run_pending(&path, window, cx) }
            }
            DocEvent::Failed(why) => {
                self.pending.remove(&path);
                // un disco staccato torna: si dimentica solo un file che non c'è più davvero
                if !path.exists() && path.parent().is_some_and(|p| p.is_dir()) { update_settings(cx, |s| s.recent.retain(|r| r.path != path)) }
                // chiesta adesso e mai vista: una scheda vuota non serve a nulla. Le altre lo dicono al loro posto
                if self.fresh.remove(&id) && let Some(i) = self.index(d) {
                    window.push_notification(Notification::error(format!("{name}: {why}")), cx);
                    self.release(i, window, cx);
                }
            }
            DocEvent::Password { lost, wrong } => if !d.read(cx).quiet || *lost { self.ask_password(d.clone(), *lost, *wrong, window, cx) },
            DocEvent::Unreadable => window.push_notification(Notification::error(t("La copia con le modifiche non salvate non si apre. L'ho messa da parte in «recupero/illeggibili», nella cartella delle preferenze.", "The copy with the unsaved changes cannot be opened. It was set aside in “recupero/illeggibili”, in the settings folder.")).title(name), cx),
            _ => {}
        }
        cx.notify();
    }
    /// Entra fra le schede, senza mettersi davanti.
    pub(crate) fn enlist(&mut self, at: usize, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.subscribe_in(&d, window, Self::on_doc);
        self.listening.insert(d.entity_id(), sub);
        if !d.read(cx).ready() { self.dozing.insert(d.entity_id()); }
        if at <= self.active && !self.docs.is_empty() { self.active += 1 }
        self.docs.insert(at, d);
    }
    /// Prende una scheda, nuova o arrivata da un'altra finestra.
    pub(crate) fn adopt(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.place_for(d.read(cx).pinned, cx);
        self.enlist(at, d, window, cx);
        self.activate(at, window, cx);
    }
    /// Prende una scheda da un'altra finestra senza metterla davanti: chi dorme continua a dormire.
    pub(crate) fn adopt_quietly(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        self.enlist(self.docs.len(), d, window, cx);
        self.sort_pins(cx);
    }
    /// Dà via tutte le schede in una volta: una alla volta sveglierebbe quelle che dormono.
    pub(crate) fn hand_over(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Entity<Doc>> {
        self.commit_field(cx);
        (self.grid, self.table, self.report, self.reading) = (None, None, None, None);
        self.listening.clear();
        self.assistants.clear();
        self.dozing.clear();
        self.visited.clear();
        let docs = std::mem::take(&mut self.docs);
        self.activate(0, window, cx);
        docs
    }
    /// Riapre una scheda chiusa, al posto che aveva.
    pub(crate) fn open_back(&mut self, tab: Tab, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.docs.iter().any(|d| d.read(cx).path == tab.path) { return self.open_path(tab.path, window, cx) }
        let d = cx.new(|cx| Doc::asleep(tab.path.clone(), Some(tab), cx));
        self.adopt(d, window, cx);
        self.move_back(at.min(self.docs.len() - 1), cx);
    }
    /// Rimette le schede dell'ultima volta. Si leggono solo quelle in vista e quelle con lavoro da salvare: le altre quando servono.
    pub fn back(&mut self, win: Win, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = crate::resume::mode(win.mode);
        self.compact = win.compact;
        if let Some(mut l) = win.layout { l.dock.tidy(); self.layout = l }
        if win.on_top { self.set_on_top(true, cx) }
        let n = win.tabs.iter().filter(|t| t.draft.is_some()).count();
        let first = self.docs.len();
        let mut urgent = Vec::new();
        for tab in win.tabs {
            let unsaved = tab.draft.is_some();
            let d = cx.new(|cx| Doc::asleep(tab.path.clone(), Some(tab), cx));
            if unsaved { urgent.push(d.clone()) }
            self.enlist(self.docs.len(), d, window, cx);
        }
        let front = win.active.and_then(|i| self.docs.get(first + i)).cloned();
        if let Some(d) = &front { self.rouse(d, true, cx) }
        if let Some(mut b) = win.board { b.tabs.iter_mut().for_each(|i| *i += first); self.restore_board(b, cx) }
        for d in urgent { self.rouse(&d, true, cx) }
        if let Some(i) = front.and_then(|d| self.index(&d)) { self.activate(i, window, cx) }
        self.sort_pins(cx);
        self.serve(request, window, cx);
        if n > 0 {
            let s = if n == 1 { t("Un documento con modifiche non salvate è tornato come l'avevi lasciato. Per tenerle, salva.", "A document with unsaved changes is back as you left it. Save to keep them.").to_string() } else { format!("{n} {}", t("documenti con modifiche non salvate sono tornati come li avevi lasciati. Per tenerle, salva.", "documents with unsaved changes are back as you left them. Save to keep them.")) };
            window.push_notification(Notification::info(s).title(t("Lavoro recuperato", "Work recovered")), cx);
        }
    }
    /// La finestra com'è, per ritrovarla.
    pub fn portrait(&self, window: &Window, cx: &App) -> Win {
        let (bounds, maximized) = crate::resume::bounds_of(window);
        Win {
            bounds, maximized, active: (!self.home && !self.docs.is_empty()).then_some(self.active), mode: Mode::ALL.iter().position(|m| *m == self.mode).unwrap_or(0),
            tabs: self.docs.iter().map(|d| d.read(cx).tab()).collect(), board: self.board_of(), layout: Some(self.layout.clone()), on_top: self.on_top, compact: self.compact,
        }
    }
    pub(crate) fn release(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> Entity<Doc> {
        self.commit_field(cx);
        self.report = None;
        let d = self.docs.remove(i);
        self.listening.remove(&d.entity_id());
        self.assistants.remove(&d.entity_id());
        if self.reading.as_ref().is_some_and(|r| r.1 == d.entity_id()) { self.reading = None }
        self.grid = None;
        self.visited.retain(|v| *v != d.entity_id());
        (self.dozing.remove(&d.entity_id()), self.fresh.remove(&d.entity_id()));
        // delle altre aree si continua a leggere
        let mate = self.table.as_ref().filter(|b| self.active == i && b.panes.contains(&d)).and_then(|b| b.panes.iter().find(|x| **x != d)).and_then(|m| self.index(m));
        self.take_off(&d, cx);
        let next = if let Some(m) = mate { m } else if self.active > i || self.active >= self.docs.len() { self.active.saturating_sub(1) } else { self.active };
        self.activate(next, window, cx);
        // chiudendo una scheda dalla Home si resta sulla Home
        let (home, custom) = (self.home, self.custom);
        self.activate(next, window, cx);
        if home { (self.home, self.custom) = (true, custom); self.refocus(window, cx) }
        d
    }
    pub fn to_new_window(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.docs.len() { return }
        let d = self.release(i, window, cx);
        cx.defer(move |cx| open_window(First::Tab(d, None), cx));
    }
    pub(crate) fn activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = i.min(self.docs.len().saturating_sub(1));
        self.strip.scroll_to_item(self.active);
        // una finestra di dialogo aperta si tiene il fuoco: una scheda può finire di caricarsi mentre ci si scrive
        let free = !window.has_active_dialog(cx);
        if let Some(d) = self.front().cloned() {
            let id = d.entity_id();
            self.visited.retain(|v| *v != id);
            self.visited.push(id);
            window.set_window_title(&format!("{} - turboPDF", d.read(cx).label()));
            self.home = false;
            self.rouse(&d, false, cx);
            if d.read(cx).ready() {
                if free { window.focus(&d.read(cx).focus.clone(), cx) }
                let pen = d.read(cx).pen.clone();
                self.width.update(cx, |s, cx| s.set_value(pen.width, window, cx));
                self.opacity.update(cx, |s, cx| s.set_value(pen.opacity * 100.0, window, cx));
                self.set_mode(self.mode, cx);
            } else {
                self.commit_field(cx);
                self.grid = None;
                if free { window.focus(&self.focus.clone(), cx) }
            }
        } else {
            self.home = true;
            window.set_window_title("turboPDF");
            if free { window.focus(&self.focus.clone(), cx) }
        }
        cx.notify();
    }
    pub(crate) fn ask_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |w, window, cx| w.open_paths(paths, window, cx));
            }
        })
        .detach();
    }
    pub(crate) fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        // ciò che non è un PDF ma si può convertire diventa un PDF
        let (other, pdf): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| turbopdf_batch::convert::can_import(p));
        if !other.is_empty() {
            self.create_from(other, window, cx);
        }
        let mut room = self.vacant() || !settings(cx).tabs.windows;
        for p in pdf {
            // un comando scelto prima del documento aspetta qui: il file resta in questa finestra
            if room || self.pending.contains_key(&p) || self.already_open(&p, cx) {
                self.open_path(p, window, cx);
                room = !settings(cx).tabs.windows;
            } else {
                cx.defer(move |cx| open_window(First::Asked(Request { files: vec![p], action: None }), cx));
            }
        }
    }
    pub(crate) fn remember_place(&self, d: &Entity<Doc>, cx: &mut Context<Self>) {
        if !d.read(cx).ready() { return }
        let (path, page, zoom) = { let d = d.read(cx); (d.path.clone(), d.current_page() as u32, d.kept_zoom()) };
        update_settings(cx, |s| s.remember(&path, page, zoom));
    }
    pub(crate) fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.docs.get(i).cloned() else { return };
        self.commit_field(cx);
        self.when_idle(vec![d.clone()], window, cx, move |w, window, cx| w.close_doc(d, window, cx));
    }
    /// Aspetta che le modifiche in corso su questi documenti finiscano: chiudere prima le perderebbe.
    pub(crate) fn when_idle(&mut self, docs: Vec<Entity<Doc>>, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if docs.iter().all(|d| d.read(cx).busy == 0) { return then(self, window, cx) }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(30)).await;
                match this.update(cx, |_, cx| docs.iter().all(|d| d.read(cx).busy == 0)) { Ok(true) => break, Ok(false) => {} Err(_) => return }
            }
            let _ = this.update_in(cx, then);
        }).detach();
    }
    pub(crate) fn drop_doc(&mut self, d: &Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.docs.iter().position(|x| x == d) else { return };
        self.remember_place(d, cx);
        self.note_closed(i, d, cx);
        d.update(cx, |d, _| d.draft.forget());
        self.release(i, window, cx);
    }
    pub(crate) fn close_doc(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let modified = !crate::tabs::unsaved(std::slice::from_ref(&d), cx).is_empty();
        let (marks, name) = { let d = d.read(cx); (d.marks.len(), d.name()) };
        if !modified && marks == 0 { return self.drop_doc(&d, window, cx) }
        let ws = cx.entity();
        if !modified {
            return form::show(format!("{} {name}?", t("Chiudere", "Close")), t("Chiudi lo stesso", "Close anyway"), vec![info(format!("{marks} {}", t("aree segnate ma non censurate. Il file contiene ancora tutto: per togliere il contenuto usa «Applica la censura».", "areas marked but not redacted. The file still contains everything: to remove the content use “Apply redaction”.")))], window, cx, move |_, window, cx| {
                ws.update(cx, |w, cx| w.drop_doc(&d, window, cx));
                Ok(())
            });
        }
        form::show(format!("{} {name}?", t("Salvare", "Save")), t("Continua", "Continue"), vec![choice(t("Ci sono modifiche non salvate.", "There are unsaved changes."), &[t("Salva", "Save"), t("Chiudi senza salvare", "Close without saving")], 0)], window, cx, move |v, window, cx| {
            let d = d.clone();
            ws.update(cx, |w, cx| if v.index(0) == 1 { w.drop_doc(&d, window, cx) } else { w.save_then(d.clone(), window, cx, move |w, window, cx| w.drop_doc(&d, window, cx)) });
            Ok(())
        });
    }
    /// Salva e, se è riuscito, prosegue. Un salvataggio che romperebbe una firma si ferma a chiedere.
    pub(crate) fn save_then(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if { let d = d.read(cx); d.signed && d.rewrites } {
            // la domanda sulla firma si apre dopo che questa finestra di dialogo si è chiusa
            let ws = cx.entity();
            return window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.save(d, window, cx)));
        }
        let (ws, handle) = (cx.entity(), window.window_handle());
        d.update(cx, |doc, cx| doc.save(None, cx, move |_, cx| cx.defer(move |cx| { let _ = handle.update(cx, |_, window, cx| ws.update(cx, |w, cx| then(w, window, cx))); })));
    }
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.commit_field(cx);
        // un secondo clic su chiudi non aspetta oltre
        if !self.leaving && self.docs.iter().any(|d| d.read(cx).busy > 0) {
            self.leaving = true;
            window.push_notification(Notification::info(t("Finisco l'operazione in corso, poi chiudo.", "Finishing the current operation, then closing.")), cx);
            self.when_idle(self.docs.clone(), window, cx, |w, window, cx| { if w.may_close(window, cx) { window.remove_window() } });
            return false;
        }
        self.leaving = false;
        let dirty = crate::tabs::unsaved(&self.docs, cx);
        if dirty.is_empty() && self.running.is_empty() {
            self.farewell(window, cx);
            return true;
        }
        window.close_all_dialogs(cx);
        let ws = cx.entity();
        let mut fields = Vec::new();
        if !self.running.is_empty() { fields.push(info(format!("{} {}", t("Lavori in corso, che si interromperanno:", "Jobs in progress, which will stop:"), self.running.iter().map(|r| r.label.clone()).collect::<Vec<_>>().join(", ")))) }
        let k = fields.len() + 1;
        if dirty.is_empty() {
            return { form::show(t("Chiudere la finestra?", "Close the window?"), t("Chiudi", "Close"), fields, window, cx, move |_, window, cx| { ws.update(cx, |w, cx| w.leave(window, cx)); Ok(()) }); false };
        }
        fields.push(info(format!("{}\n{}", t("Modifiche non salvate in:", "Unsaved changes in:"), dirty.iter().map(|d| d.read(cx).name()).collect::<Vec<_>>().join("\n"))));
        fields.push(choice("", &[t("Salva tutto e chiudi", "Save all and close"), t("Chiudi e riprendi la prossima volta: i file non cambiano", "Close and continue next time: the files do not change"), t("Chiudi senza salvare: le modifiche si perdono", "Close without saving: the changes are lost")], 0));
        form::show(t("Chiudere la finestra?", "Close the window?"), t("Continua", "Continue"), fields, window, cx, move |v, window, cx| {
            let dirty = dirty.clone();
            ws.update(cx, |w, cx| match v.index(k) {
                0 => w.save_all(window, cx),
                1 => {
                    let copies: Vec<_> = dirty.iter().map(|d| d.update(cx, |d, cx| d.keep_draft(cx))).collect();
                    cx.spawn_in(window, async move |this, cx| {
                        let mut bad = None;
                        for c in copies { if let Err(e) = c.await.unwrap_or_else(|_| Err(anyhow::anyhow!("copia interrotta"))) { bad = Some(e) } }
                        let _ = this.update_in(cx, |w, window, cx| match bad {
                            // senza copia le modifiche si perderebbero: si resta
                            Some(e) => window.push_notification(Notification::error(format!("{e:#}")).title(t("Non chiudo: la copia non si scrive", "Not closing: the copy cannot be written")), cx),
                            None => w.leave(window, cx),
                        });
                    }).detach();
                }
                _ => { for d in &dirty { d.update(cx, |d, _| d.draft.forget()) } w.leave(window, cx) }
            });
            Ok(())
        });
        false
    }
    /// Uno alla volta; se uno non riesce ci si ferma e la finestra resta.
    fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match crate::tabs::unsaved(&self.docs, cx).first().and_then(|d| self.index(d)) {
            None => self.leave(window, cx),
            Some(i) => {
                let d = self.docs[i].clone();
                if self.active != i { self.activate(i, window, cx) }
                self.save_then(d, window, cx, |w, window, cx| w.save_all(window, cx));
            }
        }
    }
    fn farewell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for d in self.docs.clone() { self.remember_place(&d, cx) }
        let mine = self.portrait(window, cx);
        crate::resume::farewell(window.window_handle(), mine, cx);
    }
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.running.iter().for_each(|r| r.job.cancel());
        self.farewell(window, cx);
        window.remove_window();
    }

    fn on_doc(&mut self, d: &Entity<Doc>, e: &DocEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            DocEvent::Changed => cx.notify(),
            DocEvent::Loaded | DocEvent::Failed(_) | DocEvent::Password { .. } | DocEvent::Unreadable => self.on_load(d, e, window, cx),
            DocEvent::Toast(s) => window.push_notification(Notification::success(s.clone()), cx),
            DocEvent::Error(s) => window.push_notification(Notification::error(s.clone()).title(t("Non è riuscito", "It didn't work")), cx),
            DocEvent::Warn(s) => window.push_notification(Notification::warning(s.clone()), cx),
            DocEvent::OpenUri(u) => {
                // un PDF può nascondere la vera destinazione: si mostra sempre prima di aprire
                let safe = u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:");
                if !safe {
                    window.push_notification(Notification::warning(format!("{}: {u}", t("Collegamento bloccato", "Link blocked"))), cx);
                    return;
                }
                let u = u.clone();
                form::show(t("Aprire questo collegamento?", "Open this link?"), t("Apri nel browser", "Open in browser"), vec![info(u.clone())], window, cx, move |_, _, cx| { cx.open_url(&u); Ok(()) });
            }
            DocEvent::Field { index, at } => self.type_in_field(d, *index, *at, window, cx),
            DocEvent::AskLink { page, rect } => {
                let (d, page, rect) = (d.clone(), *page, *rect);
                form::show(t("Collegamento", "Link"), t("Aggiungi", "Add"), vec![text(t("Indirizzo web o numero di pagina", "Web address or page number"), "", "https://… / 12")], window, cx, move |v, _, cx| {
                    let s = v.text(0);
                    let to = s.parse::<usize>().ok().filter(|p| *p > 0);
                    if to.is_none() && !["https://", "http://", "mailto:"].iter().any(|p| s.starts_with(p)) { return Err(t("Scrivi un indirizzo completo o un numero di pagina.", "Enter a full address or a page number.").into()) }
                    d.update(cx, |d, cx| { d.tool = Tool::Select; d.apply(cx, move |e| { let p = e.page_id(page)?; let to = to.map(|t| e.page_id(t - 1)).transpose()?; e.run("Collegamento", |tx| turbopdf_cos::overlay::link(tx, p, rect, to.is_none().then_some(s.as_str()), to)) }, |_, _, _| ()) });
                    Ok(())
                });
            }
            DocEvent::Leave => { self.commit_field(cx); }
            DocEvent::EditBlock { page, index, para } => self.write_block(d.clone(), *page, *index, para.clone(), window, cx),
            DocEvent::NewText { page, rect } => self.write_new(d.clone(), *page, *rect, window, cx),
            DocEvent::NewPicture { page, rect } => {
                let (d, page, rect) = (d.clone(), *page, *rect);
                let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                cx.spawn_in(window, async move |_, cx| {
                    let Ok(Ok(Some(f))) = rx.await else { return };
                    d.update(cx, |d, cx| { d.tool = Tool::Content; d.apply(cx, move |e| { let i = image::open(&f[0])?.to_rgba8(); let p = e.page_id(page)?; e.run("Aggiungi immagine", |tx| turbopdf_cos::edit::insert_picture(tx, p, rect, i.width(), i.height(), &i)) }, |_, _, _| ()) });
                }).detach();
            }
            DocEvent::NewField { page, rect, tool } => {
                use turbopdf_cos::field::{Kind, NewField};
                let (d, page, rect, tool) = (d.clone(), *page, *rect, *tool);
                let mut fields = vec![text(t("Nome del campo", "Field name"), "", ""), check(t("Obbligatorio", "Required"), false)];
                match tool {
                    Tool::FieldChoice => fields.push(text(t("Voci, separate da punto e virgola", "Items, separated by semicolons"), "", "Sì; No")),
                    Tool::FieldRadio => fields.push(text(t("Quante opzioni, una sotto l'altra", "How many options, one below the other"), "2", "")),
                    Tool::FieldText => fields.push(check(t("Più righe", "Several lines"), rect.h() > 34.0)),
                    _ => {}
                }
                form::show(tool.label(), t("Crea", "Create"), fields, window, cx, move |v, _, cx| {
                    let name = v.text(0);
                    if name.is_empty() { return Err(t("Dai un nome al campo.", "Give the field a name.").into()) }
                    let mut rects = vec![rect];
                    let kind = match tool {
                        Tool::FieldCheck => Kind::Check,
                        Tool::FieldSign => Kind::Signature,
                        Tool::FieldChoice => {
                            let o: Vec<(String, String)> = v.text(2).split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(|s| (s.clone(), s)).collect();
                            if o.is_empty() { return Err(t("Scrivi almeno una voce.", "Enter at least one item.").into()) }
                            Kind::Choice { options: o, combo: true, multi: false }
                        }
                        Tool::FieldRadio => {
                            let n = v.text(2).parse::<usize>().ok().filter(|n| (2..=30).contains(n)).ok_or(t("Le opzioni vanno da 2 a 30.", "Options go from 2 to 30."))?;
                            rects = (0..n).map(|i| rect.shift(0.0, -(i as f32) * (rect.h() + 8.0))).collect();
                            Kind::Radio
                        }
                        _ => Kind::Text { multiline: v.on(2), password: false, comb: None, max: None },
                    };
                    let f = NewField { name, kind, page, rects, required: v.on(1) };
                    d.update(cx, |d, cx| { d.tool = Tool::Select; d.apply(cx, move |e| e.run("Nuovo campo", |tx| turbopdf_cos::field::create(tx, &f)), |_, _, _| ()) });
                    Ok(())
                });
            }
            DocEvent::CertArea { page, rect } => { d.update(cx, |d, _| d.tool = Tool::Select); self.sign_dialog(d.clone(), *page, *rect, window, cx) }
            DocEvent::ReadArea { page, rect } => {
                let (edit, pool, page, rect) = (d.read(cx).edit.clone(), engine::pool(cx), *page, *rect);
                self.work(t("Leggo l'area", "Reading area"), window, cx, move |_| {
                    let (b, _) = futures::executor::block_on(edit.run(|e| e.to_bytes()))??;
                    let s = turbopdf_batch::convert::ocr_area(&turbopdf_batch::Shown::bytes(&pool, b)?, page, rect, None)?;
                    anyhow::ensure!(!s.trim().is_empty(), "{}", t("Non ho trovato testo in quest'area", "No text found in this area"));
                    let n = s.split_whitespace().count();
                    Ok((format!("{n} {}", t("parole copiate", "words copied")), crate::ops::done(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(s)))))
                });
            }
            DocEvent::AskText { page, shape } => match shape {
                Shape::Note(x, y) => self.write_note(d.clone(), *page, (*x, *y), window, cx),
                Shape::FreeText { rect, .. } => self.write_free(d.clone(), *page, *rect, window, cx),
                _ => {}
            },
            DocEvent::EditComment { page, id, text } => self.write_comment(d.clone(), *page, *id, text.clone(), window, cx),
        }
    }

    pub(crate) fn search(&mut self, cx: &mut Context<Self>) {
        let (q, o) = (self.query.read(cx).value().to_string(), self.find_options);
        if let Some(d) = self.doc() {
            d.update(cx, |d, cx| d.find(q, o, cx));
        }
    }
    pub fn set_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        self.commit_field(cx);
        self.mode = m;
        self.typing = None;
        self.grid = None;
        if let Some(d) = self.doc() {
            if m == Mode::Pages {
                let g = cx.new(|cx| Grid::new(d.clone(), cx));
                self.grid = Some(g);
            }
            d.update(cx, |d, cx| {
                d.show_fields = m == Mode::Forms;
                if m != Mode::Edit { d.picture = None }
                if m != Mode::Read {
                    d.load_editor(cx);
                }
                if !m.tools().contains(&d.tool) {
                    d.tool = m.tools()[0];
                }
            });
        }
        if let Some(g) = &self.grid { self._subs.push(cx.subscribe(g, |_, _, _: &Picked, cx| cx.notify())) }
        cx.notify();
    }
    pub(crate) fn show_panel(&mut self, p: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal(p, cx);
        if p == Panel::Search {
            let f = self.query.read(cx).focus_handle(cx);
            window.focus(&f, cx);
        }
        cx.notify();
    }
    /// Legge la selezione o le pagine da qui in poi, con la voce di Windows. Lo stesso comando ferma.
    fn read_aloud(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading.take().is_some() { return cx.notify() }
        let (from, parts) = d.read(cx).to_read();
        let whole = d.read(cx).selected_text().is_none();
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let reader = turbopdf_win::speech::read(parts, move |r| { let _ = tx.unbounded_send(r); });
        self.reading = Some((reader, d.entity_id()));
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(r) = rx.next().await {
                let go = this.update_in(cx, |w, window, cx| match r {
                    Ok(Some(i)) => { if whole && i > 0 { d.update(cx, |d, cx| { d.go_to((from + i).min(d.pages.len() - 1), None); cx.notify() }) } true }
                    Ok(None) => { w.reading = None; cx.notify(); false }
                    Err(e) => { w.reading = None; window.push_notification(Notification::error(format!("{e:#}")).title(t("La voce non è partita", "The voice did not start")), cx); cx.notify(); false }
                });
                if !go.unwrap_or(false) { break }
            }
        }).detach();
        cx.notify();
    }
    /// Segnalibro sulla pagina che si legge, dopo la voce `after` o in fondo.
    pub(crate) fn bookmark(&mut self, d: Entity<Doc>, after: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let (page, name) = { let d = d.read(cx); let p = d.current_page(); (p, d.selected_text().filter(|s| s.chars().count() < 90).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_else(|| format!("{} {}", t("Pagina", "Page"), p + 1))) };
        self.show_panel(Panel::Outline, window, cx);
        form::show(t("Nuovo segnalibro", "New bookmark"), t("Aggiungi", "Add"), vec![text(t("Nome", "Name"), name, ""), info(format!("{} {}", t("Porta alla pagina", "Goes to page"), page + 1))], window, cx, move |v, _, cx| {
            let s = v.text(0);
            if s.is_empty() { return Err(t("Scrivi un nome.", "Enter a name.").into()) }
            d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Segnalibro", |tx| { let after = after.and_then(|i| turbopdf_cos::extras::outline(tx.doc()).get(i).map(|b| b.id)); turbopdf_cos::extras::add_bookmark(tx, &s, page, None, after) }), |_, _, _| ()));
            Ok(())
        });
    }
    pub(crate) fn rename_bookmark(&mut self, d: Entity<Doc>, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = d.read(cx).outline.get(i).map(|m| m.title.clone()) else { return };
        form::show(t("Rinomina il segnalibro", "Rename bookmark"), t("Rinomina", "Rename"), vec![text(t("Nome", "Name"), old, "")], window, cx, move |v, _, cx| {
            let s = v.text(0);
            if s.is_empty() { return Err(t("Scrivi un nome.", "Enter a name.").into()) }
            d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Rinomina segnalibro", |tx| { let id = turbopdf_cos::extras::outline(tx.doc()).get(i).map(|b| b.id).ok_or_else(|| anyhow::anyhow!("segnalibro"))?; turbopdf_cos::extras::rename_bookmark(tx, id, &s) }), |_, _, _| ()));
            Ok(())
        });
    }
    pub fn reveal_right(&mut self, cx: &mut Context<Self>) {
        self.report = None;
        self.reveal(Panel::Properties, cx);
        cx.notify();
    }
    fn show_assistant(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal(Panel::Assistant, cx);
        if settings(cx).ai_enabled {
            let a = self.assistants.entry(d.entity_id()).or_insert_with(|| cx.new(|cx| Assistant::new(d, window, cx))).clone();
            window.defer(cx, move |window, cx| a.read(cx).focus_handle(cx).focus(window, cx));
        }
    }
    /// Un comando che vuole un documento quando non ce n'è: si sceglie il file e si prosegue da lì.
    fn open_then(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |w, window, cx| { w.pending.insert(paths[0].clone(), c); w.open_paths(paths, window, cx) });
            }
        }).detach();
    }
    /// Pagine su cui agire: quelle scelte nella griglia, altrimenti quella che si legge.
    pub(crate) fn chosen(&self, cx: &App) -> Vec<usize> {
        match (&self.grid, self.doc()) {
            (Some(g), _) => g.read(cx).chosen.iter().copied().collect(),
            (None, Some(d)) => vec![d.read(cx).current_page()],
            _ => vec![],
        }
    }
    pub(crate) fn page_act(&mut self, a: PageAct, l: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        use turbopdf_cos::pages;
        let Some(d) = self.doc() else { return };
        if l.is_empty() && !matches!(a, PageAct::Insert | PageAct::Blank) {
            return window.push_notification(Notification::info(t("Scegli prima una o più pagine", "Choose one or more pages first")), cx);
        }
        let n = d.read(cx).pages.len();
        if a == PageAct::Delete && l.len() >= n {
            return window.push_notification(Notification::warning(t("Un PDF deve avere almeno una pagina", "A PDF needs at least one page")), cx);
        }
        let at = l.last().map_or(n, |l| l + 1);
        if matches!(a, PageAct::Delete | PageAct::Duplicate) && let Some(g) = &self.grid { g.update(cx, |g, _| g.chosen.clear()) }
        type F = fn(&mut turbopdf_cos::Tx, &[usize]) -> anyhow::Result<()>;
        let (act, a_is_back) = (a, |a: PageAct| a == PageAct::Earlier);
        let (label, f): (&'static str, F) = match a {
            PageAct::Left => ("Ruota pagine", |tx, l| pages::rotate(tx, l, -1)),
            PageAct::Right => ("Ruota pagine", |tx, l| pages::rotate(tx, l, 1)),
            PageAct::Duplicate => ("Duplica pagine", pages::duplicate),
            PageAct::Delete => ("Elimina pagine", pages::delete),
            PageAct::Earlier | PageAct::Later => {
                let (a, z) = (l[0], l[l.len() - 1]);
                let to = if a_is_back(act) { if a == 0 { return } else { a - 1 } } else { if z + 1 >= n { return } else { z + 2 } };
                let start = if a_is_back(act) { to } else { to - l.len() };
                if let Some(g) = &self.grid { g.update(cx, |g, _| g.chosen = (start..start + l.len()).collect()) }
                return d.update(cx, |d, cx| d.apply(cx, move |e| e.run("Sposta pagine", |tx| pages::relocate(tx, &l, to)), move |d, _, cx| { d.go_to(start, None); cx.notify() }));
            }
            PageAct::Extract => return self.extract(d, l, window, cx),
            PageAct::Insert => return self.insert_file(d, at, window, cx),
            PageAct::Blank => return d.update(cx, |d, cx| { let s = d.pages[at.saturating_sub(1)].size; d.apply(cx, move |e| e.run("Pagina vuota", |tx| pages::insert_blank(tx, at, s).map(|_| ())), |_, _, _| ()) }),
        };
        d.update(cx, |d, cx| d.apply(cx, move |e| e.run(label, |tx| f(tx, &l)), |_, _, _| ()));
    }
    /// F6: colonna, barra, pannello sinistro, documento, pannello destro.
    fn next_area(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.doc().filter(|_| self.grid.is_none() && !self.home).map(|d| d.read(cx).focus.clone());
        let on = !self.home;
        let (left, right) = (self.visible(Edge::Left), self.visible(Edge::Right));
        let mut ring: Vec<FocusHandle> = if self.plan().rail { vec![self.zones[0].clone()] } else { Vec::new() };
        if on { ring.push(self.zones[1].clone()) }
        if on && left { ring.push(self.zones[2].clone()) }
        ring.extend(page);
        if on && right { ring.push(self.zones[3].clone()) }
        if on && self.visible(Edge::Bottom) { ring.push(self.zones[4].clone()) }
        if ring.is_empty() { return }
        let now = ring.iter().position(|f| f.contains_focused(window, cx));
        window.focus(&ring[now.map_or(0, |i| (i + 1) % ring.len())], cx);
        cx.notify();
    }

    pub fn run(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        if self.run_tabs(c, window, cx) { return }
        match c {
            Cmd::Open => return self.ask_open(window, cx),
            Cmd::Palette => return self.palette(window, cx),
            Cmd::Settings => return self.settings_dialog(window, cx),
            Cmd::Windows => return self.windows_dialog(window, cx),
            Cmd::AssistantSettings => return self.assistant_settings(window, cx),
            Cmd::Home => { (self.home, self.custom) = (true, false); self.focus.clone().focus(window, cx); return cx.notify() }
            Cmd::Look => return self.look_dialog(window, cx),
            Cmd::Customise => { (self.home, self.custom) = (true, true); self.focus.clone().focus(window, cx); return cx.notify() }
            Cmd::Help => return self.help(window, cx),
            Cmd::Contrast => return self.restyle(|s| s.contrast = !s.contrast, window, cx),
            Cmd::SaveProfile => return self.save_profile(window, cx),
            Cmd::LoadProfile => return self.load_profile(window, cx),
            Cmd::Glass => return self.restyle(|s| s.material = if s.material == Material::Glass { Material::Solid } else { Material::Glass }, window, cx),
            Cmd::Dark => { let dark = cx.theme().is_dark(); return self.restyle(|s| s.theme = if dark { Look::Light } else { Look::Dark }, window, cx) }
            Cmd::Compact => { self.compact = !self.compact; return cx.notify() }
            Cmd::Names => return self.arrange(|l| l.labels = !l.labels, cx),
            Cmd::Bold => return self.dress(|l| l.bold = !l.bold, cx),
            Cmd::Italic => return self.dress(|l| l.italic = !l.italic, cx),
            Cmd::WriteDone => { self.commit_field(cx); return self.refocus(window, cx) }
            Cmd::ResetLayout => { (self.peeking, self.table, self.compact) = (None, None, false); return self.arrange(|l| *l = Layout::default(), cx) }
            Cmd::NextArea => return self.next_area(window, cx),
            Cmd::NewWindow => return cx.defer(|cx| open_window(First::Asked(Request::default()), cx)),
            Cmd::Op(k) if self.doc().is_some() || matches!(k, crate::ops::Tool::Merge | crate::ops::Tool::Batch | crate::ops::Tool::Create) => return self.tool(k, window, cx),
            Cmd::Op(_) | Cmd::Mode(_) | Cmd::MakeSignature if self.doc().is_none() => return self.open_then(c, window, cx),
            _ => {}
        }
        let Some(d) = self.doc() else { return };
        if !matches!(c, Cmd::Save | Cmd::SaveAs | Cmd::Print | Cmd::CloseTab | Cmd::Undo | Cmd::Redo | Cmd::Escape) { self.home = false }
        match c {
            Cmd::Save => self.save(d, window, cx),
            Cmd::SaveAs => self.save_as(d, window, cx),
            Cmd::Print => self.print(d, window, cx),
            Cmd::Find => {
                if let Some(s) = d.read(cx).selected_text().filter(|s| s.len() < 80) {
                    self.query.update(cx, |q, cx| q.set_value(s, window, cx));
                    self.search(cx);
                }
                self.show_panel(Panel::Search, window, cx);
            }
            Cmd::Assistant => {
                if self.showing(Panel::Assistant) { if self.layout.dock.find(Panel::Assistant) == self.layout.dock.find(Panel::Properties) { self.uncover(cx) } else if let Some(dock::Place::Side(e)) = self.layout.dock.find(Panel::Assistant) { self.fold_side(e, cx) } } else { self.show_assistant(d, window, cx) }
                cx.notify();
            }
            Cmd::Sidebar => self.toggle_side(Edge::Left, cx),
            Cmd::Inspector => self.toggle_side(Edge::Right, cx),
            Cmd::BottomPanel => if self.layout.dock.bottom.panels.is_empty() { self.move_panel(Panel::Search, dock::Target::To(dock::Place::Side(Edge::Bottom)), cx) } else { self.toggle_side(Edge::Bottom, cx) },
            Cmd::ToNewWindow => self.to_new_window(self.active, window, cx),
            Cmd::Page(a) => { let l = self.chosen(cx); self.page_act(a, l, window, cx) }
            Cmd::Mode(m) => {
                self.report = None;
                self.uncover(cx);
                self.set_mode(m, cx);
                self.refocus(window, cx);
            }
            Cmd::Tool(k) => {
                if !self.mode.tools().contains(&k) {
                    let home = Mode::ALL.into_iter().find(|m| m.tools().contains(&k)).unwrap_or(Mode::Read);
                    self.set_mode(home, cx);
                }
                if k == Tool::Signature && d.read(cx).signature.is_none() {
                    return self.make_signature(window, cx);
                }
                d.update(cx, |d, cx| {
                    d.tool = k;
                    if k.marks_text() && d.selected_text().is_some() {
                        d.mark_selection(k, cx);
                    }
                    cx.notify();
                });
                cx.notify();
            }
            Cmd::Present => {
                self.presenting = !self.presenting;
                window.toggle_fullscreen();
                let fit = if self.presenting { Fit::Page } else { Fit::Width };
                d.update(cx, |d, cx| d.set_fit(fit, cx));
                cx.notify();
            }
            Cmd::Escape => {
                if self.carry.take().is_some() || self.docking.take().is_some() || self.peeking.take().is_some() { cx.stop_active_drag(window); return cx.notify() }
                if self.writing.is_some() { self.commit_field(cx); return self.refocus(window, cx) }
                if self.home { self.home = false; cx.notify(); return self.refocus(window, cx) }
                if self.presenting {
                    return self.run(Cmd::Present, window, cx);
                }
                d.update(cx, |d, cx| d.cancel(cx));
                window.focus(&d.read(cx).focus.clone(), cx);
            }
            Cmd::GoTo => {
                let n = d.read(cx).pages.len();
                form::show(t("Vai alla pagina", "Go to page"), t("Vai", "Go"), vec![text("", "", "")], window, cx, move |v, _, cx| {
                    let p = v.text(0).parse::<usize>().ok().filter(|p| (1..=n).contains(p)).ok_or_else(|| format!("{} 1–{n}", t("Scrivi un numero fra", "Enter a number between")))?;
                    d.update(cx, |d, cx| d.jump(p - 1, None, cx));
                    Ok(())
                });
            }
            Cmd::MakeSignature => self.make_signature(window, cx),
            Cmd::ReadAloud => self.read_aloud(d, window, cx),
            Cmd::AddBookmark => self.bookmark(d, None, window, cx),
            Cmd::StampText => {
                let now = d.read(cx).stamp.clone();
                form::show(t("Testo del timbro", "Stamp text"), t("Usa", "Use"), vec![text("", now, "")], window, cx, move |v, _, cx| {
                    let s = v.text(0);
                    if s.is_empty() { return Err(t("Scrivi qualcosa.", "Write something.").into()) }
                    d.update(cx, |d, cx| { d.stamp = s; d.tool = Tool::Stamp; cx.notify(); });
                    Ok(())
                });
            }
            Cmd::MeasureScale => {
                form::show(t("Scala delle misure", "Measurement scale"), t("Usa", "Use"), vec![info(t("Quanto vale nella realtà un centimetro sulla carta? Per una pianta 1:100 scrivi 1 m.", "How much is one centimetre on paper in reality? For a 1:100 plan enter 1 m.")), text(t("1 cm corrisponde a", "1 cm equals"), "10", ""), text(t("Unità", "Unit"), "mm", "mm, cm, m")], window, cx, move |v, _, cx| {
                    let n = v.num(1).filter(|n| *n > 0.0).ok_or(t("Scrivi un numero maggiore di zero.", "Enter a number above zero."))?;
                    let u = v.text(2);
                    d.update(cx, |d, cx| { d.per_point = (n * 2.54 / 72.0, u); d.tool = Tool::Distance; cx.notify(); });
                    Ok(())
                });
            }
            _ => d.update(cx, |d, cx| match c {
                Cmd::Undo => d.undo(cx),
                Cmd::Redo => d.redo(cx),
                Cmd::Copy => d.copy(cx),
                Cmd::SelectPage => d.select_page(cx),
                Cmd::Delete => d.delete_selected(cx),
                Cmd::FindNext => d.step_hit(1, cx),
                Cmd::FindPrev => d.step_hit(-1, cx),
                Cmd::ZoomIn => d.set_zoom(d.zoom * 1.2, None, cx),
                Cmd::ZoomOut => d.set_zoom(d.zoom / 1.2, None, cx),
                // 96 pixel logici per pollice: 72 punti
                Cmd::ZoomActual => d.set_zoom(96.0 / 72.0, None, cx),
                Cmd::FitWidth => d.set_fit(Fit::Width, cx),
                Cmd::FitPage => d.set_fit(Fit::Page, cx),
                Cmd::TurnView => d.arrange(|d| d.turn = (d.turn + 1) % 4, cx),
                Cmd::TwoUp => d.arrange(|d| d.two_up = !d.two_up, cx),
                Cmd::Night => d.arrange(|d| d.night = !d.night, cx),
                Cmd::Back => d.back(cx),
                Cmd::First => d.go_to(0, None),
                Cmd::Last => d.go_to(d.pages.len() - 1, None),
                Cmd::PageUp => { let h = d.view_height(); d.scroll_by(0.0, -h * 0.9, cx) }
                Cmd::PageDown => { let h = d.view_height(); d.scroll_by(0.0, h * 0.9, cx) }
                // con un oggetto scelto le frecce lo spostano: nessun gesto richiede per forza il trascinamento
                Cmd::Up => if !d.nudge(0.0, 1.0, false, cx) { d.scroll_by(0.0, -60.0, cx) },
                Cmd::Down => if !d.nudge(0.0, -1.0, false, cx) { d.scroll_by(0.0, 60.0, cx) },
                Cmd::Left => if !d.nudge(-1.0, 0.0, false, cx) { d.page_step(-1, cx) },
                Cmd::Right => if !d.nudge(1.0, 0.0, false, cx) { d.page_step(1, cx) },
                Cmd::Grow(x, y) => { d.nudge(x as f32, y as f32, true, cx); }
                Cmd::Finish => d.finish_area(cx),
                _ => {}
            }),
        }
        cx.notify();
    }

    pub(crate) fn lost_focus(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        !window.has_active_dialog(cx) && !self.focus.contains_focused(window, cx)
    }
    /// Se l'elemento che aveva il fuoco è sparito, le scorciatoie smetterebbero di rispondere.
    pub(crate) fn refocus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let f = match self.doc() {
            // sulla Home il documento non è disegnato: dargli il fuoco renderebbe muta ogni scorciatoia
            Some(d) if self.grid.is_none() && !self.home => d.read(cx).focus.clone(),
            _ => self.focus.clone(),
        };
        window.focus(&f, cx);
    }
    fn save(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        // ciò che si sta scrivendo in un campo fa parte del salvataggio
        let typed = self.commit_field(cx);
        let (modified, breaks) = { let d = d.read(cx); (d.modified || typed || d.busy > 0, d.signed && d.rewrites) };
        if !modified {
            return;
        }
        if !breaks {
            return d.update(cx, |d, cx| d.save(None, cx, |_, _| ()));
        }
        let ws = cx.entity();
        form::show(t("Questo documento è firmato", "This document is signed"), t("Salva una copia…", "Save a copy…"), vec![info(t("La modifica richiede di riscrivere il file: la firma digitale non sarebbe più valida. Salva una copia e conserva l'originale.", "This change requires rewriting the file: the digital signature would no longer be valid. Save a copy and keep the original."))], window, cx, move |_, window, cx| {
            ws.update(cx, |w, cx| w.save_as(d.clone(), window, cx));
            Ok(())
        });
    }
    fn type_in_field(&mut self, d: &Entity<Doc>, index: usize, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_field(cx);
        let Some(f) = d.read(cx).fields.get(index).cloned() else { return };
        use turbopdf_cos::field::Kind;
        let long = matches!(f.kind, Kind::Text { multiline: true, .. });
        if let Kind::Choice { options, .. } = &f.kind && !options.is_empty() {
            let (d, name, values) = (d.clone(), f.name.clone(), options.clone());
            let now = options.iter().position(|o| o.0 == f.value || o.1 == f.value).unwrap_or(0);
            let title = if f.label.is_empty() { f.name.clone() } else { f.label.clone() };
            form::show(title, t("Scegli", "Choose"), vec![form::field("", form::Kind::Choice { options: options.iter().map(|o| o.1.clone()).collect(), index: now })], window, cx, move |v, _, cx| {
                d.update(cx, |d, cx| d.set_field(name.clone(), values[v.index(0)].0.clone(), cx));
                Ok(())
            });
        } else if long {
            let Some(w) = f.widgets.first() else { return };
            self.write_field(d.clone(), w.page, w.rect, f.name.clone(), f.value.clone(), window, cx);
        } else {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(f.value.clone()));
            self._subs.push(cx.subscribe_in(&input, window, |w, _, e: &InputEvent, window, cx| if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                w.commit_field(cx);
                if matches!(e, InputEvent::PressEnter { .. }) { w.refocus(window, cx) }
            }));
            let h = input.read(cx).focus_handle(cx);
            self.typing = Some((d.clone(), index, at, input));
            window.defer(cx, move |window, cx| window.focus(&h, cx));
        }
        cx.notify();
    }
    pub fn commit_field(&mut self, cx: &mut Context<Self>) -> bool {
        if self.writing.is_some() { return self.commit_writing(cx) }
        let Some((d, i, _, input)) = self.typing.take() else { return false };
        let v = input.read(cx).value().to_string();
        cx.notify();
        d.update(cx, |d, cx| {
            let Some(n) = d.fields.get(i).filter(|f| f.value != v).map(|f| f.name.clone()) else { return false };
            d.set_field(n, v, cx);
            true
        })
    }

    fn save_as(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_field(cx);
        let (dir, name) = { let d = d.read(cx); (d.path.parent().map(PathBuf::from).unwrap_or_default(), d.name()) };
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await {
                let p = if p.extension().is_none() { p.with_extension("pdf") } else { p };
                let _ = this.update_in(cx, |w, window, cx| {
                    let own = d.read(cx).path.clone();
                    if w.may_write(&p, Some(&own), window, cx) { d.update(cx, |d, cx| d.save(Some(p), cx, |_, _| ())) }
                });
            }
        })
        .detach();
    }

    fn print(&mut self, d: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let (pages, current, name) = { let d = d.read(cx); (d.pages.clone(), d.current_page() as u32, d.name()) };
        let (pool, owner) = (engine::pool(cx), self.hwnd);
        let (tx, rx) = futures::channel::oneshot::channel();
        // la finestra di stampa di Windows blocca chi la apre: ha un thread suo
        std::thread::spawn(move || {
            let r = (|| -> anyhow::Result<Option<usize>> {
                let Some(p) = turbopdf_win::print::ask(owner, pages.len() as u32, current)? else { return Ok(None) };
                turbopdf_win::print::run(&p, &name, None, |i| pages[i as usize].size, |i, k| { let p = pages[i as usize]; pool.image(p.doc, p.index, p.size, k, true) }, || Ok(()))?;
                Ok(Some(p.pages.len()))
            })();
            let _ = tx.send(r);
        });
        cx.spawn_in(window, async move |_, cx| {
            let r = rx.await;
            let _ = cx.update(|window, cx| match r {
                Ok(Ok(Some(n))) => window.push_notification(Notification::success(format!("{n} {}", t("pagine inviate alla stampante", "pages sent to the printer"))), cx),
                Ok(Err(e)) => window.push_notification(Notification::error(format!("{e:#}")), cx),
                _ => {}
            });
        })
        .detach();
    }

    fn make_signature(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        let options = [t("Disegnala", "Draw it"), t("Scrivila", "Type it"), t("Usa un'immagine", "Use an image")];
        form::show(t("La tua firma", "Your signature"), t("Avanti", "Next"), vec![choice("", &options, 0), info(t("È un'immagine della firma, non una firma digitale con certificato.", "This is a picture of a signature, not a certificate-based digital signature."))], window, cx, move |v, window, cx| {
            let ws = ws.clone();
            let k = v.index(0);
            window.defer(cx, move |window, cx| match k {
                0 => Self::draw_signature(ws, window, cx),
                1 => form::show(t("Scrivi la firma", "Type your signature"), t("Usa", "Use"), vec![text("", settings(cx).author.clone(), "")], window, cx, move |v, _, cx| {
                    let s = v.text(0);
                    if s.is_empty() { return Err(t("Scrivi il nome.", "Enter the name.").into()) }
                    ws.update(cx, |w, cx| w.use_signature(Shape::FreeText { rect: Default::default(), size: 24.0, family: "Segoe Script".into() }, Some(s), cx));
                    Ok(())
                }),
                _ => form::show(t("Immagine della firma", "Signature image"), t("Usa", "Use"), vec![form::field(t("PNG o JPEG", "PNG or JPEG"), form::Kind::Files { list: vec![], multiple: false, folder: false }), check(t("Rendi trasparente lo sfondo bianco", "Make the white background transparent"), true)], window, cx, move |v, _, cx| {
                    let f = v.files(0).into_iter().next().ok_or(t("Scegli un'immagine.", "Choose an image."))?;
                    let mut im = image::open(&f).map_err(|e| e.to_string())?.thumbnail(1600, 1600).to_rgba8();
                    if v.on(1) {
                        for p in im.pixels_mut() {
                            let light = p.0[..3].iter().map(|c| *c as u32).sum::<u32>() / 3;
                            // sfuma fra 170 e 235 invece di tagliare: i bordi restano morbidi
                            p.0[3] = (p.0[3] as u32 * (235u32.saturating_sub(light)).min(65) / 65) as u8;
                        }
                    }
                    let (w, h) = im.dimensions();
                    ws.update(cx, |ws, cx| ws.use_signature(Shape::Image { rect: Default::default(), w, h, rgba: im.into_raw() }, None, cx));
                    Ok(())
                }),
            });
            Ok(())
        });
    }
    fn draw_signature(ws: Entity<Self>, window: &mut Window, cx: &mut App) {
        use gpui_kit::component::dialog::DialogFooter;
        let pad = cx.new(|_| SignPad::default());
        window.open_dialog(cx, move |d, _, cx| {
            let (clear, done, ws) = (pad.clone(), pad.clone(), ws.clone());
            d.bg(cx.theme().popover).title(t("Disegna la firma", "Draw your signature")).child(pad.clone()).footer(
                DialogFooter::new()
                    .child(Button::new("cancella").outline().label(t("Cancella", "Clear")).on_click(move |_, _, cx| clear.update(cx, |p, cx| p.clear(cx))))
                    .child(Button::new("usa").primary().label(t("Usa", "Use")).on_click(move |_, window, cx| {
                        let l: Vec<_> = done.read(cx).lines.iter().filter(|l| l.len() > 1).cloned().collect();
                        if !l.is_empty() {
                            ws.update(cx, |w, cx| w.use_signature(Shape::Ink(l), None, cx));
                            window.close_dialog(cx);
                        }
                    })),
            )
        });
    }
    fn use_signature(&mut self, s: Shape, typed: Option<String>, cx: &mut Context<Self>) {
        if let Some(d) = self.doc() {
            d.update(cx, |d, cx| {
                d.signature = Some(s);
                d.signature_text = typed.unwrap_or_default();
                d.tool = Tool::Signature;
                cx.emit(DocEvent::Toast(t("Fai clic dove vuoi la firma", "Click where the signature goes").into()));
                cx.notify();
            });
        }
        self.mode = Mode::Sign;
        cx.notify();
    }

    pub(crate) fn settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (s, ws) = (settings(cx).clone(), cx.entity());
        let fields = vec![choice(t("Lingua", "Language"), &["Italiano", "English"], s.english as usize), text(t("Nome sui commenti", "Name on comments"), s.author.clone(), "")];
        form::show(t("Lingua e nome", "Language and name"), t("Salva", "Save"), fields, window, cx, move |v, window, cx| {
            update_settings(cx, |s| {
                s.english = v.index(0) == 1;
                s.author = v.text(1);
            });
            crate::i18n::set_english(v.index(0) == 1);
            ws.update(cx, |w, cx| w.apply_look(window, cx));
            Ok(())
        });
    }

    fn windows_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        form::show(t("Integrazione con Windows", "Windows integration"), t("Continua", "Continue"), vec![
            choice("", &[t("Aggiungi turboPDF a «Apri con», al tasto destro e a «Invia a»", "Add turboPDF to “Open with”, the right-click menu and “Send to”"), t("Togli tutto questo", "Remove all of this")], 0),
            info(t("Vale solo per il tuo utente. L'app predefinita per i PDF la scegli tu nelle Impostazioni di Windows, che si aprono dopo.", "For your user only. You choose the default PDF app yourself in Windows Settings, which opens next.")),
        ], window, cx, move |v, window, cx| {
            let at = turbopdf_win::setup::Place::user().map_err(|e| e.to_string())?;
            if v.index(0) == 1 {
                turbopdf_win::setup::unregister(&at);
            } else {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                turbopdf_win::setup::register(&at, &exe, settings(cx).english).map_err(|e| format!("{e:#}"))?;
                cx.open_url("ms-settings:defaultapps?registeredAppUser=turboPDF");
            }
            window.push_notification(Notification::success(t("Fatto", "Done")), cx);
            Ok(())
        });
    }

    pub(crate) fn palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| CommandState::new(window, cx));
        // anche mentre si apre: l'elenco non cambia più, e nel tempo di scegliere il documento arriva
        let has_doc = !self.docs.is_empty();
        let specs: std::rc::Rc<Vec<_>> = std::rc::Rc::new(commands::all().into_iter().filter(|s| has_doc || !s.needs_doc).collect());
        let ws = cx.entity();
        let st = state.clone();
        window.open_dialog(cx, move |d, _, cx| {
            let (specs2, ws) = (specs.clone(), ws.clone());
            let items = specs.iter().map(|s| CommandItem::new().label(s.label).icon(Icon::new(s.icon.clone())));
            d.bg(cx.theme().popover).close_button(false).w(px(560.)).p_0().child(Command::new(&st).items(items).placeholder(t("Cosa vuoi fare?", "What do you want to do?")).max_h(px(380.)).on_confirm(move |ix, window, cx| {
                let Some(cmd) = specs2.get(ix.row).map(|s| s.cmd) else { return };
                window.close_dialog(cx);
                let ws = ws.clone();
                window.defer(cx, move |window, cx| ws.update(cx, |w, cx| w.run(cmd, window, cx)));
            }))
        });
        window.defer(cx, move |window, cx| state.update(cx, |s, cx| s.focus(window, cx)));
    }
}
