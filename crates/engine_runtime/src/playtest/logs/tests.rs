use super::*;
use tracing_subscriber::prelude::*;

#[test]
fn retained_dispatch_cannot_hide_loss_of_the_active_capture_path() {
    let capture = LogCapture::new();
    let dispatch = tracing::Dispatch::new(tracing_subscriber::registry().with(capture.layer()));
    let mut active =
        tracing::dispatcher::with_default(&dispatch, || capture.clone().begin().unwrap());
    // The subscriber is deliberately still alive, as it may be during worker
    // dispatch or tracing's concurrent callsite-interest updates.
    assert_eq!(capture.shared.layers.load(Ordering::Acquire), 1);
    assert!(
        active.failed(),
        "retained subscriber concealed inactive capture path"
    );
    tracing::dispatcher::with_default(&dispatch, || {
        assert!(
            active.failed(),
            "an unobserved interval must remain unhealthy"
        );
        let report = active.finish();
        assert!(!report.passed && !report.collector_healthy);
    });
}

#[test]
fn in_flight_formatting_is_reported_and_cannot_leak_into_the_next_scope() {
    use std::{sync::mpsc, time::Duration};
    struct Slow {
        ready: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }
    impl fmt::Debug for Slow {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.ready.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            f.write_str("late worker text")
        }
    }
    let capture = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer());
    tracing::subscriber::with_default(subscriber, || {
        let mut first = capture.clone().begin().unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let worker = std::thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || {
                tracing::error!(detail = ?Slow { ready: ready_tx, release: Mutex::new(release_rx) });
            })
        });
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let report = first.finish();
        assert!(!report.passed && report.collector_healthy);
        assert_eq!(report.error_events, 1);
        assert!(!report.events[0].formatting_complete);
        let mut second = capture.begin().unwrap();
        release_tx.send(()).unwrap();
        worker.join().unwrap();
        let report = second.finish();
        assert!(report.passed && report.events.is_empty());
    });
}

#[test]
fn user_formatting_can_query_capture_and_nested_tracing_is_suppressed() {
    struct Recursive(LogCapture);
    impl fmt::Debug for Recursive {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            // This would deadlock if user formatting held the capture mutex.
            assert!(self.0.clone().begin().is_err());
            tracing::error!("nested tracing is suppressed by its dispatcher reentry guard");
            f.write_str("formatted")
        }
    }
    let capture = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer());
    tracing::subscriber::with_default(subscriber, || {
        let mut active = capture.clone().begin().unwrap();
        tracing::error!(detail = ?Recursive(capture), "outer event");
        let report = active.finish();
        assert!(!report.passed);
        assert_eq!(report.error_events, 1);
        assert_eq!(report.events.len(), 1);
        assert!(report.events[0].fields.contains("formatted"));
        assert!(report.events.iter().all(|event| event.formatting_complete));
    });
}

#[test]
fn quiet_formatter_keeps_capture_active_and_scopes_do_not_leak() {
    let capture = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer()).with(
        tracing_subscriber::fmt::layer().with_filter(tracing_subscriber::filter::LevelFilter::OFF),
    );
    tracing::subscriber::with_default(subscriber, || {
        tracing::error!("outside the session");
        let mut active = capture.clone().begin().unwrap();
        assert!(capture.clone().begin().is_err());
        tracing::warn!("warnings are allowed");
        assert!(!active.failed());
        let report = active.finish();
        assert!(report.passed && report.collector_healthy && report.events.is_empty());
        tracing::error!("outside the ended session");
        assert!(capture.clone().begin().unwrap().finish().passed);
    });
}
#[test]
fn actual_worker_errors_and_utf8_flood_are_bounded_and_counted() {
    let capture = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer());
    tracing::subscriber::with_default(subscriber, || {
        let mut active = capture.clone().begin().unwrap();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        std::thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || {
                tracing::error!(target: "worker", code = 17, "worker failure");
            })
        })
        .join()
        .unwrap();
        let text = "💥".repeat(4096);
        for index in 0..39 {
            tracing::error!(index, detail = %text, "error flood");
        }
        assert!(active.failed());
        let report = active.finish();
        assert!(!report.passed && report.collector_healthy);
        assert_eq!(report.error_events, 40);
        assert_eq!(report.dropped_events, 8);
        assert_eq!(report.events.len(), MAX_LOG_EVENTS);
        assert_eq!(report.events[0].target, "worker");
        assert!(report.events[0].fields.contains("17"));
        for event in &report.events[1..] {
            assert!(event.truncated);
            assert!(event.fields.len() <= MAX_LOG_MESSAGE_BYTES);
            assert!(event.target.len() <= MAX_LOG_TARGET_BYTES);
        }
        assert!(
            serde_json::to_vec(&report).unwrap().len()
                < 6 * MAX_LOG_EVENTS * (MAX_LOG_MESSAGE_BYTES + MAX_LOG_TARGET_BYTES)
        );
    });
}
#[test]
fn missing_inactive_filtered_and_duplicate_layers_fail_closed() {
    let absent = LogCapture::new();
    assert!(absent.begin().is_err());
    let inactive = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(inactive.layer());
    assert!(inactive.clone().begin().is_err());
    drop(subscriber);
    let filtered = LogCapture::new();
    let subscriber = tracing_subscriber::registry()
        .with(filtered.layer())
        .with(tracing_subscriber::filter::LevelFilter::OFF);
    tracing::subscriber::with_default(subscriber, || assert!(filtered.begin().is_err()));
    let duplicate = LogCapture::new();
    let subscriber = tracing_subscriber::registry()
        .with(duplicate.layer())
        .with(duplicate.layer());
    tracing::subscriber::with_default(subscriber, || assert!(duplicate.begin().is_err()));
}
#[test]
fn subscriber_loss_and_poison_are_unhealthy_instead_of_passing() {
    let capture = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer());
    let mut active =
        tracing::subscriber::with_default(subscriber, || capture.clone().begin().unwrap());
    assert!(active.failed());
    let report = active.finish();
    assert!(!report.collector_healthy && !report.passed);
    let capture = LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer());
    tracing::subscriber::with_default(subscriber, || {
        let mut active = capture.clone().begin().unwrap();
        let shared = capture.shared.clone();
        assert!(
            std::thread::spawn(move || {
                let _guard = shared.state.lock().unwrap();
                panic!("intentional collector poison");
            })
            .join()
            .is_err()
        );
        assert!(active.failed());
        assert!(!active.finish().collector_healthy);
        assert!(capture.begin().is_err());
    });
}
