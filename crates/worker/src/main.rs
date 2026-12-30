//! Processo isolato che esegue PDFium. Non scrive su disco, non usa la rete.
//! Uso: turbopdf-worker <memoria condivisa> <pdfium.dll>
#![windows_subsystem = "windows"]
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::ffi::{CString, c_char, c_int, c_uint, c_ulong, c_void};

use anyhow::{Context, Result, bail};
use turbopdf_core::text::Font;
use turbopdf_core::{Char, Link, LinkTarget, Outline, PageGeom, PageObjects, PageText, Picture, Rect};
use turbopdf_ipc::{Failure, Reply, Request, Shm, Source, Tile, receive, send};

type Ptr = *mut c_void;
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SizeF(f32, f32);
/// Sinistra, alto, destra, basso: l'ordine di FS_RECTF.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct RectF(f32, f32, f32, f32);

#[repr(C)]
struct FileAccess {
    len: c_ulong,
    read: unsafe extern "C" fn(*mut c_void, c_ulong, *mut u8, c_ulong) -> c_int,
    file: *const File,
}
/// `File::open` ammette che altri rinominino o sostituiscano il file: così si salva senza chiudere il documento.
unsafe extern "C" fn read_block(file: *mut c_void, pos: c_ulong, buf: *mut u8, len: c_ulong) -> c_int {
    let (file, buf) = unsafe { (&*file.cast::<File>(), std::slice::from_raw_parts_mut(buf, len as usize)) };
    let mut done = 0;
    while done < buf.len() {
        match file.seek_read(&mut buf[done..], pos as u64 + done as u64) {
            Ok(n) if n > 0 => done += n,
            _ => return 0,
        }
    }
    1
}

/// Ambiente minimo richiesto da PDFium per disegnare i campi dei moduli. Nessuna azione viene eseguita.
#[repr(C)]
struct FormInfo {
    version: c_int,
    release: *const c_void,
    invalidate: extern "C" fn(Ptr, Ptr, f64, f64, f64, f64),
    selected: *const c_void,
    cursor: extern "C" fn(Ptr, c_int),
    timer: extern "C" fn(Ptr, c_int, *const c_void) -> c_int,
    kill_timer: extern "C" fn(Ptr, c_int),
    time: extern "C" fn(Ptr) -> Time,
    change: *const c_void,
    page: extern "C" fn(Ptr, Ptr, c_int) -> Ptr,
    current: extern "C" fn(Ptr, Ptr) -> Ptr,
    rotation: extern "C" fn(Ptr, Ptr) -> c_int,
    named: extern "C" fn(Ptr, *const c_char),
    rest: [usize; 24],
}
extern "C" fn no_invalidate(_: Ptr, _: Ptr, _: f64, _: f64, _: f64, _: f64) {}
extern "C" fn no_cursor(_: Ptr, _: c_int) {}
extern "C" fn no_timer(_: Ptr, _: c_int, _: *const c_void) -> c_int {
    0
}
#[repr(C)]
struct Time([u16; 8]);
extern "C" fn no_time(_: Ptr) -> Time {
    Time([0; 8])
}
extern "C" fn no_page(_: Ptr, _: Ptr, _: c_int) -> Ptr {
    std::ptr::null_mut()
}
extern "C" fn no_current(_: Ptr, _: Ptr) -> Ptr {
    std::ptr::null_mut()
}
extern "C" fn no_rotation(_: Ptr, _: Ptr) -> c_int {
    0
}
extern "C" fn no_named(_: Ptr, _: *const c_char) {}
fn form_info() -> Box<FormInfo> {
    let null = std::ptr::null();
    Box::new(FormInfo { version: 1, release: null, invalidate: no_invalidate, selected: null, cursor: no_cursor, timer: no_timer, kill_timer: no_cursor, time: no_time, change: null, page: no_page, current: no_current, rotation: no_rotation, named: no_named, rest: [0; 24] })
}

