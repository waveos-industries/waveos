use crate::{
    Error, Result,
    context::{is_protected, project_file},
    domain::WorkspaceMode,
    store::validate_id,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const HARD_MAX_ITERATIONS: u32 = 20;

fn default_iterations() -> u32 {
    3
}

fn default_failures() -> u32 {
    2
}

fn default_true() -> bool {
    true
}

fn default_schema() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoopDefinition {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub verify: Vec<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub reviewer: Option<String>,
    #[serde(default = "default_true")]
    pub human_approval: bool,
    #[serde(default = "default_iterations")]
    pub max_iterations: u32,
    #[serde(default = "default_failures")]
    pub max_failures: u32,
    pub cost_ceiling_micros: u64,
    pub token_budget: u64,
    #[serde(default)]
    pub context: Vec<String>,
    #[serde(default)]
    pub mode: Option<WorkspaceMode>,
}

impl LoopDefinition {
    pub fn new(
        id: &str,
        name: &str,
        prompt: &str,
        verify: Vec<String>,
        cost_ceiling_micros: u64,
        token_budget: u64,
    ) -> Self {
        Self {
            schema_version: default_schema(),
            id: id.to_owned(),
            name: name.to_owned(),
            prompt: prompt.to_owned(),
            verify,
            agent: None,
            reviewer: None,
            human_approval: true,
            max_iterations: default_iterations(),
            max_failures: default_failures(),
            cost_ceiling_micros,
            token_budget,
            context: Vec::new(),
            mode: None,
        }
    }

    pub fn validate(&self, root: &Path) -> Result<()> {
        validate_id(&self.id)?;
        let invalid = |message: &str| Err(Error::Invalid(message.to_owned()));
        if self.schema_version != 1 {
            return invalid("Unsupported Loop schema version");
        }
        if self.name.trim().is_empty() || self.prompt.trim().is_empty() {
            return invalid("Loop name and prompt are required");
        }
        if self
            .verify
            .first()
            .is_none_or(|part| part.trim().is_empty())
        {
            return invalid("Loop verification must be a non-empty argument list");
        }
        if !(1..=HARD_MAX_ITERATIONS).contains(&self.max_iterations) {
            return invalid("max_iterations must be between 1 and 20");
        }
        if !(1..=HARD_MAX_ITERATIONS).contains(&self.max_failures) {
            return invalid("max_failures must be between 1 and 20");
        }
        let range = 1..=i64::MAX as u64;
        if !range.contains(&self.cost_ceiling_micros) || !range.contains(&self.token_budget) {
            return invalid("Loop cost and token ceilings must be positive");
        }
        if !self.human_approval && self.reviewer.is_none() {
            return invalid("A Loop without human approval needs a reviewer agent");
        }
        for reference in &self.context {
            let path = Path::new(reference);
            if is_protected(path) || project_file(root, path).is_err() {
                return Err(Error::Invalid(format!(
                    "Loop context file is unavailable or protected: {reference}"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopRevision {
    pub revision: u64,
    pub digest: String,
    pub created_at: String,
    #[serde(flatten)]
    pub definition: LoopDefinition,
}
