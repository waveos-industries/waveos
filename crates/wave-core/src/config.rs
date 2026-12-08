use crate::{Error, Result, domain::WorkspaceMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub workspace: Workspace,
    pub policy: Policy,
    pub models: Models,
    pub runtimes: BTreeMap<String, Runtime>,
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
    pub default_mode: WorkspaceMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Acp,
    Openai,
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
    pub native_resume: bool,
    pub context_reminder_percent: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Models {
    pub fast: Model,
    pub deep: Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnvPolicy {
    Inherit,
    #[default]
    Filtered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    #[default]
    Direct,
    Pi,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Runtime {
    pub harness: Harness,
    pub provider: Option<String>,
    pub default_model: Option<String>,
    pub api_key_env: Option<String>,
    pub base_url: Option<String>,
    pub api: Option<String>,
    pub command: Vec<String>,
    pub env_policy: EnvPolicy,
    pub env: BTreeMap<String, String>,
    pub pass_env: Vec<String>,
    pub auth_method: Option<String>,
    pub auth_status: Vec<String>,
    pub model_flag: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedLaunch {
    pub pi: Option<crate::runtimes::PiSettings>,
    pub command: Vec<String>,
    pub model: String,
    pub env_policy: EnvPolicy,
    pub env: Vec<(String, String)>,
    pub pass_env: Vec<String>,
    pub auth_method: Option<String>,
}

impl ResolvedLaunch {
    pub fn prepare(&mut self, base: &Path) -> Result<()> {
        let Some(pi) = &self.pi else {
            return Ok(());
        };
        let directory = base.join("pi");
        crate::runtimes::write_pi_runtime(&directory, pi)?;
        self.env.push((
            "PI_CODING_AGENT_DIR".into(),
            directory.to_string_lossy().into_owned(),
        ));
        Ok(())
    }

    pub fn as_acp(&self) -> wave_acp::Launch<'_> {
        wave_acp::Launch {
            env_policy: match self.env_policy {
                EnvPolicy::Inherit => wave_acp::EnvPolicy::Inherit,
                EnvPolicy::Filtered => wave_acp::EnvPolicy::Filtered,
            },
            env: &self.env,
            pass_env: &self.pass_env,
            auth_method: self.auth_method.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Model {
    pub transport: Transport,
    pub name: String,
    pub runtime: String,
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
            default_mode: WorkspaceMode::Branch,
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
            native_resume: true,
            context_reminder_percent: 80,
        }
    }
}
impl Default for Model {
    fn default() -> Self {
        Self {
            transport: Transport::Acp,
            name: String::new(),
            runtime: String::new(),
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
        if self.policy.max_attempts == 0
            || self.policy.timeout_secs == 0
            || self.policy.context_bytes == 0
            || self.policy.output_bytes == 0
            || self.policy.token_budget == 0
        {
            return Err(Error::Invalid("Policy limits must be positive".into()));
        }
        for (id, runtime) in &self.runtimes {
            if id.trim().is_empty() || runtime.command.is_empty() {
                return Err(Error::Invalid(
                    "Runtime requires a non-empty id and command".into(),
                ));
            }
            if runtime.harness == Harness::Pi
                && runtime.provider.as_deref().is_none_or(str::is_empty)
            {
                return Err(Error::Invalid(format!(
                    "Runtime {id} uses the pi harness and needs a provider"
                )));
            }
            if let Some(flag) = &runtime.model_flag
                && runtime.command.iter().any(|part| {
                    part == flag || part == "-m" || part.starts_with(&format!("{flag}="))
                })
            {
                return Err(Error::Invalid(format!(
                    "Runtime {id} already sets a model in its command; remove it or drop model_flag"
                )));
            }
        }
        for model in [&self.models.fast, &self.models.deep] {
            if !model.runtime.is_empty() {
                if !model.command.is_empty() {
                    return Err(Error::Invalid(
                        "Model cannot set both runtime and command".into(),
                    ));
                }
                if self.resolve_runtime(&model.runtime).is_none() {
                    return Err(Error::Invalid(format!(
                        "Unknown runtime: {}",
                        model.runtime
                    )));
                }
            }
            if model.max_output_tokens == 0 {
                return Err(Error::Invalid("Model output limit must be positive".into()));
            }
            if !model.endpoint.is_empty() {
                validate_endpoint(&model.endpoint)?;
            }
        }
        Ok(())
    }
    pub fn resolve_runtime(&self, id: &str) -> Option<Runtime> {
        self.runtimes
            .get(id)
            .cloned()
            .or_else(|| crate::runtimes::preset(id).map(crate::runtimes::Preset::to_runtime))
    }
    pub fn launch(&self, model: &Model) -> ResolvedLaunch {
        match self.resolve_runtime(&model.runtime) {
            Some(runtime) if !model.runtime.is_empty() => {
                let mut command = runtime.command;
                let mut selected = model.name.clone();
                let pi = (runtime.harness == Harness::Pi).then(|| {
                    let chosen = if model.name.is_empty() {
                        runtime.default_model.clone().unwrap_or_default()
                    } else {
                        model.name.clone()
                    };
                    selected.clear();
                    crate::runtimes::PiSettings {
                        provider: runtime.provider.clone().unwrap_or_default(),
                        model: chosen,
                        api_key_env: runtime.api_key_env.clone(),
                        base_url: runtime.base_url.clone(),
                        api: runtime.api.clone(),
                    }
                });
                if let Some(flag) = runtime.model_flag.as_deref()
                    && !model.name.is_empty()
                    && !command.is_empty()
                {
                    command.splice(1..1, [flag.to_owned(), model.name.clone()]);
                    selected.clear();
                }
                ResolvedLaunch {
                    pi,
                    command,
                    model: selected,
                    env_policy: runtime.env_policy,
                    env: runtime
                        .env
                        .iter()
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect(),
                    pass_env: runtime.pass_env,
                    auth_method: runtime.auth_method,
                }
            }
            _ => ResolvedLaunch {
                pi: None,
                command: model.command.clone(),
                model: model.name.clone(),
                env_policy: EnvPolicy::Inherit,
                env: Vec::new(),
                pass_env: Vec::new(),
                auth_method: None,
            },
        }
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
