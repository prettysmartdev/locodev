use super::super::{modal, render};
use super::*;
use ratatui::Frame;

fn explanation(action: &str) -> &'static str {
    match action {
        "stage" => {
            "Stage the entire working copy of each selected file, including untracked files."
        }
        "unstage" => "Remove selected files from the index. Keep their working copies.",
        "commit" => {
            "Stage and commit selected whole files on the CURRENT branch. Other staged files are excluded."
        }
        "stash" => {
            "Stash selected tracked and untracked files, then remove their changes from the working tree."
        }
        _ => {
            "PERMANENT: restore selected tracked files and their index entries to HEAD. Delete selected untracked and newly added files. No stash is created."
        }
    }
}
pub fn draw(frame: &mut Frame, manager: &mut Manager) {
    let tree = manager.tree.as_ref();
    let scope = format!(
        "Repository: {} ({}/{}) · Current branch: {}\nSelected files: {}",
        manager
            .names
            .get(manager.repo)
            .map_or("none", String::as_str),
        manager.repo + 1,
        manager.names.len(),
        tree.map_or("unavailable", |t| &t.branch),
        manager.selected.len()
    );
    let is_new = matches!(*manager.back, Screen::New(_));
    let (title, subtitle, actions, size) = match &manager.mode {
        Mode::List => (
            "Working files",
            if is_new {
                "Handle existing changes, or keep them for the new change."
            } else {
                "Choose tracked or untracked files to manage."
            },
            if is_new {
                "Space: select · Enter: actions · Ctrl+A: all · Tab: repo\nCtrl+N: continue with files as-is · R: refresh · Esc: back"
            } else {
                "Space: select · Enter: actions · Ctrl+A: all · Tab: repo\nCtrl+N / Esc: return to workflow · R: refresh"
            },
            (104, 30),
        ),
        Mode::Actions(_) => (
            "File actions",
            "Choose what to do with the selected files.",
            "↑/↓: action · Enter: choose · Esc: files",
            (80, 21),
        ),
        Mode::Message(_) => (
            "Commit message",
            "Describe the changes to commit on the current branch.",
            "Enter: new line · Ctrl+S: review commit · Esc: back",
            (96, 26),
        ),
        Mode::Confirm(input, _) => (
            match input.action.as_str() {
                "stage" => "Confirm stage",
                "unstage" => "Confirm unstage",
                "commit" => "Confirm commit",
                "stash" => "Confirm stash",
                _ => "Confirm discard",
            },
            "Check the affected files and consequences before confirming.",
            "Ctrl+Y: confirm · Esc: cancel · ↑/↓ PgUp/PgDn: scroll",
            (88, 24),
        ),
        Mode::Report(_, _) => (
            "File action result",
            "Review the outcome and any recovery instructions.",
            "Enter / Esc: working files · ↑/↓ PgUp/PgDn: scroll",
            (88, 24),
        ),
    };
    let area = modal::Dialog {
        title,
        subtitle,
        scope: &scope,
        actions,
        size,
    }
    .draw(frame);
    match &mut manager.mode {
        Mode::List => render::list(
            frame,
            area,
            tree.map_or_else(Vec::new, |t| {
                t.files
                    .iter()
                    .map(|f| {
                        format!(
                            "[{}] {:?}\n  {}",
                            if manager.selected.contains(&f.path) {
                                "x"
                            } else {
                                " "
                            },
                            f.path,
                            f.status
                        )
                    })
                    .collect()
            }),
            manager.index,
            if tree.is_some() {
                "Working tree clean. No uncommitted or untracked files."
            } else {
                "Repository unavailable. Press R to retry or Tab for another repository."
            },
        ),
        Mode::Actions(index) => render::list(
            frame,
            area,
            ACTIONS
                .iter()
                .map(|(_, title, subtitle)| format!("{title}\n  {subtitle}"))
                .collect(),
            *index,
            "",
        ),
        Mode::Message(editor) => render::draw_editor(frame, editor, area),
        Mode::Confirm(input, top) => {
            let text = format!(
                "Action: {}\n{}\n\nSelected files ({}):\n{}\n\n{}",
                input.action,
                explanation(&input.action),
                input.files.len(),
                input
                    .files
                    .iter()
                    .map(|path| format!("  {path:?}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                if input.message.is_empty() {
                    String::new()
                } else {
                    format!("Commit message:\n{}", input.message)
                }
            );
            render::scroll_text(frame, area, &text, top);
        }
        Mode::Report(text, top) => render::scroll_text(frame, area, text, top),
    }
}
