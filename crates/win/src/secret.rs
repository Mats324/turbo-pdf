//! Segreti nell'archivio credenziali di Windows: mai nel file delle preferenze.
use anyhow::{Result, ensure};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows::Win32::Security::Credentials::*;
use windows::core::{HSTRING, PWSTR};

pub fn save(name: &str, value: &str) -> Result<()> {
    ensure!(value.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize, "la chiave è troppo lunga");
    let (mut target, mut blob) = (wide(name), value.as_bytes().to_vec());
    let c = CREDENTIALW { Type: CRED_TYPE_GENERIC, TargetName: PWSTR(target.as_mut_ptr()), CredentialBlobSize: blob.len() as u32, CredentialBlob: blob.as_mut_ptr(), Persist: CRED_PERSIST_LOCAL_MACHINE, LastWritten: FILETIME::default(), ..Default::default() };
    // `CRED_PERSIST_LOCAL_MACHINE`: solo questo utente su questo PC, senza copiarla su altri computer
    unsafe { CredWriteW(&c, 0)? };
    Ok(())
}
pub fn load(name: &str) -> Option<String> {
    unsafe {
        let mut p = std::ptr::null_mut();
        CredReadW(&HSTRING::from(name), CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let v = if c.CredentialBlobSize == 0 { Vec::new() } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec() };
        CredFree(p.cast());
        String::from_utf8(v).ok().filter(|s| !s.is_empty())
    }
}
pub fn remove(name: &str) -> Result<()> {
    match unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() != ERROR_NOT_FOUND.to_hresult() => Err(e.into()),
        _ => Ok(()),
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_and_forgets() {
        let n = format!("turboPDF/prova-{}", std::process::id());
        super::save(&n, "segreto à").unwrap();
        assert_eq!(super::load(&n).as_deref(), Some("segreto à"));
        super::remove(&n).unwrap();
        super::remove(&n).unwrap();
        assert_eq!(super::load(&n), None);
    }
}
