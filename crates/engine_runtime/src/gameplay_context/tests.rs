use super::*;
mod resources;

#[test]
fn bounded_requests_commit_once_and_results_retain_their_ticket_and_tick() {
    let mut services = GameplayServices::default();
    let tickets = (0..MAX_GAMEPLAY_COMMANDS)
        .map(|_| services.push(Request::Spawn(Transform::default())).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        services.push(Request::Spawn(Transform::default())),
        Err(CommandError::QueueFull)
    );
    let mut scene = Scene::new();
    assert_eq!(scene.entities().len(), 0);
    services.commit(&mut scene, 7);
    assert_eq!(scene.entities().len(), MAX_GAMEPLAY_COMMANDS);
    services.commit(&mut scene, 8);
    assert_eq!(scene.entities().len(), MAX_GAMEPLAY_COMMANDS);
    let events = services.take_events();
    assert_eq!(events.len(), MAX_GAMEPLAY_COMMANDS);
    for (event, ticket) in events.iter().zip(tickets) {
        let GameEvent::CommandCompleted {
            ticket: actual,
            completed_tick,
            result,
        } = event
        else {
            panic!("expected command receipt");
        };
        assert_eq!(*actual, ticket);
        assert_eq!(*completed_tick, 7);
        let CommandOutcome::Spawned(target) = result.as_ref().unwrap() else {
            panic!("wrong result")
        };
        assert!(target.resolved(&scene).is_some());
    }
    assert!(services.take_events().is_empty());
}

#[test]
fn rejected_requests_preserve_scene_and_stale_reference_never_removes_reused_slot() {
    let mut scene = Scene::new();
    let old = scene.try_spawn(Transform::default()).unwrap();
    let reference = scene.entity_ref(old).unwrap();
    scene.despawn_recursive(old);
    let replacement = scene.try_spawn(Transform::default()).unwrap();
    let expected = scene.to_document().unwrap();
    let mut services = GameplayServices::default();
    services
        .push(Request::Spawn(Transform::default().with_translation([
            f32::NAN,
            0.,
            0.,
        ])))
        .unwrap();
    services.push(Request::Despawn(reference)).unwrap();
    services.commit(&mut scene, 1);
    assert_eq!(scene.to_document().unwrap(), expected);
    assert!(scene.contains(replacement));
    let events = services.take_events();
    assert!(matches!(
        &events[0],
        GameEvent::CommandCompleted {
            result: Err(CommandError::Invalid(_)),
            ..
        }
    ));
    assert!(matches!(
        &events[1],
        GameEvent::CommandCompleted {
            result: Err(CommandError::MissingEntity),
            ..
        }
    ));
}

#[test]
fn replacement_discards_pending_work_events_hud_and_ticket_identity() {
    let mut services = GameplayServices::default();
    let mut scene = Scene::new();
    let ticket = services.push(Request::Spawn(Transform::default())).unwrap();
    services.hud = Some(HudModel::default());
    services.reset();
    services.commit(&mut scene, 1);
    assert!(scene.entities().is_empty());
    assert!(services.hud.is_none());
    let next = services.push(Request::Spawn(Transform::default())).unwrap();
    assert_ne!(ticket, next);
    services.commit(&mut scene, 2);
    assert_eq!(services.events.len(), 1);
    services.reset();
    assert!(services.take_events().is_empty());
}

#[test]
fn identity_exhaustion_returns_error_without_admitting_work() {
    let mut services = GameplayServices {
        next: u64::MAX,
        ..Default::default()
    };
    assert_eq!(
        services.push(Request::Spawn(Transform::default())),
        Err(CommandError::Exhausted)
    );
    assert!(services.pending.is_empty());
    services.next = 0;
    services.domain = None;
    assert_eq!(
        services.push(Request::Spawn(Transform::default())),
        Err(CommandError::Exhausted)
    );
}

#[test]
fn logical_clock_uses_fixed_tick_and_seed_without_wall_time() {
    let clock = GameClock {
        tick: SimulationTick::new(72, 3),
        step: Duration::from_nanos(16_666_667),
    };
    assert_eq!(clock.elapsed(), Duration::from_nanos(50_000_001));
    assert_eq!(clock.tick().sample(1), SimulationTick::new(72, 3).sample(1));
    assert_eq!(
        GameClock {
            tick: SimulationTick::new(0, u64::MAX),
            step: Duration::MAX
        }
        .elapsed(),
        Duration::MAX
    );
}
