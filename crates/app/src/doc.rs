//! Un documento aperto: pagine, tasselli, selezione, strumenti.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use turbopdf_core::session::Tab;
use turbopdf_core::{FindOptions, Link, LinkTarget, PageGeom, PageText, Rect};
use turbopdf_cos::annot::{Info, Shape, Style as Pen};
use turbopdf_cos::edit::Align;
use turbopdf_cos::field::{Field, Kind};
use turbopdf_cos::{Editor, ObjectId};
use turbopdf_ipc::{Reply, Request};
use turbopdf_render::{DocId, Key, Pixels as Px, Pool, Priority, Source, TILE, Tile};

use crate::engine::{self, EditThread, Mark, Recovered, Snapshot};
use crate::i18n::t;
use crate::recover::Draft;
use crate::tools::Tool;

const GAP: f32 = 14.0;
const CACHE: usize = 160 << 20;
const TEXTS: usize = 48;

/// Dove prendere il disegno di una pagina.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub doc: DocId,
    pub index: u32,
    pub size: (f32, f32),
    pub id: Option<ObjectId>,
}

/// Paragrafi e immagini di una pagina.
pub struct Content {
    blocks: Vec<Para>,
    pictures: Vec<Rect>,
}

/// Paragrafo com'è nella pagina: serve a scriverci sopra con lo stesso aspetto.
#[derive(Clone, Debug, PartialEq)]
pub struct Para {
    pub rect: Rect,
    pub text: String,
    pub family: String,
    pub serif: bool,
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub color: [f32; 3],
    pub align: Align,
    pub lines: usize,
    pub leading: f32,
    /// Larghezza disponibile, in punti.
    pub room: f32,
    /// Orizzontale: si può spostare e allargare.
    pub level: bool,
}

struct Row {
    top: f32,
    height: f32,
    /// Pagina e ascissa rispetto al centro della colonna.
    items: Vec<(usize, f32)>,
}

struct Cached {
    img: Arc<RenderImage>,
    /// Versione sfocata delle miniature: è ciò che si vede attraverso l'isola degli strumenti.
    frost: Option<Arc<RenderImage>>,
    bytes: usize,
    used: u64,
}

pub struct Hit {
    pub page: usize,
    pub rects: Vec<Rect>,
    pub context: String,
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub options: FindOptions,
    pub hits: Vec<Hit>,
    pub current: Option<usize>,
    pub running: bool,
    generation: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Free,
    Width,
    Page,
}

enum Incoming {
    Tile(Key, Arc<RenderImage>, Option<Arc<RenderImage>>, usize),
    Text((DocId, u32), Arc<PageText>),
    Links((DocId, u32), Arc<Vec<Link>>),
    Hits(u64, Vec<Hit>),
    HitsAgain(u64, Vec<usize>, Vec<Hit>),
    SearchDone(u64),
}

/// Gesto in corso.
enum Drag {
    Pan { from: Point<Pixels>, scroll: (f32, f32) },
    Text,
    Shape { page: usize, points: Vec<(f32, f32)> },
    Picture { page: usize, index: usize, start: (f32, f32), rect: Rect, resize: bool, now: Rect },
    Move { page: usize, id: ObjectId, start: (f32, f32), rect: Rect, resize: bool, now: Rect },
}

pub enum DocEvent {
    /// Serve un testo per completare lo strumento.
    AskText { page: usize, shape: Shape },
    EditComment { page: usize, id: ObjectId, text: String },
    Toast(String),
    Error(String),
    Warn(String),
    OpenUri(String),
    /// Clic su un campo: riquadro nella finestra in cui scrivere.
    Field { index: usize, at: Bounds<Pixels> },
    AskLink { page: usize, rect: Rect },
    EditBlock { page: usize, index: usize, para: Para },
    /// Clic fuori da ciò che si sta scrivendo.
    Leave,
    NewText { page: usize, rect: Rect },
    NewPicture { page: usize, rect: Rect },
    NewField { page: usize, rect: Rect, tool: Tool },
    CertArea { page: usize, rect: Rect },
    ReadArea { page: usize, rect: Rect },
    Changed,
    /// Le pagine ci sono.
    Loaded,
    /// Serve la password. `lost`: ci sono modifiche non salvate; `wrong`: quella data non va.
    Password { lost: bool, wrong: bool },
    Failed(String),
    /// La copia di recupero non si apre.
    Unreadable,
}

/// A che punto è una scheda. Solo da `Ready` in poi ci sono pagine.
#[derive(Clone, PartialEq, Debug)]
pub enum Load {
    Ready,
    /// Se ne conoscono nome e posto: si legge quando la si guarda.
    Asleep,
    Loading,
    /// Aspetta la password.
    Locked,
    Failed(String),
}
/// Le viste dello stesso documento: un solo thread di modifica, un solo stato.
type Family = Rc<RefCell<Vec<WeakEntity<Doc>>>>;

pub struct Doc {
    me: EntityId,
    pub load: Load,
    /// Com'era la scheda, finché non è caricata. Niente: aperta adesso per la prima volta.
    stored: Option<Tab>,
    /// Aprendola senza che l'utente lo chieda, non si fanno domande.
    pub quiet: bool,
    from: Option<Recovered>,
    family: Family,
    seq: u64,
    pub title: Option<String>,
    pub temp: bool,
    pub saving: bool,
    /// L'ultima volta che si è vista.
    pub seen: Instant,
    resting: bool,
    pub path: PathBuf,
    /// Byte del file, letti all'apertura e dopo ogni salvataggio.
    size: u64,
    pub pages: Vec<Page>,
    pub geoms: HashMap<ObjectId, PageGeom>,
    pool: Arc<Pool>,
    main: DocId,
    /// Documenti in memoria con le pagine modificate, dal più vecchio.
    minis: Vec<DocId>,
    page_docs: HashMap<(ObjectId, u64), (DocId, u32)>,
    pub edit: EditThread,
    password: Option<String>,
    rows: Vec<Row>,
    total: f32,
    widest: f32,
    /// Angolo in alto e centro orizzontale, in punti.
    scroll: (f32, f32),
    pub zoom: f32,
    pub fit: Fit,
    pub turn: u8,
    pub two_up: bool,
    pub night: bool,
    /// Tutta l'area disegnata, anche sotto i pannelli di vetro.
    bounds: Bounds<Pixels>,
    /// La parte libera, su cui si impagina: senza vetro coincide con `bounds`.
    inner: Bounds<Pixels>,
    pub free: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// Pannelli di vetro sopra le pagine, raccolti a ogni disegno.
    pub holes: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// Il piano sotto le pagine lascia vedere la finestra di vetro.
    pub clear: bool,
    tiles: HashMap<Key, Cached>,
    bytes: usize,
    frame: u64,
    last_scale: u32,
    zoomed: Instant,
    /// Senza barra di scorrimento: in presentazione.
    pub slim: bool,
    /// Barra di scorrimento trascinata: dove la si è presa.
    slide: Option<f32>,
    over_bar: bool,
    view: u64,
    /// Fra quante aree in vista si divide la memoria dei tasselli.
    share: usize,
    texts: HashMap<(DocId, u32), (Arc<PageText>, u64)>,
    links: HashMap<(DocId, u32), Arc<Vec<Link>>>,
    asked: HashSet<(DocId, u32)>,
    tx: mpsc::UnboundedSender<Incoming>,
    pub tool: Tool,
    pub pen: Pen,
    pub stamp: String,
    /// Firma pronta da posare.
    pub signature: Option<Shape>,
    /// Testo della firma scritta.
    pub signature_text: String,
    pub per_point: (f32, String),
    drag: Option<Drag>,
    selection: Option<((usize, usize), (usize, usize))>,
    pub selected: Option<(usize, ObjectId)>,
    pub comments: Vec<(u32, Info)>,
    pub outline: Vec<Mark>,
    pub attachments: Vec<turbopdf_cos::extras::Attachment>,
    pub layers: Vec<turbopdf_cos::extras::Layer>,
    pub properties: Option<turbopdf_cos::extras::Properties>,
    /// Tipo probabile, dalle prime pagine: italiano e inglese.
    pub kind: Option<(&'static str, &'static str)>,
    /// Quante modifiche ha visto: dice se la copia di recupero è vecchia.
    pub changes: u64,
    pub draft: Draft,
    /// Ripreso da una copia di recupero e non ancora letto dal thread di modifica.
    pub coming: bool,
    pub pinned: bool,
    pub search: Search,
    pub modified: bool,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub signed: bool,
    pub rewrites: bool,
    pub locked: bool,
    pub fields: Vec<Field>,
    /// Aree da censurare, non ancora applicate.
    pub marks: Vec<(usize, Rect)>,
    /// Quello scelto, per toglierlo.
    pub marked: Option<usize>,
    /// Com'erano i segni prima e dopo, e l'ultima modifica al file in quel momento: «Annulla» torna indietro nell'ordine giusto.
    marks_past: Vec<(Option<String>, Vec<(usize, Rect)>)>,
    marks_next: Vec<Vec<(usize, Rect)>>,
    pub show_fields: bool,
    /// Contenuto modificabile delle pagine viste in modalità Modifica.
    content: HashMap<(DocId, u32), Arc<Content>>,
    asked_content: HashSet<(DocId, u32)>,
    /// Immagine scelta: pagina, indice e riquadro.
    pub picture: Option<(usize, usize, Rect)>,
    pub busy: usize,
    /// Clic su un paragrafo arrivato mentre la pagina cambiava: si apre appena si sa che cosa contiene.
    again: Option<(usize, (f32, f32))>,
    /// Si sta scrivendo sulla pagina: un clic altrove prima di tutto conferma.
    pub writing: bool,
    /// Forma del puntatore, scelta da ciò che ha sotto, e lo strumento per cui vale.
    pointer: (CursorStyle, Tool),
    /// Ciò che un clic toccherebbe: si illumina prima.
    hover: Option<(usize, Rect)>,
    /// Pagina e punto dell'ultimo clic destro.
    under: Option<(usize, (f32, f32))>,
    pub thumbs: Range<usize>,
    next_mini: usize,
    history: Vec<(f32, f32)>,
    pub focus: FocusHandle,
}

impl Content {
    /// Il paragrafo più piccolo sotto un punto.
    fn para_at(&self, at: (f32, f32)) -> Option<(usize, &Para)> {
        self.blocks.iter().enumerate().filter(|(_, b)| b.rect.inflate(1.5).contains(at.0, at.1)).min_by(|a, b| (a.1.rect.w() * a.1.rect.h()).total_cmp(&(b.1.rect.w() * b.1.rect.h())))
    }
}

