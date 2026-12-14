use crate::{Error, Result, domain::WorkspaceMode, process::run_command, store::validate_id};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};

pub struct Lock {
    _file: File,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self._file.unlock();
    }
}

impl Lock {
    pub fn acquire(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.recursive(true).create(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock().map_err(|_| {
            Error::Conflict(format!("Resource is already locked: {}", path.display()))
        })?;
        Ok(Self { _file: file })
    }
}

pub struct Workspace {
    pub path: PathBuf,
    _lock: Lock,
}

async fn git(root: &Path, args: &[&str]) -> Result<String> {
    let mut command = vec!["git".into()];
    command.extend(args.iter().map(|s| (*s).to_owned()));
    let output = run_command(&command, root, Duration::from_secs(30), 1_000_000).await?;
    if output.exit_code != Some(0) {
        return Err(Error::Invalid(format!("Git failed: {}", output.output)));
    }
    if output.truncated || output.output.contains(char::REPLACEMENT_CHARACTER) {
        return Err(Error::Invalid(
            "Git output exceeds the safe limit or contains unsupported non-UTF8 paths".into(),
        ));
    }
    Ok(output.output)
}

impl Workspace {
    pub async fn acquire(root: &Path, id: &str, mode: WorkspaceMode) -> Result<Self> {
        validate_id(id)?;
        let root = root.canonicalize()?;
        let git_root = PathBuf::from(
            git(&root, &["rev-parse", "--show-toplevel"])
                .await?
                .trim_end(),
        );
        if git_root != root {
            return Err(Error::Invalid(
                "Run WaveOS from the Git repository root".into(),
            ));
        }
        let lock = Lock::acquire(&root.join(".waveos/locks").join(
            if mode == WorkspaceMode::Branch {
                "branch.lock".into()
            } else {
                format!("worktree-{id}.lock")
            },
        ))?;
        let path = match mode {
            WorkspaceMode::Branch => root,
            WorkspaceMode::Worktree => {
                let path = root.join(".waveos/worktrees").join(id);
                if !path.exists() {
                    let path_text = path
                        .to_str()
                        .ok_or_else(|| Error::Invalid("Non-UTF8 workspace path".into()))?;
                    let branch = format!("waveos/{id}");
                    let reference = format!("refs/heads/{branch}");
                    let existing = git(&root, &["show-ref", "--verify", "--quiet", &reference])
                        .await
                        .is_ok();
                    let _ = git(&root, &["worktree", "prune"]).await;
                    if existing {
                        git(&root, &["worktree", "add", path_text, &branch]).await?;
                    } else {
                        git(
                            &root,
                            &["worktree", "add", "-b", &branch, path_text, "HEAD"],
                        )
                        .await?;
                    }
                } else {
                    let branch = git(&path, &["branch", "--show-current"]).await?;
                    if branch.trim() != format!("waveos/{id}") {
                        return Err(Error::Invalid(
                            "Existing worktree does not belong to task".into(),
                        ));
                    }
                }
                path
            }
        };
        Ok(Self { path, _lock: lock })
    }

    pub async fn fingerprint(&self) -> Result<String> {
        let files = git(
            &self.path,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
        )
        .await?;
        let root = self.path.clone();
        tokio::task::spawn_blocking(move || hash_files(&root, &files))
            .await
            .map_err(|error| Error::Invalid(format!("Fingerprint task failed: {error}")))?
    }

    pub async fn ensure_dependency_integrated(&self, dependency: &Path) -> Result<()> {
        if dependency.canonicalize()? == self.path.canonicalize()? {
            return Ok(());
        }
        let dirty = git(
            dependency,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--",
                ".",
                ":(exclude).waveos",
            ],
        )
        .await?;
        if !dirty.trim().is_empty() {
            return Err(Error::Invalid("Dependency has uncommitted changes in another workspace; review and integrate it before running this task".into()));
        }
        let revision = git(dependency, &["rev-parse", "HEAD"]).await?;
        git(&self.path,&["merge-base","--is-ancestor",revision.trim(),"HEAD"]).await.map_err(|_|Error::Invalid("Dependency commit is not integrated into this workspace; integrate it before continuing".into()))?;
        Ok(())
    }

