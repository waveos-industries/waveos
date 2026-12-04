use crate::{Error, Result, config::Model, store::Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Component, Path},
    time::Duration,
};

pub const EDIT_INSTRUCTIONS: &str = "You are implementing a repository task. Return only a JSON object with summary (string) and files (array of {path,content}). Use relative paths and complete file contents. An empty files array is allowed for analysis. Do not include secrets. Never modify .git or .waveos. No code comments. Meet the task acceptance criteria. The verification command is controlled by the host. Do not claim success without evidence.";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Completion {
    pub summary: String,
    pub files: Vec<Change>,
}

#[derive(Debug)]
pub struct ApiResponse {
    pub text: String,
    pub cost_micros: u64,
    pub tokens: u64,
}

fn priced(tokens: u64, price: u64) -> Result<u64> {
    tokens
        .checked_mul(price)
        .and_then(|n| n.checked_add(999_999))
        .map(|n| n / 1_000_000)
        .ok_or_else(|| Error::Invalid("Price calculation overflow".into()))
}

pub async fn complete(
    store: &Store,
    task_id: &str,
    model: &Model,
    system: &str,
    prompt: &str,
    timeout: Duration,
) -> Result<ApiResponse> {
    if model.endpoint.is_empty() || model.name.is_empty() {
        return Err(Error::Invalid(
            "Configure endpoint and model name before executing".into(),
        ));
    }
    if model.input_micros_per_million == 0 || model.output_micros_per_million == 0 {
        return Err(Error::Invalid(
            "Configure nonzero provider prices before executing".into(),
        ));
    }
    crate::config::validate_endpoint(&model.endpoint)?;
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Invalid("Cannot initialize HTTP client".into()))?;
    let input_bound = u64::try_from(system.len() + prompt.len())
        .map_err(|_| Error::Invalid("Prompt too large".into()))?
        .checked_add(2048)
        .ok_or_else(|| Error::Invalid("Prompt overflow".into()))?;
    let output_bound = u64::from(model.max_output_tokens);
    let tokens_bound = input_bound
        .checked_add(output_bound)
        .ok_or_else(|| Error::Invalid("Token bound overflow".into()))?;
    let cost_bound = priced(input_bound, model.input_micros_per_million)?
        .checked_add(priced(output_bound, model.output_micros_per_million)?)
        .ok_or_else(|| Error::Invalid("Cost bound overflow".into()))?;
    let mut request = client.post(&model.endpoint).json(&json!({"model":model.name,"messages":[{"role":"system","content":system},{"role":"user","content":prompt}],"max_tokens":model.max_output_tokens,"response_format":{"type":"json_object"}}));
    if let Ok(key) = std::env::var(&model.api_key_env) {
        request = request.bearer_auth(key);
    }
    let request = request
        .build()
        .map_err(|_| Error::Invalid("Provider request configuration is invalid".into()))?;
    store.reserve(task_id, cost_bound, tokens_bound).await?;
    let operation = async {
        let mut response = client.execute(request).await.map_err(|_| Error::Invalid("Provider request failed; reserved budget retained as spent because billing is unknown".into()))?;
        if !response.status().is_success() {
            let code=response.status().as_u16();
            if matches!(code,400|401|403|404|422|429) { store.settle(task_id,0,0).await?; }
            return Err(Error::Invalid(format!("Provider returned HTTP {code}")));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Invalid("Provider response interrupted".into()))? {
            if bytes.len() + chunk.len() > 4_000_000 { return Err(Error::Invalid("Provider response exceeds 4 MB".into())); }
            bytes.extend_from_slice(&chunk);
        }
        let body: Value = serde_json::from_slice(&bytes)?;
        account_response(store,task_id,model,&body,Bounds {input:input_bound,output:output_bound,cost:cost_bound}).await
    }.await;
    if operation.is_err() {
        store.settle_reserved(task_id).await?;
    }
    operation
}

struct Bounds {
    input: u64,
    output: u64,
    cost: u64,
}

async fn account_response(
    store: &Store,
    task_id: &str,
    model: &Model,
    body: &Value,
    bounds: Bounds,
) -> Result<ApiResponse> {
    let input = body
        .pointer("/usage/prompt_tokens")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::Invalid("Provider must report prompt usage".into()))?;
    let output = body
        .pointer("/usage/completion_tokens")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::Invalid("Provider must report completion usage".into()))?;
    let tokens = input
        .checked_add(output)
        .ok_or_else(|| Error::Invalid("Usage overflow".into()))?;
    let cost = priced(input, model.input_micros_per_million)?
        .checked_add(priced(output, model.output_micros_per_million)?)
        .ok_or_else(|| Error::Invalid("Cost overflow".into()))?;
    store.settle(task_id, cost, tokens).await?;
    if input > bounds.input || output > bounds.output || cost > bounds.cost {
        return Err(Error::Invalid(
            "Provider exceeded configured bounds; execution requires review".into(),
        ));
    }
    let text = body
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Invalid("Provider response has no content".into()))?
        .to_owned();
    if body
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        != Some("stop")
    {
        return Err(Error::Invalid(
            "Provider response was incomplete; reported usage was charged".into(),
        ));
    }
    Ok(ApiResponse {
        text,
        cost_micros: cost,
        tokens,
    })
}

