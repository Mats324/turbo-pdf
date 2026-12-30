//! Password e permessi.
use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Result, ensure};
use lopdf::Permissions;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::{EncryptionState, EncryptionVersion};

use crate::editor::Editor;

#[derive(Clone, Copy, Debug)]
pub struct Allow {
    pub print: bool,
    pub copy: bool,
    pub edit: bool,
    pub comment: bool,
}

/// AES-256 (revisione 6). I permessi sono una richiesta ai lettori, non una protezione.
pub fn state(open: &str, owner: &str, allow: Allow) -> Result<EncryptionState> {
    ensure!(!open.is_empty() || !owner.is_empty(), "serve almeno una password");
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| anyhow::anyhow!("numeri casuali non disponibili: {e}"))?;
    // senza password del proprietario se ne usa una casuale: nessuno potrà togliere i limiti senza riscrivere il file
    let mut spare = [0u8; 24];
    getrandom::fill(&mut spare).map_err(|e| anyhow::anyhow!("numeri casuali non disponibili: {e}"))?;
    let spare: String = spare.iter().map(|b| format!("{b:02x}")).collect();
    let owner = if owner.is_empty() { spare.as_str() } else { owner };
    let mut p = Permissions::all();
    p.set(Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY, allow.print);
    p.set(Permissions::COPYABLE, allow.copy);
    p.set(Permissions::MODIFIABLE | Permissions::ASSEMBLABLE, allow.edit);
    p.set(Permissions::ANNOTABLE | Permissions::FILLABLE, allow.comment);
    let f: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    Ok(EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), f)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password: open,
        permissions: p,
    })?)
}

impl Editor {
    /// Protegge il documento; vale dal prossimo salvataggio.
    pub fn protect(&mut self, open: &str, owner: &str, allow: Allow) -> Result<()> {
        let s = state(open, owner, allow)?;
        self.set_encryption(Some((s, if open.is_empty() { owner } else { open }.to_string())));
        Ok(())
    }
    pub fn unprotect(&mut self) {
        self.set_encryption(None);
    }
}
