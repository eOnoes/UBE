use super::{Result, fs};
use engine::*;
use std::{path::Path, time::Duration};
pub fn prepare(source: &Path, out: &Path) -> Result<()> {
    #[cfg(not(feature = "asset-tools"))]
    {
        let _ = (source, out);
        Err("asset preparation requires the asset-tools feature".into())
    }
    #[cfg(feature = "asset-tools")]
    {
        let root = AssetRoot::discover(Some(source))?;
        let pack = out.join("street.pak");
        let mut file = fs::File::create_new(&pack)?;
        asset_tools::build_pack_with_registry(
            &root,
            &AssetRegistry::scan(&root)?,
            &out.join("cook"),
            &Default::default(),
            engine_street::registry()?,
            &mut file,
        )?;
        drop(file);
        let packed = AssetRoot::discover(Some(&pack))?;
        asset_tools::check_pack_with_registry(&packed, engine_street::registry()?)?;
        let loose = out.join("cooked-loose");
        fs::create_dir_all(loose.join("models"))?;
        let mut cooked_sizes = std::collections::BTreeMap::new();
        for (original, cooked) in [
            (engine_street::MODEL, "models/BoxTextured.ubem"),
            (engine_street::WORKER, engine_street::COOKED_WORKER),
        ] {
            let bytes = packed.read_view(original, 16 * 1024 * 1024)?;
            if !bytes.starts_with(b"UBEMDL\0\0") {
                return Err(
                    format!("pack did not provide cooked model bytes for {original}").into(),
                );
            }
            fs::write(loose.join(cooked), &*bytes)?;
            let mut metadata: serde_json::Value =
                serde_json::from_slice(&fs::read(source.join(format!("{original}.meta")))?)?;
            metadata["importer"] = serde_json::json!("model");
            fs::write(
                loose.join(format!("{cooked}.meta")),
                serde_json::to_vec_pretty(&metadata)?,
            )?;
            cooked_sizes.insert(original, bytes.len());
        }
        if source.join(engine_street::SHELL_PATH).try_exists()? {
            fs::create_dir_all(loose.join("prefabs"))?;
            for name in [
                engine_street::SHELL_PATH.into(),
                format!("{}.meta", engine_street::SHELL_PATH),
            ] {
                fs::copy(source.join(&name), loose.join(&name))?;
            }
        }
        let clip = engine_street::FOOTSTEP_CLIP;
        if source.join(clip).try_exists()? {
            fs::create_dir_all(loose.join("audio"))?;
            for name in [clip.to_owned(), format!("{clip}.meta")] {
                fs::copy(source.join(&name), loose.join(&name))?;
            }
        }
        fs::copy(source.join("budgets.toml"), loose.join("budgets.toml"))?;
        let loose_root = AssetRoot::discover(Some(&loose))?;
        AssetRegistry::scan(&loose_root)?;
        fs::write(
            out.join("prepared-assets.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
            "packed":pack,"loose":loose,"cooked_model_bytes":cooked_sizes[engine_street::MODEL],"cooked_worker_bytes":cooked_sizes[engine_street::WORKER],"collision":"both"}))?,
        )?;
        println!("STREET COOKED ASSETS PREPARED");
        Ok(())
    }
}
pub fn replay(
    root: &Path,
    out: &Path,
    model: &str,
    geometry: engine_street::GeometryMode,
) -> Result<()> {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessOptions, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let trace = out.join("street.jsonl");
    let mut input = InputSystem::new(engine_street::input_map()?)?;
    let mut scripted = Vec::new();
    for t in 1..=600 {
        for (start, end, key) in [
            (20, 21, InputKey::E),
            (40, 70, InputKey::S),
            (75, 155, InputKey::A),
            (160, 280, InputKey::W),
            (290, 291, InputKey::E),
            (370, 371, InputKey::F),
            (470, 471, InputKey::F),
            (520, 521, InputKey::E),
            (550, 551, InputKey::N),
        ] {
            if t == start {
                input.key(key, true, false);
            }
            if t == end {
                input.key(key, false, false);
            }
        }
        let look = match t {
            1..=22 => [-std::f32::consts::FRAC_PI_2, -0.4],
            285..=490 => [-1.33, -0.08],
            491..=600 => [-0.74, -0.08],
            _ => [0., 0.],
        };
        scripted.push(ReplayInput::capture(&input.consume(), look)?);
    }
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let data = out.join(format!("{label}-data"));
        let handle = save_control::SaveHandle::new();
        let asset_root = AssetRoot::discover(Some(root))?;
        let (scene, game) =
            engine_street::create_from_assets(&asset_root, handle.clone(), model, geometry)?;
        let config = engine_street::config(scene, game, root, &data, handle)?;
        let shots = [1, 60, 240, 360, 600]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 640, 360);
                if replay {
                    shot.compare_to(
                        out.join(format!("record-{tick}.png")),
                        ImageTolerance::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let session = if replay {
            LiveSessionConfig::replay(&trace, out.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 600)
        }
        .with_screenshots(shots)
        .with_resource_timeout(Duration::from_secs(300));
        let report = headless::run_with_options(
            config.with_playtest_session(session),
            HeadlessScript::new(
                engine_street::START,
                if replay { vec![] } else { scripted.clone() },
            ),
            HeadlessOptions {
                max_wall_time: Duration::from_secs(1200),
            },
        )?;
        if !report.passed
            || report.completed_ticks != 600
            || report.window_created
            || report.physical_device_opened
            || report.screenshots.iter().any(|s| !s.passed)
        {
            return Err(format!("street {label} failed: {report:?}").into());
        }
    }
    // Equal replays can both miss an interaction. Check the recorded game state.
    let mut witnesses = 0;
    for line in std::io::BufRead::lines(std::io::BufReader::new(fs::File::open(&trace)?)) {
        let row: serde_json::Value = serde_json::from_str(&line?)?;
        let data = &row["data"];
        if row["kind"] != "live_tick" {
            continue;
        }
        if let Some(tick @ (21 | 291 | 371 | 521)) = data["tick"].as_u64() {
            let game: engine_street::State = serde_json::from_str(
                data["after"]["game_state"]
                    .as_str()
                    .ok_or("missing street observation")?,
            )?;
            if game.carried != 1
                || game.door_open != (291..521).contains(&tick)
                || game.following != (tick == 371)
            {
                return Err(
                    format!("recorded street interaction at tick {tick} missed: {game:?}").into(),
                );
            }
            witnesses += 1;
        }
    }
    if witnesses != 4 {
        return Err("incomplete street interaction witnesses".into());
    }
    for tick in [1, 60, 240, 360, 600] {
        if fs::read(out.join(format!("record-{tick}.png")))?
            != fs::read(out.join(format!("replay-{tick}.png")))?
        {
            return Err(format!("street replay pixels differ at tick{tick}").into());
        }
    }
    fs::write(
        out.join("replay-result.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"ticks":600,"exact_scene_and_game_trace":true,"exact_pngs":5,
        "native_window":false,"save_io_replayed":false}))?,
    )?;
    println!("STREET REPLAY PASS");
    Ok(())
}
