use crate::{Error, Result, redaction::Redactor};
use std::path::{Path, PathBuf};

pub fn slice(document: &str, sections: &[String]) -> Result<String> {
    if sections.is_empty() {
        return Ok(document.to_owned());
    }
    let mut output = String::new();
    let mut current: Option<String> = None;
    let mut found = std::collections::HashSet::new();
    for line in document.lines() {
        if let Some(name) = line
            .trim()
            .strip_prefix("<!-- section:")
            .and_then(|s| s.strip_suffix("-->"))
        {
            let name = name.trim().to_owned();
            if sections.contains(&name) {
                found.insert(name.clone());
            }
            current = Some(name);
        }
        if current.as_ref().is_none_or(|name| sections.contains(name)) {
            output.push_str(line);
            output.push('\n');
        }
    }
    for name in sections {
        if !found.contains(name) {
            return Err(Error::Invalid(format!("Missing context section: {name}")));
        }
    }
    Ok(output)
}

pub fn compact(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let marker = "[truncated]\n";
    if max_bytes < marker.len() {
        return text
            .chars()
            .take_while({
                let mut n = 0;
                move |ch| {
                    n += ch.len_utf8();
                    n <= max_bytes
                }
            })
            .collect();
    }
    let mut start = text.len() - (max_bytes - marker.len());
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("{marker}{}", &text[start..])
}

pub fn is_protected(path: &Path) -> bool {
    path.components().any(|component| {
        component.as_os_str().to_str().is_some_and(|part| {
            matches!(
                part,
                ".git"
                    | ".waveos"
                    | ".env"
                    | "credentials"
                    | "id_rsa"
                    | "id_ed25519"
                    | ".npmrc"
                    | ".pypirc"
                    | ".netrc"
                    | ".git-credentials"
                    | ".aws"
                    | ".ssh"
                    | ".gnupg"
            ) || part.starts_with(".env.")
                || part.ends_with(".pem")
                || part.ends_with(".key")
        })
    })
}

pub fn project_file(root: &Path, relative: &Path) -> Result<PathBuf> {
    let path = root.join(relative).canonicalize()?;
    if !path.starts_with(root.canonicalize()?) {
        return Err(Error::Invalid("Context path escapes project".into()));
    }
    Ok(path)
}

pub fn task_pack(
    root: &Path,
    task: &crate::domain::Task,
    max_bytes: usize,
    redactor: &Redactor,
) -> Result<String> {
    task_pack_in(root, root, task, max_bytes, redactor)
}

pub struct PackDocument {
    pub name: String,
    pub content: String,
    pub signature: String,
}

pub struct PackParts {
    pub header: String,
    pub documents: Vec<PackDocument>,
}

impl PackParts {
    pub fn render(&self) -> String {
        let mut pack = self.header.clone();
        for document in &self.documents {
            pack.push_str(&document.content);
        }
        pack
    }

    pub fn signatures(&self) -> std::collections::BTreeMap<String, String> {
        self.documents
            .iter()
            .map(|document| (document.name.clone(), document.signature.clone()))
            .collect()
    }

    pub fn changed_documents(
        &self,
        previous: &std::collections::BTreeMap<String, String>,
    ) -> String {
        self.documents
            .iter()
            .filter(|document| previous.get(&document.name) != Some(&document.signature))
            .map(|document| document.content.as_str())
            .collect()
    }

    pub fn render_changed(
        &self,
        previous: &std::collections::BTreeMap<String, String>,
    ) -> (String, usize) {
        let mut pack = self.header.clone();
        let mut unchanged = 0;
        for document in &self.documents {
            if previous.get(&document.name) == Some(&document.signature) {
                unchanged += 1;
            } else {
                pack.push_str(&document.content);
            }
        }
        if unchanged > 0 {
            pack.push_str(&format!(
                "\n{unchanged} context document(s) unchanged since the previous turn\n"
            ));
        }
        (pack, unchanged)
    }
}

