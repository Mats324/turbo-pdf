//! Ogni comando una volta sola: nome, icona e scorciatoia valgono per menu, palette e barre.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::assets::IconName as I;
use gpui_kit::*;

use crate::grid::PageAct;
use crate::i18n::t;
use crate::ops::Tool as Op;
use crate::tools::{Mode, Tool};

#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(no_json)]
pub struct Run(pub Cmd);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    Open,
    Save,
    SaveAs,
    Print,
    CloseTab,
    NextTab,
    PrevTab,
    Undo,
    Redo,
    Copy,
    SelectPage,
    Delete,
    Find,
    FindNext,
    FindPrev,
    Palette,
    ZoomIn,
    ZoomOut,
    ZoomActual,
    FitWidth,
    FitPage,
    TurnView,
    TwoUp,
    Night,
    Sidebar,
    Present,
    GoTo,
    Back,
    First,
    Last,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    /// Allarga o stringe l'oggetto scelto.
    Grow(i8, i8),
    Escape,
    Finish,
    Bold,
    Italic,
    WriteDone,
    Settings,
    Home,
    Look,
    Glass,
    Dark,
    Names,
    ResetLayout,
    Customise,
    Help,
    Contrast,
    SaveProfile,
    LoadProfile,
    Inspector,
    NextArea,
    NewWindow,
    ToNewWindow,
    Tabs,
    Reopen,
    PinTab,
    LastTab,
    TabLeft,
    TabRight,
    CloseOthers,
    CloseAll,
    /// Due schede in vista insieme.
    Beside,
    Areas(u8),
    Shape(turbopdf_core::board::Form),
    LinkScroll,
    LinkZoom,
    Duplicate,
    Rename,
    Favourite,
    CloseLeft,
    CloseRight,
    NextWindow,
    NextMonitor,
    OnTop,
    Float,
    TileWindows,
    TileColumns,
    TileRows,
    Cascade,
    MergeWindows,
    SaveSpace,
    Spaces,
    BottomPanel,
    Compact,
    Quit,
    Page(PageAct),
    Windows,
    Assistant,
    AssistantSettings,
    ReadAloud,
    AddBookmark,
    MakeSignature,
    MeasureScale,
    StampText,
    Mode(Mode),
    Tool(Tool),
    Op(Op),
}

#[derive(Clone)]
pub struct Spec {
    pub cmd: Cmd,
    pub label: &'static str,
    pub icon: I,
    /// Tasti in vigore, con le scelte dell'utente.
    pub key: String,
    pub needs_doc: bool,
}

fn s(cmd: Cmd, label: &'static str, icon: I, key: &'static str, needs_doc: bool) -> Spec {
    Spec { cmd, label, icon, key: key.into(), needs_doc }
}

thread_local! {
    static MINE: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
    static LIST: RefCell<Option<(bool, Rc<Vec<Spec>>)>> = const { RefCell::new(None) };
}

/// Tutti i comandi con i tasti in vigore. Si costruisce una volta e si rifà quando cambiano lingua o scorciatoie: il disegno la chiede a ogni fotogramma.
pub fn list() -> Rc<Vec<Spec>> {
    let en = t("", "x") == "x";
    LIST.with_borrow_mut(|c| {
        if let Some((e, l)) = c && *e == en { return l.clone() }
        let mut v = defaults();
        MINE.with_borrow(|m| for s in &mut v { if let Some(k) = m.get(&crate::bar::key(s.cmd)) { s.key = k.clone() } });
        let l = Rc::new(v);
        *c = Some((en, l.clone()));
        l
    })
}
pub fn all() -> Vec<Spec> {
    list().to_vec()
}
/// Mette in vigore le scorciatoie dell'utente, togliendo quelle che sostituiscono.
pub fn rebind(mine: &BTreeMap<String, String>, cx: &mut App) {
    let old = MINE.with_borrow(Clone::clone);
    if old == *mine { return }
    let off: Vec<KeyBinding> = defaults().into_iter().filter(|s| !s.key.is_empty()).map(|s| s.key).chain(old.into_values()).filter(|k| valid(k)).map(|k| KeyBinding::new(k.leak(), NoAction, Some("Turbo"))).collect();
    MINE.set(mine.clone());
    LIST.set(None);
    cx.bind_keys(off);
    bind(cx);
}
/// Una scorciatoia scritta a mano in un file può essere sbagliata: GPUI si fermerebbe.
pub fn valid(k: &str) -> bool {
    !k.is_empty() && k.split_whitespace().count() == 1 && Keystroke::parse_with_os(k, OperatingSystem::Windows).is_ok()
}

