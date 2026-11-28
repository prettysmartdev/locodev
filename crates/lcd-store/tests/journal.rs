use lcd_store::{Failure, Generation, Outcome, Replay, Store};
use rusqlite::Connection;
fn generation() -> Generation {
    Generation {
        id: "g1".into(),
        environment: "env".into(),
        profile: "/fixture.toml".into(),
        root: "/fixture".into(),
        variant: "dev".into(),
        configuration: "fingerprint:1".into(),
    }
}
#[test]
fn migration_preserves_history_and_restart_preserves_each_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE events(id INTEGER PRIMARY KEY,environment TEXT NOT NULL,repo TEXT NOT NULL,state TEXT NOT NULL,created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);INSERT INTO events(environment,repo,state) VALUES ('env','api','running');").unwrap();
    drop(db);
    let mut store = Store::open(&path).unwrap();
    let before = store.snapshot("env").unwrap();
    assert_eq!(before.observations[0].state, "running");
    assert!(before.operations.is_empty());
    let uncertain = store.begin(&generation(), "up").unwrap();
    drop(store);
    let mut store = Store::open(&path).unwrap();
    assert_eq!(
        store.snapshot("env").unwrap().operations[0].outcome,
        Outcome::Uncertain
    );
    let completed = store.begin(&generation(), "doctor").unwrap();
    store.finish("env", completed, Outcome::Completed).unwrap();
    let failed = store.begin(&generation(), "test").unwrap();
    store.finish("env", failed, Outcome::Failed).unwrap();
    drop(store);
    let mut store = Store::open(&path).unwrap();
    let snap = store.snapshot("env").unwrap();
    assert_eq!(
        snap.operations
            .iter()
            .map(|o| (o.id, o.outcome))
            .collect::<Vec<_>>(),
        vec![
            (failed, Outcome::Failed),
            (completed, Outcome::Completed),
            (uncertain, Outcome::Uncertain)
        ]
    );
    match store.replay("env", before.cursor, 1024).unwrap() {
        Replay::Events { events, .. } => {
            assert_eq!(events.len(), 5);
            assert!(events.windows(2).all(|w| w[0].sequence < w[1].sequence));
        }
        _ => panic!("unexpected gap"),
    }
}
#[test]
fn snapshot_replay_paginates_and_resyncs_after_retention() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("db")).unwrap();
    let snapshot = store.snapshot("env").unwrap();
    for _ in 0..1030 {
        store.observe("env", "api", "running").unwrap();
    }
    let cursor = match store.replay("env", snapshot.cursor, 10).unwrap() {
        Replay::Resync(s) => {
            assert_eq!(s.observations.len(), 1024);
            s.cursor
        }
        _ => panic!("gap was hidden"),
    };
    store.observe("env", "api", "stopped").unwrap();
    store.observe("env", "web", "stopped").unwrap();
    let next = match store.replay("env", cursor, 1).unwrap() {
        Replay::Events { events, cursor } => {
            assert_eq!(events.len(), 1);
            cursor
        }
        _ => panic!(),
    };
    assert!(
        matches!(store.replay("env",next,1).unwrap(),Replay::Events{events,..} if events.len()==1)
    );
}
#[test]
fn failed_migration_is_atomic_and_future_or_corrupt_state_is_explicit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE events(id INTEGER PRIMARY KEY,environment TEXT,repo TEXT,state TEXT,created_at TEXT);INSERT INTO events VALUES(1,'env','api','running','then');CREATE TABLE journal(bad TEXT);").unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM events", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(db.prepare("SELECT * FROM operations").is_err());
    db.pragma_update(None, "user_version", 99).unwrap();
    assert!(matches!(Store::open(&path),Err(e) if e.kind==Failure::Migration));
    drop(db);
    let bad = dir.path().join("corrupt");
    std::fs::write(&bad, b"not sqlite").unwrap();
    assert!(matches!(Store::open(&bad),Err(e) if e.kind==Failure::Corrupt));
    assert_eq!(std::fs::read(bad).unwrap(), b"not sqlite");
}
#[test]
fn failed_event_write_rolls_back_intent_and_terminal_update() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let mut store = Store::open(&path).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON journal BEGIN SELECT RAISE(ABORT,'injected write failure');END;").unwrap();
    assert!(store.begin(&generation(), "up").is_err());
    assert!(store.snapshot("env").unwrap().operations.is_empty());
    db.execute_batch("DROP TRIGGER fail").unwrap();
    let id = store.begin(&generation(), "up").unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON journal BEGIN SELECT RAISE(ABORT,'injected write failure');END;").unwrap();
    assert!(store.finish("env", id, Outcome::Completed).is_err());
    assert_eq!(
        store.snapshot("env").unwrap().operations[0].outcome,
        Outcome::Uncertain
    );
}
#[test]
fn busy_is_explicit_and_does_not_commit_intent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let mut store = Store::open(&path).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        store.begin(&generation(), "up").unwrap_err().kind,
        Failure::Busy
    );
    db.execute_batch("ROLLBACK").unwrap();
    assert!(store.snapshot("env").unwrap().operations.is_empty());
}

#[test]
fn typed_evidence_survives_reopen_and_latest_failure_replaces_success() {
    use lcd_store::evidence::{Kind, Observation, Outcome};
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("db.sqlite");
    let mut store = lcd_store::Store::open(&path).unwrap();
    let mut o = Observation {
        kind: Kind::Readiness,
        subject: "api".into(),
        generation: "one".into(),
        timestamp: 10,
        outcome: Outcome::Success,
        diagnostic: "passed".into(),
    };
    store.save_evidence("environment", &o).unwrap();
    o.outcome = Outcome::Failure;
    o.diagnostic = "retry".into();
    store.save_evidence("environment", &o).unwrap();
    drop(store);
    let evidence = lcd_store::Store::open(&path)
        .unwrap()
        .evidence("environment")
        .unwrap();
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].outcome, Outcome::Failure);
    assert_eq!(evidence[0].fresh_outcome(41, 30), Outcome::Stale);
}

#[test]
fn request_retries_return_existing_outcomes_without_new_intents() {
    let temp = tempfile::tempdir().unwrap();
    let mut db = Store::open(&temp.path().join("db.sqlite")).unwrap();
    let g = Generation {
        id: "g".into(),
        environment: "e".into(),
        profile: "p".into(),
        root: "r".into(),
        variant: "v".into(),
        configuration: "digest".into(),
    };
    let (id, previous) = db.begin_request(&g, "up", Some("retry-id")).unwrap();
    assert!(previous.is_none());
    assert_eq!(
        db.begin_request(&g, "up", Some("retry-id")).unwrap(),
        (id, Some(Outcome::Uncertain))
    );
    db.finish("e", id, Outcome::Completed).unwrap();
    assert_eq!(
        db.begin_request(&g, "up", Some("retry-id")).unwrap(),
        (id, Some(Outcome::Completed))
    );
    assert!(db.begin_request(&g, "down", Some("retry-id")).is_err());
    assert_eq!(db.snapshot("e").unwrap().operations.len(), 1);
}
