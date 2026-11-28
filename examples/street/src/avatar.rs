use super::*;
use engine::rig::playback::{
    AnimationMarker, AnimationSlot, Animator, BlendPoint, ClipRef, Motion, Playback, PlaybackMode,
};

pub const COOKED_WORKER: &str = "models/StreetWorker.ubem";
pub const WORKER: &str = "models/StreetWorker.glb";
pub const FOOTSTEP: &str = "street.footstep";

// The worker's support distances and clip lengths are authored by generate_street_worker.py.
// The player and NPC share the rig even when their motors use different speeds.
const WALK_SPEED: f32 = 3.;
const RUN_SPEED: f32 = 5.1;
const WALK_CYCLE: f32 = 0.92 / (0.56 * WALK_SPEED);
const RUN_CYCLE: f32 = 1.04 / (0.42 * RUN_SPEED);

fn locomotion_rate(speed: f32, walk_threshold: f32, run_threshold: f32) -> f32 {
    let rate = if speed <= walk_threshold {
        let weight = speed / walk_threshold;
        // In this blend the planted displacement and the input speed both
        // scale with walk weight, so the weight cancels in their ratio.
        (2.4 + (WALK_CYCLE - 2.4) * weight) * walk_threshold / (WALK_CYCLE * WALK_SPEED)
    } else {
        let weight = ((speed - walk_threshold) / (run_threshold - walk_threshold)).min(1.);
        let duration = WALK_CYCLE + (RUN_CYCLE - WALK_CYCLE) * weight;
        let walk_stride = WALK_CYCLE * WALK_SPEED;
        let stride = walk_stride + (RUN_CYCLE * RUN_SPEED - walk_stride) * weight;
        duration * speed / stride
    };
    // Fade to the normal breathing tempo at rest. A teleport should not spin
    // the clock through a burst of extra strides.
    1. + (rate.min(5.) - 1.) * (speed / 0.3).clamp(0., 1.)
}
/// Keep the previous motor position in the scene so a cold restore resumes
/// the same blend on its very first tick.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Avatar {
    last_xz: [f32; 2],
}

impl Component for Avatar {
    const TYPE_NAME: &'static str = "street.avatar.v1";
}

pub(super) fn register(registry: &mut ComponentRegistry) -> Result<(), String> {
    registry
        .register_serde::<Avatar>(Default::default(), |avatar| {
            if avatar
                .last_xz
                .iter()
                .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
            {
                Ok(())
            } else {
                Err("invalid previous avatar position".into())
            }
        })
        .map_err(string)?;
    Ok(())
}

pub(super) fn attach(
    scene: &mut Scene,
    body: Entity,
    feet: [f32; 3],
    character: CharacterConfig,
) -> Result<(), String> {
    let visual = scene.spawn(
        Transform::default()
            .with_translation([
                0.,
                -character.capsule_center_height(PlayerStance::Standing),
                0.,
            ])
            .with_rotation_y(std::f32::consts::PI),
    );
    scene.set_parent(visual, Some(body)).map_err(string)?;
    scene.set_model(visual, Some(ModelReference::new(WORKER).map_err(string)?));
    scene
        .insert_component(
            visual,
            Avatar {
                last_xz: [feet[0], feet[2]],
            },
        )
        .map_err(string)?;
    let mut animator = Animator::new(locomotion(character));
    animator.hide_in_owner_first_person = true;
    scene
        .try_set_animator(visual, Some(animator))
        .map_err(string)
}

fn locomotion(character: CharacterConfig) -> Playback {
    let mut track = Playback::clip("Idle", PlaybackMode::Loop);
    track.motion = Motion::SpeedBlend {
        points: [
            (0., "Idle"),
            (character.walk_speed, "Walk"),
            (character.walk_speed * character.sprint_multiplier, "Run"),
        ]
        .map(|(speed, name)| BlendPoint {
            speed,
            clip: name.into(),
        })
        .into(),
        speed: 0.,
    };
    track
}

pub(super) enum Role {
    Player,
    Npc,
}

