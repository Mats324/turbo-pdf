//! Pezzi comuni dell'interfaccia: colori delle aree, tasti con nome, righe d'azione.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use turbopdf_core::settings::{Density, Palette};

use crate::tools::Mode;

/// Scelte d'aspetto lette a ogni disegno da chiunque, senza passarle di mano in mano.
#[derive(Clone, Copy, Default)]
pub struct Style {
    pub palette: Palette,
    pub contrast: bool,
    pub density: Density,
    pub accent: usize,
}
thread_local!(static STYLE: std::cell::Cell<Style> = std::cell::Cell::default());
pub fn style() -> Style {
    STYLE.get()
}
pub fn set_style(s: Style) {
    STYLE.set(s);
}

/// Colori delle azioni principali: nome, tema chiaro, tema scuro. Tutti controllati per il contrasto.
pub const ACCENTS: [((&str, &str), u32, u32); 6] = [
    (("Blu", "Blue"), 0x2450c8, 0x8aacff), (("Viola", "Purple"), 0x6f35c4, 0xc3a1ff), (("Verde", "Green"), 0x056159, 0x5fd8c8), (("Rosso", "Red"), 0xb4233c, 0xff93a3), (("Arancio", "Orange"), 0x8f4c00, 0xffbe5c), (("Grafite", "Graphite"), 0x3b4252, 0xd5dae6),
];
pub fn accent(dark: bool) -> Hsla {
    if style().contrast { return rgb(if dark { 0xffe14d } else { 0x0000b8 }).into() }
    let a = ACCENTS[style().accent.min(ACCENTS.len() - 1)];
    rgb(if dark { a.2 } else { a.1 }).into()
}
/// Quanto respirano i controlli: moltiplica spazi e bersagli, non i testi.
pub fn room() -> f32 {
    match style().density { Density::Compact => 0.82, Density::Normal => 1.0, Density::Large => 1.3 }
}

/// Il colore aiuta a orientarsi, non è mai l'unico segno: ogni area ha anche nome e icona. Contrasto minimo 4,5:1 sui fondi dei due temi.
pub fn hue(m: Mode, dark: bool) -> Hsla {
    let s = style();
    if s.contrast || s.palette == Palette::Plain { return accent(dark) }
    if s.palette == Palette::Safe {
        // blu e arancio restano diversi con protanopia, deuteranopia e tritanopia
        let warm = matches!(m, Mode::Comment | Mode::Pages | Mode::Forms | Mode::Sign);
        // l'alternanza segue l'ordine della colonna: due aree vicine non hanno mai lo stesso colore
        return rgb(match (warm, dark) { (false, false) => 0x1f4fa3, (true, false) => 0x8a4b00, (false, true) => 0x8fbcff, (true, true) => 0xffb95e }).into();
    }
    let (l, d) = match m {
        Mode::Read => (0x2450c8, 0x8aacff),
        Mode::Comment => (0x8f4c00, 0xffbe5c),
        Mode::Edit => (0x6f35c4, 0xc3a1ff),
        Mode::Pages => (0x056159, 0x5fd8c8),
        Mode::Convert => (0xa83408, 0xff9d70),
        Mode::Forms => (0x085a8a, 0x6cc6f5),
        Mode::Protect => (0xb4233c, 0xff93a3),
        Mode::Sign => (0x3d47c4, 0xa9b0ff),
        Mode::Check => (0x8f2a72, 0xff9ad5),
    };
    rgb(if dark { d } else { l }).into()
}

/// Il piano su cui poggiano le pagine: neutro, per non falsarne i colori.
pub fn desk(dark: bool) -> Hsla {
    if style().contrast { return rgb(if dark { 0x000000 } else { 0xffffff }).into() }
    rgb(if dark { 0x11141a } else { 0xe4e8f0 }).into()
}

