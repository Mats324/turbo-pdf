//! Quali comandi stanno in ogni area, in che gruppi e con che nome breve.
use crate::commands::Cmd;
use crate::grid::PageAct as P;
use crate::i18n::t;
use crate::ops::Tool as O;
use crate::tools::{Mode, Tool as T};

pub type Item = (Cmd, &'static str);

/// Nome breve di un comando, anche se messo in un'area non sua.
pub fn short(c: Cmd) -> &'static str {
    Mode::ALL.iter().flat_map(|m| groups(*m)).flatten().find(|i| i.0 == c).map(|i| i.1).unwrap_or_else(|| crate::commands::list().iter().find(|s| s.cmd == c).map_or("", |s| s.label))
}
/// La barra di un'area com'è adesso: quella dell'utente, se l'ha cambiata.
pub fn shown(m: Mode, l: &turbopdf_core::settings::Layout) -> Vec<Vec<Item>> {
    let Some(mine) = l.bars.get(&key(Cmd::Mode(m))) else { return groups(m) };
    let all = crate::commands::list();
    let own: Vec<Item> = groups(m).into_iter().flatten().collect();
    mine.split(|k| k == "|").map(|g| g.iter().filter_map(|k| own.iter().find(|i| key(i.0) == *k).copied().or_else(|| all.iter().find(|s| key(s.cmd) == *k).map(|s| (s.cmd, short(s.cmd))))).collect::<Vec<_>>()).filter(|g| !g.is_empty()).collect()
}
/// La barra come elenco modificabile.
pub fn flat(m: Mode, l: &turbopdf_core::settings::Layout) -> Vec<String> {
    shown(m, l).into_iter().map(|g| g.into_iter().map(|i| key(i.0)).collect::<Vec<_>>()).collect::<Vec<_>>().join(&"|".to_string())
}
/// Sposta di un posto, saltando fra un gruppo e l'altro.
pub fn shift(list: &mut [String], k: &str, by: isize) {
    if let Some(i) = list.iter().position(|x| x == k) && let Some(j) = i.checked_add_signed(by).filter(|j| *j < list.len()) { list.swap(i, j) }
}
/// Aree in vista, nell'ordine scelto. Mai nessuna.
pub fn areas(l: &turbopdf_core::settings::Layout) -> Vec<Mode> {
    let v: Vec<Mode> = l.areas.iter().filter_map(|k| Mode::ALL.into_iter().find(|m| key(Cmd::Mode(*m)) == *k)).collect();
    if v.is_empty() { Mode::ALL.to_vec() } else { v }
}

/// Nome stabile di un comando, per ricordare quali sono nascosti.
pub fn key(c: Cmd) -> String {
    format!("{c:?}")
}

