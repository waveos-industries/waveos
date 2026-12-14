use crate::{args::Args, board, extensions, marketplace, profile};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use wave_core::{
    agent_instances::{InstanceInput, InstanceService},
    agents::{AgentDefinition, AgentService},
    automations::{AutomationService, Schedule},
    checkins::CheckinService,
    clock::SystemClock,
    config::Config,
    connections::{ConnectionBinding, ConnectionService},
    context::task_pack,
    contracts::SnapshotService,
    delegation::{ChildRequest, DelegationService},
    domain::{State, Task, Tier},
    engine::Engine,
    events::{EventScope, EventStore},
    extensions::secrets::SecretStore,
    handoff::HandoffService,
    ipc,
    loops::{LoopDefinition, LoopService, LoopStatus, ReviewAction, ReviewDecision},
    memory::{MemoryScope, MemoryService, NoteInput},
    planning::{self, Plan},
    project,
    redaction::Redactor,
    router,
    sessions::SessionService,
    store::{Store, validate_id},
    supervision::RecoveryService,
    workspace::Lock,
};

const HELP: &str = r#"WaveOS — local agent control plane in Rust

wave [--root PATH] init
wave config show
wave config set KEY VALUE
wave plan OBJECTIVE
wave plan --from plan.json
wave task add TITLE [--id ID] [--prompt TEXT] [--verify '["cargo","test"]']
                   [--section NAME] [--context FILE] [--depends ID]
                   [--mode branch|worktree] [--tier fast|deep]
                   [--budget-micros N] [--token-budget N]
wave task set ID [same options as add]
wave task list [--json]
wave task show ID [--context]
wave task events ID
wave agent list|show ID|resolve ID|delete ID
wave agent publish FILE [--expected REVISION]
wave task runs ID
wave connection list|inspect ID|tools ID|disconnect ID
wave connection bind ID EXTENSION SERVER [--scope SCOPE]...
wave loop list|publish FILE|start ID REQUEST_ID|show RUN_ID|resume RUN_ID|cancel RUN_ID
wave loop approve|reject|revise RUN_ID REVISION [FINDINGS]
wave session turns SESSION_ID [--after N] [--limit N]
wave task run ID [--mode branch|worktree] [--tier fast|deep] [--daemon]
wave task cancel ID
wave approve ID [--permission HASH] [--extra-micros N] [--extra-tokens N]
wave status [--json]
wave overview
wave events [--after N] [--limit N]
wave budget
wave board [--once]
wave route TEXT
wave profile list [--json]
wave profile create ID NAME
wave profile use ID
wave profile rename ID NAME
wave profile delete ID
wave runtime list [--json]
wave runtime check ID
wave runtime models ID
wave runtime usage ID
wave extension list|preview|install|update|enable|disable|input|remove ...
wave marketplace search|info|refresh|sources ...
wave recover [RUN_ID]
wave automation list|set FILE|enable ID|disable ID|delete ID|history ID
wave delegate spawn RUN_ID FILE|join RUN_ID|cancel RUN_ID
wave handoff prepare SESSION_ID AGENT_ID|confirm DIGEST
wave instance list|put FILE|pause ID|resume ID|check ID|reports ID|proposals ID
wave instance approve PROPOSAL REVISION|reject PROPOSAL REVISION
wave memory list|history ID|delete ID REVISION
wave memory put ID FILE [--expected REVISION] [--select]
wave daemon start|stop|status
wave ui [--port 4321] [--open]

Prices and budgets use integer microdollars (1 USD = 1000000 micros).
Verification is an argv array. Shell execution requires an explicit sh -c.
Paid execution requires configuration. ACP defaults to strict-budget refusal.
"#;

const COMMANDS: &[&str] = &[
    "config",
    "daemon",
    "board",
    "status",
    "overview",
    "events",
    "budget",
    "approve",
    "recover",
    "agent",
    "automation",
    "instance",
    "memory",
    "delegate",
    "handoff",
    "loop",
    "connection",
    "session",
    "task",
    "profile",
    "runtime",
    "extension",
    "marketplace",
    "plan",
];