impl EventEmitter<DocEvent> for Doc {}
impl Focusable for Doc {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn image_of(p: Px) -> (Key, Arc<RenderImage>, Option<Arc<RenderImage>>, usize) {
    let bytes = p.bgra.len();
    let img = image::RgbaImage::from_raw(p.key.tile.w, p.key.tile.h, p.bgra).expect("misura del tassello");
    let make = |i| Arc::new(RenderImage::new(vec![image::Frame::new(i)]));
    let frost = (p.key.tile.w.max(p.key.tile.h) <= 120).then(|| make(image::imageops::fast_blur(&img, 3.0)));
    (p.key, make(img), frost, bytes)
}

impl Doc {
    /// Una scheda di cui si sa solo il nome: niente file, niente thread.
    pub fn asleep(path: PathBuf, tab: Option<Tab>, cx: &mut Context<Self>) -> Self {
        let mut d = Self::build(path, 0, Vec::new(), None, None, EditThread::none(), cx);
        d.load = Load::Asleep;
        if let Some(t) = &tab { (d.pinned, d.title, d.temp) = (t.pinned, t.title.clone(), t.temp) }
        d.stored = tab;
        d
    }
    /// Legge il file fuori dall'interfaccia. `lead`: lo stesso documento è già aperto, se ne fa un'altra vista.
    pub fn wake(&mut self, password: Option<String>, lead: Option<Entity<Doc>>, cx: &mut Context<Self>) {
        if matches!(self.load, Load::Ready | Load::Loading) { return }
        self.load = Load::Loading;
        cx.emit(DocEvent::Changed);
        cx.notify();
        if let Some(l) = lead { return self.join(l.downgrade(), cx) }
        let pool = self.pool.clone();
        let (p, pw, asked) = (self.path.clone(), password.clone(), self.stored.as_ref().map(|t| t.draft.clone()));
        let work = cx.background_executor().spawn(async move {
            // una copia di recupero vale più del file. Prima si finisce di togliere quelle appena scartate
            turbopdf_core::store::flush(Duration::from_secs(5));
            let lost = crate::recover::list().into_iter().find(|l| match &asked { Some(Some(id)) => &l.id == id, Some(None) => false, None => l.path == p });
            let mut broken = false;
            if let Some(l) = lost {
                let r = l.bytes().and_then(|b| Ok((open(pool.clone(), Source::Bytes(b.clone()), pw.clone())?, b)));
                match r {
                    Ok(((id, sizes), b)) => return Ok((id, sizes, Some((l, Arc::new(b))), false)),
                    Err(e) if locked(&e) => return Err((e, true)),
                    Err(e) => { log::warn!("copia di recupero: {e:#}"); crate::recover::set_aside(&l.id); broken = true }
                }
            }
            open(pool, Source::File(p.to_string_lossy().into_owned()), pw).map(|(id, sizes)| (id, sizes, None, broken)).map_err(|e| (e, false))
        });
        let pool = self.pool.clone();
        cx.spawn(async move |this, cx| {
            let r = work.await;
            let id = r.as_ref().ok().map(|r| r.0);
            let done = this.update(cx, |d, cx| match r {
                Ok((id, sizes, from, broken)) => {
                    if broken { cx.emit(DocEvent::Unreadable) }
                    let n = Self::new(d.path.clone(), id, sizes, password, from, d.stored.take(), None, cx);
                    d.become_ready(n, cx);
                }
                Err((e, lost)) if locked(&e) => { d.load = Load::Locked; cx.emit(DocEvent::Password { lost, wrong: password.is_some() }); cx.notify() }
                Err((e, _)) => {
                    let why = if d.path.exists() { format!("{e:#}") } else { t("il file non c'è più, o il suo disco non è collegato", "the file is gone, or its disk is not connected").to_string() };
                    d.load = Load::Failed(why.clone());
                    cx.emit(DocEvent::Failed(why));
                    cx.notify();
                }
            });
            // scheda chiusa mentre si apriva: il motore non deve tenersi il file
            if let (Err(_), Some(id)) = (done, id) { pool.remove(id) }
        }).detach();
    }
    fn become_ready(&mut self, mut n: Self, cx: &mut Context<Self>) {
        n.focus = self.focus.clone();
        (n.pinned, n.title, n.temp) = (self.pinned, self.title.clone(), self.temp);
        *self = n;
        cx.emit(DocEvent::Loaded);
        cx.notify();
    }
    /// Seconda vista: stesso thread di modifica, stesse pagine cambiate, punto di lettura suo.
    fn join(&mut self, lead: WeakEntity<Doc>, cx: &mut Context<Self>) {
        let pool = self.pool.clone();
        cx.spawn(async move |this, cx| {
            let made = async {
                loop {
                    // l'altra vista può star ancora aprendo il file
                    let (source, password, main, edit) = loop {
                        let Ok(r) = lead.read_with(cx, |l, _| match l.load { Load::Ready => Some(Some((l.source(), l.password.clone(), l.main, l.edit.clone()))), Load::Loading => None, _ => Some(None) }) else { return None };
                        match r { Some(r) => break r?, None => cx.background_executor().timer(Duration::from_millis(40)).await }
                    };
                    let (p, pw) = (pool.clone(), password.clone());
                    let (id, sizes) = cx.background_executor().spawn(async move { open(p, source, pw) }).await.ok()?;
                    loop {
                        let state = edit.whole().await.ok().and_then(Result::ok).flatten();
                        let seq = state.as_ref().map_or(0, |s| s.seq);
                        let Ok((now, still, family, from)) = lead.read_with(cx, |l, _| (l.seq, l.main == main, l.family.clone(), l.from.clone())) else { pool.remove(id); return None };
                        // salvato nel frattempo: le pagine stanno in un file nuovo, si ricomincia
                        if !still { pool.remove(id); break }
                        if now == seq { return Some((id, sizes, password, edit, state, family, from)) }
                        cx.background_executor().timer(Duration::from_millis(20)).await;
                    }
                }
            }.await;
            let _ = this.update(cx, |d, cx| {
                let Some((id, sizes, password, edit, state, family, from)) = made else { d.load = Load::Asleep; return d.wake(None, None, cx) };
                let mut n = Self::new(d.path.clone(), id, sizes, password, None, d.stored.take(), Some(edit), cx);
                n.from = from;
                family.borrow_mut().push(cx.weak_entity());
                n.family = family;
                if let Some(s) = state { n.take(s, None, cx) }
                d.become_ready(n, cx);
            });
        }).detach();
    }
    /// Da dove il motore legge le pagine non cambiate.
    fn source(&self) -> Source {
        match &self.from { Some((_, b)) => Source::Bytes(b.to_vec()), None => Source::File(self.path.to_string_lossy().into_owned()) }
    }
    /// Le altre viste dello stesso documento.
    pub fn twins(&self) -> Vec<Entity<Doc>> {
        self.family.borrow().iter().filter(|w| w.entity_id() != self.me).filter_map(|w| w.upgrade()).collect()
    }
    /// Una sola vista tiene la copia di recupero.
    pub fn leads(&self) -> bool {
        self.family.borrow().iter().find(|w| w.entity_id() == self.me || w.upgrade().is_some()).is_none_or(|w| w.entity_id() == self.me)
    }
    pub fn me(&self) -> EntityId {
        self.me
    }
    pub fn ready(&self) -> bool {
        self.load == Load::Ready
    }
    /// Non la si guarda più: si restituiscono i tasselli grandi e i testi, si tengono le miniature.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.resting, true) || !self.ready() { return }
        self.pool.forget(self.view);
        let big: Vec<Key> = self.tiles.keys().filter(|k| k.tile.w.max(k.tile.h) > 320).copied().collect();
        for k in big { if let Some(c) = self.tiles.remove(&k) { self.bytes -= c.bytes; cx.drop_image(c.img, None) } }
        self.texts.clear();
        self.links.clear();
        self.asked.clear();
    }
    /// Si può scaricare senza che l'utente perda nulla.
    pub fn may_sleep(&self) -> bool {
        self.ready() && !self.modified && self.undo.is_none() && self.redo.is_none() && self.busy == 0 && !self.draft.on_disk() && self.password.is_none() && self.signature.is_none() && self.search.query.is_empty() && self.family.borrow().iter().filter(|w| w.upgrade().is_some()).count() < 2
    }
    /// Memoria occupata dai tasselli.
    pub fn weight(&self) -> usize { self.bytes }
    pub fn share_with(&mut self, n: usize) { self.share = n.max(1) }
    pub fn sleep(&mut self, cx: &mut Context<Self>) {
        let mut n = Self::asleep(self.path.clone(), Some(self.tab()), cx);
        n.focus = self.focus.clone();
        for c in std::mem::take(&mut self.tiles).into_values() { cx.drop_image(c.img, None) }
        *self = n;
        cx.notify();
    }

