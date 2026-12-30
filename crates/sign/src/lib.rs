//! Firme digitali PAdES. La crittografia è di Windows: la chiave privata non passa mai da qui.
mod store;
mod verify;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use turbopdf_core::Rect;
use turbopdf_cos::field::Kind;
use turbopdf_cos::font::{Look, Typeset};
use turbopdf_cos::util::{self, n, page_geom, rect_obj, text};
use turbopdf_cos::{Editor, Object, Stream, annot, dictionary};
use windows::Win32::Security::Cryptography::*;
use windows::core::{HSTRING, PCSTR, PSTR};

pub use store::{Cert, from_file, list};
pub use verify::{Status, Trust, verify};

/// Spazio per la firma: certificati della catena e marca temporale compresi.
const ROOM: usize = 24 * 1024;

pub struct Request<'a> {
    pub cert: &'a Cert,
    pub page: usize,
    /// Riquadro visibile; `None` per una firma invisibile.
    pub rect: Option<Rect>,
    /// Campo firma già presente da usare.
    pub field: Option<String>,
    pub reason: &'a str,
    pub place: &'a str,
    /// Indirizzo di un servizio di marca temporale: richiede la rete.
    pub timestamp: Option<&'a str>,
    /// Certifica il documento: 1 nessuna modifica, 2 moduli, 3 anche commenti.
    pub certify: Option<i64>,
}

