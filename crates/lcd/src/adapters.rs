//! Binary protocol wiring; policy remains in lcd-app, process mechanics in lcd-engine.
use anyhow::Result;
use lcd_app::{EnvironmentContext, ProcessAdapter};
pub struct Processes;
impl ProcessAdapter for Processes {
    fn launch_task(
        &self,
        context: &EnvironmentContext,
        action: &str,
        id: i64,
    ) -> Result<Box<dyn lcd_app::GitWorkerHandle>> {
        spawn(
            context,
            vec!["task-worker".into(), action.into(), id.to_string().into()],
            Some(id),
        )
    }
    fn launch_git(
        &self,
        context: &EnvironmentContext,
        group: &str,
        phase: &str,
        revision: i64,
    ) -> Result<Box<dyn lcd_app::GitWorkerHandle>> {
        spawn(
            context,
            vec![
                "git-worker".into(),
                group.into(),
                phase.into(),
                revision.to_string().into(),
            ],
            context.engine().operation,
        )
    }

    fn launch(&self, context: &EnvironmentContext) -> Result<()> {
        self.launch_operation(context, None)
    }
    fn launch_operation(&self, context: &EnvironmentContext, operation: Option<i64>) -> Result<()> {
        anyhow::ensure!(
            context.engine().request("status").is_err(),
            "environment already running; use down before up"
        );
        context.engine().check_paths()?;
        let mut child = spawn(context, vec!["supervise".into()], operation)?;
        lcd_app::await_start(context, child.as_mut())
    }
}
struct GitWorker(lcd_engine::detached::DetachedChild);
impl lcd_app::GitWorkerHandle for GitWorker {
    fn exited(&mut self) -> Result<Option<String>> {
        self.0.exited()
    }
}

fn spawn(
    context: &EnvironmentContext,
    tail: Vec<std::ffi::OsString>,
    operation: Option<i64>,
) -> Result<Box<dyn lcd_app::GitWorkerHandle>> {
    let e = context.engine();
    let mut args = vec![
        "--home".into(),
        e.home.as_os_str().to_owned(),
        "--profile".into(),
        context.generation().profile.clone().into(),
        "--variant".into(),
        e.variant.clone().into(),
        "--snapshot-root".into(),
        e.root.as_os_str().to_owned(),
    ];
    if let Some(id) = operation {
        args.extend(["--operation-id".into(), id.to_string().into()]);
    }
    args.extend(tail);
    Ok(Box::new(GitWorker(lcd_engine::detached::spawn(
        &std::env::current_exe()?,
        &args,
        context.source().as_bytes(),
        &e.home
            .join(format!("data/worker-{}.log", operation.unwrap_or(0))),
    )?)))
}
