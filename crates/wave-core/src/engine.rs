use crate::{
    Error, Result,
    config::{Config, Transport},
    context::{compact, task_pack_in},
    domain::{Evidence, State, Task},
    process::run_command,
    provider::{self, Completion},
    redaction::Redactor,
    router::route,
    store::{Store, validate_id},
    workspace::{Lock, Workspace},
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone)]
pub struct Engine {
    root: PathBuf,
    config: Config,
    store: Store,
}

impl Engine {
    pub fn new(root: PathBuf, config: Config, store: Store) -> Self {
        Self {
            root,
            config,
            store,
        }
    }

    pub async fn run(&self, id: &str) -> Result<()> {
        validate_id(id)?;
        let _lock = Lock::acquire(&self.root.join(format!(".waveos/locks/task-{id}.lock")))?;
        let task = self.store.get(id).await?;
        if task.state.active() {
            self.store.settle_reserved(id).await?;
            self.store
                .transition(
                    id,
                    State::NeedsYou,
                    Some(
                        "Interrupted execution recovered; inspect workspace before approving"
                            .into(),
                    ),
                )
                .await?;
            return Ok(());
        }
        if task.state != State::Planned {
            return Err(Error::Invalid(format!(
                "Task is {:?}; approve NeedsYou before running",
                task.state
            )));
        }
        let cancel_path = self.root.join(format!(".waveos/cancel/{id}"));
        if cancel_path.exists() {
            std::fs::remove_file(&cancel_path)?;
        }
        self.store.clear_cancel(id);
        let mut redactor = Redactor::for_config(&self.config, &self.store).await?;
        let (result, canceled) = tokio::select! {
            result = self.execute(id, &mut redactor) => (result, false),
            _ = tokio::signal::ctrl_c() => (Err(Error::Invalid("Execution interrupted by signal".into())), false),
            _ = self.store.canceled(id) => (Err(Error::Invalid("Cancellation requested".into())), true),
            _ = wait_cancel_file(&cancel_path) => (Err(Error::Invalid("Cancellation requested".into())), true),
        };
        self.store.clear_cancel(id);
        if let Err(error) = result {
            self.store.settle_reserved(id).await?;
            let task = self.store.get(id).await?;
            if task.state != State::NeedsYou && task.state != State::Done {
                self.store
                    .transition(
                        id,
                        if canceled {
                            State::Canceled
                        } else {
                            State::NeedsYou
                        },
                        Some(redactor.redact(&error.to_string())),
                    )
                    .await?;
            }
        }
        Ok(())
    }

