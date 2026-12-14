use super::*;
use axum::extract::Query;
use serde::Deserialize;
use std::path::{Component, Path};
use tokio::io::AsyncWriteExt;
use wave_core::process::run_command;

#[derive(Deserialize)]
pub(super) struct Location {
    #[serde(default)]
    pub path: String,
    pub task: Option<String>,
}

pub(super) async fn workspace(app: &Shared, task: Option<&str>) -> Result<PathBuf> {
    let path = if let Some(id) = task {
        app.store
            .get(id)
            .await?
            .workspace
            .map(PathBuf::from)
            .unwrap_or_else(|| app.root.clone())
    } else {
        app.root.clone()
    };
    let path = path.canonicalize()?;
    anyhow::ensure!(path.starts_with(&app.root), "Workspace fora do projeto");
    Ok(path)
}

pub(super) async fn writer_lock(
    app: &Shared,
    task: Option<&str>,
) -> Result<wave_core::workspace::Lock> {
    let name = if let Some(id) = task {
        let task = app.store.get(id).await?;
        if task.mode == Some(wave_core::domain::WorkspaceMode::Worktree) && task.workspace.is_some()
        {
            format!("worktree-{}.lock", workspace_key(&task))
        } else {
            "branch.lock".into()
        }
    } else {
        "branch.lock".into()
    };
    Ok(wave_core::workspace::Lock::acquire(
        &app.root.join(".waveos/locks").join(name),
    )?)
}

fn permitted(path: &Path) -> Result<()> {
    anyhow::ensure!(
        !path.as_os_str().is_empty()
            && path.components().all(|c| matches!(c, Component::Normal(_))),
        "Caminho relativo inválido"
    );
    anyhow::ensure!(
        !wave_core::context::is_protected(path),
        "Arquivo privado ou interno"
    );
    Ok(())
}

fn resolve(root: &Path, requested: &Path) -> Result<PathBuf> {
    permitted(requested)?;
    let resolved = wave_core::context::project_file(root, requested)?;
    let relative = resolved
        .strip_prefix(root)
        .map_err(|_| anyhow::anyhow!("Arquivo fora do workspace"))?;
    permitted(relative)?;
    Ok(resolved)
}

async fn refuse_symlinks(root: &Path, requested: &Path) -> Result<()> {
    let mut current = root.to_path_buf();
    for component in requested.components() {
        current.push(component);
        let metadata = tokio::fs::symlink_metadata(&current).await?;
        anyhow::ensure!(
            !metadata.file_type().is_symlink(),
            "Edição por link simbólico não é permitida"
        );
    }
    Ok(())
}

pub(super) async fn list(
    State(app): State<Shared>,
    Query(input): Query<Location>,
) -> ApiResult<Json<Value>> {
    let root = workspace(&app, input.task.as_deref()).await?;
    let command = vec![
        "git".into(),
        "ls-files".into(),
        "--cached".into(),
        "--others".into(),
        "--exclude-standard".into(),
        "-z".into(),
    ];
    let output = run_command(&command, &root, Duration::from_secs(10), 1_000_000).await?;
    if output.exit_code != Some(0) || output.truncated {
        return Err(anyhow::anyhow!("Não foi possível listar os arquivos do repositório").into());
    }
    let mut paths: Vec<_> = output
        .output
        .split('\0')
        .filter(|s| !s.is_empty() && permitted(std::path::Path::new(s)).is_ok())
        .map(str::to_owned)
        .collect();
    paths.sort();
    paths.dedup();
    Ok(Json(json!({"root":root,"files":paths})))
}