/// Base di ogni tasto disegnato da noi: nome per i lettori di schermo, tastiera, fuoco visibile, risposta al puntatore.
pub fn press(id: impl Into<ElementId>, name: impl Into<SharedString>, on: Option<bool>, hue: Hsla, cx: &App) -> Stateful<Div> {
    let hover = cx.theme().foreground.opacity(0.07);
    let down = cx.theme().foreground.opacity(0.13);
    // con l'alto contrasto la scelta si vede dal bordo, non da una tinta leggera
    let rim = if style().contrast && on == Some(true) { cx.theme().foreground } else { transparent_black() };
    div().id(id).role(Role::Button).aria_label(name).tab_index(0)
        .when_some(on, |e, on| e.aria_toggled(if on { Toggled::True } else { Toggled::False }))
        .border_2().border_color(rim).focus_visible(move |s| s.border_color(hue))
        .when(on != Some(true), |e| e.hover(move |s| s.bg(hover)))
        .active(move |s| s.bg(down))
}

thread_local!(static GLOW: std::cell::RefCell<std::collections::HashMap<SharedString, (f32, bool, std::time::Instant)>> = std::cell::RefCell::default());
/// Quanto è in evidenza un elemento, da 0 a 1. Si avvicina alla meta un poco a ogni fotogramma, quindi si può invertire a metà strada senza scatti.
pub fn glow(key: &SharedString, window: &mut Window, cx: &App) -> f32 {
    GLOW.with_borrow_mut(|g| {
        let Some((now, on, at)) = g.get_mut(key) else { return 0.0 };
        let goal = if *on { 1.0 } else { 0.0 };
        let dt = at.elapsed().as_secs_f32().min(0.05);
        *at = std::time::Instant::now();
        *now = if cx.reduce_motion() { goal } else { goal + (*now - goal) * (-dt / 0.045).exp() };
        if (*now - goal).abs() < 0.01 { *now = goal; if !*on { g.remove(key); return 0.0 } } else { window.request_animation_frame() }
        g.get(key).map_or(0.0, |v| v.0)
    })
}
/// Accende o spegne l'evidenza. Vero se è cambiata.
pub fn set_glow(key: &SharedString, on: bool) -> bool {
    GLOW.with_borrow_mut(|g| {
        if g.get(key).is_none_or(|v| v.1 != on) && (on || g.contains_key(key)) {
            let e = g.entry(key.clone()).or_insert((0.0, on, std::time::Instant::now()));
            (e.1, e.2) = (on, std::time::Instant::now());
            true
        } else { false }
    })
}

/// Comando della barra: occupa sempre lo stesso posto. Sotto il puntatore l'icona cresce e compare il nome.
pub struct Tile {
    pub icon: I,
    pub label: SharedString,
    pub tip: SharedString,
    pub key: String,
    pub names: bool,
    /// Lato del pulsante senza nome, in rem.
    pub side: f32,
    pub on: bool,
    pub hue: Hsla,
}

impl Tile {
    pub fn draw(self, id: impl Into<SharedString>, window: &mut Window, cx: &App) -> Stateful<Div> {
        let Self { icon, label, tip, key, names, side, on, hue } = self;
        let id: SharedString = id.into();
        let g = glow(&id, window, cx);
        let (name, view) = (id.clone(), window.current_view());
        let th = cx.theme();
        let (chip, ink, soft) = (th.foreground, th.background.opacity(1.0), th.background.opacity(0.7));
        press(id, tip.clone(), Some(on), hue, cx)
            .relative().flex().flex_col().items_center().justify_center().rounded(rems(0.7)).flex_shrink_0()
            .bg(hue.opacity(if on { 0.17 } else { 0.0 } + 0.10 * g))
            .when(names, |e| e.min_w(rems(3.7 * room())).px_1().py(rems(0.2 * room())).gap_0p5()).when(!names, |e| e.size(rems(side)))
            .child(div().size(rems(1.25)).flex().items_center().justify_center().child(Icon::new(icon).size(rems(1.15 + 0.5 * g)).text_color(hue).flex_shrink_0()))
            .when(names, |e| e.child(div().text_xs().whitespace_nowrap().when(on || g > 0.5, |e| e.font_weight(FontWeight::SEMIBOLD)).child(label.clone())))
            .when(!names && g > 0.02, |e| e.child(deferred(div().absolute().top(rems(side + 0.25)).left(rems(-6.0 + side / 2.0)).w(rems(12.0)).flex().justify_center().opacity(g).child(
                h_flex().gap_1p5().px_2().py_0p5().rounded(px(8.)).bg(chip).text_color(ink).text_sm().font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().shadow_md().child(label).when(!key.is_empty(), |e| e.child(div().text_xs().text_color(soft).child(key))),
            )).with_priority(2)))
            .on_hover(move |on, _, cx| if set_glow(&name, *on) { cx.notify(view) })
    }
}

