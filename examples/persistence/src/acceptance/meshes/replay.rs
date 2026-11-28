use super::*;
#[test]
#[ignore = "explicit packed mesh physics/query/game observations and exact GPU replay"]
fn packed_meshes_replay_actual_collision_motion_game_state_and_pixels() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let packed = packed_fixture(&out);
    let trace = out.join("meshes.jsonl");
    let input = ReplayInput::capture(
        &InputSystem::new(InputMap::default()).unwrap().consume(),
        [0., 0.],
    )
    .unwrap();
    for replay in [false, true] {
        let (configuration, _) = config(&packed, &out, SaveHandle::new());
        let label = if replay { "replay" } else { "record" };
        let shots = [1, 10, 20, 60]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 256, 192);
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
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 60)
        }
        .with_screenshots(shots);
        let report = headless::run(
            configuration.with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 8.],
                if replay {
                    vec![]
                } else {
                    vec![input.clone(); 60]
                },
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert_eq!(report.completed_ticks, 60);
        assert!(report.screenshots.iter().all(|s| s.passed));
        assert!(!report.window_created && !report.physical_device_opened);
    }
    for tick in [1, 10, 20, 60] {
        assert_eq!(
            fs::read(out.join(format!("record-{tick}.png"))).unwrap(),
            fs::read(out.join(format!("replay-{tick}.png"))).unwrap()
        );
    }
    assert!(!out.join("source").exists() && out.join("source-offline").is_dir());
    println!("PUBLIC_MESH_REPLAY_ACCEPTANCE {}", out.display());
}
