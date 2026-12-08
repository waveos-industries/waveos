use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
use tokio::sync::mpsc;
use wave_acp::SteerCommand;
pub use wave_acp::SteerOutcome;

#[derive(Default)]
struct Hub {
    channels: HashMap<String, (u64, mpsc::Sender<SteerCommand>)>,
    next: u64,
}

static HUB: LazyLock<Mutex<Hub>> = LazyLock::new(Mutex::default);

fn hub() -> std::sync::MutexGuard<'static, Hub> {
    HUB.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Registration {
    task_id: String,
    token: u64,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let mut hub = hub();
        if hub
            .channels
            .get(&self.task_id)
            .is_some_and(|(token, _)| *token == self.token)
        {
            hub.channels.remove(&self.task_id);
        }
    }
}

pub fn register(task_id: &str) -> (Registration, mpsc::Receiver<SteerCommand>) {
    let (sender, receiver) = mpsc::channel(16);
    let mut hub = hub();
    hub.next += 1;
    let token = hub.next;
    hub.channels.insert(task_id.to_owned(), (token, sender));
    (
        Registration {
            task_id: task_id.to_owned(),
            token,
        },
        receiver,
    )
}

pub async fn send(task_id: &str, text: &str) -> Option<SteerOutcome> {
    let sender = hub()
        .channels
        .get(task_id)
        .map(|(_, sender)| sender.clone())?;
    let (reply, outcome) = tokio::sync::oneshot::channel();
    sender
        .send(SteerCommand {
            text: text.to_owned(),
            reply,
        })
        .await
        .ok()?;
    outcome.await.ok()
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dropping_an_old_registration_keeps_the_new_channel() {
        let (old, _old_receiver) = register("steer-replaced");
        let (current, mut receiver) = register("steer-replaced");
        drop(old);
        let sender = tokio::spawn(async { send("steer-replaced", "hello").await });
        let command = receiver.recv().await.unwrap();
        assert_eq!(command.text, "hello");
        command.reply.send(SteerOutcome::Pending).unwrap();
        assert!(matches!(sender.await.unwrap(), Some(SteerOutcome::Pending)));
        drop(current);
        assert!(send("steer-replaced", "late").await.is_none());
    }

    #[tokio::test]
    async fn steering_reaches_the_registered_turn_and_stops_after_it_ends() {
        assert!(send("steer-a", "hello").await.is_none());
        let (registration, mut receiver) = register("steer-a");
        let sender = tokio::spawn(async { send("steer-a", "hello").await });
        let command = receiver.recv().await.unwrap();
        assert_eq!(command.text, "hello");
        command.reply.send(SteerOutcome::Injected).unwrap();
        assert!(matches!(
            sender.await.unwrap(),
            Some(SteerOutcome::Injected)
        ));
        drop(registration);
        assert!(send("steer-a", "late").await.is_none());
    }
}