/// Azione larga quanto il pannello, con una riga di spiegazione.
pub fn row(id: impl Into<ElementId>, icon: I, title: impl Into<SharedString>, note: impl Into<SharedString>, on: bool, hue: Hsla, cx: &App) -> Stateful<Div> {
    let (title, note): (SharedString, SharedString) = (title.into(), note.into());
    press(id, title.clone(), None, hue, cx)
        .w_full().flex().items_center().gap_2p5().px_2().py(rems(0.375 * room() * room())).rounded(rems(0.6)).bg(cx.theme().muted)
        .when(on, |e| e.border_color(hue).bg(hue.opacity(0.1)))
        .child(Icon::new(icon).small().text_color(hue).flex_shrink_0())
        .child(v_flex().flex_1().min_w_0().child(div().text_sm().truncate().child(title)).when(!note.is_empty(), |v| v.child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(note))))
}

pub fn heading(s: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(s)
}
pub fn caption(s: impl Into<SharedString>, cx: &App) -> Div {
    div().pt_2().text_xs().text_color(cx.theme().muted_foreground).child(s.into())
}

/// Poche alternative, tutte in vista.
pub fn choices(id: &'static str, options: &[&'static str], now: usize, cx: &App, pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static) -> Div {
    let th = cx.theme();
    let (accent, ink) = (th.primary, th.primary_foreground);
    h_flex().w_full().p_0p5().gap_0p5().rounded(rems(0.6)).bg(th.muted).children(options.iter().enumerate().map(|(i, o)| {
        let pick = pick.clone();
        press((id, i), *o, Some(i == now), accent, cx).flex_1().flex().justify_center().px_2().py_1().rounded(rems(0.45)).text_sm().whitespace_nowrap()
            .when(i == now, |e| e.bg(accent).text_color(ink))
            .child(*o).on_click(move |_, window, cx| pick(i, window, cx))
    }).collect::<Vec<_>>())
}

thread_local!(static BUILT: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });
/// Quanto è servito a comporre la finestra, prima di impaginarla e dipingerla.
pub fn built(started: std::time::Instant) {
    BUILT.set(started.elapsed().as_secs_f64() * 1000.0);
}
/// Con `TURBOPDF_TEMPI` scrive, per ogni fotogramma, i millisecondi dal precedente: serve a misurare la fluidità sul programma vero.
pub fn timing(started: std::time::Instant) {
    use std::sync::{Mutex, OnceLock};
    static ON: OnceLock<bool> = OnceLock::new();
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if !*ON.get_or_init(|| std::env::var_os("TURBOPDF_TEMPI").is_some()) { return }
    let (now, mut last) = (std::time::Instant::now(), LAST.lock().unwrap());
    eprintln!("TEMPO {:.2} {:.2} {:.2}", last.map_or(0.0, |l| (now - l).as_secs_f64() * 1000.0), (now - started).as_secs_f64() * 1000.0, BUILT.get());
    *last = Some(now);
}

/// Un pannello ad angoli tondi come unione di rettangoli: negli angoli resta visibile la pagina, non un buco.
pub fn rounded_hole(b: Bounds<Pixels>, r: Pixels) -> [Bounds<Pixels>; 5] {
    [0.0f32, 22.5, 45.0, 67.5, 90.0].map(|a| {
        let (s, c) = a.to_radians().sin_cos();
        let (x, y) = (r * (1.0 - c), r * (1.0 - s));
        Bounds::from_corners(point(b.left() + x, b.top() + y), point(b.right() - x, b.bottom() - y))
    })
}