    fn new(path: PathBuf, main: DocId, sizes: Vec<(f32, f32)>, password: Option<String>, from: Option<Recovered>, tab: Option<Tab>, edit: Option<EditThread>, cx: &mut Context<Self>) -> Self {
        let edit = edit.unwrap_or_else(|| EditThread::new(path.clone(), password.clone(), from.clone()));
        let mut d = Self::build(path, main, sizes, password, from, edit, cx);
        d.relayout();
        if let Some(r) = engine::settings(cx).recent.iter().find(|r| r.path == d.path) { let p = r.page as usize; d.go_to(p, None) }
        if let Some(t) = tab { d.restore(t) }
        // le modifiche riprese vanno lette subito: servono per annullare, salvare e per i commenti
        if d.coming { d.load_editor(cx) }
        let rx = { let (tx, rx) = futures::channel::oneshot::channel(); d.pool.ask(Priority::Near, main, Request::Outline { doc: main }, move |r| { let _ = tx.send(r); }); rx };
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Reply::Outline(o))) = rx.await {
                let _ = this.update(cx, |d, cx| { if d.properties.is_none() { d.outline = o.into_iter().map(|o| Mark { title: o.title, level: o.level, page: o.page, y: o.y }).collect() } cx.emit(DocEvent::Changed); cx.notify(); });
            }
        })
        .detach();
        let (pool, n) = (d.pool.clone(), d.pages.len().min(3) as u32);
        let guess = cx.background_executor().spawn(async move { turbopdf_batch::insight::kind(&(0..n).filter_map(|i| pool.text(main, i).ok()).map(|t| t.all()).collect::<String>()) });
        cx.spawn(async move |this, cx| { let k = guess.await; let _ = this.update(cx, |d, cx| { d.kind = k; cx.emit(DocEvent::Changed); cx.notify() }); }).detach();
        d
    }
    fn build(path: PathBuf, main: DocId, sizes: Vec<(f32, f32)>, password: Option<String>, from: Option<Recovered>, edit: EditThread, cx: &mut Context<Self>) -> Self {
        let pool = engine::pool(cx);
        let (tx, mut rx) = mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                // si svuota ciò che è già arrivato: un solo ridisegno per molti tasselli
                let mut batch = vec![first];
                while let Ok(m) = rx.try_recv() {
                    batch.push(m);
                }
                if this.update(cx, |d: &mut Self, cx| { batch.into_iter().for_each(|m| d.receive(m, cx)); cx.notify(); }).is_err() {
                    break;
                }
            }
        })
        .detach();
        let recent = engine::settings(cx).recent.iter().find(|r| r.path == path).cloned();
        Self {
            me: cx.entity_id(), load: Load::Ready, stored: None, quiet: false, family: Rc::new(RefCell::new(vec![cx.weak_entity()])), seq: 0, title: None, temp: false, saving: false, seen: Instant::now(), resting: false,
            edit,
            password,
            pages: sizes.iter().enumerate().map(|(i, s)| Page { doc: main, index: i as u32, size: *s, id: None }).collect(),
            size: std::fs::metadata(&path).map_or(0, |m| m.len()), path, geoms: HashMap::new(), pool, main, minis: Vec::new(), page_docs: HashMap::new(), rows: Vec::new(), total: 0.0, widest: 1.0, scroll: (0.0, 0.0),
            zoom: recent.as_ref().map_or(1.0, |r| r.zoom.clamp(0.1, 16.0)), fit: if recent.as_ref().is_some_and(|r| r.zoom > 0.0) { Fit::Free } else { Fit::Width }, turn: 0, two_up: false, night: false, bounds: Bounds::default(), inner: Bounds::default(), free: Default::default(), holes: Default::default(), clear: false,
            tiles: HashMap::new(), bytes: 0, frame: 0, last_scale: 0, zoomed: Instant::now() - Duration::from_secs(1), view: main, share: 1, slim: false, slide: None, over_bar: false, texts: HashMap::new(), links: HashMap::new(), asked: HashSet::new(), tx,
            tool: Tool::Select, pen: Pen::default(), stamp: t("Approvato", "Approved").into(), signature: None, signature_text: String::new(), per_point: (25.4 / 72.0, "mm".into()), drag: None, selection: None, selected: None, comments: Vec::new(), outline: Vec::new(), attachments: Vec::new(), layers: Vec::new(), properties: None, kind: None, changes: 0, draft: Draft::new(from.as_ref().map(|f| &f.0)), coming: from.is_some(), pinned: false,
            search: Search::default(), modified: from.is_some(), from, undo: None, redo: None, signed: false, rewrites: false, locked: false, fields: Vec::new(), marks: Vec::new(), marked: None, marks_past: Vec::new(), marks_next: Vec::new(), show_fields: false, content: HashMap::new(), asked_content: HashSet::new(), picture: None, busy: 0, again: None, writing: false, pointer: (CursorStyle::Arrow, Tool::Select), hover: None, under: None, thumbs: 0..0, next_mini: 0, history: Vec::new(), focus: cx.focus_handle(),
        }
    }

    fn restore(&mut self, t: Tab) {
        if t.zoom > 0.0 { self.zoom = t.zoom.clamp(0.05, 16.0) }
        self.fit = [Fit::Free, Fit::Width, Fit::Page][t.fit.min(2)];
        (self.turn, self.two_up, self.night, self.pinned) = (t.turn % 4, t.two_up, t.night, t.pinned);
        let n = self.pages.len();
        self.marks = t.marks.into_iter().filter(|m| m.0 < n).collect();
        self.relayout();
        self.scroll = t.scroll;
        self.clamp();
    }
    /// Ciò che serve per ritrovare la scheda com'è.
    pub fn tab(&self) -> Tab {
        if !self.ready() { return Tab { path: self.path.clone(), pinned: self.pinned, title: self.title.clone(), temp: self.temp, ..self.stored.clone().unwrap_or(Tab { fit: 1, ..Tab::default() }) } }
        Tab { title: self.title.clone(), temp: self.temp, path: self.path.clone(), scroll: self.scroll, zoom: self.zoom, fit: self.fit as usize, turn: self.turn, two_up: self.two_up, night: self.night, marks: self.marks.clone(), draft: (self.draft.on_disk() && self.leads()).then(|| self.draft.id.clone()), pinned: self.pinned }
    }
    /// Scrive la copia di recupero, dopo le modifiche già in corso. Risponde quando è su disco.
    pub fn write_draft(&self) -> futures::channel::oneshot::Receiver<Result<Duration>> {
        let ticket = self.draft.ticket();
        self.edit.look(move |e| {
            let t = Instant::now();
            let (b, whole) = e.draft()?;
            let (p, s) = e.origin().context("documento senza file")?;
            ticket.keep(p, s, b, whole)?;
            Ok(t.elapsed())
        })
    }
    pub fn keep_draft(&mut self, cx: &mut Context<Self>) -> futures::channel::oneshot::Receiver<Result<()>> {
        let (n, rx) = (self.changes, self.write_draft());
        self.draft.busy = true;
        let (tx, out) = futures::channel::oneshot::channel();
        cx.spawn(async move |this, cx| {
            let r = rx.await.unwrap_or_else(|_| Err(anyhow::anyhow!("copia interrotta")));
            let cost = *r.as_ref().unwrap_or(&Duration::ZERO);
            let _ = this.update(cx, |d, _| d.draft.done(n, cost, r.is_ok()));
            let _ = tx.send(r.map(|_| ()));
        }).detach();
        out
    }

    /// Zoom da ricordare; zero significa «adatta alla larghezza».
    pub fn kept_zoom(&self) -> f32 {
        if self.fit == Fit::Free { self.zoom } else { 0.0 }
    }
    pub fn bytes_on_disk(&self) -> u64 {
        self.size
    }
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Nome sulla scheda: quello dato dall'utente, o quello del file.
    pub fn label(&self) -> String {
        self.title.clone().unwrap_or_else(|| self.name())
    }
    fn receive(&mut self, m: Incoming, cx: &mut Context<Self>) {
        match m {
            Incoming::Tile(k, img, frost, bytes) => {
                self.bytes += bytes;
                if let Some(old) = self.tiles.insert(k, Cached { img, frost, bytes, used: self.frame }) {
                    self.bytes -= old.bytes;
                    cx.drop_image(old.img, None);
                }
            }
            Incoming::Text(k, v) => {
                self.asked.remove(&k);
                self.texts.insert(k, (v, self.frame));
                if self.texts.len() > TEXTS && let Some(old) = self.texts.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k) {
                    self.texts.remove(&old);
                    self.links.remove(&old);
                }
            }
            Incoming::Links(k, v) => {
                self.links.insert(k, v);
            }
            Incoming::Hits(g, h) if g == self.search.generation => {
                let first = self.search.hits.is_empty();
                self.search.hits.extend(h);
                if first && self.search.current.is_none() && !self.search.hits.is_empty() {
                    self.search.current = Some(0);
                    self.show_hit();
                }
                cx.emit(DocEvent::Changed);
            }
            Incoming::HitsAgain(g, pages, h) if g == self.search.generation => {
                let was = self.search.current.map(|i| self.search.hits[i].page);
                self.search.hits.retain(|h| !pages.contains(&h.page));
                self.search.hits.extend(h);
                self.search.hits.sort_by_key(|h| h.page);
                // si resta vicino al punto che si guardava, senza muovere la pagina
                self.search.current = was.and_then(|p| self.search.hits.iter().position(|h| h.page >= p));
                cx.emit(DocEvent::Changed);
            }
            Incoming::SearchDone(g) if g == self.search.generation => {
                self.search.running = false;
                cx.emit(DocEvent::Changed);
            }
            _ => {}
        }
    }

    // ---- disposizione ----

    fn page_size(&self, i: usize) -> (f32, f32) {
        let s = self.pages[i].size;
        if self.turn % 2 == 0 { s } else { (s.1, s.0) }
    }
    fn relayout(&mut self) {
        self.rows.clear();
        let (mut top, mut widest) = (GAP, 1.0f32);
        let mut i = 0;
        while i < self.pages.len() {
            // affiancate come in un libro: la prima resta da sola
            let n = if self.two_up && i > 0 && i + 1 < self.pages.len() { 2 } else { 1 };
            let sizes: Vec<_> = (i..i + n).map(|p| self.page_size(p)).collect();
            let w = sizes.iter().map(|s| s.0).sum::<f32>() + GAP * (n - 1) as f32;
            let h = sizes.iter().map(|s| s.1).fold(0.0, f32::max);
            let mut x = -w / 2.0;
            let items = sizes.iter().enumerate().map(|(k, s)| { let at = x; x += s.0 + GAP; (i + k, at) }).collect();
            self.rows.push(Row { top, height: h, items });
            top += h + GAP;
            widest = widest.max(w);
            i += n;
        }
        (self.total, self.widest) = (top, widest);
    }
    fn view_size(&self) -> (f32, f32) {
        (f32::from(self.inner.size.width).max(1.0), f32::from(self.inner.size.height).max(1.0))
    }
    fn clamp(&mut self) {
        let (w, h) = self.view_size();
        let (vw, vh) = (w / self.zoom, h / self.zoom);
        self.scroll.1 = self.scroll.1.min(self.total - vh).max(0.0);
        let slack = ((self.widest + 2.0 * GAP - vw) / 2.0).max(0.0);
        self.scroll.0 = self.scroll.0.clamp(-slack, slack);
    }
    fn apply_fit(&mut self) {
        let (w, h) = self.view_size();
        let at = self.current_page();
        match self.fit {
            Fit::Free => return,
            Fit::Width => self.zoom = (w / (self.widest + 2.0 * GAP)).clamp(0.1, 16.0),
            Fit::Page => {
                let row = &self.rows[self.row_of(at)];
                self.zoom = (h / (row.height + 2.0 * GAP)).min(w / (self.widest + 2.0 * GAP)).clamp(0.05, 16.0);
            }
        }
        self.scroll.0 = 0.0;
    }
    fn row_of(&self, page: usize) -> usize {
        self.rows.iter().position(|r| r.items.iter().any(|i| i.0 == page)).unwrap_or(0)
    }
    /// Pagina che occupa il centro della finestra.
    pub fn current_page(&self) -> usize {
        let mid = self.scroll.1 + self.view_size().1 / self.zoom / 2.0;
        let r = self.rows.partition_point(|r| r.top <= mid).saturating_sub(1);
        self.rows.get(r).map_or(0, |r| r.items[0].0)
    }
    pub fn go_to(&mut self, page: usize, y: Option<f32>) {
        if page >= self.pages.len() {
            return;
        }
        let row = &self.rows[self.row_of(page)];
        let off = match (y, self.geom(page)) {
            (Some(y), Some(g)) => g.to_view(g.crop.l, y).1 - 20.0,
            _ => -GAP / 2.0,
        };
        self.scroll.1 = row.top + off;
        self.clamp();
    }
    /// Come [`Self::go_to`], ma ricorda da dove si parte per poter tornare.
    pub fn jump(&mut self, page: usize, y: Option<f32>, cx: &mut Context<Self>) {
        self.history.push(self.scroll);
        self.go_to(page, y);
        cx.notify();
    }
    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.history.pop() {
            self.scroll = s;
            self.clamp();
            cx.notify();
        }
    }
    pub fn set_zoom(&mut self, zoom: f32, around: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let (w, h) = self.view_size();
        let (px_, py) = around.map_or((0.0, h / 2.0), |p| (f32::from(p.x - self.inner.left()) - w / 2.0, f32::from(p.y - self.inner.top())));
        let anchor = (self.scroll.0 + px_ / self.zoom, self.scroll.1 + py / self.zoom);
        self.zoom = zoom.clamp(0.05, 16.0);
        self.fit = Fit::Free;
        self.scroll = (anchor.0 - px_ / self.zoom, anchor.1 - py / self.zoom);
        self.zoomed = Instant::now();
        self.clamp();
        // quando lo zoom si ferma si chiede la versione nitida
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(110)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }
    pub fn set_fit(&mut self, fit: Fit, cx: &mut Context<Self>) {
        let at = self.current_page();
        self.fit = fit;
        self.apply_fit();
        self.go_to(at, None);
        cx.notify();
    }
    /// Cambia rotazione o disposizione restando sulla stessa pagina.
    pub fn arrange(&mut self, f: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        let at = self.current_page();
        f(self);
        self.relayout();
        self.apply_fit();
        self.go_to(at, None);
        cx.notify();
    }
    pub fn scroll_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.scroll.0 += dx / self.zoom;
        self.scroll.1 += dy / self.zoom;
        self.clamp();
        cx.notify();
    }
    /// Barra di scorrimento: inizio, lunghezza, presa, e quanto si può scorrere in punti.
    fn bar_shape(&self) -> Option<(f32, f32, f32, f32)> {
        let (_, h) = self.view_size();
        let seen = h / self.zoom;
        // in basso a destra c'è il numero di pagina
        let (room, len) = (self.total - seen, h - 70.0);
        (!self.slim && room > 1.0 && len > 90.0).then(|| (f32::from(self.inner.top()) + 8.0, len, (len * seen / self.total).clamp(40.0, len), room))
    }
    fn slide_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let (Some((top, len, grip, room)), Some(held)) = (self.bar_shape(), self.slide) else { return };
        self.scroll.1 = ((f32::from(y) - top - held) / (len - grip).max(1.0)).clamp(0.0, 1.0) * room;
        self.clamp();
        cx.notify();
    }
    /// Barra per scorrere in fretta: si trascina, oppure si preme dove si vuole arrivare. Mentre la si usa dice la pagina.
    fn scroll_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (top, len, grip, room) = self.bar_shape()?;
        let at = (len - grip) * (self.scroll.1 / room).clamp(0.0, 1.0);
        let (held, on) = (self.slide.is_some(), self.slide.is_some() || self.over_bar);
        let th = cx.theme();
        // un grigio che si distingue sia dalla pagina bianca sia dal piano scuro
        let (accent, ink): (Hsla, Hsla) = (th.primary, rgb(0x747c90).into());
        let (x, y) = (self.inner.right() - self.bounds.left(), px(top) - self.bounds.top());
        let track = div().id("scorrimento").role(Role::ScrollBar).aria_label(t("Scorri il documento", "Scroll the document")).absolute().occlude().left(x - px(20.)).top(y).w(px(18.)).h(px(len)).cursor_pointer()
            .child(div().absolute().right(px(4.)).top_0().h_full().w(px(10.)).rounded_full().bg(ink.opacity(if on { 0.25 } else { 0.0 })))
            .child(div().absolute().right(px(4.)).top(px(at)).h(px(grip)).w(px(if on { 10. } else { 6. })).rounded_full().bg(if held { accent } else { ink }))
            .on_hover(cx.listener(|d, on: &bool, _, cx| { d.over_bar = *on; cx.notify() }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |d, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                d.history.push(d.scroll);
                let inside = f32::from(e.position.y) - top - at;
                d.slide = Some(if (0.0..grip).contains(&inside) { inside } else { grip / 2.0 });
                d.slide_to(e.position.y, cx);
            }));
        let note = on.then(|| div().absolute().left(x - px(148.)).top(y + px(at + grip / 2.0 - 15.0)).w(px(120.)).flex().justify_end().child(
            div().px_2p5().h(px(30.)).flex().items_center().rounded(px(9.)).bg(th.popover).text_color(th.popover_foreground).border_1().border_color(th.border).shadow_md().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{} / {}", self.current_page() + 1, self.pages.len()))));
        // si continua a trascinare anche fuori dalla barra e dalla finestra
        let (a, b) = (cx.entity(), cx.entity());
        let hands = canvas(|_, _, _| (), move |_, _, window, _| {
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| if phase == DispatchPhase::Capture && a.read(cx).slide.is_some() {
                a.update(cx, |d, cx| if e.pressed_button == Some(MouseButton::Left) { d.slide_to(e.position.y, cx) } else { d.slide = None; cx.notify() });
                cx.stop_propagation();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| if phase == DispatchPhase::Capture && b.read(cx).slide.is_some() { b.update(cx, |d, cx| { d.slide = None; cx.notify() }) });
        }).absolute().size_0();
        Some(div().absolute().inset_0().child(track).children(note).child(hands))
    }
    /// Già in cima, o già in fondo: andare oltre non farebbe nulla.
    pub fn ends(&self) -> (bool, bool) {
        let (top, last) = (self.scroll.1, self.total - self.view_size().1 / self.zoom);
        (top <= 1.0, top >= last - 1.0)
    }
    pub fn page_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let r = self.row_of(self.current_page()).saturating_add_signed(by).min(self.rows.len().saturating_sub(1));
        self.go_to(self.rows[r].items[0].0, None);
        cx.notify();
    }
    /// Altezza raggiunta, in punti, e ingrandimento: per far scorrere insieme due documenti.
    pub fn height_at(&self) -> (f32, f32) {
        (self.scroll.1, self.zoom)
    }
    pub fn view_height(&self) -> f32 {
        self.view_size().1
    }

    /// Rettangolo a schermo di una pagina, relativo alla finestra.
    fn page_bounds(&self, row: &Row, item: (usize, f32)) -> Bounds<Pixels> {
        let (w, _) = self.view_size();
        let s = self.page_size(item.0);
        Bounds::new(
            point(self.inner.left() + px(w / 2.0 + (item.1 - self.scroll.0) * self.zoom), self.inner.top() + px((row.top + (row.height - s.1) / 2.0 - self.scroll.1) * self.zoom)),
            size(px(s.0 * self.zoom), px(s.1 * self.zoom)),
        )
    }
    pub fn geom(&self, page: usize) -> Option<PageGeom> {
        let p = &self.pages[page];
        let g = p.id.and_then(|id| self.geoms.get(&id).copied()).or_else(|| self.texts.get(&(p.doc, p.index)).map(|t| t.0.geom))?;
        Some(PageGeom { rot: (g.rot + self.turn) % 4, ..g })
    }
    /// Pagina sotto il puntatore e punto nello spazio della pagina.
    fn locate(&self, at: Point<Pixels>, clamp: bool) -> Option<(usize, (f32, f32))> {
        let mut best: Option<(f32, usize, Bounds<Pixels>)> = None;
        for row in self.visible_rows() {
            for item in &row.items {
                let b = self.page_bounds(row, *item);
                let dx = f32::from((b.left() - at.x).max(at.x - b.right())).max(0.0);
                let dy = f32::from((b.top() - at.y).max(at.y - b.bottom())).max(0.0);
                let d = dx + dy;
                if (d == 0.0 || clamp) && best.as_ref().is_none_or(|x| d < x.0) {
                    best = Some((d, item.0, b));
                }
            }
        }
        let (_, page, b) = best?;
        let g = self.geom(page)?;
        Some((page, g.to_page(f32::from(at.x - b.left()) / self.zoom, f32::from(at.y - b.top()) / self.zoom)))
    }
    fn on_page(&self, page: usize, at: Point<Pixels>) -> Option<(f32, f32)> {
        let row = &self.rows[self.row_of(page)];
        let b = self.page_bounds(row, *row.items.iter().find(|i| i.0 == page)?);
        Some(self.geom(page)?.to_page(f32::from(at.x - b.left()) / self.zoom, f32::from(at.y - b.top()) / self.zoom))
    }
    fn visible_rows(&self) -> impl Iterator<Item = &Row> {
        let y = |p: Pixels| self.scroll.1 + f32::from(p - self.inner.top()) / self.zoom;
        let (top, bottom) = (y(self.bounds.top()), y(self.bounds.bottom()));
        let a = self.rows.partition_point(|r| r.top + r.height < top);
        self.rows[a..].iter().take_while(move |r| r.top < bottom)
    }
    fn text_of(&self, page: usize) -> Option<&Arc<PageText>> {
        let p = &self.pages[page];
        self.texts.get(&(p.doc, p.index)).map(|t| &t.0)
    }

    // ---- tasselli ----

    /// Scala che fa stare la pagina intera in un solo tassello.
    fn whole(&self, page: usize, max: f32) -> u32 {
        let s = self.page_size(page);
        ((max / s.0.max(s.1).max(1.0)) * 1000.0).floor().max(1.0) as u32
    }
    fn tiles_of(&self, page: usize, scale: u32) -> Vec<Key> {
        let (p, s) = (&self.pages[page], self.page_size(page));
        let k = scale as f32 / 1000.0;
        let (w, h) = (((s.0 * k).round() as u32).max(1), ((s.1 * k).round() as u32).max(1));
        let mut out = Vec::new();
        for y in (0..h).step_by(TILE as usize) {
            for x in (0..w).step_by(TILE as usize) {
                out.push(Key { doc: p.doc, tile: Tile { page: p.index, scale, x, y, w: (w - x).min(TILE), h: (h - y).min(TILE), turn: self.turn, night: self.night, annotations: true } });
            }
        }
        out
    }
    /// Miniatura già pronta di una pagina, altrimenti la chiede.
    pub fn thumb(&self, page: usize) -> Option<Arc<RenderImage>> {
        let big = self.tiles_of(page, self.whole(page, 420.0));
        let small = self.tiles_of(page, self.whole(page, 120.0));
        self.tiles.get(&big[0]).or_else(|| self.tiles.get(&small[0])).map(|c| c.img.clone())
    }

    fn paint_list(&mut self, window: &mut Window, cx: &mut App) -> Vec<(Bounds<Pixels>, Vec<(Arc<RenderImage>, Bounds<Pixels>)>)> {
        self.frame += 1;
        let frame = self.frame;
        let sharp = ((self.zoom * window.scale_factor() * 1000.0).round() as u32).max(1);
        let settled = self.zoomed.elapsed() > Duration::from_millis(100);
        let view = self.bounds;
        let mut wanted: Vec<(Priority, Key)> = Vec::new();
        let mut out = Vec::new();
        let mut complete = true;
        let near = f32::from(view.size.height) / self.zoom;
        let (top, bottom) = (self.scroll.1, self.scroll.1 + near);
        let start = self.rows.partition_point(|r| r.top + r.height < top - near * 0.5);
        let mut visible_pages = Vec::new();
        for row in self.rows[start..].iter().take_while(|r| r.top < bottom + near) {
            for item in &row.items {
                let b = self.page_bounds(row, *item);
                let shown = b.intersects(&view);
                let mut list = Vec::new();
                let mut layer = |doc: &mut HashMap<Key, Cached>, keys: Vec<Key>, ask: Option<(Priority, Priority)>| -> bool {
                    let mut all = true;
                    for k in keys {
                        let f = self.zoom * 1000.0 / k.tile.scale as f32;
                        let r = Bounds::new(point(b.left() + px(k.tile.x as f32 * f), b.top() + px(k.tile.y as f32 * f)), size(px(k.tile.w as f32 * f), px(k.tile.h as f32 * f)));
                        let seen = r.intersects(&view);
                        if let Some(c) = doc.get_mut(&k) {
                            c.used = frame;
                            if seen {
                                list.push((c.img.clone(), r));
                            }
                        } else {
                            all &= !seen;
                            if let Some((vis, far)) = ask {
                                wanted.push((if seen { vis } else { far }, k));
                            }
                        }
                    }
                    all
                };
                let mut tiles = std::mem::take(&mut self.tiles);
                layer(&mut tiles, self.tiles_of(item.0, self.whole(item.0, 120.0)), None);
                layer(&mut tiles, self.tiles_of(item.0, self.whole(item.0, 420.0)), Some((Priority::Visible, Priority::Near)));
                // durante lo zoom resta sotto la scala precedente: nessun lampo sfocato
                if self.last_scale != sharp && self.last_scale != 0 {
                    layer(&mut tiles, self.tiles_of(item.0, self.last_scale), None);
                }
                let ok = layer(&mut tiles, self.tiles_of(item.0, sharp), settled.then_some((Priority::Visible, Priority::Near)));
                self.tiles = tiles;
                if shown {
                    complete &= ok;
                    visible_pages.push(item.0);
                    out.push((b, list));
                }
            }
        }
        if complete || self.last_scale == 0 {
            self.last_scale = sharp;
        }
        for i in self.thumbs.clone().take(40) {
            if i < self.pages.len() {
                let k = self.tiles_of(i, self.whole(i, 420.0))[0];
                match self.tiles.get_mut(&k) {
                    Some(c) => c.used = frame,
                    None => wanted.push((Priority::Near, k)),
                }
            }
        }
        // a riposo si preparano le miniature di tutto il documento: evitano le pagine bianche nei salti
        while self.next_mini < self.pages.len().min(4000) && wanted.len() < 24 {
            let k = self.tiles_of(self.next_mini, self.whole(self.next_mini, 120.0))[0];
            if !self.tiles.contains_key(&k) {
                for i in self.next_mini..(self.next_mini + 24).min(self.pages.len()) {
                    let k = self.tiles_of(i, self.whole(i, 120.0))[0];
                    if !self.tiles.contains_key(&k) {
                        wanted.push((Priority::Background, k));
                    }
                }
                break;
            }
            self.next_mini += 1;
        }
        let tx = self.tx.clone();
        self.pool.want(self.view, wanted, move |r| {
            if let Ok(p) = r {
                let (k, i, f, b) = image_of(p);
                let _ = tx.unbounded_send(Incoming::Tile(k, i, f, b));
            }
        });
        for p in visible_pages {
            self.need_text(p);
        }
        let limit = CACHE / self.share;
        if self.bytes > limit {
            let mut old: Vec<_> = self.tiles.iter().filter(|(_, c)| c.used != frame && c.bytes > 60_000).map(|(k, c)| (c.used, *k)).collect();
            old.sort_unstable_by_key(|o| o.0);
            for (_, k) in old {
                if self.bytes <= limit * 8 / 10 {
                    break;
                }
                let c = self.tiles.remove(&k).unwrap();
                self.bytes -= c.bytes;
                cx.drop_image(c.img, Some(window));
            }
        }
        out
    }
    /// Nella griglia il documento non è disegnato: le miniature si chiedono da qui.
    pub fn request_thumbs(&mut self) {
        let list: Vec<_> = self.thumbs.clone().filter(|i| *i < self.pages.len()).map(|i| self.tiles_of(i, self.whole(i, 420.0))[0]).filter(|k| !self.tiles.contains_key(k)).map(|k| (Priority::Visible, k)).collect();
        let tx = self.tx.clone();
        self.pool.want(self.view, list, move |r| {
            if let Ok(p) = r {
                let (k, i, f, b) = image_of(p);
                let _ = tx.unbounded_send(Incoming::Tile(k, i, f, b));
            }
        });
    }
    /// Legge paragrafi e immagini della pagina, una volta per versione.
    fn need_content(&mut self, page: usize, cx: &mut Context<Self>) {
        let p = self.pages[page];
        let k = (p.doc, p.index);
        let Some(id) = p.id else { return };
        if self.busy > 0 || self.content.contains_key(&k) || !self.asked_content.insert(k) {
            return;
        }
        self.apply(cx, move |e| {
            let pt = turbopdf_cos::edit::read(e.doc(), id)?;
            let blocks = pt.blocks.iter().enumerate().map(|(i, b)| {
                let (f, (lines, leading, _)) = (b.main_face(), b.measure());
                Para { rect: b.rect, text: b.text.clone(), family: f.look.family.clone(), serif: f.look.serif, mono: f.look.mono, bold: f.look.bold, italic: f.look.italic, size: f.size, color: f.rgb(), align: b.align, lines, leading, room: turbopdf_cos::edit::room(e.doc(), id, &pt, i), level: b.level() }
            }).collect();
            Ok(Content { blocks, pictures: turbopdf_cos::edit::pictures(e.doc(), id)?.into_iter().map(|p| p.rect).collect() })
        }, move |d, c, _| {
            d.asked_content.remove(&k);
            d.content.insert(k, Arc::new(c));
        });
    }
    fn content_of(&self, page: usize) -> Option<&Arc<Content>> {
        let p = &self.pages[page];
        self.content.get(&(p.doc, p.index))
    }
    /// Cambia l'immagine scelta.
    pub fn change_picture(&mut self, e: turbopdf_cos::edit::PictureEdit, cx: &mut Context<Self>) {
        let Some((page, index, _)) = self.picture.take() else { return };
        self.apply(cx, move |ed| { let p = ed.page_id(page)?; ed.run("Modifica immagine", |tx| turbopdf_cos::edit::edit_picture(tx, p, index, &e)) }, |_, _, _| ());
    }
    pub fn picture_at_work(&self) -> Option<(Page, Rect)> {
        self.picture.map(|(p, _, r)| (self.pages[p], r))
    }

    fn need_text(&mut self, page: usize) {
        let p = self.pages[page];
        let k = (p.doc, p.index);
        if let Some(t) = self.texts.get_mut(&k) {
            t.1 = self.frame;
            return;
        }
        if !self.asked.insert(k) {
            return;
        }
        let tx = self.tx.clone();
        self.pool.ask(Priority::Interactive, p.doc, Request::Text { doc: p.doc, page: p.index }, move |r| {
            if let Ok(Reply::Text(t)) = r {
                let _ = tx.unbounded_send(Incoming::Text(k, Arc::new(t)));
            }
        });
        let tx = self.tx.clone();
        self.pool.ask(Priority::Near, p.doc, Request::Links { doc: p.doc, page: p.index }, move |r| {
            if let Ok(Reply::Links(l)) = r {
                let _ = tx.unbounded_send(Incoming::Links(k, Arc::new(l)));
            }
        });
    }

    // ---- modifiche ----

    /// Esegue un'operazione sul thread di modifica e aggiorna la vista.
    pub fn apply<T: Send + 'static>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor) -> Result<T> + Send + 'static, then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        self.apply_to(None, cx, f, then)
    }
    /// `rebase`: il file in cui l'operazione salva. Viaggia con lei: tenerlo da parte lo farebbe usare da una modifica finita prima.
    fn apply_to<T: Send + 'static>(&mut self, rebase: Option<PathBuf>, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor) -> Result<T> + Send + 'static, then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        self.busy += 1;
        let (rx, family, me) = (self.edit.run(f), self.family.clone(), self.me);
        cx.spawn(async move |this, cx| {
            let r = rx.await;
            let _ = this.update(cx, |d, cx| {
                d.busy -= 1;
                if rebase.is_some() { d.saving = false }
                match r {
                    Ok(Ok((v, s))) => {
                        // le altre viste mostrano la stessa cosa
                        let twins: Vec<_> = family.borrow().iter().filter(|w| w.entity_id() != me).filter_map(|w| w.upgrade()).collect();
                        for t in twins {
                            t.update(cx, |t, cx| {
                                t.take(s.clone(), rebase.clone(), cx);
                                if rebase.is_some() && !t.modified { t.draft.forget() }
                                cx.emit(DocEvent::Changed);
                                cx.notify();
                            });
                        }
                        d.take(s, rebase, cx);
                        then(d, v, cx);
                    }
                    Ok(Err(e)) => cx.emit(DocEvent::Error(format!("{e:#}"))),
                    Err(_) => cx.emit(DocEvent::Error(t("L'operazione si è interrotta", "The operation stopped").into())),
                }
                if d.busy == 0 && d.tool == Tool::Content && let Some((page, at)) = d.again && page < d.pages.len() && let Some(c) = d.content_of(page).cloned() {
                    d.again = None;
                    if let Some((index, p)) = c.para_at(at) { cx.emit(DocEvent::EditBlock { page, index, para: p.clone() }) }
                }
                cx.emit(DocEvent::Changed);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    /// Carica commenti e struttura senza cambiare nulla.
    pub fn load_editor(&mut self, cx: &mut Context<Self>) {
        if self.pages.first().is_some_and(|p| p.id.is_none()) {
            self.apply(cx, |_| Ok(()), |_, _, _| ());
        }
    }
    fn take(&mut self, s: Snapshot, rebase: Option<PathBuf>, cx: &mut Context<Self>) {
        self.coming = false;
        self.seq = s.seq;
        // una scheda in cui si lavora non è più di passaggio
        self.temp &= !s.modified;
        self.password = s.password.clone();
        // salvare può cambiare i nomi interni delle pagine, mai il loro ordine
        let saved = rebase.is_some();
        if let Some(p) = rebase {
            self.move_to_file(p);
        }
        if let Some((ids, bytes)) = s.changed {
            let doc = self.pool.add(Source::Bytes(Arc::unwrap_or_clone(bytes)), None);
            self.minis.push(doc);
            for (i, id) in ids.into_iter().enumerate() {
                self.page_docs.insert(id, (doc, i as u32));
            }
        }
        let at = self.current_page();
        let pages: Vec<Page> = s.layout.iter().map(|p| {
            let (doc, index) = match p.original {
                Some(i) => (self.main, i),
                None => self.page_docs.get(&(p.id, p.rev)).copied().unwrap_or((self.main, 0)),
            };
            Page { doc, index, size: p.geom.size(), id: Some(p.id) }
        }).collect();
        self.geoms = s.layout.iter().map(|p| (p.id, p.geom)).collect();
        let moved = pages.len() != self.pages.len() || pages.iter().zip(&self.pages).any(|(a, b)| a.size != b.size);
        let count = pages.len();
        let changed: Vec<usize> = if count == self.pages.len() { (0..count).filter(|i| (pages[*i].doc, pages[*i].index) != (self.pages[*i].doc, self.pages[*i].index)).collect() } else { (0..count).collect() };
        if !changed.is_empty() {
            self.next_mini = 0;
            self.selection = None;
        }
        // un segno segue la sua pagina: censurare quella sbagliata sarebbe il danno peggiore
        if !saved && (!self.marks.is_empty() || !self.marks_past.is_empty()) {
            // prima di ogni modifica le pagine non hanno ancora un nome loro: si riconoscono dal posto nel file
            let to = follow(&self.pages, &pages);
            if to.iter().enumerate().any(|(i, t)| *t != Some(i)) {
                self.marks = std::mem::take(&mut self.marks).into_iter().filter_map(|(p, r)| Some(((*to.get(p)?)?, r))).collect();
                (self.marked, self.marks_past, self.marks_next) = (None, Vec::new(), Vec::new());
            }
            self.marks.retain(|m| m.0 < count);
        }
        self.pages = pages;
        self.find_again(changed, cx);
        if moved {
            self.relayout();
            self.apply_fit();
            self.go_to(at.min(self.pages.len().saturating_sub(1)), None);
        }
        // i documenti che nessuna pagina usa più si chiudono
        let live: HashSet<DocId> = self.pages.iter().map(|p| p.doc).chain([self.main]).collect();
        self.minis.retain(|m| live.contains(m) || { self.pool.remove(*m); false });
        self.page_docs.retain(|_, v| live.contains(&v.0));
        self.texts.retain(|k, _| live.contains(&k.0));
        self.content.retain(|k, _| live.contains(&k.0));
        self.asked_content.clear();
        self.asked.retain(|k| live.contains(&k.0));
        let dead: Vec<Key> = self.tiles.keys().filter(|k| !live.contains(&k.doc)).copied().collect();
        for k in dead {
            let c = self.tiles.remove(&k).unwrap();
            self.bytes -= c.bytes;
            cx.drop_image(c.img, None);
        }
        (self.modified, self.undo, self.redo, self.comments, self.signed) = (s.modified, s.undo, s.redo, s.comments, s.signed);
        (self.rewrites, self.fields, self.locked) = (s.rewrites, s.fields, s.locked);
        (self.outline, self.attachments, self.layers, self.properties) = (s.outline, s.attachments, s.layers, Some(s.properties));
        self.changes += 1;
        if self.selected.is_some_and(|(_, id)| !self.comments.iter().any(|c| c.1.id == id)) {
            self.selected = None;
        }
    }
    /// Cambia i segni da censurare, ricordando com'erano.
    pub fn set_marks(&mut self, new: Vec<(usize, Rect)>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.marks, new);
        self.marks_past.push((self.undo_name(), old));
        self.marks_next.clear();
        self.marked = None;
        cx.emit(DocEvent::Changed);
        cx.notify();
    }
    /// Aggiunge segni, senza ripetere quelli che ci sono già.
    pub fn add_marks(&mut self, more: impl IntoIterator<Item = (usize, Rect)>, cx: &mut Context<Self>) -> usize {
        let mut v = self.marks.clone();
        let close = |a: &Rect, b: &Rect| [(a.l, b.l), (a.r, b.r), (a.t, b.t), (a.b, b.b)].iter().all(|(a, b)| (a - b).abs() < 0.1);
        for m in more { if !v.iter().any(|x| x.0 == m.0 && close(&x.1, &m.1)) { v.push(m) } }
        let n = v.len() - self.marks.len();
        if n > 0 { self.set_marks(v, cx) }
        n
    }
    pub fn unmark(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.marks.len() { return }
        let mut v = self.marks.clone();
        v.remove(i);
        self.set_marks(v, cx);
    }
    /// Dopo la censura i segni non servono più, nemmeno ad «Annulla».
    pub fn drop_marks(&mut self) {
        self.marks.clear();
        (self.marked, self.marks_past, self.marks_next) = (None, Vec::new(), Vec::new());
    }
    fn undo_name(&self) -> Option<String> { self.undo.as_ref().map(|s| s.to_string()) }
    fn mark_undo(&self) -> bool { self.marks_past.last().is_some_and(|x| x.0 == self.undo_name()) }
    pub fn can_undo(&self) -> bool { self.undo.is_some() || self.mark_undo() }
    pub fn can_redo(&self) -> bool { self.redo.is_some() || !self.marks_next.is_empty() }
    fn mark_at(&self, page: usize, at: (f32, f32)) -> Option<usize> {
        self.marks.iter().rposition(|m| m.0 == page && m.1.contains(at.0, at.1))
    }
    /// Riquadro sulla finestra del segno scelto.
    pub fn marked_box(&self) -> Option<Bounds<Pixels>> {
        let (page, r) = self.marks.get(self.marked?)?;
        self.on_screen(*page, r).filter(|r| r.intersects(&self.bounds))
    }
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.mark_undo() && let Some((_, old)) = self.marks_past.pop() {
            self.marks_next.push(std::mem::replace(&mut self.marks, old));
            self.marked = None;
            cx.emit(DocEvent::Changed);
            return cx.notify();
        }
        self.apply(cx, |e| Ok(e.undo()), |_, _, _| ());
    }
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.marks_next.pop() {
            let old = std::mem::replace(&mut self.marks, next);
            self.marks_past.push((self.undo_name(), old));
            self.marked = None;
            cx.emit(DocEvent::Changed);
            return cx.notify();
        }
        self.apply(cx, |e| Ok(e.redo()), |_, _, _| ());
    }
    /// Salva; dopo una riscrittura il file aperto dal motore è un altro.
    pub fn save(&mut self, to: Option<PathBuf>, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let to = to.unwrap_or_else(|| self.path.clone());
        let target = to.clone();
        self.saving = true;
        // le modifiche fatte fra adesso e la risposta non sono nel file: contano per la copia di recupero
        self.apply_to(Some(to), cx, move |e| {
            let broken = e.is_signed() && e.save_kind() == turbopdf_cos::SaveKind::Incremental && !e.origin_intact();
            let k = e.save_kind();
            e.save(&target, k).map(|_| broken)
        }, move |d, broken, cx| {
            if !d.modified { d.draft.forget() }
            cx.emit(DocEvent::Toast(format!("{} {}", t("Salvato", "Saved"), d.name())));
            if broken { cx.emit(DocEvent::Error(t("L'originale firmato era cambiato: nella copia la firma non è più valida.", "The signed original had changed: the signature is no longer valid in the copy.").into())) }
            if !d.marks.is_empty() { cx.emit(DocEvent::Warn(format!("{} {}", d.marks.len(), t("aree segnate ma non censurate: nel file salvato il contenuto c'è ancora. Usa «Applica la censura».", "areas marked but not redacted: their content is still in the saved file. Use “Apply redaction”.")))) }
            then(d, cx);
        });
    }
    /// Dopo un salvataggio ogni pagina sta nel file nuovo, alla sua posizione, con gli stessi pixel di prima:
    /// tasselli e testo già pronti cambiano solo indirizzo.
    fn move_to_file(&mut self, path: PathBuf) {
        self.from = None;
        let old = std::mem::replace(&mut self.main, self.pool.add(Source::File(path.to_string_lossy().into_owned()), self.password.clone()));
        let main = self.main;
        let map: HashMap<(DocId, u32), u32> = self.pages.iter().enumerate().map(|(i, p)| ((p.doc, p.index), i as u32)).collect();
        for (i, p) in self.pages.iter_mut().enumerate() {
            (p.doc, p.index) = (main, i as u32);
        }
        self.tiles = std::mem::take(&mut self.tiles).into_iter().map(|(mut k, v)| { if let Some(i) = map.get(&(k.doc, k.tile.page)) { (k.doc, k.tile.page) = (main, *i) } (k, v) }).collect();
        self.texts = std::mem::take(&mut self.texts).into_iter().map(|(k, v)| (map.get(&k).map_or(k, |i| (main, *i)), v)).collect();
        self.links.clear();
        self.content.clear();
        self.asked.clear();
        self.page_docs.clear();
        self.pool.remove(old);
        self.size = std::fs::metadata(&path).map_or(0, |m| m.len());
        self.path = path;
    }
    pub fn annotate(&mut self, page: usize, shape: Shape, text: String, cx: &mut Context<Self>) {
        // la firma ha un inchiostro suo: non deve cambiare il colore scelto per i commenti
        let pen = if self.tool == Tool::Signature { Pen { color: [0.08, 0.13, 0.24], opacity: 1.0, width: 1.6 } } else { self.pen.clone() };
        let (pen, author) = (pen, engine::settings(cx).author.clone());
        self.apply(cx, move |e| { let id = e.page_id(page)?; e.annotate(id, &shape, &pen, &text, &author) }, move |d, id, _| {
            if !matches!(d.tool, Tool::Highlight | Tool::Underline | Tool::Strike | Tool::Squiggly | Tool::Ink) {
                d.selected = Some((page, id));
                d.tool = Tool::Select;
            }
        });
    }
    /// Il commento scelto prende il colore, lo spessore e l'opacità della penna.
    pub fn restyle_selected(&mut self, cx: &mut Context<Self>) {
        let Some((page, id)) = self.selected else { return };
        let pen = self.pen.clone();
        self.apply(cx, move |e| { let p = e.page_id(page)?; e.run("Cambia aspetto", |tx| turbopdf_cos::annot::restyle(tx, p, id, &pen)) }, move |d, id, _| d.selected = Some((page, id)));
    }
    /// Testi da leggere ad alta voce: la selezione, oppure le pagine da quella che si vede in poi.
    pub fn to_read(&self) -> (usize, Box<dyn Iterator<Item = String> + Send>) {
        if let Some(s) = self.selected_text() { return (self.current_page(), Box::new(std::iter::once(s))) }
        let (from, pool) = (self.current_page(), self.pool.clone());
        let list: Vec<(DocId, u32)> = self.pages[from..].iter().map(|p| (p.doc, p.index)).collect();
        (from, Box::new(list.into_iter().map(move |(d, i)| pool.text(d, i).map(|t| t.all()).unwrap_or_default())))
    }
    pub fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.marked { return self.unmark(i, cx) }
        if self.picture.is_some() {
            return self.change_picture(turbopdf_cos::edit::PictureEdit::Delete, cx);
        }
        if let Some((page, id)) = self.selected.take() {
            self.apply(cx, move |e| { let p = e.page_id(page)?; e.run("Elimina commento", |tx| turbopdf_cos::annot::remove(tx, p, id)) }, |_, _, _| ());
        }
    }

    // ---- testo e ricerca ----

    fn ordered(&self) -> Option<((usize, usize), (usize, usize))> {
        self.selection.map(|(a, b)| if a <= b { (a, b) } else { (b, a) })
    }
    fn range_on(&self, page: usize) -> Option<Range<usize>> {
        let (a, b) = self.ordered()?;
        if page < a.0 || page > b.0 {
            return None;
        }
        let n = self.text_of(page)?.chars.len();
        let r = if page == a.0 { a.1 } else { 0 }..if page == b.0 { (b.1 + 1).min(n) } else { n };
        (!r.is_empty()).then_some(r)
    }
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.ordered()?;
        let s: Vec<String> = (a.0..=b.0).filter_map(|p| Some(self.text_of(p)?.text(self.range_on(p)?))).collect();
        (!s.is_empty()).then(|| s.join("\n"))
    }
    pub fn select_page(&mut self, cx: &mut Context<Self>) {
        let p = self.current_page();
        if let Some(n) = self.text_of(p).map(|t| t.chars.len()).filter(|n| *n > 0) {
            self.selection = Some(((p, 0), (p, n - 1)));
            cx.notify();
        }
    }
    pub fn copy(&self, cx: &mut Context<Self>) {
        if let Some(s) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(s));
            cx.emit(DocEvent::Toast(t("Testo copiato", "Text copied").into()));
        }
    }
    pub fn mark_selection(&mut self, tool: Tool, cx: &mut Context<Self>) {
        let Some((a, b)) = self.ordered() else { return };
        if tool == Tool::RedactText {
            let more: Vec<_> = (a.0..=b.0).filter_map(|page| Some((page, self.text_of(page)?.rects(self.range_on(page)?)))).flat_map(|(page, r)| r.into_iter().map(move |r| (page, r))).collect();
            self.add_marks(more, cx);
            self.selection = None;
            cx.emit(DocEvent::Changed);
            return;
        }
        for page in a.0..=b.0 {
            let Some(rects) = self.range_on(page).and_then(|r| Some(self.text_of(page)?.rects(r))).filter(|r| !r.is_empty()) else { continue };
            let shape = match tool {
                Tool::Underline => Shape::Underline(rects),
                Tool::Strike => Shape::Strike(rects),
                Tool::Squiggly => Shape::Squiggly(rects),
                _ => Shape::Highlight(rects),
            };
            self.annotate(page, shape, String::new(), cx);
        }
        self.selection = None;
    }

    pub fn find(&mut self, query: String, options: FindOptions, cx: &mut Context<Self>) {
        let g = self.search.generation + 1;
        self.search = Search { query: query.clone(), options, generation: g, running: !query.trim().is_empty(), ..Search::default() };
        cx.emit(DocEvent::Changed);
        cx.notify();
        if !self.search.running {
            return;
        }
        let (pool, pages, tx, start) = (self.pool.clone(), self.pages.clone(), self.tx.clone(), self.current_page());
        cx.background_executor()
            .spawn(async move {
                // si parte dalla pagina che si sta guardando
                let n = pages.len();
                let mut late = Vec::new();
                for k in 0..n {
                    let i = (start + k) % n;
                    let Ok(t) = pool.text(pages[i].doc, pages[i].index) else { continue };
                    let hits = hits(i, &t, &query, options);
                    if i < start { late.extend(hits) } else if !hits.is_empty() && tx.unbounded_send(Incoming::Hits(g, hits)).is_err() { return }
                }
                if !late.is_empty() {
                    let _ = tx.unbounded_send(Incoming::Hits(g, late));
                }
                let _ = tx.unbounded_send(Incoming::SearchDone(g));
            })
            .detach();
    }
    /// Una pagina modificata può contenere altre parole: si rileggono solo quelle cambiate.
    fn find_again(&mut self, changed: Vec<usize>, cx: &mut Context<Self>) {
        if changed.is_empty() || self.search.query.trim().is_empty() {
            return;
        }
        let n = self.pages.len();
        self.search.hits.retain(|h| h.page < n);
        self.search.current = self.search.current.filter(|c| *c < self.search.hits.len());
        let (pool, tx, g, query, options) = (self.pool.clone(), self.tx.clone(), self.search.generation, self.search.query.clone(), self.search.options);
        let pages: Vec<(usize, Page)> = changed.into_iter().map(|i| (i, self.pages[i])).collect();
        cx.background_executor()
            .spawn(async move {
                let hits = pages.iter().filter_map(|(i, p)| Some((*i, pool.text(p.doc, p.index).ok()?))).flat_map(|(i, t)| hits(i, &t, &query, options)).collect();
                let _ = tx.unbounded_send(Incoming::HitsAgain(g, pages.iter().map(|p| p.0).collect(), hits));
            })
            .detach();
    }
    fn show_hit(&mut self) {
        if let Some(h) = self.search.current.and_then(|i| self.search.hits.get(i)) {
            let (page, y) = (h.page, h.rects.first().map(|r| r.t));
            self.go_to(page, y.map(|y| y + self.view_size().1 / self.zoom * 0.3));
        }
    }
    pub fn step_hit(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.search.hits.len() as isize;
        if n > 0 {
            self.search.current = Some((self.search.current.map_or(0, |c| c as isize + by)).rem_euclid(n) as usize);
            self.show_hit();
            cx.emit(DocEvent::Changed);
            cx.notify();
        }
    }
    pub fn pick_hit(&mut self, i: usize, cx: &mut Context<Self>) {
        self.search.current = Some(i);
        self.show_hit();
        cx.notify();
    }

    // ---- puntatore ----

    fn link_at(&self, page: usize, at: (f32, f32)) -> Option<LinkTarget> {
        let p = &self.pages[page];
        self.links.get(&(p.doc, p.index))?.iter().rev().find(|l| l.rect.contains(at.0, at.1)).map(|l| l.target.clone())
    }
    fn comment_at(&self, page: usize, at: (f32, f32)) -> Option<&Info> {
        self.comments.iter().rev().find(|(p, i)| *p as usize == page && i.rect.inflate(2.0).contains(at.0, at.1)).map(|c| &c.1)
    }

    fn field_at(&self, page: usize, at: (f32, f32)) -> Option<(usize, usize)> {
        self.fields.iter().enumerate().find_map(|(i, f)| f.widgets.iter().position(|w| w.page == page && w.rect.contains(at.0, at.1)).map(|w| (i, w)))
    }
    /// Riquadro di pagina nelle coordinate della finestra.
    pub fn on_screen(&self, page: usize, r: &Rect) -> Option<Bounds<Pixels>> {
        let row = &self.rows[self.row_of(page)];
        let b = self.page_bounds(row, *row.items.iter().find(|i| i.0 == page)?);
        let v = self.geom(page)?.rect_to_view(r);
        Some(Bounds::new(point(b.left() + px(v.0 * self.zoom), b.top() + px(v.1 * self.zoom)), size(px(v.2 * self.zoom), px(v.3 * self.zoom))))
    }
    pub fn origin(&self) -> Point<Pixels> {
        self.bounds.origin
    }
    pub fn set_field(&mut self, name: String, value: String, cx: &mut Context<Self>) {
        self.apply(cx, move |e| e.fill(&[(name, value)]), |_, _, _| ());
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.writing {
            cx.emit(DocEvent::Leave);
            // il clic che chiude un testo ne apre un altro solo mentre si modifica: altrove aggiungerebbe oggetti per sbaglio
            if self.tool != Tool::Content { return }
        }
        let pan = Drag::Pan { from: e.position, scroll: self.scroll };
        if e.button == MouseButton::Middle || self.tool == Tool::Hand {
            self.drag = Some(pan);
            return;
        }
        let Some((page, at)) = self.locate(e.position, false) else {
            (self.selection, self.selected, self.marked) = (None, None, None);
            self.drag = Some(pan);
            cx.notify();
            return;
        };
        // un segno da censurare si sceglie anche con gli strumenti che ne fanno altri
        self.marked = matches!(self.tool, Tool::Select | Tool::RedactText | Tool::RedactArea).then(|| self.mark_at(page, at)).flatten();
        if self.marked.is_some() {
            (self.selection, self.selected) = (None, None);
            cx.emit(DocEvent::Changed);
            return cx.notify();
        }
        if matches!(self.tool, Tool::Select) && let Some((i, w)) = self.field_at(page, at) {
            let f = &self.fields[i];
            match &f.kind {
                Kind::Check | Kind::Radio => {
                    let on = f.widgets[w].on.clone();
                    let v = if f.value == on && f.kind == Kind::Check { "Off".to_string() } else { on };
                    self.set_field(f.name.clone(), v, cx);
                }
                Kind::Text { .. } | Kind::Choice { .. } if !f.read_only => {
                    if let Some(b) = self.on_screen(page, &f.widgets[w].rect) {
                        cx.emit(DocEvent::Field { index: i, at: b });
                    }
                }
                _ => {}
            }
            return;
        }
        match self.tool {
            Tool::Select => {
                if let Some((p, id)) = self.selected && p == page && let Some(r) = self.comments.iter().find(|c| c.1.id == id).map(|c| c.1.rect) {
                    let k = 8.0 / self.zoom;
                    let corner = (at.0 - r.r).abs() < k && (at.1 - r.b).abs() < k;
                    if corner || r.contains(at.0, at.1) {
                        if e.click_count == 2 {
                            self.edit_comment(page, id, cx);
                        } else {
                            self.drag = Some(Drag::Move { page, id, start: at, rect: r, resize: corner, now: r });
                        }
                        return;
                    }
                }
                self.selected = None;
                if let Some(target) = self.link_at(page, at) {
                    match target {
                        LinkTarget::Page(p, y) => {
                            // le destinazioni si riferiscono alle pagine del file di partenza
                            let to = self.pages.iter().position(|q| q.doc == self.pages[page].doc && q.index == p).unwrap_or(p as usize);
                            self.jump(to, y, cx)
                        }
                        LinkTarget::Uri(u) => cx.emit(DocEvent::OpenUri(u)),
                    }
                    return;
                }
                if let Some(id) = self.comment_at(page, at).map(|c| c.id) {
                    self.selected = Some((page, id));
                    if e.click_count == 2 {
                        self.edit_comment(page, id, cx);
                    }
                    cx.notify();
                    return;
                }
                let hit = self.text_of(page).and_then(|t| Some((t.hit(at.0, at.1)?, t.clone())));
                match hit {
                    Some((i, t)) if e.click_count == 2 => {
                        let w = t.word(i);
                        self.selection = Some(((page, w.start), (page, w.end - 1)));
                    }
                    Some((i, t)) if e.click_count >= 3 => {
                        // tutta la riga
                        let nl = |c: &turbopdf_core::Char| c.c == '\n' || c.c == '\r';
                        let a = t.chars[..i].iter().rposition(nl).map_or(0, |p| p + 1);
                        let b = t.chars[i..].iter().position(nl).map_or(t.chars.len(), |p| i + p);
                        self.selection = Some(((page, a), (page, b.max(a + 1) - 1)));
                    }
                    Some((i, _)) if e.modifiers.shift && self.selection.is_some() => self.selection = self.selection.map(|s| (s.0, (page, i))),
                    Some((i, _)) => {
                        self.selection = Some(((page, i), (page, i)));
                        self.drag = Some(Drag::Text);
                    }
                    None => {
                        self.selection = None;
                        self.drag = Some(pan);
                    }
                }
            }
            Tool::Content => {
                if let Some((p, i, r)) = self.picture && p == page {
                    let k = 8.0 / self.zoom;
                    let corner = (at.0 - r.r).abs() < k && (at.1 - r.b).abs() < k;
                    if corner || r.contains(at.0, at.1) {
                        self.drag = Some(Drag::Picture { page, index: i, start: at, rect: r, resize: corner, now: r });
                        return;
                    }
                }
                self.picture = None;
                let Some(c) = self.content_of(page).cloned().filter(|_| self.busy == 0) else { self.again = Some((page, at)); return };
                // un paragrafo sopra una figura vince: è più piccolo
                if let Some((i, b)) = c.para_at(at) {
                    cx.emit(DocEvent::EditBlock { page, index: i, para: b.clone() });
                } else if let Some((i, r)) = c.pictures.iter().enumerate().rev().find(|(_, r)| r.contains(at.0, at.1)) {
                    self.picture = Some((page, i, *r));
                    cx.emit(DocEvent::Changed);
                }
            }
            tool if tool.marks_text() => {
                if let Some(i) = self.text_of(page).and_then(|t| t.nearest(at.0, at.1)) {
                    self.selection = Some(((page, i), (page, i)));
                    self.drag = Some(Drag::Text);
                }
            }
            Tool::Note => cx.emit(DocEvent::AskText { page, shape: Shape::Note(at.0, at.1) }),
            Tool::Area => {
                if let Some(Drag::Shape { page: p, points }) = &mut self.drag && *p == page {
                    if e.click_count == 2 {
                        self.finish_area(cx);
                    } else {
                        points.push(at);
                    }
                } else {
                    self.drag = Some(Drag::Shape { page, points: vec![at, at] });
                }
            }
            _ => self.drag = Some(Drag::Shape { page, points: vec![at, at] }),
        }
        cx.notify();
    }
    /// Il tasto destro sceglie ciò che sta sotto: il menu parla di quello.
    fn right_click(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let hit = self.locate(at, false);
        self.under = hit;
        self.marked = hit.and_then(|(page, p)| self.mark_at(page, p));
        if self.marked.is_some() { self.selected = None } else if let Some((page, p)) = hit {
            if let Some(id) = self.comment_at(page, p).map(|c| c.id) {
                self.selected = Some((page, id));
            } else {
                self.selected = None;
            }
        }
        cx.emit(DocEvent::Changed);
        cx.notify();
    }
    /// Nota nel punto in cui si è premuto il tasto destro.
    pub fn note_here(&mut self, cx: &mut Context<Self>) {
        if let Some((page, at)) = self.under { cx.emit(DocEvent::AskText { page, shape: Shape::Note(at.0, at.1) }) }
    }
    pub fn edit_comment(&mut self, page: usize, id: ObjectId, cx: &mut Context<Self>) {
        if let Some(c) = self.comments.iter().find(|c| c.1.id == id) {
            cx.emit(DocEvent::EditComment { page, id, text: c.1.contents.clone() });
        }
    }
    /// Sposta o ridimensiona di 6 punti il commento o l'immagine scelti. `false` se non c'è nulla di scelto.
    pub fn nudge(&mut self, x: f32, y: f32, resize: bool, cx: &mut Context<Self>) -> bool {
        const STEP: f32 = 6.0;
        let change = |r: Rect| if resize { Rect { r: (r.r + x * STEP).max(r.l + 8.0), b: (r.b + y * STEP).min(r.t - 8.0), ..r } } else { r.shift(x * STEP, y * STEP) };
        if let Some((page, index, r)) = self.picture {
            let to = change(r);
            self.picture = Some((page, index, to));
            self.apply(cx, move |ed| { let p = ed.page_id(page)?; ed.run("Sposta immagine", |tx| turbopdf_cos::edit::edit_picture(tx, p, index, &turbopdf_cos::edit::PictureEdit::Move(to))) }, move |d, _, _| d.picture = Some((page, index, to)));
            return true;
        }
        let Some((page, id)) = self.selected else { return false };
        let Some(r) = self.comments.iter().find(|c| c.1.id == id).map(|c| c.1.rect) else { return false };
        let to = change(r);
        // subito, senza aspettare il motore: la freccia successiva deve partire da qui
        if let Some(c) = self.comments.iter_mut().find(|c| c.1.id == id) { c.1.rect = to }
        self.apply(cx, move |e| { let p = e.page_id(page)?; e.run("Sposta commento", |tx| turbopdf_cos::annot::set_rect(tx, p, id, to)) }, |_, _, _| ());
        true
    }
    /// Invio mette l'oggetto dello strumento al centro di ciò che si vede: poi lo si sposta con le frecce.
    pub fn place_here(&mut self, cx: &mut Context<Self>) {
        if self.tool.marks_text() || matches!(self.tool, Tool::Select | Tool::Hand | Tool::Content | Tool::Ink | Tool::Snapshot | Tool::Crop | Tool::ReadArea | Tool::RedactArea | Tool::Area) { return }
        let c = self.inner.center();
        let Some((page, at)) = self.locate(c, true) else { return };
        if self.tool == Tool::Note { return cx.emit(DocEvent::AskText { page, shape: Shape::Note(at.0, at.1) }) }
        self.finish_shape(page, vec![at; 2], cx);
    }
    pub fn finish_area(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_none() { return self.place_here(cx) }
        if let Some(Drag::Shape { page, mut points }) = self.drag.take() {
            points.pop();
            if points.len() > 2 {
                let (k, unit) = self.per_point.clone();
                self.annotate(page, Shape::Area { points, per_point: k, unit }, String::new(), cx);
            }
        }
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            // prima si lascia il segno, poi lo strumento
        } else if self.drag.is_none() && self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else if self.drag.take().is_none() && self.selection.take().is_none() && self.selected.take().is_none() {
            self.tool = Tool::Select;
        }
        cx.emit(DocEvent::Changed);
        cx.notify();
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button.is_none() { self.aim(e.position, cx) }
        if e.pressed_button.is_none() && !matches!((&self.drag, self.tool), (Some(Drag::Shape { .. }), Tool::Area)) {
            // il rilascio può essere avvenuto fuori dalla finestra
            if self.drag.is_some() {
                self.drag = None;
                cx.notify();
            }
            return;
        }
        let mut drag = self.drag.take();
        match &mut drag {
            Some(Drag::Pan { from, scroll }) => {
                self.scroll = (scroll.0 - f32::from(e.position.x - from.x) / self.zoom, scroll.1 - f32::from(e.position.y - from.y) / self.zoom);
                self.clamp();
            }
            Some(Drag::Text) => {
                // vicino ai bordi la pagina scorre da sola
                let (t, b) = (e.position.y - self.bounds.top(), self.bounds.bottom() - e.position.y);
                if t < px(24.0) { self.scroll.1 -= 14.0 / self.zoom } else if b < px(24.0) { self.scroll.1 += 14.0 / self.zoom }
                self.clamp();
                if let Some((page, at)) = self.locate(e.position, true) && let Some(i) = self.text_of(page).and_then(|t| t.nearest(at.0, at.1)) {
                    self.selection = self.selection.map(|s| (s.0, (page, i)));
                }
            }
            Some(Drag::Shape { page, points }) => {
                if let Some(mut at) = self.on_page(*page, e.position) {
                    let a = points[0];
                    if e.modifiers.shift && points.len() == 2 {
                        // con Maiusc: linee a 45° e forme regolari
                        let (dx, dy) = (at.0 - a.0, at.1 - a.1);
                        at = if matches!(self.tool, Tool::Line | Tool::Arrow | Tool::Distance) {
                            let step = std::f32::consts::FRAC_PI_4;
                            let (ang, len) = ((dy.atan2(dx) / step).round() * step, dx.hypot(dy));
                            (a.0 + len * ang.cos(), a.1 + len * ang.sin())
                        } else {
                            let m = dx.abs().max(dy.abs());
                            (a.0 + m * dx.signum(), a.1 + m * dy.signum())
                        };
                    }
                    if self.tool == Tool::Ink { points.push(at) } else if let Some(l) = points.last_mut() { *l = at }
                }
            }
            Some(Drag::Move { page, start, rect, resize, now, .. } | Drag::Picture { page, start, rect, resize, now, .. }) => {
                if let Some(at) = self.on_page(*page, e.position) {
                    let (dx, dy) = (at.0 - start.0, at.1 - start.1);
                    *now = if *resize { Rect { r: (rect.r + dx).max(rect.l + 6.0), b: (rect.b + dy).min(rect.t - 6.0), ..*rect } } else { rect.shift(dx, dy) };
                }
            }
            None => return,
        }
        self.drag = drag;
        cx.notify();
    }

    /// Il puntatore dice che cosa farebbe un clic, e ciò che toccherebbe si illumina.
    fn aim(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        use CursorStyle::*;
        let k = 8.0 / self.zoom;
        let corner = |r: &Rect, p: (f32, f32)| (p.0 - r.r).abs() < k && (p.1 - r.b).abs() < k;
        let (cursor, hover) = match self.locate(at, false) {
            _ if self.tool == Tool::Hand => (OpenHand, None),
            None => (Arrow, None),
            Some((page, p)) if matches!(self.tool, Tool::Select | Tool::RedactText | Tool::RedactArea) && self.mark_at(page, p).is_some() => (PointingHand, self.mark_at(page, p).map(|i| self.marks[i])),
            Some((page, p)) => match self.tool {
                Tool::Select => {
                    if let Some((i, w)) = self.field_at(page, p) {
                        let f = &self.fields[i];
                        (if f.read_only { OperationNotAllowed } else if matches!(f.kind, Kind::Text { .. }) { IBeam } else { PointingHand }, Some((page, f.widgets[w].rect)))
                    } else if let Some(r) = self.selected.filter(|s| s.0 == page).and_then(|s| self.comments.iter().find(|c| c.1.id == s.1)).map(|c| c.1.rect).filter(|r| corner(r, p) || r.contains(p.0, p.1)) {
                        (if corner(&r, p) { ResizeUpLeftDownRight } else { OpenHand }, None)
                    } else if let Some(r) = self.link_rect(page, p) {
                        (PointingHand, Some((page, r)))
                    } else if let Some(c) = self.comment_at(page, p) {
                        (PointingHand, Some((page, c.rect)))
                    } else if self.text_of(page).is_some_and(|t| t.hit(p.0, p.1).is_some()) {
                        (IBeam, None)
                    } else { (Arrow, None) }
                }
                Tool::Content => {
                    let c = self.content_of(page);
                    if let Some((_, _, r)) = self.picture.filter(|x| x.0 == page && (corner(&x.2, p) || x.2.contains(p.0, p.1))) {
                        (if corner(&r, p) { ResizeUpLeftDownRight } else { OpenHand }, None)
                    } else if let Some((_, b)) = c.and_then(|c| c.para_at(p)) {
                        (IBeam, Some((page, b.rect.inflate(1.5))))
                    } else if let Some(r) = c.and_then(|c| c.pictures.iter().rev().find(|r| r.contains(p.0, p.1))) {
                        (PointingHand, Some((page, *r)))
                    } else { (Arrow, None) }
                }
                t if t.marks_text() => (IBeam, None),
                Tool::AddText | Tool::Text => (IBeam, None),
                _ => (Crosshair, None),
            },
        };
        if (self.pointer, self.hover) != ((cursor, self.tool), hover) {
            (self.pointer, self.hover) = ((cursor, self.tool), hover);
            cx.notify();
        }
    }
    fn link_rect(&self, page: usize, at: (f32, f32)) -> Option<Rect> {
        let p = &self.pages[page];
        self.links.get(&(p.doc, p.index))?.iter().rev().find(|l| l.rect.contains(at.0, at.1)).map(|l| l.rect)
    }
    /// Riquadro sulla finestra del testo scelto, quando non lo si sta ancora scegliendo.
    pub fn selection_box(&self) -> Option<Bounds<Pixels>> {
        if self.drag.is_some() || self.tool != Tool::Select { return None }
        let (a, b) = self.ordered()?;
        (a.0..=b.0).filter_map(|p| { let r = self.text_of(p)?.rects(self.range_on(p)?).into_iter().reduce(|a, b| a.union(&b))?; self.on_screen(p, &r) }).find(|r| r.intersects(&self.bounds)).map(|r| r.intersect(&self.bounds))
    }
    pub fn selected_box(&self) -> Option<Bounds<Pixels>> {
        if self.drag.is_some() { return None }
        let (page, id) = self.selected?;
        let r = self.comments.iter().find(|c| c.1.id == id)?.1.rect;
        self.on_screen(page, &r).filter(|r| r.intersects(&self.bounds))
    }
    pub fn view(&self) -> Bounds<Pixels> {
        self.inner
    }
    pub fn scroll_view(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        self.wheel(e, cx);
    }
    /// Colore del foglio attorno a un riquadro, dalla miniatura: chi scrive su un fondo colorato non vede una toppa bianca.
    pub fn paper(&self, page: usize, r: &Rect) -> Hsla {
        (|| {
            let (img, g) = (self.thumb(page)?, self.geom(page)?);
            let (w, h) = (img.size(0).width.0 as usize, img.size(0).height.0 as usize);
            let (v, s, b) = (g.rect_to_view(&r.inflate(3.0)), g.size(), img.as_bytes(0)?);
            let px = |x: f32, y: f32| { let (x, y) = (((x / s.0 * w as f32) as usize).min(w - 1), ((y / s.1 * h as f32) as usize).min(h - 1)); let i = (y * w + x) * 4; Some([*b.get(i)?, *b.get(i + 1)?, *b.get(i + 2)?]) };
            // l'angolo più chiaro: gli altri possono cadere su una lettera vicina
            let c = [(v.0, v.1), (v.0 + v.2, v.1), (v.0, v.1 + v.3), (v.0 + v.2, v.1 + v.3)].into_iter().filter_map(|(x, y)| px(x.max(0.0), y.max(0.0))).max_by_key(|c| c.iter().map(|x| *x as u32).sum::<u32>())?;
            Some(Rgba { r: c[2] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[0] as f32 / 255.0, a: 1.0 }.into())
        })().unwrap_or(white())
    }
    /// Trova un paragrafo anche se una modifica appena confermata ha cambiato l'ordine.
    pub fn find_para(e: &Editor, page: ObjectId, index: usize, old: &str) -> Result<usize> {
        let b = turbopdf_cos::edit::read(e.doc(), page)?.blocks;
        if b.get(index).is_some_and(|b| b.text == old) { return Ok(index) }
        b.iter().position(|b| b.text == old).context(t("il paragrafo è cambiato: riaprilo e riprova", "the paragraph has changed: open it again"))
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.tool == Tool::Area && matches!(self.drag, Some(Drag::Shape { .. })) {
            return;
        }
        match self.drag.take() {
            Some(Drag::Text) if self.tool.marks_text() => self.mark_selection(self.tool, cx),
            Some(Drag::Text) if self.selection.is_some_and(|(a, b)| a == b) => self.selection = None,
            Some(Drag::Move { page, id, rect, now, .. }) if rect != now => {
                self.apply(cx, move |e| { let p = e.page_id(page)?; e.run("Sposta commento", |tx| turbopdf_cos::annot::set_rect(tx, p, id, now)) }, |_, _, _| ());
            }
            Some(Drag::Picture { page, index, rect, now, resize, .. }) if rect != now => {
                // trascinando l'angolo le proporzioni restano
                let now = if resize { let k = now.w() / rect.w(); Rect { r: rect.l + rect.w() * k, b: rect.t - rect.h() * k, ..rect } } else { now };
                self.picture = Some((page, index, now));
                self.apply(cx, move |e| { let p = e.page_id(page)?; e.run("Sposta immagine", |tx| turbopdf_cos::edit::edit_picture(tx, p, index, &turbopdf_cos::edit::PictureEdit::Move(now))) }, |_, _, _| ());
            }
            Some(Drag::Shape { page, points }) => self.finish_shape(page, points, cx),
            _ => {}
        }
        cx.notify();
    }
    fn finish_shape(&mut self, page: usize, points: Vec<(f32, f32)>, cx: &mut Context<Self>) {
        let (a, b) = (points[0], points[points.len() - 1]);
        let mut rect = Rect::new(a.0, a.1, b.0, b.1);
        let tiny = (a.0 - b.0).hypot(a.1 - b.1) < 4.0;
        // un clic senza trascinare vale una misura ragionevole
        let default = |w: f32, h: f32| self.geom(page).map(|g| { let v = g.to_view(a.0, a.1); g.rect_to_page(v.0, v.1, w, h) }).unwrap_or(Rect::new(a.0, a.1, b.0, b.1));
        // un clic, o Invio, bastano: trascinare serve solo a scegliere la misura
        let (tiny, b) = if tiny && matches!(self.tool, Tool::Square | Tool::Circle | Tool::Line | Tool::Arrow | Tool::Distance | Tool::LinkArea) {
            rect = default(160.0, if matches!(self.tool, Tool::Square | Tool::Circle) { 90.0 } else { 24.0 });
            (false, if matches!(self.tool, Tool::Line | Tool::Arrow | Tool::Distance) { (a.0 + 120.0, a.1) } else { b })
        } else { (tiny, b) };
        match self.tool {
            Tool::Ink if points.len() > 2 => self.annotate(page, Shape::Ink(vec![points]), String::new(), cx),
            Tool::Square if !tiny => self.annotate(page, Shape::Square(rect), String::new(), cx),
            Tool::Circle if !tiny => self.annotate(page, Shape::Circle(rect), String::new(), cx),
            Tool::Line | Tool::Arrow if !tiny => self.annotate(page, Shape::Line { from: a, to: b, arrow: self.tool == Tool::Arrow }, String::new(), cx),
            Tool::Distance if !tiny => {
                let (per_point, unit) = self.per_point.clone();
                self.annotate(page, Shape::Distance { from: a, to: b, per_point, unit }, String::new(), cx);
            }
            Tool::Text => {
                if tiny {
                    rect = default(220.0, 40.0);
                }
                cx.emit(DocEvent::AskText { page, shape: Shape::FreeText { rect, size: 12.0, family: String::new() } });
            }
            Tool::Stamp => {
                if tiny {
                    rect = default(150.0, 46.0);
                }
                self.annotate(page, Shape::Stamp(rect), self.stamp.clone(), cx);
            }
            Tool::Signature => {
                if let Some(s) = self.signature.clone() {
                    let (w, h) = signature_size(&s);
                    if tiny {
                        rect = default(160.0, 160.0 * h / w);
                    }
                    let text = self.signature_text.clone();
                    self.annotate(page, place(&s, rect, self.geom(page)), text, cx);
                }
            }
            Tool::Snapshot if !tiny => self.copy_area(page, rect, cx),
            Tool::RedactArea if !tiny => {
                self.add_marks([(page, rect)], cx);
            }
            Tool::Crop if !tiny => {
                self.apply(cx, move |e| e.run("Ritaglia", |tx| turbopdf_cos::pages::crop(tx, &[page], |c| c.intersect(&rect).unwrap_or(c))), |_, _, _| ());
                self.tool = Tool::Select;
            }
            Tool::LinkArea if !tiny => cx.emit(DocEvent::AskLink { page, rect }),
            Tool::AddText => {
                if tiny { rect = default(260.0, 60.0) }
                cx.emit(DocEvent::NewText { page, rect });
            }
            Tool::AddPicture => {
                if tiny { rect = default(240.0, 180.0) }
                cx.emit(DocEvent::NewPicture { page, rect });
            }
            Tool::CertArea => {
                if tiny { rect = default(200.0, 60.0) }
                cx.emit(DocEvent::CertArea { page, rect });
            }
            Tool::ReadArea if !tiny => cx.emit(DocEvent::ReadArea { page, rect }),
            tool @ (Tool::FieldText | Tool::FieldChoice | Tool::FieldSign | Tool::FieldCheck | Tool::FieldRadio) => {
                if tiny { rect = if matches!(tool, Tool::FieldCheck | Tool::FieldRadio) { default(14.0, 14.0) } else { default(170.0, 20.0) } }
                cx.emit(DocEvent::NewField { page, rect, tool });
            }
            _ => {}
        }
    }
    fn copy_area(&mut self, page: usize, r: Rect, cx: &mut Context<Self>) {
        let (Some(g), p, pool) = (self.geom(page), self.pages[page], self.pool.clone()) else { return };
        let g = PageGeom { rot: (g.rot + 4 - self.turn) % 4, ..g };
        let work = cx.background_executor().spawn(async move {
            let k = 200.0 / 72.0;
            let (w, h, px) = pool.image(p.doc, p.index, p.size, k, true)?;
            let v = g.rect_to_view(&r);
            let (x, y) = (((v.0 * k).max(0.0) as u32).min(w - 1), ((v.1 * k).max(0.0) as u32).min(h - 1));
            let (cw, ch) = (((v.2 * k) as u32).clamp(1, w - x), ((v.3 * k) as u32).clamp(1, h - y));
            let mut im = image::RgbaImage::from_raw(w, h, px).expect("misura");
            im.pixels_mut().for_each(|p| p.0.swap(0, 2));
            let mut png = std::io::Cursor::new(Vec::new());
            image::imageops::crop_imm(&im, x, y, cw, ch).to_image().write_to(&mut png, image::ImageFormat::Png)?;
            anyhow::Ok(png.into_inner())
        });
        cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |_, cx| match r {
                Ok(png) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::PNG, png)));
                    cx.emit(DocEvent::Toast(t("Immagine copiata", "Image copied").into()));
                }
                Err(e) => cx.emit(DocEvent::Error(format!("{e:#}"))),
            });
        })
        .detach();
    }

    fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(40.0));
        if e.modifiers.control {
            let f = (f32::from(d.y) / 320.0).exp();
            self.set_zoom(self.zoom * f, Some(e.position), cx);
        } else if e.modifiers.shift && d.x == px(0.0) {
            self.scroll_by(-f32::from(d.y), 0.0, cx);
        } else {
            self.scroll_by(-f32::from(d.x), -f32::from(d.y), cx);
        }
    }

    /// Vetro: le pagine sotto `at`, sfocate, ritagliate con gli angoli dati.
    pub fn paint_frost(&self, at: Bounds<Pixels>, radius: Pixels, window: &mut Window) {
        for row in self.visible_rows() {
            for item in &row.items {
                let b = self.page_bounds(row, *item);
                if b.intersects(&at) && let Some(f) = self.tiles.get(&self.tiles_of(item.0, self.whole(item.0, 120.0))[0]).and_then(|c| c.frost.clone()) {
                    // tondi solo gli angoli che coincidono con quelli del pannello
                    let (l, r, t, m) = (b.left() <= at.left(), b.right() >= at.right(), b.top() <= at.top(), b.bottom() >= at.bottom());
                    let k = |on: bool| if on { radius } else { px(0.) };
                    let _ = window.paint_image(at, b, Corners { top_left: k(l && t), top_right: k(r && t), bottom_right: k(r && m), bottom_left: k(l && m) }, f, 0, false);
                }
            }
        }
    }

    /// Colori e forme sopra le pagine: selezione, risultati, gesto in corso.
    fn overlays(&self, accent: Hsla) -> Vec<Overlay> {
        let mut out = Vec::new();
        for row in self.visible_rows() {
            for item in &row.items {
                let (page, b) = (item.0, self.page_bounds(row, *item));
                let Some(g) = self.geom(page) else { continue };
                let at = |p: (f32, f32)| { let v = g.to_view(p.0, p.1); point(b.left() + px(v.0 * self.zoom), b.top() + px(v.1 * self.zoom)) };
                let rect = |r: &Rect| { let v = g.rect_to_view(r); Bounds::new(point(b.left() + px(v.0 * self.zoom), b.top() + px(v.1 * self.zoom)), size(px(v.2 * self.zoom), px(v.3 * self.zoom))) };
                if let (Some(r), Some(t)) = (self.range_on(page), self.text_of(page)) {
                    out.extend(t.rects(r).iter().map(|r| Overlay::Fill(rect(r), accent.opacity(0.32))));
                }
                for (i, h) in self.search.hits.iter().enumerate().filter(|h| h.1.page == page) {
                    let c = if Some(i) == self.search.current { hsla(0.08, 1.0, 0.5, 0.55) } else { hsla(0.14, 1.0, 0.5, 0.35) };
                    out.extend(h.rects.iter().map(|r| Overlay::Fill(rect(r), c)));
                }
                for (i, m) in self.marks.iter().enumerate().filter(|m| m.1.0 == page) {
                    let on = self.marked == Some(i);
                    out.extend([Overlay::Fill(rect(&m.1), hsla(0.0, 0.85, 0.45, if on { 0.55 } else { 0.35 })), Overlay::Frame(rect(&m.1), hsla(0.0, 0.85, 0.45, 1.0))]);
                    if on { out.push(Overlay::Frame(rect(&m.1).dilate(px(2.5)), accent)) }
                }
                if self.show_fields {
                    out.extend(self.fields.iter().flat_map(|f| f.widgets.iter().filter(|w| w.page == page).map(move |w| (f, w))).map(|(f, w)| Overlay::Frame(rect(&w.rect), if f.required && f.value.is_empty() { hsla(0.0, 0.8, 0.5, 0.9) } else { accent.opacity(0.7) })));
                }
                if self.tool == Tool::Content && !self.writing && let Some(c) = self.content_of(page) {
                    out.extend(c.blocks.iter().map(|b| Overlay::Frame(rect(&b.rect.inflate(1.5)), accent.opacity(0.22))));
                    out.extend(c.pictures.iter().map(|r| Overlay::Frame(rect(r), accent.opacity(0.45))));
                    if let Some((_, _, r)) = self.picture.filter(|p| p.0 == page) {
                        let r = if let Some(Drag::Picture { now, .. }) = &self.drag { *now } else { r };
                        out.push(Overlay::Frame(rect(&r), accent));
                        out.push(Overlay::Fill(Bounds::new(at((r.r, r.b)) - point(px(4.0), px(4.0)), size(px(8.0), px(8.0))), accent));
                    }
                }
                if let Some((p, r)) = &self.hover && *p == page && self.drag.is_none() && !self.writing {
                    out.push(Overlay::Fill(rect(r), accent.opacity(0.07)));
                    out.push(Overlay::Frame(rect(r), accent.opacity(0.85)));
                }
                if let Some((p, id)) = self.selected && p == page {
                    let moving = if let Some(Drag::Move { now, .. }) = &self.drag { Some(*now) } else { None };
                    if let Some(r) = moving.or_else(|| self.comments.iter().find(|c| c.1.id == id).map(|c| c.1.rect)) {
                        let q = rect(&r);
                        out.push(Overlay::Frame(q, accent));
                        let c = at((r.r, r.b));
                        out.push(Overlay::Fill(Bounds::new(c - point(px(4.0), px(4.0)), size(px(8.0), px(8.0))), accent));
                    }
                }
                if let Some(Drag::Shape { page: p, points }) = &self.drag && *p == page {
                    let [r, gg, bb] = self.pen.color;
                    let ink: Hsla = Rgba { r, g: gg, b: bb, a: 1.0 }.into();
                    let (a, z) = (points[0], points[points.len() - 1]);
                    match self.tool {
                        Tool::Ink | Tool::Area | Tool::Line | Tool::Arrow | Tool::Distance => out.push(Overlay::Line(points.iter().map(|p| at(*p)).collect(), px((self.pen.width * self.zoom).max(1.0)), ink)),
                        _ => out.push(Overlay::Frame(rect(&Rect::new(a.0, a.1, z.0, z.1)), accent)),
                    }
                }
            }
        }
        out
    }
}

