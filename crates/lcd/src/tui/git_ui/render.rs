use super::super::{State, chrome};
use super::{
    Editor, Form, Screen, action_label, consequence, form_scope, modal::Dialog, scope,
    summary::summary,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::Line,
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};
const LABELS: [&str; 7] = [
    "Include repository",
    "Branch",
    "Remote",
    "Base branch",
    "Commit message",
    "PR title",
    "PR body",
];

pub fn draw(
    frame: &mut Frame,
    screen: &mut Screen,
    draft_status: &str,
    context: &str,
    poll_error: &str,
) {
    match screen {
        Screen::Loading => {
            let area = Dialog {
                title: "Loading Git",
                subtitle: "Reading the latest repository state…",
                scope: context,
                actions: "Esc: back · loading continues in the background",
                size: (72, 13),
            }
            .draw(frame);
            frame.render_widget(
                Paragraph::new(format!(
                    "{} Please wait. The interface remains available.",
                    activity(frame)
                )),
                area,
            );
        }
        Screen::Error { message, top } => {
            let area = Dialog {
                title: "Git needs attention",
                subtitle: "This step could not finish. Check the details below.",
                scope: context,
                actions: "↑/↓ PgUp/PgDn: scroll · Esc: Git actions",
                size: (88, 22),
            }
            .draw(frame);
            scroll_text(frame, area, message, top);
        }
        Screen::New(editor) => {
            let area = Dialog { title: "New change", subtitle: "Name the shared branch. Next, choose repositories and files.", scope: context, actions: "Enter: create draft · Esc: back\nBranches are created only when you confirm a commit.", size: (80, 15) }.draw(frame);
            frame.render_widget(
                Paragraph::new("Shared branch name"),
                Rect {
                    height: 1.min(area.height),
                    ..area
                },
            );
            draw_editor(
                frame,
                editor,
                Rect {
                    y: area.y.saturating_add(1),
                    height: area.height.saturating_sub(1),
                    ..area
                },
            );
        }
        Screen::Repos { names, index } => {
            let context = names
                .get(*index)
                .map_or("No repositories available".into(), |r| {
                    format!("Repository: {r} · read only")
                });
            let area = Dialog {
                title: "Inspect files",
                subtitle: "Choose a repository to see its changed files.",
                scope: &context,
                actions: "↑/↓: repository · Enter: inspect · Esc: back",
                size: (76, 22),
            }
            .draw(frame);
            list(
                frame,
                area,
                names.clone(),
                *index,
                "No repositories in this profile variant.",
            );
        }
        Screen::Inspect { repo, files, index } => {
            let area = Dialog {
                title: "Changed files",
                subtitle: "Review working-tree changes. No files will be modified.",
                scope: &format!("Repository: {repo} · {} changed files", files.len()),
                actions: "↑/↓: file · Home/End: first/last · Esc: Git actions",
                size: (100, 30),
            }
            .draw(frame);
            list(
                frame,
                area,
                files
                    .iter()
                    .map(|f| format!("{}\n  {}", f.path, f.note))
                    .collect(),
                *index,
                "Working tree clean. No changed files.",
            );
        }
        Screen::Groups {
            action,
            groups,
            index,
        } => {
            let context = groups
                .get(*index)
                .map_or("No change selected".into(), |(_, g)| scope(g));
            let area = Dialog {
                title: action_label(action),
                subtitle: "Choose a change to continue.",
                scope: &context,
                actions: "↑/↓: change · Enter: choose · Esc: Git actions",
                size: (92, 26),
            }
            .draw(frame);
            list(
                frame,
                area,
                groups
                    .iter()
                    .map(|(_, g)| format!("{} · {}\n  {}", g.branch, g.phase, scope(g)))
                    .collect(),
                *index,
                "No changes yet. Open New change from Git actions.",
            );
        }
        Screen::Review {
            group, action, top, ..
        } => {
            let actions = if action == "show" {
                "↑/↓ PgUp/PgDn: scroll · Esc: Git actions\nProgress refreshes automatically."
            } else {
                "↑/↓ PgUp/PgDn: scroll · Enter: continue · Esc: back\nYou will confirm before anything changes."
            };
            let area = Dialog {
                title: &format!("Review · {}", action_label(action)),
                subtitle: if poll_error.is_empty() {
                    consequence(action)
                } else {
                    poll_error
                },
                scope: &scope(group),
                actions,
                size: (104, 34),
            }
            .draw(frame);
            scroll_text(frame, area, &summary(group), top);
        }
        Screen::Confirm {
            group, action, top, ..
        } => {
            let area = Dialog { title: &format!("Confirm · {}", action_label(action)), subtitle: consequence(action), scope: &scope(group), actions: "Ctrl+Y: confirm · Esc: return to review\n↑/↓ PgUp/PgDn: scroll destinations", size: (88, 24) }.draw(frame);
            let mut lines = vec![
                format!("This affects {} repositories:", group.repos.len()),
                String::new(),
            ];
            for repo in &group.repos {
                lines.push(format!("{} · {} files", repo.repo, repo.files.len()));
                lines.push(format!("  {} → {}", repo.source_branch, repo.branch));
                if action != "commit" {
                    lines.push(format!(
                        "  {} ({}) · base {}",
                        repo.origin, repo.remote, repo.base
                    ));
                }
            }
            lines.push(String::new());
            lines.push("Each repository completes independently. Successful work is kept if another repository fails.".into());
            scroll_text(frame, area, &lines.join("\n"), top);
        }
        Screen::Edit(form) => draw_form(frame, form, draft_status),
    }
}
fn draw_form(frame: &mut Frame, form: &mut Form, draft_status: &str) {
    let repo = &form.data.group.repos[form.repo];
    let context = format!(
        "Editing: {} ({}/{}) · {}\n{}",
        repo.repo,
        form.repo + 1,
        form.data.group.repos.len(),
        if form.included[form.repo] {
            "included"
        } else {
            "excluded"
        },
        form_scope(form)
    );
    if let Some(editor) = &mut form.field {
        let multiline = form.row == 4 || form.row == 6;
        let subtitle = match form.row {
            1 => "Branch to create when this repository is committed.",
            2 => "Remote that receives this repository's commits.",
            3 => "Base branch for this repository's pull request.",
            4 => "Explain what changed and why in this repository.",
            5 => "A short title for this repository's pull request.",
            _ => "Describe the changes and testing for reviewers.",
        };
        let area = Dialog { title: LABELS[form.row], subtitle, scope: &context, actions: if multiline { "Arrows: move · Enter: new line · Esc / Ctrl+S: done\nEdits are saved automatically to the draft." } else { "Arrows: move · Enter / Esc / Ctrl+S: done\nEdits are saved automatically to the draft." }, size: if multiline { (100, 30) } else { (84, 15) } }.draw(frame);
        draw_editor(frame, editor, area);
        return;
    }
    let subtitle = format!(
        "{}Choose files and author messages. Draft: {draft_status}.",
        form.notice
    );
    let area = Dialog { title: "Edit change", subtitle: &subtitle, scope: &context, actions: "Tab/Shift+Tab: repo · ↑/↓ Enter: edit or toggle\nCtrl+S: save for review · Esc: Git actions", size: (104, 34) }.draw(frame);
    let mut items = vec![format!(
        "[{}] Include {}",
        if form.included[form.repo] { "x" } else { " " },
        repo.repo
    )];
    items.extend(
        [
            &repo.branch,
            &repo.remote,
            &repo.base,
            &repo.message,
            &repo.title,
            &repo.body,
        ]
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(
                "{}: {}",
                LABELS[i + 1],
                if v.is_empty() {
                    "(empty)".into()
                } else {
                    v.replace('\n', " ↵ ")
                }
            )
        }),
    );
    items.extend(form.data.files[form.repo].iter().map(|f| {
        format!(
            "[{}] {}\n  {}",
            if repo.files.contains(&f.path) {
                "x"
            } else if f.selectable {
                " "
            } else {
                "−"
            },
            f.path,
            f.note
        )
    }));
    list(frame, area, items, form.row, "No files available.");
}
fn list(frame: &mut Frame, area: Rect, items: Vec<String>, index: usize, empty: &str) {
    if items.is_empty() {
        frame.render_widget(Paragraph::new(empty).wrap(Wrap { trim: false }), area);
        return;
    }
    let mut selected = ListState::default().with_selected(Some(index.min(items.len() - 1)));
    let items = items
        .into_iter()
        .map(|s| {
            let mut editor = Editor::new(crate::safe_text(&s));
            editor.width = area.width.saturating_sub(2).max(1) as usize;
            ListItem::new(
                editor
                    .rows()
                    .iter()
                    .map(|r| Line::from(editor.text[r.start..r.end].to_owned()))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    frame.render_stateful_widget(
        List::new(items)
            .highlight_symbol("› ")
            .highlight_style(chrome::tint(chrome::ACCENT).add_modifier(Modifier::REVERSED)),
        area,
        &mut selected,
    );
}
fn draw_editor(frame: &mut Frame, editor: &mut Editor, area: Rect) {
    editor.width = area.width.saturating_sub(1).max(2) as usize;
    let rows = editor.rows();
    let (row, col) = editor.position(&rows);
    let top = row.saturating_sub(area.height.saturating_sub(1) as usize);
    let lines = rows
        .iter()
        .skip(top)
        .take(area.height as usize)
        .map(|r| crate::safe_text(&editor.text[r.start..r.end]))
        .collect::<Vec<_>>()
        .join("\n");
    frame.render_widget(Paragraph::new(lines), area);
    if area.width > 0 && area.height > 0 {
        frame.set_cursor_position((
            area.x + (col as u16).min(area.width - 1),
            area.y + (row - top) as u16,
        ));
    }
}
pub fn draw_result(frame: &mut Frame, s: &mut State) {
    let title = if s.git_error || s.git_phase.ends_with("needs attention") {
        "Git needs attention".into()
    } else if s.git_action == "save" && !s.busy() {
        "Change saved".into()
    } else if s.git_phase.ends_with("completed") {
        format!("{} complete", action_label(&s.git_action))
    } else {
        format!("{} · progress", action_label(&s.git_action))
    };
    let subtitle = if !s.git_poll_error.is_empty() {
        s.git_poll_error.clone()
    } else if s.busy() {
        "Submitting the request. Please wait…".into()
    } else if s.git_phase.ends_with("running") {
        format!(
            "{} Work is running. Repository outcomes refresh automatically.",
            activity(frame)
        )
    } else if s.git_action == "save" && !s.git_error {
        "Files validated. Choose Commit from Git actions when ready.".into()
    } else {
        "Live repository status. Closing this view does not stop work.".into()
    };
    let area = Dialog {
        title: &title,
        subtitle: &subtitle,
        scope: &s.git_scope,
        actions: if s.git_editable { "↑/↓ PgUp/PgDn: scroll · Home/End: start/live\nE: edit change · Esc: Git actions" } else { "↑/↓ PgUp/PgDn: scroll · Home/End: start/live\nEsc: Git actions · finished work is retained" },
        size: (104, 32),
    }
    .draw(frame);
    let mut top = if s.git_output.follow {
        u16::MAX
    } else {
        s.git_output.top.min(u16::MAX as usize) as u16
    };
    scroll_text(frame, area, &s.git_result_text, &mut top);
    s.git_output.top = top as usize;
}
fn scroll_text(frame: &mut Frame, area: Rect, text: &str, top: &mut u16) {
    let mut editor = Editor::new(crate::safe_text(text));
    editor.width = area.width.max(2) as usize;
    let rows = editor.rows();
    *top = (*top as usize).min(rows.len().saturating_sub(area.height as usize)) as u16;
    let lines = rows
        .iter()
        .skip(*top as usize)
        .take(area.height as usize)
        .map(|r| {
            let text = &editor.text[r.start..r.end];
            let color = if text.starts_with("ERROR") || text.contains("Needs attention") {
                chrome::RED
            } else if text.starts_with("REPOSITORY") || text.starts_with("CHANGE") {
                chrome::ACCENT
            } else {
                ratatui::style::Color::Reset
            };
            Line::styled(text.to_owned(), chrome::tint(color))
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), area);
}

fn activity(frame: &Frame) -> &'static str {
    ["◐", "◓", "◑", "◒"][(frame.count() / 4) % 4]
}
