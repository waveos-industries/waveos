use crate::{
    Error, Result,
    security::{constant_time_eq, hmac_sha256},
    store::validate_id,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MAX_EVENT_BYTES: usize = 1_048_576;
const MAX_DELIVERY_ID: usize = 128;

pub struct GithubDelivery<'a> {
    pub source_id: &'a str,
    pub delivery_id: &'a str,
    pub event: &'a str,
    pub signature: &'a str,
    pub body: &'a [u8],
}

#[derive(Debug)]
pub struct VerifiedEvent {
    pub(super) source_id: String,
    pub(super) delivery_id: String,
    pub(super) event: String,
    pub(super) digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Accepted,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryReceipt {
    pub source_id: String,
    pub delivery_id: String,
    pub status: DeliveryStatus,
    pub firing_id: Option<String>,
    pub reason: Option<String>,
    pub received_at: u64,
}

pub fn verify_github(delivery: GithubDelivery<'_>, secret: &str) -> Result<VerifiedEvent> {
    validate_id(delivery.source_id)?;
    if delivery.body.len() > MAX_EVENT_BYTES {
        return Err(Error::Invalid("Event payload exceeds 1 MiB".into()));
    }
    let printable = |value: &str| {
        !value.is_empty()
            && value.len() <= MAX_DELIVERY_ID
            && value.bytes().all(|byte| byte.is_ascii_graphic())
    };
    if !printable(delivery.delivery_id) || !printable(delivery.event) {
        return Err(Error::Invalid(
            "A delivery ID and event type are required".into(),
        ));
    }
    let expected: String = hmac_sha256(secret.as_bytes(), delivery.body)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let valid = !secret.is_empty()
        && delivery
            .signature
            .strip_prefix("sha256=")
            .is_some_and(|found| constant_time_eq(found.as_bytes(), expected.as_bytes()));
    if !valid {
        return Err(Error::Invalid("Invalid event signature".into()));
    }
    Ok(VerifiedEvent {
        source_id: delivery.source_id.to_owned(),
        delivery_id: delivery.delivery_id.to_owned(),
        event: delivery.event.to_owned(),
        digest: format!("{:x}", Sha256::digest(delivery.body)),
    })
}
