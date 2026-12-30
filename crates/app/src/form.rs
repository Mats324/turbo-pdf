//! Finestra di dialogo costruita da un elenco di campi: ogni operazione dichiara solo ciò che le serve.
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::t;

pub enum Kind {
    Text { value: String, hint: &'static str },
    Password,
    Long(String),
    Choice { options: Vec<String>, index: usize },
    Check(bool),
    Files { list: Vec<PathBuf>, multiple: bool, folder: bool },
    /// Solo una spiegazione.
    Info(String),
}

pub struct Field {
    label: SharedString,
    kind: Kind,
}

pub fn field(label: impl Into<SharedString>, kind: Kind) -> Field {
    Field { label: label.into(), kind }
}
pub fn text(label: &'static str, value: impl Into<String>, hint: &'static str) -> Field {
    field(label, Kind::Text { value: value.into(), hint })
}
pub fn choice(label: &'static str, options: &[&str], index: usize) -> Field {
    field(label, Kind::Choice { options: options.iter().map(|s| s.to_string()).collect(), index })
}
pub fn check(label: &'static str, on: bool) -> Field {
    field(label, Kind::Check(on))
}
pub fn info(s: impl Into<String>) -> Field {
    field("", Kind::Info(s.into()))
}

#[derive(Clone, Debug)]
pub enum Value {
    Text(String),
    Index(usize),
    Bool(bool),
    Files(Vec<PathBuf>),
    None,
}

/// Valori nell'ordine dei campi.
#[derive(Clone, Debug)]
pub struct Values(pub Vec<Value>);

impl Values {
    pub fn text(&self, i: usize) -> String {
        if let Some(Value::Text(s)) = self.0.get(i) { s.trim().to_string() } else { String::new() }
    }
    pub fn raw(&self, i: usize) -> String {
        if let Some(Value::Text(s)) = self.0.get(i) { s.clone() } else { String::new() }
    }
    pub fn index(&self, i: usize) -> usize {
        if let Some(Value::Index(n)) = self.0.get(i) { *n } else { 0 }
    }
    pub fn on(&self, i: usize) -> bool {
        matches!(self.0.get(i), Some(Value::Bool(true)))
    }
    pub fn files(&self, i: usize) -> Vec<PathBuf> {
        if let Some(Value::Files(f)) = self.0.get(i) { f.clone() } else { Vec::new() }
    }
    /// Numero, anche con la virgola.
    pub fn num(&self, i: usize) -> Option<f32> {
        self.text(i).replace(',', ".").parse().ok().filter(|v: &f32| v.is_finite())
    }
}

enum Live {
    Input(Entity<InputState>),
    Area(Entity<TextareaState>),
    Plain,
}

pub struct FormView {
    fields: Vec<(Field, Live)>,
    error: Option<String>,
    submit: Rc<Submit>,
    /// Chiavi delle bozze dei testi lunghi di questa finestra.
    drafts: Vec<String>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}
thread_local! {
    /// Testi lunghi lasciati a metà: chiudere per sbaglio una finestra di dialogo non li butta. Solo in memoria.
    static DRAFTS: std::cell::RefCell<std::collections::HashMap<String, String>> = Default::default();
}
type Submit = dyn Fn(Values, &mut Window, &mut App) -> Result<(), String>;

impl FormView {
    fn values(&self, cx: &App) -> Values {
        Values(self.fields.iter().map(|(f, l)| match (&f.kind, l) {
            (_, Live::Input(s)) => Value::Text(s.read(cx).value().to_string()),
            (_, Live::Area(s)) => Value::Text(s.read(cx).value().to_string()),
            (Kind::Choice { index, .. }, _) => Value::Index(*index),
            (Kind::Check(b), _) => Value::Bool(*b),
            (Kind::Files { list, .. }, _) => Value::Files(list.clone()),
            _ => Value::None,
        }).collect())
    }
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (v, f) = (self.values(cx), self.submit.clone());
        cx.spawn_in(window, async move |this, cx| {
            let _ = cx.update(|window, cx| match f(v, window, cx) {
                Ok(()) => { let _ = this.update(cx, |t, _| DRAFTS.with_borrow_mut(|d| t.drafts.iter().for_each(|k| { d.remove(k); }))); window.close_dialog(cx) }
                Err(e) => { let _ = this.update(cx, |t, cx| { t.error = Some(e); cx.notify(); }); }
            });
        })
        .detach();
    }
}

