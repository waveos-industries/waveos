use super::{manifest::McpAuth, secrets::SecretStore};
use crate::{Error, Result, config::validate_endpoint};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const OAUTH_HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const EXPIRY_LEEWAY_SECS: i64 = 60;
pub const LOGIN_TTL_SECS: i64 = 600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredToken {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub token_endpoint: String,
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    pub resource_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthStatus {
    pub server: String,
    pub status: String,
    pub client_id: Option<String>,
    pub scopes: Vec<String>,
    pub expires_at: Option<i64>,
    pub refreshable: bool,
}

#[derive(Debug, Clone)]
pub struct PendingLogin {
    pub profile_id: String,
    pub extension: String,
    pub server: String,
    pub state: String,
    pub verifier: String,
    pub redirect_uri: String,
    pub token_endpoint: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub resource_url: String,
    pub scopes: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Deserialize)]
struct ProtectedResourceMetadata {
    #[serde(default)]
    authorization_servers: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AuthServerMetadata {
    authorization_endpoint: String,
    token_endpoint: String,
    #[serde(default)]
    registration_endpoint: Option<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct DynamicRegistrationResponse {
    client_id: String,
    #[serde(default)]
    client_secret: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
        .unwrap_or(0)
}

pub fn token_key(profile_id: &str, extension: &str, server: &str) -> String {
    let scope = if profile_id.is_empty() {
        "global"
    } else {
        profile_id
    };
    format!("oauth/{scope}/{extension}/{server}")
}

pub fn load_token(
    profile_id: &str,
    extension: &str,
    server: &str,
    secrets: &SecretStore,
) -> Result<Option<StoredToken>> {
    let key = token_key(profile_id, extension, server);
    let Some(raw) = secrets.get(&key)? else {
        return Ok(None);
    };
    let token: StoredToken = serde_json::from_str(&raw)
        .map_err(|_| Error::Invalid(format!("Corrupted OAuth token for {extension}/{server}")))?;
    Ok(Some(token))
}

fn save_token(
    profile_id: &str,
    extension: &str,
    server: &str,
    token: &StoredToken,
    secrets: &SecretStore,
) -> Result<()> {
    let key = token_key(profile_id, extension, server);
    let json = serde_json::to_string(token)?;
    secrets.set(&key, &json)
}

pub fn disconnect(
    profile_id: &str,
    extension: &str,
    server: &str,
    secrets: &SecretStore,
) -> Result<()> {
    let key = token_key(profile_id, extension, server);
    secrets.delete(&key)
}

pub fn status(
    profile_id: &str,
    extension: &str,
    server: &str,
    secrets: &SecretStore,
) -> Result<OAuthStatus> {
    let Some(token) = load_token(profile_id, extension, server, secrets)? else {
        return Ok(OAuthStatus {
            server: server.to_owned(),
            status: "disconnected".into(),
            client_id: None,
            scopes: Vec::new(),
            expires_at: None,
            refreshable: false,
        });
    };
    let expired = token
        .expires_at
        .is_some_and(|exp| exp <= now_secs() + EXPIRY_LEEWAY_SECS);
    Ok(OAuthStatus {
        server: server.to_owned(),
        status: if expired { "expired" } else { "connected" }.into(),
        client_id: Some(token.client_id),
        scopes: token.scopes,
        expires_at: token.expires_at,
        refreshable: token.refresh_token.is_some(),
    })
}

pub async fn ensure_access_token(
    profile_id: &str,
    extension: &str,
    server: &str,
    secrets: &SecretStore,
) -> Result<Option<String>> {
    let Some(token) = load_token(profile_id, extension, server, secrets)? else {
        return Ok(None);
    };
    let expired = token
        .expires_at
        .is_some_and(|exp| exp <= now_secs() + EXPIRY_LEEWAY_SECS);
    if !expired {
        return Ok(Some(token.access_token));
    }
    let Some(refresh) = token.refresh_token.as_deref() else {
        return Err(Error::Invalid(format!(
            "OAuth token for {extension}/{server} expired; reconnect to refresh"
        )));
    };
    let refreshed = perform_refresh(&token, refresh).await?;
    save_token(profile_id, extension, server, &refreshed, secrets)?;
    Ok(Some(refreshed.access_token))
}

pub async fn begin_login(
    profile_id: &str,
    extension: &str,
    server: &str,
    resource_url: &str,
    auth: &McpAuth,
    redirect_uri: &str,
) -> Result<(PendingLogin, String)> {
    validate_endpoint(resource_url)?;
    validate_endpoint(redirect_uri)?;
    let client = http_client()?;
    let (metadata, discovered_scopes) = discover(&client, resource_url, auth).await?;
    validate_endpoint(&metadata.authorization_endpoint)?;
    validate_endpoint(&metadata.token_endpoint)?;

    let registration_endpoint = metadata.registration_endpoint.as_deref().ok_or_else(|| {
        Error::Invalid(format!(
            "OAuth server for {extension}/{server} does not advertise dynamic registration"
        ))
    })?;
    validate_endpoint(registration_endpoint)?;
    let registered = register_client(&client, registration_endpoint, redirect_uri).await?;

    let state = random_token()?;
    let verifier = random_token()?;
    let challenge = pkce_s256(&verifier);
    let scopes = if !auth.scopes.is_empty() {
        auth.scopes.clone()
    } else if !discovered_scopes.is_empty() {
        discovered_scopes
    } else {
        metadata.scopes_supported
    };

    let mut auth_url = reqwest::Url::parse(&metadata.authorization_endpoint)
        .map_err(|_| Error::Invalid("Invalid OAuth authorization_endpoint".into()))?;
    {
        let mut pairs = auth_url.query_pairs_mut();
        pairs.append_pair("response_type", "code");
        pairs.append_pair("client_id", &registered.client_id);
        pairs.append_pair("redirect_uri", redirect_uri);
        pairs.append_pair("code_challenge", &challenge);
        pairs.append_pair("code_challenge_method", "S256");
        pairs.append_pair("state", &state);
        pairs.append_pair("resource", resource_url);
        if !scopes.is_empty() {
            pairs.append_pair("scope", &scopes.join(" "));
        }
    }

    let pending = PendingLogin {
        profile_id: profile_id.to_owned(),
        extension: extension.to_owned(),
        server: server.to_owned(),
        state,
        verifier,
        redirect_uri: redirect_uri.to_owned(),
        token_endpoint: metadata.token_endpoint,
        client_id: registered.client_id,
        client_secret: registered.client_secret,
        resource_url: resource_url.to_owned(),
        scopes,
        created_at: now_secs(),
    };
    Ok((pending, auth_url.into()))
}

pub async fn complete_login(
    pending: &PendingLogin,
    code: &str,
    secrets: &SecretStore,
) -> Result<OAuthStatus> {
    if now_secs() - pending.created_at > LOGIN_TTL_SECS {
        return Err(Error::Invalid("OAuth login session expired".into()));
    }
    if code.trim().is_empty() {
        return Err(Error::Invalid("Missing OAuth authorization code".into()));
    }
    let client = http_client()?;
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code.trim()),
        ("redirect_uri", &pending.redirect_uri),
        ("client_id", &pending.client_id),
        ("code_verifier", &pending.verifier),
        ("resource", &pending.resource_url),
    ];
    if let Some(secret) = pending.client_secret.as_deref() {
        form.push(("client_secret", secret));
    }
    let response = client
        .post(&pending.token_endpoint)
        .header("Accept", "application/json")
        .form(&form)
        .send()
        .await
        .map_err(|error| Error::Invalid(format!("OAuth token request failed: {error}")))?;
    if !response.status().is_success() {
        return Err(Error::Invalid(format!(
            "OAuth token endpoint returned HTTP {}",
            response.status().as_u16()
        )));
    }
    let parsed: TokenEndpointResponse = response
        .json()
        .await
        .map_err(|error| Error::Invalid(format!("Invalid OAuth token response: {error}")))?;
    let scopes = parsed
        .scope
        .as_deref()
        .map(|s| s.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_else(|| pending.scopes.clone());
    let stored = StoredToken {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        token_type: parsed.token_type.unwrap_or_else(|| "Bearer".into()),
        expires_at: parsed.expires_in.map(|secs| now_secs() + secs),
        scopes,
        token_endpoint: pending.token_endpoint.clone(),
        client_id: pending.client_id.clone(),
        client_secret: pending.client_secret.clone(),
        resource_url: pending.resource_url.clone(),
    };
    save_token(
        &pending.profile_id,
        &pending.extension,
        &pending.server,
        &stored,
        secrets,
    )?;
    status(
        &pending.profile_id,
        &pending.extension,
        &pending.server,
        secrets,
    )
}

async fn perform_refresh(previous: &StoredToken, refresh_token: &str) -> Result<StoredToken> {
    validate_endpoint(&previous.token_endpoint)?;
    let client = http_client()?;
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", &previous.client_id),
        ("resource", &previous.resource_url),
    ];
    if let Some(secret) = previous.client_secret.as_deref() {
        form.push(("client_secret", secret));
    }
    let response = client
        .post(&previous.token_endpoint)
        .header("Accept", "application/json")
        .form(&form)
        .send()
        .await
        .map_err(|error| Error::Invalid(format!("OAuth refresh request failed: {error}")))?;
    if !response.status().is_success() {
        return Err(Error::Invalid(format!(
            "OAuth refresh returned HTTP {}",
            response.status().as_u16()
        )));
    }
    let parsed: TokenEndpointResponse = response
        .json()
        .await
        .map_err(|error| Error::Invalid(format!("Invalid OAuth refresh response: {error}")))?;
    let scopes = parsed
        .scope
        .as_deref()
        .map(|s| s.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_else(|| previous.scopes.clone());
    Ok(StoredToken {
        access_token: parsed.access_token,
        refresh_token: parsed
            .refresh_token
            .or_else(|| previous.refresh_token.clone()),
        token_type: parsed
            .token_type
            .unwrap_or_else(|| previous.token_type.clone()),
        expires_at: parsed.expires_in.map(|secs| now_secs() + secs),
        scopes,
        token_endpoint: previous.token_endpoint.clone(),
        client_id: previous.client_id.clone(),
        client_secret: previous.client_secret.clone(),
        resource_url: previous.resource_url.clone(),
    })
}

async fn discover(
    client: &reqwest::Client,
    resource_url: &str,
    auth: &McpAuth,
) -> Result<(AuthServerMetadata, Vec<String>)> {
    let mut scopes = Vec::new();
    let issuer = if let Some(explicit) = &auth.issuer_url {
        explicit.clone()
    } else if let Some(prm) = fetch_protected_resource(client, resource_url).await {
        scopes = prm.scopes_supported;
        prm.authorization_servers
            .into_iter()
            .next()
            .unwrap_or_else(|| origin_of(resource_url))
    } else {
        origin_of(resource_url)
    };
    validate_endpoint(&issuer)?;
    let parsed = reqwest::Url::parse(&issuer)
        .map_err(|_| Error::Invalid("Invalid OAuth issuer URL".into()))?;
    let origin = origin_of(&issuer);
    let path = parsed.path().trim_matches('/');
    let mut candidates = Vec::new();
    if path.is_empty() {
        candidates.push(format!("{origin}/.well-known/oauth-authorization-server"));
        candidates.push(format!("{origin}/.well-known/openid-configuration"));
    } else {
        candidates.push(format!(
            "{origin}/.well-known/oauth-authorization-server/{path}"
        ));
        candidates.push(format!("{origin}/{path}/.well-known/openid-configuration"));
        candidates.push(format!("{origin}/.well-known/oauth-authorization-server"));
    }
    for url in candidates {
        if let Ok(response) = client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            && response.status().is_success()
            && let Ok(meta) = response.json::<AuthServerMetadata>().await
        {
            return Ok((meta, scopes));
        }
    }
    Err(Error::Invalid(format!(
        "Failed discovering OAuth metadata for {issuer}"
    )))
}

async fn fetch_protected_resource(
    client: &reqwest::Client,
    resource_url: &str,
) -> Option<ProtectedResourceMetadata> {
    let parsed = reqwest::Url::parse(resource_url).ok()?;
    let origin = origin_of(resource_url);
    let path = parsed.path().trim_matches('/');
    let mut candidates = Vec::new();
    if !path.is_empty() {
        candidates.push(format!(
            "{origin}/.well-known/oauth-protected-resource/{path}"
        ));
    }
    candidates.push(format!("{origin}/.well-known/oauth-protected-resource"));
    for url in candidates {
        if let Ok(response) = client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            && response.status().is_success()
            && let Ok(meta) = response.json::<ProtectedResourceMetadata>().await
        {
            return Some(meta);
        }
    }
    None
}

async fn register_client(
    client: &reqwest::Client,
    registration_endpoint: &str,
    redirect_uri: &str,
) -> Result<DynamicRegistrationResponse> {
    let response = client
        .post(registration_endpoint)
        .header("Accept", "application/json")
        .json(&serde_json::json!({
            "client_name": "WaveOS",
            "redirect_uris": [redirect_uri],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }))
        .send()
        .await
        .map_err(|error| Error::Invalid(format!("OAuth client registration failed: {error}")))?;
    if !response.status().is_success() {
        return Err(Error::Invalid(format!(
            "OAuth registration endpoint returned HTTP {}",
            response.status().as_u16()
        )));
    }
    response
        .json::<DynamicRegistrationResponse>()
        .await
        .map_err(|error| Error::Invalid(format!("Invalid OAuth registration response: {error}")))
}

fn origin_of(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| url.trim_end_matches('/').to_owned())
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(OAUTH_HTTP_TIMEOUT)
        .build()
        .map_err(|error| Error::Invalid(format!("HTTP client error: {error}")))
}

fn random_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut file = std::fs::File::open("/dev/urandom")?;
        file.read_exact(&mut bytes)?;
    }
    #[cfg(not(unix))]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let mut hasher = Sha256::new();
        hasher.update(now_secs().to_le_bytes());
        hasher.update(std::process::id().to_le_bytes());
        hasher.update(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
        bytes.copy_from_slice(&hasher.finalize());
    }
    Ok(base64url_encode(&bytes))
}

pub fn pkce_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64url_encode(&digest)
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
    }
    out
}
