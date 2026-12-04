use crate::args::Args;
use anyhow::{Result, bail};
use std::{collections::BTreeMap, path::Path};
use wave_core::{
    config::Config,
    extensions::{
        lifecycle::{self, InstallRequest, PreviewRequest, UpdateRequest},
        trust::Tier,
    },
    store::Store,
};

pub async fn run(root: &Path, config: &Config, store: &Store, mut args: Args) -> Result<()> {
    let action = args.next()?;
    match action.as_str() {
        "list" => {
            let json = args.flag("json");
            let profile = match args.option("profile")? {
                Some(id) => id,
                None => store.active_profile_id().await?,
            };
            args.finish()?;
            let views = lifecycle::list_views(store, &profile).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&views)?);
            } else if views.is_empty() {
                println!("No extensions installed");
            } else {
                for view in views {
                    let state = if view.enabled_for_active {
                        "on "
                    } else {
                        "off"
                    };
                    println!(
                        "[{state}] {:<24} {:<10} ({})",
                        view.extension.name,
                        view.extension.version,
                        view.extension.format.as_str()
                    );
                }
            }
        }
        "preview" => {
            let source = args.next()?;
            let tier = parse_tier(args.option("tier")?.as_deref())?;
            let expected_digest = args.option("digest")?;
            args.finish()?;
            let preview = lifecycle::preview_install(
                root,
                &PreviewRequest {
                    source,
                    tier,
                    expected_digest,
                },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&preview)?);
        }
        "install" => {
            let source = args.next()?;
            let tier = parse_tier(args.option("tier")?.as_deref())?;
            let allow_unverified = args.flag("allow-unverified");
            let expected_digest = args.option("digest")?;
            let confirm_review_digest = args.option("review-digest")?;
            let profile_id = match args.option("profile")? {
                Some(id) => id,
                None => store.active_profile_id().await?,
            };
            let disabled = args.flag("disabled");
            let mut inputs = BTreeMap::new();
            for pair in args.options("input")? {
                let Some((k, v)) = pair.split_once('=') else {
                    bail!("--input must be KEY=VALUE");
                };
                inputs.insert(k.to_owned(), v.to_owned());
            }
            args.finish()?;
            let result = lifecycle::install(
                root,
                store,
                &config.trust,
                &InstallRequest {
                    source,
                    tier,
                    origin_source: "cli".into(),
                    origin_entry: String::new(),
                    expected_digest,
                    confirm_review_digest,
                    allow_unverified,
                    profile_id,
                    enabled: !disabled,
                    inputs,
                },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        "update" => {
            let name = args.next()?;
            let source = args.next()?;
            let tier = parse_tier(args.option("tier")?.as_deref())?;
            let allow_unverified = args.flag("allow-unverified");
            let expected_digest = args.option("digest")?;
            let confirm_review_digest = args.option("review-digest")?;
            args.finish()?;
            let result = lifecycle::update(
                root,
                store,
                &config.trust,
                &name,
                &UpdateRequest {
                    source,
                    tier,
                    expected_digest,
                    confirm_review_digest,
                    allow_unverified,
                },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        "enable" | "disable" => {
            let name = args.next()?;
            let profile = match args.option("profile")? {
                Some(id) => id,
                None => store.active_profile_id().await?,
            };
            args.finish()?;
            let enabled = action == "enable";
            store
                .set_extension_enabled(&name, &profile, enabled)
                .await?;
            println!(
                "{} {name} for profile {profile}",
                if enabled { "Enabled" } else { "Disabled" }
            );
        }
        "input" => {
            let name = args.next()?;
            let key = args.next()?;
            let clear = args.flag("clear");
            let profile = match args.option("profile")? {
                Some(id) => id,
                None => store.active_profile_id().await?,
            };
            let value = if clear { None } else { Some(args.next()?) };
            args.finish()?;
            store
                .set_extension_input(&name, &profile, &key, value.as_deref())
                .await?;
            println!("Updated input {key} for {name} in profile {profile}");
        }
        "remove" => {
            let name = args.next()?;
            let profile = match args.option("profile")? {
                Some(id) => id,
                None => store.active_profile_id().await?,
            };
            args.finish()?;
            let removed_package = lifecycle::remove(root, store, &name, &profile).await?;
            if removed_package {
                println!("Removed extension {name}");
            } else {
                println!("Detached extension {name} from profile {profile}");
            }
        }
        _ => bail!("Unknown extension command: {action}"),
    }
    Ok(())
}

fn parse_tier(raw: Option<&str>) -> Result<Tier> {
    match raw {
        None => Ok(Tier::Unverified),
        Some(value) => Ok(Tier::parse(value)?),
    }
}
