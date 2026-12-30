//! Messaggi fra app e worker. I pixel dei tasselli passano in memoria condivisa, il resto sul canale.
use std::io::{Read, Write};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use turbopdf_core::{Link, Outline, PageObjects, PageText};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::*;
use windows::core::HSTRING;

pub const TILE: u32 = 512;
/// Il tassello più grande ammesso (stampa ed esportazione usano fasce).
pub const MAX_PIXELS: usize = 4096 * 1024;
pub const SHM_BYTES: usize = MAX_PIXELS * 4;
/// Un messaggio più lungo è un errore o un attacco.
const MAX_MESSAGE: u32 = 1 << 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Source {
    File(String),
    Bytes(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tile {
    pub page: u32,
    /// Pixel per punto, in millesimi.
    pub scale: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Giri in più chiesti da chi legge.
    pub turn: u8,
    pub night: bool,
    pub annotations: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    Open { doc: u64, source: Source, password: Option<String> },
    Close { doc: u64 },
    Tile { doc: u64, tile: Tile },
    Text { doc: u64, page: u32 },
    Links { doc: u64, page: u32 },
    Outline { doc: u64 },
    Objects { doc: u64, page: u32, pictures: bool },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Reply {
    Opened { sizes: Vec<(f32, f32)> },
    Done,
    Tile,
    Text(PageText),
    Links(Vec<Link>),
    Outline(Vec<Outline>),
    Objects(PageObjects),
    /// Il worker è sano, la richiesta no.
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Failure {
    #[error("serve la password")]
    Password,
    #[error("il file non è un PDF leggibile")]
    Format,
    #[error("protezione non supportata")]
    Security,
    #[error("il file non si apre")]
    File,
    #[error("la pagina non è leggibile")]
    Page,
}

pub fn send(w: &mut impl Write, m: &impl Serialize) -> Result<()> {
    let b = postcard::to_stdvec(m)?;
    w.write_all(&(b.len() as u32).to_le_bytes())?;
    w.write_all(&b)?;
    Ok(w.flush()?)
}

pub fn receive<T: DeserializeOwned>(r: &mut impl Read) -> Result<T> {
    let mut n = [0; 4];
    r.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n);
    if n > MAX_MESSAGE {
        bail!("messaggio troppo lungo");
    }
    // si cresce mentre i dati arrivano: la lunghezza dichiarata non è attendibile
    let mut b = Vec::with_capacity(n.min(1 << 20) as usize);
    r.take(n as u64).read_to_end(&mut b)?;
    if b.len() != n as usize {
        bail!("canale interrotto");
    }
    Ok(postcard::from_bytes(&b)?)
}

pub struct Shm {
    handle: HANDLE,
    ptr: *mut u8,
}
// La memoria è usata da un solo thread per volta; l'altro processo scrive solo fra richiesta e risposta.
unsafe impl Send for Shm {}

impl Shm {
    pub fn open_or_create(name: &str) -> Result<Self> {
        unsafe {
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, SHM_BYTES as u32, &HSTRING::from(name))?;
            let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, SHM_BYTES);
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                bail!("memoria condivisa non disponibile");
            }
            Ok(Self { handle, ptr: view.Value.cast() })
        }
    }
    pub fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }
    pub fn copy(&self, len: usize) -> Vec<u8> {
        assert!(len <= SHM_BYTES);
        unsafe { std::slice::from_raw_parts(self.ptr, len) }.to_vec()
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr.cast() });
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Memoria privata di un processo, in byte.
pub fn private_bytes(pid: u32) -> u64 {
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::*;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        let ok = GetProcessMemoryInfo(h, (&raw mut c).cast(), size_of_val(&c) as u32).is_ok();
        let _ = CloseHandle(h);
        if ok { c.PrivateUsage as u64 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messages_survive_the_trip() {
        let mut b = Vec::new();
        send(&mut b, &Request::Text { doc: 7, page: 3 }).unwrap();
        assert!(matches!(receive::<Request>(&mut &b[..]).unwrap(), Request::Text { doc: 7, page: 3 }));
    }
    #[test]
    fn a_lying_length_is_an_error_not_an_allocation() {
        assert!(receive::<Reply>(&mut &[255, 255, 255, 255, 1][..]).is_err());
        assert!(receive::<Reply>(&mut &[255, 255, 255, 0, 1][..]).is_err());
    }
}
