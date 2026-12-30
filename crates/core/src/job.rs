//! Lavori annullabili con avanzamento, uguali per interfaccia e riga di comando.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

#[derive(Debug, thiserror::Error)]
#[error("operazione annullata")]
pub struct Cancelled;

#[derive(Clone, Default)]
pub struct Job(Arc<Inner>);

#[derive(Default)]
struct Inner {
    cancel: AtomicBool,
    done: AtomicU32,
    total: AtomicU32,
}

impl Job {
    pub fn cancel(&self) {
        self.0.cancel.store(true, Relaxed);
    }
    pub fn set_total(&self, n: usize) {
        self.0.done.store(0, Relaxed);
        self.0.total.store(n as u32, Relaxed);
    }
    /// Da chiamare dopo ogni passo: conta e si ferma se qualcuno ha annullato.
    pub fn step(&self) -> Result<(), Cancelled> {
        self.0.done.fetch_add(1, Relaxed);
        self.check()
    }
    pub fn check(&self) -> Result<(), Cancelled> {
        if self.0.cancel.load(Relaxed) { Err(Cancelled) } else { Ok(()) }
    }
    /// Fatti e totale.
    pub fn progress(&self) -> (u32, u32) {
        (self.0.done.load(Relaxed), self.0.total.load(Relaxed))
    }
}
