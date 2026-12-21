use super::*;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use veildraft_core::{CredentialStore, Error, Result as CoreResult, remember::Scope, storage};
use zeroize::Zeroizing;

pub(super) type Key = Zeroizing<[u8; 32]>;
pub(super) struct Device {
    pub root: PathBuf,
    pub key: Option<Key>,
}

impl Device {
    fn slot(&self, scope: Scope, dir: &Path, account: &str) -> CoreResult<(PathBuf, String)> {
        if folder::directory(dir)? != dir {
            return Err(Error::Credentials);
        }
        let role = match scope {
            Scope::Batch
                if veildraft_core::quick::valid_id(account)
                    && dir == self.root.join("quick").join(account) =>
            {
                "batch"
            }
            Scope::Rules if dir == self.root && veildraft_core::quick::valid_id(account) => "rules",
            Scope::Rules
                if dir == self.root.join("readonly-packs") && account == "readonly-packs" =>
            {
                "packs"
            }
            _ => return Err(Error::Credentials),
        };
        Ok((
            dir.join("identity.sealed"),
            format!("VeilDraft/v1/{role}/{account}"),
        ))
    }
    fn cipher(&self) -> CoreResult<XChaCha20Poly1305> {
        let key = self.key.as_ref().ok_or(Error::Credentials)?;
        Ok(XChaCha20Poly1305::new((&**key).into()))
    }
}
impl CredentialStore for Device {
    fn save(&self, scope: Scope, dir: &Path, account: &str, bytes: &[u8]) -> CoreResult<()> {
        let (path, aad) = self.slot(scope, dir, account)?;
        let mut nonce = XNonce::default();
        getrandom::fill(&mut nonce).map_err(|_| Error::Credentials)?;
        let mut blob = nonce.to_vec();
        blob.extend(
            self.cipher()?
                .encrypt(
                    &nonce,
                    Payload {
                        msg: bytes,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| Error::Credentials)?,
        );
        storage::write_new(&path, &blob)?;
        Ok(())
    }
    fn load(&self, scope: Scope, dir: &Path, account: &str) -> CoreResult<Zeroizing<Vec<u8>>> {
        let (path, aad) = self.slot(scope, dir, account)?;
        let blob = storage::read_file(&path)?;
        let (nonce, msg) = blob.split_at_checked(24).ok_or(Error::Credentials)?;
        let nonce = XNonce::try_from(nonce).map_err(|_| Error::Credentials)?;
        self.cipher()?
            .decrypt(
                &nonce,
                Payload {
                    msg,
                    aad: aad.as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| Error::Credentials)
    }
    fn forget(&self, scope: Scope, dir: &Path, account: &str) -> CoreResult<()> {
        let (path, _) = self.slot(scope, dir, account)?;
        self.load(scope, dir, account)?;
        std::fs::remove_file(path)?;
        Ok(())
    }
}
