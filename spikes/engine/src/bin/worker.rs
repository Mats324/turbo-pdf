//! Prova B: processo isolato che disegna tasselli con PDFium.
//! Uso: worker <memoria condivisa> <pdfium.dll> <pdf>
use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_int, c_void};
use std::io::{Read, Write};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use turbopdf_spike_ipc::{Shm, TILE, TILE_BYTES, decode};

type Ptr = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct SizeF(f32, f32);

macro_rules! api {
    ($($name:ident: fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl Api { unsafe fn load(lib: &libloading::Library) -> Result<Self> { unsafe {
            Ok(Self { $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes())?,)* })
        } } }
    };
}
api! {
    FPDF_InitLibrary: fn();
    FPDF_LoadDocument: fn(*const c_char, *const c_char) -> Ptr;
    FPDF_GetPageCount: fn(Ptr) -> c_int;
    FPDF_GetPageSizeByIndexF: fn(Ptr, c_int, *mut SizeF) -> c_int;
    FPDF_LoadPage: fn(Ptr, c_int) -> Ptr;
    FPDF_ClosePage: fn(Ptr);
    FPDFBitmap_CreateEx: fn(c_int, c_int, c_int, Ptr, c_int) -> Ptr;
    FPDFBitmap_FillRect: fn(Ptr, c_int, c_int, c_int, c_int, u32) -> c_int;
    FPDFBitmap_Destroy: fn(Ptr);
    FPDF_RenderPageBitmap: fn(Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let [_, shm, dll, pdf] = &a[..] else { bail!("argomenti") };
    let shm = Shm::open_or_create(shm)?;
    let lib = unsafe { libloading::Library::new(dll) }.context("pdfium.dll")?;
    let f = unsafe { Api::load(&lib)? };
    let mut out = std::io::stdout().lock();
    let mut inp = std::io::stdin().lock();
    unsafe {
        (f.FPDF_InitLibrary)();
        let path = CString::new(pdf.as_str())?;
        let doc = (f.FPDF_LoadDocument)(path.as_ptr(), std::ptr::null());
        if doc.is_null() {
            bail!("documento non apribile");
        }
        let n = (f.FPDF_GetPageCount)(doc);
        let mut sizes = Vec::new();
        let mut head = (n as u32).to_le_bytes().to_vec();
        for i in 0..n {
            let mut s = SizeF::default();
            (f.FPDF_GetPageSizeByIndexF)(doc, i, &mut s);
            head.extend(s.0.to_le_bytes());
            head.extend(s.1.to_le_bytes());
            sizes.push(s);
        }
        out.write_all(&head)?;
        out.flush()?;

        // L'analisi della pagina costa più del disegno: se ne tengono aperte alcune.
        let mut open: VecDeque<(u32, Ptr)> = VecDeque::new();
        let mut b = [0u8; 24];
        while inp.read_exact(&mut b).is_ok() {
            let j = decode(&b);
            let t = Instant::now();
            let ok = j.w <= TILE && j.h <= TILE && (j.w * j.h * 4) as usize <= TILE_BYTES && (j.key.page as usize) < sizes.len();
            let mut status = 1u32;
            if ok {
                let page = match open.iter().position(|p| p.0 == j.key.page) {
                    Some(i) => open.remove(i).unwrap().1,
                    None => (f.FPDF_LoadPage)(doc, j.key.page as c_int),
                };
                if !page.is_null() {
                    let s = &sizes[j.key.page as usize];
                    let k = j.key.scale as f32 / 1000.0;
                    // BGRx = 3
                    let bmp = (f.FPDFBitmap_CreateEx)(j.w as c_int, j.h as c_int, 3, shm.as_ptr().cast(), (j.w * 4) as c_int);
                    if !bmp.is_null() {
                        (f.FPDFBitmap_FillRect)(bmp, 0, 0, j.w as c_int, j.h as c_int, 0xFFFF_FFFF);
                        let (x, y) = ((j.key.col * TILE) as c_int, (j.key.row * TILE) as c_int);
                        // 1 = FPDF_ANNOT
                        (f.FPDF_RenderPageBitmap)(bmp, page, -x, -y, (s.0 * k).round() as c_int, (s.1 * k).round() as c_int, 0, 1);
                        (f.FPDFBitmap_Destroy)(bmp);
                        // BGRx non garantisce il quarto byte: opaco per GPUI.
                        for px in std::slice::from_raw_parts_mut(shm.as_ptr(), (j.w * j.h * 4) as usize).chunks_exact_mut(4) {
                            px[3] = 255;
                        }
                        status = 0;
                    }
                    open.push_front((j.key.page, page));
                    if open.len() > 8 {
                        (f.FPDF_ClosePage)(open.pop_back().unwrap().1);
                    }
                }
            }
            out.write_all(&status.to_le_bytes())?;
            out.write_all(&(t.elapsed().as_micros() as u32).to_le_bytes())?;
            out.flush()?;
        }
    }
    Ok(())
}
