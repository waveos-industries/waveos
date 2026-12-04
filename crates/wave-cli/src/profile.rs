use crate::args::Args;
use anyhow::{Result, bail};
use wave_core::store::Store;

pub async fn run(store: &Store, mut args: Args) -> Result<()> {
    let action = args.next()?;
    match action.as_str() {
        "list" => {
            let json = args.flag("json");
            args.finish()?;
            let profiles = store.profiles().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&profiles)?);
            } else {
                for profile in profiles {
                    let marker = if profile.active { "*" } else { " " };
                    println!("{marker} {:<24} {}", profile.id, profile.name);
                }
            }
        }
        "create" => {
            let id = args.next()?;
            let name = args.next()?;
            args.finish()?;
            let profile = store.create_profile(&id, &name).await?;
            println!("Created profile {}", profile.id);
        }
        "use" => {
            let id = args.next()?;
            args.finish()?;
            let profile = store.activate_profile(&id).await?;
            println!("Active profile: {}", profile.id);
        }
        "rename" => {
            let id = args.next()?;
            let name = args.next()?;
            args.finish()?;
            let profile = store.rename_profile(&id, &name).await?;
            println!("Renamed profile {} to {}", profile.id, profile.name);
        }
        "delete" => {
            let id = args.next()?;
            args.finish()?;
            store.delete_profile(&id).await?;
            println!("Deleted profile {id}");
        }
        _ => bail!("Unknown profile command: {action}"),
    }
    Ok(())
}