/// Misure della firma, solo per le proporzioni.
fn signature_size(s: &Shape) -> (f32, f32) {
    match s {
        Shape::Image { w, h, .. } => (*w as f32, *h as f32),
        Shape::Ink(l) => {
            let r = ink_bounds(l);
            (r.w().max(1.0), r.h().max(1.0))
        }
        _ => (4.0, 1.0),
    }
}
fn ink_bounds(l: &[Vec<(f32, f32)>]) -> Rect {
    l.iter().flatten().fold(None, |r: Option<Rect>, p| { let q = Rect { l: p.0, b: p.1, r: p.0, t: p.1 }; Some(r.map_or(q, |r| r.union(&q))) }).unwrap_or_default()
}
/// Adatta la firma scelta al riquadro sulla pagina. I tratti hanno y verso il basso.
fn place(s: &Shape, rect: Rect, g: Option<PageGeom>) -> Shape {
    match s {
        Shape::Image { w, h, rgba, .. } => Shape::Image { rect, w: *w, h: *h, rgba: rgba.clone() },
        Shape::Ink(l) => {
            let (b, g) = (ink_bounds(l), g.unwrap_or(PageGeom { crop: Rect::new(0.0, 0.0, 595.0, 842.0), rot: 0 }));
            let v = g.rect_to_view(&rect);
            let k = (v.2 / b.w().max(1.0)).min(v.3 / b.h().max(1.0));
            Shape::Ink(l.iter().map(|l| l.iter().map(|p| g.to_page(v.0 + (p.0 - b.l) * k, v.1 + (p.1 - b.b) * k)).collect()).collect())
        }
        Shape::FreeText { family, .. } => Shape::FreeText { rect, size: (rect.h() * 0.55).max(6.0), family: family.clone() },
        s => s.clone(),
    }
}

