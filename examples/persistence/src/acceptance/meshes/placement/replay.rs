use super::*;
#[test]
#[ignore = "explicit resource command IO gating, exact completion ticks and production mesh replay"]
fn asynchronous_resource_commands_replay_at_identical_logical_ticks() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let fixture = fixture(&out);
    // Both runs use the same immutable pack and rebuild their own initial scene.
    let packed = fixture.root.path().to_path_buf();
    let scene = fixture.scene.clone();
    let target = fixture.target.clone();
    let keep = fixture.keep.clone();
    let blueprint = fixture.blueprint.clone();
    let trace = out.join("mesh-commands.jsonl");
    let input = ReplayInput::capture(
        &InputSystem::new(InputMap::default()).unwrap().consume(),
        [0., 0.],
    )
    .unwrap();
    for replay in [false, true] {
        let f = Fixture {
            root: AssetRoot::discover(Some(&packed)).unwrap(),
            scene: scene.clone(),
            target: target.clone(),
            keep: keep.clone(),
            blueprint: blueprint.clone(),
        };
        let state = Rc::new(RefCell::new(Progress::default()));
        let label = if replay { "replay" } else { "record" };
        let shots = [1, 4, 6, 14]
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
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 16)
        }
        .with_screenshots(shots);
        let report = headless::run(
            configuration(f, &out, state.clone(), Some(12)).with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 8.],
                if replay {
                    vec![]
                } else {
                    vec![input.clone(); 16]
                },
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert_eq!(report.completed_ticks, 16);
        assert!(report.screenshots.iter().all(|s| s.passed));
        assert_eq!(state.borrow().phase, 6);
        assert_eq!(state.borrow().events, 4);
    }
    for tick in [1, 4, 6, 14] {
        assert_eq!(
            fs::read(out.join(format!("record-{tick}.png"))).unwrap(),
            fs::read(out.join(format!("replay-{tick}.png"))).unwrap()
        );
    }
    println!("PUBLIC_MESH_COMMAND_REPLAY_ACCEPTANCE {}", out.display());
}
