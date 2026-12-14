use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

const NAME_LIMIT: usize = 60;
const EMAIL_LIMIT: usize = 254;
static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Orange,
    Emerald,
    Teal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub name: String,
    pub email: String,
    pub accent: Accent,
    pub joined_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeInput {
    pub name: String,
    #[serde(default)]
    pub email: String,
    pub accent: Accent,
}

pub fn path() -> Result<PathBuf> {
    Ok(crate::project::user_dir()?.join("me.json"))
}

pub fn load(path: &Path) -> Option<Me> {
    let me: Me = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (valid_name(&me.name).is_ok() && valid_email(&me.email).is_ok()).then_some(me)
}

pub fn save(path: &Path, input: MeInput, now: i64) -> Result<Me> {
    let name = input.name.trim();
    let email = input.email.trim();
    valid_name(name)?;
    valid_email(email)?;
    let _saving = SAVING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let me = Me {
        name: name.to_owned(),
        email: email.to_owned(),
        accent: input.accent,
        joined_at: load(path).map_or(now, |previous| previous.joined_at),
    };
    write_private(path, &serde_json::to_vec_pretty(&me)?)?;
    Ok(me)
}

fn valid_name(name: &str) -> Result<()> {
    let length = name.chars().count();
    if name.trim() != name || length == 0 || length > NAME_LIMIT {
        return Err(Error::Invalid(format!(
            "Informe um nome com 1 a {NAME_LIMIT} caracteres"
        )));
    }
    Ok(())
}

fn valid_email(email: &str) -> Result<()> {
    if email.is_empty() {
        return Ok(());
    }
    let shaped = email.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && !domain.is_empty() && !domain.contains('@')
    });
    if !shaped || email.chars().any(char::is_whitespace) || email.chars().count() > EMAIL_LIMIT {
        return Err(Error::Invalid(
            "Informe um e-mail no formato nome@dominio ou deixe em branco".into(),
        ));
    }
    Ok(())
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    Ok(written?)
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::unwrap_used,
        reason = "Fixture setup errors must fail the test"
    )]

    use super::*;

    fn input(name: &str, email: &str) -> MeInput {
        MeInput {
            name: name.into(),
            email: email.into(),
            accent: Accent::Teal,
        }
    }

    #[test]
    fn saves_and_loads_a_profile() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("me.json");
        let saved = save(&file, input("  Ana Souza ", " ana@example.com "), 100).unwrap();
        assert_eq!(saved.name, "Ana Souza");
        assert_eq!(saved.email, "ana@example.com");
        assert_eq!(saved.accent, Accent::Teal);
        assert_eq!(load(&file), Some(saved));
    }

    #[test]
    fn keeps_joined_at_on_update() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("me.json");
        save(&file, input("Ana", ""), 100).unwrap();
        let updated = save(&file, input("Ana Souza", ""), 200).unwrap();
        assert_eq!(updated.joined_at, 100);
        assert_eq!(load(&file).unwrap().name, "Ana Souza");
    }

    #[cfg(unix)]
    #[test]
    fn writes_private_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("me.json");
        save(&file, input("Ana", ""), 1).unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn invalid_file_counts_as_no_profile() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("me.json");
        assert_eq!(load(&file), None);
        for content in [
            "{",
            r#"{"name":"","email":"","accent":"orange","joined_at":1}"#,
            r#"{"name":"Ana","email":"","accent":"purple","joined_at":1}"#,
            r#"{"name":"Ana","email":"nope","accent":"orange","joined_at":1}"#,
        ] {
            std::fs::write(&file, content).unwrap();
            assert_eq!(load(&file), None, "{content}");
        }
        std::fs::write(&file, "{").unwrap();
        save(&file, input("Ana", ""), 5).unwrap();
        assert_eq!(load(&file).unwrap().joined_at, 5);
    }

    #[test]
    fn concurrent_saves_keep_a_valid_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = std::sync::Arc::new(dir.path().join("me.json"));
        let workers: Vec<_> = (0..32)
            .map(|index| {
                let file = file.clone();
                std::thread::spawn(move || {
                    let accent = if index % 2 == 0 {
                        Accent::Teal
                    } else {
                        Accent::Emerald
                    };
                    save(
                        &file,
                        MeInput {
                            name: "Ana".into(),
                            email: String::new(),
                            accent,
                        },
                        1,
                    )
                })
            })
            .collect();
        for worker in workers {
            assert!(worker.join().unwrap().is_ok());
        }
        assert!(load(&file).is_some());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_invalid_fields() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("me.json");
        let long_email = format!("{}@example.com", "a".repeat(243));
        assert_eq!(long_email.chars().count(), 255);
        for (name, email) in [
            ("   ", ""),
            (&"é".repeat(61)[..], ""),
            ("Ana", "a@"),
            ("Ana", "@b"),
            ("Ana", "ab"),
            ("Ana", "a b@c"),
            ("Ana", &long_email[..]),
        ] {
            assert!(
                matches!(save(&file, input(name, email), 1), Err(Error::Invalid(_))),
                "{name:?} {email:?}"
            );
            assert!(!file.exists());
        }
        assert!(save(&file, input(&"é".repeat(60), ""), 1).is_ok());
    }
}