pub async fn error_redactor(raw: Vec<String>) -> Redactor {
    let root = match Args(raw).option("root") {
        Ok(Some(root)) => Some(PathBuf::from(root)),
        Ok(None) => std::env::current_dir().ok(),
        Err(_) => None,
    }
    .map(|root| project::discover_root(&root));
    let Some(config) = root
        .as_deref()
        .and_then(|root| Config::load(root).ok().map(|config| (root, config)))
    else {
        return Redactor::from_env(["WAVE_API_KEY"]);
    };
    let (root, config) = config;
    if root.join(".waveos/state.db").is_file()
        && let Ok(store) = Store::open(root).await
        && let Ok(redactor) = Redactor::for_config(&config, &store).await
    {
        return redactor;
    }
    Redactor::for_models(&config)
}

pub async fn execute(raw: Vec<String>) -> Result<()> {
    let mut args = Args(raw);
    let root = args
        .option("root")?
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?)
        .canonicalize()?;
    let root = project::discover_root(&root);
    if args.flag("help")
        || args.0.first().is_some_and(|s| s == "-h" || s == "help")
        || args.0.is_empty()
    {
        print!("{HELP}");
        return Ok(());
    }
    if args.flag("version") {
        args.finish()?;
        println!("wave {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let command = args.next()?;
    if command == "init" {
        args.finish()?;
        project::init(&root).await?;
        println!("Initialized WaveOS in {}", root.display());
        return Ok(());
    }
    if command == "route" {
        let prompt = args.next()?;
        args.finish()?;
        println!(
            "{}",
            serde_json::to_string(
                &json!({"tier":router::route(&prompt),"reason":"conservative task heuristics"})
            )?
        );
        return Ok(());
    }
    if command == "ui" {
        let open = args.flag("open");
        let port = u16::try_from(args.number("port", 4321)?)
            .context("Port must be between 1 and 65535")?;
        if port == 0 {
            bail!("Port must be between 1 and 65535");
        }
        args.finish()?;
        if !root.join("waveos.toml").exists() {
            project::init(&root).await?;
        }
        return wave_daemon::web::serve(root, port, open).await;
    }
    if !COMMANDS.contains(&command.as_str()) {
        bail!("Unknown command: {command}; see wave --help");
    }
    if !root.join("waveos.toml").exists() {
        bail!(
            "No WaveOS project found in {}; run wave init in this Git repository first",
            root.display()
        );
    }
    let config = Config::load(&root)
        .with_context(|| format!("Cannot load {}", root.join("waveos.toml").display()))?;
    if command == "config" {
        return configure(&root, args, config);
    }
    if command == "daemon" {
        return daemon(&root, args).await;
    }
    if command == "board" {
        let once = args.flag("once");
        args.finish()?;
        return board::show(&root, once).await;
    }
    let store = Store::open(&root).await?;
    let engine = Engine::new(root.clone(), config.clone(), store.clone());
    match command.as_str() {
        "status" => {
            let json = args.flag("json");
            args.finish()?;
            let tasks = store.list().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&tasks)?);
            } else {
                board::table(&tasks);
            }
        }
        "overview" => {
            args.finish()?;
            let scope = EventScope::profile(&store.active_profile_id().await?);
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
            let snapshot = SnapshotService::new(store.clone())
                .read(&scope, i64::try_from(now)?)
                .await?;
            print_redacted(&config, &store, serde_json::to_value(snapshot)?).await?;
        }
        "events" => {
            let after = args
                .option("after")?
                .map(|value| value.parse::<u64>())
                .transpose()
                .context("--after must be a cursor")?;
            let limit =
                u32::try_from(args.number("limit", 100)?).context("--limit is too large")?;
            args.finish()?;
            let scope = EventScope::profile(&store.active_profile_id().await?);
            let page = EventStore::new(store.clone())
                .read(&scope, after, limit)
                .await?;
            print_redacted(&config, &store, serde_json::to_value(page)?).await?;
        }
        "budget" => {
            args.finish()?;
            let tasks = store.list().await?;
            let spent: u128 = tasks.iter().map(|t| u128::from(t.spent_micros)).sum();
            let tokens: u128 = tasks.iter().map(|t| u128::from(t.used_tokens)).sum();
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({"spent_micros":spent.to_string(),"used_tokens":tokens.to_string(),"currency":"USD","acp_accounting":"unavailable; advisory ACP consumption is excluded", "savings":"requires a measured baseline", "tasks":tasks.iter().map(|t| json!({"id":t.id,"spent_micros":t.spent_micros,"ceiling_micros":t.cost_ceiling_micros,"used_tokens":t.used_tokens,"token_budget":t.token_budget})).collect::<Vec<_>>()})
                )?
            );
        }
        "approve" => {
            let permission = args.option("permission")?;
            let micros = args.number("extra-micros", 0)?;
            let tokens = args.number("extra-tokens", 0)?;
            let id = args.next()?;
            args.finish()?;
            engine.approve(&id, permission, micros, tokens).await?;
            println!("Approved {id}; run it to continue");
        }
        "recover" => {
            if args.0.is_empty() {
                println!("Recovered {} interrupted tasks", engine.recover().await?);
            } else {
                let run = args.next()?;
                args.finish()?;
                let decision =
                    RecoveryService::new(root.clone(), store.clone(), Arc::new(SystemClock))
                        .reconcile(&run)
                        .await?;
                println!("{}", serde_json::to_string(&decision)?);
            }
        }
        "agent" => agent_command(args, &config, &store).await?,
        "automation" => automation_command(&root, args, &config, &store).await?,
        "instance" => instance_command(&root, args, &config, &store, &engine).await?,
        "memory" => memory_command(args, &config, &store).await?,
        "delegate" => delegate_command(&root, args, &config, &store).await?,
        "handoff" => handoff_command(&root, args, &config, &store).await?,
        "loop" => loop_command(&root, args, &config, &store).await?,
        "connection" => connection_command(&root, args, &config, &store).await?,
        "session" => session_command(args, &config, &store).await?,
        "task" => task_command(&root, args, &config, &store, &engine).await?,
        "profile" => profile::run(&store, args).await?,
        "runtime" => runtime_command(args, &config).await?,
        "extension" => extensions::run(&root, &config, &store, args).await?,
        "marketplace" => marketplace::run(&store, args).await?,
        "plan" => {
            let source = args.option("from")?;
            let plan = if let Some(path) = source {
                args.finish()?;
                serde_json::from_str::<Plan>(&std::fs::read_to_string(path)?)?
            } else {
                let objective = args.next()?;
                args.finish()?;
                planning::generate(&root, &store, &config, &objective).await?
            };
            planning::import(&root, &store, &config, &plan).await?;
            println!(
                "Imported {} tasks; inspect .waveos/prd.md and .waveos/spec.md before running",
                plan.tasks.len()
            );
        }
        _ => bail!("Unknown command: {command}; see wave --help"),
    }
    project::export_tasks(&root, &store).await?;
    Ok(())
}

