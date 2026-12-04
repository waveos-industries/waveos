use crate::{Error, Result, config::validate_endpoint};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::process::Command;

const MAX_ARTIFACT_BYTES: usize = 32 * 1024 * 1024;
const MAX_TREE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 2_000;

pub struct StagedArtifact {
    pub tree_digest: String,
    pub artifact_digest: String,
    pub path: PathBuf,
}

pub struct Cache {
    store_dir: PathBuf,
    staging_dir: PathBuf,
}

impl Cache {
    pub fn new(root: &Path) -> Self {
        let base = root.join(".waveos/extensions");
        Self {
            store_dir: base.join("store"),
            staging_dir: base.join("staging"),
        }
    }

    pub async fn stage(
        &self,
        source: &str,
        expected_artifact_digest: Option<&str>,
    ) -> Result<StagedArtifact> {
        fs::create_dir_all(&self.store_dir)?;
        fs::create_dir_all(&self.staging_dir)?;
        let stage_path = self.staging_dir.join(format!("stage-{}", nonce()));
        fs::create_dir_all(&stage_path)?;
        let result = self
            .populate(&stage_path, source, expected_artifact_digest)
            .await;
        match result {
            Ok((content_root, artifact_digest)) => {
                let tree_digest = hash_tree(&content_root)?;
                let target = self.store_dir.join(&tree_digest);
                if target.exists() {
                    let _ = fs::remove_dir_all(&stage_path);
                } else if content_root == stage_path {
                    fs::rename(&stage_path, &target)?;
                } else {
                    fs::rename(&content_root, &target)?;
                    let _ = fs::remove_dir_all(&stage_path);
                }
                Ok(StagedArtifact {
                    tree_digest,
                    artifact_digest,
                    path: target,
                })
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&stage_path);
                Err(error)
            }
        }
    }

    async fn populate(
        &self,
        stage_path: &Path,
        source: &str,
        expected_artifact_digest: Option<&str>,
    ) -> Result<(PathBuf, String)> {
        if let Some(local) = local_path(source) {
            if !local.exists() {
                return Err(Error::Invalid(format!(
                    "Extension source not found: {}",
                    local.display()
                )));
            }
            if local.is_file() {
                let bytes = read_bounded(&local)?;
                let digest = verify_digest(&bytes, expected_artifact_digest)?;
                let extracted = extract_archive(&bytes, stage_path).await?;
                return Ok((extracted, digest));
            }
            if let Some(expected) = expected_artifact_digest {
                let actual = hash_tree(&local)?;
                if actual != expected.to_ascii_lowercase() {
                    return Err(Error::Invalid(
                        "Extension digest mismatch; refusing installation".into(),
                    ));
                }
            }
            let copied = stage_path.join("tree");
            let mut stats = CopyStats::default();
            copy_dir_safe(&local, &copied, &mut stats)?;
            let digest = hash_tree(&copied)?;
            return Ok((copied, digest));
        }

        validate_endpoint(source)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| Error::Invalid(format!("HTTP client error: {error}")))?;
        let response =
            client.get(source).send().await.map_err(|error| {
                Error::Invalid(format!("Failed to download extension: {error}"))
            })?;
        if !response.status().is_success() {
            return Err(Error::Invalid(format!(
                "Extension download returned HTTP {}",
                response.status()
            )));
        }
        let bytes = response.bytes().await.map_err(|error| {
            Error::Invalid(format!("Failed reading extension archive: {error}"))
        })?;
        if bytes.len() > MAX_ARTIFACT_BYTES {
            return Err(Error::Invalid(
                "Extension archive exceeds size limit".into(),
            ));
        }
        let digest = verify_digest(&bytes, expected_artifact_digest)?;
        let extracted = extract_archive(&bytes, stage_path).await?;
        Ok((extracted, digest))
    }

    pub fn prune(&self, referenced: &[String]) -> Result<usize> {
        if !self.store_dir.is_dir() {
            return Ok(0);
        }
        let keep: BTreeSet<PathBuf> = referenced
            .iter()
            .filter_map(|path| Path::new(path).canonicalize().ok())
            .collect();
        let mut removed = 0;
        for entry in fs::read_dir(&self.store_dir)? {
            let entry = entry?;
            let path = entry.path();
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            if !keep.contains(&canonical) {
                if path.is_dir() {
                    fs::remove_dir_all(&path)?;
                } else {
                    fs::remove_file(&path)?;
                }
                removed += 1;
            }
        }
        Ok(removed)
    }
}

