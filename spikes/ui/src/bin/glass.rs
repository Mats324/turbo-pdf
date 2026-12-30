//! Prova A: GPUI + gpui-kit + fork rf-gpui + rf-glass nella stessa finestra.
//! TURBOPDF_BG=glass|mica|solid, TURBOPDF_SECS=secondi prima di chiudersi.
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Theme;
use gpui_kit::*;

struct Demo {
    glass: bool,
}

fn hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let wash = if self.glass { 0.30 } else { 0.85 };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .p_8()
            .text_color(rgb(0x1b1b1f))
            .child(div().text_xl().child("turboPDF, prova A"))
            .child(
                div().w(px(420.)).h(px(300.)).rounded_lg().bg(white()).shadow_lg().p_8()
                    .child("Pagina di prova: il foglio resta opaco, il vetro sta intorno."),
            )
            .child(
                div().flex().gap_2().p_2().rounded_xl().border_1().border_color(white().opacity(0.6)).bg(white().opacity(wash))
                    .child(Button::new("leggi").primary().label("Leggi"))
                    .child(Button::new("commenta").ghost().label("Commenta"))
                    .child(Button::new("modifica").ghost().label("Modifica"))
                    .child(Button::new("firma").ghost().label("Firma")),
            )
    }
}

fn main() {
    env_logger::init();
    let mode = std::env::var("TURBOPDF_BG").unwrap_or_else(|_| "glass".into());
    let secs: u64 = std::env::var("TURBOPDF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(8);
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let glass = mode == "glass";
        if mode != "solid" {
            Theme::global_mut(cx).tokens.background = transparent_black().into();
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(200.), px(120.)), size(px(900.), px(620.))))),
            window_background: match mode.as_str() {
                "glass" => WindowBackgroundAppearance::Transparent,
                "mica" => WindowBackgroundAppearance::MicaBackdrop,
                _ => WindowBackgroundAppearance::Opaque,
            },
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("turboPDF prova A");
            if glass {
                let h = hwnd(window);
                println!("attach={}", rf_glass::attach(h, false));
                std::thread::spawn(move || {
                    for i in 0..6 {
                        std::thread::sleep(Duration::from_millis(500));
                        println!("t={}ms stato={:?} cattura={:?} fotogrammi={} luminosita={:?}",
                            (i + 1) * 500, rf_glass::state(h), rf_glass::capture_mode(), rf_glass::present_seq(h), rf_glass::backdrop_luma(h));
                    }
                });
            }
            cx.new(|_| Demo { glass })
        })
        .detach_and_log_err(cx);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(secs)).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
