//! Durable finite-operation ownership, independent of the observing frontend.
use crate::*;
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
pub(crate) fn worker_outcome<T>(result: &Result<T>) -> Outcome {
    match result {
        Ok(_) => Outcome::Completed,
        Err(error) if error.is::<lcd_engine::ownership::OwnershipLost>() => Outcome::Uncertain,
        Err(_) => Outcome::Failed,
    }
}
impl Application {
    fn task_socket(&self, id: i64) -> PathBuf {
        self.context
            .engine()
            .home
            .join("data")
            .join(format!("op-{id}.sock"))
    }
    pub fn owned_task<T: Send>(
        &self,
        id: i64,
        work: impl FnOnce() -> Result<T> + Send,
    ) -> Result<T> {
        ensure!(id > 0, "missing durable operation identity");
        let snapshot = self.snapshot()?;
        let operation = snapshot
            .operations
            .iter()
            .find(|o| o.id == id)
            .context("unknown worker operation")?;
        ensure!(
            operation.generation == self.context.generation().id
                && operation.outcome == Outcome::Uncertain,
            "worker operation generation changed or already terminal"
        );
        self.context.engine().save_generation()?;
        let path = self.task_socket(id);
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        struct Socket(PathBuf);
        impl Drop for Socket {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _socket = Socket(path);
        let cancel = Arc::new(AtomicBool::new(false));
        thread::scope(|scope| {
            let token = cancel.clone();
            let worker = scope.spawn(move || lcd_engine::cancellation::scope(token, work));
            let mut waiting = Vec::new();
            while !worker.is_finished() {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream.set_read_timeout(Some(Duration::from_millis(100)))?;
                    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
                    let mut request = String::new();
                    if (&mut stream).take(64).read_to_string(&mut request).is_ok()
                        && request == "cancel"
                    {
                        cancel.store(true, Ordering::Relaxed);
                        if waiting.len() < 64 {
                            waiting.push(stream);
                        } else {
                            let _ = stream.write_all(
                                b"ERROR: cancellation observer capacity reached; inspect status\n",
                            );
                        }
                    }
                }
                thread::sleep(Duration::from_millis(10));
            }
            let result = worker.join().unwrap_or_else(|_| {
                Err(lcd_engine::ownership::OwnershipLost::error(
                    "worker panicked; operation uncertain",
                ))
            });
            for mut stream in waiting {
                let response = if result
                    .as_ref()
                    .err()
                    .is_some_and(|e| e.is::<lcd_engine::ownership::OwnershipLost>())
                {
                    "ERROR: ownership uncertain after cancellation; inspect surviving children and leases manually\n"
                } else {
                    "Operation worker stopped; inspect durable outcome before retry\n"
                };
                let _ = stream.write_all(response.as_bytes());
            }
            result
        })
    }
    pub fn task_worker(&self, action: &str, id: i64) -> Result<()> {
        ensure!(
            ["pull", "test", "doctor", "probe"].contains(&action),
            "unknown finite action"
        );
        let e = self.context.engine();
        let result = self.owned_task(id, || {
            e.action(action, |text| {
                let _ = e.record("*", &format!("operation {id}: {text}"));
            })
        });
        if let Err(error) = &result {
            e.record("*", &format!("operation {id}: {error:#}"))?;
        }
        let outcome = worker_outcome(&result);
        Store::open(&e.home.join("data/db.sqlite"))?.finish(&e.key, id, outcome)?;
        result
    }
    pub(crate) fn execute_task(
        &self,
        action: &str,
        id: i64,
        mut progress: impl FnMut(String),
    ) -> Result<String> {
        let mut child = self.process.launch_task(&self.context, action, id)?;
        // The frontend only observes. Losing it neither releases worker leases nor cancels work.
        let mut cursor = 0;
        loop {
            let state = self.snapshot()?;
            for observation in state.observations.iter().rev() {
                if observation.sequence > cursor
                    && observation.state.starts_with(&format!("operation {id}:"))
                {
                    progress(observation.state.clone());
                }
            }
            cursor = state.observations.first().map_or(cursor, |o| o.sequence);
            let op = state
                .operations
                .iter()
                .find(|o| o.id == id)
                .context("operation disappeared")?;
            if op.outcome != Outcome::Uncertain {
                ensure!(
                    op.outcome == Outcome::Completed,
                    "{action} operation #{id} failed; inspect status/history before retry"
                );
                return Ok(format!("{action} complete (operation #{id})\n"));
            }
            if let Some(status) = child.exited()? {
                anyhow::bail!(
                    "operation #{id} worker exited ({status}); outcome uncertain; inspect history before retry"
                );
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    pub(crate) fn cancel_operation(&self, id: i64) -> Result<String> {
        let snapshot = self.snapshot()?;
        let operation = snapshot
            .operations
            .iter()
            .find(|o| o.id == id)
            .context("operation does not belong to this environment")?;
        if operation.outcome != Outcome::Uncertain {
            return Ok(format!("Operation #{id} already {:?}\n", operation.outcome));
        }
        if operation.command == "up" || operation.command == "reload" {
            return self.context.engine().down();
        }
        let mut stream = UnixStream::connect(self.task_socket(id)).context(
            "worker unavailable or not yet accepted; inspect status and retry cancellation",
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.write_all(b"cancel")?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        ensure!(
            !response.is_empty(),
            "cancellation outcome uncertain; inspect status"
        );
        ensure!(!response.starts_with("ERROR:"), "{response}");
        Ok(response)
    }
}
