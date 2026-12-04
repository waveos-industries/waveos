use crate::{Error, Result, context::compact};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

#[derive(Debug)]
pub struct CommandOutput {
    pub exit_code: Option<i32>,
    pub output: String,
    pub truncated: bool,
}

async fn drain(
    mut stream: impl tokio::io::AsyncRead + Unpin,
    limit: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::new();
    let mut buffer = [0_u8; 8192];
    let mut truncated = false;
    loop {
        let count = stream.read(&mut buffer).await?;
        if count == 0 {
            break;
        }
        output.extend_from_slice(&buffer[..count]);
        if output.len() > limit {
            truncated = true;
            output.drain(..output.len() - limit);
        }
    }
    Ok((output, truncated))
}

struct ProcessGuard {
    child: tokio::process::Child,
    group: Option<u32>,
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.group {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.start_kill();
    }
}

pub async fn run_command(
    args: &[String],
    cwd: &Path,
    timeout: Duration,
    limit: usize,
) -> Result<CommandOutput> {
    let (program, arguments) = args
        .split_first()
        .ok_or_else(|| Error::Invalid("Empty command".into()))?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let child = command.spawn()?;
    let pid = child.id();
    let mut child = ProcessGuard { child, group: pid };
    let stdout = child
        .child
        .stdout
        .take()
        .ok_or_else(|| Error::Invalid("Missing stdout".into()))?;
    let stderr = child
        .child
        .stderr
        .take()
        .ok_or_else(|| Error::Invalid("Missing stderr".into()))?;
    let stdout = tokio::spawn(drain(stdout, limit));
    let stderr = tokio::spawn(drain(stderr, limit));
    let status = tokio::time::timeout(timeout, child.child.wait()).await;
    if status.is_err() {
        #[cfg(unix)]
        if let Some(pid) = pid {
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .status()
                .await;
        }
        let _ = child.child.kill().await;
        stdout.abort();
        stderr.abort();
        return Err(Error::Invalid(format!(
            "Command timed out after {} seconds",
            timeout.as_secs_f64()
        )));
    }
    let status = status.map_err(|e| Error::Invalid(e.to_string()))??;
    let out = tokio::time::timeout(Duration::from_secs(2), stdout)
        .await
        .map_err(|_| Error::Invalid("Output stream remained open".into()))?
        .map_err(|e| Error::Invalid(e.to_string()))??;
    let err = tokio::time::timeout(Duration::from_secs(2), stderr)
        .await
        .map_err(|_| Error::Invalid("Error stream remained open".into()))?
        .map_err(|e| Error::Invalid(e.to_string()))??;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.0),
        String::from_utf8_lossy(&err.0)
    );
    Ok(CommandOutput {
        exit_code: status.code(),
        output: compact(&text, limit),
        truncated: out.1 || err.1 || text.len() > limit,
    })
}
