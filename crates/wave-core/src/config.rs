use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub workspace: Workspace,
    pub policy: Policy,
    pub models: Models,
    pub trust: Trust,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trust {
    pub allow_unverified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Workspace {
    pub default_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub max_attempts: u32,
    pub timeout_secs: u64,
    pub context_bytes: usize,
    pub output_bytes: usize,
    pub cost_ceiling_micros: u64,
    pub token_budget: u64,
    pub require_red: bool,
    pub strict_budget: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Models {
    pub fast: Model,
    pub deep: Model,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Model {
    pub transport: String,
    pub name: String,
    pub command: Vec<String>,
    pub endpoint: String,
    pub api_key_env: String,
    pub input_micros_per_million: u64,
    pub output_micros_per_million: u64,
    pub max_output_tokens: u32,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            default_mode: "branch".into(),
        }
    }
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            timeout_secs: 300,
            context_bytes: 64_000,
            output_bytes: 16_000,
            cost_ceiling_micros: 500_000,
            token_budget: 15_000,
            require_red: true,
            strict_budget: true,
        }
    }
}
impl Default for Model {
    fn default() -> Self {
        Self {
            transport: "acp".into(),
            name: String::new(),
            command: Vec::new(),
            endpoint: String::new(),
            api_key_env: "WAVE_API_KEY".into(),
            input_micros_per_million: 0,
            output_micros_per_million: 0,
            max_output_tokens: 4096,
        }
    }
}
impl Config {
    pub fn load(root: &Path) -> Result<Self> {
        let config: Self = toml::from_str(&std::fs::read_to_string(root.join("waveos.toml"))?)?;
        config.validate()?;
        Ok(config)
    }
    pub fn validate(&self) -> Result<()> {
        if !matches!(self.workspace.default_mode.as_str(), "branch" | "worktree") {
            return Err(Error::Invalid(
                "workspace.default_mode must be branch or worktree".into(),
            ));
        }
        if self.policy.max_attempts == 0
            || self.policy.timeout_secs == 0
            || self.policy.context_bytes == 0
            || self.policy.output_bytes == 0
            || self.policy.token_budget == 0
        {
            return Err(Error::Invalid("Policy limits must be positive".into()));
        }
        for model in [&self.models.fast, &self.models.deep] {
            if !matches!(model.transport.as_str(), "acp" | "openai") || model.max_output_tokens == 0
            {
                return Err(Error::Invalid(
                    "Invalid model transport or output limit".into(),
                ));
            }
            if !model.endpoint.is_empty() {
                validate_endpoint(&model.endpoint)?;
            }
        }
        Ok(())
    }
    pub fn model(&self, tier: crate::domain::Tier) -> &Model {
        match tier {
            crate::domain::Tier::Fast => &self.models.fast,
            crate::domain::Tier::Deep => &self.models.deep,
        }
    }
}

pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    let url = reqwest::Url::parse(endpoint)
        .map_err(|_| Error::Invalid("Invalid API endpoint URL".into()))?;
    let loopback = matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid("Endpoint credentials, query strings and fragments are prohibited; use the configured credential environment variable".into()));
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return Err(Error::Invalid(
            "API endpoint must use HTTPS or loopback HTTP".into(),
        ));
    }
    Ok(())
}
