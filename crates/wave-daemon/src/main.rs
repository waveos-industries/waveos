#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut root = std::env::current_dir()?;
    let mut stdio = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                root = std::path::PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--root requires a path"))?,
                )
            }
            "--stdio" => stdio = true,
            "--help" | "-h" => {
                println!("wave-daemon [--root PATH] [--stdio]");
                return Ok(());
            }
            "--version" => {
                println!("wave-daemon {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            other => anyhow::bail!("Unknown argument: {other}"),
        }
    }
    let config = wave_core::config::Config::load(&root)?;
    if stdio {
        wave_daemon::serve_stdio(root, config).await
    } else {
        wave_daemon::serve(root, config).await
    }
}