fn document_part(name: &str, label: String, body: &str) -> PackDocument {
    use sha2::{Digest, Sha256};
    let signature = Sha256::digest(body.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    PackDocument {
        name: name.to_owned(),
        content: format!("\n{label}\n{body}"),
        signature,
    }
}

pub fn task_pack_in(
    root: &Path,
    workspace: &Path,
    task: &crate::domain::Task,
    max_bytes: usize,
    redactor: &Redactor,
) -> Result<String> {
    Ok(task_pack_parts_in(root, workspace, task, max_bytes, redactor)?.render())
}

pub fn task_pack_parts_in(
    root: &Path,
    workspace: &Path,
    task: &crate::domain::Task,
    max_bytes: usize,
    redactor: &Redactor,
) -> Result<PackParts> {
    let header = format!("Task: {}\n{}\n\n", task.id, task.prompt);
    let mut documents = Vec::new();
    for name in ["AGENTS.md", ".waveos/spec.md"] {
        if root.join(name).exists() {
            let document = std::fs::read_to_string(project_file(root, Path::new(name))?)?;
            let content = if name.ends_with("spec.md") {
                slice(&document, &task.sections)?
            } else {
                document
            };
            documents.push(document_part(name, name.to_owned(), &content));
        } else if name.ends_with("spec.md") && !task.sections.is_empty() {
            return Err(Error::Invalid(
                "Task references sections but .waveos/spec.md is missing".into(),
            ));
        }
    }
    let workspace_root = workspace.canonicalize()?;
    for file in &task.adrs {
        let path = Path::new(file);
        let resolved = project_file(workspace, path).map_err(|error| match error {
            Error::Io(error) => Error::Io(std::io::Error::new(
                error.kind(),
                format!("Context file {file}: {error}"),
            )),
            other => other,
        })?;
        let target = resolved.strip_prefix(&workspace_root).unwrap_or(&resolved);
        if is_protected(path) || is_protected(target) {
            return Err(Error::Invalid(
                "Protected file cannot be included in agent context".into(),
            ));
        }
        let document = std::fs::read_to_string(resolved)?;
        if document != redactor.redact(&document) {
            return Err(Error::Invalid(
                "Context contains a configured secret; remove it before continuing".into(),
            ));
        }
        documents.push(document_part(
            file,
            format!("Context file {file}"),
            &document,
        ));
    }
    let parts = PackParts { header, documents };
    if parts.render().len() > max_bytes {
        return Err(Error::Invalid(
            "Required context exceeds configured limit; narrow the task".into(),
        ));
    }
    Ok(parts)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod pack_tests {
    use super::*;

    #[test]
    fn unchanged_documents_are_omitted_from_a_follow_up_pack() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), "rules").unwrap();
        let task = crate::domain::Task::new("TASK-1".into(), "do it".into(), 1, 1);
        let redactor = Redactor::from_env([]);
        let parts = task_pack_parts_in(dir.path(), dir.path(), &task, 10_000, &redactor).unwrap();
        let (same, unchanged) = parts.render_changed(&parts.signatures());
        assert_eq!(unchanged, 1);
        assert!(!same.contains("rules"));
        let (full, none) = parts.render_changed(&Default::default());
        assert_eq!(none, 0);
        assert_eq!(full, parts.render());
        std::fs::write(dir.path().join("AGENTS.md"), "new rules").unwrap();
        let changed = task_pack_parts_in(dir.path(), dir.path(), &task, 10_000, &redactor).unwrap();
        let (delta, unchanged) = changed.render_changed(&parts.signatures());
        assert_eq!(unchanged, 0);
        assert!(delta.contains("new rules"));
    }

    #[test]
    fn a_missing_context_file_is_named_in_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut task = crate::domain::Task::new("TASK-1".into(), "do it".into(), 1, 1);
        task.adrs = vec!["docs/missing-adr.md".into()];
        let error = task_pack(dir.path(), &task, 10_000, &Redactor::from_env([]))
            .err()
            .unwrap();
        assert!(error.to_string().contains("docs/missing-adr.md"));
        assert!(matches!(error.kind(), crate::ErrorKind::NotFound));
    }
}
