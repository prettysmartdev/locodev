use crate::{Args, child_command, safe_text};
use anyhow::{Result, ensure};
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use lcd_engine::Engine;
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Layout},
    style::{Color, Style},
    widgets::{Block, Borders, Paragraph, Tabs, Wrap},
};
use std::{
    io::{self, IsTerminal, Read, Seek, SeekFrom},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}
pub fn run(engine: Engine, args: Args) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "TUI requires a terminal; use lcd status or lcd plan in scripts"
    );
    enable_raw_mode()?;
    let _restore = Restore;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let steps = lcd_plan::plan(&engine.profile, &engine.variant)?;
    let titles: Vec<_> = steps.iter().map(|s| s.repo.clone()).collect();
    let mut selected = 0;
    let mut selected_url = 0;
    let (tx, rx) = mpsc::channel();
    let mut busy = false;
    let mut status = String::from("Loading status …");
    let mut outcome =
        String::from("Ready. Ctrl+U starts services; Ctrl+B open URL · ↑/↓ URL · Ctrl+Q detaches.");
    let mut refresh = Instant::now() - Duration::from_secs(2);
    let mut status_pending = false;
    let (status_tx, status_rx) = mpsc::channel();
    loop {
        if let Ok(result) = rx.try_recv() {
            outcome = result;
            busy = false;
        }
        if let Ok(result) = status_rx.try_recv() {
            status = result;
            status_pending = false;
        }
        if refresh.elapsed() >= Duration::from_secs(1) && !status_pending {
            let args = args.clone();
            let tx = status_tx.clone();
            status_pending = true;
            thread::spawn(move || {
                let result = child_command(&args).and_then(|mut c| Ok(c.arg("status").output()?));
                let text = match result {
                    Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
                    Err(e) => e.to_string(),
                };
                let _ = tx.send(text);
            });
            refresh = Instant::now();
        }
        let step = &steps[selected];
        let repo = &engine.profile.repos[&step.repo];
        let urls: Vec<_> = lcd_profile::urls(repo, &step.variant).into_iter().collect();
        if selected_url >= urls.len() {
            selected_url = 0;
        }
        let url_text = urls
            .iter()
            .enumerate()
            .map(|(i, (n, u))| format!("{} {n}: {u}", if i == selected_url { ">" } else { " " }))
            .collect::<Vec<_>>()
            .join("\n");
        let details = format!(
            "{}\nVariant: {} · Reload: {:?}\nCommand: {:?}\nDependencies: {:?} · Present: {:?}\nBuild: {:?}\n{}",
            engine.root.join(&repo.path).display(),
            step.variant,
            repo.variants[&step.variant].reload,
            repo.variants[&step.variant].command.argv,
            repo.variants[&step.variant].dependencies,
            repo.variants[&step.variant].requires_present,
            repo.variants[&step.variant]
                .build
                .iter()
                .map(|c| &c.argv)
                .collect::<Vec<_>>(),
            outcome
        );
        let details = format!("{details}\n{url_text}");
        let logs = tail(&engine.repo_log(&step.repo))
            .unwrap_or_else(|_| "No logs yet. Ctrl+U to start.".into());
        terminal.draw(|frame| {
            let areas=Layout::vertical([Constraint::Length(3),Constraint::Length(5),Constraint::Length(11),Constraint::Min(3),Constraint::Length(3)]).split(frame.area());
            frame.render_widget(Tabs::new(titles.clone()).select(selected).highlight_style(Style::default().fg(Color::Cyan)).block(Block::bordered().title(format!("lcd · {} / {}",engine.profile.name,engine.variant))),areas[0]);
            frame.render_widget(Paragraph::new(safe_text(&status)).block(Block::bordered().title("Environment")),areas[1]);
            frame.render_widget(Paragraph::new(safe_text(&details)).wrap(Wrap{trim:false}).block(Block::bordered().title(if busy {"Working …"} else {"Repository"})),areas[2]);
            let log_lines:Vec<_>=logs.lines().collect();
            let keep=areas[3].height.saturating_sub(2) as usize;
            let visible=log_lines[log_lines.len().saturating_sub(keep)..].join("\n");
            frame.render_widget(Paragraph::new(visible).block(Block::bordered().title("Live logs · attached")),areas[3]);
            frame.render_widget(Paragraph::new("←/→ repo · Ctrl+U up · Ctrl+D down · Ctrl+P pull · Ctrl+T test · Ctrl+O doctor · Ctrl+S probe · Ctrl+V validate · Ctrl+B open URL · ↑/↓ URL · Ctrl+Q detach").wrap(Wrap{trim:true}).block(Block::default().borders(Borders::TOP)),areas[4]);
        })?;
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                let action = match key.code {
                    KeyCode::Char('q') | KeyCode::Char('c') => break,
                    KeyCode::Char('b') => {
                        if let Some((_, url)) = urls.get(selected_url) {
                            let url = url.clone();
                            let tx = tx.clone();
                            if !busy {
                                busy = true;
                                thread::spawn(move || {
                                    let result = crate::open_url(&url);
                                    let _ = tx.send(match result {
                                        Ok(()) => format!("Opened {url}"),
                                        Err(e) => format!("{e:#}"),
                                    });
                                });
                            }
                        }
                        None
                    }
                    KeyCode::Char('v') => Some("validate"),
                    KeyCode::Char('u') => Some("up"),
                    KeyCode::Char('d') => Some("down"),
                    KeyCode::Char('p') => Some("pull"),
                    KeyCode::Char('t') => Some("test"),
                    KeyCode::Char('o') => Some("doctor"),
                    KeyCode::Char('s') => Some("probe"),
                    _ => None,
                };
                if let Some(action) = action
                    && !busy
                {
                    busy = true;
                    outcome = format!("{action} running …");
                    let args = args.clone();
                    let tx = tx.clone();
                    thread::spawn(move || {
                        let result =
                            child_command(&args).and_then(|mut c| Ok(c.arg(action).output()?));
                        let text = match result {
                            Ok(o) => format!(
                                "{action}: {}\n{}{}",
                                o.status,
                                String::from_utf8_lossy(&o.stdout),
                                String::from_utf8_lossy(&o.stderr)
                            ),
                            Err(e) => format!("{action}: {e:#}"),
                        };
                        let _ = tx.send(text);
                    });
                }
            } else {
                match key.code {
                    KeyCode::Down if !urls.is_empty() => {
                        selected_url = (selected_url + 1) % urls.len()
                    }
                    KeyCode::Up if !urls.is_empty() => {
                        selected_url = (selected_url + urls.len() - 1) % urls.len()
                    }
                    KeyCode::Right | KeyCode::Tab => selected = (selected + 1) % steps.len(),
                    KeyCode::Left | KeyCode::BackTab => {
                        selected = (selected + steps.len() - 1) % steps.len()
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}
fn tail(path: &std::path::Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(32 * 1024)))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(safe_text(&String::from_utf8_lossy(&bytes)))
}
