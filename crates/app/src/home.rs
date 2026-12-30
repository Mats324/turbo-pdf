//! Home, primo avvio e scelta dell'aspetto.
use gpui_kit::assets::IconName as I;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_core::settings::{Material, Theme as Look};
use turbopdf_render::Source;

use crate::commands::Cmd;
use crate::engine::{self, settings, update_settings};
use crate::i18n::t;
use crate::ops::Tool as Op;
use crate::shell::spec;
use crate::tools::Mode;
use crate::ui::{caption, choices, hue, press};
use crate::workspace::Workspace;

pub const SIZES: [u32; 6] = [90, 100, 115, 130, 160, 200];
const LOOKS: [Material; 3] = [Material::Solid, Material::Mica, Material::Glass];

fn run_bool(ws: &Entity<Workspace>, c: Cmd) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let ws = ws.downgrade();
    move |_, window, cx| { let _ = ws.update(cx, |w, cx| w.run(c, window, cx)); }
}

impl Workspace {
    /// Aspetto in poche scelte, applicate subito: nel riquadro della barra del titolo, al primo avvio e nella finestra «Aspetto».
    pub(crate) fn look_panel(ws: &Entity<Self>, cx: &mut App) -> AnyElement {
        let s = settings(cx).clone();
        let set = |f: fn(&mut turbopdf_core::settings::Settings, usize)| { let ws = ws.downgrade(); move |i: usize, window: &mut Window, cx: &mut App| { let _ = ws.update(cx, |w, cx| w.restyle(|s| f(s, i), window, cx)); } };
        let run = |c: Cmd| { let ws = ws.downgrade(); move |_: &ClickEvent, window: &mut Window, cx: &mut App| { let _ = ws.update(cx, |w, cx| w.run(c, window, cx)); } };
        let names = ws.downgrade();
        let off = !turbopdf_win::system::allows_transparency();
        v_flex().w(rems(20.)).p_1().gap_1p5()
            .child(Self::look_cards(ws, cx))
            .when(off, |v| v.child(div().text_xs().text_color(cx.theme().muted_foreground).child(t("Windows ora tiene spente le trasparenze (impostazione, contrasto elevato, risparmio energia o desktop remoto): vetro e Mica restano a tinta unita.", "Windows currently keeps transparency off (setting, high contrast, battery saver or remote desktop): glass and Mica stay solid."))))
            .child(caption(t("Tema", "Theme"), cx))
            .child(choices("tema", &[t("Come Windows", "Follow Windows"), t("Chiaro", "Light"), t("Scuro", "Dark")], s.theme as usize, cx, set(|s, i| s.theme = [Look::System, Look::Light, Look::Dark][i])))
            .child(caption(t("Grandezza dei testi, in %", "Text size, in %"), cx))
            .child(choices("testi", &["90", "100", "115", "130", "160", "200"], SIZES.iter().position(|x| *x == s.text_size).unwrap_or(1), cx, set(|s, i| s.text_size = SIZES[i])))
            .child(h_flex().pt_2().justify_between().child(div().text_sm().child(t("Alto contrasto", "High contrast"))).child(Switch::new("contrasto").checked(s.contrast).accessibility_label(t("Alto contrasto", "High contrast")).on_click(run_bool(ws, Cmd::Contrast))))
            .child(h_flex().pt_1().justify_between().child(div().text_sm().child(t("Nomi sempre visibili", "Names always visible"))).child(Switch::new("nomi").checked(s.layout.labels).accessibility_label(t("Nomi sempre visibili", "Names always visible")).on_click(move |_, window, cx| { let _ = names.update(cx, |w, cx| w.run(Cmd::Names, window, cx)); })))
            .child(h_flex().pt_2().gap_1()
                .child(Button::new("ripristina").ghost().small().label(t("Ripristina disposizione", "Reset layout")).on_click(run(Cmd::ResetLayout)))
                .child(div().flex_1())
                .child(Button::new("tutte").outline().small().icon(Icon::new(I::SlidersHorizontal)).label(t("Personalizza tutto", "Customise everything")).on_click(run(Cmd::Customise))))
            .into_any_element()
    }