fn defaults() -> Vec<Spec> {
    use Cmd::*;
    let mut v = vec![
        s(Open, t("Apri…", "Open…"), I::FolderOpen, "ctrl-o", false),
        s(Save, t("Salva", "Save"), I::Save, "ctrl-s", true),
        s(SaveAs, t("Salva con nome…", "Save as…"), I::SaveAll, "ctrl-shift-s", true),
        s(Print, t("Stampa…", "Print…"), I::Printer, "ctrl-p", true),
        s(CloseTab, t("Chiudi scheda", "Close tab"), I::X, "ctrl-w", true),
        s(Undo, t("Annulla", "Undo"), I::Undo2, "ctrl-z", true),
        s(Redo, t("Ripeti", "Redo"), I::Redo2, "ctrl-y", true),
        s(Copy, t("Copia testo", "Copy text"), I::Copy, "ctrl-c", true),
        s(SelectPage, t("Seleziona tutto il testo della pagina", "Select all text on the page"), I::TextCursor, "ctrl-a", true),
        s(Find, t("Cerca nel documento", "Find in document"), I::Search, "ctrl-f", true),
        s(ZoomIn, t("Ingrandisci", "Zoom in"), I::ZoomIn, "ctrl-+", true),
        s(ZoomOut, t("Riduci", "Zoom out"), I::ZoomOut, "ctrl--", true),
        s(ZoomActual, t("Dimensione reale", "Actual size"), I::Scan, "ctrl-0", true),
        s(FitWidth, t("Adatta alla larghezza", "Fit width"), I::MoveHorizontal, "ctrl-1", true),
        s(FitPage, t("Pagina intera", "Fit page"), I::Expand, "ctrl-2", true),
        s(TurnView, t("Ruota la vista", "Rotate view"), I::RotateCw, "ctrl-r", true),
        s(TwoUp, t("Due pagine affiancate", "Two pages side by side"), I::BookOpen, "", true),
        s(Night, t("Pagine scure", "Dark pages"), I::Moon, "ctrl-i", true),
        s(Sidebar, t("Pannello laterale", "Side panel"), I::PanelLeft, "ctrl-b", true),
        s(Present, t("Presentazione a schermo intero", "Full-screen presentation"), I::Presentation, "f11", true),
        s(GoTo, t("Vai alla pagina…", "Go to page…"), I::Hash, "ctrl-g", true),
        s(Back, t("Torna dov'eri", "Go back"), I::ArrowLeft, "alt-left", true),
        s(MakeSignature, t("Crea o cambia la firma…", "Create or change signature…"), I::Signature, "", true),
        s(ReadAloud, t("Leggi ad alta voce: avvia o ferma", "Read aloud: start or stop"), I::Volume2, "ctrl-shift-r", true),
        s(AddBookmark, t("Aggiungi un segnalibro qui", "Add a bookmark here"), I::BookmarkPlus, "ctrl-d", true),
        s(StampText, t("Testo del timbro…", "Stamp text…"), I::Stamp, "", true),
        s(MeasureScale, t("Scala delle misure…", "Measurement scale…"), I::Ruler, "", true),
        s(Assistant, t("Assistente: chiedi, riassumi, traduci", "Assistant: ask, summarise, translate"), I::Sparkles, "ctrl-j", true),
        s(AssistantSettings, t("Impostazioni dell'assistente…", "Assistant settings…"), I::Sparkles, "", false),
        s(Windows, t("Integrazione con Windows…", "Windows integration…"), I::AppWindow, "", false),
        s(Customise, t("Personalizza tutto", "Customise everything"), I::SlidersHorizontal, "ctrl-,", false),
        s(Help, t("Aiuto su quest'area", "Help on this area"), I::CircleQuestionMark, "f1", false),
        s(Contrast, t("Alto contrasto: accendi o spegni", "High contrast: turn on or off"), I::Contrast, "ctrl-shift-h", false),
        s(SaveProfile, t("Salva il profilo di aspetto…", "Save the look profile…"), I::Download, "", false),
        s(LoadProfile, t("Carica un profilo di aspetto…", "Load a look profile…"), I::Upload, "", false),
        s(Settings, t("Lingua e nome sui commenti…", "Language and name on comments…"), I::Settings, "", false),
        s(Home, t("Vai alla Home", "Go to Home"), I::House, "ctrl-h", false),
        s(Look, t("Scegli l'aspetto…", "Choose the look…"), I::Palette, "", false),
        s(Glass, t("Vetro: accendi o spegni", "Glass: turn on or off"), I::Sparkle, "ctrl-shift-g", false),
        s(Dark, t("Tema: passa da chiaro a scuro", "Theme: switch light and dark"), I::SunMoon, "ctrl-shift-l", false),
        s(Names, t("Nomi sempre visibili: accendi o spegni", "Names always visible: turn on or off"), I::Captions, "", false),
        s(Inspector, t("Pannello delle proprietà", "Properties panel"), I::PanelRight, "ctrl-shift-b", true),
        s(ResetLayout, t("Ripristina la disposizione", "Reset the layout"), I::LayoutPanelLeft, "", false),
        s(NewWindow, t("Nuova finestra", "New window"), I::AppWindow, "ctrl-n", false),
        s(ToNewWindow, t("Sposta la scheda in una nuova finestra", "Move tab to a new window"), I::ExternalLink, "ctrl-shift-n", true),
        s(Tabs, t("Cerca fra le schede…", "Search tabs…"), I::Files, "ctrl-shift-a", false),
        s(Reopen, t("Riapri l'ultima scheda chiusa", "Reopen the last closed tab"), I::RotateCcw, "ctrl-shift-t", false),
        s(PinTab, t("Blocca o sblocca la scheda", "Pin or unpin the tab"), I::Pin, "", true),
        s(LastTab, t("Torna alla scheda di prima", "Back to the previous tab"), I::ArrowLeftRight, "ctrl-e", true),
        s(TabLeft, t("Sposta la scheda a sinistra", "Move the tab left"), I::ArrowLeft, "ctrl-shift-pageup", true),
        s(TabRight, t("Sposta la scheda a destra", "Move the tab right"), I::ArrowRight, "ctrl-shift-pagedown", true),
        s(CloseOthers, t("Chiudi le altre schede", "Close the other tabs"), I::CopyX, "", true),
        s(CloseAll, t("Chiudi tutte le schede", "Close all tabs"), I::ListX, "ctrl-shift-w", true),
        s(Beside, t("Due aree affiancate, o torna a una", "Two areas side by side, or back to one"), I::Columns2, "ctrl-shift-d", true),
        s(Areas(2), t("Dividi in due aree", "Split into two areas"), I::Columns2, "", true),
        s(Areas(3), t("Dividi in tre aree", "Split into three areas"), I::LayoutPanelLeft, "", true),
        s(Areas(4), t("Dividi in quattro aree", "Split into four areas"), I::LayoutGrid, "", true),
        s(Shape(turbopdf_core::board::Form::Columns), t("Aree una accanto all'altra", "Areas side by side"), I::Columns2, "", true),
        s(Shape(turbopdf_core::board::Form::Rows), t("Aree una sopra l'altra", "Areas one above the other"), I::Rows2, "", true),
        s(Shape(turbopdf_core::board::Form::Grid), t("Aree a griglia", "Areas in a grid"), I::LayoutGrid, "", true),
        s(LinkScroll, t("Aree: scorrono insieme", "Areas: scroll together"), I::Link2, "", true),
        s(LinkZoom, t("Aree: si ingrandiscono insieme", "Areas: zoom together"), I::ZoomIn, "", true),
        s(Duplicate, t("Duplica la scheda: altra vista dello stesso PDF", "Duplicate the tab: another view of the same PDF"), I::CopyPlus, "", true),
        s(Rename, t("Rinomina la scheda…", "Rename the tab…"), I::SquarePen, "", true),
        s(Favourite, t("Aggiungi o togli dai preferiti", "Add to or remove from favourites"), I::Star, "", true),
        s(CloseLeft, t("Chiudi le schede a sinistra", "Close the tabs to the left"), I::ArrowLeftToLine, "", true),
        s(CloseRight, t("Chiudi le schede a destra", "Close the tabs to the right"), I::ArrowRightToLine, "", true),
        s(NextMonitor, t("Porta la finestra sull'altro schermo", "Move the window to the other screen"), I::Monitor, "", false),
        s(OnTop, t("Finestra sempre davanti: accendi o spegni", "Window always on top: turn on or off"), I::Pin, "", false),
        s(Float, t("Stacca in una finestra flottante", "Detach into a floating window"), I::PictureInPicture2, "", true),
        s(TileColumns, t("Finestre una accanto all'altra", "Windows side by side"), I::Columns2, "", false),
        s(TileRows, t("Finestre una sopra l'altra", "Windows one above the other"), I::Rows2, "", false),
        s(Cascade, t("Finestre a cascata", "Cascade windows"), I::Layers2, "", false),
        s(NextWindow, t("Passa all'altra finestra", "Go to the other window"), I::AppWindow, "ctrl-f6", false),
        s(TileWindows, t("Disponi le finestre sullo schermo", "Arrange windows on the screen"), I::LayoutGrid, "", false),
        s(MergeWindows, t("Riunisci tutte le finestre in questa", "Merge all windows into this one"), I::Layers2, "", false),
        s(Spaces, t("Ambienti di lavoro…", "Workspaces…"), I::PanelsTopLeft, "ctrl-shift-e", false),
        s(SaveSpace, t("Salva l'ambiente di lavoro…", "Save the workspace…"), I::FolderHeart, "", false),
        s(BottomPanel, t("Pannello in basso", "Bottom panel"), I::PanelBottom, "", true),
        s(Compact, t("Finestra essenziale: solo la pagina, o tutto", "Bare window: page only, or everything"), I::Minimize2, "", true),
        s(Quit, t("Chiudi tutte le finestre", "Close all windows"), I::LogOut, "ctrl-q", false),
    ];
    const KEYS: [&str; 9] = ["alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9"];
    v.extend(crate::tools::Mode::ALL.iter().zip(KEYS).map(|(m, k)| s(Mode(*m), m.label(), m.icon(), k, true)));
    v.extend(PageAct::ALL.map(|p| s(Page(p), p.label(), p.icon(), "", true)));
    v.extend({ use crate::tools::Tool as K; [K::Hand, K::Snapshot, K::FieldText, K::FieldCheck, K::FieldRadio, K::FieldChoice, K::FieldSign] }.map(|k| s(Cmd::Tool(k), k.label(), k.icon(), "", true)));
    v.extend({ use crate::tools::Tool as K; [K::Content, K::AddText, K::AddPicture, K::RedactText, K::RedactArea, K::Crop, K::LinkArea, K::CertArea, K::ReadArea] }.map(|k| s(Cmd::Tool(k), k.label(), k.icon(), "", true)));
    v.extend(crate::tools::Mode::Comment.tools().iter().map(|k| s(Tool(*k), k.label(), k.icon(), "", true)));
    v.extend(ops());
    v
}

