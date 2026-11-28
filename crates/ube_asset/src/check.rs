use engine_assets::{AssetRoot, validation::check_assets};
use std::{error::Error, path::PathBuf};
pub fn run(mut args: impl Iterator<Item = String>) -> Result<(), Box<dyn Error>> {
    let mut root = None;
    let mut budgets = None;
    let mut json = false;
    let mut paths = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" if root.is_none() => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ))
            }
            "--budgets" if budgets.is_none() => {
                budgets = Some(args.next().ok_or("--budgets needs a root-relative file")?)
            }
            "--json" if !json => json = true,
            _ if arg.starts_with('-') => {
                return Err(format!("unknown/duplicate option {arg}").into());
            }
            _ => paths.push(arg),
        }
    }
    let root = AssetRoot::discover(root.as_deref())?;
    let report = check_assets(&root, &paths, budgets.as_deref().unwrap_or("budgets.toml"));
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for asset in report
            .assets
            .iter()
            .filter(|a| a.coverage == "metadata_only")
        {
            println!(
                "{}: metadata only; content validation belongs to its importer",
                asset.path
            );
        }
        for issue in &report.issues {
            println!("{}: {:?}: {}", issue.path, issue.rule, issue.details);
        }
        println!(
            "{} applicable checks: {} assets, {} issues",
            if report.passed { "PASS" } else { "FAIL" },
            report.assets.len(),
            report.issues.len()
        );
    }
    if !report.passed {
        return Err("asset checks failed; see report".into());
    }
    Ok(())
}
