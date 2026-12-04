use crate::{Error, Result, config::Trust};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Official,
    Community,
    Unverified,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::Community => "community",
            Self::Unverified => "unverified",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "official" => Ok(Self::Official),
            "community" => Ok(Self::Community),
            "unverified" => Ok(Self::Unverified),
            other => Err(Error::Invalid(format!("Unknown trust tier: {other}"))),
        }
    }

    pub fn verified(self) -> bool {
        matches!(self, Self::Official | Self::Community)
    }
}

pub fn check_install(
    tier: Tier,
    policy: &Trust,
    allow_unverified: bool,
    expected_review_digest: Option<&str>,
    actual_review_digest: &str,
) -> Result<()> {
    if !tier.verified() {
        if !policy.allow_unverified {
            return Err(Error::Invalid(
                "Unverified extensions are blocked by policy; set trust.allow_unverified = true to opt in"
                    .into(),
            ));
        }
        if !allow_unverified {
            return Err(Error::Invalid(
                "Unverified extension requires explicit allow_unverified confirmation".into(),
            ));
        }
    }
    if let Some(expected) = expected_review_digest
        && expected != actual_review_digest
    {
        return Err(Error::Invalid(
            "Extension review digest changed; inspect preview before installing".into(),
        ));
    }
    Ok(())
}