    async fn execute(&self, id: &str, redactor: &mut Redactor) -> Result<()> {
        let mut task = self.store.get(id).await?;
        for dependency in &task.dependencies {
            if self.store.get(dependency).await?.state != State::Done {
                return Err(Error::Invalid(format!(
                    "Dependency {dependency} is not Done"
                )));
            }
        }
        if task.verify.is_empty() {
            return Err(Error::Invalid(
                "Configure a verification command before running this task".into(),
            ));
        }
        self.store.transition(id, State::Slicing, None).await?;
        self.store.transition(id, State::Routing, None).await?;
        let tier = task.tier.unwrap_or_else(|| route(&task.prompt));
        let model = if let Some(agent) = &task.agent {
            let profile =
                self.store.document("agents", agent).await?.ok_or_else(|| {
                    Error::Invalid("Selected agent profile does not exist".into())
                })?;
            let model: crate::config::Model = serde_json::from_value(profile["model"].clone())?;
            let mut candidate = self.config.clone();
            candidate.models.deep = model.clone();
            candidate.validate()?;
            model
        } else {
            self.config.model(tier).clone()
        };
        if model.transport == Transport::Acp && self.config.policy.strict_budget {
            return Err(Error::Invalid("ACP does not guarantee a per-call spending ceiling. Use a bounded API provider, or explicitly set policy.strict_budget=false for advisory ACP execution".into()));
        }
        let mode = task.mode.unwrap_or(self.config.workspace.default_mode);
        let workspace = Workspace::acquire(&self.root, id, mode).await?;
        for dependency in &task.dependencies {
            let previous = self.store.get(dependency).await?;
            let path = previous
                .workspace
                .as_deref()
                .ok_or_else(|| Error::Invalid("Dependency has no verified workspace".into()))?;
            workspace
                .ensure_dependency_integrated(Path::new(path))
                .await?;
        }
        task = self.store.get(id).await?;
        task.tier = Some(tier);
        task.workspace = Some(workspace.path.to_string_lossy().into_owned());
        self.store.save(&task).await?;
        let has_baseline = self.store.has_evidence(id, "before", &task.verify).await?;
        if task.require_red.unwrap_or(self.config.policy.require_red) && !has_baseline {
            let evidence = self.verify(&task, &workspace, "before", redactor).await?;
            if evidence.exit_code == Some(0) {
                return Err(Error::Invalid("Baseline verification already passes; choose a test that detects missing behavior or explicitly disable require_red for this project".into()));
            }
        }
        self.store.transition(id, State::InProgress, None).await?;
        let mut feedback = String::new();
        loop {
            task = self.store.get(id).await?;
            if task.attempts >= self.config.policy.max_attempts {
                return Err(Error::Invalid(
                    "Attempt limit reached; review before approving another cycle".into(),
                ));
            }
            task.attempts += 1;
            let approved = std::mem::take(&mut task.approved_tools);
            task.permission_pending = None;
            self.store.save(&task).await?;
            let active_profile = self.store.active_profile_id().await?;
            let secrets = crate::extensions::secrets::SecretStore::system(&self.root);
            let extensions = crate::extensions::resolve::resolve_for_profile_with_secrets(
                &self.store,
                &active_profile,
                &secrets,
            )
            .await?;
            redactor.extend(extensions.secret_values.iter().cloned());
            redactor.extend(
                extensions
                    .secret_envs
                    .iter()
                    .filter_map(|name| std::env::var(name).ok()),
            );
            let pack = task_pack_in(
                &self.root,
                &workspace.path,
                &task,
                self.config.policy.context_bytes,
                redactor,
            )?;
            let skills_prompt = extensions.skills_prompt();
            let prompt = format!(
                "{pack}{skills_prompt}\nVerification command: {:?}\nPrevious verification:\n{feedback}",
                task.verify
            );
            if prompt.len() > self.config.policy.context_bytes {
                return Err(Error::Invalid(
                    "Context including feedback exceeds configured limit".into(),
                ));
            }
            let timeout = Duration::from_secs(self.config.policy.timeout_secs);
            let output = if model.transport == Transport::Acp {
                match self
                    .acp_stream(
                        id,
                        wave_acp::Request {
                            command: &model.command,
                            cwd: &workspace.path,
                            prompt: &prompt,
                            model: &model.name,
                            approved_tools: &approved,
                            mcp_servers: &extensions.mcp_servers,
                            timeout,
                            output_limit: self.config.policy.output_bytes,
                        },
                        redactor,
                    )
                    .await
                {
                    Ok(response) => {
                        self.store.record(id, "acp_session", &serde_json::json!({"session_id":response.session_id,"accounting":"unavailable_advisory_only","mcp_servers":extensions.mcp_servers.len(),"skills":extensions.skills.len()})).await?;
                        response.output
                    }
                    Err(AcpStreamError::Agent(wave_acp::Error::Permission { hash, title })) => {
                        let mut current = self.store.get(id).await?;
                        current.permission_pending = Some(hash.clone());
                        self.store.save(&current).await?;
                        return Err(Error::Invalid(format!(
                            "Tool permission required: {title}; approve exact hash {hash}"
                        )));
                    }
                    Err(AcpStreamError::Agent(error)) => {
                        return Err(Error::Invalid(error.to_string()));
                    }
                    Err(AcpStreamError::Persistence(error)) => return Err(error),
                }
            } else {
                let response = provider::complete(
                    &self.store,
                    id,
                    &model,
                    provider::EDIT_INSTRUCTIONS,
                    &prompt,
                    timeout,
                )
                .await?;
                let completion: Completion = serde_json::from_str(&response.text)?;
                provider::apply_changes(&workspace.path, &completion)?;
                completion.summary
            };
            let sanitized = redactor.redact(&output);
            self.store
                .record(
                    id,
                    "agent_summary",
                    &compact(&sanitized, self.config.policy.output_bytes),
                )
                .await?;
            self.store.transition(id, State::Verifying, None).await?;
            let evidence = self.verify(&task, &workspace, "after", redactor).await?;
            if evidence.exit_code == Some(0) {
                self.store.transition(id, State::Done, None).await?;
                return Ok(());
            }
            feedback = evidence.output;
            if task.attempts >= self.config.policy.max_attempts {
                return Err(Error::Invalid(format!(
                    "Verification failed {} times",
                    task.attempts
                )));
            }
            self.store.transition(id, State::InProgress, None).await?;
        }
    }

