use engine_assets::{AssetRegistry, AssetRoot};
use std::{error::Error, path::PathBuf};
pub fn run(mut args: impl Iterator<Item = String>, check: bool) -> Result<(), Box<dyn Error>> {
    let mut root = None;
    let mut output = None;
    let mut cache = None;
    let mut budgets = None;
    let mut json = false;
    let mut force = false;
    let mut input = None;
    let mut limits = crate::cache::CacheFlags::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" if root.is_none() && !check => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a source directory")?,
                ))
            }
            "--output" if output.is_none() && !check => {
                output = Some(PathBuf::from(
                    args.next().ok_or("--output needs a .pak file")?,
                ))
            }
            "--cache" if cache.is_none() && !check => {
                cache = Some(PathBuf::from(
                    args.next().ok_or("--cache needs a directory")?,
                ))
            }
            "--budgets" if budgets.is_none() && !check => {
                budgets = Some(args.next().ok_or("--budgets needs a root-relative file")?)
            }
            "--json" if !json => json = true,
            "--force" if !force && !check => force = true,
            _ if check && input.is_none() && !arg.starts_with('-') => {
                input = Some(PathBuf::from(arg))
            }
            _ if !check && limits.consume(&arg, &mut args)? => {}
            _ => return Err(format!("unknown/duplicate pack option {arg}").into()),
        }
    }
    if check {
        let path = input.ok_or("check-pack [--json] FILE.pak")?;
        let root = AssetRoot::discover(Some(&path))?;
        let count = engine_assets::pack_builder::check_pack(&root)?;
        if json {
            println!(
                "{}",
                serde_json::json!({"operation":"check-pack","passed":true,"entries":count,"mapped_bytes":root.mapped_bytes(),"content_validated":true})
            );
        } else {
            println!("PASS: {count} packed resources verified");
        }
        return Ok(());
    }
    limits.policy.validate()?;
    let output = output.unwrap_or_else(|| PathBuf::from("assets.pak"));
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pak"))
    {
        return Err("pack output requires .pak extension".into());
    }
    let root = AssetRoot::discover(root.as_deref())?;
    if root.is_packed() {
        return Err("pack requires a loose source directory".into());
    }
    let registry = AssetRegistry::scan(&root)?;
    let cache = cache.unwrap_or_else(|| PathBuf::from("target/asset-cache"));
    let budget = engine_assets::validation::check_assets(
        &root,
        &[],
        budgets.as_deref().unwrap_or("budgets.toml"),
    );
    if !budget.passed {
        if json {
            println!("{}", serde_json::to_string_pretty(&budget)?);
        }
        return Err("pack budget preflight failed; run ube-asset check for details".into());
    }
    let worker=std::thread::Builder::new().name("ube-pack-build".into()).spawn(move||->Result<serde_json::Value,String>{
  let mut report=None;
  crate::texture_cook::publish_stream(&output,force,|file|{report=Some(engine_assets::pack_builder::build_pack_with_policy(&root,&registry,&cache,&limits.policy,file)?);Ok(())}).map_err(|e|e.to_string())?;
  Ok(serde_json::json!({"operation":"pack","output":output,"report":report.unwrap(),"source_ids_preserved":true,"budget_rules_passed":true,"worker":true}))
 })?;
    let report = worker.join().map_err(|_| "pack worker panicked")??;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "Packed {} resources into {}",
            report["report"]["entries"],
            report["output"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}
