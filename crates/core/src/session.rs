//! Finestre e schede aperte, per ritrovarle al prossimo avvio. Un file a parte dalle preferenze: cambia di continuo.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Rect;
use crate::board::Form;
use crate::settings::Settings;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// Avvii cominciati e non ancora arrivati a buon fine.
    pub starts: u32,
    pub windows: Vec<Win>,
    /// Chiuse di recente, l'ultima in fondo.
    pub closed: Vec<Closed>,
    /// L'ambiente di lavoro in uso.
    pub space: Option<String>,
}

/// Una scheda, o una finestra intera, che si può riaprire.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Closed {
    pub whole: bool,
    /// Posto che la scheda aveva.
    pub at: usize,
    pub win: Win,
}

/// Da due a quattro schede in vista insieme.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub tabs: Vec<usize>,
    pub form: Form,
    pub sizes: Vec<f32>,
    /// Scorrono insieme.
    pub scroll: bool,
    /// Si ingrandiscono insieme.
    pub zoom: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Win {
    /// Sinistra, alto, larghezza, altezza.
    pub bounds: [f32; 4],
    pub maximized: bool,
    /// Nessuna: si stava guardando la Home.
    pub active: Option<usize>,
    pub mode: usize,
    pub tabs: Vec<Tab>,
    pub board: Option<Board>,
    /// Pannelli e barre di questa finestra. Niente: quelli delle preferenze.
    pub layout: Option<crate::settings::Layout>,
    pub on_top: bool,
    /// Finestra flottante, ridotta all'essenziale.
    pub compact: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub path: PathBuf,
    pub scroll: (f32, f32),
    pub zoom: f32,
    /// 0 libero, 1 larghezza, 2 pagina intera.
    pub fit: usize,
    pub turn: u8,
    pub two_up: bool,
    pub night: bool,
    /// Aree segnate per la censura e non ancora applicate.
    pub marks: Vec<(usize, Rect)>,
    /// Copia di recupero con le modifiche non salvate.
    pub draft: Option<String>,
    /// Bloccata: sta all'inizio e le chiusure di gruppo la risparmiano.
    pub pinned: bool,
    /// Nome dato dall'utente. Il file non cambia.
    pub title: Option<String>,
    /// Lascia il posto alla prossima che si apre allo stesso modo.
    pub temp: bool,
}

impl Win {
    /// Tiene solo alcune schede. Quella davanti e la tavola seguono le schede, non i numeri.
    pub fn keep(&mut self, mut f: impl FnMut(&Tab) -> bool) {
        let mut now = Vec::new();
        let mut n = 0;
        self.tabs.retain(|t| { let k = f(t); now.push(k.then_some(n)); n += k as usize; k });
        let at = |i: usize| now.get(i).copied().flatten();
        self.active = self.active.and_then(at);
        self.board = self.board.take().and_then(|b| {
            let tabs: Vec<usize> = b.tabs.iter().filter_map(|i| at(*i)).collect();
            (tabs.len() > 1).then(|| Board { sizes: if tabs.len() == b.tabs.len() { b.sizes.clone() } else { Vec::new() }, tabs, ..b })
        });
    }
}

/// Quante chiusure si ricordano.
pub const CLOSED: usize = 25;
pub fn note_closed(list: &mut Vec<Closed>, c: Closed) {
    if c.win.tabs.is_empty() { return }
    // riaprire due volte lo stesso file non serve: vale l'ultima chiusura
    if !c.whole { list.retain(|x| x.whole || x.win.tabs[0].path != c.win.tabs[0].path) }
    list.push(c);
    let n = list.len().saturating_sub(CLOSED);
    list.drain(..n);
}

/// Posto ammesso per una scheda: le bloccate stanno tutte prima delle altre. `pins` sono le schede senza quella che si sposta.
pub fn slot(pins: &[bool], pinned: bool, wanted: usize) -> usize {
    let edge = pins.iter().take_while(|p| **p).count();
    if pinned { wanted.min(edge) } else { wanted.clamp(edge, pins.len()) }
}

/// Nomi da mostrare: a file omonimi si aggiunge la prima cartella che li distingue.
pub fn labels(paths: &[&std::path::Path]) -> Vec<String> {
    let parts = |p: &std::path::Path| p.components().rev().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let all: Vec<_> = paths.iter().map(|p| parts(p)).collect();
    all.iter().enumerate().map(|(i, me)| {
        let name = me.first().cloned().unwrap_or_default();
        let twins: Vec<_> = all.iter().enumerate().filter(|(j, o)| *j != i && o.first().is_some_and(|n| n.to_lowercase() == name.to_lowercase())).map(|x| x.1).collect();
        if twins.is_empty() { return name }
        let k = (1..me.len()).find(|k| twins.iter().all(|t| t.get(*k) != me.get(*k))).or((1..me.len()).find(|k| twins.iter().any(|t| t.get(*k) != me.get(*k))));
        k.map_or(name.clone(), |k| format!("{name} ({})", me[k].trim_end_matches(['\\', '/'])))
    }).collect()
}

