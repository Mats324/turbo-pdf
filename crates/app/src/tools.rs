use gpui_kit::assets::IconName as I;

use crate::i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Read,
    Comment,
    Edit,
    Pages,
    Convert,
    Forms,
    Protect,
    Sign,
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Hand,
    Highlight,
    Underline,
    Strike,
    Squiggly,
    Note,
    Text,
    Ink,
    Square,
    Circle,
    Line,
    Arrow,
    Stamp,
    Distance,
    Area,
    /// Riquadro per mettere la firma scelta.
    Signature,
    Snapshot,
    /// Segna cosa censurare: testo o area.
    RedactText,
    RedactArea,
    Crop,
    LinkArea,
    /// Clic su un paragrafo o un'immagine già nella pagina.
    Content,
    AddText,
    AddPicture,
    FieldText,
    FieldCheck,
    FieldRadio,
    FieldChoice,
    FieldSign,
    /// Riquadro della firma con certificato.
    CertArea,
    /// Legge il testo di un'area con l'OCR.
    ReadArea,
}

impl Tool {
    pub fn icon(self) -> I {
        match self {
            Self::Select => I::MousePointer2,
            Self::Hand => I::Hand,
            Self::Highlight => I::Highlighter,
            Self::Underline => I::Underline,
            Self::Strike => I::Strikethrough,
            Self::Squiggly => I::SpellCheck,
            Self::Note => I::MessageSquare,
            Self::Text => I::Type,
            Self::Ink => I::PenLine,
            Self::Square => I::Square,
            Self::Circle => I::Circle,
            Self::Line => I::Slash,
            Self::Arrow => I::MoveUpRight,
            Self::Stamp => I::Stamp,
            Self::Distance => I::Ruler,
            Self::Area => I::Pentagon,
            Self::Signature => I::Signature,
            Self::Snapshot => I::Camera,
            Self::RedactText => I::TextCursor,
            Self::RedactArea => I::SquareDashed,
            Self::Crop => I::Crop,
            Self::LinkArea => I::Link,
            Self::Content => I::MousePointerClick,
            Self::AddText => I::Type,
            Self::AddPicture => I::ImagePlus,
            Self::FieldText => I::TextCursorInput,
            Self::FieldCheck => I::SquareCheck,
            Self::FieldRadio => I::CircleDot,
            Self::FieldChoice => I::List,
            Self::FieldSign => I::Signature,
            Self::CertArea => I::BadgeCheck,
            Self::ReadArea => I::ScanText,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Select => t("Seleziona", "Select"),
            Self::Hand => t("Sposta la vista", "Pan"),
            Self::Highlight => t("Evidenzia", "Highlight"),
            Self::Underline => t("Sottolinea", "Underline"),
            Self::Strike => t("Barra", "Strike through"),
            Self::Squiggly => t("Sottolinea a onde", "Squiggly underline"),
            Self::Note => t("Aggiungi una nota", "Add a note"),
            Self::Text => t("Scrivi sulla pagina", "Write on the page"),
            Self::Ink => t("Disegna a mano", "Draw"),
            Self::Square => t("Rettangolo", "Rectangle"),
            Self::Circle => t("Ellisse", "Ellipse"),
            Self::Line => t("Linea", "Line"),
            Self::Arrow => t("Freccia", "Arrow"),
            Self::Stamp => t("Timbro", "Stamp"),
            Self::Distance => t("Misura una distanza", "Measure a distance"),
            Self::Area => t("Misura un'area", "Measure an area"),
            Self::Signature => t("Metti la firma", "Place signature"),
            Self::Snapshot => t("Copia un'area come immagine", "Copy an area as image"),
            Self::RedactText => t("Segna il testo da censurare", "Mark text to redact"),
            Self::RedactArea => t("Segna un'area da censurare", "Mark an area to redact"),
            Self::Crop => t("Ritaglia la pagina", "Crop the page"),
            Self::LinkArea => t("Aggiungi un collegamento", "Add a link"),
            Self::Content => t("Modifica testo e immagini", "Edit text and images"),
            Self::AddText => t("Aggiungi testo alla pagina", "Add text to the page"),
            Self::AddPicture => t("Aggiungi un'immagine", "Add an image"),
            Self::FieldText => t("Nuovo campo di testo", "New text field"),
            Self::FieldCheck => t("Nuova casella", "New checkbox"),
            Self::FieldRadio => t("Nuova scelta esclusiva", "New radio group"),
            Self::FieldChoice => t("Nuovo elenco", "New drop-down"),
            Self::FieldSign => t("Nuovo campo firma", "New signature field"),
            Self::CertArea => t("Firma con certificato", "Sign with a certificate"),
            Self::ReadArea => t("Copia il testo di un'area con l'OCR", "Copy text from an area with OCR"),
        }
    }
    /// Lavora trascinando sul testo.
    pub fn marks_text(self) -> bool {
        matches!(self, Self::Highlight | Self::Underline | Self::Strike | Self::Squiggly | Self::RedactText)
    }
}

impl Mode {
    pub const ALL: [Self; 9] = [Self::Read, Self::Comment, Self::Edit, Self::Pages, Self::Convert, Self::Forms, Self::Protect, Self::Sign, Self::Check];
    pub fn label(self) -> &'static str {
        match self {
            Self::Read => t("Leggi", "Read"),
            Self::Comment => t("Commenta", "Comment"),
            Self::Edit => t("Modifica", "Edit"),
            Self::Pages => t("Pagine", "Pages"),
            Self::Convert => t("Converti", "Convert"),
            Self::Forms => t("Moduli", "Forms"),
            Self::Protect => t("Proteggi", "Protect"),
            Self::Sign => t("Firma", "Sign"),
            Self::Check => t("Controlla", "Check"),
        }
    }
    pub fn icon(self) -> I {
        match self {
            Self::Read => I::BookOpen,
            Self::Comment => I::MessageSquareText,
            Self::Edit => I::SquarePen,
            Self::Pages => I::Files,
            Self::Convert => I::FileOutput,
            Self::Forms => I::ListChecks,
            Self::Protect => I::ShieldCheck,
            Self::Sign => I::Signature,
            Self::Check => I::ClipboardCheck,
        }
    }
    pub fn tools(self) -> &'static [Tool] {
        match self {
            Self::Read => &[Tool::Select, Tool::Hand, Tool::Snapshot, Tool::ReadArea],
            Self::Edit => &[Tool::Content, Tool::AddText, Tool::AddPicture, Tool::LinkArea, Tool::Crop],
            Self::Forms => &[Tool::Select, Tool::FieldText, Tool::FieldCheck, Tool::FieldRadio, Tool::FieldChoice, Tool::FieldSign],
            Self::Sign => &[Tool::Select, Tool::CertArea],
            Self::Comment => &[
                Tool::Select, Tool::Highlight, Tool::Underline, Tool::Strike, Tool::Squiggly, Tool::Note, Tool::Text, Tool::Ink, Tool::Square, Tool::Circle, Tool::Line, Tool::Arrow, Tool::Stamp, Tool::Distance, Tool::Area,
            ],
            Self::Protect => &[Tool::Select, Tool::RedactText, Tool::RedactArea],
            _ => &[Tool::Select],
        }
    }
}
