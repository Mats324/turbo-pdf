//! Documento aperto in modifica: ogni operazione è una transazione annullabile.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail, ensure};
use lopdf::encryption::EncryptionState;
use lopdf::xref::Xref;
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId, SaveOptions, dictionary};
use turbopdf_core::PageGeom;

use crate::util::{self, get, page_geom};

/// Cosa mostrare per una pagina: quella del file aperto oppure la versione modificata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRef {
    pub id: ObjectId,
    /// Posizione nel file di partenza, se la pagina non è cambiata.
    pub original: Option<u32>,
    pub rev: u64,
    pub geom: PageGeom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    /// Aggiunge in coda: le firme restano valide.
    Incremental,
    Rewrite,
}

struct Step {
    label: String,
    changes: Vec<(ObjectId, Option<Object>, Option<Object>)>,
    trailer: Option<(Dictionary, Dictionary)>,
    pages: Vec<ObjectId>,
    rewrite: (bool, bool),
}

pub struct Editor {
    path: Option<PathBuf>,
    stamp: Option<(u64, SystemTime)>,
    doc: Document,
    codes: Codes,
    /// Documento ripreso da una copia di recupero: i suoi byte, a cui si aggiungono le modifiche nuove.
    base: Option<Vec<u8>>,
    dirty: BTreeSet<ObjectId>,
    trailer_dirty: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Quante operazioni erano in `undo` all'ultimo salvataggio; `None` se quello stato non è più raggiungibile.
    saved: Option<usize>,
    originals: HashMap<ObjectId, u32>,
    revs: HashMap<ObjectId, u64>,
    next_rev: u64,
    rewrite: bool,
    password: Option<String>,
    /// Protezione chiesta e non ancora salvata: `Some(None)` la toglie.
    lock: Option<Option<(EncryptionState, String)>>,
}

/// Modifica in corso. Ogni oggetto toccato viene prima messo da parte.
/// Caratteri che il documento usa con ogni font. Cercarli vuol dire leggere tutte le pagine: si fa una volta sola.
pub(crate) type Codes = std::sync::Arc<std::sync::Mutex<HashMap<ObjectId, std::sync::Arc<HashMap<char, u32>>>>>;

pub struct Tx<'a> {
    pub(crate) codes: Codes,
    doc: &'a mut Document,
    before: BTreeMap<ObjectId, Option<Object>>,
    trailer: Option<Dictionary>,
    pages: BTreeSet<ObjectId>,
    rewrite: bool,
}

