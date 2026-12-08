use crate::{
    Error, Result,
    config::{EnvPolicy, Harness, Runtime},
};
use serde::Serialize;
use serde_json::json;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static [&'static str],
    pub pass_env: &'static [&'static str],
    pub auth_method: Option<&'static str>,
    pub auth_status: &'static [&'static str],
    pub login_hint: &'static str,
    pub model_flag: Option<&'static str>,
    pub pi: Option<PiPreset>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PiPreset {
    pub provider: &'static str,
    pub default_model: &'static str,
    pub api_key_env: &'static str,
}

#[derive(Debug, Clone)]
pub struct PiSettings {
    pub provider: String,
    pub model: String,
    pub api_key_env: Option<String>,
    pub base_url: Option<String>,
    pub api: Option<String>,
}

#[cfg(target_os = "linux")]
const ANTIGRAVITY_COMMAND: &[&str] = &["agy_acp_server.par", "--uid="];
#[cfg(target_os = "windows")]
const ANTIGRAVITY_COMMAND: &[&str] = &["agy_acp_server.exe"];
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
const ANTIGRAVITY_COMMAND: &[&str] = &["agy_acp_server.par"];

const PRESETS: &[Preset] = &[
    Preset {
        id: "claude",
        name: "Claude Code",
        command: &["npx", "--yes", "@agentclientprotocol/claude-agent-acp"],
        pass_env: &["ANTHROPIC_API_KEY"],
        auth_method: None,
        auth_status: &["claude", "auth", "status"],
        login_hint: "claude auth login",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "codex",
        name: "Codex",
        command: &["npx", "--yes", "@agentclientprotocol/codex-acp"],
        pass_env: &["OPENAI_API_KEY"],
        auth_method: None,
        auth_status: &["codex", "login", "status"],
        login_hint: "codex login",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "cursor",
        name: "Cursor Agent",
        command: &["cursor-agent", "acp"],
        pass_env: &["CURSOR_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "cursor-agent login",
        model_flag: Some("--model"),
        pi: None,
    },
    Preset {
        id: "gemini",
        name: "Gemini CLI",
        command: &["gemini", "--acp"],
        pass_env: &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "gemini",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "copilot",
        name: "GitHub Copilot CLI",
        command: &["copilot", "--acp", "--stdio"],
        pass_env: &["GH_TOKEN", "GITHUB_TOKEN"],
        auth_method: Some("copilot-login"),
        auth_status: &[],
        login_hint: "copilot login",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "opencode",
        name: "OpenCode",
        command: &["opencode", "acp"],
        pass_env: &[],
        auth_method: None,
        auth_status: &[],
        login_hint: "opencode auth login",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "qwen",
        name: "Qwen Code",
        command: &[
            "npx",
            "--yes",
            "@qwen-code/qwen-code",
            "--acp",
            "--experimental-skills",
        ],
        pass_env: &["OPENAI_API_KEY", "DASHSCOPE_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "qwen",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "kimi",
        name: "Kimi CLI",
        command: &["kimi", "acp"],
        pass_env: &["KIMI_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "kimi",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "pi",
        name: "Pi",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &[],
        auth_method: None,
        auth_status: &[],
        login_hint: "pi",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "antigravity",
        name: "Google Antigravity",
        command: ANTIGRAVITY_COMMAND,
        pass_env: &[],
        auth_method: Some("oauth-personal"),
        auth_status: &[],
        login_hint: "agy",
        model_flag: None,
        pi: None,
    },
    Preset {
        id: "openrouter",
        name: "OpenRouter",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &["OPENROUTER_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "OPENROUTER_API_KEY",
        model_flag: None,
        pi: Some(PiPreset {
            provider: "openrouter",
            default_model: "openai/gpt-5.4",
            api_key_env: "OPENROUTER_API_KEY",
        }),
    },
    Preset {
        id: "vercel",
        name: "Vercel AI Gateway",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &["AI_GATEWAY_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "AI_GATEWAY_API_KEY",
        model_flag: None,
        pi: Some(PiPreset {
            provider: "vercel-ai-gateway",
            default_model: "anthropic/claude-opus-4-7",
            api_key_env: "AI_GATEWAY_API_KEY",
        }),
    },
    Preset {
        id: "xai",
        name: "xAI",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &["XAI_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "XAI_API_KEY",
        model_flag: None,
        pi: Some(PiPreset {
            provider: "xai",
            default_model: "grok-4-fast-non-reasoning",
            api_key_env: "XAI_API_KEY",
        }),
    },
    Preset {
        id: "zai",
        name: "z.ai",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &["ZAI_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "ZAI_API_KEY",
        model_flag: None,
        pi: Some(PiPreset {
            provider: "zai",
            default_model: "glm-4.6",
            api_key_env: "ZAI_API_KEY",
        }),
    },
    Preset {
        id: "moonshot",
        name: "Moonshot / Kimi",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &["KIMI_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "KIMI_API_KEY",
        model_flag: None,
        pi: Some(PiPreset {
            provider: "kimi-coding",
            default_model: "kimi-k2-thinking",
            api_key_env: "KIMI_API_KEY",
        }),
    },
];

const ALIASES: &[(&str, &str)] = &[
    ("claude-code", "claude"),
    ("cursor-agent", "cursor"),
    ("gemini-cli", "gemini"),
    ("github-copilot", "copilot"),
    ("qwen-code", "qwen"),
    ("kimi-cli", "kimi"),
    ("agy", "antigravity"),
    ("vercel-ai-gateway", "vercel"),
];

pub fn presets() -> &'static [Preset] {
    PRESETS
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    let canonical = ALIASES
        .iter()
        .find_map(|(alias, target)| (*alias == id).then_some(*target))
        .unwrap_or(id);
    PRESETS.iter().find(|preset| preset.id == canonical)
}

impl Preset {
    pub fn to_runtime(&self) -> Runtime {
        Runtime {
            command: self.command.iter().map(|part| (*part).to_owned()).collect(),
            env_policy: EnvPolicy::Filtered,
            env: Default::default(),
            pass_env: self
                .pass_env
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            auth_method: self.auth_method.map(str::to_owned),
            auth_status: self
                .auth_status
                .iter()
                .map(|part| (*part).to_owned())
                .collect(),
            model_flag: self.model_flag.map(str::to_owned),
            harness: if self.pi.is_some() {
                Harness::Pi
            } else {
                Harness::Direct
            },
            provider: self.pi.map(|pi| pi.provider.to_owned()),
            default_model: self.pi.map(|pi| pi.default_model.to_owned()),
            api_key_env: self.pi.map(|pi| pi.api_key_env.to_owned()),
            base_url: None,
            api: None,
        }
    }
}

pub fn write_pi_runtime(directory: &Path, settings: &PiSettings) -> Result<()> {
    if settings.provider.trim().is_empty() {
        return Err(Error::Invalid("Pi runtime requires a provider".into()));
    }
    if settings.model.trim().is_empty() {
        return Err(Error::Invalid(
            "Pi runtime requires a model; set the model name or a runtime default_model".into(),
        ));
    }
    std::fs::create_dir_all(directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))?;
    }
    let mut provider = serde_json::Map::new();
    if let Some(url) = settings.base_url.as_deref().filter(|v| !v.is_empty()) {
        provider.insert("baseUrl".into(), json!(url));
    }
    if let Some(api) = settings.api.as_deref().filter(|v| !v.is_empty()) {
        provider.insert("api".into(), json!(api));
    }
    if let Some(env) = settings.api_key_env.as_deref().filter(|v| !v.is_empty()) {
        provider.insert("apiKey".into(), json!(format!("${env}")));
    }
    provider.insert("models".into(), json!([{"id": settings.model}]));
    write_private(
        &directory.join("settings.json"),
        &json!({
            "defaultProvider": settings.provider,
            "defaultModel": settings.model,
            "enabledModels": [settings.model],
        }),
    )?;
    write_private(
        &directory.join("models.json"),
        &json!({"providers": {settings.provider.clone(): provider}}),
    )
}

fn write_private(path: &Path, value: &serde_json::Value) -> Result<()> {
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
