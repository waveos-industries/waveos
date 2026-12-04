use crate::{
    Error, Result,
    config::Config,
    domain::{State, Task, Tier},
    provider,
    store::{Store, validate_id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub prd: String,
    pub specification: String,
    pub tasks: Vec<PlannedTask>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedTask {
    pub id: String,
    pub title: String,
    pub prompt: String,
    #[serde(default)]
    pub sections: Vec<String>,
    #[serde(default)]
    pub context_files: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    pub verify: Vec<String>,
}

impl Plan {
    pub fn validate(&self) -> Result<()> {
        if self.tasks.is_empty()
            || self.prd.trim().is_empty()
            || self.specification.trim().is_empty()
        {
            return Err(Error::Invalid(
                "Plan requires PRD, specification and tasks".into(),
            ));
        }
        let mut tasks = HashMap::new();
        for task in &self.tasks {
            validate_id(&task.id)?;
            if task.title.trim().is_empty()
                || task.prompt.trim().is_empty()
                || task.verify.is_empty()
                || task.verify[0].trim().is_empty()
            {
                return Err(Error::Invalid(
                    "Every planned task requires title, prompt and verification command".into(),
                ));
            }
            if tasks.insert(task.id.as_str(), task).is_some() {
                return Err(Error::Invalid("Duplicate task IDs".into()));
            }
            crate::context::slice(&self.specification, &task.sections)?;
        }
        let mut done = HashSet::new();
        loop {
            let before = done.len();
            for task in &self.tasks {
                for dependency in &task.dependencies {
                    if !tasks.contains_key(dependency.as_str()) {
                        return Err(Error::Invalid(format!("Unknown dependency: {dependency}")));
                    }
                }
                if task.dependencies.iter().all(|id| done.contains(id)) {
                    done.insert(task.id.clone());
                }
            }
            if done.len() == self.tasks.len() {
                return Ok(());
            }
            if done.len() == before {
                return Err(Error::Invalid("Task dependency cycle".into()));
            }
        }
    }
}

pub async fn import(root: &Path, store: &Store, config: &Config, plan: &Plan) -> Result<()> {
    plan.validate()?;
    let _lock = crate::workspace::Lock::acquire(&root.join(".waveos/locks/plan.lock"))?;
    if root.join(".waveos/spec.md").exists() || root.join(".waveos/prd.md").exists() {
        return Err(Error::Invalid("A plan already exists; preserve or archive its PRD and specification before importing another".into()));
    }
    let mut tasks = Vec::new();
    for item in &plan.tasks {
        let mut task = Task::new(
            item.id.clone(),
            item.title.clone(),
            config.policy.cost_ceiling_micros,
            config.policy.token_budget,
        );
        task.state = State::NeedsYou;
        task.reason=Some("Review the planned verification command and acceptance criteria, then approve this task".into());
        task.prompt = item.prompt.clone();
        task.sections = item.sections.clone();
        task.adrs = item.context_files.clone();
        task.dependencies = item.dependencies.clone();
        task.verify = item.verify.clone();
        tasks.push(task);
    }
    store.insert_batch(&tasks).await?;
    std::fs::write(root.join(".waveos/prd.md"), &plan.prd)?;
    std::fs::write(root.join(".waveos/spec.md"), &plan.specification)?;
    crate::project::export_tasks(root, store).await
}

pub async fn generate(
    root: &Path,
    store: &Store,
    config: &Config,
    objective: &str,
) -> Result<Plan> {
    if root.join(".waveos/spec.md").exists() || root.join(".waveos/prd.md").exists() {
        return Err(Error::Invalid(
            "A plan already exists; archive it before generating another".into(),
        ));
    }
    let model = config.model(Tier::Deep);
    if model.transport != crate::config::Transport::Openai {
        return Err(Error::Invalid("Automatic planning requires the bounded openai transport; alternatively import a JSON plan with --from".into()));
    }
    let id = format!(
        "PLAN-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| Error::Invalid(e.to_string()))?
            .as_nanos()
    );
    let _task_lock =
        crate::workspace::Lock::acquire(&root.join(format!(".waveos/locks/task-{id}.lock")))?;
    let mut task = Task::new(
        id.clone(),
        objective.into(),
        config.policy.cost_ceiling_micros,
        config.policy.token_budget,
    );
    if objective.trim().is_empty() {
        return Err(Error::Invalid("Planning objective cannot be empty".into()));
    }
    task.tier = Some(Tier::Deep);
    store.insert(&task).await?;
    store.transition(&id, State::Slicing, None).await?;
    store.transition(&id, State::Routing, None).await?;
    store.transition(&id, State::InProgress, None).await?;
    let system = "Return JSON only: {prd: string, specification: string, tasks: [{id: string, title: string, prompt: string, sections: string[], context_files: string[], dependencies: string[], verify: string[]}]}. Decompose the objective into small tasks with an acyclic dependency graph. Include explicit acceptance criteria in each prompt. Use <!-- section: name --> anchors in specification and reference them in sections. Verification is an argv array, never an implicit shell string. Never invent existing repository files; context_files must refer only to files supplied by the user. Do not include secrets.";
    let result = provider::complete(
        store,
        &id,
        model,
        system,
        objective,
        Duration::from_secs(config.policy.timeout_secs),
    )
    .await;
    match result {
        Ok(response) => {
            let parsed = serde_json::from_str::<Plan>(&response.text)
                .map_err(Error::from)
                .and_then(|plan| {
                    plan.validate()?;
                    if plan.tasks.iter().any(|task| !task.context_files.is_empty()) {
                        return Err(Error::Invalid("Generated plans cannot select local context files; add reviewed files explicitly with wave task set --context".into()));
                    }
                    Ok(plan)
                });
            match parsed {
                Ok(plan) => {
                    store.transition(&id, State::Verifying, None).await?;
                    store.record(&id, "plan_validated", &plan).await?;
                    store.transition(&id, State::Done, None).await?;
                    Ok(plan)
                }
                Err(error) => {
                    store
                        .transition(&id, State::NeedsYou, Some(error.to_string()))
                        .await?;
                    Err(error)
                }
            }
        }
        Err(error) => {
            store
                .transition(&id, State::NeedsYou, Some(error.to_string()))
                .await?;
            Err(error)
        }
    }
}
