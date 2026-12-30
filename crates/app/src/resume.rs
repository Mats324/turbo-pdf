//! Continuità: ciò che era aperto si ritrova, e nessuna chiusura, voluta o no, porta via il lavoro.
//!
//! Ogni secondo si guarda se una copia di recupero è vecchia o se finestre e schede sono cambiate.
use std::time::{Duration, Instant};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use turbopdf_core::session::{Closed, Session, Tab, Win, note_closed};
use turbopdf_core::store;

use crate::engine::{Engine, settings};
use crate::form::{self, choice, info};
use crate::i18n::t;
use crate::recover::{self, Lost};
use crate::start::Request;
use crate::tools::Mode;
use crate::workspace::{First, Workspace, open_window};

/// Oltre questo tempo l'avvio è riuscito.
const SETTLED: Duration = Duration::from_secs(12);
/// Avvii di fila finiti male, dopo i quali si chiede prima di riaprire.
const TROUBLE: u32 = 2;

/// Che cosa riaprire: le schede dell'ultima volta e ogni lavoro non salvato, anche se le schede non si vogliono.
pub fn plan(mut s: Session, drafts: Vec<Lost>, tabs: bool) -> Vec<Win> {
    let mut left = drafts;
    let mut seen = std::collections::HashSet::new();
    for w in &mut s.windows {
        for t in &mut w.tabs {
            let i = left.iter().position(|l| Some(&l.id) == t.draft.as_ref()).or_else(|| left.iter().position(|l| l.path == t.path));
            t.draft = i.map(|i| left.remove(i).id);
        }
        // lo stesso file in due schede è lecito: la seconda diventa un'altra vista
        w.keep(|t| tabs || t.draft.is_some());
        seen.extend(w.tabs.iter().map(|t| t.path.clone()));
    }
    if s.windows.is_empty() { s.windows.push(Win::default()) }
    let main = &mut s.windows[0];
    for l in left {
        if seen.insert(l.path.clone()) { main.tabs.push(Tab { path: l.path, draft: Some(l.id), fit: 1, ..Tab::default() }) }
    }
    if !tabs && !main.tabs.is_empty() && main.active.is_none() { main.active = Some(0) }
    // una finestra vuota in più non serve; la prima resta, per la sua posizione
    let mut first = true;
    s.windows.retain(|w| std::mem::take(&mut first) || !w.tabs.is_empty());
    s.windows
}

pub fn start(mut request: Request, cx: &mut App) {
    let before = Session::load();
    let (starts, closed, space) = (before.starts, before.closed.clone(), before.space.clone());
    cx.global_mut::<Engine>().session.closed = closed.clone();
    let mut wins = if recover::ours() { plan(before, recover::list(), settings(cx).resume) } else { vec![Win::default()] };
    // il file chiesto era già fra le schede: si riprende quella, con le sue modifiche
    let mut at = 0;
    for (i, w) in wins.iter_mut().enumerate() {
        if let Some(k) = w.tabs.iter().position(|t| request.files.contains(&t.path)) {
            (w.active, at) = (Some(k), i);
            if request.action.is_none() { let p = w.tabs[k].path.clone(); request.files.retain(|f| *f != p) }
        }
    }
    let trouble = starts >= TROUBLE && wins.iter().any(|w| !w.tabs.is_empty());
    if recover::ours() {
        // prima di riaprire: se si blocca adesso, al prossimo avvio lo si sa
        let s = Session { starts: starts + 1, windows: wins.clone(), closed: closed.clone(), space: space.clone() };
        store::queue(move || if let Err(e) = s.save() { log::warn!("sessione: {e:#}") });
        cx.global_mut::<Engine>().session = Session { starts: starts + 1, windows: Vec::new(), closed, space };
    }
    if trouble {
        cx.global_mut::<Engine>().frozen = true;
        return open_window(First::Trouble(wins, request), cx);
    }
    // quella con il file chiesto per ultima: resta davanti
    let last = wins.remove(at);
    for w in wins { open_window(First::Back(w, Request::default()), cx) }
    open_window(First::Back(last, request), cx);
}

/// Il giro di ogni secondo.
pub fn watch(cx: &mut App) {
    cx.spawn(async move |cx| {
        let born = Instant::now();
        let mut n = 0u32;
        let mut screens = crate::windows::Screens::default();
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            n += 1;
            cx.update(|cx| {
                keep(cx);
                if n.is_multiple_of(5) { for (_, w) in live(cx) { w.update(cx, |w, cx| w.economise(cx)) } }
                if n.is_multiple_of(2) { remember(born.elapsed() > SETTLED, cx) }
            });
            let hwnds: Vec<isize> = cx.update(|cx| live(cx).iter().map(|w| w.1.read(cx).hwnd).collect());
            // fuori da ogni aggiornamento: spostare una finestra le manda messaggi
            let places: Vec<_> = hwnds.into_iter().filter_map(|h| Some((h, turbopdf_win::system::place(h)?))).collect();
            for (h, to) in screens.check(turbopdf_win::system::monitors().iter().map(|m| m.area).collect(), &places) {
                match to { Some(r) => turbopdf_win::system::set_place(h, r), None => turbopdf_win::system::rescue(h) }
            }
        }
    }).detach();
}

