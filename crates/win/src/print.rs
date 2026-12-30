//! Stampa con GDI. Le pagine arrivano già disegnate, una fascia alla volta.
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::core::{HSTRING, PCWSTR};

pub struct Printer {
    dc: HDC,
    /// Pagine scelte nella finestra di stampa, da zero.
    pub pages: Vec<u32>,
    pub copies: u32,
}

impl Drop for Printer {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Finestra di stampa di Windows. `None` se si annulla. Va chiamata fuori dal thread dell'interfaccia.
pub fn ask(owner: isize, count: u32, current: u32) -> Result<Option<Printer>> {
    unsafe {
        let mut ranges = [PRINTPAGERANGE { nFromPage: 1, nToPage: count }; 16];
        let mut d = PRINTDLGEXW {
            lStructSize: size_of::<PRINTDLGEXW>() as u32,
            hwndOwner: HWND(owner as _),
            Flags: PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE,
            nPageRanges: 0,
            nMaxPageRanges: 16,
            lpPageRanges: ranges.as_mut_ptr(),
            nMinPage: 1,
            nMaxPage: count,
            nCopies: 1,
            nStartPage: START_PAGE_GENERAL,
            ..Default::default()
        };
        PrintDlgExW(&mut d).context("finestra di stampa")?;
        for h in [d.hDevMode, d.hDevNames] {
            if h != HGLOBAL::default() {
                let _ = GlobalFree(Some(h));
            }
        }
        if d.dwResultAction != PD_RESULT_PRINT || d.hDC.is_invalid() {
            if !d.hDC.is_invalid() {
                let _ = DeleteDC(d.hDC);
            }
            return Ok(None);
        }
        let pages = if d.Flags.contains(PD_CURRENTPAGE) {
            vec![current]
        } else if d.Flags.contains(PD_PAGENUMS) {
            ranges[..d.nPageRanges as usize].iter().flat_map(|r| r.nFromPage.max(1)..=r.nToPage.min(count)).map(|p| p - 1).collect()
        } else {
            (0..count).collect()
        };
        Ok(Some(Printer { dc: d.hDC, pages, copies: d.nCopies.max(1) }))
    }
}

/// Stampante per nome, senza finestre: riga di comando e batch.
pub fn named(name: Option<&str>, pages: Vec<u32>, copies: u32) -> Result<Printer> {
    let name = match name {
        Some(n) => n.to_string(),
        None => default_printer()?,
    };
    let dc = unsafe { CreateDCW(&HSTRING::from("WINSPOOL"), &HSTRING::from(&name), PCWSTR::null(), None) };
    ensure!(!dc.is_invalid(), "stampante «{name}» non trovata");
    Ok(Printer { dc, pages, copies })
}

fn default_printer() -> Result<String> {
    use windows::Win32::Graphics::Printing::GetDefaultPrinterW;
    let mut b = [0u16; 256];
    let mut n = 256;
    unsafe {
        ensure!(GetDefaultPrinterW(Some(windows::core::PWSTR(b.as_mut_ptr())), &mut n).as_bool(), "nessuna stampante predefinita");
    }
    Ok(String::from_utf16_lossy(&b[..n as usize - 1]))
}

/// Stampa. `size` dà le misure in punti, `draw` i pixel BGRA alla scala chiesta.
/// Le pagine si adattano al foglio senza ingrandirle e si ruotano se serve.
pub fn run(p: &Printer, title: &str, to_file: Option<&Path>, size: impl Fn(u32) -> (f32, f32), draw: impl Fn(u32, f32) -> Result<(u32, u32, Vec<u8>)>, mut step: impl FnMut() -> Result<()>) -> Result<()> {
    unsafe {
        let cap = |i| GetDeviceCaps(Some(p.dc), i);
        let (dx, dy) = (cap(LOGPIXELSX) as f32, cap(LOGPIXELSY) as f32);
        let (w, h) = (cap(HORZRES), cap(VERTRES));
        ensure!(dx > 0.0 && w > 0 && h > 0, "la stampante non risponde");
        let (title, file) = (HSTRING::from(title), to_file.map(|f| HSTRING::from(f)));
        let info = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(title.as_ptr()), lpszOutput: file.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())), ..Default::default() };
        if StartDocW(p.dc, &info) <= 0 {
            bail!("la stampa non è partita");
        }
        let work = (|| -> Result<()> {
            for _ in 0..p.copies {
                for page in &p.pages {
                    ensure!(StartPage(p.dc) > 0, "la stampante ha rifiutato la pagina {}", page + 1);
                    let (pw, ph) = size(*page);
                    // oltre 300 dpi un'immagine non migliora e la memoria esplode
                    let dpi = dx.min(300.0);
                    let turned = (pw > ph) != (w > h);
                    let (fw, fh) = if turned { (ph, pw) } else { (pw, ph) };
                    let fit = (w as f32 / (fw / 72.0 * dx)).min(h as f32 / (fh / 72.0 * dy)).min(1.0);
                    let (iw, ih, mut px) = draw(*page, dpi * fit / 72.0)?;
                    let (iw, ih) = if turned {
                        px = quarter_turn(&px, iw as usize, ih as usize);
                        (ih, iw)
                    } else {
                        (iw, ih)
                    };
                    let (tw, th) = ((iw as f32 * dx / dpi).round() as i32, (ih as f32 * dy / dpi).round() as i32);
                    let (x, y) = ((w - tw) / 2, (h - th) / 2);
                    let band = 512u32;
                    SetStretchBltMode(p.dc, HALFTONE);
                    for top in (0..ih).step_by(band as usize) {
                        let n = band.min(ih - top);
                        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: iw as i32, biHeight: -(n as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                        let (a, b) = ((top as i64 * th as i64 / ih as i64) as i32, ((top + n) as i64 * th as i64 / ih as i64) as i32);
                        let r = StretchDIBits(p.dc, x, y + a, tw, b - a, 0, 0, iw as i32, n as i32, Some(px[(top * iw * 4) as usize..].as_ptr().cast()), &bi, DIB_RGB_COLORS, SRCCOPY);
                        ensure!(r != 0, "la stampante ha rifiutato l'immagine");
                    }
                    ensure!(EndPage(p.dc) > 0, "la stampante ha interrotto la pagina {}", page + 1);
                    step()?;
                }
            }
            Ok(())
        })();
        if work.is_err() {
            AbortDoc(p.dc);
        } else {
            ensure!(EndDoc(p.dc) > 0, "la stampa non è stata completata");
        }
        work
    }
}

fn quarter_turn(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0; px.len()];
    for y in 0..h {
        for x in 0..w {
            let (s, d) = ((y * w + x) * 4, (x * h + (h - 1 - y)) * 4);
            out[d..d + 4].copy_from_slice(&px[s..s + 4]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn turning_moves_the_first_pixel_to_the_top_right() {
        // 2×1 rosso, verde -> 1×2 rosso sopra verde
        let p = [1, 1, 1, 1, 2, 2, 2, 2];
        assert_eq!(super::quarter_turn(&p, 2, 1), p);
        // 1×2 rosso sopra verde -> 2×1 verde, rosso
        assert_eq!(super::quarter_turn(&p, 1, 2), [2, 2, 2, 2, 1, 1, 1, 1]);
    }
}