async fn task_command(
    root: &Path,
    mut args: Args,
    config: &Config,
    store: &Store,
    engine: &Engine,
) -> Result<()> {
    let action = args.next()?;
    match action.as_str() {
        "list" => {
            let json = args.flag("json");
            args.finish()?;
            let tasks = store.list().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&tasks)?);
            } else {
                board::table(&tasks);
            }
        }
        "show" => {
            let context = args.flag("context");
            let id = args.next()?;
            args.finish()?;
            let task = store.get(&id).await?;
            if context {
                let redactor = Redactor::for_config(config, store).await?;
                println!(
                    "{}",
                    task_pack(root, &task, config.policy.context_bytes, &redactor)?
                );
            } else {
                println!("{}", serde_json::to_string_pretty(&task)?);
            }
        }
        "events" => {
            let id = args.next()?;
            args.finish()?;
            store.get(&id).await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&store.events(&id).await?)?
            );
        }
        "runs" => {
            let id = args.next()?;
            args.finish()?;
            let history = wave_core::contracts::run_history(store, &id).await?;
            print_redacted(config, store, serde_json::to_value(history)?).await?;
        }
        "add" => {
            let id = args.option("id")?.unwrap_or_else(|| {
                format!(
                    "TASK-{}",
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|t| t.as_nanos())
                        .unwrap_or_default()
                )
            });
            validate_id(&id)?;
            let title = args.next()?;
            if title.trim().is_empty() {
                bail!("Task title cannot be empty");
            }
            let mut task = Task::new(
                id.clone(),
                title,
                config.policy.cost_ceiling_micros,
                config.policy.token_budget,
            );
            apply_options(&mut task, &mut args)?;
            args.finish()?;
            validate_dependencies(store, &task).await?;
            store.insert(&task).await?;
            println!("{id}");
        }
        "set" => {
            let id = args.next()?;
            validate_id(&id)?;
            let _lock = Lock::acquire(&root.join(format!(".waveos/locks/task-{id}.lock")))?;
            let mut task = store.get(&id).await?;
            if !matches!(task.state, State::Planned | State::NeedsYou) {
                bail!("Only Planned or NeedsYou tasks can be edited");
            }
            apply_options(&mut task, &mut args)?;
            args.finish()?;
            validate_dependencies(store, &task).await?;
            store.save(&task).await?;
            println!("Updated {id}");
        }
        "run" => {
            let background = args.flag("daemon");
            let mode = args.option("mode")?;
            let tier = args.option("tier")?;
            let id = args.next()?;
            validate_id(&id)?;
            args.finish()?;
            if mode.is_some() || tier.is_some() {
                let _lock = Lock::acquire(&root.join(format!(".waveos/locks/task-{id}.lock")))?;
                let mut task = store.get(&id).await?;
                if task.state != State::Planned {
                    bail!("Only Planned tasks can change execution options");
                }
                if let Some(mode) = mode {
                    task.mode = Some(mode.parse()?);
                }
                if let Some(tier) = tier {
                    task.tier = Some(parse_tier(&tier)?);
                }
                store.save(&task).await?;
            }
            if background {
                ipc::ping(root).await?;
                println!(
                    "{}",
                    ipc::request(root, json!({"method":"run","id":id})).await?
                );
            } else {
                engine.run(&id).await?;
                let task = store.get(&id).await?;
                println!("{}", serde_json::to_string_pretty(&task)?);
                if task.state != State::Done {
                    bail!("Task stopped in {:?}; inspect its reason", task.state);
                }
            }
        }
        "cancel" => {
            let id = args.next()?;
            args.finish()?;
            wave_daemon::cancel(root, store, &id).await?;
            println!("Cancellation requested for {id}");
        }
        _ => bail!("Unknown task command: {action}"),
    }
    Ok(())
}

