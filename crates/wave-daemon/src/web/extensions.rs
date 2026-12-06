use super::*;
use axum::extract::{Path, Query};
use serde::Deserialize;
use std::collections::BTreeMap;
use wave_core::{
    Error,
    config::Config,
    extensions::{
        lifecycle::{
            self, BatchUpdateItem, ExtensionView, InstallRequest, InstallResult, PreviewRequest,
            PreviewResponse, UpdateRequest, UpdateResult,
        },
        manifest::{InputKind, Transport},
        mcp_probe::{self, ExtensionProbeResult},
        oauth::{self, OAuthStatus},
        secrets::{secret_ref_for, strip_secret_ref},
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InstallPayload {
    #[serde(flatten)]
    request: InstallRequest,
    #[serde(default)]
    secrets: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enablement {
    #[serde(default)]
    profile_id: Option<String>,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SetInput {
    #[serde(default)]
    profile_id: Option<String>,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScopeQuery {
    #[serde(default)]
    profile_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BatchUpdate {
    items: Vec<BatchEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchEntry {
    name: String,
    #[serde(flatten)]
    request: UpdateRequest,
}

async fn forget_secrets(app: &Shared, keys: &[String]) {
    for key in keys {
        if let Err(error) = app.secrets.delete(key).await {
            eprintln!("WaveOS: não foi possível remover o segredo {key}: {error}");
        }
    }
}

async fn resolve_profile(app: &Shared, explicit: Option<String>) -> Result<String> {
    match explicit {
        Some(id) => Ok(id),
        None => Ok(app.store.active_profile_id().await?),
    }
}

pub(super) async fn list(
    State(app): State<Shared>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Vec<ExtensionView>>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    Ok(Json(lifecycle::list_views(&app.store, &profile).await?))
}

pub(super) async fn preview(
    State(app): State<Shared>,
    Json(input): Json<PreviewRequest>,
) -> ApiResult<Json<PreviewResponse>> {
    Ok(Json(lifecycle::preview_install(&app.root, &input).await?))
}

pub(super) async fn install(
    State(app): State<Shared>,
    Json(mut payload): Json<InstallPayload>,
) -> ApiResult<Json<InstallResult>> {
    if payload.request.profile_id.is_empty() {
        payload.request.profile_id = app.store.active_profile_id().await?;
    }
    let mut stored_keys: Vec<String> = Vec::new();
    if !payload.secrets.is_empty() {
        let preview = lifecycle::preview_install(
            &app.root,
            &PreviewRequest {
                source: payload.request.source.clone(),
                tier: payload.request.tier,
                expected_digest: payload.request.expected_digest.clone(),
            },
        )
        .await?;
        for (input_id, raw_value) in &payload.secrets {
            let trimmed = raw_value.trim();
            if trimmed.is_empty() {
                continue;
            }
            let spec = preview
                .manifest
                .input(input_id)
                .ok_or_else(|| Error::Invalid(format!("Unknown input: {input_id}")))?;
            if spec.kind != InputKind::Secret {
                return Err(
                    Error::Invalid(format!("Input {input_id} is not a secret input")).into(),
                );
            }
            let secret_ref = secret_ref_for(
                &payload.request.profile_id,
                &preview.manifest.name,
                input_id,
            )?;
            if let Some(key) = strip_secret_ref(&secret_ref) {
                if let Err(error) = app.secrets.set(key, trimmed).await {
                    forget_secrets(&app, &stored_keys).await;
                    return Err(error.into());
                }
                stored_keys.push(key.to_owned());
            }
            payload.request.inputs.insert(input_id.clone(), secret_ref);
        }
    }
    let config = Config::load(&app.root)?;
    let result =
        match lifecycle::install(&app.root, &app.store, &config.trust, &payload.request).await {
            Ok(result) => result,
            Err(error) => {
                forget_secrets(&app, &stored_keys).await;
                return Err(error.into());
            }
        };
    Ok(Json(result))
}

pub(super) async fn update(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Json(input): Json<UpdateRequest>,
) -> ApiResult<Json<UpdateResult>> {
    let config = Config::load(&app.root)?;
    let result = lifecycle::update(&app.root, &app.store, &config.trust, &name, &input).await?;
    Ok(Json(result))
}

pub(super) async fn batch_update(
    State(app): State<Shared>,
    Json(input): Json<BatchUpdate>,
) -> ApiResult<Json<Vec<BatchUpdateItem>>> {
    let config = Config::load(&app.root)?;
    let pairs: Vec<(String, UpdateRequest)> = input
        .items
        .into_iter()
        .map(|entry| (entry.name, entry.request))
        .collect();
    Ok(Json(
        lifecycle::batch_update(&app.root, &app.store, &config.trust, &pairs).await,
    ))
}

pub(super) async fn enablement(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Json(input): Json<Enablement>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, input.profile_id).await?;
    app.store
        .set_extension_enabled(&name, &profile, input.enabled)
        .await?;
    Ok(Json(
        json!({"ok": true, "enabled": input.enabled, "profile_id": profile}),
    ))
}

pub(super) async fn set_input(
    State(app): State<Shared>,
    Path((name, input_id)): Path<(String, String)>,
    Json(input): Json<SetInput>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, input.profile_id).await?;
    app.store
        .set_extension_input(&name, &profile, &input_id, Some(&input.value))
        .await?;
    Ok(Json(json!({"ok": true})))
}

pub(super) async fn delete_input(
    State(app): State<Shared>,
    Path((name, input_id)): Path<(String, String)>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    let existing = app.store.extension_inputs(&name, &profile).await?;
    app.store
        .set_extension_input(&name, &profile, &input_id, None)
        .await?;
    if let Some(entry) = existing.iter().find(|item| item.input_id == input_id)
        && let Some(key) = strip_secret_ref(&entry.value)
    {
        app.secrets.delete(key).await?;
    }
    Ok(Json(json!({"ok": true})))
}

pub(super) async fn set_secret(
    State(app): State<Shared>,
    Path((name, input_id)): Path<(String, String)>,
    Json(input): Json<SetInput>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, input.profile_id).await?;
    let record = app.store.extension(&name).await?;
    let spec = record
        .manifest
        .input(&input_id)
        .ok_or_else(|| Error::Invalid(format!("Unknown input: {input_id}")))?;
    if spec.kind != InputKind::Secret {
        return Err(Error::Invalid(format!("Input {input_id} is not a secret input")).into());
    }
    let trimmed = input.value.trim();
    let secret_ref = secret_ref_for(&profile, &name, &input_id)?;
    let key = strip_secret_ref(&secret_ref)
        .ok_or_else(|| Error::Invalid("Invalid secret reference".into()))?;
    app.secrets.set(key, trimmed).await?;
    if let Err(error) = app
        .store
        .set_extension_input(&name, &profile, &input_id, Some(&secret_ref))
        .await
    {
        forget_secrets(&app, &[key.to_owned()]).await;
        return Err(error.into());
    }
    Ok(Json(json!({"ok": true, "secret_ref": secret_ref})))
}

pub(super) async fn delete_secret(
    State(app): State<Shared>,
    Path((name, input_id)): Path<(String, String)>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    delete_input(State(app), Path((name, input_id)), Query(query)).await
}

#[derive(Deserialize)]
pub(super) struct OAuthCallbackQuery {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

pub(super) async fn test_connection(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<ExtensionProbeResult>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    let result = mcp_probe::probe_extension(
        &app.store,
        &name,
        &profile,
        &app.secrets,
        Duration::from_secs(30),
    )
    .await?;
    Ok(Json(result))
}

pub(super) async fn oauth_status(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Vec<OAuthStatus>>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    let record = app.store.extension(&name).await?;
    let mut statuses = Vec::new();
    for server in &record.manifest.mcp_servers {
        if server
            .auth
            .as_ref()
            .is_some_and(|auth| auth.method == "oauth")
        {
            statuses.push(oauth::status(&profile, &name, &server.name, &app.secrets).await?);
        }
    }
    Ok(Json(statuses))
}

pub(super) async fn oauth_start(
    State(app): State<Shared>,
    Path((name, server_name)): Path<(String, String)>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    let record = app.store.extension(&name).await?;
    let server = record
        .manifest
        .mcp_servers
        .iter()
        .find(|s| s.name == server_name)
        .ok_or_else(|| Error::NotFound(format!("Unknown MCP server: {server_name}")))?;
    let auth = server
        .auth
        .as_ref()
        .filter(|auth| auth.method == "oauth")
        .ok_or_else(|| Error::Invalid(format!("MCP server {server_name} does not use OAuth")))?;
    let Transport::Http { url, .. } = &server.transport else {
        return Err(Error::Invalid("OAuth is only supported on HTTP MCP servers".into()).into());
    };
    let redirect_uri = format!("http://127.0.0.1:{}/api/oauth/callback", app.port);
    let (pending, authorization_url) =
        oauth::begin_login(&profile, &name, &server_name, url, auth, &redirect_uri).await?;
    let now = oauth::now_secs();
    let mut logins = app.oauth_logins.lock().await;
    logins.retain(|_, item| now - item.created_at <= oauth::LOGIN_TTL_SECS);
    logins.insert(pending.state.clone(), pending);
    Ok(Json(json!({
        "authorization_url": authorization_url,
        "server": server_name,
    })))
}

pub(super) async fn oauth_disconnect(
    State(app): State<Shared>,
    Path((name, server_name)): Path<(String, String)>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    app.store.extension(&name).await?;
    oauth::disconnect(&profile, &name, &server_name, &app.secrets).await?;
    Ok(Json(json!({"ok": true})))
}

pub(super) async fn oauth_callback(
    State(app): State<Shared>,
    Query(query): Query<OAuthCallbackQuery>,
) -> Response {
    if let Some(error) = query.error {
        let desc = query.error_description.unwrap_or_default();
        let detail = if desc.is_empty() {
            error
        } else {
            format!("{error}: {desc}")
        };
        return oauth_html_page(StatusCode::BAD_REQUEST, "Autorização cancelada", &detail);
    }
    let Some(state) = query.state.as_deref().filter(|s| !s.is_empty()) else {
        return oauth_html_page(
            StatusCode::BAD_REQUEST,
            "Falha na autorização",
            "Parâmetro state ausente.",
        );
    };
    let Some(code) = query.code.as_deref().filter(|c| !c.is_empty()) else {
        return oauth_html_page(
            StatusCode::BAD_REQUEST,
            "Falha na autorização",
            "Código de autorização ausente.",
        );
    };
    let pending = {
        let mut logins = app.oauth_logins.lock().await;
        logins.remove(state)
    };
    let Some(pending) = pending else {
        return oauth_html_page(
            StatusCode::BAD_REQUEST,
            "Sessão expirada",
            "Sessão OAuth inválida ou expirada. Inicie a conexão novamente no WaveOS.",
        );
    };
    match oauth::complete_login(&pending, code, &app.secrets).await {
        Ok(_) => oauth_html_page(
            StatusCode::OK,
            "Conectado ao WaveOS",
            &format!(
                "Conexão OAuth de {}/{} concluída. Você pode fechar esta aba e voltar ao WaveOS.",
                pending.extension, pending.server
            ),
        ),
        Err(error) => {
            let message = match app.redactor().await {
                Ok(redactor) => redactor.redact(&error.to_string()),
                Err(_) => "Não foi possível carregar a política de proteção de credenciais".into(),
            };
            oauth_html_page(
                StatusCode::BAD_REQUEST,
                "Falha ao concluir conexão",
                &message,
            )
        }
    }
}

fn oauth_html_page(status: StatusCode, title: &str, message: &str) -> Response {
    let body = format!(
        "<!doctype html><html lang=\"pt-BR\"><head><meta charset=\"utf-8\"><title>{}</title><style>body{{font-family:system-ui,-apple-system,sans-serif;background:#0f1115;color:#eef1f6;display:grid;place-items:center;min-height:100vh;margin:0}}main{{max-width:460px;padding:28px;border:1px solid #262b36;border-radius:12px;background:#171a21}}h1{{font-size:18px;margin:0 0 10px}}p{{font-size:14px;line-height:1.5;color:#b8c0cc;margin:0}}</style></head><body><main><h1>{}</h1><p>{}</p></main></body></html>",
        escape_html(title),
        escape_html(title),
        escape_html(message),
    );
    (status, Html(body)).into_response()
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(super) async fn remove(
    State(app): State<Shared>,
    Path(name): Path<String>,
    Query(query): Query<ScopeQuery>,
) -> ApiResult<Json<Value>> {
    let profile = resolve_profile(&app, query.profile_id).await?;
    let existing = app.store.extension_inputs(&name, &profile).await?;
    let record = app.store.find_extension(&name).await?;
    let removed_package = lifecycle::remove(&app.root, &app.store, &name, &profile).await?;
    let mut orphaned: Vec<String> = existing
        .iter()
        .filter_map(|entry| strip_secret_ref(&entry.value).map(str::to_owned))
        .collect();
    if let Some(record) = record {
        orphaned.extend(
            record
                .manifest
                .mcp_servers
                .iter()
                .filter(|server| {
                    server
                        .auth
                        .as_ref()
                        .is_some_and(|auth| auth.method == "oauth")
                })
                .map(|server| oauth::token_key(&profile, &name, &server.name)),
        );
    }
    forget_secrets(&app, &orphaned).await;
    Ok(Json(
        json!({"ok": true, "removed_package": removed_package}),
    ))
}

pub(super) async fn runtime_mcp(State(app): State<Shared>) -> ApiResult<Json<Value>> {
    let root = app.root.clone();
    let servers =
        tokio::task::spawn_blocking(move || wave_core::extensions::runtime_mcp::discover(&root))
            .await
            .map_err(|error| anyhow::anyhow!("Falha ao ler inventário MCP: {error}"))?;
    Ok(Json(json!({ "servers": servers })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportRuntimeMcpInput {
    runtime: String,
    name: String,
    source_path: String,
}

pub(super) async fn import_runtime_mcp(
    State(app): State<Shared>,
    Json(input): Json<ImportRuntimeMcpInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let root = app.root.clone();
    let runtime = input.runtime.clone();
    let name = input.name.clone();
    let source_path = input.source_path.clone();
    let (slug, dir) = tokio::task::spawn_blocking(move || {
        wave_core::extensions::runtime_mcp::export_extension_dir(
            &root,
            &runtime,
            &name,
            &source_path,
        )
    })
    .await
    .map_err(|error| anyhow::anyhow!("Falha ao preparar extensão MCP: {error}"))??;
    let source = dir.display().to_string();
    let preview = lifecycle::preview_install(
        &app.root,
        &PreviewRequest {
            source: source.clone(),
            tier: wave_core::extensions::trust::Tier::Unverified,
            expected_digest: None,
        },
    )
    .await?;
    let profile_id = resolve_profile(&app, None).await?;
    let request = InstallRequest {
        source,
        tier: wave_core::extensions::trust::Tier::Unverified,
        origin_source: format!("runtime:{}", input.runtime),
        origin_entry: input.name,
        expected_digest: None,
        confirm_review_digest: Some(preview.review_digest),
        allow_unverified: true,
        profile_id,
        enabled: true,
        inputs: BTreeMap::new(),
    };
    let trust = wave_core::config::Trust {
        allow_unverified: true,
    };
    let result = lifecycle::install(&app.root, &app.store, &trust, &request).await?;
    app.notify_change();
    Ok((
        StatusCode::CREATED,
        Json(json!({ "name": slug, "extension": result })),
    ))
}
