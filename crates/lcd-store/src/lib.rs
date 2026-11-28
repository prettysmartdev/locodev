//! Transactional history. Historical observations never establish live ownership.
pub mod evidence;
pub mod groups;
use rusqlite::{Connection, Error, ErrorCode, OptionalExtension, Transaction, params};
use std::{fmt, path::Path, time::Duration};

pub const RETAIN: i64 = 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    RequestConflict,
    Busy,
    Full,
    Corrupt,
    Migration,
    Unavailable,
}
#[derive(Debug)]
pub struct StoreError {
    pub kind: Failure,
    detail: String,
}
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.kind == Failure::RequestConflict {
            return write!(
                f,
                "request conflict: {}; inspect the existing operation before using a fresh request ID",
                self.detail
            );
        }
        write!(
            f,
            "state store {:?}: {}; preserve db.sqlite and restore access/free space or restore a backup before retrying",
            self.kind, self.detail
        )
    }
}
impl std::error::Error for StoreError {}
impl From<Error> for StoreError {
    fn from(e: Error) -> Self {
        let kind = match e.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Failure::Busy,
            Some(ErrorCode::DiskFull) => Failure::Full,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Failure::Corrupt,
            _ => Failure::Unavailable,
        };
        Self {
            kind,
            detail: e.to_string(),
        }
    }
}
pub type Result<T> = std::result::Result<T, StoreError>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Failed,
    Uncertain,
}
impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            _ => Self::Uncertain,
        }
    }
}
#[derive(Debug, Clone)]
pub struct Generation {
    pub id: String,
    pub environment: String,
    pub profile: String,
    pub root: String,
    pub variant: String,
    pub configuration: String,
}
#[derive(Debug, Clone)]
pub struct Operation {
    pub id: i64,
    pub generation: String,
    pub command: String,
    pub outcome: Outcome,
}
#[derive(Debug, Clone)]
pub struct Observation {
    pub sequence: i64,
    pub repo: String,
    pub state: String,
    pub created_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Intent,
    Outcome(Outcome),
    Observation,
    LegacyObservation,
}
impl EventKind {
    fn parse(value: &str) -> Self {
        match value {
            "intent" => Self::Intent,
            "observation" => Self::Observation,
            "legacy observation" => Self::LegacyObservation,
            other => Self::Outcome(Outcome::parse(other)),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Event {
    pub sequence: i64,
    pub operation: Option<i64>,
    pub kind: EventKind,
    pub repo: Option<String>,
    pub state: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesiredState {
    Running { generation: String },
    Stopped { generation: String },
}
#[derive(Debug)]
pub struct Snapshot {
    pub desired: Option<DesiredState>,
    pub cursor: i64,
    pub generations: Vec<Generation>,
    pub operations: Vec<Operation>,
    pub observations: Vec<Observation>,
    pub evidence: Vec<evidence::Observation>,
}
#[derive(Debug)]
pub enum Replay {
    Events { events: Vec<Event>, cursor: i64 },
    Resync(Snapshot),
}
pub struct Store(Connection);
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(2))?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > 4 {
            return Err(StoreError {
                kind: Failure::Migration,
                detail: format!("unsupported schema {version}; use a compatible lcd version"),
            });
        }
        if version == 0 {
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY, environment TEXT NOT NULL, repo TEXT NOT NULL, state TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
                CREATE TABLE generations (id TEXT PRIMARY KEY, environment TEXT NOT NULL, profile TEXT NOT NULL, root TEXT NOT NULL, variant TEXT NOT NULL, configuration TEXT NOT NULL);
                CREATE TABLE operations (id INTEGER PRIMARY KEY AUTOINCREMENT, environment TEXT NOT NULL, generation TEXT NOT NULL, command TEXT NOT NULL, outcome TEXT NOT NULL);
                CREATE TABLE journal (sequence INTEGER PRIMARY KEY AUTOINCREMENT, environment TEXT NOT NULL, operation INTEGER, kind TEXT NOT NULL, repo TEXT, state TEXT);
                CREATE TABLE desired (environment TEXT PRIMARY KEY, generation TEXT NOT NULL, state TEXT NOT NULL);
                CREATE TABLE floors (environment TEXT PRIMARY KEY, sequence INTEGER NOT NULL);
                INSERT INTO journal(environment,kind,repo,state) SELECT environment,'legacy observation',repo,state FROM events ORDER BY id;
                PRAGMA user_version=1;")?;
            tx.commit()?;
        }
        if version < 2 {
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TABLE requests (environment TEXT NOT NULL, request TEXT NOT NULL, operation INTEGER NOT NULL, PRIMARY KEY(environment,request)); PRAGMA user_version=2;")?;
            tx.commit()?;
        }
        if version < 3 {
            let tx = db.transaction()?;
            // NULL means legacy identity: its arguments were never recorded.
            tx.execute_batch(
                "ALTER TABLE requests ADD COLUMN payload TEXT; PRAGMA user_version=3;",
            )?;
            tx.commit()?;
        }
        if version < 4 {
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TABLE git_groups (environment TEXT NOT NULL, id TEXT NOT NULL, revision INTEGER NOT NULL, document TEXT NOT NULL, editor TEXT, PRIMARY KEY(environment,id)); PRAGMA user_version=4;")?;
            tx.commit()?;
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        Ok(Self(db))
    }
    pub fn begin(&mut self, g: &Generation, command: &str) -> Result<i64> {
        Ok(self.begin_request(g, command, None, "")?.0)
    }
    /// Atomically bind a request ID to its command, generation and versioned payload fingerprint.
    /// Migrated requests with unknown payloads fail closed; never infer their arguments.
    pub fn begin_request(
        &mut self,
        g: &Generation,
        command: &str,
        request: Option<&str>,
        payload: &str,
    ) -> Result<(i64, Option<Outcome>)> {
        self.begin_transition(g, command, request, payload, None)
    }
    pub fn begin_transition(
        &mut self,
        g: &Generation,
        command: &str,
        request: Option<&str>,
        payload: &str,
        desired: Option<DesiredState>,
    ) -> Result<(i64, Option<Outcome>)> {
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(request) = request {
            let previous = tx.query_row("SELECT o.id,o.outcome,o.generation,o.command,r.payload FROM requests r JOIN operations o ON r.operation=o.id WHERE r.environment=?1 AND r.request=?2", params![g.environment,request], |r| Ok((r.get::<_,i64>(0)?, r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?))).optional()?;
            if let Some((id, outcome, generation, action, saved_payload)) = previous {
                if generation != g.id
                    || action != command
                    || saved_payload.as_deref() != Some(payload)
                {
                    return Err(StoreError {
                        kind: Failure::RequestConflict,
                        detail: if saved_payload.is_none() {
                            "legacy request has no recorded payload; retry identity cannot be verified"
                        } else {
                            "request ID already belongs to another command/generation/payload"
                        }.into(),
                    });
                }
                return Ok((id, Some(Outcome::parse(&outcome))));
            }
        }
        // Never silently evict uncertain effects. Refuse new work when reconciliation is needed.
        tx.execute("DELETE FROM operations WHERE environment=?1 AND outcome!='uncertain' AND id NOT IN (SELECT id FROM operations WHERE environment=?1 ORDER BY id DESC LIMIT 1023)", [&g.environment])?;
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM operations WHERE environment=?1",
            [&g.environment],
            |r| r.get(0),
        )?;
        if count >= RETAIN {
            return Err(StoreError {
                kind: Failure::Unavailable,
                detail:
                    "operation capacity reached; reconcile uncertain operations before new work"
                        .into(),
            });
        }
        tx.execute(
            "INSERT OR IGNORE INTO generations VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                g.id,
                g.environment,
                g.profile,
                g.root,
                g.variant,
                g.configuration
            ],
        )?;
        // Intent without a terminal observation is uncertain, including after a crash.
        tx.execute("INSERT INTO operations(environment,generation,command,outcome) VALUES (?1,?2,?3,'uncertain')", params![g.environment,g.id,command])?;
        let id = tx.last_insert_rowid();
        if let Some(request) = request {
            tx.execute(
                "INSERT INTO requests(environment,request,operation,payload) VALUES (?1,?2,?3,?4)",
                params![g.environment, request, id, payload],
            )?;
        }
        tx.execute(
            "DELETE FROM requests WHERE operation NOT IN (SELECT id FROM operations)",
            [],
        )?;
        if let Some(desired) = desired {
            let (generation, state) = match desired {
                DesiredState::Running { generation } => (generation, "running"),
                DesiredState::Stopped { generation } => (generation, "stopped"),
            };
            tx.execute("INSERT INTO desired VALUES (?1,?2,?3) ON CONFLICT(environment) DO UPDATE SET generation=excluded.generation,state=excluded.state",params![g.environment,generation,state])?;
        }
        append(&tx, &g.environment, Some(id), "intent")?;
        tx.commit()?;
        Ok((id, None))
    }
    pub fn finish(&mut self, environment: &str, id: i64, outcome: Outcome) -> Result<()> {
        let tx = self.0.transaction()?;
        let changed = tx.execute("UPDATE operations SET outcome=?1 WHERE id=?2 AND environment=?3 AND outcome='uncertain'", params![outcome.name(),id,environment])?;
        if changed == 0 {
            let previous: Option<String> = tx
                .query_row(
                    "SELECT outcome FROM operations WHERE id=?1 AND environment=?2",
                    params![id, environment],
                    |r| r.get(0),
                )
                .optional()?;
            if previous.as_deref() == Some(outcome.name()) {
                return Ok(());
            }
        }
        if changed != 1 {
            return Err(StoreError {
                kind: Failure::Unavailable,
                detail: "operation missing or already terminal".into(),
            });
        }
        append(&tx, environment, Some(id), outcome.name())?;
        tx.execute("DELETE FROM operations WHERE environment=?1 AND outcome!='uncertain' AND id NOT IN (SELECT id FROM operations WHERE environment=?1 ORDER BY id DESC LIMIT ?2)", params![environment,RETAIN])?;
        tx.execute("DELETE FROM generations WHERE environment=?1 AND id NOT IN (SELECT generation FROM operations) AND id NOT IN (SELECT generation FROM desired)", [environment])?;
        tx.commit()?;
        Ok(())
    }
    pub fn evidence(&mut self, environment: &str) -> Result<Vec<evidence::Observation>> {
        Ok(self.snapshot(environment)?.evidence)
    }
    pub fn save_evidence(&mut self, environment: &str, e: &evidence::Observation) -> Result<()> {
        let encoded = toml::to_string(e).map_err(|error| StoreError {
            kind: Failure::Unavailable,
            detail: error.to_string(),
        })?;
        self.observe(environment, &e.subject, &format!("evidence:{encoded}"))
    }
    pub fn observe(&mut self, environment: &str, repo: &str, state: &str) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO events(environment,repo,state) VALUES (?1,?2,?3)",
            params![environment, repo, state],
        )?;
        append(&tx, environment, None, "observation")?;
        tx.execute("UPDATE journal SET repo=?1,state=?2 WHERE sequence=(SELECT MAX(sequence) FROM journal WHERE environment=?3)",params![repo,state,environment])?;
        tx.execute("DELETE FROM events WHERE environment=?1 AND id NOT IN (SELECT id FROM events WHERE environment=?1 ORDER BY id DESC LIMIT ?2)",params![environment,RETAIN])?;
        tx.commit()?;
        Ok(())
    }
    pub fn snapshot(&mut self, environment: &str) -> Result<Snapshot> {
        let tx = self.0.transaction()?;
        let result = snapshot(&tx, environment)?;
        tx.commit()?;
        Ok(result)
    }
    pub fn replay(&mut self, environment: &str, cursor: i64, limit: usize) -> Result<Replay> {
        let tx = self.0.transaction()?;
        let floor: i64 = tx.query_row(
            "SELECT COALESCE((SELECT sequence FROM floors WHERE environment=?1),0)",
            [environment],
            |r| r.get(0),
        )?;
        let high = high(&tx, environment)?;
        let result = if cursor < floor || cursor > high {
            Replay::Resync(snapshot(&tx, environment)?)
        } else {
            let events = tx.prepare("SELECT sequence,operation,kind,repo,state FROM journal WHERE environment=?1 AND sequence>?2 ORDER BY sequence LIMIT ?3")?.query_map(params![environment,cursor,limit.clamp(1,1024) as i64],|r|Ok(Event {sequence:r.get(0)?,operation:r.get(1)?,kind:EventKind::parse(&r.get::<_,String>(2)?),repo:r.get(3)?,state:r.get(4)?}))?.collect::<std::result::Result<Vec<_>,_>>()?;
            let cursor = events.last().map_or(cursor, |e| e.sequence);
            Replay::Events { events, cursor }
        };
        tx.commit()?;
        Ok(result)
    }
}
fn append(tx: &Transaction<'_>, env: &str, op: Option<i64>, kind: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO journal(environment,operation,kind) VALUES (?1,?2,?3)",
        params![env, op, kind],
    )?;
    tx.execute("INSERT INTO floors SELECT ?1,COALESCE(MAX(sequence),0) FROM journal WHERE environment=?1 AND sequence NOT IN (SELECT sequence FROM journal WHERE environment=?1 ORDER BY sequence DESC LIMIT ?2) ON CONFLICT(environment) DO UPDATE SET sequence=MAX(sequence,excluded.sequence)", params![env,RETAIN])?;
    tx.execute("DELETE FROM journal WHERE environment=?1 AND sequence<=(SELECT sequence FROM floors WHERE environment=?1)",[env])?;
    Ok(())
}
fn high(tx: &Transaction<'_>, env: &str) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT COALESCE(MAX(sequence),0) FROM journal WHERE environment=?1",
        [env],
        |r| r.get(0),
    )?)
}
fn snapshot(tx: &Transaction<'_>, env: &str) -> Result<Snapshot> {
    use rusqlite::OptionalExtension;
    let desired = tx
        .query_row(
            "SELECT generation,state FROM desired WHERE environment=?1",
            [env],
            |r| {
                let generation = r.get(0)?;
                Ok(if r.get::<_, String>(1)? == "running" {
                    DesiredState::Running { generation }
                } else {
                    DesiredState::Stopped { generation }
                })
            },
        )
        .optional()?;
    let cursor = high(tx, env)?;
    let generations = tx.prepare("SELECT id,environment,profile,root,variant,configuration FROM generations WHERE environment=?1 ORDER BY id LIMIT 1025")?.query_map([env],|r|Ok(Generation{id:r.get(0)?,environment:r.get(1)?,profile:r.get(2)?,root:r.get(3)?,variant:r.get(4)?,configuration:r.get(5)?}))?.collect::<std::result::Result<Vec<_>,_>>()?;
    let operations = tx.prepare("SELECT id,generation,command,outcome FROM operations WHERE environment=?1 ORDER BY id DESC LIMIT 1024")?.query_map([env],|r|Ok(Operation{id:r.get(0)?,generation:r.get(1)?,command:r.get(2)?,outcome:Outcome::parse(&r.get::<_,String>(3)?)}))?.collect::<std::result::Result<Vec<_>,_>>()?;
    let observations = tx.prepare("SELECT id,repo,state,created_at FROM events WHERE environment=?1 ORDER BY id DESC LIMIT 1024")?.query_map([env],|r|Ok(Observation{sequence:r.get(0)?,repo:r.get(1)?,state:r.get(2)?,created_at:r.get(3)?}))?.collect::<std::result::Result<Vec<_>,_>>()?;
    let mut seen = std::collections::BTreeSet::new();
    let evidence = observations
        .iter()
        .filter_map(|o| {
            o.state
                .strip_prefix("evidence:")
                .and_then(|s| toml::from_str::<evidence::Observation>(s).ok())
        })
        .filter(|e| seen.insert(format!("{}:{:?}", e.subject, e.kind)))
        .collect();
    Ok(Snapshot {
        desired,
        cursor,
        generations,
        operations,
        observations,
        evidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_full_rolls_back_the_operation() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("db")).unwrap();
        let pages: i64 = store
            .0
            .pragma_query_value(None, "page_count", |r| r.get(0))
            .unwrap();
        store
            .0
            .pragma_update(None, "max_page_count", pages)
            .unwrap();
        let generation = Generation {
            id: "g".into(),
            environment: "env".into(),
            profile: "profile".into(),
            root: "root".into(),
            variant: "dev".into(),
            configuration: "x".repeat(1024 * 1024),
        };
        assert_eq!(
            store.begin(&generation, "up").unwrap_err().kind,
            Failure::Full
        );
        assert!(store.snapshot("env").unwrap().operations.is_empty());
    }
}
