use crate::{Result, config::Config, store::Store};
use serde_json::Value;

#[derive(Clone)]
pub struct Redactor {
    values: Vec<String>,
}

impl Redactor {
    pub fn from_env<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let names: Vec<_> = names.into_iter().collect();
        let values = std::env::vars().filter_map(|(name, value)| {
            let sensitive = names.contains(&name.as_str())
                || ["TOKEN", "SECRET", "PASSWORD", "API_KEY"]
                    .iter()
                    .any(|word| name.to_uppercase().contains(word));
            (sensitive && value.len() >= 4).then_some(value)
        });
        let mut redactor = Self { values: Vec::new() };
        redactor.extend(values);
        redactor
    }

    pub async fn for_config(config: &Config, store: &Store) -> Result<Self> {
        let agents = store.documents("agents").await?;
        let published = store.agent_credential_envs().await?;
        let hooks: Vec<String> = store
            .documents("schedules")
            .await?
            .iter()
            .filter_map(|schedule| schedule.pointer("/event/secret_env")?.as_str())
            .map(str::to_owned)
            .collect();
        let names =
            Self::model_names(config)
                .chain(agents.iter().filter_map(|agent| {
                    agent.pointer("/model/api_key_env").and_then(Value::as_str)
                }))
                .chain(published.iter().map(String::as_str))
                .chain(hooks.iter().map(String::as_str));
        Ok(Self::from_env(names))
    }

    pub fn for_models(config: &Config) -> Self {
        Self::from_env(Self::model_names(config))
    }

    fn model_names(config: &Config) -> impl Iterator<Item = &str> {
        [
            config.models.fast.api_key_env.as_str(),
            config.models.deep.api_key_env.as_str(),
            "WAVE_API_KEY",
        ]
        .into_iter()
    }

    pub fn extend(&mut self, values: impl IntoIterator<Item = String>) {
        self.values
            .extend(values.into_iter().filter(|value| value.len() >= 4));
        self.values
            .sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        self.values.dedup();
    }

    pub fn redact(&self, text: &str) -> String {
        self.values.iter().fold(text.to_owned(), |text, value| {
            text.replace(value, "[REDACTED]")
        })
    }

    pub fn redact_json(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.redact(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.redact_json(item)),
            Value::Object(items) => items.values_mut().for_each(|item| self.redact_json(item)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_values_are_fully_redacted() {
        let mut redactor = Redactor { values: Vec::new() };
        redactor.extend(["fictional-auth".into(), "fictional-auth-longer".into()]);
        assert_eq!(
            redactor.redact("fictional-auth-longer fictional-auth"),
            "[REDACTED] [REDACTED]"
        );
    }

    #[test]
    fn json_redaction_preserves_structure_and_handles_escaped_characters() {
        let mut redactor = Redactor { values: Vec::new() };
        redactor.extend(["fictional\"auth\nvalue".into()]);
        let mut value = serde_json::json!({"events":[{"output":"fictional\"auth\nvalue"}],"count":2,"active":true});
        redactor.redact_json(&mut value);
        assert_eq!(
            value,
            serde_json::json!({"events":[{"output":"[REDACTED]"}],"count":2,"active":true})
        );
    }
}
