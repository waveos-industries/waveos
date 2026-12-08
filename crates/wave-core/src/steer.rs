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
    queues: HashMap<String, Vec<String>>,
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

pub fn enqueue(task_id: &str, text: &str) -> usize {
    let mut hub = hub();
    let queue = hub.queues.entry(task_id.to_owned()).or_default();
    queue.push(text.to_owned());
    queue.len()
}

pub fn take_queue(task_id: &str) -> Vec<String> {
    hub().queues.remove(task_id).unwrap_or_default()
}

pub fn queued(task_id: &str) -> usize {
    hub().queues.get(task_id).map_or(0, Vec::len)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]
mod tests {
    use super::*;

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

    #[test]
    fn queued_messages_are_taken_once_in_order() {
        assert_eq!(enqueue("steer-b", "one"), 1);
        assert_eq!(enqueue("steer-b", "two"), 2);
        assert_eq!(queued("steer-b"), 2);
        assert_eq!(take_queue("steer-b"), ["one", "two"]);
        assert!(take_queue("steer-b").is_empty());
    }
}
