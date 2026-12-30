//! Conversioni. Ogni lettore produce [`Flow`], ogni scrittore lo consuma.
pub mod compose;
pub mod docx;
pub mod epub;
pub mod layout;
pub mod markup;
pub mod pptx;
pub mod sheet;
pub mod text;

use turbopdf_core::Rect;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub serif: bool,
    pub size: f32,
    pub color: [u8; 3],
    pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Heading(u8, Vec<Run>),
    Para(Vec<Run>, Align),
    /// Voci con il livello di rientro; numerate o no.
    List { ordered: bool, items: Vec<(u8, Vec<Run>)> },
    Table(Vec<Vec<Vec<Run>>>),
    Code(String),
    Quote(Vec<Run>),
    Picture { w: u32, h: u32, rgba: Vec<u8> },
    Rule,
}

#[derive(Clone, Debug)]
pub struct Block {
    /// Posizione come la vede chi legge: x, y dall'alto, larghezza, altezza.
    pub at: (f32, f32, f32, f32),
    pub kind: Kind,
    /// Tabelle: linee che separano colonne e righe.
    pub grid: Option<(Vec<f32>, Vec<f32>)>,
    /// Elenchi: alto e basso di ogni voce.
    pub rows: Vec<(f32, f32)>,
}

impl Block {
    pub fn new(at: (f32, f32, f32, f32), kind: Kind) -> Self {
        Self { at, kind, grid: None, rows: Vec::new() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub size: (f32, f32),
    pub blocks: Vec<Block>,
}

/// Documento intermedio: struttura e geometria insieme.
#[derive(Clone, Debug, Default)]
pub struct Flow {
    pub title: String,
    pub pages: Vec<Page>,
    /// Corpo del testo corrente.
    pub body: f32,
    /// Cosa è andato perso, in parole semplici.
    pub notes: Vec<String>,
}

pub fn plain(r: &[Run]) -> String {
    r.iter().map(|r| r.text.as_str()).collect()
}
pub(crate) fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            // vietati in XML 1.0
            c if (c as u32) < 32 && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => o.push(c),
        }
    }
    o
}
/// Immagine come PNG, o JPEG se è una fotografia opaca.
pub(crate) fn encode(w: u32, h: u32, rgba: &[u8]) -> anyhow::Result<(&'static str, Vec<u8>)> {
    use anyhow::Context;
    let im = image::RgbaImage::from_raw(w, h, rgba.to_vec()).context("immagine")?;
    let mut png = std::io::Cursor::new(Vec::new());
    im.write_to(&mut png, image::ImageFormat::Png)?;
    let png = png.into_inner();
    if png.len() > 200_000 && im.pixels().all(|p| p.0[3] == 255) {
        let mut j = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut j, 88).encode_image(&image::DynamicImage::from(im).to_rgb8())?;
        if j.len() < png.len() {
            return Ok(("jpeg", j));
        }
    }
    Ok(("png", png))
}

pub(crate) struct Package(zip::ZipWriter<std::io::Cursor<Vec<u8>>>);
impl Package {
    pub fn new() -> Self {
        Self(zip::ZipWriter::new(std::io::Cursor::new(Vec::new())))
    }
    pub fn add(&mut self, name: &str, data: &[u8]) -> anyhow::Result<()> {
        use std::io::Write;
        self.0.start_file(name, zip::write::SimpleFileOptions::default())?;
        Ok(self.0.write_all(data)?)
    }
    pub fn store(&mut self, name: &str, data: &[u8]) -> anyhow::Result<()> {
        use std::io::Write;
        self.0.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
        Ok(self.0.write_all(data)?)
    }
    pub fn finish(self) -> anyhow::Result<Vec<u8>> {
        Ok(self.0.finish()?.into_inner())
    }
}

pub(crate) fn hits(r: &Rect, x: f32, y: f32) -> bool {
    r.contains(x, y)
}
