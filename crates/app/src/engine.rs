//! Risorse comuni a tutte le schede e thread di modifica di ogni documento.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use anyhow::{Context as _, Result};
use futures::channel::oneshot;
use gpui_kit::{AnyWindowHandle, App, Global, WeakEntity};
use turbopdf_core::settings::Settings;
use turbopdf_cos::annot::{self, Info};
use turbopdf_cos::extras::{self, Attachment, Layer, Properties};
use turbopdf_cos::field::Field;
use turbopdf_cos::{Editor, ObjectId, PageRef, SaveKind};
use turbopdf_render::Pool;

pub struct Engine {
    pub pool: Arc<Pool>,
    pub settings: Settings,
    /// Le finestre aperte, per dividersi schede, aspetto e richieste.
    pub windows: Vec<(AnyWindowHandle, WeakEntity<crate::workspace::Workspace>)>,
    /// Finestre e schede com'erano all'ultima scrittura.
    pub session: turbopdf_core::session::Session,
    pub written: turbopdf_core::session::Session,
    /// La sessione è già quella definitiva: non va più toccata.
    pub frozen: bool,
    /// L'utente sa già che le copie di recupero non si scrivono.
    pub draft_failed: bool,
}
impl Global for Engine {}

pub fn pool(cx: &App) -> Arc<Pool> {
    cx.global::<Engine>().pool.clone()
}
pub fn settings(cx: &App) -> &Settings {
    &cx.global::<Engine>().settings
}
/// Cambia le preferenze e le salva fuori dal thread dell'interfaccia.
pub fn update_settings(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let s = {
        let e = cx.global_mut::<Engine>();
        let before = e.settings.private;
        f(&mut e.settings);
        if e.settings.private != before {
            turbopdf_core::session::PRIVATE.store(e.settings.private, std::sync::atomic::Ordering::Relaxed);
            if e.settings.private { e.settings.recent.clear() }
            // la sessione già scritta contiene i documenti: si riscrive al prossimo giro
            e.written = Default::default();
        }
        e.settings.clone()
    };
    turbopdf_core::store::queue(move || if let Err(e) = s.save() { log::warn!("preferenze non salvate: {e:#}") });
}

/// Stato del documento dopo un'operazione: tutto ciò che la vista deve sapere.
#[derive(Clone)]
pub struct Snapshot {
    /// Cresce a ogni operazione: due viste dello stesso documento si confrontano così.
    pub seq: u64,
    pub layout: Vec<PageRef>,
    /// Pagine cambiate dall'ultima volta, in un solo PDF nell'ordine dato.
    pub changed: Option<(Vec<(ObjectId, u64)>, Arc<Vec<u8>>)>,
    pub modified: bool,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub comments: Vec<(u32, Info)>,
    pub signed: bool,
    /// Salvare significa riscrivere il file: una firma esistente si perde.
    pub rewrites: bool,
    pub fields: Vec<Field>,
    pub locked: bool,
    pub password: Option<String>,
    pub outline: Vec<Mark>,
    pub attachments: Vec<Attachment>,
    pub layers: Vec<Layer>,
    pub properties: Properties,
}

/// Voce dell'indice, letta dal motore o dal documento in modifica.
#[derive(Clone, Debug)]
pub struct Mark {
    pub title: String,
    pub level: u16,
    pub page: Option<u32>,
    pub y: Option<f32>,
}

pub type Recovered = (crate::recover::Lost, Arc<Vec<u8>>);
type Work = Box<dyn FnOnce(&mut Slot) + Send>;

pub struct Slot {
    editor: Option<Editor>,
    path: PathBuf,
    password: Option<String>,
    /// Copia di recupero da cui ripartire, al posto del file.
    from: Option<Recovered>,
    sent: HashMap<ObjectId, u64>,
    seq: u64,
}

