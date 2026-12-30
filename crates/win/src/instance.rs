//! Una sola finestra: chi parte per secondo consegna i file a chi è già aperto.
use std::io::{Read, Write};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::HSTRING;

/// Un messaggio più lungo di così non viene da turboPDF.
const LIMIT: usize = 1 << 20;

pub enum Role {
    /// Primo processo: riceve i messaggi degli altri.
    First(Listener),
    /// Il messaggio è arrivato a chi era già aperto.
    Delivered,
}

pub struct Listener {
    name: HSTRING,
    first: OwnedHandle,
}

fn create(name: &HSTRING, first: bool) -> windows::core::Result<OwnedHandle> {
    let open = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
    // la protezione predefinita lascia scrivere solo a questo utente; i PC in rete sono esclusi
    let h = unsafe { CreateNamedPipeW(name, open, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 64, 65536, 0, None) };
    if h == INVALID_HANDLE_VALUE { return Err(windows::core::Error::from_thread()) }
    Ok(unsafe { OwnedHandle::from_raw_handle(h.0) })
}

/// `key` distingue utenti e configurazioni; `message` è ciò che va consegnato se un'altra copia è già aperta.
pub fn claim(key: &str, message: &str) -> std::io::Result<Role> {
    let path = format!(r"\\.\pipe\turboPDF-{key}");
    let name = HSTRING::from(&path);
    for _ in 0..40 {
        if let Ok(first) = create(&name, true) {
            return Ok(Role::First(Listener { name, first }));
        }
        match std::fs::OpenOptions::new().read(true).write(true).open(&path) {
            Ok(mut f) => {
                // senza permesso Windows lascerebbe la finestra dietro alle altre
                unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
                f.write_all(&(message.len() as u32).to_le_bytes())?;
                f.write_all(message.as_bytes())?;
                // chiudere prima della conferma farebbe perdere il messaggio
                f.read_exact(&mut [0])?;
                return Ok(Role::Delivered);
            }
            // l'altra copia sta servendo qualcuno, o si sta chiudendo
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) || e.kind() == std::io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::TimedOut.into())
}

fn receive(f: &mut std::fs::File) -> std::io::Result<String> {
    let mut n = [0; 4];
    f.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n) as usize;
    if n > LIMIT { return Err(std::io::ErrorKind::InvalidData.into()) }
    let mut b = vec![0; n];
    f.read_exact(&mut b)?;
    f.write_all(&[1])?;
    // aspetta che l'altro legga la conferma: distruggere il canale la cancellerebbe
    f.sync_all()?;
    String::from_utf8(b).map_err(|_| std::io::ErrorKind::InvalidData.into())
}

impl Listener {
    /// Riceve finché il programma vive, su un thread suo.
    pub fn listen(self, mut on: impl FnMut(String) + Send + 'static) {
        std::thread::Builder::new().name("altre copie".into()).spawn(move || {
            use std::os::windows::io::AsRawHandle;
            let mut h = self.first;
            loop {
                let ok = match unsafe { ConnectNamedPipe(windows::Win32::Foundation::HANDLE(h.as_raw_handle()), None) } {
                    Ok(()) => true,
                    Err(e) => e.code() == ERROR_PIPE_CONNECTED.to_hresult(),
                };
                // la porta successiva si apre prima di servire questa: nessuno trova chiuso
                let Ok(next) = create(&self.name, false) else { return };
                if ok {
                    if let Ok(s) = receive(&mut std::fs::File::from(h)) { on(s) }
                }
                h = next;
            }
        }).expect("thread");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_second_copy_delivers_and_leaves() {
        let key = format!("prova-{}", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        let Role::First(l) = claim(&key, "").unwrap() else { panic!("doveva essere la prima") };
        l.listen(move |s| tx.send(s).unwrap());
        for i in 0..5 {
            assert!(matches!(claim(&key, &format!("file {i} è")).unwrap(), Role::Delivered));
        }
        let mut got: Vec<_> = (0..5).map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        got.sort();
        assert_eq!(got[4], "file 4 è");
    }
}