/// Return whether the character is down. The animator holds its last death frame
/// across saves until the game explicitly asks the character to stand again.
pub(super) fn update(
    ctx: &mut GameplayContext<'_>,
    actor: &EntityRef,
    role: Role,
) -> Result<bool, String> {
    let scene = ctx.scene();
    let body = actor.resolved(scene).ok_or("street actor missing")?;
    let Some((visual, avatar)) = scene
        .children(body)
        .into_iter()
        .flatten()
        .find_map(|&entity| Some((entity, scene.component::<Avatar>(entity)?)))
    else {
        // Scenes saved before the worker was introduced have no visual child.
        return Ok(false);
    };
    let visual_ref = scene.entity_ref(visual).ok_or("avatar identity missing")?;
    let character = scene
        .actor(body)
        .ok_or("street actor definition missing")?
        .character;
    let motor = scene
        .actor_motor(body)
        .ok_or("street actor motor missing")?;
    let center = scene
        .world_matrix(body)
        .ok_or("street actor transform missing")?[3];
    let xz = [center[0], center[2]];
    let dx = xz[0] - avatar.last_xz[0];
    let dz = xz[1] - avatar.last_xz[1];
    let speed = dx.hypot(dz) / ctx.clock().step().as_secs_f32();
    let before = scene
        .local_transform(visual)
        .ok_or("avatar transform missing")?;
    let mut after = before;
    after.translation[1] = -character.capsule_center_height(motor.stance);
    if speed > 0.03 {
        after = after.with_rotation_y(dx.atan2(dz));
    }
    let changed_xz = xz != avatar.last_xz;
    let animator = scene
        .animator(visual)
        .ok_or("street avatar animator missing")?;
    let clip_name = match &animator.current.motion {
        Motion::Clip {
            clip: ClipRef::Name(name),
        } => Some(name.as_str()),
        _ => None,
    };
    let mut down = clip_name == Some("Death");
    let transition = match role {
        Role::Player if clip_name == Some("Attack") && animator.current.phase == 1. => {
            Some(locomotion(character))
        }
        Role::Player
            if clip_name.is_none()
                && animator.fade.is_none()
                && ctx.actions().just_pressed(ATTACK) =>
        {
            Some(Playback::clip("Attack", PlaybackMode::Once))
        }
        Role::Npc if animator.fade.is_none() && ctx.actions().just_pressed(TOGGLE_NPC_DOWN) => {
            down = !down;
            Some(if down {
                Playback::clip("Death", PlaybackMode::Once)
            } else {
                locomotion(character)
            })
        }
        _ => None,
    };
    if let Some(to) = transition {
        let mut next = animator.clone();
        next.crossfade(to, 0.12)?;
        ctx.set_animator(&visual_ref, Some(next)).map_err(string)?;
    } else if let Motion::SpeedBlend { speed: old, points } = &animator.current.motion
        && let [_, walk, run] = points.as_slice()
    {
        let rate = locomotion_rate(speed, walk.speed, run.speed);
        let stepping = motor.grounded && speed > 0.1;
        let change_markers = stepping == animator.current.markers.is_empty();
        if *old != speed || animator.current.rate != rate || change_markers {
            let mut next = animator.clone();
            if change_markers {
                next.current.markers = if stepping {
                    [(0.5, "foot.right"), (1., "foot.left")]
                        .map(|(phase, name)| AnimationMarker {
                            phase,
                            name: name.into(),
                        })
                        .into()
                } else {
                    Vec::new()
                };
            }
            if let Motion::SpeedBlend {
                speed: parameter, ..
            } = &mut next.current.motion
            {
                *parameter = speed;
            }
            next.current.rate = rate;
            ctx.set_animator(&visual_ref, Some(next)).map_err(string)?;
        }
    }
    if after != before {
        ctx.set_transform(&visual_ref, after).map_err(string)?;
    }
    if changed_xz {
        ctx.edit_component::<Avatar>(&visual_ref, |v| v.last_xz = xz)
            .map_err(string)?;
    }
    Ok(down)
}

