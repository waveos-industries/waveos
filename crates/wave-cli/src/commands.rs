use crate::{args::Args, board, extensions, marketplace, profile};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use wave_core::{
    config::Config,
    context::task_pack,
    domain::{State, Task, Tier},
    engine::Engine,
    ipc,
    planning::{self, Plan},
    project,
    redaction::Redactor,
    router,
    store::{Store, validate_id},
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
wave task run ID [--mode branch|worktree] [--tier fast|deep] [--daemon]
wave task cancel ID
wave approve ID [--permission HASH] [--extra-micros N] [--extra-tokens N]
wave status [--json]
wave budget
wave board [--once]
wave route TEXT
wave profile list [--json]
wave profile create ID NAME
wave profile use ID
wave profile rename ID NAME
wave profile delete ID
wave extension list|preview|install|update|enable|disable|input|remove ...
wave marketplace search|info|refresh|sources ...
wave recover
wave daemon start|stop|status
wave ui [--port 4321] [--open]

Prices and budgets use integer microdollars (1 USD = 1000000 micros).
Verification is an argv array. Shell execution requires an explicit sh -c.
Paid execution requires configuration. ACP defaults to strict-budget refusal.
"#;

pub async fn error_redactor(raw: Vec<String>) -> Redactor {
    let root = match Args(raw).option("root") {
        Ok(Some(root)) => Some(PathBuf::from(root)),
        Ok(None) => std::env::current_dir().ok(),
        Err(_) => None,
    };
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
    if args.flag("help") || args.0.first().is_some_and(|s| s == "-h") || args.0.is_empty() {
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
    let config = Config::load(&root).context("Run wave init in this Git repository first")?;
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
            args.finish()?;
            println!("Recovered {} interrupted tasks", engine.recover().await?);
        }
        "task" => task_command(&root, args, &config, &store, &engine).await?,
        "profile" => profile::run(&store, args).await?,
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
            if ipc::request(root, json!({"method":"ping"})).await.is_ok() {
                println!("Daemon already running");
                return Ok(());
            }
            let executable = std::env::current_exe()?.with_file_name("wave-daemon");
            if !executable.exists() {
                bail!(
                    "Build both binaries with cargo build --workspace before starting the daemon"
                );
            }
            let mut child = std::process::Command::new(executable)
                .arg("--root")
                .arg(root)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            for _ in 0..100 {
                if let Some(status) = child.try_wait()? {
                    bail!(
                        "Daemon exited with {status}; run wave-daemon --root PATH in the foreground for diagnostics"
                    );
                }
                if ipc::request(root, json!({"method":"ping"})).await.is_ok() {
                    println!("Daemon started");
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let _ = child.kill();
            bail!("Daemon did not become ready");
        }
        _ => bail!("Unknown daemon command: {action}"),
    }
    Ok(())
}
