//! Scritture che reggono a un'interruzione: il file di prima resta intero finché il nuovo non è completo.
//!
//! Le scritture in coda avvengono in ordine su un solo thread. Più scritture dello stesso file lanciate
//! ognuna per conto suo possono finire in un ordine qualsiasi, e vincerebbe la più vecchia.
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use anyhow::{Context as _, Result};

/// Scrive accanto, porta tutto su disco e solo allora sostituisce.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    static N: AtomicU32 = AtomicU32::new(0);
    let tmp = path.with_file_name(format!(".{}.{}-{}.tmp", path.file_name().context("nome del file")?.to_string_lossy(), std::process::id(), N.fetch_add(1, Relaxed)));
    let r = (|| -> Result<()> {
        let mut f = std::fs::File::create(&tmp).with_context(|| format!("non si può scrivere in {}", path.parent().unwrap_or(path).display()))?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path).with_context(|| format!("non si può sostituire {}: è aperto in un altro programma?", path.display()))
    })();
    if r.is_err() { let _ = std::fs::remove_file(&tmp); }
    r
}

type Work = Box<dyn FnOnce() + Send>;
fn line() -> &'static mpsc::Sender<Work> {
    static LINE: OnceLock<mpsc::Sender<Work>> = OnceLock::new();
    LINE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Work>();
        std::thread::Builder::new().name("scritture".into()).spawn(move || for w in rx {
            // una scrittura andata male non deve fermare quelle dopo
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(w));
        }).expect("thread delle scritture");
        tx
    })
}
/// Mette una scrittura in fila, dopo quelle già chieste.
pub fn queue(f: impl FnOnce() + Send + 'static) {
    let _ = line().send(Box::new(f));
}
/// Aspetta le scritture già in fila. Falso se il tempo non è bastato.
pub fn flush(limit: Duration) -> bool {
    let (tx, rx) = mpsc::channel();
    queue(move || { let _ = tx.send(()); });
    rx.recv_timeout(limit).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_write_wins_and_a_failure_leaves_the_old_file() {
        let d = std::env::temp_dir().join(format!("turbopdf-store-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.json");
        for i in 0..50 { let p = p.clone(); queue(move || write(&p, i.to_string().as_bytes()).unwrap()); }
        queue(|| panic!("una scrittura rotta"));
        assert!(flush(Duration::from_secs(20)));
        assert_eq!(std::fs::read(&p).unwrap(), b"49");
        // una cartella al posto del file: la sostituzione fallisce e non restano avanzi
        std::fs::create_dir_all(d.join("b/c")).unwrap();
        assert!(write(&d.join("b"), b"x").is_err() && d.join("b/c").is_dir());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
