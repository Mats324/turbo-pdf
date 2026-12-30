//! Ortografia con i dizionari di Windows: sul PC, senza rete.
use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::core::{HSTRING, PWSTR};

pub struct Speller(ISpellChecker);

impl Speller {
    /// `it` trova anche `it-IT`. Errore se in Windows manca il dizionario.
    pub fn new(language: &str) -> Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)?;
            let two = language.get(..2).unwrap_or(language).to_lowercase();
            let mut tags = vec![language.to_string()];
            let all = f.SupportedLanguages()?;
            loop {
                let (mut one, mut n) = ([PWSTR::null()], 0u32);
                if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break }
                let s = one[0].to_string().unwrap_or_default();
                CoTaskMemFree(Some(one[0].as_ptr().cast()));
                if s.to_lowercase().starts_with(&two) { tags.push(s) }
            }
            let tag = tags.into_iter().find(|t| f.IsSupported(&HSTRING::from(t.as_str())).is_ok_and(|b| b.as_bool()));
            ensure!(tag.is_some(), "in Windows manca il dizionario per la lingua «{language}»: si aggiunge da Impostazioni, Lingua");
            Ok(Self(f.CreateSpellChecker(&HSTRING::from(tag.unwrap()))?))
        }
    }
    /// Parole sconosciute, con quante volte compaiono.
    pub fn unknown(&self, text: &str) -> Result<BTreeMap<String, usize>> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut out = BTreeMap::new();
        unsafe {
            let e = self.0.Check(&HSTRING::from_wide(&wide))?;
            let mut x = None;
            // la fine non è un errore ma `S_FALSE`, con il risultato vuoto
            loop {
                let _ = e.Next(&mut x);
                let Some(x) = x.take() else { break };
                let (a, n) = (x.StartIndex()? as usize, x.Length()? as usize);
                if let Some(w) = wide.get(a..a + n) { *out.entry(String::from_utf16_lossy(w)).or_default() += 1 }
            }
        }
        Ok(out)
    }
    pub fn suggest(&self, word: &str, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let Ok(e) = self.0.Suggest(&HSTRING::from(word)) else { return out };
            while out.len() < max {
                let (mut one, mut n) = ([PWSTR::null()], 0u32);
                if e.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break }
                out.push(one[0].to_string().unwrap_or_default());
                CoTaskMemFree(Some(one[0].as_ptr().cast()));
            }
        }
        out
    }
}

/// Vale la pena segnalarla? Sigle, codici, nomi propri e indirizzi no: troppi falsi allarmi e nessuno guarda più l'elenco.
pub fn worth(w: &str) -> bool {
    let n = w.chars().count();
    n > 2 && w.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '’') && !w.chars().skip(1).any(char::is_uppercase) && !w.starts_with(char::is_uppercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_words_are_reported() {
        assert!(worth("contrato") && worth("perchè"));
        for w in ["IBAN", "Rossi", "x1", "ab", "a@b.it", "iPhone"] { assert!(!worth(w), "{w}") }
    }
    /// Il dizionario italiano c'è su questo PC; altrove la prova si salta.
    #[test]
    fn italian_words_are_checked() {
        let Ok(s) = Speller::new("it") else { return };
        let u = s.unknown("Il contrattto è valido. Il contratto è valido. Un altro contrattto.").unwrap();
        assert_eq!(u.get("contrattto"), Some(&2));
        assert!(s.suggest("contrattto", 5).iter().any(|w| w == "contratto"));
        assert!(Speller::new("zz").is_err());
    }
}