impl Tx<'_> {
    pub fn doc(&self) -> &Document {
        self.doc
    }
    fn keep(&mut self, id: ObjectId) {
        if !self.before.contains_key(&id) {
            self.before.insert(id, self.doc.objects.get(&id).cloned());
        }
    }
    pub fn add(&mut self, o: impl Into<Object>) -> ObjectId {
        let id = self.doc.add_object(o);
        self.before.insert(id, None);
        id
    }
    pub fn set(&mut self, id: ObjectId, o: impl Into<Object>) {
        self.keep(id);
        self.doc.objects.insert(id, o.into());
    }
    pub fn remove(&mut self, id: ObjectId) {
        self.keep(id);
        self.doc.objects.remove(&id);
    }
    pub fn obj_mut(&mut self, id: ObjectId) -> Result<&mut Object> {
        self.keep(id);
        self.doc.objects.get_mut(&id).with_context(|| format!("oggetto {} mancante", id.0))
    }
    /// Dizionario di un oggetto, anche se è un flusso.
    pub fn dict_mut(&mut self, id: ObjectId) -> Result<&mut Dictionary> {
        match self.obj_mut(id)? {
            Object::Dictionary(d) => Ok(d),
            Object::Stream(s) => Ok(&mut s.dict),
            _ => bail!("l'oggetto {} non è un dizionario", id.0),
        }
    }
    pub fn dict(&self, id: ObjectId) -> Result<&Dictionary> {
        Ok(self.doc.get_dictionary(id)?)
    }
    /// La pagina va ridisegnata.
    pub fn touch(&mut self, page: ObjectId) {
        self.pages.insert(page);
    }
    /// Il risultato si può salvare solo riscrivendo il file.
    pub fn require_rewrite(&mut self) {
        self.rewrite = true;
    }
    pub fn trailer_mut(&mut self) -> &mut Dictionary {
        self.trailer.get_or_insert_with(|| self.doc.trailer.clone());
        &mut self.doc.trailer
    }
    pub fn root(&self) -> Result<ObjectId> {
        Ok(self.doc.trailer.get(b"Root")?.as_reference()?)
    }
    pub fn pages(&self) -> Vec<ObjectId> {
        self.doc.page_iter().collect()
    }

    /// Sotto-dizionario modificabile di `owner[key]`, creato se manca, qualunque sia la sua forma.
    pub fn sub_dict(&mut self, owner: ObjectId, key: &str) -> Result<&mut Dictionary> {
        let cur = self.dict(owner)?.get(key.as_bytes()).ok().cloned();
        if let Some(Object::Reference(r)) = cur && self.doc.get_dictionary(r).is_ok() {
            return self.dict_mut(r);
        }
        let d = self.dict_mut(owner)?;
        if d.get(key.as_bytes()).and_then(Object::as_dict).is_err() {
            d.set(key, Dictionary::new());
        }
        Ok(d.get_mut(key.as_bytes())?.as_dict_mut()?)
    }
    /// Risorse proprie della pagina: quelle ereditate o condivise si copiano, per non cambiare altre pagine.
    pub fn page_resource(&mut self, page: ObjectId, kind: &str, entries: &Dictionary) -> Result<()> {
        let d = self.dict(page)?;
        let mut res = util::inherited(self.doc, d, b"Resources").as_dict().cloned().unwrap_or_default();
        let mut sub = get(self.doc, &res, kind.as_bytes()).as_dict().cloned().unwrap_or_default();
        for (k, v) in entries.iter() {
            sub.set(k.clone(), v.clone());
        }
        res.set(kind, sub);
        self.dict_mut(page)?.set("Resources", res);
        Ok(())
    }
    /// Contenuto della pagina, tutti i flussi uniti.
    pub fn page_content(&self, page: ObjectId) -> Result<Vec<u8>> {
        crate::util::content(&self.doc, page)
    }
    pub fn set_page_content(&mut self, page: ObjectId, content: Vec<u8>) -> Result<()> {
        let mut s = lopdf::Stream::new(Dictionary::new(), content);
        s.compress()?;
        let id = self.add(s);
        self.dict_mut(page)?.set("Contents", id);
        self.touch(page);
        Ok(())
    }
    /// Aggiunge disegno sopra (o sotto) la pagina senza toccare ciò che c'è.
    pub fn wrap_content(&mut self, page: ObjectId, content: String, under: bool) -> Result<()> {
        let old = match self.dict(page)?.get(b"Contents") {
            Ok(Object::Reference(r)) => match self.doc.get_object(*r)? {
                Object::Array(a) => a.clone(),
                _ => vec![(*r).into()],
            },
            Ok(Object::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let mut list = Vec::new();
        let s = |tx: &mut Self, t: String| -> Object { tx.add(lopdf::Stream::new(Dictionary::new(), t.into_bytes())).into() };
        if under {
            list.push(s(self, format!("q\n{content}\nQ\n")));
            list.extend(old);
        } else {
            list.push(s(self, "q\n".into()));
            list.extend(old);
            list.push(s(self, format!("\nQ\nq\n{content}\nQ\n")));
        }
        self.dict_mut(page)?.set("Contents", list);
        self.touch(page);
        Ok(())
    }
}

impl Editor {
    pub fn open(path: &Path, password: Option<&str>) -> Result<Self> {
        let meta = std::fs::metadata(path).with_context(|| format!("{} non si apre", path.display()))?;
        let doc = match password {
            Some(p) => Document::load_with_password(path, p),
            None => Document::load(path),
        }
        .context("il file non è un PDF leggibile, o serve la password")?;
        let mut e = Self::from_document(doc)?;
        e.path = Some(path.into());
        e.stamp = Some((meta.len(), meta.modified()?));
        e.password = password.map(Into::into);
        Ok(e)
    }
    /// Riprende un documento da una copia di recupero. Resta da salvare, e si salva al posto di `path` solo se
    /// quel file è ancora come lo si era lasciato (`stamp`). `whole`: la copia era stata riscritta per intero.
    pub fn resume(copy: Vec<u8>, password: Option<&str>, path: &Path, stamp: (u64, SystemTime), whole: bool) -> Result<Self> {
        let doc = match password {
            Some(p) => Document::load_mem_with_options(&copy, lopdf::LoadOptions::with_password(p)),
            None => Document::load_mem(&copy),
        }
        .context("la copia di recupero non si apre, o serve la password")?;
        let mut e = Self::from_document(doc)?;
        e.rewrite |= whole;
        (e.path, e.stamp, e.password, e.saved, e.base) = (Some(path.into()), Some(stamp), password.map(Into::into), None, Some(copy));
        Ok(e)
    }
    /// Il file di partenza e com'era quando lo si è letto.
    pub fn origin(&self) -> Option<(&Path, (u64, SystemTime))> {
        Some((self.path.as_deref()?, self.stamp?))
    }
    /// Il file di partenza c'è ancora e nessuno l'ha cambiato.
    pub fn origin_intact(&self) -> bool {
        self.origin().is_some_and(|(p, s)| std::fs::metadata(p).is_ok_and(|m| m.len() == s.0 && m.modified().is_ok_and(|t| t == s.1)))
    }
    pub fn from_document(doc: Document) -> Result<Self> {
        ensure!(!doc.is_encrypted(), "serve la password");
        let originals: HashMap<_, _> = doc.page_iter().enumerate().map(|(i, id)| (id, i as u32)).collect();
        ensure!(!originals.is_empty(), "il documento non ha pagine");
        // tabella recuperata a forza: aggiungere in coda non è sicuro
        let rewrite = doc.xref_start == 0;
        Ok(Self { path: None, stamp: None, doc, dirty: BTreeSet::new(), trailer_dirty: false, undo: Vec::new(), redo: Vec::new(), saved: Some(0), originals, revs: HashMap::new(), next_rev: 1, rewrite, password: None, lock: None, base: None, codes: Codes::default() })
    }
    /// Documento vuoto, da riempire con [`Self::run`].
    pub fn blank() -> Self {
        let mut doc = Document::with_version("1.7");
        let pages = doc.add_object(dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 });
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        Self { path: None, stamp: None, doc, dirty: BTreeSet::new(), trailer_dirty: false, undo: Vec::new(), redo: Vec::new(), saved: None, originals: HashMap::new(), revs: HashMap::new(), next_rev: 1, rewrite: true, password: None, lock: None, base: None, codes: Codes::default() }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    /// Prepara ciò che serve a riscrivere il testo di una pagina, mentre l'utente sta ancora scrivendo.
    pub fn warm(&self, page: ObjectId) -> Result<()> {
        crate::font::database();
        crate::edit::warm(&self.doc, page, &self.codes)
    }
    pub fn page_ids(&self) -> Vec<ObjectId> {
        self.doc.page_iter().collect()
    }
    pub fn page_id(&self, i: usize) -> Result<ObjectId> {
        self.doc.page_iter().nth(i).with_context(|| format!("la pagina {} non esiste", i + 1))
    }
    pub fn layout(&self) -> Vec<PageRef> {
        self.doc
            .page_iter()
            .map(|id| {
                let rev = self.revs.get(&id).copied().unwrap_or(0);
                PageRef { id, original: if rev == 0 { self.originals.get(&id).copied() } else { None }, rev, geom: page_geom(&self.doc, id) }
            })
            .collect()
    }
    pub fn is_modified(&self) -> bool {
        self.lock.is_some() || self.saved != Some(self.undo.len())
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }

    /// Esegue un'operazione; se fallisce il documento torna com'era.
    pub fn run<T>(&mut self, label: &str, f: impl FnOnce(&mut Tx) -> Result<T>) -> Result<T> {
        let was = self.rewrite;
        let mut tx = Tx { codes: self.codes.clone(), doc: &mut self.doc, before: BTreeMap::new(), trailer: None, pages: BTreeSet::new(), rewrite: was };
        // un difetto in un'operazione non deve portarsi via il documento: vale come un errore, e si torna indietro
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut tx))).unwrap_or_else(|_| Err(anyhow::anyhow!("l'operazione si è interrotta; il documento è rimasto com'era")));
        let Tx { before, trailer, pages, rewrite, .. } = tx;
        if out.is_err() {
            for (id, o) in before {
                put(&mut self.doc, id, o);
            }
            if let Some(t) = trailer {
                self.doc.trailer = t;
            }
            return out;
        }
        let changes: Vec<_> = before.into_iter().map(|(id, old)| (id, old, self.doc.objects.get(&id).cloned())).collect();
        self.dirty.extend(changes.iter().map(|c| c.0));
        let trailer = trailer.map(|t| (t, self.doc.trailer.clone()));
        self.trailer_dirty |= trailer.is_some();
        self.rewrite = rewrite;
        for p in &pages {
            self.revs.insert(*p, self.next_rev);
        }
        self.next_rev += 1;
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        self.redo.clear();
        self.undo.push(Step { label: label.into(), changes, trailer, pages: pages.into_iter().collect(), rewrite: (was, rewrite) });
        out
    }
    fn replay(&mut self, s: &Step, back: bool) {
        for (id, old, new) in &s.changes {
            put(&mut self.doc, *id, if back { old.clone() } else { new.clone() });
            self.dirty.insert(*id);
        }
        if let Some((old, new)) = &s.trailer {
            self.doc.trailer = if back { old.clone() } else { new.clone() };
            self.trailer_dirty = true;
        }
        self.rewrite = if back { s.rewrite.0 } else { s.rewrite.1 };
        for p in &s.pages {
            self.revs.insert(*p, self.next_rev);
        }
        self.next_rev += 1;
    }
    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        self.replay(&s, true);
        self.redo.push(s);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.replay(&s, false);
        self.undo.push(s);
        true
    }

    /// PDF minimo con la sola pagina data: il costo dell'anteprima non dipende dalla lunghezza del documento.
    pub fn preview(&self, page: ObjectId) -> Result<Vec<u8>> {
        let mut m = extract(&self.doc, &[page])?;
        let mut b = Vec::new();
        m.save_to(&mut b)?;
        Ok(b)
    }

    /// Livello DocMDP: 1 nessuna modifica, 2 moduli, 3 anche annotazioni. `None` se non certificato.
    pub fn certification(&self) -> Option<i64> {
        let d = &self.doc;
        let sig = get(d, get(d, d.catalog().ok()?, b"Perms").as_dict().ok()?, b"DocMDP").as_dict().ok()?;
        let r = util::deref(d, get(d, sig, b"Reference").as_array().ok()?.first()?).as_dict().ok()?;
        Some(get(d, get(d, r, b"TransformParams").as_dict().ok()?, b"P").as_i64().unwrap_or(2))
    }
    /// Il documento contiene almeno una firma digitale compilata.
    pub fn is_signed(&self) -> bool {
        // conta solo un campo firma compilato: la firma dei "diritti d'uso" di Adobe non è di una persona
        self.doc.objects.values().any(|o| {
            let Ok(d) = o.as_dict() else { return false };
            util::inherited(&self.doc, d, b"FT").as_name().is_ok_and(|n| n == b"Sig") && get(&self.doc, d, b"V").as_dict().is_ok_and(|v| v.has(b"ByteRange"))
        })
    }
    pub fn save_kind(&self) -> SaveKind {
        if self.rewrite || self.lock.is_some() || self.path.is_none() { SaveKind::Rewrite } else { SaveKind::Incremental }
    }

    /// Salva in `to`, che può essere il file di partenza. L'originale resta intatto finché il nuovo file non è verificato.
    pub fn save(&mut self, to: &Path, kind: SaveKind) -> Result<()> {
        ensure!(kind == SaveKind::Rewrite || self.save_kind() == SaveKind::Incremental, "questa modifica richiede di riscrivere il file");
        // un collegamento resta un collegamento: si sostituisce il file a cui porta
        let real = std::fs::symlink_metadata(to).is_ok_and(|m| m.is_symlink()).then(|| std::fs::canonicalize(to)).transpose()?;
        let to = real.as_deref().unwrap_or(to);
        let mut kind = kind;
        if self.stamp.is_some() && !self.origin_intact() {
            let p = self.path.as_deref().unwrap_or(to);
            if p == to {
                ensure!(p.exists(), "il file di partenza non c'è più: usa Salva con nome");
                bail!("un altro programma ha cambiato il file: usa Salva con nome per non perdere quelle modifiche");
            }
            // altrove si salva sempre: ciò che serve è in memoria
            if self.base.is_none() { kind = SaveKind::Rewrite }
        }
        let pages = self.doc.page_iter().count();
        let tmp = to.with_file_name(format!(".{}.{}.tmp", to.file_name().context("nome del file")?.to_string_lossy(), std::process::id()));
        sweep(to);
        let written = (|| -> Result<Document> {
            let mut out = BufWriter::new(File::create(&tmp).with_context(|| format!("non si può scrivere in {}", to.parent().unwrap_or(to).display()))?);
            self.emit(kind, self.lock.as_ref().map_or(self.doc.encryption_state.as_ref(), |l| l.as_ref().map(|l| &l.0)), &mut out)?;
            out.flush()?;
            out.into_inner()?.sync_all()?;
            let password = match &self.lock {
                Some(l) => l.as_ref().map(|l| l.1.clone()),
                None => self.password.clone(),
            };
            let back = match &password {
                Some(p) => Document::load_with_password(&tmp, p),
                None => Document::load(&tmp),
            }
            .context("il file scritto non si riapre")?;
            ensure!(back.page_iter().count() == pages, "il file scritto non ha tutte le pagine");
            std::fs::rename(&tmp, to).with_context(|| format!("non si può sostituire {}: è aperto in un altro programma?", to.display()))?;
            Ok(back)
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        let back = written?;
        if let Some(l) = self.lock.take() {
            self.password = l.map(|l| l.1);
        }
        let m = std::fs::metadata(to)?;
        self.path = Some(to.into());
        self.stamp = Some((m.len(), m.modified()?));
        self.base = None;
        self.codes = Codes::default();
        self.dirty.clear();
        self.trailer_dirty = false;
        self.revs.clear();
        if kind == SaveKind::Rewrite {
            // gli oggetti non più raggiungibili sono spariti: la cronologia non è più applicabile
            self.undo.clear();
            self.redo.clear();
            self.doc = back;
        } else {
            self.doc.xref_start = back.xref_start;
            self.doc.trailer = back.trailer;
            self.doc.reference_table = back.reference_table;
        }
        self.rewrite = false;
        self.originals = self.doc.page_iter().enumerate().map(|(i, id)| (id, i as u32)).collect();
        self.saved = Some(self.undo.len());
        Ok(())
    }
    pub(crate) fn set_encryption(&mut self, s: Option<(EncryptionState, String)>) {
        self.lock = Some(s);
    }
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    fn emit(&self, kind: SaveKind, lock: Option<&EncryptionState>, out: &mut impl Write) -> Result<()> {
        match kind {
            SaveKind::Incremental => self.incremental()?.save_to(out)?,
            SaveKind::Rewrite => {
                let mut d = self.reachable()?;
                if let Some(s) = lock { d.encrypt(s)? }
                d.save_with_options(out, compact())?;
            }
        }
        Ok(())
    }
    /// Copia di recupero e se è riscritta per intero. Un documento protetto resta protetto, anche se si è chiesto
    /// di togliere la password e non si è ancora salvato.
    pub fn draft(&self) -> Result<(Vec<u8>, bool)> {
        let kind = if self.save_kind() == SaveKind::Incremental && (self.base.is_some() || self.origin_intact()) { SaveKind::Incremental } else { SaveKind::Rewrite };
        let mut b = Vec::new();
        self.emit(kind, self.lock.as_ref().and_then(|l| l.as_ref().map(|l| &l.0)).or(self.doc.encryption_state.as_ref()), &mut b)?;
        Ok((b, self.rewrite || kind == SaveKind::Rewrite))
    }

    /// Byte del documento riscritto per intero.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        self.reachable()?.save_with_options(&mut b, compact())?;
        Ok(b)
    }
    /// Byte con le modifiche aggiunte in coda al file di partenza (serve alla firma).
    pub fn to_incremental_bytes(&self) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        self.incremental()?.save_to(&mut b)?;
        Ok(b)
    }

    fn incremental(&self) -> Result<IncrementalDocument> {
        let bytes = match &self.base {
            Some(b) => b.clone(),
            None => std::fs::read(self.path.as_ref().context("documento mai salvato")?)?,
        };
        // del documento precedente servono solo intestazioni e cifratura, non gli oggetti
        let mut prev = Document::new();
        prev.trailer = self.doc.trailer.clone();
        prev.reference_table = Xref::new(self.doc.max_id + 1, self.doc.reference_table.cross_reference_type);
        prev.max_id = self.doc.max_id;
        prev.xref_start = self.doc.xref_start;
        prev.encryption_state = self.doc.encryption_state.clone();
        let mut inc = IncrementalDocument::create_from(bytes, prev);
        for id in &self.dirty {
            if let Some(o) = self.doc.objects.get(id) {
                inc.new_document.objects.insert(*id, o.clone());
            }
        }
        Ok(inc)
    }
    /// Copia senza oggetti orfani: ciò che è stato tolto non deve restare nel file.
    fn reachable(&self) -> Result<Document> {
        let mut out = Document::with_version(if self.doc.version.as_str() < "1.7" { "1.7" } else { &self.doc.version });
        out.max_id = self.doc.max_id;
        for k in [b"Root".as_slice(), b"Info", b"ID"] {
            if let Ok(v) = self.doc.trailer.get(k) {
                out.trailer.set(k, v.clone());
            }
        }
        let mut todo = Vec::new();
        refs(&Object::Dictionary(out.trailer.clone()), &mut |r| todo.push(r));
        while let Some(id) = todo.pop() {
            if !out.objects.contains_key(&id) && let Some(o) = self.doc.objects.get(&id) {
                refs(o, &mut |r| todo.push(r));
                out.objects.insert(id, o.clone());
            }
        }
        Ok(out)
    }
}

