//! CLI observation never owns supervisor lifetime.
use lcd_app::{Application, ApplicationError, Command, Progress, Response};
use std::{
    io::{self, IsTerminal, Write},
    sync::mpsc,
    thread,
    time::Duration,
};
pub fn execute(
    app: &Application,
    command: Command,
    id: Option<&str>,
) -> Result<Response, ApplicationError> {
    let terminal = io::stderr().is_terminal() && io::stdout().is_terminal();
    let color = std::env::var_os("NO_COLOR").is_none();
    thread::scope(|scope| {
        let (events_tx, events_rx) = mpsc::sync_channel(64);
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        scope.spawn(move || {
            let report = |event| {
                let _ = events_tx.send(event);
            };
            let result = if let Some(id) = id {
                app.execute_request(id, command, report)
            } else {
                app.execute(command, report)
            };
            let _ = done_tx.send(result);
        });
        loop {
            for event in events_rx.try_iter() {
                match event {
                    Progress::Message { text, .. } => {
                        if terminal {
                            eprint!("\r\x1b[2K");
                        }
                        println!("{}", crate::safe_text(&text));
                    }
                    Progress::Started { operation } if terminal => {
                        line(&format!("Operation #{operation} …"), color)
                    }
                    _ => {}
                }
            }
            match done_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(result) => {
                    for event in events_rx.try_iter() {
                        if let Progress::Message { text, .. } = event {
                            println!("{}", crate::safe_text(&text));
                        }
                    }
                    if terminal {
                        eprint!("\r\x1b[2K");
                        let _ = io::stderr().flush();
                    }
                    return result;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if terminal && let Ok(view) = app.context().engine().view() {
                        line(&view.phase, color);
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("command worker lost without a result")
                }
            }
        }
    })
}
fn line(text: &str, color: bool) {
    let text = crate::safe_text(text).replace('\n', " ");
    let text: String = text.chars().take(100).collect();
    if color {
        eprint!("\r\x1b[2K\x1b[36m{text}\x1b[0m");
    } else {
        eprint!("\r\x1b[2K{text}");
    }
    let _ = io::stderr().flush();
}

/// Inline per-repository authoring; every completed line is retained on disk.
pub fn edit_git(app: &Application, id: &str) -> anyhow::Result<Command> {
    use anyhow::ensure;
    ensure!(
        io::stdin().is_terminal(),
        "git edit needs a terminal; scripts use git save GROUP with a TOML document argument"
    );
    let mut group: lcd_app::GitGroup = toml::from_str(&app.git_draft(id)?)?;
    fn line(prompt: &str) -> anyhow::Result<String> {
        print!("{prompt}");
        io::stdout().flush()?;
        let mut line = String::new();
        anyhow::ensure!(
            io::stdin().read_line(&mut line)? != 0,
            "editor detached; draft retained"
        );
        Ok(line.trim_end_matches(['\r', '\n']).into())
    }
    for index in 0..group.repos.len() {
        println!("Repository {}", group.repos[index].repo);
        println!(
            "{}",
            app.execute(
                Command::Git {
                    action: "inspect".into(),
                    group: group.repos[index].repo.clone(),
                    input: String::new()
                },
                |_| {}
            )?
            .text
        );
        for field in ["branch", "base", "files", "message", "title", "body"] {
            println!(
                "{field}: enter replacement; an empty line keeps the current value. Use TOML save for filenames containing newlines."
            );
            let value = line("> ")?;
            if value.is_empty() {
                continue;
            }
            match field {
                "branch" => group.repos[index].branch = value,
                "base" => group.repos[index].base = value,
                "files" => group.repos[index].files = value.split(',').map(str::to_owned).collect(),
                "title" => group.repos[index].title = value,
                "message" | "body" => {
                    let target = if field == "body" {
                        &mut group.repos[index].body
                    } else {
                        &mut group.repos[index].message
                    };
                    *target = value;
                    app.save_git_draft(id, &toml::to_string_pretty(&group)?)?;
                    println!("Continue multiline text; a line containing only . ends this field.");
                    loop {
                        let value = line("… ")?;
                        if value == "." {
                            break;
                        }
                        let target = if field == "body" {
                            &mut group.repos[index].body
                        } else {
                            &mut group.repos[index].message
                        };
                        target.push('\n');
                        target.push_str(&value);
                        app.save_git_draft(id, &toml::to_string_pretty(&group)?)?;
                    }
                }
                _ => unreachable!(),
            }
            app.save_git_draft(id, &toml::to_string_pretty(&group)?)?;
        }
    }
    Ok(Command::Git {
        action: "save".into(),
        group: id.into(),
        input: toml::to_string_pretty(&group)?,
    })
}