pub fn groups(m: Mode) -> Vec<Vec<Item>> {
    let k = |x: T, s| (Cmd::Tool(x), s);
    let o = |x: O, s| (Cmd::Op(x), s);
    let p = |x: P, s| (Cmd::Page(x), s);
    let pick = || k(T::Select, t("Seleziona", "Select"));
    match m {
        Mode::Read => vec![
            vec![pick(), k(T::Hand, t("Sposta", "Pan")), k(T::Snapshot, t("Copia area", "Copy area")), k(T::ReadArea, t("Leggi area", "Read area"))],
            vec![(Cmd::FitWidth, t("Larghezza", "Width")), (Cmd::FitPage, t("Pagina intera", "Full page")), (Cmd::TwoUp, t("Due pagine", "Two pages")), (Cmd::TurnView, t("Ruota vista", "Rotate view")), (Cmd::Night, t("Pagine scure", "Dark pages"))],
            vec![(Cmd::Find, t("Cerca", "Find")), (Cmd::Beside, t("Affianca", "Side by side")), o(O::Compare, t("Confronta", "Compare")), (Cmd::ReadAloud, t("Leggi a voce", "Read aloud")), (Cmd::Present, t("Presenta", "Present"))],
        ],
        Mode::Comment => vec![
            vec![pick()],
            vec![k(T::Highlight, t("Evidenzia", "Highlight")), k(T::Underline, t("Sottolinea", "Underline")), k(T::Strike, t("Barra", "Strike")), k(T::Squiggly, t("Onde", "Squiggle"))],
            vec![k(T::Note, t("Nota", "Note")), k(T::Text, t("Testo", "Text")), k(T::Ink, t("Disegna", "Draw")), k(T::Stamp, t("Timbro", "Stamp"))],
            vec![k(T::Square, t("Rettangolo", "Rectangle")), k(T::Circle, t("Ellisse", "Ellipse")), k(T::Line, t("Linea", "Line")), k(T::Arrow, t("Freccia", "Arrow"))],
            vec![k(T::Distance, t("Distanza", "Distance")), k(T::Area, t("Area", "Area"))],
            vec![o(O::CommentList, t("Elenco", "List"))],
        ],
        Mode::Edit => vec![
            vec![k(T::Content, t("Testo e foto", "Text & photos")), o(O::Replace, t("Sostituisci", "Replace")), k(T::AddText, t("Nuovo testo", "New text")), k(T::AddPicture, t("Immagine", "Image")), k(T::LinkArea, t("Collegamento", "Link")), k(T::Crop, t("Ritaglia", "Crop"))],
            vec![o(O::Watermark, t("Filigrana", "Watermark")), o(O::Lines, t("Intestazione", "Header")), o(O::Bates, "Bates"), o(O::Background, t("Sfondo", "Background")), o(O::RemoveMarks, t("Togli aggiunte", "Remove added"))],
            vec![o(O::AutoOutline, t("Crea indice", "Make outline")), o(O::Attach, t("Allega", "Attach")), o(O::Properties, t("Proprietà", "Properties"))],
            vec![o(O::Accessibility, t("Accessibilità", "Accessibility")), o(O::Tag, t("Struttura", "Structure")), o(O::Spelling, t("Ortografia", "Spelling")), o(O::Duplicates, t("Ripetizioni", "Repeats"))],
        ],
        Mode::Pages => vec![
            vec![p(P::Left, t("A sinistra", "Left")), p(P::Right, t("A destra", "Right")), p(P::Earlier, t("Prima", "Earlier")), p(P::Later, t("Dopo", "Later")), p(P::Duplicate, t("Duplica", "Duplicate")), p(P::Delete, t("Elimina", "Delete"))],
            vec![p(P::Insert, t("Inserisci", "Insert")), p(P::Blank, t("Pagina vuota", "Blank page")), p(P::Extract, t("Estrai", "Extract"))],
            vec![o(O::Merge, t("Unisci", "Merge")), o(O::Split, t("Dividi", "Split"))],
            vec![o(O::Resize, t("Misura", "Size")), o(O::NUp, t("Più per foglio", "N per sheet")), o(O::DropBlank, t("Togli vuote", "Drop blank"))],
        ],
        Mode::Convert => vec![
            vec![o(O::Export, t("Esporta", "Export")), o(O::Create, t("Crea PDF", "Create PDF"))],
            vec![o(O::Ocr, "OCR"), o(O::Compress, t("Comprimi", "Compress")), o(O::PdfA, "PDF/A")],
            vec![o(O::Batch, t("Molti file", "Many files"))],
        ],
        Mode::Forms => vec![
            vec![k(T::Select, t("Compila", "Fill in")), o(O::DetectFields, t("Trova campi", "Find fields"))],
            vec![k(T::FieldText, t("Testo", "Text")), k(T::FieldCheck, t("Casella", "Checkbox")), k(T::FieldRadio, t("Scelta", "Radio")), k(T::FieldChoice, t("Elenco", "List")), k(T::FieldSign, t("Firma", "Signature"))],
            vec![o(O::ExportFields, t("Esporta dati", "Export data")), o(O::ImportFields, t("Importa dati", "Import data"))],
        ],
        Mode::Protect => vec![
            vec![o(O::Protect, "Password"), o(O::Unprotect, t("Togli password", "Remove"))],
            vec![pick(), k(T::RedactText, t("Censura testo", "Redact text")), k(T::RedactArea, t("Censura area", "Redact area")), o(O::RedactTerms, t("Cerca e censura", "Find & redact")), o(O::ApplyRedaction, t("Applica", "Apply"))],
            vec![o(O::CleanMetadata, t("Metadati", "Metadata")), o(O::Flatten, t("Appiattisci", "Flatten"))],
        ],
        Mode::Check => vec![
            vec![o(O::Accessibility, t("Accessibilità", "Accessibility")), o(O::Tag, t("Struttura", "Structure"))],
            vec![o(O::Spelling, t("Ortografia", "Spelling")), o(O::Duplicates, t("Ripetizioni", "Repeats")), o(O::Compare, t("Confronta", "Compare"))],
            vec![o(O::Verify, t("Firme", "Signatures")), o(O::Properties, t("Proprietà", "Properties"))],
        ],
        Mode::Sign => vec![
            vec![pick(), (Cmd::MakeSignature, t("Firma a mano", "Signature")), k(T::CertArea, t("Certificato", "Certificate"))],
            vec![o(O::Verify, t("Verifica", "Check"))],
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Una funzione che si trova solo cercandola per nome, per molti non esiste.
    #[test]
    fn every_tool_and_operation_has_a_place_on_a_bar() {
        let on: Vec<Cmd> = Mode::ALL.iter().flat_map(|m| groups(*m)).flatten().map(|i| i.0).collect();
        // «Estrai» con l.intervallo scritto resta nella ricerca: sulla barra agisce sulle pagine scelte
        for s in crate::commands::ops().into_iter().filter(|s| s.cmd != Cmd::Op(O::Extract)) { assert!(on.contains(&s.cmd), "{:?}", s.cmd) }
        for m in Mode::ALL { for k in m.tools() { assert!(on.contains(&Cmd::Tool(*k)), "{k:?}") } }
    }
    #[test]
    fn a_bar_can_be_changed_and_survives_unknown_commands() {
        let mut l = turbopdf_core::settings::Layout::default();
        let mut mine = flat(Mode::Sign, &l);
        assert_eq!(shown(Mode::Sign, &l), groups(Mode::Sign));
        let last = mine.pop().unwrap();
        mine.insert(0, last.clone());
        mine.push(key(Cmd::Op(O::Merge)));
        mine.push("Comando(Futuro)".into());
        l.bars.insert(key(Cmd::Mode(Mode::Sign)), mine);
        let now: Vec<_> = shown(Mode::Sign, &l).into_iter().flatten().collect();
        assert_eq!((key(now[0].0), now.last().unwrap().0), (last, Cmd::Op(O::Merge)));
        assert!(!now.last().unwrap().1.is_empty());
        let mut v = vec!["a".to_string(), "|".into(), "b".into()];
        shift(&mut v, "b", -1);
        shift(&mut v, "a", -1);
        assert_eq!(v, ["a", "b", "|"]);
        l.areas = vec![key(Cmd::Mode(Mode::Sign)), "x".into()];
        assert_eq!(areas(&l), [Mode::Sign]);
        l.areas = vec!["x".into()];
        assert_eq!(areas(&l).len(), Mode::ALL.len());
    }
    /// Due comandi con gli stessi tasti: uno dei due non risponde mai.
    #[test]
    fn shortcuts_are_valid_and_unique() {
        let mut v: Vec<_> = crate::commands::all().into_iter().filter(|s| !s.key.is_empty()).map(|s| { assert!(crate::commands::valid(&s.key), "{}", s.key); s.key }).collect();
        let n = v.len();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), n);
        assert!(!crate::commands::valid("") && !crate::commands::valid("ctrl-a ctrl-b"));
    }
    #[test]
    fn a_bar_never_repeats_a_command_and_keeps_names_short() {
        for m in Mode::ALL {
            let mut keys: Vec<_> = groups(m).into_iter().flatten().map(|i| { assert!(i.1.chars().count() <= 15, "{}", i.1); key(i.0) }).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(n, keys.len(), "{m:?}");
        }
    }
}