pub fn live(cx: &App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    cx.global::<Engine>().windows.iter().filter_map(|(h, w)| Some((*h, w.upgrade()?))).collect()
}

/// Aggiorna le copie di recupero vecchie e toglie quelle che non servono più.
fn keep(cx: &mut App) {
    for (h, w) in live(cx) {
        for d in w.read(cx).docs.clone() {
            let (modified, due, exists) = { let d = d.read(cx); (d.modified && d.leads(), d.draft.due(d.changes), d.draft.on_disk()) };
            if modified && due {
                let r = d.update(cx, |d, cx| d.keep_draft(cx));
                let name = d.read(cx).name();
                cx.spawn(async move |cx| if let Ok(Err(e)) = r.await {
                    cx.update(|cx| {
                        // una volta sola: la prossima copia riprova da sé
                        if std::mem::replace(&mut cx.global_mut::<Engine>().draft_failed, true) { return }
                        let _ = h.update(cx, |_, window, cx| window.push_notification(Notification::warning(format!("{name}: {e:#}. {}", t("Salva appena puoi.", "Save as soon as you can."))).title(t("La copia di sicurezza non si scrive", "The safety copy cannot be written")), cx));
                    })
                }).detach();
            } else if !modified && exists && !d.read(cx).draft.busy && d.read(cx).busy == 0 && !d.read(cx).coming {
                d.update(cx, |d, _| d.draft.forget());
            }
        }
    }
}

/// Finestre e schede com'è adesso.
pub fn capture(cx: &mut App) -> Vec<Win> {
    live(cx).into_iter().filter_map(|(h, w)| h.update(cx, |_, window, cx| w.update(cx, |w, cx| w.portrait(window, cx))).ok()).collect()
}

fn remember(settled: bool, cx: &mut App) {
    if !recover::ours() || cx.global::<Engine>().frozen { return }
    let windows = capture(cx);
    if windows.is_empty() { return }
    let e = cx.global_mut::<Engine>();
    let now = Session { starts: if settled { 0 } else { e.session.starts }, windows, closed: e.session.closed.clone(), space: e.session.space.clone() };
    // anche le chiusure cambiano la sessione, senza passare di qui: si confronta con ciò che è scritto
    if now != e.written { (e.session, e.written) = (now.clone(), now.clone()); put(now) }
}
fn put(s: Session) {
    store::queue(move || if let Err(e) = s.save() { log::warn!("sessione: {e:#}") });
}

/// L'ultima finestra si chiude: ciò che contiene è ciò che si ritroverà. Le altre, chiuse prima, stanno fra le chiuse di recente.
pub fn farewell(me: AnyWindowHandle, mine: Win, cx: &mut App) {
    if live(cx).iter().any(|w| w.0 != me) { return note_closed(&mut cx.global_mut::<Engine>().session.closed, Closed { whole: true, at: 0, win: mine }) }
    last(vec![mine], cx);
}
/// L'ultima scrittura della sessione: dopo, nulla la tocca più.
fn last(windows: Vec<Win>, cx: &mut App) {
    if !recover::ours() || windows.is_empty() { return }
    let e = cx.global_mut::<Engine>();
    if std::mem::replace(&mut e.frozen, true) { return }
    put(Session { starts: 0, windows, closed: e.session.closed.clone(), space: e.session.space.clone() });
}
/// Tutte le finestre insieme, già salvate o messe al sicuro. Va chiamata quando nessuna è in uso, o mancherebbe dalla fotografia.
pub fn goodbye(cx: &mut App) {
    crate::spaces::keep_current(cx);
    for (_, w) in live(cx) { w.update(cx, |w, cx| { w.running.iter().for_each(|r| r.job.cancel()); for d in w.docs.clone() { w.remember_place(&d, cx) } }) }
    let windows = capture(cx);
    last(windows, cx);
    cx.quit();
}

/// Windows si sta spegnendo: pochi secondi, e poi il programma viene fermato. Si aspetta apposta, qui l'interfaccia non serve più.
pub fn emergency(cx: &mut App) {
    let end = Instant::now() + Duration::from_secs(4);
    let mut wait = Vec::new();
    for (_, w) in live(cx) {
        w.update(cx, |w, cx| w.commit_field(cx));
        for d in w.read(cx).docs.clone() {
            let d = d.read(cx);
            if (d.modified || d.busy > 0) && d.leads() && !d.draft.current(d.changes) { wait.push(d.write_draft()) }
        }
    }
    for mut r in wait {
        while Instant::now() < end && matches!(r.try_recv(), Ok(None)) { std::thread::sleep(Duration::from_millis(5)) }
    }
    let windows = capture(cx);
    last(windows, cx);
    store::flush(end.saturating_duration_since(Instant::now()).max(Duration::from_millis(300)));
}

