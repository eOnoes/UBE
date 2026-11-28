use super::*;

fn shared(max_paths: usize) -> Shared {
    Shared {
        input: Default::default(),
        wake: Condvar::new(),
        output: Default::default(),
        root: PathBuf::from("C:/assets"),
        cache: PathBuf::from("C:/assets/cache"),
        limits: DevelopmentWatchConfig {
            max_paths,
            ..Default::default()
        },
        counts: Default::default(),
    }
}
#[test]
fn coalescing_is_bounded_and_output_backpressure_preserves_all_changes() {
    let s = shared(2);
    let mut a = Changes::default();
    a.add("a.png".into(), &s.limits);
    s.publish(WatchUpdate {
        changes: a,
        registry: None,
        error: None,
    });
    let mut b = Changes::default();
    b.add("b.png".into(), &s.limits);
    s.publish(WatchUpdate {
        changes: b,
        registry: None,
        error: None,
    });
    assert_eq!(
        s.output
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .changes
            .paths
            .len(),
        2
    );
    let mut c = Changes::default();
    c.add("c.png".into(), &s.limits);
    s.publish(WatchUpdate {
        changes: c,
        registry: None,
        error: None,
    });
    let update = s.output.lock().unwrap().take().unwrap();
    assert!(update.changes.all && update.changes.registry && update.changes.paths.is_empty());
}
#[test]
fn native_callback_ignores_access_cache_and_outside_paths_but_retains_rename_pairs() {
    let s = shared(4);
    s.accept(Ok(Event::new(EventKind::Access(
        notify::event::AccessKind::Any,
    ))
    .add_path(s.root.join("a.png"))));
    s.accept(Ok(
        Event::new(EventKind::Any).add_path(s.cache.join("object.ubec"))
    ));
    s.accept(Ok(
        Event::new(EventKind::Any).add_path(PathBuf::from("C:/elsewhere/a.png"))
    ));
    assert!(s.input.lock().unwrap().changes.empty());
    s.accept(Ok(Event::new(EventKind::Modify(
        notify::event::ModifyKind::Name(notify::event::RenameMode::Both),
    ))
    .add_path(s.root.join("old"))
    .add_path(s.root.join("new"))));
    let input = s.input.lock().unwrap();
    assert!(input.changes.registry);
    assert!(input.changes.affects("old/image.png") && input.changes.affects("new/image.png"));
    assert!(!input.changes.affects("newer/image.png"));
    if cfg!(windows) {
        assert!(input.changes.affects("NEW/Image.PNG"));
    }
    let last = input.last;
    drop(input);
    let events = s.counts.events.load(Ordering::Relaxed);
    s.accept(Ok(
        Event::new(EventKind::Any).add_path(s.cache.join("another.ubec"))
    ));
    assert_eq!(s.input.lock().unwrap().last, last);
    assert_eq!(s.counts.events.load(Ordering::Relaxed), events);
}
#[test]
fn rescan_flags_errors_and_path_bytes_request_conservative_reconciliation() {
    let s = shared(2);
    s.accept(Ok(
        Event::new(EventKind::Any).set_flag(notify::event::Flag::Rescan)
    ));
    assert!(s.input.lock().unwrap().changes.all);
    s.accept(Err(notify::Error::generic("test watcher error")));
    assert!(
        s.input
            .lock()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("test watcher error")
    );
    let limits = DevelopmentWatchConfig {
        max_path_bytes: 2,
        ..Default::default()
    };
    let mut changes = Changes::default();
    assert!(changes.add("long.png".into(), &limits));
    assert!(changes.all && changes.paths.is_empty());
}