/// Firma e scrive il file. Le modifiche in sospeso fanno parte di ciò che si firma.
pub fn sign(e: &mut Editor, r: &Request, out: &Path) -> Result<()> {
    ensure!(e.doc().encryption_state.is_none(), "togli la password prima di firmare");
    ensure!(!matches!(e.certification(), Some(1)), "chi ha certificato questo documento non ammette altre firme");
    ensure!(r.certify.is_none() || !e.is_signed(), "si può certificare solo un documento non ancora firmato");
    ensure!(e.save_kind() == turbopdf_cos::SaveKind::Incremental, "salva il documento prima di firmarlo");
    let page = e.page_id(r.page)?;
    let field = match &r.field {
        Some(name) => Some(e.fields().into_iter().find(|f| f.name == *name && f.kind == Kind::Signature && f.value.is_empty()).with_context(|| format!("il campo firma «{name}» non è libero"))?),
        None => None,
    };
    let names: Vec<String> = e.fields().into_iter().map(|f| f.name).collect();
    let [y, mo, d, _, mi, _] = util::now();
    e.run("Firma digitale", |tx| {
        let mut sig = dictionary! {
            "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => "ETSI.CAdES.detached", "M" => util::date(), "Name" => text(&r.cert.subject),
            "ByteRange" => vec![0.into(), 9_999_999_999i64.into(), 9_999_999_999i64.into(), 9_999_999_999i64.into()],
            "Contents" => Object::String(vec![0; ROOM], turbopdf_cos::lopdf::StringFormat::Hexadecimal),
        };
        if !r.reason.is_empty() { sig.set("Reason", text(r.reason)) }
        if !r.place.is_empty() { sig.set("Location", text(r.place)) }
        if let Some(l) = r.certify {
            sig.set("Reference", vec![Object::Dictionary(dictionary! { "Type" => "SigRef", "TransformMethod" => "DocMDP", "TransformParams" => dictionary! { "Type" => "TransformParams", "V" => "1.2", "P" => l } })]);
        }
        let sig = tx.add(sig);
        let rect = field.as_ref().and_then(|f| f.widgets.first()).map(|w| w.rect).or(r.rect);
        let id = match &field {
            Some(f) => { tx.dict_mut(f.id)?.set("V", sig); f.widgets.first().map_or(f.id, |w| w.id) }
            None => {
                let name = (1..).map(|i| format!("Firma{i}")).find(|n| !names.contains(n)).unwrap();
                let id = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => text(&name), "V" => sig, "P" => page, "F" => 132, "Rect" => rect_obj(&rect.unwrap_or_default()) });
                annot::attach(tx, page, id)?;
                let root = tx.root()?;
                let af = tx.sub_dict(root, "AcroForm")?;
                let mut l = af.get(b"Fields").and_then(Object::as_array).cloned().unwrap_or_default();
                l.push(id.into());
                af.set("Fields", l);
                id
            }
        };
        let root = tx.root()?;
        tx.sub_dict(root, "AcroForm")?.set("SigFlags", 3);
        if r.certify.is_some() { tx.sub_dict(root, "Perms")?.set("DocMDP", sig) }
        if let Some(rect) = rect {
            let (w, h, m) = annot::upright(&page_geom(tx.doc(), page), &rect);
            let mut lines = vec!["Firmato digitalmente da".to_string(), r.cert.subject.clone(), format!("{d:02}/{mo:02}/{y} {h:02}:{mi:02} UTC")];
            if !r.reason.is_empty() { lines.push(r.reason.into()) }
            let t = Typeset::new(tx, &Look::sans(), &lines.concat(), "F")?;
            let widest = lines.iter().map(|l| t.width(l)).fold(0.1, f32::max);
            let size = ((w - 8.0) / widest).min((h - 6.0) / (lines.len() as f32 * 1.25)).clamp(2.0, 14.0);
            let mut s = format!("0.96 0.97 1 rg 0.4 0.5 0.8 RG 0.8 w 0.4 0.4 {} {} re B 0.1 0.1 0.2 rg BT {} TL 4 {} Td ", n(w - 0.8), n(h - 0.8), n(size * 1.25), n(h - 3.0 - size * 0.9));
            for l in &lines { s += &(t.show(l, size) + " T* ") }
            let mut f = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect_obj(&Rect::new(0.0, 0.0, w, h)), "Matrix" => m, "Resources" => dictionary! { "Font" => t.resources() } }, (s + "ET").into_bytes());
            f.compress()?;
            let ap = tx.add(f);
            tx.dict_mut(id)?.set("AP", dictionary! { "N" => ap });
        }
        tx.touch(page);
        Ok(())
    })?;
    // se qualcosa va storto il documento aperto torna com'era
    let made = (|| -> Result<Vec<u8>> {
        let mut b = e.to_incremental_bytes()?;
        let start = find_last(&b, &[b'0'; 1024]).context("spazio per la firma")?;
        let open = b[..start].iter().rposition(|c| *c == b'<').context("inizio della firma")?;
        let close = open + 1 + ROOM * 2;
        ensure!(b.get(close) == Some(&b'>'), "spazio per la firma non integro");
        let range = format!("0 {open} {} {}", close + 1, b.len() - close - 1);
        let mark = b"0 9999999999 9999999999 9999999999";
        let at = find_last(&b, mark).context("intervallo della firma")?;
        b[at..at + mark.len()].copy_from_slice(format!("{range:<w$}", w = mark.len()).as_bytes());
        let mut cms = detached(r.cert, &[&b[..open], &b[close + 1..]])?;
        if let Some(u) = r.timestamp { cms = stamp(&cms, u)? }
        ensure!(cms.len() <= ROOM, "la firma non entra nello spazio previsto");
        for (i, c) in cms.iter().enumerate() {
            b[open + 1 + 2 * i..open + 3 + 2 * i].copy_from_slice(format!("{c:02X}").as_bytes());
        }
        // nulla si scrive se la firma appena fatta non si verifica
        let s = verify(&b)?;
        let last = s.last().context("firma assente")?;
        ensure!(last.intact, "la firma appena creata non risulta valida: il file non è stato scritto");
        Ok(b)
    })();
    e.undo();
    let b = made?;
    let tmp = out.with_extension("pdf.firma.tmp");
    std::fs::write(&tmp, &b)?;
    std::fs::rename(&tmp, out).with_context(|| format!("non si può scrivere {}", out.display())).inspect_err(|_| { let _ = std::fs::remove_file(&tmp); })
}

fn find_last(b: &[u8], pat: &[u8]) -> Option<usize> {
    let i = b.windows(pat.len()).rposition(|w| w == pat)?;
    // per una sequenza ripetuta si torna al suo inizio
    if pat.iter().all(|c| *c == pat[0]) { Some(b[..i].iter().rposition(|c| *c != pat[0]).map_or(0, |p| p + 1)) } else { Some(i) }
}

fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut o = vec![tag];
    match body.len() {
        n if n < 128 => o.push(n as u8),
        n if n < 256 => o.extend([0x81, n as u8]),
        n => o.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    o.extend(body);
    o
}

