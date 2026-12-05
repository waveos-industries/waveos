use crate::{Error, Result, extensions::manifest::validate_env_name};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

pub const SECRET_REF_PREFIX: &str = "secret:";
const MAX_KEY_LEN: usize = 160;
const MAX_SECRET_BYTES: usize = 16 * 1024;

pub fn validate_secret_key(key: &str) -> Result<()> {
    let valid = !key.is_empty()
        && key.len() <= MAX_KEY_LEN
        && !key.contains("..")
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'/'));
    if valid {
        Ok(())
    } else {
        Err(Error::Invalid(format!("Invalid secret key: {key}")))
    }
}

pub fn validate_secret_ref(value: &str) -> Result<()> {
    if let Some(key) = value.strip_prefix(SECRET_REF_PREFIX) {
        validate_secret_key(key)
    } else {
        validate_env_name(value)
    }
}

pub fn secret_ref_for(profile_id: &str, extension: &str, input_id: &str) -> Result<String> {
    let scope = if profile_id.is_empty() {
        "global"
    } else {
        profile_id
    };
    let key = format!("{scope}/{extension}/{input_id}");
    validate_secret_key(&key)?;
    Ok(format!("{SECRET_REF_PREFIX}{key}"))
}

pub fn strip_secret_ref(value: &str) -> Option<&str> {
    value.strip_prefix(SECRET_REF_PREFIX)
}

#[derive(Clone)]
pub struct SecretStore {
    backend: Backend,
}

#[derive(Clone)]
enum Backend {
    #[cfg(target_os = "macos")]
    Keychain {
        service: String,
    },
    #[cfg(not(target_os = "macos"))]
    Unsupported,
    Memory(Arc<Mutex<BTreeMap<String, String>>>),
}

impl SecretStore {
    pub fn system(root: &Path) -> Self {
        #[cfg(target_os = "macos")]
        {
            use sha2::{Digest, Sha256};
            let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
            let hash = format!(
                "{:x}",
                Sha256::digest(canonical.to_string_lossy().as_bytes())
            );
            let service = format!("waveos:{}", &hash[..16]);
            Self {
                backend: Backend::Keychain { service },
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = root;
            Self {
                backend: Backend::Unsupported,
            }
        }
    }

    pub fn memory() -> Self {
        Self {
            backend: Backend::Memory(Arc::new(Mutex::new(BTreeMap::new()))),
        }
    }

    pub fn writable(&self) -> bool {
        match &self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain { .. } => true,
            #[cfg(not(target_os = "macos"))]
            Backend::Unsupported => false,
            Backend::Memory(_) => true,
        }
    }

    pub async fn set(&self, key: &str, value: &str) -> Result<()> {
        validate_secret_key(key)?;
        if value.is_empty() || value.len() > MAX_SECRET_BYTES || value.chars().any(char::is_control)
        {
            return Err(Error::Invalid("Invalid secret value".into()));
        }
        match &self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain { service } => {
                let (service, key, value) = (service.clone(), key.to_owned(), value.to_owned());
                blocking(move || keychain_set(&service, &key, &value)).await
            }
            #[cfg(not(target_os = "macos"))]
            Backend::Unsupported => Err(Error::Invalid(
                "System secret store is unavailable on this platform; bind an environment variable instead".into(),
            )),
            Backend::Memory(map) => {
                let mut guard = map
                    .lock()
                    .map_err(|_| Error::Invalid("Secret store lock poisoned".into()))?;
                guard.insert(key.to_owned(), value.to_owned());
                Ok(())
            }
        }
    }

    pub async fn get(&self, key: &str) -> Result<Option<String>> {
        validate_secret_key(key)?;
        match &self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain { service } => {
                let (service, key) = (service.clone(), key.to_owned());
                blocking(move || keychain_get(&service, &key)).await
            }
            #[cfg(not(target_os = "macos"))]
            Backend::Unsupported => Ok(None),
            Backend::Memory(map) => {
                let guard = map
                    .lock()
                    .map_err(|_| Error::Invalid("Secret store lock poisoned".into()))?;
                Ok(guard.get(key).cloned())
            }
        }
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        validate_secret_key(key)?;
        match &self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain { service } => {
                let (service, key) = (service.clone(), key.to_owned());
                blocking(move || keychain_delete(&service, &key)).await
            }
            #[cfg(not(target_os = "macos"))]
            Backend::Unsupported => Ok(()),
            Backend::Memory(map) => {
                let mut guard = map
                    .lock()
                    .map_err(|_| Error::Invalid("Secret store lock poisoned".into()))?;
                guard.remove(key);
                Ok(())
            }
        }
    }
}

#[cfg(target_os = "macos")]
async fn blocking<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|error| Error::Invalid(format!("Keychain task failed: {error}")))?
}

#[cfg(target_os = "macos")]
fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(target_os = "macos")]
fn keychain_set(service: &str, account: &str, value: &str) -> Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let hex = encode_hex(value.as_bytes());
    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        writeln!(
            stdin,
            "add-generic-password -U -s {service} -a {account} -X {hex}"
        )?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(Error::Invalid(
            "Failed to store secret in macOS Keychain".into(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn keychain_get(service: &str, account: &str) -> Result<Option<String>> {
    use std::process::{Command, Stdio};

    let output = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8(output.stdout)
        .map_err(|_| Error::Invalid("Stored secret is not valid UTF-8".into()))?;
    let trimmed = text.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

#[cfg(target_os = "macos")]
fn keychain_delete(service: &str, account: &str) -> Result<()> {
    use std::process::{Command, Stdio};

    const ITEM_NOT_FOUND: i32 = 44;
    let status = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", service, "-a", account])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() || status.code() == Some(ITEM_NOT_FOUND) {
        Ok(())
    } else {
        Err(Error::Invalid(
            "Failed to delete secret from macOS Keychain".into(),
        ))
    }
}
