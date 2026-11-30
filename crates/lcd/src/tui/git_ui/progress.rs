//! Observe the application's durable Git state without blocking input or executing work.
use super::{Application, Modal, Screen, State, scope};
use lcd_app::GitGroup;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Update = (String, u64, String, Result<GitGroup, String>);
pub struct ProgressView {
    tx: mpsc::Sender<Update>,
    rx: mpsc::Receiver<Update>,
    pending: bool,
    refreshed: Instant,
}
impl Default for ProgressView {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            pending: false,
            refreshed: Instant::now() - Duration::from_secs(1),
        }
    }
}
impl ProgressView {
    pub fn tick(&mut self, state: &mut State, app: &Application) {
        if let Ok((id, epoch, generation, result)) = self.rx.try_recv() {
            self.pending = false;
            if generation == app.context().generation().id {
                apply(state, &id, epoch, result);
            }
        }
        let id = match &state.modal {
            Modal::GitResult if !state.git_error => state.git_selected.clone(),
            Modal::Git(screen) => match &**screen {
                Screen::Review { id, action, .. } if action == "show" => Some(id.clone()),
                _ => None,
            },
            _ => None,
        };
        if self.pending || state.busy() || self.refreshed.elapsed() < Duration::from_millis(500) {
            return;
        }
        let Some(id) = id else { return };
        self.pending = true;
        self.refreshed = Instant::now();
        let app = app.clone();
        let tx = self.tx.clone();
        let epoch = state.git_epoch;
        let generation = app.context().generation().id.clone();
        thread::spawn(move || {
            let result = app
                .git_group(&id)
                .map_err(|e| format!("Status unavailable: {e:#}. Retrying…"));
            let _ = tx.send((id, epoch, generation, result));
        });
    }
}
fn apply(state: &mut State, id: &str, epoch: u64, result: Result<GitGroup, String>) {
    if epoch != state.git_epoch || state.busy() {
        return;
    }
    let is_result = matches!(state.modal, Modal::GitResult)
        && state.git_selected.as_deref() == Some(id)
        && !state.git_error;
    let is_review = matches!(&state.modal, Modal::Git(screen) if matches!(&**screen, Screen::Review { id: current, action, .. } if current == id && action == "show"));
    if !is_result && !is_review {
        return;
    }
    match result {
        Ok(group) => {
            state.git_poll_error.clear();
            if is_result {
                state.git_scope = scope(&group);
                state.git_phase = group.phase.clone();
                state.git_editable = !group.started;
                state.git_result_text = status(&group);
                state.git_output.replace(&state.git_result_text);
            } else if let Modal::Git(screen) = &mut state.modal
                && let Screen::Review { group: current, .. } = &mut **screen
            {
                *current = group;
            }
        }
        Err(error) => state.git_poll_error = error,
    }
}
pub fn status(group: &GitGroup) -> String {
    let mut text = format!("{}\nStatus: {}\n\n", group.branch, group.phase);
    for repo in &group.repos {
        text += &format!(
            "{} · {}\n  Commit: {} · Push: {} · PR: {}\n",
            repo.repo,
            repo.branch,
            if repo.commit.is_empty() {
                "pending"
            } else {
                "done"
            },
            if repo.pushed { "done" } else { "pending" },
            if repo.pr.is_empty() {
                "not created"
            } else {
                &repo.pr
            }
        );
        text += &format!(
            "  PR links: {}\n",
            if repo.linked {
                "updated"
            } else {
                "not updated"
            }
        );
        if !repo.error.is_empty() {
            text += &format!("  Needs attention: {}\n", repo.error);
        }
        text += "\n";
    }
    if !group.worker_error.is_empty() {
        text += &format!("Needs attention: {}\n", group.worker_error);
    }
    if group.phase.ends_with("needs attention") {
        text += "Review the errors before retrying this action from Git actions. Completed work is retained.\n";
    }
    if group.phase.ends_with("running") {
        text += "Work is running in the background. Repository outcomes refresh automatically.\n";
    }
    crate::safe_text(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_preserves_scroll_and_reports_partial_success_and_read_failures() {
        let mut state = State {
            modal: Modal::GitResult,
            git_selected: Some("change".into()),
            git_epoch: 5,
            ..State::default()
        };
        state.git_output.top = 4;
        let mut group = super::super::tests::group();
        group.phase = "push running".into();
        group.started = true;
        group.repos[0].pushed = true;
        apply(&mut state, "change", 5, Ok(group.clone()));
        assert_eq!(state.git_output.top, 4);
        assert!(state.git_result_text.contains("Push: done"));
        assert!(state.git_result_text.contains("Push: pending"));
        group.phase = "push needs attention".into();
        group.repos[1].error = "Remote rejected the push".into();
        apply(&mut state, "change", 5, Ok(group));
        assert!(state.git_result_text.contains("Remote rejected"));
        assert!(!state.git_editable);
        apply(&mut state, "change", 5, Err("Status unavailable".into()));
        assert_eq!(state.git_poll_error, "Status unavailable");
        assert!(state.git_result_text.contains("Remote rejected"));
        let previous = state.git_result_text.clone();
        apply(&mut state, "other", 5, Ok(super::super::tests::group()));
        apply(&mut state, "change", 4, Ok(super::super::tests::group()));
        assert_eq!(state.git_result_text, previous);
    }
    #[test]
    fn live_updates_never_replace_a_mutation_review_or_confirmation() {
        for action in ["show", "commit", "push", "pr", "links"] {
            let mut state = State {
                modal: Modal::Git(Box::new(Screen::Review {
                    id: "change".into(),
                    group: super::super::tests::group(),
                    action: action.into(),
                    top: 2,
                })),
                ..State::default()
            };
            let mut updated = super::super::tests::group();
            updated.revision = 99;
            apply(&mut state, "change", 0, Ok(updated));
            let Modal::Git(screen) = state.modal else {
                panic!()
            };
            let Screen::Review { group, top, .. } = *screen else {
                panic!()
            };
            assert_eq!(group.revision, if action == "show" { 99 } else { 7 });
            assert_eq!(top, 2);
        }
    }
}
