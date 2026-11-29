use super::state::Confirmation;
use super::*;
use crossterm::event::KeyEvent;

pub(super) fn handle(
    key: KeyEvent,
    s: &mut State,
    app: &Application,
    done_tx: &mpsc::Sender<Finished>,
    drafts: &drafts::Drafts,
) -> Option<Command> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let mut action = None;
    if !matches!(s.modal, Modal::None) {
        let modal = std::mem::take(&mut s.modal);
        match modal {
            Modal::GitMenu(index) => match key.code {
                KeyCode::Esc => {}
                KeyCode::Up => s.modal = Modal::GitMenu(index.saturating_sub(1)),
                KeyCode::Down => {
                    s.modal = Modal::GitMenu((index + 1).min(super::dialogs::GIT.len() - 1))
                }
                KeyCode::Enter => {
                    let (name, _) = super::dialogs::GIT[index];
                    s.modal = Modal::Input {
                        action: "git".into(),
                        fields: vec![name.into()],
                        text: if name == "inspect" {
                            s.selected.clone()
                        } else {
                            String::new()
                        },
                    };
                }
                _ => s.modal = Modal::GitMenu(index),
            },
            Modal::Urls(index) => {
                let urls = super::dialogs::urls(s);
                let index = index.min(urls.len().saturating_sub(1));
                match key.code {
                    KeyCode::Esc => {}
                    KeyCode::Up => s.modal = Modal::Urls(index.saturating_sub(1)),
                    KeyCode::Down => {
                        s.modal = Modal::Urls((index + 1).min(urls.len().saturating_sub(1)))
                    }
                    KeyCode::Enter if !urls.is_empty() => {
                        let (repo, name, _) = &urls[index];
                        action = Some(Command::Open {
                            repo: repo.clone(),
                            name: name.clone(),
                        });
                        s.modal = Modal::Urls(index);
                    }
                    _ => s.modal = Modal::Urls(index),
                }
            }
            Modal::GitResult => {
                s.modal = Modal::GitResult;
                match key.code {
                    KeyCode::Esc => {
                        s.git_pending = None;
                        s.modal = Modal::GitMenu(0);
                    }
                    KeyCode::Enter if !s.busy() => action = s.git_pending.take(),
                    KeyCode::Up => s.git_output.scroll(-1),
                    KeyCode::Down => s.git_output.scroll(1),
                    KeyCode::PageUp => s.git_output.scroll(-10),
                    KeyCode::PageDown => s.git_output.scroll(10),
                    KeyCode::Home => {
                        s.git_output.top = 0;
                        s.git_output.follow = false;
                    }
                    KeyCode::Left => {
                        s.git_output.horizontal = s.git_output.horizontal.saturating_sub(8)
                    }
                    KeyCode::Right => {
                        s.git_output.horizontal = s.git_output.horizontal.saturating_add(8)
                    }
                    KeyCode::End => s.git_output.follow = true,
                    _ => {}
                }
            }
            Modal::GitEditor {
                group,
                mut text,
                mut cursor,
            } => {
                let before = text.clone();
                match key.code {
                    KeyCode::Esc => return None,
                    KeyCode::Char('s') if ctrl => {
                        drafts.save(app, &group, &text);
                        s.modal = Modal::GitEditor {
                            group: group.clone(),
                            text: text.clone(),
                            cursor,
                        };
                        return Some(Command::Git {
                            action: "save".into(),
                            group,
                            input: text,
                        });
                    }
                    KeyCode::Left => {
                        if cursor > 0 {
                            cursor = text[..cursor].char_indices().last().map_or(0, |(i, _)| i);
                        }
                    }
                    KeyCode::Right => {
                        if cursor < text.len() {
                            cursor += text[cursor..].chars().next().unwrap().len_utf8();
                        }
                    }
                    KeyCode::Home => cursor = 0,
                    KeyCode::End => cursor = text.len(),
                    KeyCode::Enter if text.len() < 1024 * 1024 => {
                        text.insert(cursor, '\n');
                        cursor += 1;
                    }
                    KeyCode::Backspace if cursor > 0 => {
                        let prev = text[..cursor].char_indices().last().map_or(0, |(i, _)| i);
                        text.drain(prev..cursor);
                        cursor = prev;
                    }
                    KeyCode::Char(c) if !ctrl && text.len() < 1024 * 1024 => {
                        text.insert(cursor, c);
                        cursor += c.len_utf8();
                    }
                    _ => {}
                }
                if text != before {
                    drafts.save(app, &group, &text);
                }
                s.modal = Modal::GitEditor {
                    group,
                    text,
                    cursor,
                };
            }
            Modal::Palette {
                mut index,
                mut query,
            } => {
                let names = super::palette::matches(&query);
                match key.code {
                    KeyCode::Esc => return None,
                    KeyCode::Home => index = 0,
                    KeyCode::End => index = names.len().saturating_sub(1),
                    KeyCode::Up => index = index.saturating_sub(1),
                    KeyCode::Down => index = (index + 1).min(names.len().saturating_sub(1)),
                    KeyCode::Backspace => {
                        query.pop();
                        index = 0;
                    }
                    KeyCode::Char(c) if !ctrl && query.len() < 128 => {
                        query.push(c);
                        index = 0;
                    }
                    KeyCode::Enter => {
                        if let Some(name) = names.get(index) {
                            if s.busy() && *name != "down" && *name != "cancel" {
                                s.output
                                    .append("Busy; Ctrl+C opens shutdown confirmation.\n");
                            } else {
                                return choose(name, s);
                            }
                        }
                    }
                    _ => {}
                }
                s.modal = Modal::Palette { index, query };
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
                        if name == "git" && fields.len() == 2 && fields[0] == "edit" {
                            let app = app.clone();
                            let tx = done_tx.clone();
                            let group = fields[1].clone();
                            s.active.insert(0, "load draft".into());
                            thread::spawn(move || {
                                let text = app.git_draft(&group).map_err(|e| e.to_string());
                                let _ = tx.send(Finished::Draft { group, text });
                            });
                            return None;
                        }
                        if name == "git"
                            && fields.len() == 2
                            && ["inspect", "show"].contains(&fields[0].as_str())
                        {
                            fields.push(String::new());
                        }
                        if (name == "open" && fields.len() < 2)
                            || (name == "git" && fields.len() < 3)
                        {
                            s.modal = Modal::Input {
                                action: name,
                                fields,
                                text: String::new(),
                            };
                        } else {
                            match Command::from_arguments(&name, &fields) {
                                Ok(command) => {
                                    if name == "git"
                                        && ["commit", "push", "pr", "links"]
                                            .contains(&fields[0].as_str())
                                    {
                                        s.git_pending = Some(command);
                                        action = Some(Command::Git {
                                            action: "show".into(),
                                            group: fields[1].clone(),
                                            input: String::new(),
                                        });
                                    } else {
                                        action = Some(command);
                                    }
                                }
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
            KeyCode::Char('p') => {
                s.modal = Modal::Palette {
                    index: 0,
                    query: String::new(),
                }
            }
            KeyCode::Char('a') => s.select_repo(-1),
            KeyCode::Char('d') => s.select_repo(1),
            KeyCode::Char('g') => action = choose("git", s),
            KeyCode::Char('u') => s.confirmation = Some(Confirmation::Up),
            KeyCode::Char('o') => action = choose("urls", s),
            KeyCode::Char('s') => {
                s.output_large = !s.output_large;
                s.pane = if s.output_large { 2 } else { 1 };
            }
            KeyCode::Char('b') => action = choose("open", s),
            KeyCode::Char(c) => action = shortcut(c),
            _ => {}
        }
    } else {
        match key.code {
            KeyCode::F(1) => {
                s.modal = Modal::Palette {
                    index: 0,
                    query: String::new(),
                }
            }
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
        "down" => {
            s.confirmation = Some(Confirmation::Shutdown);
            None
        }
        "git" => {
            s.modal = Modal::GitMenu(0);
            None
        }
        "urls" => {
            s.modal = Modal::Urls(0);
            None
        }
        "variant" | "open" | "logs" | "cancel" => {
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
                    "Choose preview from the palette first; review the stop/start plan before applying.\n",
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
        't' => Some(Command::Test),
        'l' => Some(Command::Plan),
        _ => None,
    }
}

// Confirmation overlays preserve the prompt/editor underneath them.
// Some(None) consumes a key without taking an action.
pub(super) fn confirmation_key(key: KeyEvent, s: &mut State) -> Option<Option<Confirmation>> {
    let requested = if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('c') => Some(Confirmation::Shutdown),
            KeyCode::Char('q') => Some(Confirmation::Detach),
            _ => None,
        }
    } else {
        None
    };
    if let Some(pending) = s.confirmation {
        if pending == Confirmation::Shutdown && key.code == KeyCode::Enter {
            s.confirmation = None;
            return Some(Some(Confirmation::Down));
        }
        if (pending == Confirmation::Up && key.code == KeyCode::Enter)
            || (pending != Confirmation::Up && requested == Some(pending))
        {
            s.confirmation = None;
            return Some(Some(pending));
        }
        if key.code == KeyCode::Esc {
            s.confirmation = None;
        }
        return Some(None);
    }
    if let Some(requested) = requested {
        s.confirmation = Some(requested);
        return Some(None);
    }
    None
}

pub(super) fn mouse(event: crossterm::event::MouseEvent, s: &mut State) {
    use crossterm::event::MouseEventKind;
    let delta = match event.kind {
        MouseEventKind::ScrollUp => -3,
        MouseEventKind::ScrollDown => 3,
        _ => return,
    };
    if matches!(s.modal, Modal::GitResult) {
        s.git_output.scroll(delta);
        return;
    }
    if !matches!(s.modal, Modal::None) {
        return;
    }
    if let Some(pane) = s
        .pane_areas
        .iter()
        .position(|r| r.contains((event.column, event.row).into()))
    {
        s.pane = pane;
        s.buffer().scroll(delta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shutdown_enter_stops_without_exit_and_ctrl_c_requests_exit() {
        let mut s = State::default();
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(confirmation_key(ctrl_c, &mut s), Some(None));
        assert_eq!(
            confirmation_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut s),
            Some(Some(Confirmation::Down))
        );
        assert_eq!(s.confirmation, None);
        assert_eq!(confirmation_key(ctrl_c, &mut s), Some(None));
        assert_eq!(
            confirmation_key(ctrl_c, &mut s),
            Some(Some(Confirmation::Shutdown))
        );
    }
    #[test]
    fn start_requires_enter_and_escape_preserves_underlying_modal() {
        let mut s = State {
            confirmation: Some(Confirmation::Up),
            modal: Modal::Urls(0),
            ..State::default()
        };
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(
            confirmation_key(key(KeyCode::Char('u')), &mut s),
            Some(None)
        );
        assert_eq!(s.confirmation, Some(Confirmation::Up));
        assert_eq!(confirmation_key(key(KeyCode::Esc), &mut s), Some(None));
        assert_eq!(s.confirmation, None);
        assert!(matches!(s.modal, Modal::Urls(0)));
        s.confirmation = Some(Confirmation::Up);
        assert_eq!(
            confirmation_key(key(KeyCode::Enter), &mut s),
            Some(Some(Confirmation::Up))
        );
        assert_eq!(s.confirmation, None);
    }
    #[test]
    fn confirmations_require_matching_second_key_and_escape_preserves_input() {
        for (key, action, other) in [
            ('c', Confirmation::Shutdown, 'q'),
            ('q', Confirmation::Detach, 'c'),
        ] {
            let mut s = State {
                modal: Modal::Input {
                    action: "variant".into(),
                    fields: vec![],
                    text: "dev".into(),
                },
                ..State::default()
            };
            s.active.insert(1, "up".into());
            let key = KeyEvent::new(KeyCode::Char(key), KeyModifiers::CONTROL);
            assert_eq!(confirmation_key(key, &mut s), Some(None));
            assert_eq!(s.confirmation, Some(action));
            for ignored in [
                KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
                KeyEvent::new(KeyCode::Char(other), KeyModifiers::CONTROL),
            ] {
                assert_eq!(confirmation_key(ignored, &mut s), Some(None));
                assert_eq!(s.confirmation, Some(action));
            }
            assert_eq!(
                confirmation_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut s),
                Some(None)
            );
            assert_eq!(s.confirmation, None);
            assert!(matches!(&s.modal, Modal::Input { text, .. } if text == "dev"));
            assert_eq!(confirmation_key(key, &mut s), Some(None));
            assert_eq!(confirmation_key(key, &mut s), Some(Some(action)));
            assert_eq!(s.confirmation, None);
            assert!(s.busy());
        }
        let mut s = State::default();
        assert!(shortcut('x').is_none());
        assert!(choose("down", &mut s).is_none());
        assert_eq!(s.confirmation, Some(Confirmation::Shutdown));
    }
    use crossterm::event::{MouseEvent, MouseEventKind};
    #[test]
    fn wheel_targets_the_hovered_pane_and_modal() {
        let mut s = State::default();
        s.output.append("one\ntwo\nthree\nfour\nfive\n");
        s.output.visible(1);
        s.pane_areas[2] = ratatui::layout::Rect::new(0, 10, 80, 10);
        let mouse = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 10,
            row: 12,
            modifiers: KeyModifiers::NONE,
        };
        super::mouse(mouse, &mut s);
        assert_eq!(s.pane, 2);
        assert!(!s.output.follow);
        assert_eq!(s.output.visible(1).to_string().trim(), "two");
        s.modal = Modal::Urls(0);
        super::mouse(mouse, &mut s);
        assert_eq!(s.output.visible(1).to_string().trim(), "two");
        s.modal = Modal::GitResult;
        s.git_output.append("a\nb\nc\nd\ne\n");
        s.git_output.top = 4;
        super::mouse(mouse, &mut s);
        assert_eq!(s.git_output.visible(1).to_string().trim(), "b");
    }
    #[test]
    fn palette_routes_to_dedicated_dialogs() {
        let mut s = State::default();
        assert!(choose("git", &mut s).is_none());
        assert!(matches!(s.modal, Modal::GitMenu(0)));
        assert!(choose("urls", &mut s).is_none());
        assert!(matches!(s.modal, Modal::Urls(0)));
    }
}
