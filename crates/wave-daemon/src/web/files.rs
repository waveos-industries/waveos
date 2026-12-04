use super::*;
use axum::extract::Query;
use serde::Deserialize;
use std::path::{Component, Path};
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
        if task.mode.as_deref() == Some("worktree") && task.workspace.is_some() {
            format!("worktree-{id}.lock")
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
        !path.components().any(
            |part| part.as_os_str().to_str().is_some_and(|part| matches!(
                part,
                ".git" | ".waveos" | ".env" | "credentials" | "id_rsa" | "id_ed25519"
            ) || part.starts_with(".env."))
        ),
        "Arquivo privado ou interno"
    );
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
    let path = wave_core::context::project_file(&root, Path::new(&input.path))?;
    if !path.is_file() || path.metadata()?.len() > 1_000_000 {
        return Err(anyhow::anyhow!("Selecione um arquivo de texto com até 1 MB").into());
    }
    let text = std::fs::read_to_string(&path)?;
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
    if app
        .store
        .list()
        .await?
        .iter()
        .any(|task| task.state.active())
    {
        return Err(anyhow::anyhow!("Aguarde as execuções antes de editar arquivos").into());
    }
    let path = wave_core::context::project_file(&root, Path::new(&input.path))?;
    std::fs::write(path, &input.content)?;
    Ok(Json(json!({"ok":true})))
}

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
    if allowed.is_empty() {
        return Ok(Json(json!({"diff":"","truncated":false,"exit_code":0})));
    }
    let mut command = vec!["git".into(), "diff".into(), "HEAD".into(), "--".into()];
    command.extend(allowed);
    let output = run_command(&command, &root, Duration::from_secs(10), 500_000).await?;
    Ok(Json(
        json!({"diff":redactor.redact(&output.output),"truncated":output.truncated,"exit_code":output.exit_code}),
    ))
}