/// Dopo più avvii interrotti: forse è uno di questi documenti a bloccare il programma.
pub fn ask(wins: Vec<Win>, request: Request, window: &mut Window, cx: &mut App) {
    let names = wins.iter().flat_map(|w| &w.tabs).map(|t| format!("{}{}", t.path.file_name().unwrap_or_default().to_string_lossy(), if t.draft.is_some() { crate::i18n::t(" (modifiche non salvate)", " (unsaved changes)") } else { "" })).collect::<Vec<_>>().join("\n");
    form::show(t("Riaprire i documenti?", "Reopen the documents?"), t("Continua", "Continue"), vec![
        info(t("Gli ultimi avvii si sono interrotti. Potrebbe dipendere da uno di questi documenti:", "The last starts were cut short. One of these documents may be the cause:")), info(names),
        choice("", &[t("Riapri tutto", "Reopen everything"), t("Riapri solo quelli con modifiche non salvate", "Reopen only those with unsaved changes"), t("Non riaprire nulla: le copie restano da parte", "Reopen nothing: the copies are kept")], 0),
    ], window, cx, move |v, window, cx| {
        let mut wins = wins.clone();
        let keep = v.index(2);
        let me = window.window_handle();
        for w in &mut wins { w.keep(|t| keep == 0 || keep == 1 && t.draft.is_some()) }
        wins.retain(|w| !w.tabs.is_empty());
        let ws = live(cx).into_iter().find(|w| w.0 == me).map(|w| w.1);
        let request = Request { files: request.files.clone(), action: request.action.clone() };
        cx.global_mut::<Engine>().frozen = false;
        let first = (!wins.is_empty()).then(|| wins.remove(0)).unwrap_or_default();
        if let Some(ws) = ws { ws.update(cx, |w, cx| w.back(first, request, window, cx)) }
        cx.defer(move |cx| for w in wins { open_window(First::Back(w, Request::default()), cx) });
        Ok(())
    });
}

/// Posizione salvata, se la barra del titolo cade ancora su uno schermo collegato.
pub fn placed(w: &Win, cx: &App) -> Option<WindowBounds> {
    let [x, y, wide, high] = w.bounds;
    if !(x.is_finite() && y.is_finite() && wide >= 200.0 && high >= 150.0) { return None }
    let b = Bounds::new(point(px(x), px(y)), size(px(wide), px(high)));
    let seen = cx.displays().iter().any(|d| {
        let s = d.bounds().intersect(&Bounds::new(b.origin, size(b.size.width, px(40.))));
        s.size.width >= px(120.) && s.size.height >= px(20.)
    });
    seen.then_some(if w.maximized { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) })
}
pub fn bounds_of(window: &Window) -> ([f32; 4], bool) {
    let (b, max) = match window.window_bounds() {
        WindowBounds::Windowed(b) | WindowBounds::Fullscreen(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
    };
    ([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into()], max)
}
pub fn mode(i: usize) -> Mode {
    Mode::ALL.get(i).copied().unwrap_or(Mode::Read)
}
/// Un difetto lascia una traccia da leggere: il programma non ha una console.
pub fn note_panics() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        let file = turbopdf_core::settings::Settings::dir().join("errori.txt");
        if std::fs::metadata(&file).is_ok_and(|m| m.len() > 200_000) { let _ = std::fs::rename(&file, file.with_extension("prima.txt")); }
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let line = format!("{when} {} {}\n", env!("CARGO_PKG_VERSION"), i.to_string().replace('\n', " | "));
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        old(i);
    }));
}

#[cfg(test)]
mod tests {
    use super::{Lost, Session, Tab, Win, plan};
    fn tab(p: &str, d: Option<&str>) -> Tab { Tab { path: p.into(), draft: d.map(Into::into), ..Tab::default() } }
    fn lost(p: &str, id: &str) -> Lost { Lost { path: p.into(), id: id.into(), ..Lost::default() } }
    fn names(w: &Win) -> Vec<(String, Option<&str>)> { w.tabs.iter().map(|t| (t.path.display().to_string(), t.draft.as_deref())).collect() }

    #[test]
    fn windows_and_unsaved_work_come_back() {
        let s = Session { starts: 0, closed: vec![], space: None, windows: vec![
            Win { active: Some(1), tabs: vec![tab("a", None), tab("b", Some("1")), tab("c", Some("sparita"))], ..Win::default() },
            Win { tabs: vec![tab("d", None)], ..Win::default() },
        ] };
        // «d» è stata modificata dopo l'ultima fotografia delle finestre, «e» non c'era proprio
        let drafts = || vec![lost("b", "1"), lost("d", "2"), lost("e", "3")];
        let w = plan(s.clone(), drafts(), true);
        assert_eq!(names(&w[0]), [("a".into(), None), ("b".into(), Some("1")), ("c".into(), None), ("e".into(), Some("3"))]);
        assert_eq!((names(&w[1]), w[0].active), (vec![("d".into(), Some("2"))], Some(1)));
        // senza riapertura delle schede torna solo ciò che si perderebbe
        let w = plan(s, drafts(), false);
        assert_eq!(names(&w[0]), [("b".into(), Some("1")), ("e".into(), Some("3"))]);
        assert_eq!((w.len(), w[0].active), (2, Some(0)));
        assert_eq!(plan(Session::default(), vec![], true).len(), 1);
    }
}
