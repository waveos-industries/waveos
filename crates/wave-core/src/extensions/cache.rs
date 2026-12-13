use crate::{
    Error, Result,
    config::validate_endpoint,
    net::{ReadFailure, Redirects, http_client, read_capped},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const SUBFOLDER_MARKER: &str = "#path=";
const MAX_ARTIFACT_BYTES: usize = 32 * 1024 * 1024;
const MAX_TREE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 2_000;
const MAX_ARCHIVE_STREAM_BYTES: u64 = MAX_TREE_BYTES + (MAX_FILES as u64 + 16) * 4 * 1024;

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
        let (source, subfolder) =
            match source.split_once(SUBFOLDER_MARKER) {
                Some((source, path)) => (
                    source,
                    Some(archive_relative(Path::new(path))?.ok_or_else(|| {
                        Error::Invalid("Extension subfolder cannot be empty".into())
                    })?),
                ),
                None => (source, None),
            };
        let payload = match local_path(source) {
            Some(local) => Payload::Local(local),
            None => Payload::Archive(download(source).await?),
        };
        let store_dir = self.store_dir.clone();
        let staging_dir = self.staging_dir.clone();
        let expected = expected_artifact_digest.map(str::to_owned);
        tokio::task::spawn_blocking(move || {
            stage_blocking(
                &store_dir,
                &staging_dir,
                payload,
                expected.as_deref(),
                subfolder.as_deref(),
            )
        })
        .await
        .map_err(|error| Error::Invalid(format!("Extension staging task failed: {error}")))?
    }

    pub async fn prune(&self, referenced: Vec<String>) -> Result<usize> {
        let store_dir = self.store_dir.clone();
        tokio::task::spawn_blocking(move || prune_blocking(&store_dir, &referenced))
            .await
            .map_err(|error| Error::Invalid(format!("Extension prune task failed: {error}")))?
    }
}

fn prune_blocking(store_dir: &Path, referenced: &[String]) -> Result<usize> {
    if !store_dir.is_dir() {
        return Ok(0);
    }
    let keep: BTreeSet<PathBuf> = referenced
        .iter()
        .filter_map(|path| Path::new(path).canonicalize().ok())
        .collect();
    let mut removed = 0;
    for entry in fs::read_dir(store_dir)? {
        let path = entry?.path();
        let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !keep.contains(&canonical) {
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
            removed += 1;
        }
    }
    Ok(removed)
}

enum Payload {
    Local(PathBuf),
    Archive(Vec<u8>),
}

async fn download(source: &str) -> Result<Vec<u8>> {
    validate_endpoint(source)?;
    let client = http_client(Duration::from_secs(30), Redirects::Validated)?;
    let response = client
        .get(source)
        .send()
        .await
        .map_err(|error| Error::Invalid(format!("Failed to download extension: {error}")))?;
    if !response.status().is_success() {
        return Err(Error::Invalid(format!(
            "Extension download returned HTTP {}",
            response.status()
        )));
    }
    read_capped(response, MAX_ARTIFACT_BYTES)
        .await
        .map_err(|failure| match failure {
            ReadFailure::TooLarge(_) => {
                Error::Invalid("Extension archive exceeds size limit".into())
            }
            ReadFailure::Transport(error) => {
                Error::Invalid(format!("Failed reading extension archive: {error}"))
            }
        })
}

fn stage_blocking(
    store_dir: &Path,
    staging_dir: &Path,
    payload: Payload,
    expected_artifact_digest: Option<&str>,
    subfolder: Option<&Path>,
) -> Result<StagedArtifact> {
    fs::create_dir_all(store_dir)?;
    fs::create_dir_all(staging_dir)?;
    let stage_path = staging_dir.join(format!("stage-{}", nonce()));
    fs::create_dir_all(&stage_path)?;
    let result = populate(&stage_path, payload, expected_artifact_digest, subfolder).and_then(
        |(content_root, artifact_digest)| commit(store_dir, &content_root, artifact_digest),
    );
    match (result, remove_if_present(&stage_path)) {
        (Ok(staged), Ok(())) => Ok(staged),
        (Ok(_), Err(cleanup)) => Err(cleanup),
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(Error::Invalid(format!(
            "{error}; removing the staging directory also failed: {cleanup}"
        ))),
    }
}