/// Strumenti sul documento: palette e menu «Strumenti».
pub fn ops() -> Vec<Spec> {
    use Op::*;
    let o = |k: Op, label, icon| s(Cmd::Op(k), label, icon, "", !matches!(k, Merge | Batch | Create));
    vec![
        o(Create, t("Crea PDF da altri file…", "Create PDF from files…"), I::FilePlus),
        o(Export, t("Esporta in Word, Excel, immagini…", "Export to Word, Excel, images…"), I::FileOutput),
        o(Ocr, t("Riconosci il testo (OCR)…", "Recognise text (OCR)…"), I::ScanText),
        o(Compare, t("Confronta con un altro PDF…", "Compare with another PDF…"), I::GitCompare),
        o(Merge, t("Unisci file…", "Merge files…"), I::Combine),
        o(Split, t("Dividi…", "Split…"), I::Scissors),
        o(Extract, t("Estrai pagine…", "Extract pages…"), I::FileOutput),
        o(Compress, t("Comprimi…", "Compress…"), I::Shrink),
        o(Resize, t("Misura delle pagine…", "Page size…"), I::Scaling),
        o(NUp, t("Più pagine per foglio…", "Several pages per sheet…"), I::LayoutGrid),
        o(DropBlank, t("Togli pagine vuote", "Remove blank pages"), I::FileX),
        o(Watermark, t("Filigrana…", "Watermark…"), I::Droplets),
        o(Lines, t("Intestazione e numeri di pagina…", "Header and page numbers…"), I::PanelTop),
        o(Bates, t("Numerazione Bates…", "Bates numbering…"), I::ListOrdered),
        o(Background, t("Colore di sfondo…", "Background colour…"), I::PaintBucket),
        o(RemoveMarks, t("Togli filigrane e numeri aggiunti", "Remove added watermarks and numbers"), I::Eraser),
        o(Protect, t("Proteggi con password…", "Protect with password…"), I::Lock),
        o(Unprotect, t("Togli la password", "Remove password"), I::LockOpen),
        o(RedactTerms, t("Cerca e censura…", "Find and redact…"), I::SearchX),
        o(ApplyRedaction, t("Applica la censura…", "Apply redaction…"), I::ShieldCheck),
        o(CleanMetadata, t("Pulisci metadati", "Clean metadata"), I::BrushCleaning),
        o(Flatten, t("Appiattisci commenti e moduli", "Flatten comments and forms"), I::Layers),
        o(Replace, t("Cerca e sostituisci…", "Find and replace…"), I::Replace),
        o(Properties, t("Proprietà del documento…", "Document properties…"), I::Info),
        o(Accessibility, t("Controlla l'accessibilità…", "Check accessibility…"), I::PersonStanding),
        o(Tag, t("Rendi il PDF accessibile", "Make the PDF accessible"), I::Accessibility),
        o(Spelling, t("Controlla l'ortografia", "Check spelling"), I::SpellCheck),
        o(Duplicates, t("Trova pagine e testi ripetuti", "Find repeated pages and text"), I::CopyCheck),
        o(AutoOutline, t("Crea l'indice dai titoli", "Create the outline from headings"), I::ListTree),
        o(Attach, t("Allega un file…", "Attach a file…"), I::Paperclip),
        o(CommentList, t("Esporta l'elenco dei commenti…", "Export the list of comments…"), I::Table),
        o(DetectFields, t("Trova i campi da compilare", "Find fields to fill in"), I::ScanSearch),
        o(Verify, t("Verifica le firme digitali", "Check digital signatures"), I::BadgeCheck),
        o(PdfA, t("Prepara per l'archivio (PDF/A)", "Prepare for archiving (PDF/A)"), I::Archive),
        o(ExportFields, t("Esporta dati del modulo…", "Export form data…"), I::Download),
        o(ImportFields, t("Importa dati nel modulo…", "Import form data…"), I::Upload),
        o(Batch, t("Elabora molti file…", "Process many files…"), I::FolderCog),
    ]
}

