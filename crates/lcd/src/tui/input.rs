use super::*;
use crossterm::event::KeyEvent;

pub(super) fn handle(
    key: KeyEvent,
    s: &mut State,
    app: &Application,
    done_tx: &mpsc::Sender<Finished>,
) -> Option<Command> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let mut action = None;
    if ctrl && key.code == KeyCode::Char('d') {
        action = Some(Command::Down);
        s.modal = Modal::None;
    } else if !matches!(s.modal, Modal::None) {
        let modal = std::mem::take(&mut s.modal);
        match modal {
            Modal::Palette(mut index) => {
                let names = palette_names();
                match key.code {
                    KeyCode::Esc => {}
                    KeyCode::Home => s.modal = Modal::Palette(0),
                    KeyCode::End => s.modal = Modal::Palette(names.len() - 1),
                    KeyCode::Up => {
                        index = index.saturating_sub(1);
                        s.modal = Modal::Palette(index);
                    }
                    KeyCode::Down => {
                        index = (index + 1).min(names.len() - 1);
                        s.modal = Modal::Palette(index);
                    }
                    KeyCode::Enter => {
                        let name = names[index];
                        if s.busy() && name != "down" {
                            s.output
                                .append("Busy; Ctrl+D remains available to cancel/down.\n");
                        } else {
                            action = choose(name, s);
                        }
                    }
                    _ => s.modal = Modal::Palette(index),
                }
            }
            Modal::Input {
                action: name,
                mut fields,
                mut text,
            } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    if name == "search" {
                        s.buffer().query = text;
                        s.buffer().search_next();
                    } else if name == "variant" {
                        if !s.busy() {
                            s.revision += 1;
                            s.preview = None;
                            s.active.insert(0, "variant".into());
                            let app = app.clone();
                            let tx = done_tx.clone();
                            thread::spawn(move || {
                                let _ = tx.send(Finished::Variant(
                                    app.select_variant(&text).map_err(|e| format!("{e:#}")),
                                ));
                            });
                        }
                    } else {
                        fields.push(text);
                        if name == "open" && fields.len() < 2 {
                            s.modal = Modal::Input {
                                action: name,
                                fields,
                                text: String::new(),
                            };
                        } else {
                            match Command::from_arguments(&name, &fields) {
                                Ok(command) => action = Some(command),
                                Err(e) => s.output.append(&format!("{e}\n")),
                            }
                        }
                    }
                }
                KeyCode::Backspace => {
                    text.pop();
                    s.modal = Modal::Input {
                        action: name,
                        fields,
                        text,
                    };
                }
                KeyCode::Char(c) if !ctrl && text.len() < 1024 => {
                    text.push(c);
                    s.modal = Modal::Input {
                        action: name,
                        fields,
                        text,
                    };
                }
                _ => {
                    s.modal = Modal::Input {
                        action: name,
                        fields,
                        text,
                    }
                }
            },
            Modal::None => {}
        }
    } else if ctrl {
        match key.code {
            KeyCode::Char('h') => s.modal = Modal::Palette(0),
            KeyCode::Char('g') => action = Some(Command::Preview),
            KeyCode::Char('a') => action = choose("apply", s),
            KeyCode::Char('b') => action = choose("open", s),
            KeyCode::Char(c) => action = shortcut(c),
            _ => {}
        }
    } else {
        match key.code {
            KeyCode::Backspace | KeyCode::F(1) => s.modal = Modal::Palette(0),
            KeyCode::Tab => s.select_repo(1),
            KeyCode::BackTab => s.select_repo(-1),
            KeyCode::F(6) => s.pane = (s.pane + 1) % 3,
            KeyCode::PageUp => s.buffer().scroll(-10),
            KeyCode::PageDown => s.buffer().scroll(10),
            KeyCode::Up => s.buffer().scroll(-1),
            KeyCode::Down => s.buffer().scroll(1),
            KeyCode::Left => {
                let b = s.buffer();
                b.horizontal = b.horizontal.saturating_sub(8);
            }
            KeyCode::Right => {
                let b = s.buffer();
                b.horizontal = b.horizontal.saturating_add(8);
            }
            KeyCode::Home => {
                let b = s.buffer();
                b.follow = false;
                b.top = 0;
            }
            KeyCode::End => s.buffer().follow = true,
            KeyCode::Char('f') => {
                let b = s.buffer();
                b.follow = !b.follow;
            }
            KeyCode::Char('/') => {
                s.modal = Modal::Input {
                    action: "search".into(),
                    fields: vec![],
                    text: String::new(),
                }
            }
            KeyCode::Char('n') => s.buffer().search_next(),
            _ => {}
        }
    }

    action
}
fn choose(name: &str, s: &mut State) -> Option<Command> {
    match name {
        "variant" | "open" | "logs" => {
            s.modal = Modal::Input {
                action: name.into(),
                fields: vec![],
                text: if name == "open" {
                    s.selected.clone()
                } else {
                    String::new()
                },
            };
            None
        }
        "apply" => match s.preview.take() {
            Some(p) => Some(Command::Apply {
                generation: p.token,
            }),
            None => {
                s.output.append(
                    "Preview first (Ctrl+G); review the stop/start plan before applying.\n",
                );
                None
            }
        },
        _ => Command::from_arguments(name, &[]).ok(),
    }
}
pub(crate) fn shortcut(key: char) -> Option<Command> {
    match key {
        'v' => Some(Command::Validate),
        'u' => Some(Command::Up),
        'd' => Some(Command::Down),
        'p' => Some(Command::Pull),
        't' => Some(Command::Test),
        'o' => Some(Command::Doctor),
        's' => Some(Command::Probe),
        'l' => Some(Command::Plan),
        _ => None,
    }
}