    pub async fn commit_worktree(root: &Path, id: &str, message: &str) -> Result<String> {
        validate_id(id)?;
        let message = message.trim();
        if message.is_empty() {
            return Err(Error::Invalid("Informe a mensagem do commit".into()));
        }
        let root = root.canonicalize()?;
        let _lock = Lock::acquire(
            &root
                .join(".waveos/locks")
                .join(format!("worktree-{id}.lock")),
        )?;
        let path = root.join(".waveos/worktrees").join(id);
        if !path.exists() {
            return Err(Error::NotFound("Worktree não encontrada".into()));
        }
        let branch = git(&path, &["branch", "--show-current"]).await?;
        if branch.trim() != format!("waveos/{id}") {
            return Err(Error::Invalid(
                "A worktree não pertence à branch esperada da tarefa".into(),
            ));
        }
        let dirty = git(
            &path,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--",
                ".",
                ":(exclude).waveos",
            ],
        )
        .await?;
        if dirty.trim().is_empty() {
            return Err(Error::Invalid(
                "Nenhuma alteração pendente na worktree para commitar".into(),
            ));
        }
        git(&path, &["add", "-A", "--", ".", ":(exclude).waveos"]).await?;
        git(&path, &["commit", "-m", message]).await?;
        let sha = git(&path, &["rev-parse", "--short", "HEAD"]).await?;
        Ok(sha.trim().to_owned())
    }

    pub async fn remove_worktree(root: &Path, id: &str) -> Result<()> {
        validate_id(id)?;
        let root = root.canonicalize()?;
        let _lock = Lock::acquire(
            &root
                .join(".waveos/locks")
                .join(format!("worktree-{id}.lock")),
        )?;
        let path = root.join(".waveos/worktrees").join(id);
        if path.exists() {
            let path_text = path
                .to_str()
                .ok_or_else(|| Error::Invalid("Non-UTF8 workspace path".into()))?;
            git(&root, &["worktree", "remove", "--force", path_text]).await?;
        }
        let _ = git(&root, &["worktree", "prune"]).await;
        Ok(())
    }
}

fn hash_files(root: &Path, listing: &str) -> Result<String> {
    use std::io::Read;
    let mut hash = Sha256::new();
    let mut files: Vec<_> = listing
        .split('\0')
        .filter(|file| !file.is_empty() && !file.starts_with(".waveos/"))
        .collect();
    files.sort_unstable();
    files.dedup();
    for file in files {
        hash.update(file.as_bytes());
        hash.update([0]);
        let path = root.join(file);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    hash.update(metadata.permissions().mode().to_le_bytes());
                }
                if metadata.file_type().is_symlink() {
                    hash.update(b"symlink");
                    hash.update(std::fs::read_link(path)?.as_os_str().as_encoded_bytes());
                } else if metadata.is_file() {
                    hash.update(b"file");
                    hash.update(metadata.len().to_le_bytes());
                    let mut input = File::open(path)?;
                    let mut buffer = [0_u8; 65536];
                    loop {
                        let size = input.read(&mut buffer)?;
                        if size == 0 {
                            break;
                        }
                        hash.update(&buffer[..size]);
                    }
                } else {
                    return Err(Error::Invalid(
                        "Unsupported repository entry in fingerprint".into(),
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => hash.update(b"deleted"),
            Err(error) => return Err(error.into()),
        }
        hash.update([0]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

    #[test]
    fn releasing_guard_unlocks_even_if_a_duplicated_handle_is_still_open() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("resource.lock");
        let guard = Lock::acquire(&path).unwrap();
        let duplicate = guard._file.try_clone().unwrap();
        drop(guard);
        assert!(Lock::acquire(&path).is_ok());
        drop(duplicate);
    }

    #[test]
    fn lock_directories_are_created_private() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        Lock::acquire(&root.path().join(".waveos/locks/web.lock")).unwrap();
        for directory in [".waveos", ".waveos/locks"] {
            let mode = std::fs::metadata(root.path().join(directory))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700, "{directory}");
        }
    }
}