/// Ciò che resta di `r` tolti i riquadri dati, in rettangoli.
pub fn without(r: Bounds<Pixels>, holes: &[Bounds<Pixels>]) -> Vec<Bounds<Pixels>> {
    let mut out = vec![r];
    for h in holes {
        out = out.into_iter().flat_map(|b| {
            if !b.intersects(h) { return vec![b] }
            let i = b.intersect(h);
            [
                Bounds::from_corners(b.origin, point(b.right(), i.top())),
                Bounds::from_corners(point(b.left(), i.bottom()), b.bottom_right()),
                Bounds::from_corners(point(b.left(), i.top()), point(i.left(), i.bottom())),
                Bounds::from_corners(point(i.right(), i.top()), point(b.right(), i.bottom())),
            ].into_iter().filter(|b| b.size.width > px(0.) && b.size.height > px(0.)).collect()
        }).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    // senza asterisco: GPUI esporta un suo `test` che prenderebbe il posto di quello di Rust
    use super::{hue, rounded_hole, without};
    use crate::tools::Mode;
    use gpui_kit::{Bounds, Hsla, Pixels, Rgba, point, px, rgb, size};
    use turbopdf_core::settings::Palette;
    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> { Bounds::new(point(px(x), px(y)), size(px(w), px(h))) }
    fn area(v: &[Bounds<Pixels>]) -> f32 { v.iter().map(|b| f32::from(b.size.width) * f32::from(b.size.height)).sum() }
    #[test]
    fn holes_are_cut_exactly_once() {
        let v = without(b(0., 0., 100., 100.), &[b(10., 10., 20., 20.), b(90., 0., 50., 100.), b(200., 0., 5., 5.)]);
        assert_eq!(area(&v), 10000. - 400. - 1000.);
        assert!(v.iter().enumerate().all(|(i, a)| v[i + 1..].iter().all(|c| { let x = a.intersect(c); !(x.size.width > px(0.) && x.size.height > px(0.)) })));
        assert!(without(b(0., 0., 10., 10.), &[b(-5., -5., 50., 50.)]).is_empty());
        // negli angoli di un pannello tondo la pagina resta
        let left = 10000. - area(&without(b(0., 0., 100., 100.), &rounded_hole(b(0., 0., 100., 100.), px(16.))));
        assert!((9600. ..9950.).contains(&left), "{left}");
    }
    /// 4,5:1 per i testi piccoli, sul fondo più sfavorevole dei due temi.
    #[test]
    fn area_colours_can_be_read() {
        let lum = |c: Hsla| { let c: Rgba = c.into(); let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }; 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b) };
        for (palette, contrast, accent, m) in [Palette::Areas, Palette::Safe, Palette::Plain].into_iter().flat_map(|p| [false, true].into_iter().flat_map(move |c| (0..super::ACCENTS.len()).flat_map(move |a| Mode::ALL.map(|m| (p, c, a, m))))) {
            super::set_style(super::Style { palette, contrast, accent, ..Default::default() });
            for (dark, under) in [(false, 0xf3f5f9), (true, 0x20242d)] {
                let base: Rgba = rgb(under);
                let h: Rgba = hue(m, dark).into();
                // l'area scelta ha un velo del proprio colore
                let mix = |a: f32, b: f32| a * 0.85 + b * 0.15;
                let bg: Hsla = Rgba { r: mix(base.r, h.r), g: mix(base.g, h.g), b: mix(base.b, h.b), a: 1.0 }.into();
                let (a, c) = (lum(hue(m, dark)), lum(bg));
                let k = (a.max(c) + 0.05) / (a.min(c) + 0.05);
                assert!(k >= 4.5, "{m:?} scuro={dark} {k:.2}");
            }
        }
    }
}