/// CMS staccato con impronta SHA-256 e certificato firmatario fra gli attributi firmati, come chiede PAdES.
fn detached(c: &Cert, parts: &[&[u8]]) -> Result<Vec<u8>> {
    unsafe {
        let ctx = &*c.context();
        let raw = std::slice::from_raw_parts(ctx.pbCertEncoded, ctx.cbCertEncoded as usize);
        // SigningCertificateV2 { certs { ESSCertIDv2 { hash } } }: SHA-256 è l'algoritmo predefinito
        let mut ess = der(0x30, &der(0x30, &der(0x30, &der(0x04, &Sha256::digest(raw)))));
        let mut value = CRYPT_INTEGER_BLOB { cbData: ess.len() as u32, pbData: ess.as_mut_ptr() };
        let mut oid = *b"1.2.840.113549.1.9.16.2.47\0";
        let mut attr = CRYPT_ATTRIBUTE { pszObjId: PSTR(oid.as_mut_ptr()), cValue: 1, rgValue: &mut value };
        // tutta la catena, senza la radice: chi verifica può non averla
        let chain = c.chain();
        let mut certs: Vec<*mut CERT_CONTEXT> = chain.iter().map(|c| c.context().cast_mut()).collect();
        let mut sha = *b"2.16.840.1.101.3.4.2.1\0";
        let para = CRYPT_SIGN_MESSAGE_PARA {
            cbSize: size_of::<CRYPT_SIGN_MESSAGE_PARA>() as u32,
            dwMsgEncodingType: (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING).0,
            pSigningCert: c.context(),
            HashAlgorithm: CRYPT_ALGORITHM_IDENTIFIER { pszObjId: PSTR(sha.as_mut_ptr()), ..Default::default() },
            cMsgCert: certs.len() as u32,
            rgpMsgCert: certs.as_mut_ptr(),
            cAuthAttr: 1,
            rgAuthAttr: &mut attr,
            ..Default::default()
        };
        let ptrs: Vec<*const u8> = parts.iter().map(|p| p.as_ptr()).collect();
        let lens: Vec<u32> = parts.iter().map(|p| p.len() as u32).collect();
        let mut out = vec![0u8; ROOM * 2];
        let mut len = out.len() as u32;
        CryptSignMessage(&para, true, parts.len() as u32, Some(ptrs.as_ptr()), lens.as_ptr(), Some(out.as_mut_ptr()), &mut len).context("Windows non ha potuto usare la chiave di questo certificato")?;
        out.truncate(len as usize);
        Ok(out)
    }
}

/// Aggiunge la marca temporale RFC 3161 alla firma.
fn stamp(cms: &[u8], url: &str) -> Result<Vec<u8>> {
    ensure!(url.starts_with("https://") || url.starts_with("http://"), "indirizzo della marca temporale non valido");
    unsafe {
        let enc = (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING).0;
        let msg = CryptMsgOpenToDecode(enc, 0, 0, None, None, None);
        ensure!(!msg.is_null(), "firma non leggibile");
        let done = (|| -> Result<Vec<u8>> {
            CryptMsgUpdate(msg, Some(cms), true)?;
            let get = |kind: u32| -> Result<Vec<u8>> {
                let mut n = 0;
                CryptMsgGetParam(msg, kind, 0, None, &mut n)?;
                let mut b = vec![0u8; n as usize];
                CryptMsgGetParam(msg, kind, 0, Some(b.as_mut_ptr().cast()), &mut n)?;
                b.truncate(n as usize);
                Ok(b)
            };
            // si marca il valore della firma, non il documento
            let sig = get(CMSG_ENCRYPTED_DIGEST)?;
            let para = CRYPT_TIMESTAMP_PARA { fRequestCerts: true.into(), ..Default::default() };
            let mut ts = std::ptr::null_mut();
            CryptRetrieveTimeStamp(&HSTRING::from(url), 0, 20_000, PCSTR(b"2.16.840.1.101.3.4.2.1\0".as_ptr()), Some(&para), &sig, &mut ts, std::ptr::null_mut(), None).context("il servizio di marca temporale non ha risposto")?;
            let token = std::slice::from_raw_parts((*ts).pbEncoded, (*ts).cbEncoded as usize).to_vec();
            CryptMemFree(Some(ts.cast()));
            // Attribute { id-aa-timeStampToken, SET { token } }
            let oid = [0x06, 0x0B, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x10, 0x02, 0x0E];
            let mut attr = der(0x30, &[&oid[..], &der(0x31, &token)].concat());
            let add = CMSG_CTRL_ADD_SIGNER_UNAUTH_ATTR_PARA { cbSize: size_of::<CMSG_CTRL_ADD_SIGNER_UNAUTH_ATTR_PARA>() as u32, dwSignerIndex: 0, blob: CRYPT_INTEGER_BLOB { cbData: attr.len() as u32, pbData: attr.as_mut_ptr() } };
            CryptMsgControl(msg, 0, CMSG_CTRL_ADD_SIGNER_UNAUTH_ATTR, Some((&raw const add).cast()))?;
            get(CMSG_ENCODED_MESSAGE)
        })();
        let _ = CryptMsgClose(Some(msg));
        done
    }
}
