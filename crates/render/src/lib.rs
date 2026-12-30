//! Pool di worker: code con priorità, riavvio dopo una caduta, documenti aperti dove servono.
use std::collections::{HashMap, HashSet};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use anyhow::{Context, Result, bail};
use turbopdf_core::{Link, Outline, PageObjects, PageText};
use turbopdf_ipc::{Failure, Reply, Request, SHM_BYTES, Shm, receive, send};
pub use turbopdf_ipc::{MAX_PIXELS, Source, TILE, Tile, private_bytes};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::TerminateProcess;

/// Oltre questo tempo una richiesta è una trappola, o una pagina che nessuno aspetterebbe.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

pub type DocId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub doc: DocId,
    pub tile: Tile,
}

pub struct Pixels {
    pub key: Key,
    pub bgra: Vec<u8>,
}

/// Più basso viene prima.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Visible,
    Interactive,
    Near,
    Background,
}

type Answer = Box<dyn FnOnce(Result<Reply>) + Send>;
type TileSink = Arc<dyn Fn(Result<Pixels, Key>) + Send + Sync>;

struct Task {
    pri: Priority,
    seq: u64,
    doc: DocId,
    request: Request,
    answer: Answer,
    tries: u8,
}

struct DocInfo {
    source: Source,
    password: Option<String>,
}

#[derive(Default)]
struct Queue {
    tasks: Vec<Task>,
    /// Tasselli chiesti da ogni vista: ogni nuova richiesta sostituisce la precedente.
    wanted: HashMap<u64, (Vec<(Priority, Key)>, Option<TileSink>)>,
    running: HashSet<Key>,
    docs: HashMap<DocId, Arc<DocInfo>>,
    failed: HashMap<Key, u8>,
    pids: HashMap<usize, u32>,
    /// Richieste in corso: da quando, processo che le serve, e se è stato fermato perché troppo lento.
    since: HashMap<usize, (std::time::Instant, isize, bool)>,
    /// Pagine che hanno bloccato un motore: non si riprovano.
    stuck: HashSet<(DocId, u32)>,
}

struct Shared {
    q: Mutex<Queue>,
    wake: Condvar,
    stop: AtomicBool,
    restarts: AtomicU32,
    seq: AtomicU64,
    cfg: Config,
    job: isize,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub worker: PathBuf,
    pub pdfium: PathBuf,
    pub workers: usize,
}

