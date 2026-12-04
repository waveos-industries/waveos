mod args;
mod board;
mod commands;
mod extensions;
mod marketplace;
mod profile;

#[tokio::main]
async fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = commands::execute(arguments.clone()).await {
        let redactor = commands::error_redactor(arguments).await;
        eprintln!("wave: {}", redactor.redact(&format!("{error:#}")));
        std::process::exit(1);
    }
}
