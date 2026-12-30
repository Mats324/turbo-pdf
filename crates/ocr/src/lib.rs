//! Riconoscimento del testo. Il motore predefinito è quello di Windows: offline, nelle lingue installate.
use anyhow::{Context, Result, ensure};
use image::{GrayImage, RgbImage};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine as WinOcr;
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;

/// Parola con il riquadro in pixel dell'immagine data.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub trait Engine {
    /// Codici delle lingue disponibili, per esempio `it-IT`.
    fn languages(&self) -> Result<Vec<(String, String)>>;
    /// Righe di parole nell'ordine di lettura.
    fn recognize(&self, im: &RgbImage, language: Option<&str>) -> Result<Vec<Vec<Word>>>;
}

pub struct Windows;

impl Engine for Windows {
    fn languages(&self) -> Result<Vec<(String, String)>> {
        WinOcr::AvailableRecognizerLanguages()?.into_iter().map(|l| Ok((l.LanguageTag()?.to_string(), l.DisplayName()?.to_string()))).collect()
    }
    fn recognize(&self, im: &RgbImage, language: Option<&str>) -> Result<Vec<Vec<Word>>> {
        let engine = match language.filter(|l| !l.is_empty()) {
            Some(l) => {
                let lang = Language::CreateLanguage(&HSTRING::from(l))?;
                ensure!(WinOcr::IsLanguageSupported(&lang)?, "Windows non ha il riconoscimento per «{l}»: aggiungilo in Impostazioni › Data/ora e lingua › Lingua");
                WinOcr::TryCreateFromLanguage(&lang)?
            }
            None => WinOcr::TryCreateFromUserProfileLanguages().context("nessuna lingua installata in Windows ha il riconoscimento del testo")?,
        };
        let max = WinOcr::MaxImageDimension()?;
        ensure!(im.width() <= max && im.height() <= max, "pagina troppo grande per il riconoscimento");
        let gray = clean(image::imageops::grayscale(im));
        let w = DataWriter::new()?;
        w.WriteBytes(gray.as_raw())?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Gray8, gray.width() as i32, gray.height() as i32)?;
        let r = engine.RecognizeAsync(&bmp)?.join()?;
        // il motore raddrizza da sé: i riquadri tornano nella posizione originale
        let angle = r.TextAngle().ok().and_then(|a| a.Value().ok()).unwrap_or(0.0).to_radians() as f32;
        let (cx, cy) = (gray.width() as f32 / 2.0, gray.height() as f32 / 2.0);
        let mut out = Vec::new();
        for l in r.Lines()? {
            let mut line = Vec::new();
            for w in l.Words()? {
                let b = w.BoundingRect()?;
                let (mx, my) = (b.X + b.Width / 2.0 - cx, b.Y + b.Height / 2.0 - cy);
                let (x, y) = if angle.abs() > 0.002 { (mx * angle.cos() - my * angle.sin(), mx * angle.sin() + my * angle.cos()) } else { (mx, my) };
                line.push(Word { text: w.Text()?.to_string(), x: x + cx - b.Width / 2.0, y: y + cy - b.Height / 2.0, w: b.Width, h: b.Height });
            }
            if !line.is_empty() {
                out.push(line);
            }
        }
        Ok(out)
    }
}

/// Stira i toni: le scansioni pallide diventano leggibili, quelle buone non cambiano.
fn clean(mut g: GrayImage) -> GrayImage {
    let mut h = [0usize; 256];
    g.pixels().for_each(|p| h[p.0[0] as usize] += 1);
    let n = (g.width() * g.height()) as usize;
    let at = |q: usize| { let mut s = 0; h.iter().position(|c| { s += c; s > q }).unwrap_or(255) as f32 };
    let (lo, hi) = (at(n / 200), at(n / 2));
    if hi - lo > 20.0 {
        g.pixels_mut().for_each(|p| p.0[0] = ((p.0[0] as f32 - lo) / (hi - lo) * 255.0).clamp(0.0, 255.0) as u8);
    }
    g
}
