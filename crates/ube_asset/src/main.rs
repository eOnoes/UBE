use engine_assets::{AssetRoot, create_metadata};
use std::path::PathBuf;
mod cache;
mod check;
mod cook;
mod decode_probe;
mod pack;
mod texture_cook;

fn execute() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if matches!(command.as_deref(), Some("cache-info" | "cache-prune")) {
        return cache::run(args, command.as_deref() == Some("cache-prune"));
    }
    if matches!(command.as_deref(), Some("pack" | "check-pack")) {
        return pack::run(args, command.as_deref() == Some("check-pack"));
    }
    if command.as_deref() == Some("check") {
        return check::run(args);
    }
    if command.as_deref() == Some("cook") {
        return cook::run(args);
    }
    if matches!(command.as_deref(), Some("cook-texture" | "check-texture")) {
        return texture_cook::run(args, command.as_deref() == Some("check-texture"));
    }
    if command.as_deref() == Some("decode-probe") {
        return decode_probe::run(args);
    }
    if command.as_deref() != Some("new-meta") {
        return Err("usage: ube-asset cache-info|cache-prune --cache DIR [--cache-max-bytes N] [--cache-max-entries N] [--cache-max-idle-secs N|none] [--json] | pack --root DIR [--output assets.pak] [--cache DIR] [--budgets FILE] [--json] [--force] | check-pack [--json] FILE.pak | check --root DIR [--budgets FILE] [--json] [ASSET ...] | cook --root DIR [--cache DIR] [--json] INPUT | cook-texture --root DIR --format bc7|bc5|bc4|rgba8 --output FILE [--space srgb|linear] [--force] INPUT | check-texture --root DIR INPUT.dds | new-meta [--root DIR] [--json] [ASSET ...] | decode-probe --root DIR [--upload-bytes N] MODEL".into());
    }
    let mut root = None;
    let mut paths = Vec::new();
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                if root.is_some() {
                    return Err("--root supplied twice".into());
                }
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ));
            }
            "--json" => json = true,
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}").into()),
            _ => paths.push(arg),
        }
    }
    let root = AssetRoot::discover(root.as_deref())?;
    let outcomes = create_metadata(&root, &paths)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&outcomes)?);
    } else {
        for outcome in outcomes {
            println!(
                "{} {} {}",
                if outcome.created {
                    "created"
                } else {
                    "preserved"
                },
                outcome.id,
                outcome.path
            );
        }
    }
    Ok(())
}
fn main() {
    if let Err(error) = execute() {
        eprintln!("ube-asset: {error}");
        std::process::exit(1);
    }
}
