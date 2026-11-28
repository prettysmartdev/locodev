//! Control remains independent of the lifecycle worker and its finite-command budgets.
use super::*;
impl Runtime {
    pub(crate) fn control(&self, cancelled: Arc<AtomicBool>) -> Result<()> {
        let lock = self.lock()?;
        self.check_paths()?;
        let mut leases = self.leases(true)?;
        let prepared = (|| -> Result<_> {
            self.save_generation()?;
            let _ = fs::remove_file(self.socket());
            let listener = UnixListener::bind(self.socket())?;
            listener.set_nonblocking(true)?;
            Ok(listener)
        })();
        let listener = match prepared {
            Ok(listener) => listener,
            Err(error) => {
                leases.release()?;
                return Err(error);
            }
        };
        let socket = SocketGuard(self.socket());
        self.active_operation
            .store(self.operation.unwrap_or(0), Ordering::Relaxed);
        let capture_error = Arc::new(Mutex::new(None));
        let phase = Mutex::new("desired".to_string());
        let mut downs = Vec::new();
        let result = thread::scope(|scope| {
            let worker = scope.spawn(|| self.work(&cancelled, &phase, &capture_error));
            while !worker.is_finished() {
                if let Ok((mut stream, _)) = listener.accept() {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
                    let mut request = String::new();
                    if (&mut stream).take(128).read_to_string(&mut request).is_ok() {
                        let state = phase.lock().unwrap().clone();
                        let response = match request.as_str() {
                            request if request == "down" || request.starts_with("down ") => {
                                if let Some(generation) = request.strip_prefix("down ")
                                    && generation != self.generation()
                                {
                                    let _ = stream.write_all(b"ERROR: running generation changed; reconnect and preview again\n");
                                    continue;
                                }
                                cancelled.store(true, Ordering::Relaxed);
                                if downs.len() < 64 {
                                    downs.push(stream);
                                } else {
                                    let _ = stream.write_all(b"ERROR: shutdown observer capacity reached; inspect status\n");
                                }
                                continue;
                            }
                            "ready" => state.clone(),
                            "view" => toml::to_string(&self.live_view(
                                state.clone(),
                                capture_error.lock().unwrap().clone().unwrap_or_default(),
                            ))?,
                            "status" => {
                                let mut text = format!(
                                    "Environment {} generation {} variant {} operation {:?}: {state}\n",
                                    self.key,
                                    self.generation(),
                                    self.variant,
                                    self.active_operation.load(Ordering::Relaxed)
                                );
                                if let Some(error) = capture_error.lock().unwrap().as_ref() {
                                    text += &format!("degraded: {error}\n");
                                }
                                for (repo, users) in
                                    presence_requirements(&self.profile, &self.variant)
                                        .unwrap_or_default()
                                {
                                    text += &format!(
                                        "{repo}: present-only, required by {}\n",
                                        users.join(", ")
                                    );
                                }
                                if state == "ready" {
                                    for step in
                                        plan(&self.profile, &self.variant).unwrap_or_default()
                                    {
                                        text += &format!(
                                            "{}:{}  running; readiness {}\n",
                                            step.repo,
                                            step.variant,
                                            if self.profile.repos[&step.repo].variants
                                                [&step.variant]
                                                .ready
                                                .is_some()
                                            {
                                                "startup check passed (historical)"
                                            } else {
                                                "unknown (no readiness check)"
                                            }
                                        );
                                    }
                                }
                                text
                            }
                            _ => "ERROR: unknown supervisor request".into(),
                        };
                        let _ = stream.write_all(response.as_bytes());
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            worker
                .join()
                .unwrap_or_else(|_| Err(OwnershipLost::error("lifecycle worker panicked")))
        });
        // An unexpected service exit can have escaped descendants. Retain fences on failure.
        if result.is_err() && self.active_operation.load(Ordering::Relaxed) > 0 {
            let _ = Store::open(&self.home.join("data/db.sqlite")).and_then(|mut db| {
                db.finish(
                    &self.key,
                    self.active_operation.load(Ordering::Relaxed),
                    lcd_store::Outcome::Failed,
                )
            });
        }
        let clean = result
            .as_ref()
            .err()
            .is_none_or(|e| !e.is::<OwnershipLost>());
        let released = if clean { leases.release() } else { Ok(()) };
        let recorded = self.record(
            "*",
            if clean {
                "stopped"
            } else {
                "unknown; inspect ownership journal before manual recovery"
            },
        );
        drop(socket);
        drop(listener);
        drop(leases);
        drop(lock);
        for mut stream in downs {
            let response = match (&released, &recorded) {
                (Ok(()), Ok(())) if clean => "Environment stopped\n".to_string(),
                _ => format!(
                    "ERROR: owned services stopped but cleanup persistence failed; retry after repairing storage: {released:?} {recorded:?}\n"
                ),
            };
            let _ = stream.write_all(response.as_bytes());
        }
        released?;
        if cancelled.load(Ordering::Relaxed) && clean {
            return Ok(());
        }
        recorded?;
        result
    }
}
