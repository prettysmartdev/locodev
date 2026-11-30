mod buffer;
mod chrome;
mod dialogs;
mod drafts;
mod git_menu;
mod input;
mod palette;
#[cfg(test)]
pub(crate) use input::shortcut;
mod git_ui;
mod render;
mod state;
mod text_editor;
use anyhow::{Result, ensure};
use buffer::Buffer;
use crossterm::{
    cursor::Show,
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use lcd_app::{Application, Command, Progress, Response, View};
use ratatui::{Terminal, backend::CrosstermBackend};
use state::{Confirmation, Modal, State};
use std::{
    io::{self, IsTerminal},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            Show,
            DisableMouseCapture,
            LeaveAlternateScreen
        );
    }
}
struct Refresh {
    log_repo: Option<String>,
    app: Application,
    view: View,
    stream: String,
    page: Result<lcd_engine::logs::Page>,
    cursor: i64,
    history: String,
}
enum Finished {
    Git {
        epoch: u64,
        screen: Box<git_ui::Screen>,
    },
    Command {
        id: u64,
        revision: u64,
        result: Box<Result<Response, String>>,
        context: Option<Application>,
        log_repo: Option<Option<String>>,
        git: Option<(String, String)>,
    },
    Variant(Result<Application, String>),
}
pub fn palette_names() -> Vec<&'static str> {
    lcd_app::CATALOGUE
        .iter()
        .map(|c| c.name)
        .chain(["variant"])
        .collect()
}