/// Animation events arrive before this tick's movement. Check that the last
/// physical step actually moved the grounded actor before sounding a contact.
pub(super) fn footstep(ctx: &GameplayContext<'_>, event: &GameEvent) -> Option<SpatialSettings> {
    let GameEvent::AnimationMarker { entity, marker, .. } = event else {
        return None;
    };
    if marker.slot != AnimationSlot::Base
        || !matches!(marker.name.as_str(), "foot.left" | "foot.right")
    {
        return None;
    }
    let scene = ctx.scene();
    let visual = entity.resolved(scene)?;
    let avatar = scene.component::<Avatar>(visual)?;
    let body = scene.parent(visual)?;
    let motor = ctx.actor_snapshot(&scene.entity_ref(body)?).ok()?;
    let feet = motor.feet();
    let moved = (feet[0] - avatar.last_xz[0]).hypot(feet[2] - avatar.last_xz[1]);
    (motor.state.grounded && moved > 0.1 * ctx.clock().step().as_secs_f32()).then_some(
        SpatialSettings {
            position: feet,
            ..Default::default()
        },
    )
}

#[cfg(all(test, feature = "playtest-headless"))]
mod action_tests;

#[cfg(all(test, feature = "playtest-headless"))]
mod tests {
    use super::*;
    use engine::headless_game::GameHost;
    use std::time::Duration;

    fn motion(host: &GameHost, body: &EntityRef) -> (f32, f64) {
        let scene = host.scene();
        let body = body.resolved(scene).unwrap();
        let visual = scene
            .children(body)
            .unwrap()
            .iter()
            .find(|&&e| scene.component::<Avatar>(e).is_some())
            .unwrap();
        let animator = scene.animator(*visual).unwrap();
        let Motion::SpeedBlend { speed, .. } = animator.current.motion else {
            panic!("missing locomotion blend")
        };
        (speed, animator.current.phase)
    }

    #[test]
    #[ignore = "requires a DirectX 12 adapter"]
    fn street_workers_follow_their_motors_and_only_the_owner_hides_in_first_person() {
        let folder = std::env::temp_dir().join(format!(
            "ube-street-avatar-{}",
            engine::AssetId::random().unwrap()
        ));
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let handle = SaveHandle::new();
        let (scene, game) = crate::create(handle.clone()).unwrap();
        let player = game.state.player.clone();
        let npc = game.state.npc.clone();
        let assets = folder.join("assets");
        std::fs::create_dir_all(assets.join("models")).unwrap();
        for model in [MODEL, WORKER] {
            for name in [model.to_string(), format!("{model}.meta")] {
                std::fs::copy(root.join(&name), assets.join(&name)).unwrap();
            }
        }
        let cfg = crate::config(scene, game, &assets, &folder, handle).unwrap();
        let mut host = GameHost::new(cfg, START).unwrap();
        host.wait_ready(Duration::from_secs(45)).unwrap();
        for _ in 0..4 {
            host.tick().unwrap();
        }
        assert_eq!(host.player().camera_mode, CameraMode::ThirdPerson);
        assert_eq!(host.scene().animators().count(), 2);
        let third = host.capture(640, 360).unwrap();
        let initial = motion(&host, &player);
        host.key(InputKey::D, true).unwrap();
        for _ in 0..15 {
            host.tick().unwrap();
        }
        let walk = motion(&host, &player);
        assert!(walk.0 > 2.5 && walk.1 != initial.1, "walk: {walk:?}");
        host.key(InputKey::D, false).unwrap();
        for _ in 0..4 {
            host.tick().unwrap();
        }
        assert!(motion(&host, &player).0 < 0.02);
        assert!(motion(&host, &npc).1 > 0.);
        host.snapshot().unwrap();
        for _ in 0..2 {
            host.key(InputKey::V, true).unwrap();
            host.tick().unwrap();
            host.key(InputKey::V, false).unwrap();
            host.tick().unwrap();
        }
        assert_eq!(host.player().camera_mode, CameraMode::FirstPerson);
        let first = host.capture(640, 360).unwrap();
        let outside = host
            .capture_view([7., 2.5, 8.], [4., 1., 4.], 640, 360)
            .unwrap();
        assert!(
            outside.triangles > first.triangles && third.triangles > first.triangles,
            "triangles third={} first={} inspection={}",
            third.triangles,
            first.triangles,
            outside.triangles
        );
        if let Some(dir) = std::env::var_os("UBE_STREET_AVATAR_EVIDENCE") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (name, frame) in [("third", third), ("first", first), ("inspection", outside)] {
                std::fs::write(dir.join(format!("{name}.rgba")), frame.rgba8).unwrap();
            }
        }
        let stats = host.shutdown().unwrap();
        assert_eq!(
            (stats.live, stats.gpu_bytes, stats.outstanding_jobs),
            (0, 0, 0)
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
