pub mod agent_plugin;
pub mod cache;
pub mod hosted_mcp;
pub mod lifecycle;
pub mod manifest;
pub mod mcp_probe;
pub mod oauth;
pub mod registry;
pub mod resolve;
pub mod resources;
pub mod runtime;
pub mod runtime_mcp;
pub mod secrets;
pub mod trust;
pub mod wave_format;

use crate::{Error, Result};
use manifest::Manifest;
use std::path::Path;

pub fn load(root: &Path) -> Result<Manifest> {
    let root = root.canonicalize().map_err(|_| {
        Error::Invalid(format!("Extension directory not found: {}", root.display()))
    })?;
    let native = root.join(wave_format::FILE_NAME);
    if native.is_file() {
        return wave_format::parse(&root, &std::fs::read_to_string(native)?);
    }
    match agent_plugin::locate(&root) {
        Some(descriptor) => agent_plugin::load(&root, &descriptor),
        None => Err(Error::Invalid(format!(
            "No {} or plugin.json found in {}",
            wave_format::FILE_NAME,
            root.display()
        ))),
    }
}