enum Overlay {
    Fill(Bounds<Pixels>, Hsla),
    Frame(Bounds<Pixels>, Hsla),
    Line(Vec<Point<Pixels>>, Pixels, Hsla),
}

impl Drop for Doc {
    fn drop(&mut self) {
        if self.main == 0 { return }
        self.pool.forget(self.view);
        self.pool.remove(self.main);
        self.minis.iter().for_each(|m| self.pool.remove(*m));
    }
}

impl Render for Doc {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let accent = cx.theme().primary;
        let sheet: Hsla = if self.night { rgb(0x1c1c1c).into() } else { white() };
        let desk = crate::ui::desk(cx.theme().is_dark()).opacity(if self.clear { 0.3 } else { 1.0 });
        let holes = self.holes.clone();
        let cursor = match &self.drag {
            Some(Drag::Pan { .. }) => CursorStyle::ClosedHand,
            Some(Drag::Move { resize, .. } | Drag::Picture { resize, .. }) => if *resize { CursorStyle::ResizeUpLeftDownRight } else { CursorStyle::ClosedHand },
            _ if self.pointer.1 == self.tool => self.pointer.0,
            // strumento cambiato da tastiera o dalla barra: il puntatore non si è ancora mosso
            _ => match self.tool {
                Tool::Hand => CursorStyle::OpenHand,
                Tool::Select | Tool::Content => CursorStyle::Arrow,
                t if t.marks_text() || matches!(t, Tool::AddText | Tool::Text) => CursorStyle::IBeam,
                _ => CursorStyle::Crosshair,
            },
        };
        let bar = self.scroll_bar(cx);
        div()
            .id("pagine")
            .relative()
            .size_full()
            .bg(desk)
            .cursor(cursor)
            .track_focus(&self.focus)
            .key_context("Doc")
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(|d, e: &MouseDownEvent, window, cx| d.right_click(e.position, window, cx)))
            .on_mouse_move(cx.listener(|d, e, _, cx| d.mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|d, e, _, cx| d.mouse_up(e, cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|d, e, _, cx| d.mouse_up(e, cx)))
            .on_scroll(cx.listener(|d, e, _, cx| d.wheel(e, cx)))
            .on_pinch(cx.listener(|d, e: &PinchEvent, _, cx| { let z = d.zoom * (1.0 + e.delta); d.set_zoom(z, Some(e.position), cx); }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        this.update(cx, |d, cx| {
                            d.holes.borrow_mut().clear();
                            d.bounds = bounds;
                            (d.seen, d.resting) = (Instant::now(), false);
                            let inner = d.free.get().filter(|f| f.size.width > px(80.)).map_or(bounds, |f| f.intersect(&bounds));
                            if d.inner != inner {
                                let (at, top) = (d.current_page(), d.scroll.1);
                                d.inner = inner;
                                // chiesto adesso, durante il disegno, andrebbe perso: la barra di scorrimento resterebbe dov'era
                                window.on_next_frame(|window, _| window.refresh());
                                d.apply_fit();
                                // lo scorrimento è in punti: resta giusto anche se cambia lo zoom
                                if d.fit == Fit::Page { d.go_to(at, None) } else { d.scroll.1 = top }
                                d.clamp();
                            }
                            let list = d.paint_list(window, cx);
                            if d.tool == Tool::Content {
                                let near: Vec<usize> = d.visible_rows().flat_map(|r| r.items.iter().map(|i| i.0)).collect();
                                if let Some(p) = near.into_iter().find(|p| d.content_of(*p).is_none()) {
                                    let e = cx.entity();
                                    cx.defer(move |cx| e.update(cx, |d, cx| d.need_content(p, cx)));
                                }
                            }
                            (list, d.overlays(accent))
                        })
                    },
                    move |bounds, (pages, overlays), window, _| {
                        // sotto i pannelli le pagine le disegna il vetro, sfocate
                        for part in crate::ui::without(bounds, &holes.borrow()) { window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
                            for (b, tiles) in &pages {
                                let b = *b;
                                if !b.dilate(px(1.0)).intersects(&part) { continue }
                                window.paint_quad(fill(b.dilate(px(1.0)), black().opacity(0.14)));
                                window.paint_quad(fill(b, sheet));
                                for (img, r) in tiles.iter().filter(|t| t.1.intersects(&part)) {
                                    let _ = window.paint_image(*r, *r, Corners::default(), img.clone(), 0, false);
                                }
                            }
                            for o in &overlays {
                                match o {
                                    Overlay::Fill(b, c) => window.paint_quad(fill(*b, *c)),
                                    Overlay::Frame(b, c) => window.paint_quad(quad(*b, px(1.0), transparent_black(), px(1.5), *c, BorderStyle::Solid)),
                                    Overlay::Line(p, w, c) => {
                                        let mut path = PathBuilder::stroke(*w);
                                        for (i, p) in p.iter().enumerate() {
                                            if i == 0 { path.move_to(*p) } else { path.line_to(*p) }
                                        }
                                        if let Ok(path) = path.build() {
                                            window.paint_path(path, *c);
                                        }
                                    }
                                }
                            }
                        }) }
                    },
                )
                .size_full(),
            )
            .children(bar)
    }
}

