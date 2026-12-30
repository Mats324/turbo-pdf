//! Copie di recupero dei documenti modificati e non ancora salvati. Stanno nella cartella delle preferenze:
//! nascono poco dopo ogni modifica, spariscono quando il lavoro è salvato o scartato.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use turbopdf_core::store;

/// Ciò che serve per riprendere: da quale file veniva la copia e com'era quel file.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Lost {
    pub path: PathBuf,
    pub len: u64,
    /// Secondi e nanosecondi dell'ultima modifica.
    pub time: (u64, u32),
    /// La copia è riscritta per intero, non aggiunta in coda.
    pub whole: bool,
    #[serde(skip)]
    pub id: String,
}
impl Lost {
    pub fn stamp(&self) -> (u64, SystemTime) {
        (self.len, UNIX_EPOCH + Duration::new(self.time.0, self.time.1))
    }
    pub fn bytes(&self) -> Result<Vec<u8>> {
        std::fs::read(dir().join(format!("{}.pdf", self.id))).context("la copia di recupero non c'è più")
    }
}

/// La copia di un documento aperto.
pub struct Draft {
    pub id: String,
    /// Cresce quando la copia non serve più: quelle ancora in viaggio non devono ricomparire.
    epoch: Arc<AtomicU64>,
    /// Una copia è su disco e corrisponde a queste modifiche.
    kept: Option<u64>,
    exists: Arc<AtomicBool>,
    pub busy: bool,
    last: Option<Instant>,
    cost: Duration,
}
impl Draft {
    pub fn new(from: Option<&Lost>) -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let id = from.map(|l| l.id.clone()).unwrap_or_else(|| format!("{:x}-{:x}-{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis()), std::process::id(), N.fetch_add(1, SeqCst)));
        Self { id, epoch: Default::default(), kept: None, exists: Arc::new(AtomicBool::new(from.is_some())), busy: false, last: None, cost: Duration::ZERO }
    }
    pub fn on_disk(&self) -> bool {
        self.exists.load(SeqCst)
    }
    /// È ora di una copia? Quelle lente si fanno più di rado, così non occupano mai più di un decimo del tempo.
    pub fn due(&self, changes: u64) -> bool {
        !self.busy && self.kept != Some(changes) && self.last.is_none_or(|t| t.elapsed() > self.cost * 10)
    }
    pub fn current(&self, changes: u64) -> bool {
        self.kept == Some(changes)
    }
    /// Prepara la scrittura: la si chiama sul thread di modifica e risponde quando la copia è su disco.
    pub fn ticket(&self) -> Ticket {
        Ticket { id: self.id.clone(), epoch: self.epoch.clone(), at: self.epoch.load(SeqCst), exists: self.exists.clone() }
    }
    pub fn done(&mut self, changes: u64, cost: Duration, ok: bool) {
        (self.busy, self.last, self.cost) = (false, Some(Instant::now()), if ok { cost } else { cost.max(Duration::from_secs(2)) });
        if ok { self.kept = Some(changes) }
    }
    pub fn forget(&mut self) {
        self.kept = None;
        self.epoch.fetch_add(1, SeqCst);
        let (id, exists) = (self.id.clone(), self.exists.clone());
        store::queue(move || { remove(&id); exists.store(false, SeqCst) });
    }
}

pub struct Ticket {
    id: String,
    epoch: Arc<AtomicU64>,
    at: u64,
    exists: Arc<AtomicBool>,
}
impl Ticket {
    /// Chiamata sul thread di modifica: aspetta il disco, non l'interfaccia.
    pub fn keep(self, path: &Path, stamp: (u64, SystemTime), bytes: Vec<u8>, whole: bool) -> Result<()> {
        let t = stamp.1.duration_since(UNIX_EPOCH).unwrap_or_default();
        let l = Lost { path: path.into(), len: stamp.0, time: (t.as_secs(), t.subsec_nanos()), whole, id: self.id.clone() };
        let (tx, rx) = std::sync::mpsc::channel();
        store::queue(move || {
            if self.epoch.load(SeqCst) != self.at { let _ = tx.send(Ok(())); return }
            let r = (|| {
                let d = dir();
                std::fs::create_dir_all(&d)?;
                // prima la copia: una descrizione senza copia si ignora, una copia senza descrizione si perderebbe
                store::write(&d.join(format!("{}.pdf", l.id)), &bytes)?;
                store::write(&d.join(format!("{}.json", l.id)), &serde_json::to_vec(&l)?)
            })();
            if r.is_ok() { self.exists.store(true, SeqCst) }
            let _ = tx.send(r);
        });
        rx.recv().context("scritture ferme")?
    }
}

fn dir() -> PathBuf {
    turbopdf_core::settings::Settings::dir().join("recupero")
}
/// Cartella dei risultati provvisori, come un confronto non ancora salvato. Dopo una settimana si buttano.
pub fn scratch() -> std::io::Result<PathBuf> {
    let d = std::env::temp_dir().join("turboPDF");
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
fn sweep() {
    let old = |m: std::fs::Metadata| m.is_file() && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() > 7 * 86_400);
    for f in scratch().and_then(std::fs::read_dir).into_iter().flatten().flatten() { if f.metadata().is_ok_and(old) { let _ = std::fs::remove_file(f.path()); } }
}
fn remove(id: &str) {
    let d = dir();
    for e in ["json", "pdf"] { let _ = std::fs::remove_file(d.join(format!("{id}.{e}"))); }
}

/// Una sola copia del programma per volta riprende il lavoro di prima e lo tiene aggiornato. Un'altra può esserci,
/// per esempio in un collegamento da desktop remoto: lavora, ma non tocca le finestre e le copie della prima.
pub fn claim() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let _ = std::fs::create_dir_all(dir());
    if let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).share_mode(0).open(dir().join("in-uso")) {
        OURS.store(true, SeqCst);
        std::thread::spawn(sweep);
        // resta aperto finché il programma vive
        std::mem::forget(f);
    }
}
static OURS: AtomicBool = AtomicBool::new(false);
pub fn ours() -> bool {
    OURS.load(SeqCst)
}

pub fn list() -> Vec<Lost> {
    if !ours() { return Vec::new() }
    let Ok(r) = std::fs::read_dir(dir()) else { return Vec::new() };
    let mut l: Vec<Lost> = r.filter_map(|f| {
        let f = f.ok()?.path();
        if f.extension()? != "json" { return None }
        let mut l: Lost = serde_json::from_slice(&std::fs::read(&f).ok()?).ok()?;
        l.id = f.file_stem()?.to_string_lossy().into_owned();
        f.with_extension("pdf").is_file().then_some(l)
    }).collect();
    l.sort_by(|a, b| a.id.cmp(&b.id));
    l
}
/// Una copia che non si apre si mette da parte: non si perde, e non si ripresenta a ogni avvio.
pub fn set_aside(id: &str) {
    let to = dir().join("illeggibili");
    let _ = std::fs::create_dir_all(&to);
    for e in ["json", "pdf"] { let _ = std::fs::rename(dir().join(format!("{id}.{e}")), to.join(format!("{id}.{e}"))); }
}