impl Slot {
    fn editor(&mut self) -> Result<&mut Editor> {
        if self.editor.is_none() {
            self.editor = Some(match &self.from {
                Some((l, b)) => Editor::resume(b.to_vec(), self.password.as_deref(), &l.path, l.stamp(), l.whole)?,
                None => Editor::open(&self.path, self.password.as_deref())?,
            });
            self.from = None;
        }
        Ok(self.editor.as_mut().unwrap())
    }
    fn snapshot(&mut self) -> Result<Snapshot> {
        let e = self.editor.as_ref().context("documento chiuso")?;
        let layout = e.layout();
        let new: Vec<(ObjectId, u64)> = layout.iter().filter(|p| p.original.is_none() && self.sent.get(&p.id) != Some(&p.rev)).map(|p| (p.id, p.rev)).collect();
        let changed = if new.is_empty() {
            None
        } else {
            let ids: Vec<_> = new.iter().map(|n| n.0).collect();
            let mut b = Vec::new();
            turbopdf_cos::editor::extract(e.doc(), &ids)?.save_to(&mut b)?;
            self.sent.extend(new.iter().copied());
            Some((new, Arc::new(b)))
        };
        Ok(Snapshot {
            seq: self.seq,
            changed,
            modified: e.is_modified(),
            undo: e.undo_label().map(Into::into),
            redo: e.redo_label().map(Into::into),
            comments: layout.iter().enumerate().flat_map(|(i, p)| annot::list(e.doc(), p.id).into_iter().map(move |a| (i as u32, a))).collect(),
            signed: e.is_signed(),
            rewrites: e.save_kind() == SaveKind::Rewrite,
            fields: e.fields(),
            password: e.password().map(Into::into),
            locked: e.doc().encryption_state.is_some(),
            outline: extras::outline(e.doc()).into_iter().map(|b| Mark { title: b.title, level: b.level, page: b.page, y: b.y }).collect(),
            attachments: extras::attachments(e.doc()),
            layers: extras::layers(e.doc()),
            properties: extras::properties(e.doc()),
            layout,
        })
    }
}

/// Le modifiche di un documento avvengono in ordine, su un thread suo.
#[derive(Clone)]
pub struct EditThread(mpsc::Sender<Work>);

impl EditThread {
    /// Il documento si carica alla prima richiesta: chi legge soltanto non paga la memoria.
    pub fn new(path: PathBuf, password: Option<String>, from: Option<Recovered>) -> Self {
        let (tx, rx) = mpsc::channel::<Work>();
        std::thread::Builder::new()
            .name("modifica".into())
            .spawn(move || {
                let mut slot = Slot { editor: None, path, password, from, sent: HashMap::new(), seq: 0 };
                while let Ok(w) = rx.recv() {
                    // un difetto fa fallire l'operazione, non il documento
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w(&mut slot)));
                }
            })
            .expect("thread di modifica");
        Self(tx)
    }
    pub fn run<T: Send + 'static>(&self, f: impl FnOnce(&mut Editor) -> Result<T> + Send + 'static) -> oneshot::Receiver<Result<(T, Snapshot)>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.send(Box::new(move |s| {
            let r = s.editor().and_then(f).and_then(|t| { s.seq += 1; Ok((t, s.snapshot()?)) });
            let _ = tx.send(r);
        }));
        rx
    }
    /// Di una scheda che dorme: nessun thread, nessuna memoria.
    pub fn none() -> Self {
        Self(mpsc::channel().0)
    }
    /// Lo stato intero, per una seconda vista. Niente, se nessuno ha ancora chiesto di modificare.
    pub fn whole(&self) -> oneshot::Receiver<Result<Option<Snapshot>>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.send(Box::new(move |s| {
            let r = if s.editor.is_none() { Ok(None) } else { s.sent.clear(); s.snapshot().map(Some) };
            let _ = tx.send(r);
        }));
        rx
    }
    /// Legge soltanto: la vista non cambia.
    pub fn look<T: Send + 'static>(&self, f: impl FnOnce(&Editor) -> Result<T> + Send + 'static) -> oneshot::Receiver<Result<T>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.send(Box::new(move |s| { let _ = tx.send(s.editor().and_then(|e| f(e))); }));
        rx
    }
}