/// Dove è finita ogni pagina dopo una modifica. Una cambiata sul posto resta dov'era; una eliminata non è più da nessuna parte.
fn follow(old: &[Page], new: &[Page]) -> Vec<Option<usize>> {
    let mut to: Vec<Option<usize>> = old.iter().map(|p| new.iter().position(|q| if p.id.is_some() { p.id == q.id } else { (p.doc, p.index) == (q.doc, q.index) })).collect();
    if old.len() == new.len() {
        for i in 0..to.len() { if to[i].is_none() && !to.contains(&Some(i)) { to[i] = Some(i) } }
    }
    to
}
fn hits(page: usize, t: &PageText, query: &str, options: FindOptions) -> Vec<Hit> {
    t.find(query, options).into_iter().map(|r| Hit { page, rects: t.rects(r.clone()), context: t.text(r.start.saturating_sub(24)..r.end + 40).replace('\n', " ") }).collect()
}

fn locked(e: &anyhow::Error) -> bool {
    e.downcast_ref::<turbopdf_ipc::Failure>() == Some(&turbopdf_ipc::Failure::Password)
}
/// Apre un PDF fuori dal thread dell'interfaccia.
pub fn open(pool: Arc<Pool>, source: Source, password: Option<String>) -> Result<(DocId, Vec<(f32, f32)>)> {
    let doc = pool.add(source, password);
    match pool.sizes(doc) {
        Ok(s) => Ok((doc, s)),
        Err(e) => {
            pool.remove(doc);
            Err(e)
        }
    }
}

