//! Lettura ad alta voce con le voci installate in Windows: niente rete.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use anyhow::Result;
use windows::Foundation::TypedEventHandler;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::HSTRING;

/// Ferma la voce quando esce di scena.
pub struct Reader(Arc<AtomicBool>);
impl Drop for Reader {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

/// Lingua più probabile, dalle parole più comuni. Una voce italiana che legge inglese non si capisce.
pub fn guess(s: &str) -> Option<&'static str> {
    const WORDS: [(&str, &[&str]); 5] = [
        ("it", &["il", "di", "che", "la", "è", "per", "del", "della", "non", "sono", "con", "una"]),
        ("en", &["the", "of", "and", "to", "is", "that", "for", "with", "are", "this", "be", "on"]),
        ("fr", &["le", "les", "des", "est", "et", "que", "une", "dans", "pour", "pas", "du", "sur"]),
        ("de", &["der", "die", "und", "das", "ist", "nicht", "den", "mit", "ein", "zu", "auf", "für"]),
        ("es", &["el", "los", "que", "y", "las", "por", "una", "es", "para", "con", "se", "del"]),
    ];
    let low = s.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).take(2000).collect();
    WORDS.iter().map(|(l, k)| (*l, words.iter().filter(|w| k.contains(w)).count())).max_by_key(|x| x.1).filter(|x| x.1 >= 2 && x.1 * 25 > words.len()).map(|x| x.0)
}

/// Frasi, non pagine intere: la voce parte subito e si ferma in fretta.
pub fn sentences(s: &str) -> Vec<String> {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ").replace("- ", "-");
    let (mut out, mut now) = (Vec::new(), String::new());
    let mut it = flat.chars().peekable();
    while let Some(c) = it.next() {
        now.push(c);
        let end = matches!(c, '.' | '!' | '?' | ';' | ':') && it.peek().is_none_or(|n| *n == ' ') && now.chars().count() > 40;
        if end || (now.chars().count() > 400 && c == ' ') {
            out.push(std::mem::take(&mut now).trim().to_string());
        }
    }
    if !now.trim().is_empty() { out.push(now.trim().to_string()) }
    out
}

/// Legge un brano dopo l'altro. `at` riceve il numero del brano che comincia, poi `None` alla fine, o l'errore.
pub fn read(parts: impl Iterator<Item = String> + Send + 'static, at: impl Fn(Result<Option<usize>>) + Send + 'static) -> Reader {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        let r = (|| -> Result<()> {
            unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
            let (synth, player) = (SpeechSynthesizer::new()?, MediaPlayer::new()?);
            // le prove non devono parlare a voce alta sul PC di chi lavora
            player.SetIsMuted(std::env::var_os("TURBOPDF_MUTO").is_some())?;
            let (tx, rx) = std::sync::mpsc::channel::<bool>();
            let (ok, bad) = (tx.clone(), tx);
            player.MediaEnded(&TypedEventHandler::new(move |_, _| { let _ = ok.send(true); Ok(()) }))?;
            player.MediaFailed(&TypedEventHandler::new(move |_, _| { let _ = bad.send(false); Ok(()) }))?;
            let voices: Vec<_> = SpeechSynthesizer::AllVoices()?.into_iter().map(|v| (v.Language().map(|l| l.to_string().to_lowercase()).unwrap_or_default(), v)).collect();
            for (i, text) in parts.enumerate() {
                if flag.load(Relaxed) { return Ok(()) }
                at(Ok(Some(i)));
                for s in sentences(&text) {
                    if let Some(v) = guess(&text).and_then(|l| voices.iter().find(|v| v.0.starts_with(l))) { synth.SetVoice(&v.1)?; }
                    let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(s))?.join()?;
                    player.SetSource(&MediaSource::CreateFromStream(&stream, &stream.ContentType()?)?)?;
                    player.Play()?;
                    loop {
                        if flag.load(Relaxed) { player.Pause()?; return Ok(()) }
                        match rx.recv_timeout(Duration::from_millis(80)) {
                            Ok(true) => break,
                            Ok(false) => anyhow::bail!("Windows non riesce a riprodurre l'audio"),
                            Err(_) => {}
                        }
                    }
                }
            }
            Ok(())
        })();
        if !flag.load(Relaxed) { at(r.map(|_| None)) }
    });
    Reader(stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Voce vera, senza suono: ogni brano comincia, l'ultimo finisce, e chi lascia il lettore lo ferma.
    #[test]
    #[ignore = "usa la voce e l'audio di Windows: lanciarlo con TURBOPDF_MUTO=1"]
    fn reads_to_the_end_and_stops_when_dropped() {
        let (tx, rx) = std::sync::mpsc::channel();
        let r = read(["Ciao.".to_string(), "Hello.".to_string()].into_iter(), move |x| { let _ = tx.send(x.unwrap()); });
        let got: Vec<_> = (0..3).map(|_| rx.recv_timeout(Duration::from_secs(20)).unwrap()).collect();
        assert_eq!(got, [Some(0), Some(1), None]);
        drop(r);
        let (tx, rx) = std::sync::mpsc::channel();
        let r = read(std::iter::repeat_n("Una frase abbastanza lunga da durare qualche secondo se nessuno la ferma prima.".to_string(), 5), move |x| { let _ = tx.send(x.unwrap()); });
        assert_eq!(rx.recv_timeout(Duration::from_secs(20)).unwrap(), Some(0));
        drop(r);
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_err());
    }
    #[test]
    fn language_and_sentences() {
        assert_eq!(guess("Il contratto della società non è valido per la parte che ha firmato"), Some("it"));
        assert_eq!(guess("The parties to this agreement are bound by the terms that follow"), Some("en"));
        assert_eq!(guess("x1 y2 z3"), None);
        let s = sentences("Questa è la prima frase, lunga abbastanza da stare da sola. Questa è la seconda, anche lei con un punto in fondo. Fine");
        assert_eq!(s.len(), 3);
        assert!(sentences(&"parola ".repeat(500)).iter().all(|s| s.chars().count() <= 410));
    }
}