    /// I tre fondi, ciascuno con un piccolo disegno di com'è.
    pub(crate) fn look_cards(ws: &Entity<Self>, cx: &App) -> Div {
        let (now, dark) = (settings(cx).material, cx.theme().is_dark());
        let (accent, line, ink) = (cx.theme().primary, cx.theme().border, cx.theme().muted_foreground);
        h_flex().w_full().gap_2().children(LOOKS.into_iter().enumerate().map(|(i, m)| {
            let ws = ws.downgrade();
            let on = m == now;
            let name = [t("Pieno", "Solid"), "Mica", t("Vetro", "Glass")][i];
            let back = |a: u32, b: u32| linear_gradient(135., linear_color_stop(rgb(a), 0.), linear_color_stop(rgb(b), 1.));
            let (under, sheet) = match (m, dark) {
                (Material::Solid, false) => (back(0xe4e8f0, 0xe4e8f0), 1.0), (Material::Solid, true) => (back(0x11141a, 0x11141a), 1.0),
                (Material::Mica, false) => (back(0xdbe4f6, 0xf0e4ea), 0.8), (Material::Mica, true) => (back(0x1c2740, 0x33222c), 0.7),
                (Material::Glass, false) => (back(0x7fa8f5, 0xf7b48c), 0.55), (Material::Glass, true) => (back(0x2c55b8, 0x9a5128), 0.5),
            };
            let pane: Hsla = if dark { rgb(0x2a2f3a) } else { rgb(0xffffff) }.into();
            let r = if m == Material::Glass { px(5.) } else { px(2.) };
            press(("fondo", i), name, Some(on), accent, cx).flex_1().min_w_0().flex().flex_col().items_center().gap_1().p_1().rounded(px(11.)).text_sm().when(on, |e| e.border_color(accent).font_weight(FontWeight::SEMIBOLD))
                .child(div().w_full().h(px(58.)).rounded(px(8.)).border_1().border_color(line).bg(under).p(px(5.)).flex().gap(px(4.))
                    .child(div().w(px(9.)).h_full().rounded(r).bg(pane.opacity(sheet)))
                    .child(v_flex().flex_1().h_full().gap(px(4.)).child(div().h(px(9.)).w_full().rounded(r).bg(pane.opacity(sheet))).child(div().flex_1().flex().justify_center().child(div().w(px(26.)).h_full().rounded(px(2.)).bg(white()).p(px(4.)).flex().flex_col().gap(px(3.)).children((0..4).map(|_| div().h(px(2.)).w_full().bg(ink.opacity(0.4))))))))
                .child(h_flex().gap_1().when(on, |h| h.child(Icon::new(I::Check).xsmall().text_color(accent))).child(name))
                .on_click(move |_, window, cx| { let _ = ws.update(cx, |w, cx| w.restyle(|s| s.material = m, window, cx)); })
        }).collect::<Vec<_>>())
    }