    async fn verify(
        &self,
        task: &Task,
        workspace: &Workspace,
        phase: &str,
        redactor: &Redactor,
    ) -> Result<Evidence> {
        let before = workspace.fingerprint().await?;
        let output = run_command(
            &task.verify,
            &workspace.path,
            Duration::from_secs(self.config.policy.timeout_secs),
            self.config.policy.output_bytes,
        )
        .await?;
        let after = workspace.fingerprint().await?;
        let evidence = Evidence {
            task_id: task.id.clone(),
            attempt: task.attempts,
            phase: phase.into(),
            command: task.verify.clone(),
            cwd: workspace.path.to_string_lossy().into_owned(),
            exit_code: output.exit_code,
            output: redactor.redact(&output.output),
            fingerprint: after.clone(),
        };
        self.store.evidence(&evidence).await?;
        if before != after {
            return Err(Error::Invalid(
                "Verification changed repository contents; inspect the evidence before continuing"
                    .into(),
            ));
        }
        if evidence.exit_code.is_none()
            || evidence
                .exit_code
                .is_some_and(|code| code == 126 || code == 127)
        {
            return Err(Error::Invalid(
                "Verification did not execute normally".into(),
            ));
        }
        Ok(evidence)
    }

    async fn acp_stream(
        &self,
        id: &str,
        request: wave_acp::Request<'_>,
        redactor: &Redactor,
    ) -> std::result::Result<wave_acp::Response, AcpStreamError> {
        let (sender, mut updates) = tokio::sync::mpsc::channel(64);
        let operation = wave_acp::run_with_updates(request, sender);
        tokio::pin!(operation);
        let mut chunks = ChunkBuffer::new(self.config.policy.output_bytes);
        loop {
            let deadline = chunks.deadline();
            tokio::select! {
                result = &mut operation => {
                    while let Ok(update) = updates.try_recv() {
                        self.persist_update(id, &update, &mut chunks, redactor)
                            .await
                            .map_err(AcpStreamError::Persistence)?;
                    }
                    self.flush_chunks(id, &mut chunks, redactor)
                        .await
                        .map_err(AcpStreamError::Persistence)?;
                    return result.map_err(AcpStreamError::Agent);
                },
                Some(update) = updates.recv() => {
                    self.persist_update(id, &update, &mut chunks, redactor)
                        .await
                        .map_err(AcpStreamError::Persistence)?;
                },
                _ = tokio::time::sleep_until(deadline.unwrap_or_else(tokio::time::Instant::now)),
                    if deadline.is_some() => {
                    self.flush_chunks(id, &mut chunks, redactor)
                        .await
                        .map_err(AcpStreamError::Persistence)?;
                },
            }
        }
    }

    async fn persist_update(
        &self,
        id: &str,
        update: &serde_json::Value,
        chunks: &mut ChunkBuffer,
        redactor: &Redactor,
    ) -> Result<()> {
        let kind = update
            .get("sessionUpdate")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if kind == "agent_message_chunk" {
            if let Some(text) = update
                .pointer("/content/text")
                .and_then(serde_json::Value::as_str)
            {
                if chunks.would_overflow(text) {
                    self.flush_chunks(id, chunks, redactor).await?;
                }
                chunks.push(text);
                if chunks.full() {
                    self.flush_chunks(id, chunks, redactor).await?;
                }
            }
        } else if matches!(kind, "tool_call" | "tool_call_update") {
            self.flush_chunks(id, chunks, redactor).await?;
            let title = update
                .get("title")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Ferramenta em execução");
            self.store
                .record(id, "tool_activity", &compact(&redactor.redact(title), 1000))
                .await?;
        }
        Ok(())
    }