fn local_path(source: &str) -> Option<PathBuf> {
    if let Some(stripped) = source.strip_prefix("file://") {
        Some(PathBuf::from(stripped))
    } else if !source.contains("://") {
        Some(PathBuf::from(source))
    } else {
        None
    }
}

fn read_bounded(path: &Path) -> Result<Vec<u8>> {
    let size = path.metadata()?.len();
    if size > MAX_ARTIFACT_BYTES as u64 {
        return Err(Error::Invalid(
            "Extension archive exceeds size limit".into(),
        ));
    }
    Ok(fs::read(path)?)
}

fn verify_digest(bytes: &[u8], expected: Option<&str>) -> Result<String> {
    let actual = format!("{:x}", Sha256::digest(bytes));
    if let Some(expected) = expected
        && actual != expected.trim().to_ascii_lowercase()
    {
        return Err(Error::Invalid(
            "Extension archive SHA-256 digest mismatch".into(),
        ));
    }
    Ok(actual)
}

async fn extract_archive(bytes: &[u8], stage_path: &Path) -> Result<PathBuf> {
    let archive = stage_path.join("archive.tar.gz");
    let raw_dir = stage_path.join("raw");
    let clean_dir = stage_path.join("tree");
    fs::write(&archive, bytes)?;
    fs::create_dir_all(&raw_dir)?;
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&raw_dir)
        .status()
        .await?;
    let _ = fs::remove_file(&archive);
    if !status.success() {
        return Err(Error::Invalid("Failed to extract extension archive".into()));
    }
    let source_root = unwrap_single_dir(&raw_dir)?;
    let mut stats = CopyStats::default();
    copy_dir_safe(&source_root, &clean_dir, &mut stats)?;
    let _ = fs::remove_dir_all(&raw_dir);
    Ok(clean_dir)
}

fn unwrap_single_dir(dir: &Path) -> Result<PathBuf> {
    let entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() && !entries[0].is_symlink() {
        Ok(entries[0].clone())
    } else {
        Ok(dir.to_path_buf())
    }
}

#[derive(Default)]
struct CopyStats {
    files: usize,
    bytes: u64,
}

fn copy_dir_safe(src: &Path, dst: &Path, stats: &mut CopyStats) -> Result<()> {
    fs::create_dir_all(dst)?;
    let mut entries: Vec<_> = fs::read_dir(src)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(Error::Invalid(format!(
                "Symlinks are not allowed in extension packages: {}",
                path.display()
            )));
        }
        let target = dst.join(&name);
        if meta.is_dir() {
            copy_dir_safe(&path, &target, stats)?;
        } else if meta.is_file() {
            stats.files += 1;
            stats.bytes = stats.bytes.saturating_add(meta.len());
            if stats.files > MAX_FILES || stats.bytes > MAX_TREE_BYTES {
                return Err(Error::Invalid(
                    "Extension package exceeds file count or size limit".into(),
                ));
            }
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

pub fn hash_tree(root: &Path) -> Result<String> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for relative in files {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        let bytes = fs::read(root.join(&relative))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn collect_files(root: &Path, current: &Path, out: &mut Vec<String>) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(current)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if entry.file_name() == ".git" {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(Error::Invalid(format!(
                "Symlinks are not allowed in extension packages: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            collect_files(root, &path, out)?;
        } else if meta.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| Error::Invalid("Failed computing relative path".into()))?
                .to_string_lossy()
                .replace('\\', "/");
            out.push(relative);
        }
    }
    Ok(())
}

fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}