impl Render for FormView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (muted, accent, ink) = (cx.theme().muted_foreground, cx.theme().primary, cx.theme().primary_foreground);
        v_flex()
            .track_focus(&self.focus)
            .gap_3()
            .children(self.fields.iter().enumerate().map(|(i, (f, live))| {
                let body = match (&f.kind, live) {
                    (_, Live::Input(s)) => Input::new(s).into_any_element(),
                    (_, Live::Area(s)) => Textarea::new(s).h(px(120.)).into_any_element(),
                    (Kind::Choice { options, index }, _) => {
                        let now = *index;
                        let short = options.len() <= 4 && options.iter().map(|o| o.chars().count()).sum::<usize>() <= 44;
                        // poche voci corte stanno in riga; le altre una sotto l'altra, ognuna tutta cliccabile
                        let cells = options.iter().enumerate().map(|(k, o)| {
                            let on = k == now;
                            crate::ui::press((SharedString::from(format!("scelta-{i}")), k), o.clone(), Some(on), accent, cx).flex().items_center().gap_2().px_2p5().rounded(px(9.)).text_sm()
                                .when(short, |e| e.flex_1().justify_center().py_1().when(on, |e| e.bg(accent).text_color(ink)).child(o.clone()))
                                .when(!short, |e| e.py(rems(0.45)).bg(if on { accent.opacity(0.10) } else { muted.opacity(0.06) }).when(on, |e| e.border_color(accent))
                                    .child(div().size(px(16.)).flex_shrink_0().flex().items_center().justify_center().when(on, |e| e.child(Icon::new(IconName::Check).size(px(15.)).text_color(accent)))).child(div().flex_1().min_w_0().child(o.clone())))
                                .on_click(cx.listener(move |t, _, _, cx| {
                                    if let Kind::Choice { index, .. } = &mut t.fields[i].0.kind { *index = k }
                                    cx.notify();
                                }))
                        }).collect::<Vec<_>>();
                        if short { h_flex().w_full().p_0p5().gap_0p5().rounded(px(11.)).bg(muted.opacity(0.10)).children(cells).into_any_element() } else { v_flex().id(("elenco", i)).max_h(px(360.)).overflow_y_scroll().gap_1().children(cells).into_any_element() }
                    }
                    (Kind::Check(on), _) => Checkbox::new(("spunta", i)).label(f.label.clone()).checked(*on).on_change(cx.listener(move |t, v: &bool, _, cx| {
                        t.fields[i].0.kind = Kind::Check(*v);
                        cx.notify();
                    })).into_any_element(),
                    (Kind::Files { list, multiple, folder }, _) => {
                        let (multiple, folder) = (*multiple, *folder);
                        v_flex().gap_1().children(list.iter().enumerate().map(|(k, p)| {
                            h_flex().gap_2().justify_between().child(div().text_sm().truncate().child(p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned())).child(
                                Button::new(("togli", k)).ghost().icon(gpui_kit::assets::IconName::X).tooltip(t("Togli", "Remove")).on_click(cx.listener(move |t, _, _, cx| {
                                    if let Kind::Files { list, .. } = &mut t.fields[i].0.kind { list.remove(k); }
                                    cx.notify();
                                })),
                            )
                        })).child(Button::new(("scegli", i)).outline().label(if folder { t("Scegli cartella…", "Choose folder…") } else if multiple { t("Aggiungi file…", "Add files…") } else { t("Scegli file…", "Choose file…") }).on_click(cx.listener(move |_, _, window, cx| {
                            let rx = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple, prompt: None });
                            cx.spawn_in(window, async move |this, cx| {
                                if let Ok(Ok(Some(p))) = rx.await {
                                    let _ = this.update(cx, |t, cx| {
                                        if let Kind::Files { list, .. } = &mut t.fields[i].0.kind {
                                            if !multiple { list.clear() }
                                            list.extend(p);
                                        }
                                        cx.notify();
                                    });
                                }
                            }).detach();
                        }))).into_any_element()
                    }
                    (Kind::Info(s), _) => div().text_sm().text_color(muted).child(s.clone()).into_any_element(),
                    _ => div().into_any_element(),
                };
                v_flex().gap_1().when(!f.label.is_empty() && !matches!(f.kind, Kind::Check(_)), |d| d.child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(muted).child(f.label.clone()))).child(body)
            }))
            .when_some(self.error.clone(), |d, e| d.child(div().text_sm().text_color(cx.theme().danger).child(e)))
    }
}

