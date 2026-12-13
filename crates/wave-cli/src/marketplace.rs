use crate::args::Args;
use anyhow::{Result, bail};
use wave_core::{
    marketplace::{BrowseQuery, SourceKind},
    store::Store,
};

pub async fn run(store: &Store, mut args: Args) -> Result<()> {
    let action = args.next()?;
    match action.as_str() {
        "search" => {
            let json = args.flag("json");
            let category = args.option("category")?;
            let source = args.option("source")?;
            let limit = args.number("limit", 50)?;
            let q = if args.0.is_empty() {
                None
            } else {
                Some(args.next()?)
            };
            args.finish()?;
            store.refresh_stale_marketplace().await?;
            let page = store
                .browse_marketplace(&BrowseQuery {
                    q,
                    category,
                    source,
                    limit: usize::try_from(limit).ok(),
                    cursor: None,
                })
                .await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&page)?);
            } else if page.items.is_empty() {
                println!("No marketplace entries found");
            } else {
                for item in page.items {
                    println!(
                        "{:<24} {:<10} {:<12} {}",
                        format!("{}/{}", item.source, item.entry_id),
                        item.version,
                        item.category,
                        item.name
                    );
                }
            }
        }
        "info" => {
            let source = args.next()?;
            let entry_id = args.next()?;
            args.finish()?;
            let entry = store.marketplace_entry(&source, &entry_id).await?;
            println!("{}", serde_json::to_string_pretty(&entry)?);
        }
        "refresh" => {
            let source = args.option("source")?;
            args.finish()?;
            let results = match source {
                Some(name) => vec![store.refresh_marketplace_source(&name).await?],
                None => store.refresh_marketplace().await?,
            };
            println!("{}", serde_json::to_string_pretty(&results)?);
        }
        "sources" => sources(store, args).await?,
        _ => bail!("Unknown marketplace command: {action}"),
    }
    Ok(())
}

async fn sources(store: &Store, mut args: Args) -> Result<()> {
    let sub = if args.0.is_empty() {
        "list".to_owned()
    } else {
        args.next()?
    };
    match sub.as_str() {
        "list" => {
            let json = args.flag("json");
            args.finish()?;
            let list = store.marketplace_sources().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else if list.is_empty() {
                println!("No marketplace sources configured");
            } else {
                for src in list {
                    let state = if src.enabled { "on " } else { "off" };
                    println!(
                        "[{state}] {:<20} ({:<6}) {} [{} entries]",
                        src.name,
                        src.kind.as_str(),
                        src.location,
                        src.entries
                    );
                }
            }
        }
        "add" => {
            let name = args.next()?;
            let location = args.next()?;
            let kind = match args.option("kind")?.as_deref() {
                None | Some("custom") => SourceKind::Custom,
                Some("preset") => SourceKind::Preset,
                Some("feed") => SourceKind::Feed,
                Some(other) => bail!("Unknown source kind: {other}"),
            };
            args.finish()?;
            let src = store
                .add_marketplace_source(&name, kind, &location, true)
                .await?;
            let refresh = store.refresh_marketplace_source(&src.name).await?;
            println!("Added source {} ({} entries)", src.name, refresh.entries);
        }
        "enable" | "disable" => {
            let name = args.next()?;
            args.finish()?;
            let enabled = sub == "enable";
            store.set_marketplace_source_enabled(&name, enabled).await?;
            println!(
                "{} source {name}",
                if enabled { "Enabled" } else { "Disabled" }
            );
        }
        "remove" => {
            let name = args.next()?;
            args.finish()?;
            store.remove_marketplace_source(&name).await?;
            println!("Removed source {name}");
        }
        _ => bail!("Unknown marketplace sources command: {sub}"),
    }
    Ok(())
}
