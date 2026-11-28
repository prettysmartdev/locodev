use anyhow::{Result, bail};
use lcd_app::{Application, BrowserAdapter, Command, EnvironmentContext, ProcessAdapter};
use lcd_store::{Outcome, Store};
use std::{
    fs,
    sync::{Arc, Mutex},
};
struct Fake {
    calls: Mutex<Vec<String>>,
    browser_fails: bool,
}
impl ProcessAdapter for Fake {
    fn launch_task(
        &self,
        context: &EnvironmentContext,
        action: &str,
        id: i64,
    ) -> Result<Box<dyn lcd_app::GitWorkerHandle>> {
        struct Done;
        impl lcd_app::GitWorkerHandle for Done {
            fn exited(&mut self) -> Result<Option<String>> {
                Ok(Some("done".into()))
            }
        }
        context.engine().action(action, |_| {})?;
        Store::open(&context.engine().home.join("data/db.sqlite"))?.finish(
            &context.engine().key,
            id,
            Outcome::Completed,
        )?;
        Ok(Box::new(Done))
    }

    fn launch(&self, c: &EnvironmentContext) -> Result<()> {
        self.calls.lock().unwrap().push("launch".into());
        let mut db = Store::open(&c.engine().home.join("data/db.sqlite"))?;
        assert_eq!(
            db.snapshot(&c.engine().key)?.operations[0].outcome,
            Outcome::Uncertain
        );
        bail!("fake interrupted launch")
    }
}
impl BrowserAdapter for Fake {
    fn open(&self, url: &str) -> Result<()> {
        self.calls.lock().unwrap().push(url.into());
        if self.browser_fails {
            bail!("launcher unavailable")
        };
        Ok(())
    }
}
fn fixture(fail: bool) -> (tempfile::TempDir, Application, Arc<Fake>) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("api")).unwrap();
    let profile = dir.path().join("fixture.toml");
    fs::write(
        &profile,
        format!(
            r#"schema=1
name="test"
default_variant="dev"
root={:?}
[variants.dev]
api="dev"
[repos.api]
path="api"
probe={{argv=["sh","-c","echo probed"]}}
test={{argv=["true"]}}
pull={{argv=["true"]}}
[repos.api.urls]
web="http://localhost:12345"
[repos.api.variants.dev]
command={{argv=["sleep","60"]}}
"#,
            dir.path()
        ),
    )
    .unwrap();
    let context =
        EnvironmentContext::resolve(&profile, dir.path(), dir.path().join("home"), None).unwrap();
    let fake = Arc::new(Fake {
        calls: Mutex::new(vec![]),
        browser_fails: fail,
    });
    let app = Application::new(
        context,
        fake.clone(),
        fake.clone(),
        Arc::new(lcd_engine::gh::SystemGitHost),
    );
    (dir, app, fake)
}
#[test]
fn shared_commands_plan_probes_urls_and_browser_failure() {
    let (_dir, app, fake) = fixture(true);
    for command in [
        Command::Validate,
        Command::Plan,
        Command::Status,
        Command::Urls,
        Command::Logs {
            repo: Some("api".into()),
        },
        Command::Doctor,
        Command::Probe,
        Command::Pull,
        Command::Test,
    ] {
        let name = command.name();
        let result = app.execute(command, |_| {});
        assert!(result.is_ok(), "{name}: {result:?}");
    }
    assert!(fake.calls.lock().unwrap().is_empty());
    let error = app
        .execute(
            Command::Open {
                repo: "api".into(),
                name: "web".into(),
            },
            |_| {},
        )
        .unwrap_err();
    assert!(error.message.contains("http://localhost:12345"));
    assert!(error.message.contains("manually"));
    assert_eq!(error.outcome, Outcome::Failed);
    assert_eq!(
        app.snapshot().unwrap().operations[0].outcome,
        Outcome::Failed
    );
}
#[test]
fn intent_precedes_launch_and_interruption_is_uncertain() {
    let (_dir, app, fake) = fixture(false);
    let mut events = vec![];
    let error = app.execute(Command::Up, |e| events.push(e)).unwrap_err();
    assert_eq!(error.outcome, Outcome::Uncertain);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    assert_eq!(
        app.snapshot().unwrap().operations[0].outcome,
        Outcome::Uncertain
    );
    assert_eq!(events.len(), 2);
}
#[test]
fn corrupt_store_blocks_new_effects_and_never_claims_down_success() {
    let (_dir, app, fake) = fixture(false);
    fs::write(
        app.context().engine().home.join("data/db.sqlite"),
        b"bad database",
    )
    .unwrap();
    assert!(app.execute(Command::Up, |_| {}).is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
    let error = app.execute(Command::Down, |_| {}).unwrap_err();
    assert_eq!(error.outcome, Outcome::Uncertain);
    assert!(error.message.contains("cleanup attempted"));
    assert!(
        app.execute(Command::Status, |_| {})
            .unwrap()
            .text
            .contains("unknown")
    );
}
#[test]
fn validation_does_not_touch_runtime_or_execute_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.toml");
    fs::write(&path,"schema=1\nname='static'\ndefault_variant='dev'\n[variants.dev]\napi='dev'\n[repos.api]\npath='missing'\n[repos.api.variants.dev]\ncommand={argv=['/nonexistent']}\n").unwrap();
    assert!(
        Application::validate(&path, None)
            .unwrap()
            .contains("1 profile variants")
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn immutable_snapshot_survives_source_edits_and_replay_observes_completion() {
    let (dir, app, _fake) = fixture(false);
    let before = app.snapshot().unwrap();
    fs::write(dir.path().join("fixture.toml"), "invalid updated source").unwrap();
    assert!(
        app.execute(Command::Plan, |_| {})
            .unwrap()
            .text
            .contains("api:dev")
    );
    let result = app
        .execute(
            Command::Open {
                repo: "api".into(),
                name: "web".into(),
            },
            |_| {},
        )
        .unwrap();
    assert!(!result.request_id.is_empty());
    match app.replay(before.cursor, 10).unwrap() {
        lcd_store::Replay::Events { events, .. } => {
            assert_eq!(events.len(), 2);
            assert_eq!(events[0].operation, result.operation);
            assert_eq!(
                events[1].kind,
                lcd_store::EventKind::Outcome(Outcome::Completed)
            );
        }
        _ => panic!("unexpected gap"),
    }
}

#[test]
fn typed_preview_variant_selection_and_unknown_live_evidence() {
    let (dir, app, fake) = fixture(false);
    let path = dir.path().join("fixture.toml");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{source}\n[variants.other]\napi=\"dev\"\n")).unwrap();
    let selected = app.select_variant("other").unwrap();
    assert_eq!(selected.context().engine().variant, "dev");
    assert!(
        selected
            .view()
            .unwrap()
            .summary()
            .contains("proposed variant other")
    );
    let preview = selected
        .execute(Command::Preview, |_| {})
        .unwrap()
        .preview
        .unwrap();
    assert_eq!(preview.variant, "other");
    assert!(preview.text.contains(&preview.token));
    assert!(selected.select_variant("missing").is_err());
    fs::write(
        &path,
        format!("{source}\n[variants.other]\napi=\"dev\"\n# harmless comment\n"),
    )
    .unwrap();
    // A changed command changes the reviewed digest and fails before launch/down.
    fs::write(
        &path,
        fs::read_to_string(&path)
            .unwrap()
            .replace("sleep", "different-program"),
    )
    .unwrap();
    assert!(
        selected
            .execute(
                Command::Apply {
                    generation: preview.token
                },
                |_| {}
            )
            .unwrap_err()
            .message
            .contains("changed since review")
    );
    assert!(fake.calls.lock().unwrap().is_empty());
    let view = app.view().unwrap();
    assert!(view.live.is_none());
    assert_eq!(view.repos[0].progress.state, lcd_app::RepoState::Unknown);
    assert!(view.notice.contains("manual cleanup"));
}

