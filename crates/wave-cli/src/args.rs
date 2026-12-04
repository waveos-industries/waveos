use anyhow::{Context, Result, bail};

pub struct Args(pub Vec<String>);

impl Args {
    pub fn option(&mut self, name: &str) -> Result<Option<String>> {
        let key = format!("--{name}");
        let prefix = format!("{key}=");
        if let Some(index) = self
            .0
            .iter()
            .position(|value| value == &key || value.starts_with(&prefix))
        {
            let value = self.0.remove(index);
            if let Some(value) = value.strip_prefix(&prefix) {
                return Ok(Some(value.to_owned()));
            }
            if index >= self.0.len() || self.0[index].starts_with("--") {
                bail!("{key} requires a value");
            }
            return Ok(Some(self.0.remove(index)));
        }
        Ok(None)
    }

    pub fn options(&mut self, name: &str) -> Result<Vec<String>> {
        let mut values = Vec::new();
        while let Some(value) = self.option(name)? {
            values.push(value);
        }
        Ok(values)
    }

    pub fn flag(&mut self, name: &str) -> bool {
        let key = format!("--{name}");
        if let Some(index) = self.0.iter().position(|value| value == &key) {
            self.0.remove(index);
            true
        } else {
            false
        }
    }

    pub fn next(&mut self) -> Result<String> {
        if self.0.is_empty() {
            bail!("Missing argument; see wave --help");
        }
        let value = self.0.remove(0);
        if value.starts_with('-') {
            bail!("Unexpected option: {value}");
        }
        Ok(value)
    }

    pub fn number(&mut self, name: &str, default: u64) -> Result<u64> {
        self.option(name)?
            .map(|value| {
                value
                    .parse()
                    .with_context(|| format!("--{name} must be a nonnegative integer"))
            })
            .transpose()
            .map(|value| value.unwrap_or(default))
    }

    pub fn finish(self) -> Result<()> {
        if !self.0.is_empty() {
            bail!("Unexpected arguments: {}", self.0.join(" "));
        }
        Ok(())
    }
}