/// Senza un livello esplicito lopdf scrive gli oggetti raggruppati ma non compressi.
fn compact() -> SaveOptions {
    SaveOptions::builder().use_object_streams(true).use_xref_streams(true).max_objects_per_stream(200).compression_level(9).build()
}

fn put(doc: &mut Document, id: ObjectId, o: Option<Object>) {
    match o {
        Some(o) => doc.objects.insert(id, o),
        None => doc.objects.remove(&id),
    };
}

pub fn refs(o: &Object, f: &mut dyn FnMut(ObjectId)) {
    match o {
        Object::Reference(r) => f(*r),
        Object::Array(a) => a.iter().for_each(|o| refs(o, f)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| refs(o, f)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| refs(o, f)),
        _ => {}
    }
}

/// Documento con le sole pagine date e ciò che serve a disegnarle.
pub fn extract(doc: &Document, pages: &[ObjectId]) -> Result<Document> {
    let mut out = Document::with_version("1.7");
    out.max_id = doc.max_id;
    let tree = out.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    let mut todo = Vec::new();
    for p in pages {
        let src = doc.get_dictionary(*p)?;
        let mut d = src.clone();
        for k in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
            let v = util::inherited(doc, src, k);
            if !matches!(v, Object::Null) && !d.has(k) {
                d.set(k, v.clone());
            }
        }
        for k in [b"Parent".as_slice(), b"StructParents", b"B", b"AA", b"Metadata"] {
            d.remove(k);
        }
        d.set("Parent", tree);
        refs(&Object::Dictionary(d.clone()), &mut |r| todo.push(r));
        out.objects.insert(*p, d.into());
        kids.push((*p).into());
    }
    let mut root = dictionary! { "Type" => "Catalog", "Pages" => tree };
    if let Ok(cat) = doc.catalog() && let Ok(oc) = cat.get(b"OCProperties") {
        root.set("OCProperties", oc.clone());
        refs(oc, &mut |r| todo.push(r));
    }
    while let Some(id) = todo.pop() {
        if id == tree || out.objects.contains_key(&id) {
            continue;
        }
        let Some(o) = doc.objects.get(&id) else { continue };
        let mut o = o.clone();
        if let Object::Dictionary(d) = &mut o {
            // da un'annotazione si arriverebbe a tutto il resto del documento
            if d.has(b"Rect") && d.has(b"Subtype") {
                for k in [b"Parent".as_slice(), b"P", b"Dest", b"A", b"AA", b"Popup", b"IRT"] {
                    d.remove(k);
                }
                // il documento di anteprima non ha un modulo: il campo si mostra come un timbro con lo stesso aspetto
                if d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Widget") {
                    d.set("Subtype", "Stamp");
                }
            } else if d.get(b"Type").and_then(Object::as_name).is_ok_and(|t| t == b"Page" || t == b"Pages") {
                continue;
            }
        }
        refs(&o, &mut |r| todo.push(r));
        out.objects.insert(id, o);
    }
    out.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into());
    let root = out.add_object(root);
    out.trailer.set("Root", root);
    Ok(out)
}

/// Avanzi di salvataggi interrotti da un blocco o da un'interruzione di corrente. Uno recente può essere di un'altra copia al lavoro.
fn sweep(to: &Path) {
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else { return };
    let head = format!(".{}.", name.to_string_lossy());
    let old = |f: &std::fs::DirEntry| f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 600);
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        let ours = n.strip_prefix(&head).and_then(|n| n.strip_suffix(".tmp")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if ours && old(&f) { let _ = std::fs::remove_file(f.path()); }
    }
}