pub(super) async fn read(
    State(app): State<Shared>,
    Query(input): Query<Location>,
) -> ApiResult<Json<Value>> {
    permitted(Path::new(&input.path))?;
    let root = workspace(&app, input.task.as_deref()).await?;
    let path = resolve(&root, Path::new(&input.path))?;
    let metadata = tokio::fs::metadata(&path).await?;
    if !metadata.is_file() || metadata.len() > 1_000_000 {
        return Err(anyhow::anyhow!("Selecione um arquivo de texto com até 1 MB").into());
    }
    let text = tokio::fs::read_to_string(&path).await?;
    let content = app.redactor().await?.redact(&text);
    Ok(Json(
        json!({"path":input.path,"content":content,"redacted":content!=text}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    path: String,
    content: String,
    task: Option<String>,
}
pub(super) async fn write(
    State(app): State<Shared>,
    Json(input): Json<Edit>,
) -> ApiResult<Json<Value>> {
    permitted(Path::new(&input.path))?;
    if input.content.len() > 1_000_000
        || app.redactor().await?.redact(&input.content) != input.content
    {
        return Err(
            anyhow::anyhow!("Conteúdo excede 1 MB ou contém um segredo configurado").into(),
        );
    }
    let root = workspace(&app, input.task.as_deref()).await?;
    let _lock = writer_lock(&app, input.task.as_deref()).await?;
    if app.store.any_active().await? {
        return Err(super::conflict("Aguarde as execuções antes de editar arquivos").into());
    }
    refuse_symlinks(&root, Path::new(&input.path)).await?;
    let path = resolve(&root, Path::new(&input.path))?;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .await?;
    file.write_all(input.content.as_bytes()).await?;
    file.flush().await?;
    Ok(Json(json!({"ok":true})))
}

const DIFF_LIMIT: usize = 500_000;
const UNTRACKED_LIMIT: usize = 200;

pub(super) async fn diff(
    State(app): State<Shared>,
    Query(input): Query<Location>,
) -> ApiResult<Json<Value>> {
    let redactor = app.redactor().await?;
    let root = workspace(&app, input.task.as_deref()).await?;
    let names = vec![
        "git".into(),
        "diff".into(),
        "--name-only".into(),
        "-z".into(),
        "HEAD".into(),
    ];
    let changed = run_command(&names, &root, Duration::from_secs(10), 1_000_000).await?;
    if changed.exit_code != Some(0) || changed.truncated {
        return Ok(Json(
            json!({"diff":redactor.redact(&changed.output),"truncated":changed.truncated,"exit_code":changed.exit_code}),
        ));
    }
    let allowed: Vec<_> = changed
        .output
        .split('\0')
        .filter(|path| !path.is_empty() && permitted(Path::new(path)).is_ok())
        .map(str::to_owned)
        .collect();
    let mut diff = String::new();
    let mut truncated = false;
    if !allowed.is_empty() {
        let mut command = vec!["git".into(), "diff".into(), "HEAD".into(), "--".into()];
        command.extend(allowed);
        let output = run_command(&command, &root, Duration::from_secs(10), DIFF_LIMIT).await?;
        if output.exit_code != Some(0) {
            return Ok(Json(
                json!({"diff":redactor.redact(&output.output),"truncated":output.truncated,"exit_code":output.exit_code}),
            ));
        }
        diff = output.output;
        truncated = output.truncated;
    }
    let names = vec![
        "git".into(),
        "ls-files".into(),
        "--others".into(),
        "--exclude-standard".into(),
        "-z".into(),
    ];
    let untracked = run_command(&names, &root, Duration::from_secs(10), 1_000_000).await?;
    truncated |= untracked.truncated;
    let created = untracked
        .output
        .split('\0')
        .filter(|path| !path.is_empty() && permitted(Path::new(path)).is_ok());
    for (index, path) in created.enumerate() {
        if index == UNTRACKED_LIMIT || diff.len() >= DIFF_LIMIT {
            truncated = true;
            break;
        }
        let command = ["git", "diff", "--no-index", "--", "/dev/null", path].map(String::from);
        let output = run_command(
            &command,
            &root,
            Duration::from_secs(10),
            DIFF_LIMIT - diff.len(),
        )
        .await?;
        if !diff.is_empty() && !diff.ends_with('\n') {
            diff.push('\n');
        }
        diff.push_str(&output.output);
        truncated |= output.truncated;
    }
    Ok(Json(
        json!({"diff":redactor.redact(&diff),"truncated":truncated,"exit_code":0}),
    ))
}

fn workspace_key(task: &wave_core::domain::Task) -> &str {
    task.workspace_key.as_deref().unwrap_or(&task.id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CommitInput {
    message: String,
}

pub(super) async fn commit_worktree(
    State(app): State<Shared>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(input): Json<CommitInput>,
) -> ApiResult<Json<Value>> {
    wave_core::store::validate_id(&id)?;
    let task = app.store.get(&id).await?;
    if task.state.active() {
        return Err(conflict("Aguarde a tarefa terminar antes de fazer commit na worktree").into());
    }
    let sha = wave_core::workspace::Workspace::commit_worktree(
        &app.root,
        workspace_key(&task),
        &input.message,
    )
    .await?;
    app.store
        .record(
            &id,
            "worktree_committed",
            &json!({ "commit": sha, "message": input.message.trim() }),
        )
        .await?;
    app.notify_change();
    Ok(Json(json!({ "commit": sha })))
}

pub(super) async fn remove_worktree(
    State(app): State<Shared>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<Json<Value>> {
    wave_core::store::validate_id(&id)?;
    let mut task = app.store.get(&id).await?;
    if task.state.active() {
        return Err(conflict("Não é possível remover a worktree de uma tarefa em execução").into());
    }
    wave_core::workspace::Workspace::remove_worktree(&app.root, workspace_key(&task)).await?;
    task.workspace = None;
    app.store.save(&task).await?;
    app.notify_change();
    Ok(Json(json!({ "removed": true })))
}
