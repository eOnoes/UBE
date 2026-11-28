use engine_assets::{CookCachePolicy, cook_cache};
use std::{collections::HashSet, error::Error, path::PathBuf, time::Duration};

#[derive(Default)]
pub(crate) struct CacheFlags {
    pub policy: CookCachePolicy,
    seen: HashSet<String>,
}
impl CacheFlags {
    pub fn consume(
        &mut self,
        arg: &str,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<bool, String> {
        if !matches!(
            arg,
            "--cache-max-bytes" | "--cache-max-entries" | "--cache-max-idle-secs"
        ) {
            return Ok(false);
        }
        if !self.seen.insert(arg.into()) {
            return Err(format!("duplicate option {arg}"));
        }
        let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
        match arg {
            "--cache-max-bytes" => {
                self.policy.max_bytes = value
                    .parse()
                    .map_err(|_| "cache byte quota must be an unsigned integer")?
            }
            "--cache-max-entries" => {
                self.policy.max_entries = value
                    .parse()
                    .map_err(|_| "cache entry quota must be an unsigned integer")?
            }
            _ => {
                self.policy.max_idle_age = if value == "none" {
                    None
                } else {
                    Some(Duration::from_secs(
                        value
                            .parse()
                            .map_err(|_| "cache idle age must be seconds or none")?,
                    ))
                }
            }
        }
        Ok(true)
    }
}
pub fn run(mut args: impl Iterator<Item = String>, prune: bool) -> Result<(), Box<dyn Error>> {
    let mut cache = None;
    let mut json = false;
    let mut limits = CacheFlags::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cache" if cache.is_none() => {
                cache = Some(PathBuf::from(
                    args.next().ok_or("--cache needs a directory")?,
                ))
            }
            "--json" if !json => json = true,
            _ if limits.consume(&arg, &mut args)? => {}
            _ => return Err(format!("unknown/duplicate cache option {arg}").into()),
        }
    }
    limits.policy.validate()?;
    let cache = cache.ok_or("cache-info/cache-prune requires --cache DIR")?;
    let report = if prune {
        cook_cache::prune_cache(&cache, &limits.policy)?
    } else {
        cook_cache::inspect_cache(&cache, &limits.policy)?
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"operation":if prune {"cache-prune"} else {"cache-info"},"cache":cache,"policy":limits.policy,"maintenance":report})
            )?
        );
    } else {
        println!(
            "{}: {} objects, {} bytes, {} evicted, {} busy, within limits: {}",
            cache.display(),
            report.objects_after,
            report.bytes_after,
            report.evicted_objects,
            report.busy_entries,
            report.within_limits
        );
    }
    if prune && !report.within_limits {
        return Err(
            "cache quota not satisfied; busy, unrecognized or unsafe entries were preserved".into(),
        );
    }
    Ok(())
}
