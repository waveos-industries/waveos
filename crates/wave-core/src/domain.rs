use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    #[default]
    Medium,
    High,
    Urgent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Fast,
    Deep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceMode {
    #[default]
    Branch,
    Worktree,
}

impl std::str::FromStr for WorkspaceMode {
    type Err = crate::Error;

    fn from_str(value: &str) -> crate::Result<Self> {
        match value {
            "branch" => Ok(Self::Branch),
            "worktree" => Ok(Self::Worktree),
            _ => Err(crate::Error::Invalid(
                "Mode must be branch or worktree".into(),
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Planned,
    Slicing,
    Routing,
    InProgress,
    Verifying,
    NeedsYou,
    Done,
    Canceled,
}

impl State {
    pub fn can_transition(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Planned, Self::Slicing)
                | (Self::Slicing, Self::Routing)
                | (Self::Routing, Self::InProgress)
                | (Self::InProgress, Self::Verifying)
                | (Self::Verifying, Self::InProgress | Self::Done)
                | (Self::NeedsYou, Self::Planned)
                | (
                    Self::Planned
                        | Self::Slicing
                        | Self::Routing
                        | Self::InProgress
                        | Self::Verifying,
                    Self::NeedsYou
                )
                | (
                    Self::Planned
                        | Self::Slicing
                        | Self::Routing
                        | Self::InProgress
                        | Self::Verifying
                        | Self::NeedsYou,
                    Self::Canceled
                )
        )
    }

    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Slicing | Self::Routing | Self::InProgress | Self::Verifying
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub state: State,
    pub sections: Vec<String>,
    pub adrs: Vec<String>,
    pub dependencies: Vec<String>,
    pub verify: Vec<String>,
    pub tier: Option<Tier>,
    pub mode: Option<WorkspaceMode>,
    pub cost_ceiling_micros: u64,
    pub token_budget: u64,
    pub spent_micros: u64,
    pub used_tokens: u64,
    pub attempts: u32,
    pub reason: Option<String>,
    pub workspace: Option<String>,
    #[serde(default)]
    pub approved_tools: Vec<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub require_red: Option<bool>,
    #[serde(default)]
    pub permission_pending: Option<String>,
    #[serde(default)]
    pub workspace_key: Option<String>,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub follow_up: Option<String>,
    #[serde(default)]
    pub forked_from: Option<String>,
    #[serde(default)]
    pub parked: bool,
}

impl Task {
    pub fn new(id: String, title: String, ceiling: u64, tokens: u64) -> Self {
        Self {
            prompt: title.clone(),
            id,
            title,
            state: State::Planned,
            sections: Vec::new(),
            adrs: Vec::new(),
            dependencies: Vec::new(),
            verify: Vec::new(),
            tier: None,
            mode: None,
            cost_ceiling_micros: ceiling,
            token_budget: tokens,
            spent_micros: 0,
            used_tokens: 0,
            attempts: 0,
            reason: None,
            workspace: None,
            approved_tools: Vec::new(),
            archived: false,
            agent: None,
            require_red: None,
            permission_pending: None,
            workspace_key: None,
            priority: Priority::Medium,
            follow_up: None,
            forked_from: None,
            parked: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Evidence {
    pub task_id: String,
    pub attempt: u32,
    pub phase: String,
    pub command: Vec<String>,
    pub cwd: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub fingerprint: String,
}