async fn agent_command(mut args: Args, config: &Config, store: &Store) -> Result<()> {
    let agents = AgentService::new(store.clone());
    let profile = store.active_profile_id().await?;
    let value = match args.next()?.as_str() {
        "list" => {
            args.finish()?;
            serde_json::to_value(agents.list(&profile).await?)?
        }
        "show" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(agents.history(&profile, &id).await?)?
        }
        "resolve" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(agents.resolve(&profile, &id, config).await?)?
        }
        "publish" => {
            let expected = args
                .option("expected")?
                .map(|value| value.parse::<u64>())
                .transpose()
                .context("--expected must be a revision number")?;
            let path = args.next()?;
            args.finish()?;
            let definition: AgentDefinition =
                serde_json::from_str(&std::fs::read_to_string(path)?)?;
            let scope = agents
                .get(&profile, &definition.id)
                .await?
                .map_or(profile, |current| current.profile_id);
            serde_json::to_value(agents.publish(&scope, definition, expected).await?)?
        }
        "delete" => {
            let id = args.next()?;
            args.finish()?;
            agents.archive(&profile, &id).await?;
            json!({"deleted":id})
        }
        action => bail!("Unknown agent command: {action}"),
    };
    print_redacted(config, store, value).await
}

async fn automation_command(
    root: &Path,
    mut args: Args,
    config: &Config,
    store: &Store,
) -> Result<()> {
    let service = AutomationService::new(root.to_owned(), store.clone());
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let action = args.next()?;
    let value = match action.as_str() {
        "list" => {
            args.finish()?;
            serde_json::to_value(service.schedules().await?)?
        }
        "set" => {
            let path = args.next()?;
            args.finish()?;
            let schedule: Schedule = serde_json::from_str(&std::fs::read_to_string(path)?)?;
            serde_json::to_value(service.upsert(schedule, now).await?)?
        }
        "enable" | "disable" => {
            let id = args.next()?;
            args.finish()?;
            service.set_enabled(&id, action == "enable", now).await?;
            serde_json::to_value(service.get(&id).await?)?
        }
        "delete" => {
            let id = args.next()?;
            args.finish()?;
            service.delete(&id).await?;
            json!({"deleted":id})
        }
        "history" => {
            let id = args.next()?;
            args.finish()?;
            validate_id(&id)?;
            json!({"firings":service.firings(&id).await?,"deliveries":service.deliveries(&id).await?})
        }
        other => bail!("Unknown automation command: {other}"),
    };
    print_redacted(config, store, value).await
}

