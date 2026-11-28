use super::*;
use crate::playtest::{
    ReplayInput,
    headless::{self, HeadlessScript},
    live::LiveSessionConfig,
    screenshots::{ImageTolerance, ScreenshotRequest},
};

/// Two matching replay runs can both omit a prop. A third run detaches only the prop.
pub(super) fn compare(
    folder: &Path,
    baseline: &engine_scene::SceneDocument,
    prop: &engine_scene::EntityRef,
) {
    let assets = folder.join("replay-assets");
    std::fs::create_dir_all(assets.join("models")).unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    for model in ["StreetWorker.glb", "BoxTextured.glb"] {
        for name in [model.to_string(), format!("{model}.meta")] {
            std::fs::copy(source.join(&name), assets.join("models").join(&name)).unwrap();
        }
    }
    let loose = folder.join("loose");
    render_views(&loose, &assets, baseline, prop);
    #[cfg(feature = "asset-tools")]
    {
        let root = engine_assets::AssetRoot::discover(Some(&assets)).unwrap();
        let pack = folder.join("held.pak");
        engine_assets::pack_builder::build_pack_with_registry(
            &root,
            &engine_assets::AssetRegistry::scan(&root).unwrap(),
            &folder.join("cook"),
            &Default::default(),
            std::sync::Arc::new(engine_scene::ComponentRegistry::new()),
            &mut std::fs::File::create_new(&pack).unwrap(),
        )
        .unwrap();
        std::fs::rename(&assets, folder.join("offline-source")).unwrap();
        let packed = folder.join("packed");
        render_views(&packed, &pack, baseline, prop);
        let read = |dir: &Path, name: &str| image::open(dir.join(name)).unwrap().to_rgba8();
        let loose_held = read(&loose, "record.png");
        let loose_empty = read(&loose, "detached.png");
        let packed_held = read(&packed, "record.png");
        let packed_empty = read(&packed, "detached.png");
        assert_eq!(loose_held.dimensions(), packed_held.dimensions());
        let mut changed = 0;
        for ((a, b), (c, d)) in loose_held
            .pixels()
            .zip(loose_empty.pixels())
            .zip(packed_held.pixels().zip(packed_empty.pixels()))
        {
            // The cooked clip is resampled. Require the same visible prop footprint;
            // allow only one 8-bit shading level between the source and cooked frames.
            assert_eq!(a != b, c != d, "cooking changed the visible prop footprint");
            assert!(a.0.iter().zip(c.0).all(|(x, y)| x.abs_diff(y) <= 1));
            assert!(b.0.iter().zip(d.0).all(|(x, y)| x.abs_diff(y) <= 1));
            if a != c {
                changed += 1;
            }
        }
        println!(
            "Source/pack footprint matched; {changed} held-frame pixels differed by one channel level."
        );
    }
}

fn render_views(
    folder: &Path,
    assets: &Path,
    baseline: &engine_scene::SceneDocument,
    prop: &engine_scene::EntityRef,
) {
    std::fs::create_dir(folder).unwrap();
    let mut input = crate::input::InputSystem::new(Default::default()).unwrap();
    let look = [0., -0.18];
    let ticks = 6;
    let steps: Vec<_> = (0..ticks)
        .map(|_| ReplayInput::capture(&input.consume(), look).unwrap())
        .collect();
    let trace = folder.join("held.jsonl");
    for mode in ["record", "replay", "detached"] {
        let mut scene = Scene::from_document(baseline).unwrap();
        let report = folder.join(format!("{mode}.json"));
        let session = match mode {
            "replay" => LiveSessionConfig::replay(&trace, report),
            "detached" => {
                scene
                    .try_set_joint_attachment(prop.resolved(&scene).unwrap(), None)
                    .unwrap();
                LiveSessionConfig::record(folder.join("detached.jsonl"), report, ticks)
            }
            _ => LiveSessionConfig::record(&trace, report, ticks),
        };
        let mut shot =
            ScreenshotRequest::new(ticks as u64, folder.join(format!("{mode}.png")), 320, 200);
        if mode == "replay" {
            shot = shot.compare_to(folder.join("record.png"), ImageTolerance::default());
        }
        let config = AppConfig::new("Joint attachment replay")
            .with_asset_root(assets)
            .without_audio()
            .with_scene(scene)
            .with_playtest_session(session.with_screenshots(vec![shot]));
        let mut script = HeadlessScript::new(
            [0., 1.5, 3.5],
            if mode == "replay" {
                Vec::new()
            } else {
                steps.clone()
            },
        );
        script.initial_look = look;
        let report = headless::run(config, script).unwrap();
        assert!(
            report.passed
                && report.completed_ticks == ticks as u64
                && report.screenshots.len() == 1
                && report.screenshots[0].passed,
            "{report:?}"
        );
    }
    let read = |name: &str| image::open(folder.join(name)).unwrap().to_rgba8();
    let held = read("record.png");
    assert!(held == read("replay.png"));
    let detached = read("detached.png");
    let changed = held
        .pixels()
        .zip(detached.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 0, "the recorded view did not show the prop");
    println!("Attachment replay matched exactly; removing only the prop changed {changed} pixels.");
    if let Some(out) = std::env::var_os("UBE_ATTACHMENT_EVIDENCE") {
        let out = PathBuf::from(out).join(folder.file_name().unwrap());
        std::fs::create_dir_all(&out).unwrap();
        for file in [
            "record.png",
            "replay.png",
            "detached.png",
            "record.json",
            "replay.json",
            "detached.json",
        ] {
            std::fs::copy(folder.join(file), out.join(format!("attachment-{file}"))).unwrap();
        }
    }
}
