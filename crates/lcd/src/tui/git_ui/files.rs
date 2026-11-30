//! Working-file UI. Mutations always go through reviewed application commands.
mod render;
use super::*;
use lcd_app::{GitFileAction, GitWorktree};
pub use render::draw;
use std::collections::BTreeSet;
const ACTIONS: &[(&str, &str, &str)] = &[
    (
        "stage",
        "Add / stage",
        "Add whole files to the next commit.",
    ),
    (
        "unstage",
        "Unstage",
        "Keep working copies; remove them from staging.",
    ),
    (
        "commit",
        "Commit",
        "Commit whole files on the current branch.",
    ),
    (
        "stash",
        "Stash",
        "Save selected changes for later and clear them.",
    ),
    ("discard", "Discard", "Permanently remove selected changes."),
];
#[derive(Clone)]
pub struct Manager {
    names: Vec<String>,
    repo: usize,
    tree: Option<GitWorktree>,
    index: usize,
    selected: BTreeSet<String>,
    mode: Mode,
    back: Box<Screen>,
    changed: bool,
}
#[derive(Clone)]
enum Mode {
    List,
    Actions(usize),
    Message(Editor),
    Confirm(GitFileAction, u16),
    Report(String, u16),
}
pub fn open(
    names: Vec<String>,
    back: Screen,
    s: &mut State,
    app: &Application,
    tx: &mpsc::Sender<Finished>,
) {
    refresh(
        Manager {
            names,
            repo: 0,
            tree: None,
            index: 0,
            selected: BTreeSet::new(),
            mode: Mode::List,
            back: Box::new(back),
            changed: false,
        },
        s,
        app,
        tx,
    );
}
fn refresh(mut manager: Manager, s: &mut State, app: &Application, tx: &mpsc::Sender<Finished>) {
    s.git_scope = format!(
        "Working files · repository: {}",
        manager
            .names
            .get(manager.repo)
            .map_or("none", String::as_str)
    );
    let app = app.clone();
    load(s, tx, move || {
        manager.selected.clear();
        manager.index = 0;
        if let Some(repo) = manager.names.get(manager.repo) {
            match app.git_worktree(repo) {
                Ok(tree) => manager.tree = Some(tree),
                Err(error) => {
                    manager.tree = None;
                    manager.mode = Mode::Report(format!("{error:#}"), 0);
                }
            }
        }
        Ok(Screen::Files(Box::new(manager)))
    });
}
pub fn open_result(s: &mut State, app: &Application, tx: &mpsc::Sender<Finished>) {
    let Some(id) = s.git_selected.clone() else {
        return;
    };
    let app = app.clone();
    load(s, tx, move || review(&app, id, "show".into()));
}
pub fn review(app: &Application, id: String, action: String) -> anyhow::Result<Screen> {
    let group = app.git_group(&id)?;
    let names = group
        .repos
        .iter()
        .map(|r| r.repo.clone())
        .collect::<Vec<_>>();
    let tree = names.first().map(|name| app.git_worktree(name)).transpose();
    let (tree, mode) = match tree {
        Ok(tree) => (tree, Mode::List),
        Err(error) => (None, Mode::Report(format!("{error:#}"), 0)),
    };
    Ok(Screen::Files(Box::new(Manager {
        names,
        repo: 0,
        tree,
        index: 0,
        selected: BTreeSet::new(),
        mode,
        back: Box::new(Screen::Review {
            id,
            group,
            action,
            top: 0,
        }),
        changed: false,
    })))
}
fn reconcile(mut form: Form, app: &Application) -> anyhow::Result<Screen> {
    for (i, repo) in form.data.group.repos.iter_mut().enumerate() {
        let files = app.git_files(&repo.repo)?;
        repo.files.retain(|p| files.iter().any(|f| &f.path == p));
        form.data.files[i] = files;
    }
    form.notice = "Working files changed. Save to review again. ".into();
    app.save_git_draft(&form.data.id, &form.document()?)?;
    Ok(Screen::Edit(form))
}

