//! Riga di comando della finestra: file da aprire, azioni del tasto destro, installazione, avvio da rustyfiles.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use turbopdf_win::{instance, setup, system};

use crate::ops::Tool;

/// Ciò che si chiede alla finestra, anche da un'altra copia del programma.
#[derive(Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Request {
    pub files: Vec<PathBuf>,
    pub action: Option<String>,
}

impl Request {
    pub fn tool(&self) -> Option<Tool> {
        Some(match self.action.as_deref()? {
            "comprimi" => Tool::Compress,
            "esporta" => Tool::Export,
            "ocr" => Tool::Ocr,
            "proteggi" => Tool::Protect,
            "dividi" => Tool::Split,
            "unisci" => Tool::Merge,
            "crea" => Tool::Create,
            _ => return None,
        })
    }
}

#[derive(PartialEq, Debug)]
pub enum Start {
    Window { request: Request, theme: Option<String>, language: Option<String> },
    Install,
    Uninstall,
}

/// Gli argomenti sconosciuti si ignorano: una versione futura di chi ci avvia può aggiungerne.
pub fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Start {
    let (mut request, mut theme, mut language) = (Request::default(), None, None);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let s = a.to_string_lossy().into_owned();
        let mut value = || it.next().map(|v| v.to_string_lossy().into_owned());
        match s.as_str() {
            "--installa" | "--install" => return Start::Install,
            "--disinstalla" | "--uninstall" => return Start::Uninstall,
            "--azione" => request.action = value(),
            "--theme" => theme = value(),
            "--lang" => language = value(),
            _ if s.starts_with("--") => {}
            _ => request.files.extend(std::path::absolute(a)),
        }
    }
    Start::Window { request, theme, language }
}

pub fn install(english: bool) {
    let r = (|| {
        let exe = std::env::current_exe()?;
        let from = exe.parent().ok_or_else(|| anyhow::anyhow!("cartella"))?;
        setup::install(&setup::Place::user()?, from, env!("CARGO_PKG_VERSION"), english)
    })();
    match r {
        Ok(exe) => {
            let _ = std::process::Command::new(exe).spawn();
        }
        Err(e) => system::message("turboPDF", &format!("{e:#}")),
    }
}
/// Silenziosa quando riesce: può essere avviata da Windows o da rustyfiles.
pub fn uninstall() -> i32 {
    let r = (|| setup::uninstall(&setup::Place::user()?, &std::env::current_exe()?))();
    // la chiave dell'assistente non deve restare dopo il programma
    let _ = turbopdf_win::secret::remove(&crate::ai::key_name());
    match r {
        Ok(()) => 0,
        Err(e) => { system::message("turboPDF", &format!("{e:#}")); 1 }
    }
}

/// Utente e cartella delle preferenze distinguono le finestre che non devono parlarsi.
pub fn claim(r: &Request) -> Option<instance::Role> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for v in ["USERDOMAIN", "USERNAME", "SESSIONNAME"] { std::env::var_os(v).hash(&mut h) }
    turbopdf_core::settings::Settings::dir().hash(&mut h);
    let m = serde_json::to_string(r).ok()?;
    instance::claim(&format!("{:016x}", h.finish()), &m).inspect_err(|e| log::warn!("copia unica non disponibile: {e}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(a: &[&str]) -> Start { parse(a.iter().map(Into::into)) }
    #[test]
    fn understands_explorer_rustyfiles_and_the_unknown() {
        let Start::Window { request, theme, language } = p(&["--theme", "dark", "--lang", "it", "--futuro", "--azione", "unisci", r"C:\a b.pdf", r"C:\c.pdf"]) else { panic!() };
        assert_eq!((theme.as_deref(), language.as_deref(), request.tool()), (Some("dark"), Some("it"), Some(Tool::Merge)));
        assert_eq!(request.files.len(), 2);
        assert_eq!(p(&["--disinstalla"]), Start::Uninstall);
        assert!(matches!(p(&["--azione"]), Start::Window { .. }));
    }
}
