use crate::{Error, Result, config::Config, store::Store};
use std::{fs::OpenOptions, io::Write, path::Path};

pub async fn init(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    if !root.join(".git").exists() {
        return Err(Error::Invalid(
            "Initialize a Git repository before wave init".into(),
        ));
    }
    let path = root.join("waveos.toml");
    if !path.exists() {
        let text = toml::to_string_pretty(&Config::default())
            .map_err(|e| Error::Invalid(e.to_string()))?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(text.as_bytes())?;
    }
    std::fs::create_dir_all(root.join(".waveos/tasks"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.join(".waveos"), std::fs::Permissions::from_mode(0o700))?;
    }
    let ignore = root.join(".gitignore");
    let existing = if ignore.exists() {
        std::fs::read_to_string(&ignore)?
    } else {
        String::new()
    };
    if !existing
        .lines()
        .any(|line| matches!(line.trim(), ".waveos/" | "/.waveos/"))
    {
        let mut file = OpenOptions::new().append(true).create(true).open(ignore)?;
        if !existing.is_empty() && !existing.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        file.write_all(b".waveos/\n")?;
    }
    Store::open(&root).await?.close().await;
    Ok(())
}

pub async fn export_tasks(root: &Path, store: &Store) -> Result<()> {
    let mut output = String::from(
        "# Tasks\n\nSQLite is the source of truth. This file is a generated snapshot.\n\n",
    );
    for task in store.list().await? {
        output.push_str(&format!(
            "- [{}] {}: {} ({:?})\n",
            if task.state == crate::domain::State::Done {
                "x"
            } else {
                " "
            },
            task.id,
            task.title.replace(['\r', '\n'], " "),
            task.state
        ));
    }
    std::fs::create_dir_all(root.join(".waveos/tasks"))?;
    std::fs::write(root.join(".waveos/tasks/_tasks.md"), output)?;
    std::fs::create_dir_all(root.join(".waveos/memory"))?;
    for task in store
        .list()
        .await?
        .iter()
        .filter(|task| task.state == crate::domain::State::Done)
    {
        let events = store.events(&task.id).await?;
        let summary = events
            .iter()
            .rev()
            .find(|event| event["kind"] == "agent_summary")
            .and_then(|event| event["payload"].as_str())
            .unwrap_or("See persisted evidence and task acceptance criteria.");
        let memory = format!(
            "# {}: {}\n\n{}\n\nVerification: {:?}\nWorkspace: {}\n",
            task.id,
            task.title,
            summary,
            task.verify,
            task.workspace.as_deref().unwrap_or("planning")
        );
        std::fs::write(
            root.join(".waveos/memory").join(format!("{}.md", task.id)),
            memory,
        )?;
    }
    Ok(())
}
