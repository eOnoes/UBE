use engine_render::{StressConfig, run_stress};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = StressConfig::default();
    let mut output = None;
    let mut churn_seconds = None;
    let mut churn_warmup = 20u64;
    let mut churn_root = std::path::PathBuf::from("artifacts/resource-churn");
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--headless" => {}
            "--help" | "-h" => {
                println!(
                    "Native offscreen render stress: --props N --staging-mib 1..64 --profile --lights 0..64 --sun-shadow METRES | --sun-cascades METRES --flashlight | --flashlight-shadow --sky --aa off|msaa4|fxaa --diffuse-bands 0|2..8 --width W --height H --frames N --warmup N --compare --transparency-probe --output FILE --capture-rgba FILE; lifecycle diagnostic (feature resource-churn): --churn-seconds N --churn-warmup N --churn-root NEW_DIR --output FILE"
                );
                return Ok(());
            }
            "--churn-seconds" => {
                churn_seconds = Some(args.next().ok_or("missing churn seconds")?.parse::<u64>()?)
            }
            "--churn-warmup" => {
                churn_warmup = args.next().ok_or("missing churn warmup")?.parse()?
            }
            "--churn-root" => churn_root = args.next().ok_or("missing churn root")?.into(),
            mode @ ("--sun-shadow" | "--sun-cascades") => {
                let mut settings = config.sun_shadow.unwrap_or_default();
                settings.cascades = mode == "--sun-cascades";
                settings.distance = args
                    .next()
                    .ok_or("missing shadow distance in metres")?
                    .parse()?;
                config.sun_shadow = Some(settings);
            }
            "--flashlight" => config.flashlight = Some(false),
            "--flashlight-shadow" => config.flashlight = Some(true),
            "--aa" => {
                config.anti_aliasing = match args.next().as_deref() {
                    Some("off") => engine_render::AntiAliasing::Off,
                    Some("msaa4") => engine_render::AntiAliasing::Msaa4,
                    Some("fxaa") => engine_render::AntiAliasing::Fxaa,
                    _ => return Err("expected --aa off|msaa4|fxaa".into()),
                }
            }
            "--profile" => config.profile = true,
            "--sky" => config.gradient_sky = true,
            "--compare" => config.compare = true,
            "--transparency-probe" => config.transparency_probe = true,
            "--staging-mib" => {
                let mib = args
                    .next()
                    .ok_or("missing draw staging limit")?
                    .parse::<usize>()?;
                if !(1..=64).contains(&mib) {
                    return Err("draw staging limit must be 1..64 MiB".into());
                }
                config.draw_limits.staging_bytes = mib * 1024 * 1024;
            }
            "--props" => config.props = args.next().ok_or("missing props")?.parse()?,
            "--lights" => {
                config.local_lights = args.next().ok_or("missing light count")?.parse()?
            }
            "--diffuse-bands" => {
                config.diffuse_bands = args.next().ok_or("missing diffuse band count")?.parse()?
            }
            "--width" => config.width = args.next().ok_or("missing width")?.parse()?,
            "--height" => config.height = args.next().ok_or("missing height")?.parse()?,
            "--frames" => config.frames = args.next().ok_or("missing frames")?.parse()?,
            "--warmup" => config.warmup = args.next().ok_or("missing warmup")?.parse()?,
            "--capture-rgba" => {
                config.capture_rgba = Some(args.next().ok_or("missing capture path")?.into())
            }
            "--output" => {
                output = Some(std::path::PathBuf::from(
                    args.next().ok_or("missing output path")?,
                ))
            }
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }
    let report = if let Some(seconds) = churn_seconds {
        #[cfg(feature = "resource-churn")]
        {
            engine_runtime::run_resource_churn(engine_runtime::ResourceChurnConfig {
                seconds,
                warmup_seconds: churn_warmup,
                root: churn_root,
            })
        }
        #[cfg(not(feature = "resource-churn"))]
        {
            let _ = (seconds, churn_warmup, churn_root);
            Err("rebuild engine-stress with --features resource-churn".to_owned())
        }
    } else {
        run_stress(config)
    }
    .map_err(std::io::Error::other)?;
    let passed = report.get("passed").and_then(|v| v.as_bool()) == Some(true);
    let report = report.to_string();
    if let Some(path) = output {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &report)?;
    }
    println!("{report}");
    if !passed {
        return Err("diagnostic guard failed; inspect the saved report".into());
    }
    Ok(())
}
