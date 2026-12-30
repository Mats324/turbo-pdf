//! Certificati: quelli personali di Windows (token e smart card compresi) o un file .pfx.
use std::path::Path;

use anyhow::{Context, Result, ensure};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::core::{HSTRING, w};

/// Certificato con chiave privata utilizzabile.
pub struct Cert {
    ptr: *const CERT_CONTEXT,
    pub subject: String,
    pub issuer: String,
    /// Scadenza, `28/12/2027`.
    pub until: String,
    pub expired: bool,
}
// Windows conta i riferimenti ai certificati in modo sicuro fra i thread.
unsafe impl Send for Cert {}
unsafe impl Sync for Cert {}

impl Clone for Cert {
    fn clone(&self) -> Self {
        unsafe { Self::wrap(CertDuplicateCertificateContext(Some(self.ptr))) }
    }
}
impl Drop for Cert {
    fn drop(&mut self) {
        unsafe {
            let _ = CertFreeCertificateContext(Some(self.ptr));
        }
    }
}

pub(crate) unsafe fn name(p: *const CERT_CONTEXT, flags: u32) -> String {
    unsafe {
        let n = CertGetNameStringW(p, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, None);
        let mut b = vec![0u16; n as usize];
        CertGetNameStringW(p, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, Some(&mut b));
        String::from_utf16_lossy(&b).trim_end_matches('\0').to_string()
    }
}
fn day(t: windows::Win32::Foundation::FILETIME) -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Time::FileTimeToSystemTime;
    let mut s = SYSTEMTIME::default();
    unsafe {
        let _ = FileTimeToSystemTime(&t, &mut s);
    }
    format!("{:02}/{:02}/{}", s.wDay, s.wMonth, s.wYear)
}

impl Cert {
    /// Prende possesso del riferimento.
    pub(crate) unsafe fn wrap(ptr: *const CERT_CONTEXT) -> Self {
        unsafe {
            let info = &*(*ptr).pCertInfo;
            let now = GetSystemTimeAsFileTime();
            let t = |f: windows::Win32::Foundation::FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
            Self { ptr, subject: name(ptr, 0), issuer: name(ptr, CERT_NAME_ISSUER_FLAG), until: day(info.NotAfter), expired: t(now) > t(info.NotAfter) || t(now) < t(info.NotBefore) }
        }
    }
    pub(crate) fn context(&self) -> *const CERT_CONTEXT {
        self.ptr
    }
    /// Il certificato e quelli intermedi, senza la radice.
    pub(crate) fn chain(&self) -> Vec<Cert> {
        unsafe {
            let para = CERT_CHAIN_PARA { cbSize: size_of::<CERT_CHAIN_PARA>() as u32, ..Default::default() };
            let mut out = Vec::new();
            let mut ch = std::ptr::null_mut();
            if CertGetCertificateChain(None, self.ptr, None, Some((*self.ptr).hCertStore), &para, CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, None, &mut ch).is_ok() {
                if (*ch).cChain > 0 {
                    let c = &**(*ch).rgpChain;
                    for i in 0..c.cElement as usize {
                        let e = &**c.rgpElement.add(i);
                        let root = i > 0 && e.TrustStatus.dwInfoStatus & CERT_TRUST_IS_SELF_SIGNED != 0;
                        if !root {
                            out.push(Self::wrap(CertDuplicateCertificateContext(Some(e.pCertContext))));
                        }
                    }
                }
                CertFreeCertificateChain(ch);
            }
            if out.is_empty() { vec![self.clone()] } else { out }
        }
    }
}

unsafe fn with_keys(store: HCERTSTORE) -> Vec<Cert> {
    let mut out = Vec::new();
    unsafe {
        let mut p: *const CERT_CONTEXT = std::ptr::null();
        loop {
            p = CertEnumCertificatesInStore(store, (!p.is_null()).then_some(p));
            if p.is_null() {
                break;
            }
            let mut n = 0;
            let key = CertGetCertificateContextProperty(p, CERT_KEY_PROV_INFO_PROP_ID, None, &mut n).is_ok() || CertGetCertificateContextProperty(p, CERT_KEY_CONTEXT_PROP_ID, None, &mut n).is_ok() || CertGetCertificateContextProperty(p, CERT_NCRYPT_KEY_HANDLE_PROP_ID, None, &mut n).is_ok();
            // l'uso dichiarato, quando c'è, deve ammettere la firma
            let mut usage = [0u8; 2];
            let ok = CertGetIntendedKeyUsage(X509_ASN_ENCODING, (*p).pCertInfo, &mut usage).is_ok();
            if key && (!ok || usage[0] as u32 & (CERT_DIGITAL_SIGNATURE_KEY_USAGE | CERT_NON_REPUDIATION_KEY_USAGE) != 0) {
                out.push(Cert::wrap(CertDuplicateCertificateContext(Some(p))));
            }
        }
    }
    out
}

/// Certificati personali con cui si può firmare.
pub fn list() -> Result<Vec<Cert>> {
    unsafe {
        let s = CertOpenSystemStoreW(None, w!("MY")).context("archivio certificati di Windows")?;
        let mut v = with_keys(s);
        let _ = CertCloseStore(Some(s), 0);
        v.sort_by_key(|c| (c.expired, c.subject.clone()));
        Ok(v)
    }
}

/// Certificato da un file `.pfx` o `.p12`: resta in memoria, non entra nell'archivio di Windows.
pub fn from_file(path: &Path, password: &str) -> Result<Cert> {
    let mut b = std::fs::read(path)?;
    let blob = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_mut_ptr() };
    unsafe {
        let s = PFXImportCertStore(&blob, &HSTRING::from(password), PKCS12_NO_PERSIST_KEY | PKCS12_ALWAYS_CNG_KSP).context("il file non è un certificato leggibile, o la password è sbagliata")?;
        let v = with_keys(s);
        // il certificato tiene vivo l'archivio finché serve
        let _ = CertCloseStore(Some(s), 0);
        ensure!(!v.is_empty(), "nel file non c'è un certificato con cui firmare");
        Ok(v.into_iter().next().unwrap())
    }
}
