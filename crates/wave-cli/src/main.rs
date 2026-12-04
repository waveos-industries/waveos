mod args;
mod board;
mod commands;
mod extensions;
mod marketplace;
mod profile;

#[tokio::main]
async fn main() {
    if let Err(error) = commands::execute(std::env::args().skip(1).collect()).await {
        eprintln!(
            "wave: {}",
            wave_core::provider::redact(&format!("{error:#}"), "WAVE_API_KEY")
        );
        std::process::exit(1);
    }
}
