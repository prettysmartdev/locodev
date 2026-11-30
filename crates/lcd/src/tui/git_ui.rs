mod files;
mod modal;
pub use files::open_result;
mod progress;
mod render;
mod summary;
use super::{Application, Command, Finished, Modal, State, drafts::Drafts, text_editor::Editor};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use lcd_app::{GitEdit, GitGroup};
pub use progress::{ProgressView, status};
pub use render::draw;
pub use render::draw_result;

use std::{sync::mpsc, thread};

#[derive(Clone)]
pub enum Screen {
    Files(Box<files::Manager>),
    Loading,
    Groups {
        action: String,
        groups: Vec<(String, GitGroup)>,
        index: usize,
    },
    Repos {
        names: Vec<String>,
        index: usize,
    },
    New(Editor),
    Edit(Form),
    Review {
        id: String,
        group: GitGroup,
        action: String,
        top: u16,
    },
    Confirm {
        id: String,
        group: GitGroup,
        action: String,
        top: u16,
    },
    Error {
        message: String,
        top: u16,
    },
}
#[derive(Clone)]
pub struct Form {
    pub data: GitEdit,
    pub included: Vec<bool>,
    pub repo: usize,
    pub row: usize,
    pub field: Option<Editor>,
    pub notice: String,
}
impl Form {
    fn new(data: GitEdit) -> Self {
        Self {
            included: data.included.clone(),
            data,
            repo: 0,
            row: 0,
            field: None,
            notice: String::new(),
        }
    }
    fn value(&mut self) -> &mut String {
        let repo = &mut self.data.group.repos[self.repo];
        match self.row {
            1 => &mut repo.branch,
            2 => &mut repo.remote,
            3 => &mut repo.base,
            4 => &mut repo.message,
            5 => &mut repo.title,
            _ => &mut repo.body,
        }
    }
    fn document(&self) -> Result<String, toml::ser::Error> {
        let mut group = self.data.group.clone();
        group.repos = group
            .repos
            .into_iter()
            .zip(&self.included)
            .filter_map(|(r, include)| include.then_some(r))
            .collect();
        toml::to_string(&group)
    }
}
pub fn load(
    s: &mut State,
    tx: &mpsc::Sender<Finished>,
    work: impl FnOnce() -> anyhow::Result<Screen> + Send + 'static,
) {
    if s.busy() {
        return;
    }
    s.git_epoch += 1;
    s.git_poll_error.clear();
    let epoch = s.git_epoch;
    s.active.insert(0, "Loading Git".into());
    s.modal = Modal::Git(Box::new(Screen::Loading));
    let tx = tx.clone();
    thread::spawn(move || {
        let result = work().unwrap_or_else(|e| Screen::Error {
            message: format!("{e:#}"),
            top: 0,
        });
        let _ = tx.send(Finished::Git {
            epoch,
            screen: Box::new(result),
        });
    });
}
pub fn edit(s: &mut State, app: &Application, tx: &mpsc::Sender<Finished>, id: String) {
    let app = app.clone();
    load(s, tx, move || {
        Ok(Screen::Edit(Form::new(app.git_edit(&id)?)))
    });
}
pub fn choose(action: &str, s: &mut State, app: &Application, tx: &mpsc::Sender<Finished>) {
    if s.busy() {
        return;
    }
    let names = match app.git_repositories() {
        Ok(names) => names,
        Err(error) => {
            s.git_scope = "Profile repositories unavailable".into();
            s.modal = Modal::Git(Box::new(Screen::Error {
                message: format!("{error:#}"),
                top: 0,
            }));
            return;
        }
    };
    s.git_scope = format!(
        "Profile repositories ({}): {}",
        names.len(),
        names.join(", ")
    );
    if action == "prepare" {
        s.modal = Modal::Git(Box::new(Screen::New(Editor::new(String::new()))));
    } else if action == "inspect" {
        s.modal = Modal::Git(Box::new(Screen::Repos { names, index: 0 }));
    } else {
        let action = action.to_string();
        let app = app.clone();
        load(s, tx, move || {
            Ok(Screen::Groups {
                action,
                groups: app.git_groups()?,
                index: 0,
            })
        });
    }
}
pub fn handle(
    key: KeyEvent,
    mut screen: Screen,
    s: &mut State,
    app: &Application,
    tx: &mpsc::Sender<Finished>,
    drafts: &Drafts,
) -> Option<Command> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if let Screen::Files(manager) = screen {
        return files::handle(key, *manager, s, app, tx);
    }
    if key.code == KeyCode::Char('f') && !ctrl {
        let names = match &screen {
            Screen::Review { group, .. } | Screen::Confirm { group, .. } => {
                Some(group.repos.iter().map(|r| r.repo.clone()).collect())
            }
            Screen::Edit(form) if form.field.is_none() => Some(
                form.data
                    .group
                    .repos
                    .iter()
                    .map(|r| r.repo.clone())
                    .collect(),
            ),
            _ => None,
        };
        if let Some(names) = names {
            let back = match screen {
                Screen::Confirm {
                    id, group, action, ..
                } => Screen::Review {
                    id,
                    group,
                    action,
                    top: 0,
                },
                other => other,
            };
            files::open(names, back, s, app, tx);
            return None;
        }
    }
    if key.code == KeyCode::Esc && !matches!(&screen,Screen::Edit(f) if f.field.is_some()) {
        s.git_epoch += 1;
        s.modal = match screen {
            Screen::Confirm {
                id,
                group,
                action,
                top,
            } => Modal::Git(Box::new(Screen::Review {
                id,
                group,
                action,
                top,
            })),
            _ => Modal::GitMenu(0),
        };
        return None;
    }
    let mut command = None;
    match &mut screen {
        Screen::Files(_) => unreachable!(),
        Screen::Loading => {}
        Screen::Error { top, .. } => match key.code {
            KeyCode::Up => *top = top.saturating_sub(1),
            KeyCode::Down => *top = top.saturating_add(1),
            KeyCode::PageUp => *top = top.saturating_sub(10),
            KeyCode::PageDown => *top = top.saturating_add(10),
            _ => {}
        },
        Screen::New(editor) => {
            if key.code == KeyCode::Enter && !editor.text.trim().is_empty() {
                match app.git_repositories() {
                    Ok(names) => files::open(names, Screen::New(editor.clone()), s, app, tx),
                    Err(error) => {
                        s.modal = Modal::Git(Box::new(Screen::Error {
                            message: format!("{error:#}"),
                            top: 0,
                        }))
                    }
                }
                return None;
            } else {
                editor.key(key, false);
            }
        }
        Screen::Repos { names, index } => {
            navigate(key, index, names.len());
            if key.code == KeyCode::Enter
                && let Some(repo) = names.get(*index)
            {
                let repo = repo.clone();
                files::open(
                    vec![repo],
                    Screen::Repos {
                        names: names.clone(),
                        index: *index,
                    },
                    s,
                    app,
                    tx,
                );
                return None;
            }
        }
        Screen::Groups {
            action,
            groups,
            index,
        } => {
            navigate(key, index, groups.len());
            if key.code == KeyCode::Enter
                && let Some((id, _)) = groups.get(*index)
            {
                let id = id.clone();
                s.git_selected = Some(id.clone());
                s.git_scope = scope(&groups[*index].1);
                if action == "edit" {
                    edit(s, app, tx, id);
                } else {
                    let action = action.clone();
                    let app = app.clone();
                    load(s, tx, move || files::review(&app, id, action));
                }
                return None;
            }
        }
        Screen::Review {
            id,
            group,
            action,
            top,
        } => match key.code {
            KeyCode::Up => *top = top.saturating_sub(1),
            KeyCode::Down => *top = top.saturating_add(1),
            KeyCode::PageUp => *top = top.saturating_sub(10),
            KeyCode::PageDown => *top = top.saturating_add(10),
            KeyCode::Enter if action != "show" => {
                s.modal = Modal::Git(Box::new(Screen::Confirm {
                    id: id.clone(),
                    group: group.clone(),
                    action: action.clone(),
                    top: 0,
                }));
                return None;
            }
            _ => {}
        },
        Screen::Confirm {
            id,
            group,
            action,
            top,
        } => {
            match key.code {
                KeyCode::Up => *top = top.saturating_sub(1),
                KeyCode::Down => *top = top.saturating_add(1),
                KeyCode::PageUp => *top = top.saturating_sub(10),
                KeyCode::PageDown => *top = top.saturating_add(10),
                _ => {}
            }
            if ctrl && key.code == KeyCode::Char('y') {
                command = Some(Command::Git {
                    action: action.clone(),
                    group: id.clone(),
                    input: group.revision.to_string(),
                });
            }
        }
        Screen::Edit(form) => {
            if let Some(mut editor) = form.field.take() {
                if key.code != KeyCode::Esc
                    && !(ctrl && key.code == KeyCode::Char('s'))
                    && !(key.code == KeyCode::Enter && form.row != 4 && form.row != 6)
                {
                    editor.key(key, form.row == 4 || form.row == 6);
                }
                *form.value() = editor.text.clone();
                if key.code != KeyCode::Esc
                    && !(ctrl && key.code == KeyCode::Char('s'))
                    && !(key.code == KeyCode::Enter && form.row != 4 && form.row != 6)
                {
                    form.field = Some(editor);
                }
            } else {
                match key.code {
                    KeyCode::Tab | KeyCode::BackTab => {
                        let n = form.data.group.repos.len();
                        if n > 0 {
                            form.repo = if key.code == KeyCode::Tab {
                                (form.repo + 1) % n
                            } else {
                                (form.repo + n - 1) % n
                            };
                            form.row = 0;
                        }
                    }
                    KeyCode::Up => form.row = form.row.saturating_sub(1),
                    KeyCode::Down => {
                        form.row = (form.row + 1).min(6 + form.data.files[form.repo].len())
                    }
                    KeyCode::Char(' ') | KeyCode::Enter => {
                        if form.row == 0 {
                            form.included[form.repo] = !form.included[form.repo];
                        } else if form.row < 7 {
                            form.field = Some(Editor::new(form.value().clone()));
                        } else if let Some(file) = form.data.files[form.repo].get(form.row - 7) {
                            let selected = &mut form.data.group.repos[form.repo].files;
                            if selected.contains(&file.path) {
                                selected.retain(|p| p != &file.path);
                            } else if file.selectable {
                                selected.push(file.path.clone());
                            }
                        }
                    }
                    KeyCode::Char('s') if ctrl => {
                        form.notice = if form.included.iter().any(|v| *v) {
                            String::new()
                        } else {
                            "Select at least one repository. ".into()
                        };
                        if form.included.iter().any(|v| *v)
                            && let Ok(input) = form.document()
                        {
                            command = Some(Command::Git {
                                action: "save".into(),
                                group: form.data.id.clone(),
                                input,
                            });
                            s.git_selected = Some(form.data.id.clone());
                            s.git_scope = form_scope(form);
                        }
                    }
                    _ => {}
                }
            }
            if let Ok(document) = form.document() {
                drafts.save(app, &form.data.id, &document);
            }
        }
    }
    s.modal = Modal::Git(Box::new(screen));
    command
}
fn navigate(key: KeyEvent, index: &mut usize, len: usize) {
    match key.code {
        KeyCode::Up => *index = index.saturating_sub(1),
        KeyCode::Down => *index = (*index + 1).min(len.saturating_sub(1)),
        KeyCode::Home => *index = 0,
        KeyCode::End => *index = len.saturating_sub(1),
        _ => {}
    }
}

