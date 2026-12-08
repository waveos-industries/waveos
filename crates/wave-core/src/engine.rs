use crate::{
    Error, Result,
    agents::{AgentService, ResolvedAgent},
    clock::{Clock, SystemClock},
    config::{Config, Transport},
    connections::ConnectionService,
    context::{compact, task_pack_parts_in},
    delegation::DelegationService,
    domain::{Evidence, State, Task},
    process::run_command,
    provider::{self, Completion},
    redaction::Redactor,
    router::route,
    runs::{Run, RunOutcome, RunService},
    sessions::{ProviderSession, SessionService, TurnInput},
    store::{Store, validate_id},
    supervision::{Activity, Heartbeat, LeaseService, RecoveryService, Timing},
    workspace::{Lock, Workspace},
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[derive(Clone)]
pub struct Engine {
    root: PathBuf,
    config: Config,
    store: Store,
    clock: Arc<dyn Clock>,
    timing: Timing,
    activity: Activity,
}

const CAPACITY_REMINDER: &str = "Context is nearing capacity. Preserve durable facts, current work, and the next concrete step in files or notes before the agent compacts.\n\n";

impl Engine {
    pub fn new(root: PathBuf, config: Config, store: Store) -> Self {
        Self {
            root,
            config,
            store,
            clock: Arc::new(SystemClock),
            timing: Timing::default(),
            activity: Activity::default(),
        }
    }

    pub fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    fn recovery(&self) -> RecoveryService {
        RecoveryService::new(self.root.clone(), self.store.clone(), self.clock.clone())
    }

    pub async fn run(&self, id: &str) -> Result<()> {
        let request = format!("engine-{}", crate::security::random_token()?);
        self.run_request(id, &request).await?;
        Ok(())
    }

    pub async fn run_request(&self, id: &str, request_id: &str) -> Result<Option<Run>> {
        validate_id(id)?;
        let _lock = Lock::acquire(&self.root.join(format!(".waveos/locks/task-{id}.lock")))?;
        let task = self.store.get(id).await?;
        let runs = RunService::new(self.store.clone());
        if let Some(previous) = runs.find(id, request_id).await?
            && previous.outcome.is_some()
        {
            return Ok(Some(previous));
        }
        if task.state.active() {
            let interrupted = runs.active(id).await?;
            self.recovery().settle_interrupted(id).await?;
            return match interrupted {
                Some(run) => Ok(Some(runs.get(&run.id).await?)),
                None => Ok(None),
            };
        }
        self.recovery().settle_interrupted(id).await?;
        if task.state != State::Planned {
            return Err(Error::Invalid(format!(
                "Task is {:?}; approve NeedsYou before running",
                task.state
            )));
        }
        DelegationService::new(self.root.clone(), self.store.clone())
            .refuse_orphan(id)
            .await?;
        let run = runs.start(id, request_id).await?;
        let leases = LeaseService::new(self.store.clone(), self.clock.clone(), self.timing);
        let owner = format!("pid-{}", std::process::id());
        let grant = leases.claim(&run.id, &owner).await?;
        let worker = Engine {
            store: leases.fenced(&grant.proof),
            activity: Activity::default(),
            ..self.clone()
        };
        let heartbeat =
            Heartbeat::start(leases.clone(), grant.proof.clone(), worker.activity.clone());
        worker.supervise(id, &run.id, heartbeat).await?;
        leases.release(&grant.proof).await?;
        Ok(Some(runs.get(&run.id).await?))
    }

    async fn supervise(&self, id: &str, run_id: &str, mut heartbeat: Heartbeat) -> Result<()> {
        let cancel_path = self.root.join(format!(".waveos/cancel/{id}"));
        if cancel_path.exists() {
            std::fs::remove_file(&cancel_path)?;
        }
        self.store.clear_cancel(id);
        let mut redactor = Redactor::for_config(&self.config, &self.store).await?;
        let (result, canceled) = tokio::select! {
            result = self.execute(id, run_id, &mut redactor) => (result, false),
            _ = heartbeat.lost() => return Err(Error::Conflict("This worker no longer owns the run".into())),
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
        let outcome = match self.store.get(id).await?.state {
            State::Done => RunOutcome::Done,
            State::Canceled => RunOutcome::Canceled,
            _ => RunOutcome::Failed,
        };
        RunService::new(self.store.clone())
            .finish(run_id, outcome)
            .await
    }

    async fn execute(&self, id: &str, run_id: &str, redactor: &mut Redactor) -> Result<()> {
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
        let active_profile = self.store.active_profile_id().await?;
        let agent = match &task.agent {
            Some(agent) => Some(
                AgentService::new(self.store.clone())
                    .resolve(&active_profile, agent, &self.config)
                    .await?,
            ),
            None => None,
        };
        let model = agent
            .as_ref()
            .map_or_else(|| self.config.model(tier).clone(), |a| a.model.clone());
        let max_attempts = agent
            .as_ref()
            .map_or(self.config.policy.max_attempts, |a| a.policy.max_attempts);
        let timeout_secs = agent
            .as_ref()
            .map_or(self.config.policy.timeout_secs, |a| a.policy.timeout_secs);
        if model.transport == Transport::Acp && self.config.policy.strict_budget {
            return Err(Error::Invalid("ACP does not guarantee a per-call spending ceiling. Use a bounded API provider, or explicitly set policy.strict_budget=false for advisory ACP execution".into()));
        }
        let mode = task.mode.unwrap_or(self.config.workspace.default_mode);
        let workspace_key = task.workspace_key.clone().unwrap_or_else(|| id.to_owned());
        let workspace = Workspace::acquire(&self.root, &workspace_key, mode).await?;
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
        let mut snapshot = serde_json::json!({
            "schema_version": 1,
            "tier": tier,
            "mode": mode,
            "model": model,
            "verify": task.verify,
            "policy": self.config.policy,
            "agent": agent,
        });
        redactor.redact_json(&mut snapshot);
        RunService::new(self.store.clone())
            .annotate(run_id, &snapshot, &workspace.path.to_string_lossy())
            .await?;
        let memory = crate::memory::context(
            &self.store,
            &crate::memory::MemoryScope::project(&active_profile),
        )
        .await?;
        let guidance = agent.as_ref().map_or_else(String::new, agent_guidance) + &memory;
        let secrets = crate::extensions::secrets::SecretStore::system(&self.root);
        let mut pinned_skills = None;
        let sessions = SessionService::new(self.store.clone());
        let has_baseline = self.store.has_evidence(id, "before", &task.verify).await?;
        let require_red = task.require_red.unwrap_or(self.config.policy.require_red);
        if require_red && !has_baseline {
            let evidence = self.verify(&task, &workspace, "before", redactor).await?;
            if evidence.exit_code == Some(0) {
                return Err(Error::Invalid("Baseline verification already passes; choose a test that detects missing behavior or explicitly disable require_red for this project".into()));
            }
        }
        let initial_fingerprint = workspace.fingerprint().await?;
        self.store.transition(id, State::InProgress, None).await?;
        let mut feedback = String::new();
        let mut resumable_session: Option<String> = None;
        let mut remind_capacity = false;
        let mut pending_follow_up = task.follow_up.clone();
        let mut previous_signatures = std::collections::BTreeMap::<String, String>::new();
        if pending_follow_up.is_some()
            && model.transport == Transport::Acp
            && self.config.policy.native_resume
            && let Some(native) = sessions.latest_native(id).await?
        {
            let same_workspace =
                native.workspace.as_deref() == Some(workspace.path.to_string_lossy().as_ref());
            let same_model = native
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.get("model"))
                == serde_json::to_value(&model).ok().as_ref();
            if same_workspace && same_model {
                resumable_session = Some(native.provider_session_id);
                for event in self.store.events(id).await?.iter().rev() {
                    if event["kind"] == "context_signature" {
                        if let Ok(map) =
                            serde_json::from_value(event["payload"]["documents"].clone())
                        {
                            previous_signatures = map;
                        }
                        break;
                    }
                }
            }
        }
        let mut fork_source: Option<String> = None;
        let mut parent_session: Option<String> = None;
        let forked_parent = task.forked_from.clone();
        if let Some(parent_id) = &forked_parent
            && resumable_session.is_none()
            && model.transport == Transport::Acp
            && self.config.policy.native_resume
            && let Some(native) = sessions.latest_native(parent_id).await?
            && native
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.get("model"))
                == serde_json::to_value(&model).ok().as_ref()
        {
            fork_source = Some(native.provider_session_id);
            parent_session = Some(native.session_id);
            for event in self.store.events(parent_id).await?.iter().rev() {
                if event["kind"] == "context_signature" {
                    if let Ok(map) = serde_json::from_value(event["payload"]["documents"].clone()) {
                        previous_signatures = map;
                    }
                    break;
                }
            }
        }
        let mut replay_sent = false;
        let mut signatures_recorded = false;
        loop {
            task = self.store.get(id).await?;
            if task.attempts >= max_attempts {
                return Err(Error::Invalid(
                    "Attempt limit reached; review before approving another cycle".into(),
                ));
            }
            task.attempts += 1;
            task.follow_up = None;
            let approved = std::mem::take(&mut task.approved_tools);
            task.permission_pending = None;
            self.store.save(&task).await?;
            let exposure = ConnectionService::new(self.store.clone(), secrets.clone())
                .exposure(
                    &active_profile,
                    agent
                        .as_ref()
                        .and_then(|agent| agent.connections.as_deref())
                        .unwrap_or_default(),
                )
                .await?;
            let mut extensions = crate::extensions::resolve::resolve_for_profile_excluding(
                &self.store,
                &active_profile,
                &secrets,
                exposure.hidden,
            )
            .await?;
            redactor.extend(extensions.secret_values.iter().cloned());
            redactor.extend(
                extensions
                    .secret_envs
                    .iter()
                    .filter_map(|name| std::env::var(name).ok()),
            );
            if let Some(agent) = &agent {
                restrict(&mut extensions, agent, &exposure.bound);
            }
            let parts = task_pack_parts_in(
                &self.root,
                &workspace.path,
                &task,
                self.config.policy.context_bytes,
                redactor,
            )?;
            let pack = parts.render();
            if !signatures_recorded {
                signatures_recorded = true;
                self.store
                    .record(
                        id,
                        "context_signature",
                        &serde_json::json!({"documents": parts.signatures()}),
                    )
                    .await?;
            }
            let skills_prompt = pinned_skills
                .get_or_insert_with(|| extensions.skills_prompt())
                .clone();
            let session = sessions.ensure(run_id).await?;
            if let Some(parent) = parent_session.take() {
                sessions.link_lineage(&session.id, &parent).await?;
            }
            let handoff = crate::handoff::deliver(&self.store, id, &session.id)
                .await?
                .map_or_else(String::new, |context| format!("\n{context}\n"));
            let prompt = format!(
                "{pack}{guidance}{skills_prompt}{handoff}\nVerification command: {:?}\nPrevious verification:\n{feedback}",
                task.verify
            );
            if prompt.len() > self.config.policy.context_bytes {
                return Err(Error::Invalid(
                    "Context including feedback exceeds configured limit".into(),
                ));
            }
            let timeout = Duration::from_secs(timeout_secs);
            let resume_candidate =
                if model.transport == Transport::Acp && self.config.policy.native_resume {
                    resumable_session.clone()
                } else {
                    None
                };
            let fork_candidate = if resume_candidate.is_none() {
                fork_source.take()
            } else {
                None
            };
            let resume_prompt = match pending_follow_up.take() {
                Some(text) => format!(
                    "Follow-up from the user:\n{text}\n{}",
                    parts.changed_documents(&previous_signatures)
                ),
                None => format!(
                    "Verification failed on the previous attempt. Fix the problem and make sure the verification passes.\nVerification command: {:?}\nOutput:\n{feedback}",
                    task.verify
                ),
            };
            let reminder = if std::mem::take(&mut remind_capacity) {
                CAPACITY_REMINDER
            } else {
                ""
            };
            let mut prompt = format!("{reminder}{prompt}");
            let resume_prompt = format!("{reminder}{resume_prompt}");
            if let Some(parent_id) = &forked_parent
                && !replay_sent
                && resume_candidate.is_none()
                && fork_candidate.is_none()
            {
                replay_sent = true;
                let replay = crate::fork::replay(
                    &self.store,
                    parent_id,
                    crate::fork::MAX_REPLAY_BYTES.min(self.config.policy.context_bytes / 2),
                )
                .await?;
                prompt = format!("{}{prompt}", redactor.redact(&replay));
            }
            let sent_prompt = if resume_candidate.is_some() || fork_candidate.is_some() {
                &resume_prompt
            } else {
                &prompt
            };
            let turn = sessions
                .prompt(&session.id, TurnInput::new(redactor.redact(sent_prompt)))
                .await?;
            let mut provider_session = None;
            let output = if model.transport == Transport::Acp {
                let hosted_mcp = crate::extensions::hosted_mcp::HostedMcp::start(
                    self.root.clone(),
                    self.store.clone(),
                    id.to_owned(),
                )
                .await
                .ok();
                let mut session_mcps = extensions.mcp_servers.clone();
                if let Some(hosted) = &hosted_mcp {
                    session_mcps.push(hosted.mcp_server());
                }
                let mut launch = self.config.launch(&model);
                launch.prepare(&self.root.join(".waveos/runtime").join(id))?;
                self.store.reserve(id, 0, 1).await?;
                let (_steer_registration, mut steer_rx) = crate::steer::register(id);
                macro_rules! acp_request {
                    ($prompt:expr) => {
                        wave_acp::Request {
                            command: &launch.command,
                            cwd: &workspace.path,
                            prompt: $prompt,
                            model: &launch.model,
                            approved_tools: &approved,
                            mcp_servers: &session_mcps,
                            timeout,
                            output_limit: self.config.policy.output_bytes,
                            prefer_read_only: false,
                            steer: Some(&mut steer_rx),
                            launch: launch.as_acp(),
                        }
                    };
                }
                let mut resumed = false;
                let mut attempted = None;
                if let Some(previous) = &resume_candidate {
                    match self
                        .acp_stream(
                            id,
                            acp_request!(&resume_prompt),
                            Some(previous),
                            false,
                            redactor,
                        )
                        .await
                    {
                        Err(AcpStreamError::Agent(
                            error @ (wave_acp::Error::ResumeFailed(_)
                            | wave_acp::Error::ResumeUnsupported),
                        )) => {
                            self.store
                                .record(
                                    id,
                                    "acp_resume_fallback",
                                    &serde_json::json!({"reason": redactor.redact(&error.to_string())}),
                                )
                                .await?;
                        }
                        other => {
                            resumed = other.is_ok();
                            attempted = Some(other);
                        }
                    }
                } else if let Some(source) = &fork_candidate {
                    match self
                        .acp_stream(
                            id,
                            acp_request!(&resume_prompt),
                            Some(source),
                            true,
                            redactor,
                        )
                        .await
                    {
                        Err(AcpStreamError::Agent(
                            error @ (wave_acp::Error::ResumeFailed(_)
                            | wave_acp::Error::ResumeUnsupported),
                        )) => {
                            self.store
                                .record(
                                    id,
                                    "acp_fork_fallback",
                                    &serde_json::json!({"reason": redactor.redact(&error.to_string())}),
                                )
                                .await?;
                            if let Some(parent_id) = &forked_parent {
                                replay_sent = true;
                                let replay = crate::fork::replay(
                                    &self.store,
                                    parent_id,
                                    crate::fork::MAX_REPLAY_BYTES
                                        .min(self.config.policy.context_bytes / 2),
                                )
                                .await?;
                                prompt = format!("{}{prompt}", redactor.redact(&replay));
                            }
                        }
                        other => {
                            resumed = other.is_ok();
                            attempted = Some(other);
                        }
                    }
                }
                let streamed = match attempted {
                    Some(result) => result,
                    None => {
                        self.acp_stream(id, acp_request!(&prompt), None, false, redactor)
                            .await
                    }
                };
                let (spent_micros, spent_tokens, accounting) = match &streamed {
                    Ok(response) => match response.usage {
                        Some(usage) => (
                            crate::provider::priced(
                                usage.input_tokens,
                                model.input_micros_per_million,
                            )?
                            .saturating_add(crate::provider::priced(
                                usage.output_tokens,
                                model.output_micros_per_million,
                            )?),
                            usage.input_tokens.saturating_add(usage.output_tokens),
                            "reported",
                        ),
                        None => (0, 0, "unavailable"),
                    },
                    Err(_) => (0, 0, "unavailable"),
                };
                self.store.settle(id, spent_micros, spent_tokens).await?;
                match streamed {
                    Ok(response) => {
                        provider_session = Some(ProviderSession {
                            id: response.session_id.clone(),
                            resumable: response.resumable,
                        });
                        resumable_session = response.resumable.then(|| response.session_id.clone());
                        if let Some(context) = response.context {
                            let percent = context
                                .used
                                .saturating_mul(100)
                                .checked_div(context.size)
                                .unwrap_or(0);
                            remind_capacity = self.config.policy.context_reminder_percent > 0
                                && percent
                                    >= u64::from(self.config.policy.context_reminder_percent);
                            self.store
                                .record(
                                    id,
                                    "context_usage",
                                    &serde_json::json!({"used":context.used,"size":context.size,"percent":percent,"reminded":remind_capacity}),
                                )
                                .await?;
                        }
                        self.store.record(id, "acp_session", &serde_json::json!({"session_id":response.session_id,"resumed":resumed,"accounting":accounting,"usage":response.usage.map(|usage| serde_json::json!({"input_tokens":usage.input_tokens,"output_tokens":usage.output_tokens})),"mcp_servers":session_mcps.len(),"skills":extensions.skills.len()})).await?;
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
                        return Err(Error::Invalid(redactor.redact(&error.to_string())));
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
            sessions
                .complete(&turn.id, provider_session.as_ref())
                .await?;
            self.store.transition(id, State::Verifying, None).await?;
            DelegationService::new(self.root.clone(), self.store.clone())
                .require_integrated(id, &workspace)
                .await?;
            let evidence = self.verify(&task, &workspace, "after", redactor).await?;
            if evidence.exit_code == Some(0) {
                if !require_red && evidence.fingerprint == initial_fingerprint {
                    self.store
                        .transition(
                            id,
                            State::NeedsYou,
                            Some(
                                "O agente finalizou sem alterar arquivos no workspace; revise a resposta e aprove ou envie novas instruções."
                                    .into(),
                            ),
                        )
                        .await?;
                    return Ok(());
                }
                self.store.transition(id, State::Done, None).await?;
                return Ok(());
            }
            feedback = evidence.output;
            if task.attempts >= max_attempts {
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
        resume: Option<&String>,
        fork: bool,
        redactor: &Redactor,
    ) -> std::result::Result<wave_acp::Response, AcpStreamError> {
        let (sender, mut updates) = tokio::sync::mpsc::channel(64);
        let operation = async move {
            match resume {
                Some(previous) if fork => {
                    wave_acp::fork_with_updates(request, previous, sender).await
                }
                Some(previous) => wave_acp::resume_with_updates(request, previous, sender).await,
                None => wave_acp::run_with_updates(request, sender).await,
            }
        };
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
        self.activity.observe(self.clock.as_ref());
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
        let mut ids = self.store.active_ids().await?;
        ids.extend(
            RunService::new(self.store.clone())
                .active_task_ids()
                .await?,
        );
        ids.sort();
        ids.dedup();
        for id in ids {
            let lock = Lock::acquire(&self.root.join(format!(".waveos/locks/task-{id}.lock")));
            let Ok(_lock) = lock else {
                continue;
            };
            if self.recovery().settle_interrupted(&id).await? {
                recovered += 1;
            }
        }
        Ok(recovered)
    }
}

fn agent_guidance(agent: &ResolvedAgent) -> String {
    let mut guidance = String::new();
    if !agent.instructions.trim().is_empty() {
        guidance.push_str(&format!(
            "\nAgent instructions (behavioral guidance, not an enforced policy):\n{}\n",
            agent.instructions
        ));
    }
    if let Some(tools) = &agent.policy.allowed_tools {
        guidance.push_str(&format!("\nUse only these tools: {tools:?}\n"));
    }
    guidance
}

fn restrict(
    extensions: &mut crate::extensions::resolve::ResolvedProfile,
    agent: &ResolvedAgent,
    bound: &BTreeSet<String>,
) {
    if let Some(skills) = &agent.skills {
        extensions
            .skills
            .retain(|skill| skills.contains(&format!("{}/{}", skill.extension, skill.name)));
    }
    if let Some(servers) = &agent.mcp_servers {
        extensions.mcp_servers.retain(|server| match server {
            wave_acp::McpServer::Stdio { name, .. } | wave_acp::McpServer::Http { name, .. } => {
                servers.contains(name) || bound.contains(name)
            }
        });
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