/// Mostra il modulo. `submit` può rifiutare i valori spiegando perché: la finestra resta aperta.
pub fn show(title: impl Into<SharedString>, ok: &'static str, fields: Vec<Field>, window: &mut Window, cx: &mut App, submit: impl Fn(Values, &mut Window, &mut App) -> Result<(), String> + 'static) {
    let title = title.into();
    let mut first = None;
    let view = cx.new(|cx| {
        let (mut drafts, mut subs, mut resumed) = (Vec::new(), Vec::new(), false);
        let fields = fields.into_iter().map(|f| {
            let live = match &f.kind {
                Kind::Text { value, hint } => {
                    let s = cx.new(|cx| InputState::new(window, cx).placeholder(*hint).default_value(value.clone()));
                    Live::Input(s)
                }
                Kind::Password => Live::Input(cx.new(|cx| InputState::new(window, cx).masked(true))),
                Kind::Long(v) => {
                    let (k, first) = (format!("{title}\u{1f}{v}"), v.clone());
                    let left = DRAFTS.with_borrow(|d| d.get(&k).cloned());
                    resumed |= left.is_some();
                    let s = cx.new(|cx| TextareaState::new(window, cx).default_value(left.unwrap_or_else(|| v.clone())));
                    drafts.push(k.clone());
                    subs.push(cx.subscribe(&s, move |_: &mut FormView, s, e: &InputEvent, cx| if matches!(e, InputEvent::Change) {
                        let now = s.read(cx).value().to_string();
                        DRAFTS.with_borrow_mut(|d| if now == first || now.trim().is_empty() { d.remove(&k); } else { d.insert(k.clone(), now); });
                    }));
                    Live::Area(s)
                }
                _ => Live::Plain,
            };
            if first.is_none() {
                first = match &live {
                    Live::Input(s) => Some(s.read(cx).focus_handle(cx)),
                    Live::Area(s) => Some(s.read(cx).focus_handle(cx)),
                    Live::Plain => None,
                };
            }
            (f, live)
        }).collect::<Vec<_>>();
        let mut fields = fields;
        if resumed { fields.push((info(t("Ho ripreso il testo che avevi lasciato a metà.", "The text you had left unfinished is back.")), Live::Plain)) }
        FormView { fields, error: None, submit: Rc::new(submit), drafts, focus: cx.focus_handle(), _subs: subs }
    });
    // senza campi prende il fuoco il modulo: un menu che si chiude lo ridarebbe al suo pulsante, e Invio non arriverebbe
    let first = first.or_else(|| Some(view.read(cx).focus.clone()));
    let v = view.clone();
    window.open_dialog(cx, move |d, window, cx| {
        // larga quanto i testi la chiedono, mai più della finestra
        let wide = rems(30.).to_pixels(window.rem_size()).min(window.viewport_size().width - px(32.));
        let (go, enter) = (v.clone(), v.clone());
        // Invio passa di qui: `false` tiene aperta la finestra finché i valori non vanno bene
        d.on_ok(move |_, window, cx| { enter.update(cx, |t, cx| t.go(window, cx)); false }).bg(cx.theme().popover).w(wide).title(title.clone()).child(v.clone()).footer(
            DialogFooter::new()
                .child(Button::new("annulla").outline().label(t("Annulla", "Cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
                .child(Button::new("ok").primary().label(ok).on_click(move |_, window, cx| go.update(cx, |t, cx| t.go(window, cx)))),
        )
    });
    if let Some(f) = first {
        window.defer(cx, move |window, cx| window.focus(&f, cx));
    }
}