    pub(crate) fn look_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        window.open_dialog(cx, move |d, window, cx| d.bg(cx.theme().popover).w(rems(23.).to_pixels(window.rem_size())).title(t("Aspetto", "Look")).child(Self::look_panel(&ws, cx)));
    }

    /// Primo avvio: si sceglie l'aspetto, vedendolo cambiare dietro. Non blocca chi ha aperto un file.
    pub(crate) fn welcome_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let ws = cx.entity();
        let english = settings(cx).english;
        div().absolute().bottom(px(20.)).right(px(20.)).occlude().rounded(px(18.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).shadow_xl().p_4().child(v_flex().gap_2()
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(t("Scegli il tuo aspetto", "Choose your look")))
            .child(div().w(rems(20.)).text_sm().text_color(cx.theme().muted_foreground).child(t("Lo cambi quando vuoi dalla tavolozza in alto a destra.", "Change it any time from the palette icon at the top right.")))
            .child(Self::look_panel(&ws, cx))
            .child(caption(t("Lingua", "Language"), cx))
            .child(choices("lingua", &["Italiano", "English"], english as usize, cx, { let ws = ws.downgrade(); move |i, window, cx| { crate::i18n::set_english(i == 1); let _ = ws.update(cx, |w, cx| w.restyle(|s| s.english = i == 1, window, cx)); } }))
            .child(div().pt_2().child(Button::new("inizia").primary().w_full().label(t("Va bene così", "Looks good")).on_click(cx.listener(|_, _, _, cx| { update_settings(cx, |s| s.welcomed = true); cx.notify() })))))
            .into_any_element()
    }

    pub(crate) fn home_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.load_previews(window, cx);
        let dark = cx.theme().is_dark();
        let (accent, muted, card, border, desk) = (cx.theme().primary, cx.theme().muted_foreground, cx.theme().muted, cx.theme().border, crate::ui::desk(dark));
        let inner = window.viewport_size().width / window.rem_size() - 8.0;
        let cols = if inner > 58.0 { 4 } else if inner > 24.0 { 2 } else { 1 };
        let shelf = ((inner / 11.0).floor() as usize).clamp(2, 6);
        let actions = [
            (Cmd::Op(Op::Merge), Mode::Pages, t("Unisci", "Merge"), t("Più file in uno", "Several files into one")),
            (Cmd::Op(Op::Export), Mode::Convert, t("Converti", "Convert"), "Word, Excel, PowerPoint…"),
            (Cmd::Op(Op::Compress), Mode::Convert, t("Comprimi", "Compress"), t("File più leggero", "Smaller file")),
            (Cmd::Op(Op::Ocr), Mode::Convert, t("Riconosci testo", "Recognise text"), t("OCR su scansioni e foto", "OCR on scans and photos")),
            (Cmd::Op(Op::Create), Mode::Convert, t("Crea PDF", "Create PDF"), t("Da Office, immagini, testo", "From Office, images, text")),
            (Cmd::MakeSignature, Mode::Sign, t("Firma", "Sign"), t("A mano o con certificato", "By hand or certificate")),
            (Cmd::Op(Op::Protect), Mode::Protect, t("Proteggi", "Protect"), t("Password e permessi", "Password and permissions")),
            (Cmd::Op(Op::Batch), Mode::Convert, t("Molti file", "Many files"), t("La stessa azione su tutti", "The same action on all")),
        ];
        let tiles = actions.into_iter().map(|(c, m, name, note)| {
            let h = hue(m, dark);
            press(SharedString::from(format!("home-{}", crate::bar::key(c))), name, None, h, cx).w_full().flex().items_center().gap_3().p_2p5().rounded(px(13.)).bg(card)
                .child(div().size(rems(2.5)).rounded(px(11.)).bg(h.opacity(0.16)).flex().items_center().justify_center().flex_shrink_0().child(Icon::new(spec(c).icon).text_color(h)))
                .child(v_flex().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(name)).child(div().text_xs().text_color(muted).truncate().child(note)))
                .on_click(cx.listener(move |w, _, window, cx| w.run(c, window, cx)))
        }).collect::<Vec<_>>();
        let recent = settings(cx).recent.iter().take(shelf * 2).map(|r| r.path.clone()).collect::<Vec<_>>();
        let files = recent.into_iter().enumerate().map(|(i, p)| {
            let (name, dir) = (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy().into_owned());
            let shot = self.previews.get(&p).cloned().flatten();
            press(("recente", i), name.clone(), None, accent, cx).min_w_0().flex().flex_col().p_1().rounded(px(12.))
                .child(div().w_full().h(rems(8.5)).rounded(px(9.)).bg(desk).border_1().border_color(border).overflow_hidden().flex().justify_center().items_center().map(|e| match shot { Some(im) => e.child(img(im).max_h(rems(7.7)).max_w_full().object_fit(ObjectFit::Contain)), None => e.child(Icon::new(I::FileText).size(rems(2.)).text_color(muted)) }))
                .child(div().pt_1().text_sm().truncate().child(name)).child(div().text_xs().text_color(muted).truncate().child(dir))
                .on_click(cx.listener(move |w, _, window, cx| w.peek(p.clone(), window, cx)))
        }).collect::<Vec<_>>();
        let hot = self.dropping;
        let title = |s: &'static str| div().font_weight(FontWeight::SEMIBOLD).child(s);
        let welcome = (!settings(cx).welcomed).then(|| self.welcome_card(cx));
        div().relative().size_full().child(div().id("home-pagina").size_full().overflow_y_scroll().child(v_flex().w_full().max_w(rems(84.)).mx_auto().map(|e| if inner > 40.0 { e.px_8().py_6() } else { e.px_4().py_4() }).gap_4()
            .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(t("Cosa vuoi fare?", "What do you want to do?")))
            .child(h_flex().gap_4().px_5().py_4().rounded(px(15.)).border_2().border_dashed().border_color(accent.opacity(if hot { 1.0 } else { 0.45 })).bg(accent.opacity(if hot { 0.2 } else { 0.09 }))
                .child(Icon::new(I::FileUp).size(rems(1.9)).text_color(accent))
                .child(v_flex().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(t("Trascina qui uno o più file", "Drop one or more files here"))).child(div().text_sm().text_color(muted).child(t("I PDF si aprono; Word, Excel, immagini e testi diventano PDF", "PDFs open; Word, Excel, images and texts become PDFs"))))
                .child(Button::new("apri-home").primary().label(t("Apri un file", "Open a file")).on_click(cx.listener(|w, _, window, cx| w.run(Cmd::Open, window, cx)))))
            .child(div().grid().grid_cols(cols).gap_2p5().children(tiles))
            .when(!files.is_empty(), |v| v.child(title(t("Recenti", "Recent"))).child(div().grid().grid_cols(shelf as u16).gap_2().children(files)))))
            .children(welcome).into_any_element()
    }

    /// Anteprime dei recenti: una alla volta, fuori dall'interfaccia, solo in memoria.
    fn load_previews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want: Vec<_> = settings(cx).recent.iter().take(12).map(|r| r.path.clone()).filter(|p| !self.previews.contains_key(p)).collect();
        if want.is_empty() { return }
        for p in &want { self.previews.insert(p.clone(), None); }
        let pool = engine::pool(cx);
        cx.spawn_in(window, async move |this, cx| {
            for p in want {
                let (pool, path) = (pool.clone(), p.clone());
                let made = cx.background_executor().spawn(async move {
                    // una cartella di rete lontana terrebbe fermo il motore
                    if path.to_string_lossy().starts_with(r"\\") || !path.is_file() { return None }
                    let doc = pool.add(Source::File(path.to_string_lossy().into_owned()), None);
                    let r = pool.sizes(doc).ok().and_then(|s| { let s = *s.first()?; pool.image(doc, 0, s, 300.0 / s.0.max(s.1).max(1.0), true).ok() });
                    pool.remove(doc);
                    let (w, h, px) = r?;
                    Some(std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, px)?)])))
                }).await;
                if this.update(cx, |w, cx| { w.previews.insert(p, made); cx.notify() }).is_err() { break }
            }
        }).detach();
    }
}
