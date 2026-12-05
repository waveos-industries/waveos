pub trait Clock: Send + Sync {
    fn wall_millis(&self) -> i64;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn wall_millis(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
            .unwrap_or(0)
    }
}
