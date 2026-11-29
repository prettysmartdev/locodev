mod render;
use super::{Application, Command, Finished, Modal, State, drafts::Drafts, text_editor::Editor};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use lcd_app::{GitEdit, GitFile, GitGroup};
pub use render::{draw, summary};

use std::{sync::mpsc, thread};

pub enum Screen {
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
    Inspect {
        repo: String,
        files: Vec<GitFile>,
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
    Error(String),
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
    let epoch = s.git_epoch;
    s.active.insert(0, "Loading Git".into());
    s.modal = Modal::Git(Box::new(Screen::Loading));
    let tx = tx.clone();
    thread::spawn(move || {
        let result = work().unwrap_or_else(|e| Screen::Error(format!("{e:#}")));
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
    if action == "prepare" {
        s.modal = Modal::Git(Box::new(Screen::New(Editor::new(String::new()))));
    } else if action == "inspect" {
        let names = s
            .view
            .iter()
            .flat_map(|v| &v.repos)
            .filter(|r| r.variant.is_some())
            .map(|r| r.name.clone())
            .collect();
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
    if key.code == KeyCode::Esc && !matches!(&screen,Screen::Edit(f) if f.field.is_some()) {
        s.git_epoch += 1;
        s.modal = Modal::GitMenu(0);
        return None;
    }
    let mut command = None;
    match &mut screen {
        Screen::Loading | Screen::Error(_) => {}
        Screen::New(editor) => {
            if key.code == KeyCode::Enter && !editor.text.trim().is_empty() {
                command = Some(app.new_git_group(editor.text.trim().into()));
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
                let app = app.clone();
                load(s, tx, move || {
                    Ok(Screen::Inspect {
                        files: app.git_files(&repo)?,
                        repo,
                        index: 0,
                    })
                });
                return None;
            }
        }
        Screen::Inspect { files, index, .. } => navigate(key, index, files.len()),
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
                if action == "edit" {
                    edit(s, app, tx, id);
                } else {
                    let action = action.clone();
                    let app = app.clone();
                    load(s, tx, move || {
                        Ok(Screen::Review {
                            group: app.git_group(&id)?,
                            id,
                            action,
                            top: 0,
                        })
                    });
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
                command = Some(Command::Git {
                    action: action.clone(),
                    group: id.clone(),
                    input: group.revision.to_string(),
                })
            }
            _ => {}
        },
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
                        } else if let Some(file) = form.data.files[form.repo].get(form.row - 7)
                            && file.selectable
                        {
                            let selected = &mut form.data.group.repos[form.repo].files;
                            if selected.contains(&file.path) {
                                selected.retain(|p| p != &file.path);
                            } else {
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