#[test]
fn retries_bind_arguments_before_effects_and_preserve_original_outcome() {
    let (_dir, app, fake) = fixture(false);
    let command = Command::Open {
        repo: "api".into(),
        name: "web".into(),
    };
    let original = app
        .execute_request("browser", command.clone(), |_| {})
        .unwrap();
    let replay = app
        .execute_request("browser", command.clone(), |_| panic!("retry dispatched"))
        .unwrap();
    assert_eq!(original.operation, replay.operation);
    let before = app.snapshot().unwrap().cursor;
    for changed in [
        Command::Open {
            repo: "other".into(),
            name: "web".into(),
        },
        Command::Open {
            repo: "api".into(),
            name: "other".into(),
        },
        Command::Down,
    ] {
        let error = app
            .execute_request("browser", changed, |_| panic!("conflict dispatched"))
            .unwrap_err();
        assert_eq!(error.outcome, Outcome::Failed);
        assert!(error.message.contains("request conflict"), "{error:?}");
        assert!(!error.message.contains("cleanup attempted"));
    }
    assert_eq!(app.snapshot().unwrap().cursor, before);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    app.execute_request("new-browser", command, |_| {}).unwrap();
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
}

#[test]
fn apply_retry_cannot_substitute_a_different_review_token() {
    let (_dir, app, fake) = fixture(false);
    let command = Command::Apply {
        generation: "old-review".into(),
    };
    let first = app
        .execute_request("apply", command.clone(), |_| {})
        .unwrap_err();
    let retry = app
        .execute_request("apply", command, |_| panic!("retry dispatched"))
        .unwrap_err();
    assert_eq!(first.operation, retry.operation);
    assert!(retry.message.contains("effects not repeated"));
    let changed = app
        .execute_request(
            "apply",
            Command::Apply {
                generation: "new-review".into(),
            },
            |_| panic!("conflict dispatched"),
        )
        .unwrap_err();
    assert!(changed.message.contains("request conflict"));
    assert!(fake.calls.lock().unwrap().is_empty());
    assert_eq!(app.snapshot().unwrap().operations.len(), 1);
}
