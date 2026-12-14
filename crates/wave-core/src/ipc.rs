use crate::{Error, Result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

const SOCKET_PATH_LIMIT: usize = 100;

pub fn socket_path(root: &Path) -> Result<PathBuf> {
    let local = root.join(".waveos/daemon.sock");
    if local.as_os_str().len() <= SOCKET_PATH_LIMIT {
        return Ok(local);
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    let user = format!("{:x}", Sha256::digest(home.as_encoded_bytes()));
    fallback_socket(
        &std::env::temp_dir().join(format!("waveos-{}", &user[..12])),
        root,
    )
}

fn fallback_socket(directory: &Path, root: &Path) -> Result<PathBuf> {
    private_directory(directory)?;
    let digest = format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()));
    let path = directory.join(format!("{}.sock", &digest[..16]));
    if path.as_os_str().len() > SOCKET_PATH_LIMIT {
        return Err(Error::Invalid(format!(
            "Daemon socket path is too long for this system: {}",
            path.display()
        )));
    }
    Ok(path)
}

fn private_directory(directory: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    match std::fs::DirBuilder::new().mode(0o700).create(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = std::fs::symlink_metadata(directory)?;
    let refused = || {
        Error::Invalid(format!(
            "{} must be a directory private to the current user (mode 0700)",
            directory.display()
        ))
    };
    if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(refused());
    }
    let probe = directory.join(format!(".owner-{}", std::process::id()));
    let _ = std::fs::remove_file(&probe);
    let owner = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .and_then(|file| file.metadata())
        .map(|probe| probe.uid());
    let _ = std::fs::remove_file(&probe);
    if owner.ok() != Some(metadata.uid()) {
        return Err(refused());
    }
    Ok(())
}

pub async fn ping(root: &Path) -> Result<Value> {
    let reply = request(root, json!({"method":"ping"})).await?;
    let version = reply["version"].as_str().unwrap_or("unknown");
    if version != env!("CARGO_PKG_VERSION") {
        return Err(Error::Conflict(format!(
            "A WaveOS {version} daemon is running for this project, but this is WaveOS {}; stop it with wave daemon stop, then start it again",
            env!("CARGO_PKG_VERSION")
        )));
    }
    Ok(reply)
}

pub async fn request(root: &Path, request: Value) -> Result<Value> {
    let socket = socket_path(root)?;
    let operation = async {
        let mut stream = UnixStream::connect(socket).await?;
        let mut bytes = serde_json::to_vec(&request)?;
        bytes.push(b'\n');
        stream.write_all(&bytes).await?;
        let mut reader = BufReader::new(stream.take(4_000_001));
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.len() > 4_000_000 {
            return Err(Error::Invalid("Daemon response too large".into()));
        }
        let response: Value = serde_json::from_str(&line)?;
        if let Some(error) = response.get("error") {
            return Err(Error::Invalid(
                error.as_str().unwrap_or("Daemon error").into(),
            ));
        }
        Ok(response)
    };
    tokio::time::timeout(Duration::from_secs(10), operation)
        .await
        .map_err(|_| Error::Invalid("Daemon request timed out".into()))?
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn long_project_roots_use_a_short_private_socket_path() {
        let root = Path::new("/").join("nested-project-directory".repeat(6));
        let path = socket_path(&root).unwrap();
        assert!(path.as_os_str().len() <= SOCKET_PATH_LIMIT);
        let directory = path.parent().unwrap();
        assert_eq!(
            std::fs::metadata(directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(socket_path(&root).unwrap(), path);
        assert_ne!(socket_path(&root.join("other")).unwrap(), path);
    }

    #[test]
    fn short_project_roots_keep_the_socket_inside_the_project() {
        let root = Path::new("/srv/app");
        assert_eq!(socket_path(root).unwrap(), root.join(".waveos/daemon.sock"));
    }

    #[test]
    fn fallback_socket_directories_must_be_private() {
        let base = tempfile::tempdir().unwrap();
        let shared = base.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(fallback_socket(&shared, Path::new("/project")).is_err());
        let target = base.path().join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = base.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(fallback_socket(&link, Path::new("/project")).is_err());
        assert!(fallback_socket(&target, Path::new("/project")).is_ok());
    }
}
