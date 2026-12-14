use crate::{Error, Result, config::Config, store::Store};
use std::{fs::OpenOptions, io::Write, path::Path};

pub async fn init(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    if !root.join(".git").exists() {
        return Err(Error::Invalid(
            "Initialize a Git repository before wave init".into(),
        ));
    }
    let path = root.join("waveos.toml");
    if !path.exists() {
        let text = toml::to_string_pretty(&Config::default())
            .map_err(|e| Error::Invalid(e.to_string()))?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(text.as_bytes())?;
    }
    let state = state_dir(&root)?;
    std::fs::create_dir_all(state.join("tasks"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(state, std::fs::Permissions::from_mode(0o700))?;
    }
    let ignore = root.join(".gitignore");
    let existing = if ignore.exists() {
        std::fs::read_to_string(&ignore)?
    } else {
        String::new()
    };
    if !existing
        .lines()
        .any(|line| matches!(line.trim(), ".waveos/" | "/.waveos/"))
    {
        let mut file = OpenOptions::new().append(true).create(true).open(ignore)?;
        if !existing.is_empty() && !existing.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        file.write_all(b".waveos/\n")?;
    }
    Store::open(&root).await?.close().await;
    Ok(())
}

pub fn state_dir(root: &Path) -> Result<std::path::PathBuf> {
    let directory = root.join(".waveos");
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&directory)?;
    Ok(directory)
}

pub fn discover_root(start: &Path) -> std::path::PathBuf {
    start
        .ancestors()
        .find(|directory| {
            directory.join("waveos.toml").is_file() || directory.join(".git").exists()
        })
        .unwrap_or(start)
        .to_path_buf()
}

pub async fn export_tasks(root: &Path, store: &Store) -> Result<()> {
    export_tasks_with_task(root, store, None).await
}

pub async fn export_tasks_with_task(
    root: &Path,
    store: &Store,
    pending: Option<&crate::domain::Task>,
) -> Result<()> {
    let mut tasks = store.list().await?;
    if let Some(pending) = pending
        && let Some(task) = tasks.iter_mut().find(|task| task.id == pending.id)
    {
        *task = pending.clone();
    }
    let mut output = String::from(
        "# Tasks\n\nSQLite is the source of truth. This file is a generated snapshot.\n\n",
    );
    for task in &tasks {
        output.push_str(&format!(
            "- [{}] {}: {} ({:?})\n",
            if task.state == crate::domain::State::Done {
                "x"
            } else {
                " "
            },
            task.id,
            task.title.replace(['\r', '\n'], " "),
            task.state
        ));
    }
    std::fs::create_dir_all(root.join(".waveos/tasks"))?;
    std::fs::write(root.join(".waveos/tasks/_tasks.md"), output)?;
    std::fs::create_dir_all(root.join(".waveos/memory"))?;
    for task in tasks
        .iter()
        .filter(|task| task.state == crate::domain::State::Done)
    {
        let events = store.events(&task.id).await?;
        let summary = events
            .iter()
            .rev()
            .find(|event| event["kind"] == "agent_summary")
            .and_then(|event| event["payload"].as_str())
            .unwrap_or("See persisted evidence and task acceptance criteria.");
        let memory = format!(
            "# {}: {}\n\n{}\n\nVerification: {:?}\nWorkspace: {}\n",
            task.id,
            task.title,
            summary,
            task.verify,
            task.workspace.as_deref().unwrap_or("planning")
        );
        std::fs::write(
            root.join(".waveos/memory").join(format!("{}.md", task.id)),
            memory,
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RegisteredProject {
    pub id: String,
    pub name: String,
    pub path: String,
    pub exists: bool,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct RegistryFile {
    projects: Vec<StoredProject>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct StoredProject {
    id: String,
    name: String,
    path: String,
}

pub(crate) fn user_dir() -> Result<std::path::PathBuf> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| Error::Invalid("HOME não definido".into()))?;
    let dir = home.join(".waveos");
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

fn registry_path() -> Result<std::path::PathBuf> {
    Ok(user_dir()?.join("projects.json"))
}

fn load_registry() -> Result<RegistryFile> {
    let path = registry_path()?;
    if !path.exists() {
        return Ok(RegistryFile::default());
    }
    let content = std::fs::read_to_string(&path)?;
    serde_json::from_str(&content).map_err(|e| Error::Invalid(e.to_string()))
}

fn save_registry(file: &RegistryFile) -> Result<()> {
    write_registry(&registry_path()?, file)
}

fn write_registry(path: &Path, file: &RegistryFile) -> Result<()> {
    let json = serde_json::to_string_pretty(file).map_err(|e| Error::Invalid(e.to_string()))?;
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = std::fs::write(&temporary, json).and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    Ok(written?)
}

fn project_id_for(canonical: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    format!("proj-{}", &hex[..12])
}

pub fn list_projects(current_root: &Path) -> Result<Vec<RegisteredProject>> {
    let mut reg = load_registry()?;
    if let Ok(canonical) = current_root.canonicalize() {
        let path_str = canonical.display().to_string();
        if !reg.projects.iter().any(|p| p.path == path_str) {
            let name = canonical
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Projeto")
                .to_owned();
            reg.projects.push(StoredProject {
                id: project_id_for(&canonical),
                name,
                path: path_str,
            });
            let _ = save_registry(&reg);
        }
    }
    Ok(reg
        .projects
        .into_iter()
        .map(|p| {
            let exists = Path::new(&p.path).is_dir();
            RegisteredProject {
                id: p.id,
                name: p.name,
                path: p.path,
                exists,
            }
        })
        .collect())
}

pub async fn import_project(raw_path: &str, name: Option<&str>) -> Result<RegisteredProject> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(Error::Invalid(
            "Informe o caminho do repositório Git".into(),
        ));
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| Error::Invalid("HOME não definido".into()))?;
        home.join(rest)
    } else {
        std::path::PathBuf::from(trimmed)
    };
    let canonical = expanded
        .canonicalize()
        .map_err(|_| Error::Invalid(format!("Diretório não encontrado: {}", expanded.display())))?;
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(home_canon) = std::path::PathBuf::from(home).canonicalize()
        && canonical == home_canon
    {
        return Err(Error::Invalid(
            "Não é permitido registrar o diretório HOME inteiro como projeto".into(),
        ));
    }
    init(&canonical).await?;
    let path_str = canonical.display().to_string();
    let project_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            canonical
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Projeto")
                .to_owned()
        });
    let mut reg = load_registry()?;
    if let Some(existing) = reg.projects.iter_mut().find(|p| p.path == path_str) {
        existing.name = project_name.clone();
        let id = existing.id.clone();
        save_registry(&reg)?;
        return Ok(RegisteredProject {
            id,
            name: project_name,
            path: path_str,
            exists: true,
        });
    }
    let id = project_id_for(&canonical);
    reg.projects.push(StoredProject {
        id: id.clone(),
        name: project_name.clone(),
        path: path_str.clone(),
    });
    save_registry(&reg)?;
    Ok(RegisteredProject {
        id,
        name: project_name,
        path: path_str,
        exists: true,
    })
}

