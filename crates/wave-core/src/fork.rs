use crate::{
    Error, Result,
    domain::Task,
    store::{Store, validate_id},
};

pub const MAX_REPLAY_BYTES: usize = 128 * 1024;
const DEFAULT_INSTRUCTION: &str = "Continue from where the previous conversation left off.";

pub async fn create(
    store: &Store,
    parent: &Task,
    new_id: String,
    instruction: Option<String>,
    agent: Option<String>,
) -> Result<Task> {
    validate_id(&parent.id)?;
    if parent.state.active() {
        return Err(Error::Conflict(
            "Wait for the task to finish before forking it".into(),
        ));
    }
    let mut task = Task::new(
        new_id,
        format!("Fork: {}", parent.title),
        parent.cost_ceiling_micros,
        parent.token_budget,
    );
    task.agent = agent.or_else(|| parent.agent.clone());
    task.forked_from = Some(parent.id.clone());
    let instruction = instruction
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| DEFAULT_INSTRUCTION.to_owned());
    task.prompt = format!(
        "{}\n\n---\nFollow-up:\n{instruction}",
        parent.prompt.trim_end()
    );
    task.follow_up = Some(instruction);
    task.verify = parent.verify.clone();
    task.tier = parent.tier;
    task.mode = parent.mode;
    task.sections = parent.sections.clone();
    task.adrs = parent.adrs.clone();
    task.require_red = parent.require_red;
    task.priority = parent.priority;
    store.insert(&task).await?;
    Ok(task)
}

pub async fn replay(store: &Store, parent_id: &str, max_bytes: usize) -> Result<String> {
    let parent = store.get(parent_id).await?;
    let mut messages: Vec<(&'static str, String)> = Vec::new();
    for event in store.events(parent_id).await? {
        let role = match event["kind"].as_str() {
            Some("user_message") => "user",
            Some("agent_summary") => "agent",
            _ => continue,
        };
        if let Some(text) = event["payload"].as_str() {
            messages.push((role, text.to_owned()));
        }
    }
    let pinned = format!("[user] {}\n", parent.prompt.trim());
    let budget = max_bytes.saturating_sub(pinned.len());
    let mut kept: Vec<String> = Vec::new();
    let mut used = 0;
    let mut omitted = 0;
    for (index, (role, text)) in messages.iter().enumerate().rev() {
        let line = format!("[{role}] {}\n", text.trim());
        if used + line.len() > budget {
            omitted = index + 1;
            break;
        }
        used += line.len();
        kept.push(line);
    }
    kept.reverse();
    let mut out = format!("Conversation so far (forked from {parent_id}):\n{pinned}");
    if omitted > 0 {
        out.push_str(&format!("[{omitted} earlier message(s) omitted]\n"));
    }
    for line in kept {
        out.push_str(&line);
    }
    out.push('\n');
    Ok(out)
}