enum Backing {
    #[expect(dead_code, reason = "PDFium legge da qui finché il documento è aperto")]
    Bytes(Vec<u8>),
    #[expect(dead_code, reason = "PDFium legge da qui finché il documento è aperto")]
    File(Box<File>, Box<FileAccess>),
}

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
    FPDF_LoadCustomDocument: fn(*const FileAccess, *const c_char) -> Ptr;
    FPDF_LoadMemDocument64: fn(*const c_void, usize, *const c_char) -> Ptr;
    FPDF_GetLastError: fn() -> c_ulong;
    FPDF_CloseDocument: fn(Ptr);
    FPDF_GetPageCount: fn(Ptr) -> c_int;
    FPDF_GetPageSizeByIndexF: fn(Ptr, c_int, *mut SizeF) -> c_int;
    FPDF_LoadPage: fn(Ptr, c_int) -> Ptr;
    FPDF_ClosePage: fn(Ptr);
    FPDF_GetPageBoundingBox: fn(Ptr, *mut RectF) -> c_int;
    FPDFPage_GetRotation: fn(Ptr) -> c_int;
    FPDFBitmap_CreateEx: fn(c_int, c_int, c_int, Ptr, c_int) -> Ptr;
    FPDFBitmap_FillRect: fn(Ptr, c_int, c_int, c_int, c_int, u32) -> c_int;
    FPDFBitmap_Destroy: fn(Ptr);
    FPDFBitmap_GetBuffer: fn(Ptr) -> *const u8;
    FPDFBitmap_GetWidth: fn(Ptr) -> c_int;
    FPDFBitmap_GetHeight: fn(Ptr) -> c_int;
    FPDFBitmap_GetStride: fn(Ptr) -> c_int;
    FPDFBitmap_GetFormat: fn(Ptr) -> c_int;
    FPDFDOC_InitFormFillEnvironment: fn(Ptr, *mut FormInfo) -> Ptr;
    FPDFDOC_ExitFormFillEnvironment: fn(Ptr);
    FORM_OnAfterLoadPage: fn(Ptr, Ptr);
    FORM_OnBeforeClosePage: fn(Ptr, Ptr);
    FPDF_SetFormFieldHighlightAlpha: fn(Ptr, u8);
    FPDF_FFLDraw: fn(Ptr, Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDF_RenderPageBitmap: fn(Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDFText_LoadPage: fn(Ptr) -> Ptr;
    FPDFText_ClosePage: fn(Ptr);
    FPDFText_CountChars: fn(Ptr) -> c_int;
    FPDFText_GetUnicode: fn(Ptr, c_int) -> c_uint;
    FPDFText_IsGenerated: fn(Ptr, c_int) -> c_int;
    FPDFText_GetFontSize: fn(Ptr, c_int) -> f64;
    FPDFText_GetFontInfo: fn(Ptr, c_int, *mut c_void, c_ulong, *mut c_int) -> c_ulong;
    FPDFText_GetFontWeight: fn(Ptr, c_int) -> c_int;
    FPDFText_GetFillColor: fn(Ptr, c_int, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_int;
    FPDFText_GetLooseCharBox: fn(Ptr, c_int, *mut RectF) -> c_int;
    FPDFBookmark_GetFirstChild: fn(Ptr, Ptr) -> Ptr;
    FPDFBookmark_GetNextSibling: fn(Ptr, Ptr) -> Ptr;
    FPDFBookmark_GetTitle: fn(Ptr, *mut c_void, c_ulong) -> c_ulong;
    FPDFBookmark_GetDest: fn(Ptr, Ptr) -> Ptr;
    FPDFBookmark_GetAction: fn(Ptr) -> Ptr;
    FPDFDest_GetDestPageIndex: fn(Ptr, Ptr) -> c_int;
    FPDFDest_GetLocationInPage: fn(Ptr, *mut c_int, *mut c_int, *mut c_int, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFAction_GetType: fn(Ptr) -> c_ulong;
    FPDFAction_GetDest: fn(Ptr, Ptr) -> Ptr;
    FPDFAction_GetURIPath: fn(Ptr, Ptr, *mut c_void, c_ulong) -> c_ulong;
    FPDFLink_Enumerate: fn(Ptr, *mut c_int, *mut Ptr) -> c_int;
    FPDFLink_GetDest: fn(Ptr, Ptr) -> Ptr;
    FPDFLink_GetAction: fn(Ptr) -> Ptr;
    FPDFLink_GetAnnotRect: fn(Ptr, *mut RectF) -> c_int;
    FPDFPage_CountObjects: fn(Ptr) -> c_int;
    FPDFPage_GetObject: fn(Ptr, c_int) -> Ptr;
    FPDFPageObj_GetType: fn(Ptr) -> c_int;
    FPDFPageObj_GetMatrix: fn(Ptr, *mut [f32; 6]) -> c_int;
    FPDFPath_CountSegments: fn(Ptr) -> c_int;
    FPDFPath_GetPathSegment: fn(Ptr, c_int) -> Ptr;
    FPDFPathSegment_GetType: fn(Ptr) -> c_int;
    FPDFPathSegment_GetPoint: fn(Ptr, *mut f32, *mut f32) -> c_int;
    FPDFPageObj_GetBounds: fn(Ptr, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFImageObj_GetRenderedBitmap: fn(Ptr, Ptr, Ptr) -> Ptr;
    FPDFFormObj_CountObjects: fn(Ptr) -> c_int;
    FPDFFormObj_GetObject: fn(Ptr, c_ulong) -> Ptr;
}

struct Doc {
    ptr: Ptr,
    form: Ptr,
    _info: Box<FormInfo>,
    _backing: Backing,
    sizes: Vec<SizeF>,
}

struct Worker {
    f: Api,
    shm: Shm,
    docs: HashMap<u64, Doc>,
    /// Pagine già analizzate, dalla più recente.
    pages: VecDeque<(u64, u32, Ptr)>,
}

/// Sopra questa soglia le pagine tenute aperte costano più di quanto fanno risparmiare.
const MEMORY_LIMIT: u64 = 256 << 20;

impl Worker {
    fn page(&mut self, doc: u64, page: u32) -> Result<Ptr, Failure> {
        if let Some(i) = self.pages.iter().position(|p| (p.0, p.1) == (doc, page)) {
            let p = self.pages.remove(i).unwrap();
            self.pages.push_front(p);
            return Ok(p.2);
        }
        let d = self.docs.get(&doc).ok_or(Failure::File)?;
        if page as usize >= d.sizes.len() {
            return Err(Failure::Page);
        }
        let ptr = unsafe { (self.f.FPDF_LoadPage)(d.ptr, page as c_int) };
        if ptr.is_null() {
            return Err(Failure::Page);
        }
        if !d.form.is_null() {
            unsafe { (self.f.FORM_OnAfterLoadPage)(ptr, d.form) };
        }
        self.pages.push_front((doc, page, ptr));
        Ok(ptr)
    }
    fn close_page(&self, p: &(u64, u32, Ptr)) {
        unsafe {
            if let Some(d) = self.docs.get(&p.0).filter(|d| !d.form.is_null()) {
                (self.f.FORM_OnBeforeClosePage)(p.2, d.form);
            }
            (self.f.FPDF_ClosePage)(p.2);
        }
    }
    fn trim(&mut self) {
        let keep = if turbopdf_ipc::private_bytes(std::process::id()) > MEMORY_LIMIT { 1 } else { 8 };
        while self.pages.len() > keep {
            let p = self.pages.pop_back().unwrap();
            self.close_page(&p);
        }
    }
    fn close(&mut self, doc: u64) {
        let (gone, stay): (VecDeque<_>, _) = self.pages.drain(..).partition(|p| p.0 == doc);
        self.pages = stay;
        gone.iter().for_each(|p| self.close_page(p));
        unsafe {
            if let Some(d) = self.docs.remove(&doc) {
                if !d.form.is_null() {
                    (self.f.FPDFDOC_ExitFormFillEnvironment)(d.form);
                }
                (self.f.FPDF_CloseDocument)(d.ptr);
            }
        }
    }

    fn open(&mut self, doc: u64, source: Source, password: Option<String>) -> Result<Reply, Failure> {
        self.close(doc);
        let pw = password.and_then(|p| CString::new(p).ok());
        let pw = pw.as_ref().map_or(std::ptr::null(), |p| p.as_ptr());
        let (ptr, backing) = unsafe {
            match source {
                Source::File(p) => {
                    let file = Box::new(File::open(p).map_err(|_| Failure::File)?);
                    let len = file.metadata().map_err(|_| Failure::File)?.len();
                    let access = Box::new(FileAccess { len: len.try_into().map_err(|_| Failure::File)?, read: read_block, file: &*file });
                    ((self.f.FPDF_LoadCustomDocument)(&*access, pw), Backing::File(file, access))
                }
                Source::Bytes(b) => ((self.f.FPDF_LoadMemDocument64)(b.as_ptr().cast(), b.len(), pw), Backing::Bytes(b)),
            }
        };
        if ptr.is_null() {
            return Err(match unsafe { (self.f.FPDF_GetLastError)() } {
                2 => Failure::File,
                4 => Failure::Password,
                5 => Failure::Security,
                _ => Failure::Format,
            });
        }
        let n = unsafe { (self.f.FPDF_GetPageCount)(ptr) };
        let sizes: Vec<SizeF> = (0..n)
            .map(|i| {
                let mut s = SizeF::default();
                unsafe { (self.f.FPDF_GetPageSizeByIndexF)(ptr, i, &mut s) };
                // una pagina senza misure valide resta visibile come foglio bianco
                if s.0 > 0.0 && s.1 > 0.0 && s.0.is_finite() && s.1.is_finite() { s } else { SizeF(595.0, 842.0) }
            })
            .collect();
        let out = sizes.iter().map(|s| (s.0, s.1)).collect();
        let mut info = form_info();
        let form = unsafe { (self.f.FPDFDOC_InitFormFillEnvironment)(ptr, &mut *info) };
        if !form.is_null() {
            unsafe { (self.f.FPDF_SetFormFieldHighlightAlpha)(form, 0) };
        }
        self.docs.insert(doc, Doc { ptr, form, _info: info, _backing: backing, sizes });
        Ok(Reply::Opened { sizes: out })
    }

    fn tile(&mut self, doc: u64, t: Tile) -> Result<Reply, Failure> {
        let px = t.w as usize * t.h as usize;
        if px == 0 || px > turbopdf_ipc::MAX_PIXELS {
            return Err(Failure::Page);
        }
        let page = self.page(doc, t.page)?;
        let s = self.docs[&doc].sizes[t.page as usize];
        let (sw, sh) = if t.turn % 2 == 0 { (s.0, s.1) } else { (s.1, s.0) };
        let k = t.scale as f32 / 1000.0;
        unsafe {
            // 3 = BGRx
            let bmp = (self.f.FPDFBitmap_CreateEx)(t.w as c_int, t.h as c_int, 3, self.shm.as_ptr().cast(), (t.w * 4) as c_int);
            if bmp.is_null() {
                return Err(Failure::Page);
            }
            (self.f.FPDFBitmap_FillRect)(bmp, 0, 0, t.w as c_int, t.h as c_int, 0xFFFF_FFFF);
            let (x, y, w, h, turn) = (-(t.x as c_int), -(t.y as c_int), (sw * k).round() as c_int, (sh * k).round() as c_int, (t.turn % 4) as c_int);
            (self.f.FPDF_RenderPageBitmap)(bmp, page, x, y, w, h, turn, t.annotations as c_int);
            // le annotazioni non comprendono i campi dei moduli: si disegnano a parte
            let form = self.docs[&doc].form;
            if t.annotations && !form.is_null() {
                (self.f.FPDF_FFLDraw)(form, bmp, page, x, y, w, h, turn, 0);
            }
            (self.f.FPDFBitmap_Destroy)(bmp);
            for p in std::slice::from_raw_parts_mut(self.shm.as_ptr(), px * 4).chunks_exact_mut(4) {
                if t.night {
                    // si inverte la luminosità e non la tinta: i rossi restano rossi
                    let (b, g, r) = (p[0] as i32, p[1] as i32, p[2] as i32);
                    let d = 255 - r.max(g).max(b) - r.min(g).min(b);
                    let f = |c: i32| (28 + (c + d).clamp(0, 255) * 200 / 255) as u8;
                    (p[0], p[1], p[2]) = (f(b), f(g), f(r));
                }
                p[3] = 255;
            }
        }
        Ok(Reply::Tile)
    }

    fn geom(&self, page: Ptr) -> PageGeom {
        let mut b = RectF::default();
        let rot = unsafe {
            (self.f.FPDF_GetPageBoundingBox)(page, &mut b);
            (self.f.FPDFPage_GetRotation)(page)
        };
        PageGeom { crop: Rect::new(b.0, b.3, b.2, b.1), rot: rot.rem_euclid(4) as u8 }
    }

    fn text(&mut self, doc: u64, page: u32) -> Result<Reply, Failure> {
        let ptr = self.page(doc, page)?;
        let geom = self.geom(ptr);
        let f = &self.f;
        let (mut chars, mut fonts) = (Vec::new(), Vec::<Font>::new());
        unsafe {
            let tp = (f.FPDFText_LoadPage)(ptr);
            if tp.is_null() {
                return Err(Failure::Page);
            }
            let mut high = 0u32;
            let mut seen: HashMap<(Vec<u8>, c_int, c_int), u16> = HashMap::new();
            for i in 0..(f.FPDFText_CountChars)(tp) {
                let mut u = (f.FPDFText_GetUnicode)(tp, i);
                if (0xD800..0xDC00).contains(&u) {
                    high = u;
                    continue;
                }
                if (0xDC00..0xE000).contains(&u) && high != 0 {
                    u = 0x10000 + ((high - 0xD800) << 10) + (u - 0xDC00);
                    high = 0;
                }
                let mut r = RectF::default();
                (f.FPDFText_GetLooseCharBox)(tp, i, &mut r);
                let mut name = [0u8; 128];
                let mut flags = 0;
                let n = (f.FPDFText_GetFontInfo)(tp, i, name.as_mut_ptr().cast(), 128, &mut flags) as usize;
                let name = name[..n.min(128)].split(|c| *c == 0).next().unwrap_or(&[]).to_vec();
                let weight = (f.FPDFText_GetFontWeight)(tp, i);
                let font = *seen.entry((name, flags, weight)).or_insert_with_key(|k| {
                    let full = String::from_utf8_lossy(&k.0).into_owned();
                    let name = full.split_once('+').map_or(full.as_str(), |p| p.1).to_string();
                    let low = name.to_lowercase();
                    fonts.push(Font {
                        bold: k.2 >= 600 || low.contains("bold") || low.contains("medi") || low.contains("black") || k.1 & (1 << 18) != 0,
                        italic: k.1 & 64 != 0 || low.contains("ital") || low.contains("obli"),
                        mono: k.1 & 1 != 0 || low.contains("mono") || low.contains("courier") || low.contains("consol") || low.contains("cmtt") || low.contains("nimbusmon") || low.contains("typewriter"),
                        serif: k.1 & 2 != 0 || low.contains("times") || low.contains("serif") || low.contains("roman") || low.contains("nimbusrom"),
                        name,
                    });
                    (fonts.len() - 1) as u16
                });
                let (mut cr, mut cg, mut cb, mut ca) = (0, 0, 0, 0);
                (f.FPDFText_GetFillColor)(tp, i, &mut cr, &mut cg, &mut cb, &mut ca);
                chars.push(Char {
                    c: char::from_u32(u).unwrap_or('\u{fffd}'),
                    rect: Rect::new(r.0, r.3, r.2, r.1),
                    size: (f.FPDFText_GetFontSize)(tp, i) as f32,
                    font,
                    color: [cr as u8, cg as u8, cb as u8],
                    made: (f.FPDFText_IsGenerated)(tp, i) == 1,
                });
            }
            (f.FPDFText_ClosePage)(tp);
        }
        Ok(Reply::Text(PageText { geom, chars, fonts }))
    }

    fn dest(&self, doc: Ptr, dest: Ptr) -> Option<(u32, Option<f32>)> {
        if dest.is_null() {
            return None;
        }
        let page = unsafe { (self.f.FPDFDest_GetDestPageIndex)(doc, dest) };
        let (mut hx, mut hy, mut hz, mut x, mut y, mut z) = (0, 0, 0, 0.0, 0.0, 0.0);
        let ok = unsafe { (self.f.FPDFDest_GetLocationInPage)(dest, &mut hx, &mut hy, &mut hz, &mut x, &mut y, &mut z) };
        (page >= 0).then_some((page as u32, (ok != 0 && hy != 0).then_some(y)))
    }

    fn links(&mut self, doc: u64, page: u32) -> Result<Reply, Failure> {
        let p = self.page(doc, page)?;
        let d = self.docs[&doc].ptr;
        let f = &self.f;
        let mut out = Vec::new();
        let (mut pos, mut link) = (0, std::ptr::null_mut());
        unsafe {
            while (f.FPDFLink_Enumerate)(p, &mut pos, &mut link) != 0 && out.len() < 5000 {
                let mut r = RectF::default();
                if (f.FPDFLink_GetAnnotRect)(link, &mut r) == 0 {
                    continue;
                }
                let action = (f.FPDFLink_GetAction)(link);
                let mut target = self.dest(d, (f.FPDFLink_GetDest)(d, link));
                let mut uri = None;
                if target.is_none() && !action.is_null() {
                    match (f.FPDFAction_GetType)(action) {
                        1 => target = self.dest(d, (f.FPDFAction_GetDest)(d, action)),
                        3 => {
                            let mut b = vec![0u8; 4096];
                            let n = (f.FPDFAction_GetURIPath)(d, action, b.as_mut_ptr().cast(), 4096) as usize;
                            if (2..=4096).contains(&n) {
                                uri = Some(String::from_utf8_lossy(&b[..n - 1]).into_owned());
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(target) = target.map(|t| LinkTarget::Page(t.0, t.1)).or(uri.map(LinkTarget::Uri)) {
                    out.push(Link { rect: Rect::new(r.0, r.3, r.2, r.1), target });
                }
            }
        }
        Ok(Reply::Links(out))
    }

    fn outline(&self, doc: u64) -> Result<Reply, Failure> {
        let d = self.docs.get(&doc).ok_or(Failure::File)?.ptr;
        let f = &self.f;
        let mut out = Vec::new();
        // un indice può contenere cicli: ogni voce si visita una volta
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![(unsafe { (f.FPDFBookmark_GetFirstChild)(d, std::ptr::null_mut()) }, 0u16)];
        while let Some((b, level)) = stack.pop() {
            if b.is_null() || !seen.insert(b) || out.len() > 50_000 {
                continue;
            }
            unsafe {
                let n = (f.FPDFBookmark_GetTitle)(b, std::ptr::null_mut(), 0) as usize;
                let mut t = vec![0u16; (n / 2).min(4096)];
                (f.FPDFBookmark_GetTitle)(b, t.as_mut_ptr().cast(), (t.len() * 2) as c_ulong);
                let mut dest = self.dest(d, (f.FPDFBookmark_GetDest)(d, b));
                if dest.is_none() {
                    let a = (f.FPDFBookmark_GetAction)(b);
                    if !a.is_null() && (f.FPDFAction_GetType)(a) == 1 {
                        dest = self.dest(d, (f.FPDFAction_GetDest)(d, a));
                    }
                }
                out.push(Outline { title: String::from_utf16_lossy(&t).trim_end_matches('\0').trim().to_string(), level, page: dest.map(|d| d.0), y: dest.and_then(|d| d.1) });
                stack.push(((f.FPDFBookmark_GetNextSibling)(d, b), level));
                if level < 32 {
                    stack.push(((f.FPDFBookmark_GetFirstChild)(d, b), level + 1));
                }
            }
        }
        Ok(Reply::Outline(out))
    }

    /// Curve o tratti obliqui: né bordi di tabella né riquadri.
    unsafe fn is_drawing(&self, o: Ptr) -> bool {
        let f = &self.f;
        unsafe {
            let n = (f.FPDFPath_CountSegments)(o).min(64);
            let mut last = (0.0f32, 0.0f32);
            (0..n).any(|i| {
                let s = (f.FPDFPath_GetPathSegment)(o, i);
                if s.is_null() { return false }
                let (mut x, mut y) = (0.0, 0.0);
                (f.FPDFPathSegment_GetPoint)(s, &mut x, &mut y);
                let from = std::mem::replace(&mut last, (x, y));
                match (f.FPDFPathSegment_GetType)(s) {
                    1 => true,
                    0 => (x - from.0).abs() > 0.8 && (y - from.1).abs() > 0.8,
                    _ => false,
                }
            })
        }
    }

    fn objects(&mut self, doc: u64, page: u32, pictures: bool) -> Result<Reply, Failure> {
        let p = self.page(doc, page)?;
        let d = self.docs[&doc].ptr;
        let f = &self.f;
        let mut out = PageObjects::default();
        let mut total = 0usize;
        unsafe {
            const SAME: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            let mut todo: Vec<(Ptr, u32, [f32; 6])> = (0..(f.FPDFPage_CountObjects)(p)).rev().map(|i| ((f.FPDFPage_GetObject)(p, i), 0, SAME)).collect();
            while let Some((o, depth, m)) = todo.pop() {
                if o.is_null() {
                    continue;
                }
                let (mut l, mut b, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
                (f.FPDFPageObj_GetBounds)(o, &mut l, &mut b, &mut r, &mut t);
                // dentro un modulo le misure sono le sue: vanno riportate alla pagina
                let at = |x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
                let c = [at(l, b), at(r, b), at(l, t), at(r, t)];
                let rect = Rect::new(c.iter().map(|c| c.0).fold(f32::MAX, f32::min), c.iter().map(|c| c.1).fold(f32::MAX, f32::min), c.iter().map(|c| c.0).fold(f32::MIN, f32::max), c.iter().map(|c| c.1).fold(f32::MIN, f32::max));
                match (f.FPDFPageObj_GetType)(o) {
                    2 if out.drawings.len() < 20_000 && self.is_drawing(o) => out.drawings.push(rect),
                    2 if (rect.w() < 2.5) != (rect.h() < 2.5) && out.rules.len() < 20_000 => out.rules.push(rect),
                    // un riquadro vale i suoi quattro lati
                    2 if rect.w() > 8.0 && rect.h() > 8.0 && out.rules.len() < 20_000 => {
                        out.rules.push(Rect { t: rect.b + 0.5, ..rect });
                        out.rules.push(Rect { b: rect.t - 0.5, ..rect });
                        out.rules.push(Rect { r: rect.l + 0.5, ..rect });
                        out.rules.push(Rect { l: rect.r - 0.5, ..rect });
                    }
                    3 => {
                        if out.images.len() < 20_000 { out.images.push(rect) }
                        if !pictures || total >= 256 << 20 { continue }
                        let bmp = (f.FPDFImageObj_GetRenderedBitmap)(d, p, o);
                        if bmp.is_null() {
                            continue;
                        }
                        let (w, h, stride) = ((f.FPDFBitmap_GetWidth)(bmp) as usize, (f.FPDFBitmap_GetHeight)(bmp) as usize, (f.FPDFBitmap_GetStride)(bmp) as usize);
                        let buf = (f.FPDFBitmap_GetBuffer)(bmp);
                        // 4 = BGRA: ciò che restituisce questa funzione
                        if !buf.is_null() && (f.FPDFBitmap_GetFormat)(bmp) == 4 && w * h > 0 {
                            let src = std::slice::from_raw_parts(buf, stride * h);
                            let mut rgba = Vec::with_capacity(w * h * 4);
                            for row in src.chunks_exact(stride) {
                                rgba.extend(row[..w * 4].chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
                            }
                            total += rgba.len();
                            out.pictures.push(Picture { rect, w: w as u32, h: h as u32, rgba });
                        }
                        (f.FPDFBitmap_Destroy)(bmp);
                    }
                    5 if depth < 8 => {
                        let mut n = SAME;
                        (f.FPDFPageObj_GetMatrix)(o, &mut n);
                        let q = [n[0] * m[0] + n[1] * m[2], n[0] * m[1] + n[1] * m[3], n[2] * m[0] + n[3] * m[2], n[2] * m[1] + n[3] * m[3], n[4] * m[0] + n[5] * m[2] + m[4], n[4] * m[1] + n[5] * m[3] + m[5]];
                        todo.extend((0..(f.FPDFFormObj_CountObjects)(o)).rev().map(|i| ((f.FPDFFormObj_GetObject)(o, i as c_ulong), depth + 1, q)));
                    }
                    _ => {}
                }
            }
        }
        Ok(Reply::Objects(out))
    }

    fn handle(&mut self, r: Request) -> Reply {
        match r {
            Request::Open { doc, source, password } => self.open(doc, source, password),
            Request::Close { doc } => {
                self.close(doc);
                Ok(Reply::Done)
            }
            Request::Tile { doc, tile } => self.tile(doc, tile),
            Request::Text { doc, page } => self.text(doc, page),
            Request::Links { doc, page } => self.links(doc, page),
            Request::Outline { doc } => self.outline(doc),
            Request::Objects { doc, page, pictures } => self.objects(doc, page, pictures),
        }
        .unwrap_or_else(Reply::Failed)
    }
}

/// Rinuncia ai privilegi: da qui il processo legge i file ma non può scrivere fra quelli dell'utente,
/// né tornare indietro. Vale anche se un PDF ostile prende il controllo di PDFium.
fn drop_privileges() -> Result<()> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::*;
    use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
    use windows::Win32::System::Threading::*;
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT | TOKEN_QUERY, &mut token)?;
        let mut sid = PSID::default();
        // S-1-16-4096: integrità bassa
        let label = SID_IDENTIFIER_AUTHORITY { Value: [0, 0, 0, 0, 0, 16] };
        AllocateAndInitializeSid(&label, 1, 4096, 0, 0, 0, 0, 0, 0, 0, &mut sid)?;
        let l = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: SE_GROUP_INTEGRITY as u32 } };
        let done = SetTokenInformation(token, TokenIntegrityLevel, (&raw const l).cast(), size_of_val(&l) as u32 + GetLengthSid(sid));
        FreeSid(sid);
        let _ = CloseHandle(token);
        let _ = LocalFree(Some(HLOCAL::default()));
        Ok(done?)
    }
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let [_, shm, dll] = &a[..] else { bail!("argomenti") };
    let shm = Shm::open_or_create(shm)?;
    let lib = unsafe { libloading::Library::new(dll) }.context("pdfium.dll")?;
    let f = unsafe { Api::load(&lib)? };
    unsafe { (f.FPDF_InitLibrary)() };
    drop_privileges().context("isolamento")?;
    let mut w = Worker { f, shm, docs: HashMap::new(), pages: VecDeque::new() };
    let (mut inp, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
    while let Ok(r) = receive::<Request>(&mut inp) {
        let reply = w.handle(r);
        send(&mut out, &reply)?;
        w.trim();
    }
    Ok(())
}