pub fn apply_changes(root: &Path, completion: &Completion) -> Result<()> {
    let root = root.canonicalize()?;
    let mut paths = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for change in &completion.files {
        let relative = Path::new(&change.path);
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || relative
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some(".git" | ".waveos" | ".env")))
        {
            return Err(Error::Invalid(format!(
                "Protected or invalid path: {}",
                change.path
            )));
        }
        if !seen.insert(&change.path) {
            return Err(Error::Invalid("Duplicate file changes".into()));
        }
        let mut current = root.clone();
        for component in relative.components() {
            current.push(component);
            if let Ok(metadata) = std::fs::symlink_metadata(&current)
                && metadata.file_type().is_symlink()
            {
                return Err(Error::Invalid(
                    "Agent cannot write through symbolic links".into(),
                ));
            }
        }
        if current.is_dir() {
            return Err(Error::Invalid("File change targets a directory".into()));
        }
        paths.push(current);
    }
    for (index, path) in paths.iter().enumerate() {
        if paths
            .iter()
            .enumerate()
            .any(|(other, candidate)| index != other && candidate.starts_with(path))
        {
            return Err(Error::Invalid(
                "File changes conflict with a directory path".into(),
            ));
        }
        let mut parent = path.parent();
        while let Some(directory) = parent {
            if directory == root {
                break;
            }
            if directory.exists() && !directory.is_dir() {
                return Err(Error::Invalid("File parent is not a directory".into()));
            }
            parent = directory.parent();
        }
    }
    let backups: Vec<_> = paths
        .iter()
        .map(|path| {
            if path.exists() {
                std::fs::read(path).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<std::io::Result<_>>()?;
    let mut written = Vec::new();
    for (index, (change, path)) in completion.files.iter().zip(paths.iter()).enumerate() {
        let write_result = (|| {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, &change.content)
        })();
        if let Err(error) = write_result {
            written.push(index);
            for previous in written.into_iter().rev() {
                match &backups[previous] {
                    Some(content) => std::fs::write(&paths[previous], content)?,
                    None => {
                        if paths[previous].exists() {
                            std::fs::remove_file(&paths[previous])?;
                        }
                    }
                }
            }
            return Err(error.into());
        }
        written.push(index);
    }
    Ok(())
}

pub fn redact(text: &str, key_env: &str) -> String {
    let mut output = text.to_owned();
    for (name, value) in std::env::vars() {
        let sensitive = name == key_env
            || ["TOKEN", "SECRET", "PASSWORD", "API_KEY"]
                .iter()
                .any(|word| name.to_uppercase().contains(word));
        if sensitive && value.len() >= 4 {
            output = output.replace(&value, "[REDACTED]");
        }
    }
    output
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn incomplete_response_charges_known_usage_instead_of_entire_reservation() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        store
            .insert(&crate::domain::Task::new(
                "TASK-1".into(),
                "test".into(),
                1000,
                1000,
            ))
            .await
            .unwrap();
        store.reserve("TASK-1", 100, 100).await.unwrap();
        let model = Model {
            input_micros_per_million: 1_000_000,
            output_micros_per_million: 1_000_000,
            ..Default::default()
        };
        let body = json!({"usage":{"prompt_tokens":10,"completion_tokens":5},"choices":[{"finish_reason":"length","message":{"content":"incomplete"}}]});
        assert!(
            account_response(
                &store,
                "TASK-1",
                &model,
                &body,
                Bounds {
                    input: 50,
                    output: 50,
                    cost: 100
                }
            )
            .await
            .is_err()
        );
        store.settle_reserved("TASK-1").await.unwrap();
        assert_eq!(store.get("TASK-1").await.unwrap().spent_micros, 15);
    }

    #[tokio::test]
    async fn successful_response_releases_unused_reservation() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        store
            .insert(&crate::domain::Task::new(
                "TASK-1".into(),
                "test".into(),
                1000,
                1000,
            ))
            .await
            .unwrap();
        store.reserve("TASK-1", 100, 100).await.unwrap();
        let model = Model {
            input_micros_per_million: 1_000_000,
            output_micros_per_million: 1_000_000,
            ..Default::default()
        };
        let body = json!({"usage":{"prompt_tokens":10,"completion_tokens":5},"choices":[{"finish_reason":"stop","message":{"content":"done"}}]});
        let response = account_response(
            &store,
            "TASK-1",
            &model,
            &body,
            Bounds {
                input: 50,
                output: 50,
                cost: 100,
            },
        )
        .await
        .unwrap();
        assert_eq!(response.text, "done");
        assert!(store.reserve("TASK-1", 985, 985).await.is_ok());
    }
}
