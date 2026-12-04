use super::*;
use futures::FutureExt;
use serde::Deserialize;
use std::sync::atomic::Ordering;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    command: String,
    task: Option<String>,
}
struct Busy(Shared);
impl Drop for Busy {
    fn drop(&mut self) {
        self.0.terminal_active.store(false, Ordering::Release);
    }
}

pub(super) async fn execute(
    State(app): State<Shared>,
    Json(input): Json<Command>,
) -> ApiResult<Json<Value>> {
    if input.command.trim().is_empty() || input.command.len() > 16_000 {
        return Err(anyhow::anyhow!("Informe um comando de até 16 KB").into());
    }
    if provider::redact(&input.command, "WAVE_API_KEY") != input.command {
        return Err(anyhow::anyhow!(
            "O comando contém um segredo configurado; use a variável de ambiente"
        )
        .into());
    }
    if app
        .terminal_active
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(anyhow::anyhow!("Já existe um comando em execução").into());
    }
    let _busy = Busy(app.clone());
    let _ = app.terminal_cancel.notified().now_or_never();
    let root = files::workspace(&app, input.task.as_deref()).await?;
    let _lock = files::writer_lock(&app, input.task.as_deref()).await?;
    if app
        .store
        .list()
        .await?
        .iter()
        .any(|task| task.state.active())
    {
        return Err(anyhow::anyhow!(
            "Aguarde ou pare os agentes antes de executar comandos manuais"
        )
        .into());
    }
    let config = Config::load(&app.root)?;
    let id = format!("CMD-{}", catalog::now_nanos());
    let mut entry = json!({"id":id,"command":input.command,"cwd":root,"output":"","exit_code":null,"state":"running"});
    app.store.put_document("terminal", &id, &entry).await?;
    let command = vec!["sh".into(), "-c".into(), input.command];
    let output = tokio::select! {
        result=wave_core::process::run_command(&command,&root,Duration::from_secs(config.policy.timeout_secs),100_000)=>result,
        _=app.terminal_cancel.notified()=>Err(wave_core::Error::Invalid("Comando interrompido pelo usuário".into())),
    };
    match output {
        Ok(output) => {
            entry["output"] = json!(provider::redact(&output.output, "WAVE_API_KEY"));
            entry["exit_code"] = json!(output.exit_code);
            entry["state"] = json!("finished");
        }
        Err(error) => {
            entry["output"] = json!(provider::redact(&error.to_string(), "WAVE_API_KEY"));
            entry["state"] = json!("stopped");
        }
    }
    app.store.put_document("terminal", &id, &entry).await?;
    let history = app.store.documents("terminal").await?;
    for item in history.iter().take(history.len().saturating_sub(30)) {
        if let Some(id) = item["id"].as_str() {
            app.store.delete_document("terminal", id).await?;
        }
    }
    Ok(Json(entry))
}

pub(super) async fn cancel(State(app): State<Shared>) -> Json<Value> {
    if app.terminal_active.load(Ordering::Acquire) {
        app.terminal_cancel.notify_one();
    }
    Json(json!({"ok":true}))
}
