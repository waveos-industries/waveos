use anyhow::Result;
use std::{
    io::{IsTerminal, Write},
    path::Path,
    time::Duration,
};
use wave_core::{
    domain::{State, Task},
    store::Store,
};

fn clean(value: &str, width: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(width)
        .collect()
}

pub fn table(tasks: &[Task]) {
    println!(
        "{:<24} {:<12} {:<6} {:>12}  TITLE",
        "ID", "STATE", "TIER", "SPENT USD"
    );
    for task in tasks {
        println!(
            "{:<24} {:<12} {:<6} {:>12.6}  {}",
            clean(&task.id, 64),
            format!("{:?}", task.state),
            task.tier
                .map(|t| format!("{t:?}"))
                .unwrap_or_else(|| "Auto".into()),
            task.spent_micros as f64 / 1_000_000.0,
            clean(&task.title, 60)
        );
        if let Some(reason) = &task.reason {
            println!("  {}", clean(reason, 150));
        }
    }
}

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        print!("\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
    }
}

pub async fn show(root: &Path, once: bool) -> Result<()> {
    let store = Store::open(root).await?;
    if once || !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        table(&store.list().await?);
        return Ok(());
    }
    print!("\x1b[?1049h\x1b[?25l");
    let _screen = Screen;
    let (sender, mut input) = tokio::sync::mpsc::channel(1);
    std::thread::spawn(move || {
        loop {
            let mut line = String::new();
            match std::io::stdin().read_line(&mut line) {
                Ok(0) => {
                    let _ = sender.blocking_send(None);
                    break;
                }
                Ok(_) => {
                    if sender.blocking_send(Some(line)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    loop {
        let tasks = store.list().await?;
        print!("\x1b[H\x1b[2J");
        println!("WaveOS · q + Enter to exit\n");
        for (name, states) in [
            ("Needs You", vec![State::NeedsYou]),
            (
                "Working",
                vec![
                    State::Slicing,
                    State::Routing,
                    State::InProgress,
                    State::Verifying,
                ],
            ),
            ("Planned", vec![State::Planned]),
            ("Done", vec![State::Done]),
            ("Canceled", vec![State::Canceled]),
        ] {
            println!("{name}");
            for task in tasks.iter().filter(|task| states.contains(&task.state)) {
                println!("  {}  {}", clean(&task.id, 64), clean(&task.title, 65));
            }
            println!();
        }
        std::io::stdout().flush()?;
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(1)) => {},
            line = input.recv() => if line.flatten().is_none_or(|line| line.trim() == "q") { break; },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    Ok(())
}
