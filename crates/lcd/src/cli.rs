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