pub fn run(mut app: Application) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "TUI requires a terminal; use lcd status or lcd plan in scripts"
    );
    let drafts = drafts::Drafts::new();
    let mut deferred = None;
    let mut detaching = false;
    let mut exit_after_down = false;
    enable_raw_mode()?;
    let _restore = Restore;
    execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut s = State::default();
    s.output.append("Ctrl+P opens every command. Ctrl+G git · Ctrl+U start · Ctrl+O URLs · Ctrl+S resize · palette → apply · Ctrl+C: Enter stops services; Ctrl+C again stops and exits. Ctrl+Q confirms detach in two presses.\n");
    let (done_tx, done_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::sync_channel::<String>(64);
    let dropped = Arc::new(AtomicUsize::new(0));
    let (refresh_tx, refresh_rx) = mpsc::sync_channel(1);
    let mut git_progress = git_ui::ProgressView::default();
    let mut pending = false;
    let mut refresh = Instant::now() - Duration::from_secs(1);
    loop {
        git_progress.tick(&mut s, &app);
        for text in progress_rx.try_iter().take(64) {
            s.output.append(&text);
        }
        let lost = dropped.swap(0, Ordering::Relaxed);
        if lost > 0 {
            s.output.append(&format!(
                "[progress gap: {lost} messages dropped; inspect retained logs]\n"
            ));
            s.output.gap = true;
        }
        for done in done_rx.try_iter() {
            match done {
                Finished::Git { epoch, screen } => {
                    s.active.remove(&0);
                    if epoch == s.git_epoch
                        && matches!(&s.modal, Modal::Git(screen) if matches!(**screen, git_ui::Screen::Loading))
                    {
                        s.modal = Modal::Git(screen);
                    }
                }

                Finished::Command {
                    id,
                    revision,
                    result,
                    context,
                    log_repo,
                    git,
                } => {
                    let result = *result;
                    if exit_after_down && s.active.get(&id).is_some_and(|name| name == "down") {
                        exit_after_down = false;
                        if result.is_ok() {
                            detaching = true;
                        } else {
                            s.output.append(
                                "Shutdown failed; staying open so you can inspect and retry.\n",
                            );
                        }
                    }
                    if revision == s.revision
                        && result.is_ok()
                        && let Some(repo) = log_repo
                    {
                        s.log_repo = repo;
                        s.pane = 1;
                    }
                    if revision == s.revision
                        && let Some(next) = context
                    {
                        app = next;
                    }
                    let preview = result.as_ref().ok().and_then(|r| r.preview.clone());
                    if s.active.get(&id).is_some_and(|name| name == "git") {
                        s.git_error = result.is_err();
                        let text = match &result {
                            Ok(response) => {
                                format!("Request accepted\n{}", response.text)
                            }
                            Err(error) => {
                                format!("ERROR\n{error}")
                            }
                        };
                        s.git_result_text = text.clone();
                        s.git_output.replace(&text);
                        s.git_output.top = 0;
                        s.git_output.follow = false;
                    }
                    let prepared = result.is_ok()
                        && git.as_ref().is_some_and(|(action, _)| action == "prepare");
                    s.finish(id, revision, preview);
                    if prepared
                        && matches!(s.modal, Modal::GitResult)
                        && let Some((_, group)) = git
                    {
                        git_ui::edit(&mut s, &app, &done_tx, group);
                    }
                    if revision == s.revision {
                        s.revision += 1;
                    }
                    match result {
                        Ok(response) => s
                            .output
                            .append(&format!("[request {id}] {}\n", response.text)),
                        Err(error) => s.output.append(&format!("[request {id}] {error}\n")),
                    }
                }
                Finished::Variant(result) => {
                    s.active.remove(&0);
                    s.revision += 1;
                    match result {
                        Ok(next) => {
                            app = next;
                            s.preview = None;
                            s.output.append("Variant selected for review; choose preview from the palette before palette → apply.\n");
                        }
                        Err(e) => s.output.append(&format!("{e}\n")),
                    }
                }
            }
            refresh = Instant::now() - Duration::from_secs(1);
        }
        if let Ok((revision, result)) = refresh_rx.try_recv() {
            pending = false;
            if revision == s.revision {
                match result {
                    Ok(Refresh {
                        log_repo,
                        app: next,
                        view,
                        stream,
                        page,
                        cursor,
                        history,
                    }) => {
                        app = next;
                        s.log_repo = log_repo;
                        if s.log_repo.is_none() && s.view.is_none() {
                            s.log_repo = view
                                .repos
                                .iter()
                                .find(|r| r.variant.is_some())
                                .map(|r| r.name.clone());
                        }
                        s.accept_view(view);
                        if s.stream != stream {
                            s.logs = Buffer::following();
                            s.log_cursor = None;
                            s.stream = stream;
                        }
                        match page {
                            Ok(page) => {
                                if page.gap {
                                    s.logs.gap = true;
                                    s.logs.append("[log gap: resumed retained output]\n");
                                }
                                s.log_cursor = Some(page.cursor);
                                s.logs.append(&page.text);
                            }
                            Err(e) => s.logs.replace(&format!("Logs unavailable: {e:#}")),
                        }
                        s.event_cursor = cursor;
                        if !history.is_empty() {
                            s.output.append(&history);
                        }
                    }
                    Err(error) => s.output.append(&format!("Refresh failed: {error}\n")),
                }
            }
        }
        if !pending && refresh.elapsed() >= Duration::from_millis(250) {
            pending = true;
            refresh = Instant::now();
            let next = app.clone();
            let tx = refresh_tx.clone();
            let revision = s.revision;
            let repo = s.log_repo.clone();
            let old_stream = s.stream.clone();
            let log_cursor = s.log_cursor;
            let cursor = s.event_cursor;
            thread::spawn(move || {
                let result = (|| -> Result<Refresh> {
                    let next = next.reconnect().unwrap_or(next);
                    let view = next.view()?;
                    let e = next.context().engine();
                    let repo = if repo
                        .as_ref()
                        .is_some_and(|r| !e.profile.repos.contains_key(r))
                    {
                        view.repos
                            .iter()
                            .find(|r| r.variant.is_some())
                            .map(|r| r.name.clone())
                    } else {
                        repo
                    };
                    let path = repo.as_ref().map_or_else(|| e.log(), |r| e.repo_log(r));
                    let stream = format!("{}:{}:{repo:?}", view.environment, view.generation);
                    let page = Application::terminal_log_page(
                        &path,
                        if stream == old_stream {
                            log_cursor
                        } else {
                            None
                        },
                    );
                    let (cursor, history) = match next.replay(cursor, 128) {
                        Ok(lcd_app::Replay::Events { cursor, events }) => (
                            cursor,
                            events
                                .iter()
                                .map(|e| {
                                    format!(
                                        "[event {}] {:?} {} {}\n",
                                        e.sequence,
                                        e.kind,
                                        e.repo.as_deref().unwrap_or(""),
                                        e.state.as_deref().unwrap_or("")
                                    )
                                })
                                .collect(),
                        ),
                        Ok(lcd_app::Replay::Resync(snapshot)) => (
                            snapshot.cursor,
                            format!(
                                "[history gap: resynchronized snapshot; {} retained operations]\n",
                                snapshot.operations.len()
                            ),
                        ),
                        Err(error) => (cursor, format!("History unavailable: {error}\n")),
                    };
                    Ok(Refresh {
                        log_repo: repo,
                        app: next,
                        view,
                        stream,
                        page,
                        cursor,
                        history,
                    })
                })()
                .map_err(|e| format!("{e:#}"));
                let _ = tx.send((revision, result));
            });
        }
        if detaching && drafts.idle() {
            if let Some(error) = drafts.error() {
                s.output.append(&error);
                detaching = false;
            } else {
                break;
            }
        }
        s.draft_status = drafts.error().unwrap_or_else(|| {
            if drafts.idle() {
                "saved".into()
            } else {
                "saving".into()
            }
        });
        terminal.draw(|f| render::draw(f, &mut s))?;
        let action = if deferred.is_some() && drafts.idle() {
            if let Some(error) = drafts.error() {
                s.output.append(&error);
                deferred = None;
                None
            } else {
                deferred.take()
            }
        } else {
            if !event::poll(Duration::from_millis(30))? {
                continue;
            }
            let key = match event::read()? {
                Event::Key(key) => key,
                Event::Mouse(mouse) => {
                    input::mouse(mouse, &mut s);
                    continue;
                }
                _ => continue,
            };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            let action = match input::confirmation_key(key, &mut s) {
                Some(Some(Confirmation::Detach)) => {
                    detaching = true;
                    s.output.append("Saving drafts before detach…\n");
                    continue;
                }
                Some(Some(Confirmation::Up)) => Some(Command::Up),
                Some(Some(Confirmation::Down)) => {
                    deferred = None;
                    Some(Command::Down)
                }
                Some(Some(Confirmation::Shutdown)) => {
                    exit_after_down = true;
                    deferred = None;
                    Some(Command::Down)
                }
                Some(None) => continue,
                None => input::handle(key, &mut s, &app, &done_tx, &drafts),
            };
            if matches!(&action, Some(Command::Git { action, .. }) if action == "save")
                && !drafts.idle()
            {
                deferred = action;
                None
            } else {
                action
            }
        };
        if let Some(command) = action {
            if s.busy() && !matches!(command, Command::Down | Command::Cancel { .. }) {
                s.output
                    .append("Busy; Ctrl+C opens shutdown confirmation, Ctrl+Q confirms detach in two presses.\n");
                continue;
            }
            if matches!(command, Command::Down) && s.active.values().any(|name| name == "down") {
                continue;
            }
            let log_repo = match &command {
                Command::Logs { repo } => Some(repo.clone()),
                _ => None,
            };
            if let Command::Git { action, group, .. } = &command {
                s.git_selected = Some(group.clone());
                s.git_epoch += 1;
                s.git_action = action.clone();
                s.git_phase.clear();
                s.git_editable = matches!(action.as_str(), "save" | "prepare");
                s.git_error = false;
                s.git_poll_error.clear();
                s.git_result_text = format!(
                    "Submitting {}…\nWaiting for application acceptance.",
                    action
                );
                s.git_output.replace(&s.git_result_text);
                s.git_output.top = 0;
                s.git_output.follow = false;
                s.modal = Modal::GitResult;
            }
            let id = s.begin(&command);
            let revision = s.revision;
            let next = app.clone();
            let tx = done_tx.clone();
            let progress = progress_tx.clone();
            let dropped = dropped.clone();
            s.output
                .append(&format!("[request {id}] {} started\n", command.name()));
            thread::spawn(move || {
                let git = match &command {
                    Command::Git { action, group, .. } => Some((action.clone(), group.clone())),
                    _ => None,
                };
                let result = next
                    .execute(command, |event| {
                        let text = match event {
                            Progress::Started { operation } => {
                                format!("[request {id}] operation #{operation}\n")
                            }
                            Progress::Message { operation, text } => {
                                format!("[operation #{operation}] {text}\n")
                            }
                            Progress::Finished { operation, outcome } => {
                                format!("[operation #{operation}] {outcome:?}\n")
                            }
                        };
                        if progress.try_send(text).is_err() {
                            dropped.fetch_add(1, Ordering::Relaxed);
                        }
                    })
                    .map(|mut response| {
                        if let Some((action, id)) = &git {
                            response.text = match next.git_group(id) {
                                Ok(group) => git_ui::status(&group),
                                Err(_) => {
                                    format!("{action} accepted. Waiting for repository status…")
                                }
                            };
                        }
                        response
                    })
                    .map_err(|e| e.to_string());
                let context = result
                    .as_ref()
                    .ok()
                    .and_then(|r| r.environment.as_ref())
                    .and_then(|key| next.reconnect_environment(key).ok());
                let _ = tx.send(Finished::Command {
                    git,
                    context,
                    log_repo,
                    id,
                    revision,
                    result: Box::new(result),
                });
            });
        }
    }
    Ok(())
}