async fn instance_command(
    root: &Path,
    mut args: Args,
    config: &Config,
    store: &Store,
    engine: &Engine,
) -> Result<()> {
    let instances = InstanceService::new(root.to_owned(), config.clone(), store.clone());
    let checkins = CheckinService::new(root.to_owned(), config.clone(), store.clone());
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let action = args.next()?;
    let value = match action.as_str() {
        "list" => {
            args.finish()?;
            serde_json::to_value(instances.list().await?)?
        }
        "put" => {
            let path = args.next()?;
            args.finish()?;
            let input: InstanceInput = serde_json::from_str(&std::fs::read_to_string(path)?)?;
            serde_json::to_value(instances.put(input, now.as_secs()).await?)?
        }
        "pause" | "resume" => {
            let id = args.next()?;
            args.finish()?;
            instances.set_enabled(&id, action == "resume").await?;
            serde_json::to_value(instances.get(&id).await?)?
        }
        "check" => {
            let id = args.next()?;
            args.finish()?;
            let firing = format!("manual-{}", now.as_nanos());
            serde_json::to_value(checkins.evaluate(&id, &firing, now.as_secs()).await?)?
        }
        "reports" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(checkins.history(&id).await?)?
        }
        "proposals" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(checkins.proposals(&id).await?)?
        }
        "approve" | "reject" => {
            let id = args.next()?;
            let revision = args
                .next()?
                .parse::<u64>()
                .context("REVISION must be a number")?;
            args.finish()?;
            if action == "approve" {
                let task = checkins.approve(&id, revision, now.as_secs()).await?;
                if task.state == State::Planned {
                    engine.run(&task.id).await?;
                }
                serde_json::to_value(store.get(&task.id).await?)?
            } else {
                serde_json::to_value(checkins.reject(&id, revision).await?)?
            }
        }
        other => bail!("Unknown instance command: {other}"),
    };
    print_redacted(config, store, value).await
}

async fn memory_command(mut args: Args, config: &Config, store: &Store) -> Result<()> {
    let memory = MemoryService::new(config.clone(), store.clone());
    let scope = MemoryScope::project(&store.active_profile_id().await?);
    let action = args.next()?;
    let value = match action.as_str() {
        "list" => {
            args.finish()?;
            serde_json::to_value(memory.list(&scope).await?)?
        }
        "history" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(memory.history(&scope, &id).await?)?
        }
        "delete" => {
            let id = args.next()?;
            let revision = args
                .next()?
                .parse::<u64>()
                .context("REVISION must be a number")?;
            args.finish()?;
            memory.delete(&scope, &id, revision).await?;
            json!({"deleted":id})
        }
        "put" => {
            let selected = args.flag("select");
            let expected = args
                .option("expected")?
                .map(|value| value.parse::<u64>())
                .transpose()
                .context("--expected must be a revision number")?;
            let id = args.next()?;
            let path = args.next()?;
            args.finish()?;
            let note = NoteInput {
                id,
                content: std::fs::read_to_string(path)?,
                author: "cli".into(),
                source_run_id: None,
                selected,
            };
            serde_json::to_value(memory.put(&scope, note, expected).await?)?
        }
        other => bail!("Unknown memory command: {other}"),
    };
    print_redacted(config, store, value).await
}