pub fn scope(group: &GitGroup) -> String {
    format!(
        "Repositories ({}): {}",
        group.repos.len(),
        group
            .repos
            .iter()
            .map(|r| r.repo.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}
fn form_scope(form: &Form) -> String {
    let names = form
        .data
        .group
        .repos
        .iter()
        .zip(&form.included)
        .filter(|(_, included)| **included)
        .map(|(r, _)| r.repo.as_str())
        .collect::<Vec<_>>();
    format!(
        "Included ({}): {}",
        names.len(),
        if names.is_empty() {
            "None".into()
        } else {
            names.join(", ")
        }
    )
}
fn action_label(action: &str) -> &str {
    match action {
        "prepare" => "New change",
        "save" => "Save change",
        "commit" => "Commit",
        "push" => "Push",
        "pr" => "Create PRs",
        "links" => "Update links",
        "edit" => "Edit change",
        _ => "Review change",
    }
}
fn consequence(action: &str) -> &str {
    match action {
        "commit" => "Create branches and commit the reviewed files locally.",
        "push" => "Upload reviewed commits to each repository's remote.",
        "pr" => "Open draft pull requests on the selected base branches.",
        "links" => "Update related PR links in existing pull request bodies.",
        _ => "Review files, destinations and repository progress.",
    }
}

#[cfg(test)]
mod tests;
