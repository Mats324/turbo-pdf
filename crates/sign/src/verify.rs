//! Verifica: integrità, attendibilità del certificato e modifiche successive sono tre domande diverse.
use anyhow::{Context, Result};
use turbopdf_cos::lopdf::{Document, Object};
use turbopdf_cos::util::{get, read_text, show_date};
use windows::Win32::Security::Cryptography::*;

use crate::store::{Cert, name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// Catena fino a un'autorità che Windows riconosce.
    Trusted,
    /// Certificato valido ma emesso da chi Windows non conosce.
    UnknownIssuer,
    Expired,
    Revoked,
    Invalid,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub signer: String,
    pub issuer: String,
    /// Data dichiarata da chi firma, o attestata dalla marca temporale.
    pub date: String,
    pub reason: String,
    pub timestamped: bool,
    /// I byte firmati non sono cambiati.
    pub intact: bool,
    pub trust: Trust,
    /// La firma copre il file fino in fondo; altrimenti qualcosa è stato aggiunto dopo.
    pub covers_all: bool,
}

pub fn verify(file: &[u8]) -> Result<Vec<Status>> {
    let doc = Document::load_mem(file).context("il file non è un PDF leggibile")?;
    let mut sigs: Vec<(u64, Status)> = Vec::new();
    for o in doc.objects.values() {
        let Ok(d) = o.as_dict() else { continue };
        if !get(&doc, d, b"FT").as_name().is_ok_and(|n| n == b"Sig") { continue }
        let Ok(v) = get(&doc, d, b"V").as_dict() else { continue };
        let (Ok(r), Ok(c)) = (get(&doc, v, b"ByteRange").as_array(), get(&doc, v, b"Contents").as_str()) else { continue };
        let r: Vec<usize> = r.iter().filter_map(|o| if let Object::Integer(i) = o { usize::try_from(*i).ok() } else { None }).collect();
        let base = Status { signer: read_text(get(&doc, v, b"Name")), issuer: String::new(), date: show_date(&read_text(get(&doc, v, b"M"))), reason: read_text(get(&doc, v, b"Reason")), timestamped: false, intact: false, trust: Trust::Invalid, covers_all: false };
        let [a, b, e, f] = r[..] else { sigs.push((0, base)); continue };
        let end = e.saturating_add(f);
        // i due tratti devono coprire tutto tranne la firma stessa
        let sane = a == 0 && b < e && end <= file.len() && file.get(b) == Some(&b'<') && file.get(e - 1) == Some(&b'>') && e - b >= c.len() * 2;
        if !sane { sigs.push((end as u64, base)); continue }
        let s = check(&[&file[..b], &file[e..end]], c, base);
        sigs.push((end as u64, Status { covers_all: file[end..].iter().all(u8::is_ascii_whitespace), ..s }));
    }
    sigs.sort_by_key(|s| s.0);
    Ok(sigs.into_iter().map(|s| s.1).collect())
}

fn check(parts: &[&[u8]], cms: &[u8], mut s: Status) -> Status {
    // la firma è seguita da zeri di riempimento: la lunghezza vera è nell'intestazione DER
    let len = match cms { [0x30, 0x82, a, b, ..] => 4 + ((*a as usize) << 8 | *b as usize), [0x30, 0x83, a, b, c, ..] => 5 + ((*a as usize) << 16 | (*b as usize) << 8 | *c as usize), _ => cms.len() };
    let cms = &cms[..len.min(cms.len())];
    unsafe {
        let enc = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;
        let para = CRYPT_VERIFY_MESSAGE_PARA { cbSize: size_of::<CRYPT_VERIFY_MESSAGE_PARA>() as u32, dwMsgAndCertEncodingType: enc.0, ..Default::default() };
        let ptrs: Vec<*const u8> = parts.iter().map(|p| p.as_ptr()).collect();
        let lens: Vec<u32> = parts.iter().map(|p| p.len() as u32).collect();
        let mut cert = std::ptr::null_mut();
        s.intact = CryptVerifyDetachedMessageSignature(&para, 0, cms, parts.len() as u32, ptrs.as_ptr(), lens.as_ptr(), Some(&mut cert)).is_ok();
        // id-aa-timeStampToken fra gli attributi non firmati
        s.timestamped = cms.windows(13).any(|w| w == [0x06, 0x0B, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x10, 0x02, 0x0E]);
        if !cert.is_null() {
            let c = Cert::wrap(cert);
            (s.signer, s.issuer) = (name(cert, 0), c.issuer.clone());
            s.trust = trust(&c, cms);
        }
    }
    s
}

unsafe fn trust(c: &Cert, cms: &[u8]) -> Trust {
    unsafe {
        // i certificati intermedi viaggiano dentro la firma
        let blob = CRYPT_INTEGER_BLOB { cbData: cms.len() as u32, pbData: cms.as_ptr().cast_mut() };
        let extra = CertOpenStore(CERT_STORE_PROV_PKCS7, X509_ASN_ENCODING | PKCS_7_ASN_ENCODING, None, CERT_OPEN_STORE_FLAGS(0), Some((&raw const blob).cast())).ok();
        let para = CERT_CHAIN_PARA { cbSize: size_of::<CERT_CHAIN_PARA>() as u32, ..Default::default() };
        let mut ch = std::ptr::null_mut();
        // solo dati già presenti sul PC: verificare un documento non deve contattare nessuno
        let ok = CertGetCertificateChain(None, c.context(), None, extra, &para, CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, None, &mut ch).is_ok();
        let r = if ok {
            let e = (*ch).TrustStatus.dwErrorStatus;
            CertFreeCertificateChain(ch);
            if e == 0 { Trust::Trusted } else if e & CERT_TRUST_IS_REVOKED != 0 { Trust::Revoked } else if e & CERT_TRUST_IS_NOT_SIGNATURE_VALID != 0 { Trust::Invalid } else if e & CERT_TRUST_IS_NOT_TIME_VALID != 0 { Trust::Expired } else { Trust::UnknownIssuer }
        } else {
            Trust::Invalid
        };
        if let Some(s) = extra { let _ = CertCloseStore(Some(s), 0); }
        r
    }
}
