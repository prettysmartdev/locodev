use super::*;
use ratatui::{Terminal, backend::TestBackend, widgets::Paragraph};
use std::sync::Arc;

pub(super) fn group() -> GitGroup {
    let mut text =
        "revision=7\nbranch='feature/demo'\nstarted=false\nphase='reviewed'\nworker_error=''\n"
            .to_owned();
    for name in ["api", "web"] {
        text += &format!(
            "[[repos]]\nrepo='{name}'\npath='/tmp/{name}'\nsource_branch='main'\nbranch='feature/demo'\nremote='origin'\nbase='main'\nfiles=['source.rs']\nmessage='Explain the change'\ntitle='Improve the app'\nbody='Tests passed'\nreview='review'\nhead='head'\ntree='tree'\norigin='https://example.test/{name}'\ncommit=''\npushed=false\npr=''\nlinked=false\nerror=''\n"
        );
    }
    toml::from_str(&text).unwrap()
}
pub(super) fn app(dir: &std::path::Path) -> Application {
    std::fs::create_dir(dir.join("api")).unwrap();
    let profile = dir.join("profile.toml");
    std::fs::write(&profile, format!("schema=1\nname='modal'\nroot={dir:?}\ndefault_variant='dev'\n[variants.dev]\napi='dev'\n[repos.api]\npath='api'\n[repos.api.variants.dev]\ncommand={{argv=['true']}}\n")).unwrap();
    let context =
        lcd_app::EnvironmentContext::resolve(&profile, dir, dir.join("home"), None).unwrap();
    Application::new(
        context,
        Arc::new(crate::adapters::Processes),
        Arc::new(lcd_app::System),
        Arc::new(lcd_engine::gh::SystemGitHost),
    )
}
#[test]
fn effects_require_separate_confirmation_and_preserve_reviewed_revision() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let drafts = Drafts::new();
    let (tx, _) = mpsc::channel();
    for action in ["commit", "push", "pr", "links"] {
        let mut state = State::default();
        let review = Screen::Review {
            id: "change".into(),
            group: group(),
            action: action.into(),
            top: 0,
        };
        assert!(
            handle(
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                review,
                &mut state,
                &app,
                &tx,
                &drafts
            )
            .is_none()
        );
        let Modal::Git(screen) = std::mem::take(&mut state.modal) else {
            panic!()
        };
        assert!(matches!(*screen, Screen::Confirm { .. }));
        // A repeated Enter cannot execute the important action.
        assert!(
            handle(
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                *screen,
                &mut state,
                &app,
                &tx,
                &drafts
            )
            .is_none()
        );
        let Modal::Git(screen) = std::mem::take(&mut state.modal) else {
            panic!()
        };
        assert!(
            handle(
                KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                *screen,
                &mut state,
                &app,
                &tx,
                &drafts
            )
            .is_none()
        );
        let Modal::Git(screen) = std::mem::take(&mut state.modal) else {
            panic!()
        };
        assert!(matches!(*screen, Screen::Review { .. }));
        handle(
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            *screen,
            &mut state,
            &app,
            &tx,
            &drafts,
        );
        let Modal::Git(screen) = std::mem::take(&mut state.modal) else {
            panic!()
        };
        let command = handle(
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
            *screen,
            &mut state,
            &app,
            &tx,
            &drafts,
        );
        assert!(
            matches!(command, Some(Command::Git { action: a, group: id, input }) if a == action && id == "change" && input == "7")
        );
    }
}
#[test]
fn every_flow_uses_a_scoped_modal_and_survives_resize() {
    let form = Form::new(GitEdit {
        id: "change".into(),
        group: group(),
        files: vec![vec![], vec![]],
        included: vec![true, false],
    });
    let mut screens = vec![
        Screen::Loading,
        Screen::Error {
            message: "Try again".into(),
            top: 0,
        },
        Screen::New(Editor::new("feature/demo".into())),
        Screen::Repos {
            names: vec!["api".into(), "web".into()],
            index: 1,
        },
        Screen::Edit(form.clone()),
    ];
    for row in 1..7 {
        let mut editor = form.clone();
        editor.row = row;
        editor.field = Some(Editor::new(
            "A long message with 界 and e\u{301}.\nSecond paragraph".into(),
        ));
        screens.push(Screen::Edit(editor));
    }
    for action in ["show", "edit", "commit", "push", "pr", "links"] {
        screens.push(Screen::Groups {
            action: action.into(),
            groups: vec![("change".into(), group())],
            index: 0,
        });
        screens.push(Screen::Review {
            id: "change".into(),
            group: group(),
            action: action.into(),
            top: 0,
        });
        screens.push(Screen::Confirm {
            id: "change".into(),
            group: group(),
            action: action.into(),
            top: 0,
        });
    }
    for (w, h) in [(120, 40), (80, 24), (40, 12), (20, 6), (1, 1)] {
        for screen in &mut screens {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal
                .draw(|f| {
                    f.render_widget(Paragraph::new("Background"), f.area());
                    draw(f, screen, "saved", "Repositories: api, web", "");
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            if w >= 80 {
                let text = buffer
                    .content
                    .iter()
                    .map(|c| c.symbol())
                    .collect::<String>();
                assert!(text.contains("Background"));
                assert!(text.contains("api") || text.contains("web"));
                assert!(text.contains("Esc"));
                assert!(text.contains('╭') && text.contains('╯'));
                if matches!(screen, Screen::Confirm { .. }) {
                    assert!(text.contains("Ctrl+Y"));
                }
            }
        }
    }
}

#[test]
fn repository_choices_do_not_wait_for_live_status() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let mut state = State::default();
    let (tx, _) = mpsc::channel();
    choose("inspect", &mut state, &app, &tx);
    assert!(state.view.is_none());
    assert!(
        matches!(&state.modal, Modal::Git(screen) if matches!(&**screen, Screen::Repos { names, .. } if names == &["api"]))
    );
    choose("prepare", &mut state, &app, &tx);
    assert_eq!(state.git_scope, "Profile repositories (1): api");
}

#[test]
fn previously_selected_file_can_be_deselected_after_unstaging_makes_it_untracked() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path());
    let drafts = Drafts::new();
    let (tx, _) = mpsc::channel();
    let mut state = State::default();
    let mut form = Form::new(GitEdit {
        id: "change".into(),
        group: group(),
        files: vec![
            vec![lcd_app::GitFile {
                path: "source.rs".into(),
                note: "untracked".into(),
                selectable: false,
            }],
            vec![],
        ],
        included: vec![true, true],
    });
    form.row = 7;
    handle(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        Screen::Edit(form),
        &mut state,
        &app,
        &tx,
        &drafts,
    );
    let Modal::Git(screen) = state.modal else {
        panic!()
    };
    let Screen::Edit(form) = *screen else {
        panic!()
    };
    assert!(form.data.group.repos[0].files.is_empty());
}
