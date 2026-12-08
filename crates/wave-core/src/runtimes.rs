use crate::config::{EnvPolicy, Runtime};
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static [&'static str],
    pub pass_env: &'static [&'static str],
    pub auth_method: Option<&'static str>,
    pub auth_status: &'static [&'static str],
    pub login_hint: &'static str,
}

const PRESETS: &[Preset] = &[
    Preset {
        id: "claude",
        name: "Claude Code",
        command: &["npx", "--yes", "@agentclientprotocol/claude-agent-acp"],
        pass_env: &["ANTHROPIC_API_KEY"],
        auth_method: None,
        auth_status: &["claude", "auth", "status"],
        login_hint: "claude auth login",
    },
    Preset {
        id: "codex",
        name: "Codex",
        command: &["npx", "--yes", "@agentclientprotocol/codex-acp"],
        pass_env: &["OPENAI_API_KEY"],
        auth_method: None,
        auth_status: &["codex", "login", "status"],
        login_hint: "codex login",
    },
    Preset {
        id: "cursor",
        name: "Cursor Agent",
        command: &["cursor-agent", "acp"],
        pass_env: &["CURSOR_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "cursor-agent login",
    },
    Preset {
        id: "gemini",
        name: "Gemini CLI",
        command: &["gemini", "--acp"],
        pass_env: &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "gemini",
    },
    Preset {
        id: "copilot",
        name: "GitHub Copilot CLI",
        command: &["copilot", "--acp", "--stdio"],
        pass_env: &["GH_TOKEN", "GITHUB_TOKEN"],
        auth_method: Some("copilot-login"),
        auth_status: &[],
        login_hint: "copilot login",
    },
    Preset {
        id: "opencode",
        name: "OpenCode",
        command: &["opencode", "acp"],
        pass_env: &[],
        auth_method: None,
        auth_status: &[],
        login_hint: "opencode auth login",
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
    },
    Preset {
        id: "kimi",
        name: "Kimi CLI",
        command: &["kimi", "acp"],
        pass_env: &["KIMI_API_KEY"],
        auth_method: None,
        auth_status: &[],
        login_hint: "kimi",
    },
    Preset {
        id: "pi",
        name: "Pi",
        command: &["npx", "--yes", "pi-acp"],
        pass_env: &[],
        auth_method: None,
        auth_status: &[],
        login_hint: "pi",
    },
];

const ALIASES: &[(&str, &str)] = &[
    ("claude-code", "claude"),
    ("cursor-agent", "cursor"),
    ("gemini-cli", "gemini"),
    ("github-copilot", "copilot"),
    ("qwen-code", "qwen"),
    ("kimi-cli", "kimi"),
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
        }
    }
}