async fn delegate_command(
    root: &Path,
    mut args: Args,
    config: &Config,
    store: &Store,
) -> Result<()> {
    let service = DelegationService::new(root.to_owned(), store.clone());
    let action = args.next()?;
    let run = args.next()?;
    let value = match action.as_str() {
        "spawn" => {
            let path = args.next()?;
            args.finish()?;
            let request: ChildRequest = serde_json::from_str(&std::fs::read_to_string(path)?)?;
            serde_json::to_value(service.spawn(&run, request).await?)?
        }
        "join" => {
            args.finish()?;
            serde_json::to_value(service.join(&run).await?)?
        }
        "cancel" => {
            args.finish()?;
            serde_json::to_value(service.cancel(&run).await?)?
        }
        other => bail!("Unknown delegate command: {other}"),
    };
    print_redacted(config, store, value).await
}

async fn handoff_command(
    root: &Path,
    mut args: Args,
    config: &Config,
    store: &Store,
) -> Result<()> {
    let service = HandoffService::new(root.to_owned(), config.clone(), store.clone());
    let value = match args.next()?.as_str() {
        "prepare" => {
            let session = args.next()?;
            let agent = args.next()?;
            args.finish()?;
            serde_json::to_value(service.prepare(&session, &agent).await?)?
        }
        "confirm" => {
            let digest = args.next()?;
            args.finish()?;
            serde_json::to_value(service.confirm(&digest).await?)?
        }
        other => bail!("Unknown handoff command: {other}"),
    };
    print_redacted(config, store, value).await
}

async fn loop_command(root: &Path, mut args: Args, config: &Config, store: &Store) -> Result<()> {
    let loops = LoopService::new(root.to_owned(), config.clone(), store.clone());
    let action = args.next()?;
    let value = match action.as_str() {
        "list" => {
            args.finish()?;
            json!({"definitions":loops.definitions().await?,"runs":loops.list().await?})
        }
        "publish" => {
            let path = args.next()?;
            args.finish()?;
            let definition: LoopDefinition = serde_json::from_str(&std::fs::read_to_string(path)?)?;
            serde_json::to_value(loops.publish(definition).await?)?
        }
        "start" => {
            let id = args.next()?;
            let request = args.next()?;
            args.finish()?;
            let run = loops.start(&id, &request).await?;
            serde_json::to_value(loops.drive(&run.id).await?)?
        }
        "show" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(loops.detail(&id).await?)?
        }
        "resume" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(loops.drive(&id).await?)?
        }
        "cancel" => {
            let id = args.next()?;
            args.finish()?;
            loops.cancel(&id).await?;
            serde_json::to_value(loops.get(&id).await?)?
        }
        "approve" | "reject" | "revise" => {
            let id = args.next()?;
            let revision = args
                .next()?
                .parse::<u64>()
                .context("REVISION must be a number")?;
            let findings = if args.0.is_empty() {
                String::new()
            } else {
                args.next()?
            };
            args.finish()?;
            let decision = ReviewDecision {
                action: match action.as_str() {
                    "approve" => ReviewAction::Approve,
                    "reject" => ReviewAction::Reject,
                    _ => ReviewAction::Revise,
                },
                actor: "cli".into(),
                findings,
            };
            let run = loops.decide(&id, revision, decision).await?;
            let run = if run.status == LoopStatus::Running {
                loops.drive(&run.id).await?
            } else {
                run
            };
            serde_json::to_value(run)?
        }
        other => bail!("Unknown loop command: {other}"),
    };
    print_redacted(config, store, value).await
}

async fn connection_command(
    root: &Path,
    mut args: Args,
    config: &Config,
    store: &Store,
) -> Result<()> {
    let service = ConnectionService::new(store.clone(), SecretStore::system(root));
    let profile_id = store.active_profile_id().await?;
    let value = match args.next()?.as_str() {
        "list" => {
            args.finish()?;
            serde_json::to_value(service.list(&profile_id).await?)?
        }
        "bind" => {
            let required_scopes = args.options("scope")?;
            let id = args.next()?;
            let extension = args.next()?;
            let server = args.next()?;
            args.finish()?;
            let binding = ConnectionBinding {
                profile_id,
                id,
                extension,
                server,
                required_scopes,
            };
            serde_json::to_value(service.bind(binding).await?)?
        }
        "inspect" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(service.inspect(&profile_id, &id).await?)?
        }
        "tools" => {
            let id = args.next()?;
            args.finish()?;
            serde_json::to_value(service.tools(&profile_id, &id).await?)?
        }
        "disconnect" => {
            let id = args.next()?;
            args.finish()?;
            service.disconnect(&profile_id, &id).await?;
            json!({"disconnected":id})
        }
        action => bail!("Unknown connection command: {action}"),
    };
    print_redacted(config, store, value).await
}