    async fn flush_chunks(
        &self,
        id: &str,
        chunks: &mut ChunkBuffer,
        redactor: &Redactor,
    ) -> Result<()> {
        if let Some(text) = chunks.take() {
            let text = compact(&redactor.redact(&text), self.config.policy.output_bytes);
            self.store.record(id, "agent_chunk", &text).await?;
        }
        Ok(())
    }

    pub async fn approve(
        &self,
        id: &str,
        permission: Option<String>,
        extra_micros: u64,
        extra_tokens: u64,
    ) -> Result<()> {
        validate_id(id)?;
        let _lock = Lock::acquire(&self.root.join(format!(".waveos/locks/task-{id}.lock")))?;
        let mut task = self.store.get(id).await?;
        if task.state != State::NeedsYou {
            return Err(Error::Invalid("Only NeedsYou tasks can be approved".into()));
        }
        if let Some(pending) = &task.permission_pending {
            if permission.as_ref() != Some(pending) {
                return Err(Error::Invalid(
                    "Approve the exact pending tool hash with --permission".into(),
                ));
            }
            task.approved_tools.push(pending.clone());
            task.permission_pending = None;
        } else if permission.is_some() {
            return Err(Error::Invalid("Task has no pending tool permission".into()));
        }
        task.cost_ceiling_micros = task
            .cost_ceiling_micros
            .checked_add(extra_micros)
            .ok_or_else(|| Error::Invalid("Budget overflow".into()))?;
        task.token_budget = task
            .token_budget
            .checked_add(extra_tokens)
            .ok_or_else(|| Error::Invalid("Token budget overflow".into()))?;
        task.attempts = 0;
        self.store.save(&task).await?;
        self.store.record(id, "approval", &serde_json::json!({"permission":permission,"extra_micros":extra_micros,"extra_tokens":extra_tokens})).await?;
        self.store.transition(id, State::Planned, None).await?;
        Ok(())
    }

    pub async fn recover(&self) -> Result<usize> {
        let mut recovered = 0;
        for id in self.store.active_ids().await? {
            let lock = Lock::acquire(&self.root.join(format!(".waveos/locks/task-{id}.lock")));
            let Ok(_lock) = lock else {
                continue;
            };
            let current = self.store.get(&id).await?;
            if !current.state.active() {
                continue;
            }
            self.store.settle_reserved(&id).await?;
            self.store
                .transition(
                    &id,
                    State::NeedsYou,
                    Some(
                        "Interrupted execution recovered; inspect workspace before approving"
                            .into(),
                    ),
                )
                .await?;
            recovered += 1;
        }
        Ok(recovered)
    }
}

const CROSS_PROCESS_CANCEL_POLL: Duration = Duration::from_millis(250);
const CHUNK_FLUSH_BYTES: usize = 4096;
const CHUNK_FLUSH_INTERVAL: Duration = Duration::from_millis(250);

struct ChunkBuffer {
    text: String,
    limit: usize,
    started: Option<tokio::time::Instant>,
}

impl ChunkBuffer {
    fn new(output_bytes: usize) -> Self {
        Self {
            text: String::new(),
            limit: CHUNK_FLUSH_BYTES.min(output_bytes).max(1),
            started: None,
        }
    }

    fn would_overflow(&self, next: &str) -> bool {
        !self.text.is_empty() && self.text.len() + next.len() > self.limit
    }

    fn push(&mut self, text: &str) {
        if self.text.is_empty() {
            self.started = Some(tokio::time::Instant::now());
        }
        self.text.push_str(text);
    }

    fn full(&self) -> bool {
        self.text.len() >= self.limit
    }

    fn deadline(&self) -> Option<tokio::time::Instant> {
        self.started.map(|started| started + CHUNK_FLUSH_INTERVAL)
    }

    fn take(&mut self) -> Option<String> {
        self.started = None;
        (!self.text.is_empty()).then(|| std::mem::take(&mut self.text))
    }
}

enum AcpStreamError {
    Agent(wave_acp::Error),
    Persistence(Error),
}

async fn wait_cancel_file(path: &Path) {
    let mut interval = tokio::time::interval(CROSS_PROCESS_CANCEL_POLL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        if tokio::fs::try_exists(path).await.unwrap_or(false) {
            return;
        }
    }
}