fn request(manager: &Manager, action: &str, message: String) -> GitFileAction {
    let tree = manager.tree.as_ref().expect("actions require a worktree");
    GitFileAction {
        action: action.into(),
        files: manager.selected.iter().cloned().collect(),
        review: tree.review.clone(),
        generation: tree.generation.clone(),
        message,
    }
}
pub fn handle(
    key: KeyEvent,
    mut manager: Manager,
    s: &mut State,
    app: &Application,
    tx: &mpsc::Sender<Finished>,
) -> Option<Command> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match &mut manager.mode {
        Mode::Report(_, top) => match key.code {
            KeyCode::Enter | KeyCode::Esc => manager.mode = Mode::List,
            KeyCode::Up => *top = top.saturating_sub(1),
            KeyCode::Down => *top = top.saturating_add(1),
            KeyCode::PageDown => *top = top.saturating_add(10),
            KeyCode::PageUp => *top = top.saturating_sub(10),
            _ => {}
        },
        Mode::Message(editor) => {
            if key.code == KeyCode::Esc {
                manager.mode = Mode::Actions(2);
            } else if ctrl && key.code == KeyCode::Char('s') && !editor.text.trim().is_empty() {
                let message = editor.text.clone();
                manager.mode = Mode::Confirm(request(&manager, "commit", message), 0);
            } else {
                editor.key(key, true);
            }
        }
        Mode::Confirm(input, top) => {
            if key.code == KeyCode::Esc {
                manager.mode = Mode::Actions(0);
            } else if ctrl && key.code == KeyCode::Char('y') {
                let input = input.clone();
                let repo = manager.names[manager.repo].clone();
                let app = app.clone();
                s.git_scope = format!(
                    "Repository: {repo} · Current branch: {}\n{} · {} selected files",
                    manager
                        .tree
                        .as_ref()
                        .map_or("unavailable", |tree| &tree.branch),
                    input.action,
                    input.files.len()
                );
                load(s, tx, move || {
                    let result = app.execute(
                        Command::Git {
                            action: "file-action".into(),
                            group: repo.clone(),
                            input: toml::to_string(&input)?,
                        },
                        |_| {},
                    );
                    manager.changed = true; // Even a failed command may have staged files.
                    let report = match result {
                        Ok(response) => response.text,
                        Err(error) => format!(
                            "{error}\nRefresh before retrying. No automatic retry was attempted."
                        ),
                    };
                    manager.tree = match app.git_worktree(&repo) {
                        Ok(tree) => Some(tree),
                        Err(error) => {
                            manager.mode =
                                Mode::Report(format!("{report}\nRefresh failed: {error:#}"), 0);
                            return Ok(Screen::Files(Box::new(manager)));
                        }
                    };
                    manager.selected.clear();
                    manager.index = 0;
                    let report = if matches!(&*manager.back, Screen::Review { group, .. } if group.started)
                    {
                        format!(
                            "{report}\n\nThe existing change keeps its original commit IDs. Create a new change to submit newer commits."
                        )
                    } else {
                        report
                    };
                    manager.mode = Mode::Report(report, 0);
                    Ok(Screen::Files(Box::new(manager)))
                });
                return None;
            } else {
                match key.code {
                    KeyCode::Down => *top = top.saturating_add(1),
                    KeyCode::Up => *top = top.saturating_sub(1),
                    KeyCode::PageDown => *top = top.saturating_add(10),
                    KeyCode::PageUp => *top = top.saturating_sub(10),
                    _ => {}
                }
            }
        }
        Mode::Actions(index) => match key.code {
            KeyCode::Esc => manager.mode = Mode::List,
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(ACTIONS.len() - 1),
            KeyCode::Enter => {
                let action = ACTIONS[*index].0;
                manager.mode = if action == "commit" {
                    Mode::Message(Editor::new(String::new()))
                } else {
                    Mode::Confirm(request(&manager, action, String::new()), 0)
                };
            }
            _ => {}
        },
        Mode::List => match key.code {
            KeyCode::Esc => {
                if manager.changed {
                    match *manager.back {
                        Screen::Review { id, group, .. } if !group.started => {
                            let app = app.clone();
                            load(s, tx, move || {
                                reconcile(Form::new(app.git_edit(&id)?), &app)
                            });
                            return None;
                        }
                        Screen::Edit(form) => {
                            let app = app.clone();
                            load(s, tx, move || reconcile(form, &app));
                            return None;
                        }
                        back => s.modal = Modal::Git(Box::new(back)),
                    }
                } else {
                    s.modal = Modal::Git(manager.back);
                }
                return None;
            }
            KeyCode::Char('n') if ctrl => {
                if let Screen::New(editor) = &*manager.back {
                    s.git_scope = format!("Profile repositories: {}", manager.names.join(", "));
                    return Some(app.new_git_group(editor.text.trim().into()));
                }
                return handle(
                    KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                    manager,
                    s,
                    app,
                    tx,
                );
            }
            KeyCode::Tab | KeyCode::BackTab if !manager.names.is_empty() => {
                let n = manager.names.len();
                manager.repo =
                    (manager.repo + if key.code == KeyCode::Tab { 1 } else { n - 1 }) % n;
                manager.tree = None;
                refresh(manager, s, app, tx);
                return None;
            }
            KeyCode::Char('r') => {
                refresh(manager, s, app, tx);
                return None;
            }
            KeyCode::Up => manager.index = manager.index.saturating_sub(1),
            KeyCode::Down => {
                manager.index = (manager.index + 1).min(
                    manager
                        .tree
                        .as_ref()
                        .map_or(0, |t| t.files.len().saturating_sub(1)),
                )
            }
            KeyCode::Char('a') if ctrl => {
                if let Some(tree) = &manager.tree {
                    manager.selected = tree
                        .files
                        .iter()
                        .filter(|f| !f.blocked)
                        .map(|f| f.path.clone())
                        .collect();
                }
            }
            KeyCode::Char(' ') => {
                if let Some(file) = manager
                    .tree
                    .as_ref()
                    .and_then(|t| t.files.get(manager.index))
                    && !file.blocked
                    && !manager.selected.remove(&file.path)
                {
                    manager.selected.insert(file.path.clone());
                }
            }
            KeyCode::Enter => {
                if manager.selected.is_empty()
                    && let Some(file) = manager
                        .tree
                        .as_ref()
                        .and_then(|t| t.files.get(manager.index))
                    && !file.blocked
                {
                    manager.selected.insert(file.path.clone());
                }
                if !manager.selected.is_empty() {
                    manager.mode = Mode::Actions(0);
                }
            }
            _ => {}
        },
    }
    s.modal = Modal::Git(Box::new(Screen::Files(Box::new(manager))));
    None
}

#[cfg(test)]
mod tests;