async fn session_command(mut args: Args, config: &Config, store: &Store) -> Result<()> {
    match args.next()?.as_str() {
        "turns" => {
            let after = args.number("after", 0)?;
            let limit = u32::try_from(args.number("limit", 50)?).context("--limit is too large")?;
            let id = args.next()?;
            args.finish()?;
            let page = SessionService::new(store.clone())
                .turns(&id, Some(after), limit)
                .await?;
            print_redacted(config, store, serde_json::to_value(page)?).await?;
        }
        action => bail!("Unknown session command: {action}"),
    }
    Ok(())
}

async fn print_redacted(
    config: &Config,
    store: &Store,
    mut value: serde_json::Value,
) -> Result<()> {
    Redactor::for_config(config, store)
        .await?
        .redact_json(&mut value);
    println!("{}", serde_json::to_string_pretty(&value)?);
    Ok(())
}

fn apply_options(task: &mut Task, args: &mut Args) -> Result<()> {
    if let Some(prompt) = args.option("prompt")? {
        if prompt.trim().is_empty() {
            bail!("Prompt cannot be empty");
        }
        task.prompt = prompt;
    }
    if let Some(command) = args.option("verify")? {
        task.verify = serde_json::from_str(&command)
            .context("--verify must be a JSON array of command arguments")?;
        if task.verify.first().is_none_or(|s| s.trim().is_empty()) {
            bail!("Verification command cannot be empty");
        }
    }
    let sections = args.options("section")?;
    if !sections.is_empty() {
        task.sections = sections;
    }
    let files = args.options("context")?;
    if !files.is_empty() {
        task.adrs = files;
    }
    let dependencies = args.options("depends")?;
    if !dependencies.is_empty() {
        task.dependencies = dependencies;
    }
    if let Some(mode) = args.option("mode")? {
        task.mode = Some(mode.parse()?);
    }
    if let Some(tier) = args.option("tier")? {
        task.tier = Some(parse_tier(&tier)?);
    }
    task.cost_ceiling_micros = args.number("budget-micros", task.cost_ceiling_micros)?;
    task.token_budget = args.number("token-budget", task.token_budget)?;
    if task.token_budget == 0 {
        bail!("Token budget must be positive");
    }
    Ok(())
}

async fn validate_dependencies(store: &Store, task: &Task) -> Result<()> {
    for dependency in &task.dependencies {
        if dependency == &task.id {
            bail!("Task cannot depend on itself");
        }
        let mut pending = vec![dependency.clone()];
        let mut seen = std::collections::HashSet::new();
        while let Some(id) = pending.pop() {
            if id == task.id {
                bail!("Task dependency cycle");
            }
            if seen.insert(id.clone()) {
                pending.extend(store.get(&id).await?.dependencies);
            }
        }
    }
    Ok(())
}

fn parse_tier(value: &str) -> Result<Tier> {
    match value {
        "fast" => Ok(Tier::Fast),
        "deep" => Ok(Tier::Deep),
        _ => bail!("Tier must be fast or deep"),
    }
}

