use super::*;

pub(super) async fn show() -> ApiResult<Json<Value>> {
    let me = tokio::task::spawn_blocking(|| {
        wave_core::me::path().map(|path| wave_core::me::load(&path))
    })
    .await
    .map_err(|error| anyhow::anyhow!("Falha ao ler o perfil: {error}"))??;
    Ok(Json(json!({ "me": me })))
}

pub(super) async fn save(Json(input): Json<wave_core::me::MeInput>) -> ApiResult<Json<Value>> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        });
    let me = tokio::task::spawn_blocking(move || {
        wave_core::me::save(&wave_core::me::path()?, input, now)
    })
    .await
    .map_err(|error| anyhow::anyhow!("Falha ao salvar o perfil: {error}"))?
    .map_err(|error| match error.kind() {
        ErrorKind::Invalid => anyhow::Error::from(error),
        _ => anyhow::Error::from(error).context("Não foi possível salvar o perfil"),
    })?;
    Ok(Json(json!({ "me": me })))
}

pub(super) async fn suggestion(State(app): State<Shared>) -> Json<Value> {
    let root = app.root.clone();
    let read = |key: &'static str| {
        let root = root.clone();
        async move {
            tokio::process::Command::new("git")
                .args(["config", "--get", key])
                .current_dir(root)
                .kill_on_drop(true)
                .output()
                .await
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| String::from_utf8(output.stdout).ok())
                .map(|text| text.trim().to_owned())
                .unwrap_or_default()
        }
    };
    let (name, email) = tokio::join!(read("user.name"), read("user.email"));
    Json(json!({ "name": name, "email": email }))
}