#[cfg(test)]
mod follow_tests {
    // senza asterisco: GPUI esporta un suo `test`
    use super::{Page, follow};
    fn p(index: u32, id: Option<u32>) -> Page { Page { doc: 1, index, size: (1.0, 1.0), id: id.map(|i| (i, 0)) } }

    #[test]
    fn a_mark_never_lands_on_another_page() {
        let old = [p(0, Some(10)), p(1, Some(11)), p(2, Some(12))];
        assert_eq!(follow(&old, &[p(1, Some(11)), p(0, Some(10)), p(2, Some(12))]), [Some(1), Some(0), Some(2)]);
        assert_eq!(follow(&old, &[p(1, Some(11)), p(2, Some(12))]), [None, Some(0), Some(1)]);
        // prima di ogni modifica le pagine non hanno un nome
        let fresh = [p(0, None), p(1, None), p(2, None)];
        assert_eq!(follow(&fresh, &[p(1, Some(11)), p(0, Some(10)), p(2, Some(12))]), [Some(1), Some(0), Some(2)]);
        // cambiata sul posto: il disegno è nuovo, la pagina è la stessa
        assert_eq!(follow(&fresh, &[p(0, Some(10)), Page { doc: 2, ..p(0, Some(11)) }, p(2, Some(12))]), [Some(0), Some(1), Some(2)]);
    }
}
