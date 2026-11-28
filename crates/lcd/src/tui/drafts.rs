//! Bounded coalescing draft persistence. No SQLite work runs on the input thread.
use lcd_app::Application;
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex},
    thread,
};
#[derive(Default)]
struct State {
    pending: BTreeMap<(String, String), (Application, String)>,
    writing: bool,
    stop: bool,
    error: Option<String>,
}
pub(super) struct Drafts {
    state: Arc<(Mutex<State>, Condvar)>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drafts {
    pub fn new() -> Self {
        let state = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let shared = state.clone();
        let worker = thread::spawn(move || {
            let (lock, wake) = &*shared;
            loop {
                let mut s = lock.lock().unwrap();
                while s.pending.is_empty() && !s.stop {
                    s = wake.wait(s).unwrap();
                }
                if s.pending.is_empty() && s.stop {
                    break;
                }
                let ((_, group), (app, text)) = s.pending.pop_first().unwrap();
                s.writing = true;
                drop(s);
                let result = app.save_git_draft(&group, &text);
                let mut s = lock.lock().unwrap();
                s.writing = false;
                if let Err(error) = result {
                    s.error = Some(format!(
                        "Draft save failed: {error}; keep editor open and retry"
                    ));
                }
                wake.notify_all();
            }
        });
        Self {
            state,
            worker: Some(worker),
        }
    }
    pub fn save(&self, app: &Application, group: &str, text: &str) {
        let (lock, wake) = &*self.state;
        let mut s = lock.lock().unwrap();
        let key = (app.context().generation().environment.clone(), group.into());
        // Only 128 persisted groups can exist in an environment. Bound pending memory too.
        if !s.pending.contains_key(&key) && s.pending.len() >= 128 {
            s.error = Some("Draft queue full; wait before editing another group".into());
            return;
        }
        s.error = None;
        s.pending.insert(key, (app.clone(), text.into()));
        wake.notify_one();
    }
    pub fn error(&self) -> Option<String> {
        self.state.0.lock().unwrap().error.clone()
    }
    pub fn idle(&self) -> bool {
        let s = self.state.0.lock().unwrap();
        !s.writing && s.pending.is_empty()
    }
}
impl Drop for Drafts {
    fn drop(&mut self) {
        let (lock, wake) = &*self.state;
        lock.lock().unwrap().stop = true;
        wake.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_off_thread_while_database_is_locked_and_flushes_latest_text() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("api")).unwrap();
        let profile = dir.path().join("profile.toml");
        std::fs::write(&profile, format!("schema=1\nname='draft'\nroot={:?}\ndefault_variant='dev'\n[variants.dev]\napi='dev'\n[repos.api]\npath='api'\n[repos.api.variants.dev]\ncommand={{argv=['true']}}\n", dir.path())).unwrap();
        let context = lcd_app::EnvironmentContext::resolve(
            &profile,
            dir.path(),
            dir.path().join("home"),
            None,
        )
        .unwrap();
        let app = Application::new(
            context,
            Arc::new(crate::adapters::Processes),
            Arc::new(lcd_app::System),
            Arc::new(lcd_engine::gh::SystemGitHost),
        );
        app.snapshot().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("home/data/db.sqlite")).unwrap();
        db.execute(
            "INSERT INTO git_groups(environment,id,revision,document) VALUES (?1,'draft',1,'')",
            [app.context().generation().environment.as_str()],
        )
        .unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        let drafts = Drafts::new();
        drafts.save(&app, "draft", "first");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while !drafts.state.0.lock().unwrap().writing {
            assert!(std::time::Instant::now() < deadline);
            thread::yield_now();
        }
        // If save ran SQLite on the calling thread this could not execute under the lock.
        drafts.save(&app, "draft", "second");
        drafts.save(&app, "draft", "latest");
        db.execute_batch("COMMIT").unwrap();
        drop(drafts);
        assert_eq!(app.git_draft("draft").unwrap(), "latest");
    }
}
