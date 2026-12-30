//! Ciò che si capisce di un documento senza mandarlo a nessuno: ripetizioni e tipo probabile.
use std::collections::HashMap;

use anyhow::Result;
use turbopdf_core::Job;

use crate::Shown;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repeats {
    /// Pagina ripetuta e quella che ripete.
    pub pages: Vec<(usize, usize)>,
    /// Testo e pagine in cui compare.
    pub texts: Vec<(String, Vec<usize>)>,
}

pub fn repeats(shown: &Shown, job: &Job) -> Result<Repeats> {
    job.set_total(shown.sizes.len());
    let mut out = Repeats::default();
    let mut pages: HashMap<(String, Vec<u8>), usize> = HashMap::new();
    let mut texts: HashMap<String, (String, Vec<usize>)> = HashMap::new();
    for p in 0..shown.sizes.len() {
        let t = shown.text(p)?.all();
        let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        // stesso testo e stesso disegno: due moduli uguali compilati a mano sono pagine diverse
        let small = image::imageops::resize(&image::DynamicImage::ImageRgb8(shown.rgb(p, 36.0)?).to_luma8(), 24, 32, image::imageops::FilterType::Triangle);
        let look: Vec<u8> = small.pixels().map(|p| p.0[0] / 24).collect();
        let blank = t.trim().is_empty() && look.iter().all(|v| *v == look[0]);
        if !blank {
            match pages.entry((words(&t), look)) { std::collections::hash_map::Entry::Occupied(e) => { out.pages.push((p, *e.get())); job.step()?; continue } std::collections::hash_map::Entry::Vacant(e) => { e.insert(p); } }
        }
        for s in paragraphs(&t) {
            let e = texts.entry(words(&s)).or_insert_with(|| (s, Vec::new()));
            if e.1.last() != Some(&p) { e.1.push(p) }
        }
        job.step()?;
    }
    // una riga presente quasi ovunque è un'intestazione, non una ripetizione
    let many = (shown.sizes.len() / 3).max(4);
    out.texts = texts.into_values().filter(|t| t.1.len() > 1 && t.1.len() < many).collect();
    out.texts.sort_by_key(|t| (t.1[0], std::cmp::Reverse(t.0.len())));
    Ok(out)
}

/// Frasi lunghe: quelle corte si ripetono per caso.
fn paragraphs(t: &str) -> Vec<String> {
    t.replace('\r', "").split_inclusive(['.', ';']).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| s.chars().count() >= 80).collect()
}

/// Tipo probabile, dalle parole tipiche in italiano e inglese. `None` quando gli indizi sono pochi.
pub fn kind(text: &str) -> Option<(&'static str, &'static str)> {
    const KINDS: [((&str, &str), &[&str]); 8] = [
        (("Fattura", "Invoice"), &["fattura", "imponibile", "partita iva", "aliquota", "invoice", "vat", "amount due", "bill to", "scadenza pagamento", "totale documento"]),
        (("Contratto", "Contract"), &["contratto", "le parti", "clausol", "recesso", "foro competente", "agreement", "hereinafter", "termination", "governing law", "party shall"]),
        (("Articolo scientifico", "Scientific paper"), &["abstract", "references", "introduction", "et al", "riassunto", "bibliografia", "we propose", "experiments", "doi", "arxiv"]),
        (("Modulo", "Form"), &["compilare", "barrare", "sottoscritto", "firma del", "data di nascita", "social security number", "check here", "sign here", "omb no", "see instructions"]),
        (("Curriculum", "CV"), &["curriculum", "esperienza professionale", "competenze", "istruzione e formazione", "work experience", "skills", "education", "madrelingua"]),
        (("Manuale", "Manual"), &["istruzioni", "avvertenze", "installazione", "manutenzione", "user guide", "warning", "troubleshooting", "maintenance", "figura", "passaggio"]),
        (("Norma o legge", "Standard or law"), &["comma", "decreto", "gazzetta ufficiale", "regolamento", "publication", "federal register", "section", "compliance", "requirements", "shall"]),
        (("Estratto conto", "Bank statement"), &["estratto conto", "saldo iniziale", "saldo finale", "valuta", "iban", "account statement", "opening balance", "closing balance", "addebit", "accredit"]),
    ];
    let low = text.to_lowercase();
    let mut v: Vec<(usize, (&str, &str))> = KINDS.iter().map(|(n, w)| (w.iter().filter(|w| low.contains(**w)).count(), *n)).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    // serve un vantaggio netto: un'etichetta sbagliata confonde più di nessuna
    (v[0].0 >= 3 && v[0].0 > v[1].0).then_some(v[0].1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kinds_need_several_clues() {
        assert_eq!(kind("FATTURA n. 12. Imponibile 100, aliquota 22%, Partita IVA 0123").map(|k| k.0), Some("Fattura"));
        assert_eq!(kind("Contratto tra le parti. Recesso: ... Foro competente: Torino").map(|k| k.0), Some("Contratto"));
        assert_eq!(kind("Ti mando la fattura domani"), None);
    }
    #[test]
    fn long_sentences_only() {
        assert_eq!(paragraphs("Corta. Questa invece è una frase abbastanza lunga da non ripetersi per caso in un documento normale."), ["Questa invece è una frase abbastanza lunga da non ripetersi per caso in un documento normale."]);
    }
}