pub fn bind(cx: &mut App) {
    use Cmd::*;
    let global = all().into_iter().filter(|s| valid(&s.key))// GPUI vuole stringhe che durino quanto il programma: poche decine di byte, solo quando si cambiano i tasti
        .map(|s| KeyBinding::new(s.key.leak(), Run(s.cmd), Some("Turbo")));
    let more = [
        ("ctrl-=", ZoomIn, "Turbo"), ("ctrl-k", Palette, "Turbo"), ("ctrl-tab", NextTab, "Turbo"), ("ctrl-shift-tab", PrevTab, "Turbo"), ("ctrl-pagedown", NextTab, "Turbo"), ("ctrl-pageup", PrevTab, "Turbo"), ("ctrl-shift-z", Redo, "Turbo"),
        ("f6", NextArea, "Turbo"), ("f3", FindNext, "Turbo"), ("shift-f3", FindPrev, "Turbo"),
        // valgono dove si scrive, e lì vincono sulle scorciatoie generali con gli stessi tasti
        ("ctrl-b", Bold, "Write"), ("ctrl-i", Italic, "Write"), ("ctrl-enter", WriteDone, "Write"),
        ("delete", Delete, "Doc"), ("backspace", Delete, "Doc"), ("escape", Escape, "Turbo"), ("enter", Finish, "Doc"),
        ("home", First, "Doc"), ("end", Last, "Doc"), ("ctrl-home", First, "Turbo"), ("ctrl-end", Last, "Turbo"), ("pageup", PageUp, "Doc"), ("pagedown", PageDown, "Doc"), ("space", PageDown, "Doc"), ("shift-space", PageUp, "Doc"),
        ("shift-right", Grow(1, 0), "Doc"), ("shift-left", Grow(-1, 0), "Doc"), ("shift-down", Grow(0, -1), "Doc"), ("shift-up", Grow(0, 1), "Doc"),
        ("up", Up, "Doc"), ("down", Down, "Doc"), ("left", Left, "Doc"), ("right", Right, "Doc"),
        ("v", Tool(crate::tools::Tool::Select), "Doc"), ("h", Tool(crate::tools::Tool::Hand), "Doc"), ("e", Tool(crate::tools::Tool::Highlight), "Doc"), ("n", Tool(crate::tools::Tool::Note), "Doc"), ("p", Tool(crate::tools::Tool::Ink), "Doc"),
    ]
    .map(|(k, c, x)| KeyBinding::new(k, Run(c), Some(x)));
    cx.bind_keys(global.collect::<Vec<_>>());
    cx.bind_keys(more);
}
