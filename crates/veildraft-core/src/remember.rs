//! 口令只在显式选择个人设备时交给系统。此接口不向调用方返还系统保存的明文。
use crate::{
    Error, Result, storage,
    vault::{SecretString, Vault},
};
use age::secrecy::ExposeSecret;
use sha2::{Digest, Sha256};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Remember {
    #[default]
    Disabled,
    PersonalDevice,
}

fn account(dir: &Path) -> Result<String> {
    storage::check_directory(dir)?;
    let master = storage::read_file(&dir.join("master.age"))?;
    use std::fmt::Write;
    let mut key = String::with_capacity(64);
    for byte in Sha256::digest(master) {
        write!(&mut key, "{byte:02x}").map_err(|_| Error::Credentials)?;
    }
    Ok(key)
}

#[derive(Clone, Copy)]
pub enum Scope {
    Project,
    Batch,
    Rules,
}
#[cfg(target_os = "macos")]
impl Scope {
    fn service(self) -> &'static str {
        match self {
            Self::Project => "VeilDraft.project.master.v1",
            Self::Batch => "VeilDraft.quick.batch.v1",
            Self::Rules => "VeilDraft.global.rules.v1",
        }
    }
}
#[cfg(windows)]
impl Scope {
    fn cache(self) -> &'static str {
        match self {
            Self::Project => "password.dpapi",
            Self::Batch => "key.dpapi",
            Self::Rules => "global-rules.key.dpapi",
        }
    }
}
impl Remember {
    pub fn open(self, dir: &Path) -> Result<Vault> {
        if self == Self::Disabled {
            return Err(Error::Credentials);
        }
        let bytes = system::load(Scope::Project, dir, &account(dir)?)?;
        let pass = std::str::from_utf8(&bytes).map_err(|_| Error::Credentials)?;
        Vault::open(dir, SecretString::from(pass))
    }

    /// 只缓存已解锁当前项目的主口令，不接受恢复码作为凭据。
    pub fn save(self, dir: &Path, pass: SecretString) -> Result<()> {
        if self == Self::Disabled {
            return Err(Error::Credentials);
        }
        let key = account(dir)?;
        Vault::open(dir, pass.clone())?;
        if key != account(dir)? {
            return Err(Error::Stale);
        }
        system::save(Scope::Project, dir, &key, pass.expose_secret().as_bytes())
    }

    pub fn forget(dir: &Path) -> Result<()> {
        system::forget(Scope::Project, dir, &account(dir)?)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password_options, generic_password,
        set_generic_password_options,
    };

    fn local(scope: Scope, key: &str) -> PasswordOptions {
        let mut options = PasswordOptions::new_generic_password(scope.service(), key);
        options.set_access_synchronized(Some(false));
        options
    }

    pub fn save(scope: Scope, _: &Path, key: &str, bytes: &[u8]) -> Result<()> {
        set_generic_password_options(bytes, local(scope, key)).map_err(|_| Error::Credentials)
    }
    pub fn load(scope: Scope, _: &Path, key: &str) -> Result<Zeroizing<Vec<u8>>> {
        generic_password(local(scope, key))
            .map(Zeroizing::new)
            .map_err(|_| Error::Credentials)
    }
    pub fn forget(scope: Scope, _: &Path, key: &str) -> Result<()> {
        delete_generic_password_options(local(scope, key)).map_err(|_| Error::Credentials)
    }
}

#[cfg(windows)]
mod platform {
    use super::*;

    pub fn save(scope: Scope, dir: &Path, key: &str, bytes: &[u8]) -> Result<()> {
        let blob = user_dpapi::protect(bytes, key.as_bytes())?;
        let path = dir.join(scope.cache());
        storage::check_optional_file(&path)?;
        storage::atomic_write(&path, &blob, matches!(scope, Scope::Project))?;
        Ok(())
    }
    pub fn load(scope: Scope, dir: &Path, key: &str) -> Result<Zeroizing<Vec<u8>>> {
        let blob = storage::read_file(&dir.join(scope.cache()))?;
        Ok(user_dpapi::unprotect(&blob, key.as_bytes())?)
    }
    pub fn forget(scope: Scope, dir: &Path, _: &str) -> Result<()> {
        let path = dir.join(scope.cache());
        if storage::check_optional_file(&path)? {
            std::fs::remove_file(path)?;
            storage::sync_directory(dir)?;
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;
    pub fn save(_: Scope, _: &Path, _: &str, _: &[u8]) -> Result<()> {
        Err(Error::Credentials)
    }
    pub fn load(_: Scope, _: &Path, _: &str) -> Result<Zeroizing<Vec<u8>>> {
        Err(Error::Credentials)
    }
    pub fn forget(_: Scope, _: &Path, _: &str) -> Result<()> {
        Err(Error::Credentials)
    }
}

/// Process-local secure storage. Never persist unwrapped bytes in app files.
/// A key is scoped by purpose and account, not by the current path alone.
pub trait CredentialStore: Send + Sync {
    fn save(&self, scope: Scope, dir: &Path, account: &str, bytes: &[u8]) -> Result<()>;
    fn load(&self, scope: Scope, dir: &Path, account: &str) -> Result<Zeroizing<Vec<u8>>>;
    fn forget(&self, scope: Scope, dir: &Path, account: &str) -> Result<()>;
}

struct Platform;
impl CredentialStore for Platform {
    fn save(&self, scope: Scope, dir: &Path, account: &str, bytes: &[u8]) -> Result<()> {
        platform::save(scope, dir, account, bytes)
    }
    fn load(&self, scope: Scope, dir: &Path, account: &str) -> Result<Zeroizing<Vec<u8>>> {
        platform::load(scope, dir, account)
    }
    fn forget(&self, scope: Scope, dir: &Path, account: &str) -> Result<()> {
        platform::forget(scope, dir, account)
    }
}

static STORE: std::sync::OnceLock<&'static dyn CredentialStore> = std::sync::OnceLock::new();

/// Install the native adapter before first use. Never replace an active store.
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn install_credential_store(store: &'static dyn CredentialStore) -> Result<()> {
    STORE.set(store).map_err(|_| Error::Credentials)
}

use std::sync::Arc;
thread_local! {
    static SCOPED: std::cell::RefCell<Option<Arc<dyn CredentialStore>>> = const {std::cell::RefCell::new(None)};
}
/// Scope native credentials to one synchronous command, including on desktop
/// bridge tests. Never replace the platform store of another thread.
pub fn with_credentials<T>(store: Arc<dyn CredentialStore>, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<Arc<dyn CredentialStore>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            SCOPED.replace(self.0.take());
        }
    }
    let _guard = Reset(SCOPED.replace(Some(store)));
    f()
}
pub(crate) mod system {
    use super::*;
    fn using<T>(f: impl FnOnce(&dyn CredentialStore) -> T) -> T {
        let active = SCOPED.with_borrow(Clone::clone);
        f(active
            .as_deref()
            .unwrap_or_else(|| *STORE.get_or_init(|| &Platform)))
    }
    pub fn save(scope: Scope, dir: &Path, account: &str, bytes: &[u8]) -> Result<()> {
        using(|s| s.save(scope, dir, account, bytes))
    }
    pub fn load(scope: Scope, dir: &Path, account: &str) -> Result<Zeroizing<Vec<u8>>> {
        using(|s| s.load(scope, dir, account))
    }
    pub fn forget(scope: Scope, dir: &Path, account: &str) -> Result<()> {
        using(|s| s.forget(scope, dir, account))
    }
}