fn configure(root: &Path, mut args: Args, config: Config) -> Result<()> {
    match args.next()?.as_str() {
        "show" => {
            args.finish()?;
            print!("{}", toml::to_string_pretty(&config)?);
        }
        "set" => {
            let key = args
                .next()?
                .replace("workspace.mode", "workspace.default_mode");
            let raw = args.next()?;
            args.finish()?;
            let mut value = toml::Value::try_from(config)?;
            let segments: Vec<_> = key.split('.').collect();
            let mut cursor = &mut value;
            for segment in &segments[..segments.len() - 1] {
                cursor = cursor
                    .get_mut(*segment)
                    .with_context(|| format!("Unknown config key: {key}"))?;
            }
            let last = segments.last().context("Missing key")?;
            let existing = cursor
                .get_mut(*last)
                .with_context(|| format!("Unknown config key: {key}"))?;
            let parsed = toml::from_str::<toml::Value>(&format!("value = {raw}"))
                .ok()
                .and_then(|mut table| table.as_table_mut()?.remove("value"))
                .unwrap_or(toml::Value::String(raw));
            *existing = parsed;
            let candidate: Config = value.try_into()?;
            candidate.validate()?;
            let _lock = Lock::acquire(&root.join(".waveos/locks/config.lock"))?;
            std::fs::write(
                root.join("waveos.toml"),
                toml::to_string_pretty(&candidate)?,
            )?;
            println!("Configuration saved; restart a running daemon to apply it");
        }
        other => bail!("Unknown config command: {other}"),
    }
    Ok(())
}

async fn daemon(root: &Path, mut args: Args) -> Result<()> {
    let action = args.next()?;
    args.finish()?;
    match action.as_str() {
        "status" => println!(
            "{}",
            ipc::request(root, json!({"method":"ping"}))
                .await
                .context("Daemon is not reachable")?
        ),
        "stop" => println!(
            "{}",
            ipc::request(root, json!({"method":"shutdown"})).await?
        ),
        "start" => {
            match ipc::ping(root).await {
                Ok(_) => {
                    println!("Daemon already running");
                    return Ok(());
                }
                Err(error @ wave_core::Error::Conflict(_)) => return Err(error.into()),
                Err(_) => {}
            }
            let executable = std::env::current_exe()?.with_file_name("wave-daemon");
            if !executable.exists() {
                bail!(
                    "Build both binaries with cargo build --workspace before starting the daemon"
                );
            }
            let log_path = project::state_dir(root)?.join("daemon.log");
            let log = {
                use std::os::unix::fs::OpenOptionsExt;
                std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&log_path)?
            };
            let mut child = std::process::Command::new(executable)
                .arg("--root")
                .arg(root)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(log)
                .spawn()?;
            for _ in 0..100 {
                if let Some(status) = child.try_wait()? {
                    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
                    bail!(
                        "Daemon exited with {status}: {}; see {}",
                        log.trim(),
                        log_path.display()
                    );
                }
                if ipc::request(root, json!({"method":"ping"})).await.is_ok() {
                    println!("Daemon started");
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let _ = child.kill();
            bail!("Daemon did not become ready; see {}", log_path.display());
        }
        _ => bail!("Unknown daemon command: {action}"),
    }
    Ok(())
}

async fn runtime_command(mut args: Args, config: &Config) -> Result<()> {
    let action = args.next()?;
    match action.as_str() {
        "list" => {
            let json = args.flag("json");
            args.finish()?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(wave_core::runtimes::presets())?
                );
            } else {
                for preset in wave_core::runtimes::presets() {
                    println!(
                        "{:<10} {:<20} {}",
                        preset.id,
                        preset.name,
                        preset.command.join(" ")
                    );
                }
                for id in config.runtimes.keys() {
                    println!("{id:<10} {:<20} (config)", "custom");
                }
            }
        }
        "check" => {
            let id = args.next()?;
            args.finish()?;
            let report = wave_core::runtime_auth::check(config, &id)
                .await
                .ok_or_else(|| anyhow::anyhow!("Unknown runtime: {id}"))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        "models" => {
            let id = args.next()?;
            args.finish()?;
            let cwd = std::env::current_dir()?;
            let models = wave_core::runtime_auth::discover_models(config, &id, &cwd).await?;
            println!("{}", serde_json::to_string_pretty(&models)?);
        }
        "usage" => {
            let id = args.next()?;
            args.finish()?;
            let snapshot = wave_core::provider_usage::collect(config, &id).await?;
            println!("{}", serde_json::to_string_pretty(&snapshot)?);
        }
        _ => anyhow::bail!("Unknown runtime command: {action}"),
    }
    Ok(())
}