fn populate(
    stage_path: &Path,
    payload: Payload,
    expected_artifact_digest: Option<&str>,
    subfolder: Option<&Path>,
) -> Result<(PathBuf, String)> {
    let local = match payload {
        Payload::Archive(bytes) => {
            let digest = verify_digest(&bytes, expected_artifact_digest)?;
            return Ok((extract_archive(&bytes, stage_path, subfolder)?, digest));
        }
        Payload::Local(local) => local,
    };
    if !local.exists() {
        return Err(Error::Invalid(format!(
            "Extension source not found: {}",
            local.display()
        )));
    }
    if local.is_file() {
        let bytes = read_bounded(&local)?;
        let digest = verify_digest(&bytes, expected_artifact_digest)?;
        return Ok((extract_archive(&bytes, stage_path, subfolder)?, digest));
    }
    if subfolder.is_some() {
        return Err(Error::Invalid(
            "A subfolder can only be selected inside an archive".into(),
        ));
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
    Ok((copied, digest))
}

fn commit(
    store_dir: &Path,
    content_root: &Path,
    artifact_digest: String,
) -> Result<StagedArtifact> {
    let tree_digest = hash_tree(content_root)?;
    let target = store_dir.join(&tree_digest);
    if !target.exists() {
        fs::rename(content_root, &target)?;
    }
    Ok(StagedArtifact {
        tree_digest,
        artifact_digest,
        path: target,
    })
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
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

fn extract_archive(bytes: &[u8], stage_path: &Path, subfolder: Option<&Path>) -> Result<PathBuf> {
    let raw_dir = stage_path.join("raw");
    let clean_dir = stage_path.join("tree");
    fs::create_dir_all(&raw_dir)?;
    unpack_bounded(bytes, &raw_dir, subfolder)?;
    let mut source_root = unwrap_single_dir(&raw_dir)?;
    if let Some(subfolder) = subfolder {
        source_root = source_root.join(subfolder);
        if !source_root.is_dir() {
            return Err(Error::Invalid(format!(
                "Extension subfolder not found: {}",
                subfolder.display()
            )));
        }
    }
    let mut stats = CopyStats::default();
    copy_dir_safe(&source_root, &clean_dir, &mut stats)?;
    Ok(clean_dir)
}

fn corrupt(error: std::io::Error) -> Error {
    Error::Invalid(format!("Failed to extract extension archive: {error}"))
}

fn unpack_bounded(bytes: &[u8], destination: &Path, subfolder: Option<&Path>) -> Result<()> {
    use std::io::Read;
    let decoder = flate2::read::GzDecoder::new(bytes);
    let stream_limit = match subfolder {
        Some(_) => MAX_ARCHIVE_STREAM_BYTES * 8,
        None => MAX_ARCHIVE_STREAM_BYTES,
    };
    let mut archive = tar::Archive::new(decoder.take(stream_limit));
    let mut files = 0usize;
    let mut total = 0u64;
    for entry in archive.entries().map_err(corrupt)? {
        let mut entry = entry.map_err(corrupt)?;
        let kind = entry.header().entry_type();
        if matches!(
            kind,
            tar::EntryType::XGlobalHeader | tar::EntryType::XHeader
        ) {
            continue;
        }
        let path = entry.path().map_err(corrupt)?.into_owned();
        let Some(relative) = archive_relative(&path)? else {
            continue;
        };
        if let Some(subfolder) = subfolder {
            let mut below_top = relative.components();
            below_top.next();
            if !below_top.as_path().starts_with(subfolder) {
                continue;
            }
        }
        let target = destination.join(&relative);
        match kind {
            tar::EntryType::Directory => fs::create_dir_all(&target)?,
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                let size = entry.header().size().map_err(corrupt)?;
                files += 1;
                total = total.saturating_add(size);
                if files > MAX_FILES || total > MAX_TREE_BYTES {
                    return Err(Error::Invalid(
                        "Extension package exceeds file count or size limit".into(),
                    ));
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let executable = entry.header().mode().map_err(corrupt)? & 0o111 != 0;
                let mut output = new_file(&target, executable)?;
                let copied = std::io::copy(&mut (&mut entry).take(size), &mut output)?;
                if copied != size {
                    return Err(Error::Invalid(
                        "Extension archive entry is truncated".into(),
                    ));
                }
            }
            other => {
                return Err(Error::Invalid(format!(
                    "Extension archive entry {} has unsupported type {other:?}; links and special files are not allowed",
                    relative.display()
                )));
            }
        }
    }
    if archive.into_inner().limit() == 0 {
        return Err(Error::Invalid(
            "Extension archive exceeds the decompressed size limit".into(),
        ));
    }
    Ok(())
}

fn archive_relative(path: &Path) -> Result<Option<PathBuf>> {
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => relative.push(part),
            std::path::Component::CurDir => {}
            _ => {
                return Err(Error::Invalid(format!(
                    "Extension archive entry escapes the package: {}",
                    path.display()
                )));
            }
        }
    }
    Ok((!relative.as_os_str().is_empty()).then_some(relative))
}

#[cfg(unix)]
fn new_file(path: &Path, executable: bool) -> Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    Ok(fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(if executable { 0o755 } else { 0o644 })
        .open(path)?)
}

#[cfg(not(unix))]
fn new_file(path: &Path, _executable: bool) -> Result<fs::File> {
    Ok(fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?)
}

