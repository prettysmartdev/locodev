use super::*;
use ratatui::{Terminal, backend::TestBackend, widgets::Paragraph};
fn manager() -> Manager {
    Manager {
        names: vec!["a".into(), "b".into()],
        repo: 0,
        tree: Some(GitWorktree {
            repo: "a".into(),
            branch: "main".into(),
            review: "review-token".into(),
            generation: "generation".into(),
            files: vec![
                lcd_app::GitWorkingFile {
                    path: "tracked".into(),
                    status: "Index: clean · Worktree: modified".into(),
                    blocked: false,
                },
                lcd_app::GitWorkingFile {
                    path: "new file".into(),
                    status: "Untracked".into(),
                    blocked: false,
                },
            ],
        }),
        index: 0,
        selected: BTreeSet::new(),
        mode: Mode::List,
        back: Box::new(Screen::New(Editor::new("feature/new".into()))),
        changed: false,
    }
}
#[test]
fn file_selection_and_confirmation_do_not_dispatch_on_enter_or_escape() {
    let dir = tempfile::tempdir().unwrap();
    let app = super::super::tests::app(dir.path());
    let (tx, _) = mpsc::channel();
    let mut state = State::default();
    let mut manager = manager();
    // Select one file, open actions, choose discard, then press Enter again.
    for code in [
        KeyCode::Char(' '),
        KeyCode::Enter,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Enter,
        KeyCode::Enter,
    ] {
        assert!(
            handle(
                KeyEvent::new(code, KeyModifiers::NONE),
                manager,
                &mut state,
                &app,
                &tx
            )
            .is_none()
        );
        let Modal::Git(screen) = std::mem::take(&mut state.modal) else {
            panic!()
        };
        let Screen::Files(next) = *screen else {
            panic!()
        };
        manager = *next;
    }
    let Mode::Confirm(input, _) = &manager.mode else {
        panic!()
    };
    assert_eq!(input.action, "discard");
    assert_eq!(input.files, ["tracked"]);
    assert_eq!(input.review, "review-token");
    assert!(!state.busy());
    handle(
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        manager,
        &mut state,
        &app,
        &tx,
    );
    assert!(
        matches!(&state.modal, Modal::Git(screen) if matches!(&**screen, Screen::Files(m) if matches!(m.mode, Mode::Actions(_))))
    );
}
#[test]
fn continuing_new_change_preserves_its_branch_without_creating_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = super::super::tests::app(dir.path());
    let (tx, _) = mpsc::channel();
    let mut state = State::default();
    let command = handle(
        KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
        manager(),
        &mut state,
        &app,
        &tx,
    );
    assert!(
        matches!(command, Some(Command::Git { action, input, .. }) if action == "prepare" && input == "feature/new")
    );
    assert_eq!(state.git_scope, "Profile repositories: a, b");
}
#[test]
fn working_files_and_destructive_confirmation_keep_scope_and_controls_on_resize() {
    let mut manager = manager();
    manager.selected.insert("new file".into());
    let confirm = Mode::Confirm(request(&manager, "discard", String::new()), 0);
    for mode in [
        Mode::List,
        Mode::Actions(0),
        Mode::Message(Editor::new("A commit message".into())),
        confirm,
        Mode::Report("Stash saved; restore with git stash apply".into(), 0),
    ] {
        manager.mode = mode;
        for (width, height) in [(120, 40), (80, 24), (40, 12), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|f| {
                    f.render_widget(Paragraph::new("Background"), f.area());
                    draw(f, &mut manager);
                })
                .unwrap();
            if width >= 80 {
                let buffer = terminal.backend().buffer();
                let text = buffer
                    .content
                    .iter()
                    .map(|c| c.symbol())
                    .collect::<String>();
                assert!(
                    text.contains("Background")
                        && text.contains("Repository: a")
                        && text.contains("Current branch: main")
                );
                assert!(text.contains("Esc"));
                assert!(text.contains("Selected files: 1"));
                let corners = ["╭", "╮", "╰", "╯"].map(|symbol| {
                    let index = buffer
                        .content
                        .iter()
                        .position(|c| c.symbol() == symbol)
                        .unwrap();
                    (index as u16 % width, index as u16 / width)
                });
                let [(left, top), (right, _), (_, bottom), _] = corners;
                // All steps retain a centered rounded frame with background margins.
                assert!(left > 0 && top > 0 && right < width - 1 && bottom < height - 1);
                assert!((left as i32 - (width - right - 1) as i32).abs() <= 1);
                assert!((top as i32 - (height - bottom - 1) as i32).abs() <= 1);
                let row = |needle: &str| {
                    buffer
                        .content
                        .chunks(width as usize)
                        .position(|cells| {
                            cells
                                .iter()
                                .map(|c| c.symbol())
                                .collect::<String>()
                                .contains(needle)
                        })
                        .unwrap()
                };
                assert!(row("Repository: a") < row("Selected files: 1"));
                assert!(row("Selected files: 1") < row("Esc"));
                if width == 120 {
                    let expected = match manager.mode {
                        Mode::List => (104, 30),
                        Mode::Actions(_) => (80, 21),
                        Mode::Message(_) => (96, 26),
                        Mode::Confirm(..) | Mode::Report(..) => (88, 24),
                    };
                    assert_eq!((right - left + 1, bottom - top + 1), expected);
                }
                if matches!(manager.mode, Mode::Confirm(..)) {
                    assert!(
                        text.contains("PERMANENT")
                            && text.contains("new file")
                            && text.contains("Ctrl+Y")
                    );
                }
            }
        }
    }
}