/// L'utente non vuole tracce dei documenti: nel file restano finestre e lavoro non salvato.
pub static PRIVATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Session {
    fn discreet(&self) -> Self {
        let mut s = self.clone();
        s.closed.clear();
        for w in &mut s.windows { w.keep(|t| t.draft.is_some()) }
        s
    }
    fn file() -> PathBuf {
        Settings::dir().join("session.json")
    }
    pub fn load() -> Self {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(Settings::dir())?;
        crate::store::write(&Self::file(), &if PRIVATE.load(std::sync::atomic::Ordering::Relaxed) { serde_json::to_vec(&self.discreet())? } else { serde_json::to_vec(self)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(n: &[&str]) -> Win { Win { tabs: n.iter().map(|p| Tab { path: p.into(), ..Tab::default() }).collect(), ..Win::default() } }

    #[test]
    fn front_tab_and_pair_follow_the_tabs_that_stay() {
        let mut w = Win { active: Some(2), board: Some(Board { tabs: vec![3, 1], sizes: vec![0.4, 0.6], ..Board::default() }), ..win(&["a", "b", "c", "d"]) };
        w.keep(|t| t.path != std::path::Path::new("a"));
        assert_eq!((w.active, w.board.clone().map(|p| (p.tabs, p.sizes))), (Some(1), Some((vec![2, 0], vec![0.4, 0.6]))));
        w.keep(|t| t.path != std::path::Path::new("b"));
        assert_eq!((w.active, w.board.clone(), w.tabs.len()), (Some(0), None, 2));
        w.keep(|_| false);
        assert_eq!(w.active, None);
    }
    #[test]
    fn private_sessions_keep_only_unsaved_work() {
        let mut w = win(&["a", "b"]);
        w.tabs[1].draft = Some("x".into());
        let s = Session { closed: vec![Closed { whole: false, at: 0, win: win(&["c"]) }], windows: vec![w], ..Session::default() }.discreet();
        assert_eq!((s.closed.len(), s.windows[0].tabs.iter().map(|t| t.path.to_str().unwrap()).collect::<Vec<_>>()), (0, vec!["b"]));
    }
    #[test]
    fn pinned_tabs_stay_first() {
        assert_eq!(slot(&[true, true, false], false, 0), 2);
        assert_eq!(slot(&[true, true, false], false, 9), 3);
        assert_eq!(slot(&[true, true, false], true, 3), 2);
        assert_eq!(slot(&[true, true, false], true, 1), 1);
        assert_eq!(slot(&[], true, 5), 0);
    }
    #[test]
    fn closed_tabs_do_not_repeat_and_do_not_grow_forever() {
        let mut l = Vec::new();
        let one = |p: &str, at| Closed { whole: false, at, win: win(&[p]) };
        note_closed(&mut l, one("a", 0));
        note_closed(&mut l, Closed { whole: true, at: 0, win: win(&["a", "b"]) });
        note_closed(&mut l, one("a", 4));
        note_closed(&mut l, Closed::default());
        assert_eq!(l.iter().map(|c| (c.whole, c.at)).collect::<Vec<_>>(), [(true, 0), (false, 4)]);
        for i in 0..60 { note_closed(&mut l, one(&i.to_string(), 0)) }
        assert_eq!((l.len(), l.last().unwrap().win.tabs[0].path.to_str()), (CLOSED, Some("59")));
    }
    #[test]
    fn files_with_the_same_name_show_their_folder() {
        let p = |l: &[&str]| labels(&l.iter().map(std::path::Path::new).collect::<Vec<_>>());
        assert_eq!(p(&["C:/x/uno.pdf", "C:/x/due.pdf"]), ["uno.pdf", "due.pdf"]);
        assert_eq!(p(&["C:/x/a.pdf", "C:/y/A.pdf"]), ["a.pdf (x)", "A.pdf (y)"]);
        assert_eq!(p(&["C:/x/k/a.pdf", "C:/y/k/a.pdf"]), ["a.pdf (x)", "a.pdf (y)"]);
    }
    #[test]
    fn an_older_session_file_still_opens() {
        let s: Session = serde_json::from_str(r#"{"starts":0,"windows":[{"active":0,"tabs":[{"path":"a.pdf"}]}]}"#).unwrap();
        assert!(s.closed.is_empty() && s.windows[0].board.is_none() && !s.windows[0].tabs[0].pinned);
    }
}