pub fn unregister_project(id: &str, active_root: &Path) -> Result<()> {
    let mut reg = load_registry()?;
    let active_str = active_root
        .canonicalize()
        .unwrap_or_else(|_| active_root.to_path_buf())
        .display()
        .to_string();
    if reg
        .projects
        .iter()
        .any(|p| p.id == id && p.path == active_str)
    {
        return Err(Error::Conflict(
            "Não é possível remover o projeto ativo no momento".into(),
        ));
    }
    let before = reg.projects.len();
    reg.projects.retain(|p| p.id != id);
    if reg.projects.len() == before {
        return Err(Error::NotFound("Projeto não encontrado".into()));
    }
    save_registry(&reg)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

    #[test]
    fn registry_writes_replace_the_file_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projects.json");
        std::fs::write(&path, r#"{"projects":[]}"#).unwrap();
        let reader = std::fs::File::open(&path).unwrap();
        let file = RegistryFile {
            projects: vec![StoredProject {
                id: "proj-1".into(),
                name: "one".into(),
                path: "/srv/one".into(),
            }],
        };
        write_registry(&path, &file).unwrap();
        let before = std::io::read_to_string(reader).unwrap();
        assert_eq!(before, r#"{"projects":[]}"#);
        let saved: RegistryFile =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.projects[0].id, "proj-1");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn opening_a_configured_project_keeps_state_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("waveos.toml"),
            toml::to_string_pretty(&Config::default()).unwrap(),
        )
        .unwrap();
        Store::open(dir.path()).await.unwrap().close().await;
        let mode = std::fs::metadata(dir.path().join(".waveos"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn project_root_is_found_from_a_subdirectory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let nested = dir.path().join("src/deep");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(discover_root(&nested), dir.path());
        let loose = tempfile::tempdir().unwrap();
        assert_eq!(discover_root(loose.path()), loose.path());
    }
}