impl Config {
    /// Cerca worker e PDFium accanto all'eseguibile, poi nella cartella del progetto.
    pub fn find() -> Result<Self> {
        let exe = std::env::current_exe()?;
        let dir = exe.parent().context("cartella")?;
        let near = |n: &str| [dir.join(n), dir.join("..").join(n)].into_iter().find(|p| p.exists());
        let pdfium = std::env::var_os("TURBOPDF_PDFIUM")
            .map(PathBuf::from)
            .or_else(|| near("pdfium.dll"))
            // solo in sviluppo: su un altro PC quella cartella potrebbe averla creata chiunque
            .or_else(|| cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/pdfium/pdfium.dll")).filter(|p| p.exists()))
            .context("manca pdfium.dll accanto al programma")?;
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        Ok(Self { worker: near("turbopdf-worker.exe").context("manca turbopdf-worker.exe accanto al programma")?, pdfium, workers: (cores / 4).clamp(2, 4) })
    }
}

struct Worker {
    child: Child,
    tx: ChildStdin,
    rx: ChildStdout,
    shm: Shm,
    open: HashSet<DocId>,
}

impl Worker {
    fn start(s: &Shared) -> Result<Self> {
        let name = format!("Local\\turbopdf-{}-{}", std::process::id(), s.seq.fetch_add(1, Relaxed));
        let shm = Shm::open_or_create(&name)?;
        let mut child = Command::new(&s.cfg.worker).arg(&name).arg(&s.cfg.pdfium).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().with_context(|| format!("avvio di {}", s.cfg.worker.display()))?;
        unsafe { AssignProcessToJobObject(HANDLE(s.job as _), HANDLE(child.as_raw_handle()))? };
        let (tx, rx) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Ok(Self { child, tx, rx, shm, open: HashSet::new() })
    }
    /// L'errore esterno significa canale rotto: il worker va sostituito.
    fn call(&mut self, r: &Request) -> Result<Reply> {
        send(&mut self.tx, r)?;
        receive(&mut self.rx)
    }
    fn ensure(&mut self, id: DocId, info: &DocInfo) -> Result<Option<Failure>> {
        if self.open.contains(&id) {
            return Ok(None);
        }
        match self.call(&Request::Open { doc: id, source: info.source.clone(), password: info.password.clone() })? {
            Reply::Failed(f) => Ok(Some(f)),
            _ => {
                self.open.insert(id);
                Ok(None)
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum Next {
    Tile(Key, TileSink),
    Task(Task),
}

impl Queue {
    fn next(&mut self) -> Option<Next> {
        let tile = self.wanted.iter().filter_map(|(v, w)| w.0.first().map(|t| (t.0, *v))).min();
        let task = self.tasks.iter().enumerate().min_by_key(|(_, t)| (t.pri, t.seq)).map(|(i, t)| (t.pri, i));
        match (tile, task) {
            (Some(t), k) if k.is_none_or(|k| t.0 <= k.0) => {
                let w = self.wanted.get_mut(&t.1).unwrap();
                let (_, key) = w.0.remove(0);
                let sink = w.1.clone()?;
                self.running.insert(key);
                Some(Next::Tile(key, sink))
            }
            (_, Some((_, i))) => Some(Next::Task(self.tasks.swap_remove(i))),
            _ => None,
        }
    }
}

fn serve(s: &Shared, n: usize) {
    let mut worker: Option<Worker> = None;
    loop {
        let (next, info, live) = {
            let mut q = s.q.lock().unwrap();
            let next = loop {
                if s.stop.load(Relaxed) {
                    return;
                }
                if let Some(x) = q.next() {
                    break x;
                }
                q = s.wake.wait(q).unwrap();
            };
            let doc = match &next {
                Next::Tile(k, _) => k.doc,
                Next::Task(t) => t.doc,
            };
            let live: HashSet<DocId> = q.docs.keys().copied().collect();
            (next, q.docs.get(&doc).cloned(), live)
        };
        let result = (|| -> Result<Result<Reply, Failure>> {
            if worker.is_none() {
                let w = Worker::start(s)?;
                s.q.lock().unwrap().pids.insert(n, w.child.id());
                worker = Some(w);
            }
            // senza limite, una pagina costruita apposta terrebbe occupato il motore per sempre
            if let Some(w) = &worker { s.q.lock().unwrap().since.insert(n, (std::time::Instant::now(), w.child.as_raw_handle() as isize, false)); }
            let w = worker.as_mut().unwrap();
            for gone in w.open.difference(&live).copied().collect::<Vec<_>>() {
                w.call(&Request::Close { doc: gone })?;
                w.open.remove(&gone);
            }
            let Some(info) = info else { return Ok(Err(Failure::File)) };
            let (doc, request) = match &next {
                Next::Tile(k, _) => (k.doc, Request::Tile { doc: k.doc, tile: k.tile }),
                Next::Task(t) => (t.doc, t.request.clone()),
            };
            // un'apertura esplicita vuole la risposta con le misure
            if !matches!(request, Request::Open { .. }) && let Some(f) = w.ensure(doc, &info)? {
                return Ok(Err(f));
            }
            if let Next::Tile(k, _) = &next && s.q.lock().unwrap().stuck.contains(&(k.doc, k.tile.page)) { return Ok(Err(Failure::File)) }
            let r = w.call(&request)?;
            if matches!((&request, &r), (Request::Open { .. }, Reply::Opened { .. })) {
                w.open.insert(doc);
            }
            Ok(match r {
                Reply::Failed(f) => Err(f),
                r => Ok(r),
            })
        })();
        let broken = result.is_err();
        let late = {
            let mut q = s.q.lock().unwrap();
            let late = q.since.remove(&n).is_some_and(|x| x.2);
            if late && let Next::Tile(k, _) = &next { q.stuck.insert((k.doc, k.tile.page)); }
            late
        };
        if broken {
            worker = None;
            s.restarts.fetch_add(1, Relaxed);
        }
        match next {
            Next::Tile(key, sink) => {
                let ok = matches!(result, Ok(Ok(Reply::Tile)));
                let len = key.tile.w as usize * key.tile.h as usize * 4;
                let bgra = if ok && len <= SHM_BYTES { worker.as_ref().map(|w| w.shm.copy(len)) } else { None };
                let mut q = s.q.lock().unwrap();
                q.running.remove(&key);
                match bgra {
                    Some(bgra) => {
                        drop(q);
                        sink(Ok(Pixels { key, bgra }));
                    }
                    None => {
                        // la vista la chiederà di nuovo; al secondo fallimento si rinuncia
                        let f = q.failed.entry(key).or_default();
                        *f += if broken && !late { 1 } else { 2 };
                        let give_up = *f >= 2;
                        drop(q);
                        if give_up {
                            sink(Err(key));
                        }
                    }
                }
            }
            Next::Task(mut t) => match result {
                Ok(Ok(r)) => (t.answer)(Ok(r)),
                Ok(Err(f)) => (t.answer)(Err(f.into())),
                Err(_) if t.tries == 0 && !late => {
                    t.tries = 1;
                    s.q.lock().unwrap().tasks.push(t);
                    s.wake.notify_one();
                }
                Err(e) => (t.answer)(Err(e.context(if late { "questa pagina richiede troppo tempo: il motore PDF è stato fermato" } else { "il motore PDF si è chiuso due volte su questa richiesta" }))),
            },
        }
    }
}

pub struct Pool {
    s: Arc<Shared>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Pool {
    pub fn start(cfg: Config) -> Result<Self> {
        let job = unsafe {
            let job = CreateJobObjectW(None, None)?;
            let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            i.BasicLimitInformation.ActiveProcessLimit = 32;
            i.ProcessMemoryLimit = 2 << 30;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const i).cast(), size_of_val(&i) as u32)?;
            job.0 as isize
        };
        let n = cfg.workers;
        let s = Arc::new(Shared { q: Mutex::default(), wake: Condvar::new(), stop: AtomicBool::new(false), restarts: AtomicU32::new(0), seq: AtomicU64::new(1), cfg, job });
        let threads = (0..n).map(|i| { let s = s.clone(); std::thread::Builder::new().name(format!("render-{i}")).spawn(move || serve(&s, i)) }).collect::<std::io::Result<_>>()?;
        let watch = s.clone();
        std::thread::Builder::new().name("render-tempo".into()).spawn(move || while !watch.stop.load(Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(500));
            // la voce si toglie, con questo stesso lucchetto, prima di chiudere il processo: qui è sempre quello giusto
            for x in watch.q.lock().unwrap().since.values_mut().filter(|x| !x.2 && x.0.elapsed() > PATIENCE) {
                x.2 = true;
                let _ = unsafe { TerminateProcess(HANDLE(x.1 as _), 1) };
            }
        })?;
        Ok(Self { s, threads })
    }

    pub fn add(&self, source: Source, password: Option<String>) -> DocId {
        let id = self.s.seq.fetch_add(1, Relaxed);
        self.s.q.lock().unwrap().docs.insert(id, Arc::new(DocInfo { source, password }));
        id
    }
    /// I worker lo chiudono alla prossima richiesta.
    pub fn remove(&self, id: DocId) {
        let mut q = self.s.q.lock().unwrap();
        q.docs.remove(&id);
        q.failed.retain(|k, _| k.doc != id);
        q.stuck.retain(|k| k.0 != id);
        for w in q.wanted.values_mut() {
            w.0.retain(|t| t.1.doc != id);
        }
    }

    pub fn ask(&self, pri: Priority, doc: DocId, request: Request, answer: impl FnOnce(Result<Reply>) + Send + 'static) {
        let seq = self.s.seq.fetch_add(1, Relaxed);
        self.s.q.lock().unwrap().tasks.push(Task { pri, seq, doc, request, answer: Box::new(answer), tries: 0 });
        self.s.wake.notify_one();
    }
    fn wait(&self, doc: DocId, request: Request) -> Result<Reply> {
        let (tx, rx) = mpsc::channel();
        self.ask(Priority::Interactive, doc, request, move |r| { let _ = tx.send(r); });
        rx.recv().context("motore PDF fermo")?
    }

    // Versioni che attendono, per riga di comando e lavori in secondo piano: mai dal thread dell'interfaccia.

    /// Apre il documento e restituisce le misure delle pagine.
    pub fn sizes(&self, doc: DocId) -> Result<Vec<(f32, f32)>> {
        match self.wait(doc, self.open_request(doc)?)? {
            Reply::Opened { sizes } => Ok(sizes),
            _ => bail!("risposta inattesa"),
        }
    }
    pub fn open_request(&self, doc: DocId) -> Result<Request> {
        let i = self.s.q.lock().unwrap().docs.get(&doc).cloned().context("documento chiuso")?;
        Ok(Request::Open { doc, source: i.source.clone(), password: i.password.clone() })
    }
    pub fn text(&self, doc: DocId, page: u32) -> Result<PageText> {
        match self.wait(doc, Request::Text { doc, page })? {
            Reply::Text(t) => Ok(t),
            _ => bail!("risposta inattesa"),
        }
    }
    pub fn links(&self, doc: DocId, page: u32) -> Result<Vec<Link>> {
        match self.wait(doc, Request::Links { doc, page })? {
            Reply::Links(t) => Ok(t),
            _ => bail!("risposta inattesa"),
        }
    }
    pub fn outline(&self, doc: DocId) -> Result<Vec<Outline>> {
        match self.wait(doc, Request::Outline { doc })? {
            Reply::Outline(t) => Ok(t),
            _ => bail!("risposta inattesa"),
        }
    }
    pub fn objects(&self, doc: DocId, page: u32, pictures: bool) -> Result<PageObjects> {
        match self.wait(doc, Request::Objects { doc, page, pictures })? {
            Reply::Objects(t) => Ok(t),
            _ => bail!("risposta inattesa"),
        }
    }

    /// Pagina intera in BGRA alla scala data (pixel per punto), disegnata a fasce.
    pub fn image(&self, doc: DocId, page: u32, size: (f32, f32), scale: f32, annotations: bool) -> Result<(u32, u32, Vec<u8>)> {
        let scale = (scale * 1000.0).round() as u32;
        let k = scale as f32 / 1000.0;
        let (w, h) = (((size.0 * k).round() as u32).max(1), ((size.1 * k).round() as u32).max(1));
        if w as usize > MAX_PIXELS || (w as u64 * h as u64) > 1 << 29 {
            bail!("immagine troppo grande: {w}×{h}");
        }
        let band = (MAX_PIXELS as u32 / w).min(h);
        let parts: Vec<_> = (0..h.div_ceil(band)).map(|i| {
            let (tx, rx) = mpsc::channel();
            let tile = Tile { page, scale, x: 0, y: i * band, w, h: band.min(h - i * band), turn: 0, night: false, annotations };
            let view = self.s.seq.fetch_add(1, Relaxed);
            self.want(view, vec![(Priority::Interactive, Key { doc, tile })], move |r| { let _ = tx.send(r); });
            (view, rx)
        }).collect();
        let mut out = Vec::with_capacity(w as usize * h as usize * 4);
        for (view, rx) in parts {
            let mut asked = 1;
            loop {
                match rx.recv_timeout(std::time::Duration::from_millis(500)) {
                    Ok(Ok(p)) => {
                        out.extend(p.bgra);
                        break;
                    }
                    Ok(Err(_)) => bail!("pagina {} non disegnabile", page + 1),
                    // caduto il worker, nessuno ha richiesto di nuovo il tassello
                    Err(_) => {
                        let mut q = self.s.q.lock().unwrap();
                        let i = out.len() as u32 / (w * 4);
                        let key = Key { doc, tile: Tile { page, scale, x: 0, y: i, w, h: band.min(h - i), turn: 0, night: false, annotations } };
                        if !q.running.contains(&key) && q.failed.contains_key(&key) && asked < 3 {
                            asked += 1;
                            if let Some(v) = q.wanted.get_mut(&view) {
                                v.0.push((Priority::Interactive, key));
                            }
                            self.s.wake.notify_one();
                        }
                    }
                }
            }
            self.forget(view);
        }
        Ok((w, h, out))
    }

    /// Sostituisce i tasselli chiesti da una vista. L'ordine è quello di disegno.
    pub fn want(&self, view: u64, mut tiles: Vec<(Priority, Key)>, sink: impl Fn(Result<Pixels, Key>) + Send + Sync + 'static) {
        self.want_with(view, { tiles.sort_by_key(|t| t.0); tiles }, Arc::new(sink));
    }
    pub fn want_with(&self, view: u64, mut tiles: Vec<(Priority, Key)>, sink: TileSink) {
        let mut q = self.s.q.lock().unwrap();
        tiles.retain(|t| !q.running.contains(&t.1) && q.failed.get(&t.1).is_none_or(|f| *f < 2));
        let n = tiles.len();
        q.wanted.insert(view, (tiles, Some(sink)));
        drop(q);
        if n > 0 {
            self.s.wake.notify_all();
        }
    }
    pub fn forget(&self, view: u64) {
        self.s.q.lock().unwrap().wanted.remove(&view);
    }
    pub fn pids(&self) -> Vec<u32> {
        self.s.q.lock().unwrap().pids.values().copied().collect()
    }
    pub fn restarts(&self) -> u32 {
        self.s.restarts.load(Relaxed)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.s.stop.store(true, Relaxed);
        self.s.wake.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
