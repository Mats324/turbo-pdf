//! Due lingue, scritte una accanto all'altra nel punto in cui servono.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, Relaxed);
}
pub fn t(it: &'static str, en: &'static str) -> &'static str {
    if ENGLISH.load(Relaxed) { en } else { it }
}