fn unwrap_single_dir(dir: &Path) -> Result<PathBuf> {
    let entries: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<_>>()?;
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

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gzip(build: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        build(&mut builder);
        let tarball = builder.into_inner().unwrap();
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&tarball).unwrap();
        encoder.finish().unwrap()
    }

    fn file(builder: &mut tar::Builder<Vec<u8>>, path: &str, mode: u32, data: &[u8]) {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(mode);
        header.set_entry_type(tar::EntryType::Regular);
        builder.append_data(&mut header, path, data).unwrap();
    }

    fn raw_name(builder: &mut tar::Builder<Vec<u8>>, name: &[u8], kind: tar::EntryType) {
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_size(1);
        header.set_mode(0o644);
        header.set_entry_type(kind);
        header.set_cksum();
        builder.append(&header, &b"x"[..]).unwrap();
    }

    async fn stage(archive: Vec<u8>) -> (tempfile::TempDir, Result<StagedArtifact>) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("extension.tar.gz");
        fs::write(&path, archive).unwrap();
        let staged = Cache::new(root.path())
            .stage(path.to_str().unwrap(), None)
            .await;
        (root, staged)
    }

    fn staging_is_empty(root: &Path) -> bool {
        fs::read_dir(root.join(".waveos/extensions/staging"))
            .unwrap()
            .next()
            .is_none()
    }

    #[tokio::test]
    async fn stages_only_the_requested_subfolder_of_an_archive() {
        let archive = gzip(|builder| {
            raw_name(builder, b"repo-abc/link", tar::EntryType::Symlink);
            file(builder, "repo-abc/README.md", 0o644, b"other");
            file(builder, "repo-abc/plugins/a/plugin.json", 0o644, b"{}");
            file(builder, "repo-abc/plugins/b/plugin.json", 0o644, b"{}");
        });
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("repo.tar.gz");
        fs::write(&path, archive).unwrap();
        let cache = Cache::new(root.path());
        let source = |sub: &str| format!("{}#path={sub}", path.display());

        let staged = cache.stage(&source("plugins/a"), None).await.unwrap();

        let names: Vec<_> = fs::read_dir(&staged.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["plugin.json"]);
        assert!(cache.stage(&source("plugins/missing"), None).await.is_err());
        assert!(cache.stage(&source("../plugins/a"), None).await.is_err());
        assert!(staging_is_empty(root.path()));
    }

    #[tokio::test]
    async fn extracts_regular_files_in_process_and_keeps_executable_bits() {
        let archive = gzip(|builder| {
            file(
                builder,
                "package/extension.toml",
                0o644,
                b"name = 'fixture'\n",
            );
            file(builder, "package/bin/server.sh", 0o755, b"#!/bin/sh\n");
        });
        let (root, staged) = stage(archive).await;
        let staged = staged.unwrap();
        assert_eq!(
            fs::read_to_string(staged.path.join("extension.toml")).unwrap(),
            "name = 'fixture'\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(staged.path.join("bin/server.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert!(staging_is_empty(root.path()));
    }

    #[tokio::test]
    async fn rejects_links_special_files_and_escaping_paths() {
        let symlink = gzip(|builder| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            builder
                .append_link(&mut header, "package/secret", "/etc/passwd")
                .unwrap();
        });
        let hardlink = gzip(|builder| {
            file(builder, "package/a.txt", 0o644, b"a");
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Link);
            header.set_size(0);
            builder
                .append_link(&mut header, "package/b.txt", "package/a.txt")
                .unwrap();
        });
        let fifo = gzip(|builder| raw_name(builder, b"package/pipe", tar::EntryType::Fifo));
        let parent = gzip(|builder| raw_name(builder, b"../escape.txt", tar::EntryType::Regular));
        let absolute =
            gzip(|builder| raw_name(builder, b"/tmp/escape.txt", tar::EntryType::Regular));
        for (name, archive) in [
            ("symlink", symlink),
            ("hardlink", hardlink),
            ("fifo", fifo),
            ("parent", parent),
            ("absolute", absolute),
        ] {
            let (root, staged) = stage(archive).await;
            assert!(staged.is_err(), "{name} was accepted");
            assert!(staging_is_empty(root.path()), "{name} left staging files");
            assert!(!root.path().join("escape.txt").exists());
        }
    }

    #[tokio::test]
    async fn rejects_decompression_bombs_by_size_and_file_count() {
        let large = gzip(|builder| {
            let data = vec![0u8; usize::try_from(MAX_TREE_BYTES).unwrap() + 1];
            file(builder, "package/zeros.bin", 0o644, &data);
        });
        assert!(large.len() < MAX_ARTIFACT_BYTES / 100);
        let (_root, staged) = stage(large).await;
        let error = staged.err().unwrap().to_string();
        assert!(error.contains("size limit"), "{error}");
        let many = gzip(|builder| {
            for n in 0..=MAX_FILES {
                file(builder, &format!("package/{n}.txt"), 0o644, b"");
            }
        });
        let (_root, staged) = stage(many).await;
        let error = staged.err().unwrap().to_string();
        assert!(error.contains("file count"), "{error}");
    }
}
