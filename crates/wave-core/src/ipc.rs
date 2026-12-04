use crate::{Error, Result};
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

pub async fn request(root: &Path, request: Value) -> Result<Value> {
    let operation = async {
        let mut stream = UnixStream::connect(root.join(".waveos/daemon.sock")).await?;
        let mut bytes = serde_json::to_vec(&request)?;
        bytes.push(b'\n');
        stream.write_all(&bytes).await?;
        let mut reader = BufReader::new(stream.take(4_000_001));
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.len() > 4_000_000 {
            return Err(Error::Invalid("Daemon response too large".into()));
        }
        let response: Value = serde_json::from_str(&line)?;
        if let Some(error) = response.get("error") {
            return Err(Error::Invalid(
                error.as_str().unwrap_or("Daemon error").into(),
            ));
        }
        Ok(response)
    };
    tokio::time::timeout(Duration::from_secs(10), operation)
        .await
        .map_err(|_| Error::Invalid("Daemon request timed out".into()))?
}
