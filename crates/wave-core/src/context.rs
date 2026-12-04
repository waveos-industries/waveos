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

pub fn task_pack_in(
    root: &Path,
    workspace: &Path,
    task: &crate::domain::Task,
    max_bytes: usize,
    redactor: &Redactor,
) -> Result<String> {
    let mut pack = format!("Task: {}\n{}\n\n", task.id, task.prompt);
    for name in ["AGENTS.md", ".waveos/spec.md"] {
        if root.join(name).exists() {
            let document = std::fs::read_to_string(project_file(root, Path::new(name))?)?;
            let content = if name.ends_with("spec.md") {
                slice(&document, &task.sections)?
            } else {
                document
            };
            pack.push_str(&format!("\n{name}\n{content}"));
        } else if name.ends_with("spec.md") && !task.sections.is_empty() {
            return Err(Error::Invalid(
                "Task references sections but .waveos/spec.md is missing".into(),
            ));
        }
    }
    let workspace_root = workspace.canonicalize()?;
    for file in &task.adrs {
        let path = Path::new(file);
        let resolved = project_file(workspace, path)?;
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
        pack.push_str(&format!("\nContext file {file}\n{document}"));
    }
    if pack.len() > max_bytes {
        return Err(Error::Invalid(
            "Required context exceeds configured limit; narrow the task".into(),
        ));
    }
    Ok(pack)
}
