#![windows_subsystem = "windows"]
mod ai;
mod bar;
mod board;
mod commands;
mod custom;
mod doc;
mod dock;
mod engine;
mod form;
mod grid;
mod home;
mod i18n;
mod inspect;
mod look;
mod ops;
mod recover;
mod report;
mod resume;
mod shell;
mod sign_pad;
mod spaces;
mod start;
mod tabs;
mod tools;
mod ui;
mod windows;
mod workspace;
mod write;

use std::sync::Arc;

use turbopdf_core::settings::{Settings, Theme};
use turbopdf_render::{Config, Pool};
use turbopdf_win::instance::Role;

use crate::start::{Request, Start};

fn main() {
    env_logger::init();
    resume::note_panics();
    let mut settings = Settings::load();
    let (request, theme, language) = match start::parse(std::env::args_os().skip(1)) {
        Start::Install => return start::install(settings.english),
        Start::Uninstall => std::process::exit(start::uninstall()),
        Start::Window { request, theme, language } => (request, theme, language),
    };
    // chi ci avvia può chiedere tema e lingua: valgono per questa finestra e non si scrivono nelle preferenze
    match theme.as_deref() {
        Some("light") => settings.theme = Theme::Light,
        Some("dark" | "black") => settings.theme = Theme::Dark,
        _ => {}
    }
    i18n::set_english(match language.as_deref() {
        Some("system") | None => settings.english,
        Some(l) => !l.starts_with("it"),
    });
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Request>();
    match start::claim(&request) {
        Some(Role::Delivered) => return,
        Some(Role::First(l)) => l.listen(move |s| if let Ok(r) = serde_json::from_str(&s) { let _ = tx.unbounded_send(r); }),
        // senza canale si lavora comunque, con una finestra in più
        None => {}
    }
    recover::claim();
    // dopo un aggiornamento di Windows o un blocco, il sistema può riavviarlo da sé
    turbopdf_win::system::restart_after_update();
    let pool = match Config::find().and_then(Pool::start) {
        Ok(p) => Arc::new(p),
        Err(e) => {
            turbopdf_win::system::message("turboPDF", &format!("{e:#}"));
            return;
        }
    };
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        turbopdf_core::session::PRIVATE.store(settings.private, std::sync::atomic::Ordering::Relaxed);
        cx.set_global(engine::Engine { pool, settings, windows: Vec::new(), session: Default::default(), written: Default::default(), frozen: false, draft_failed: false });
        commands::bind(cx);
        resume::start(request, cx);
        resume::watch(cx);
        cx.spawn(async move |cx| {
            use futures::StreamExt as _;
            while let Some(r) = rx.next().await { cx.update(|cx| workspace::deliver(r, cx)) }
        }).detach();
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit() }).detach();
        cx.activate(true);
    });
    turbopdf_core::store::flush(std::time::Duration::from_secs(10));
}
