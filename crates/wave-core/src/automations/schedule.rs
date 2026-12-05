use crate::{Error, Result, extensions::manifest::validate_env_name, store::validate_id};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventSource {
    pub provider: String,
    pub secret_env: String,
    pub events: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<EventSource>,
    pub interval_secs: u64,
    pub enabled: bool,
    pub max_runs: u32,
    pub remaining_micros: u64,
    #[serde(default)]
    pub runs: u32,
    #[serde(default)]
    pub next_run: u64,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl Schedule {
    pub fn validate(&self) -> Result<()> {
        validate_id(&self.id)?;
        if self.title.trim().is_empty()
            || !(60..=86400).contains(&self.interval_secs)
            || self.max_runs == 0
            || self.max_runs > 1000
        {
            return Err(Error::Invalid(
                "Defina título, intervalo de 60 a 86400 segundos e limite de 1 a 1000 execuções"
                    .into(),
            ));
        }
        if self.task_id.is_empty() == self.loop_id.is_none() {
            return Err(Error::Invalid(
                "Escolha exatamente um alvo: tarefa modelo ou Loop".into(),
            ));
        }
        if let Some(event) = &self.event {
            validate_env_name(&event.secret_env)?;
            if event.provider != "github" || event.events.is_empty() {
                return Err(Error::Invalid(
                    "Eventos suportados: provider github com ao menos um tipo de evento".into(),
                ));
            }
        }
        Ok(())
    }
}
