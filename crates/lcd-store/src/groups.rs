//! Durable authored drafts and uncertain Git effects are never journal-pruned.
use crate::*;
mod model;
pub use model::{Group, Repo};
pub const MAX_GROUPS: i64 = 128;
pub const MAX_DOCUMENT: usize = 1024 * 1024;
impl Store {
    pub fn load_group(&self, environment: &str, id: &str) -> Result<Option<Group>> {
        self.git_group(environment, id)?
            .map(|(revision, document)| {
                let mut group: Group = toml::from_str(&document).map_err(|e| StoreError {
                    kind: Failure::Corrupt,
                    detail: format!("invalid Git group: {e}"),
                })?;
                group.revision = revision;
                Ok(group)
            })
            .transpose()
    }
    pub fn save_group(&mut self, environment: &str, id: &str, group: &mut Group) -> Result<()> {
        let document = toml::to_string(group).map_err(|e| StoreError {
            kind: Failure::Unavailable,
            detail: format!("cannot encode Git group: {e}"),
        })?;
        group.revision = self.save_git_group(environment, id, group.revision, &document)?;
        Ok(())
    }

    pub fn git_draft(&self, environment: &str, id: &str) -> Result<Option<String>> {
        Ok(self.0.query_row(
            "SELECT editor FROM git_groups WHERE environment=?1 AND id=?2",
            params![environment, id],
            |r| r.get(0),
        )?)
    }
    pub fn save_git_draft(&self, environment: &str, id: &str, text: Option<&str>) -> Result<()> {
        if text.is_some_and(|s| s.len() > MAX_DOCUMENT) {
            return Err(StoreError {
                kind: Failure::Full,
                detail: "draft exceeds 1 MiB".into(),
            });
        }
        self.0.execute(
            "UPDATE git_groups SET editor=?3 WHERE environment=?1 AND id=?2",
            params![environment, id, text],
        )?;
        Ok(())
    }
    pub fn git_group(&self, environment: &str, id: &str) -> Result<Option<(i64, String)>> {
        Ok(self
            .0
            .query_row(
                "SELECT revision,document FROM git_groups WHERE environment=?1 AND id=?2",
                params![environment, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }
    /// Compare-and-swap protects editors and workers from overwriting each other.
    pub fn save_git_group(
        &mut self,
        environment: &str,
        id: &str,
        revision: i64,
        document: &str,
    ) -> Result<i64> {
        if document.len() > MAX_DOCUMENT {
            return Err(StoreError {
                kind: Failure::Full,
                detail: "Git group exceeds 1 MiB".into(),
            });
        }
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if revision == 0 {
            let count: i64 = tx.query_row(
                "SELECT count(*) FROM git_groups WHERE environment=?1",
                [environment],
                |r| r.get(0),
            )?;
            if count >= MAX_GROUPS {
                return Err(StoreError {kind:Failure::Full,detail:"Git group capacity (128) reached; export and explicitly remove completed groups".into()});
            }
            tx.execute(
                "INSERT OR IGNORE INTO git_groups(environment,id,revision,document) VALUES (?1,?2,0,'')",
                params![environment, id],
            )?;
        }
        let n = tx.execute("UPDATE git_groups SET revision=revision+1,document=?4 WHERE environment=?1 AND id=?2 AND revision=?3",params![environment,id,revision,document])?;
        if n != 1 {
            return Err(StoreError {
                kind: Failure::RequestConflict,
                detail: "Git group changed; reopen before saving".into(),
            });
        }
        tx.commit()?;
        Ok(revision + 1)
    }
}

impl Store {
    pub fn git_groups(&self, environment: &str) -> Result<Vec<(String, Group)>> {
        let mut statement = self
            .0
            .prepare("SELECT id FROM git_groups WHERE environment=?1 ORDER BY rowid DESC")?;
        let ids = statement
            .query_map([environment], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| {
                let group = self
                    .load_group(environment, &id)?
                    .ok_or_else(|| StoreError {
                        kind: Failure::Corrupt,
                        detail: "Git group disappeared".into(),
                    })?;
                Ok((id, group))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_group_roundtrip_uses_database_revision_and_preserves_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        let mut db = Store::open(&path).unwrap();
        let mut group = Group {
            generation: "fixture".into(),
            revision: 0,
            branch: "feature".into(),
            started: true,
            phase: "push needs attention".into(),
            worker_error: "response lost".into(),
            repos: vec![],
        };
        db.save_group("env", "change", &mut group).unwrap();
        assert_eq!(group.revision, 1);
        drop(db);
        let mut db = Store::open(&path).unwrap();
        let saved = db.load_group("env", "change").unwrap().unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(saved.worker_error, "response lost");
        assert!(saved.started);
        db.save_git_group("env", "change", 1, "invalid TOML")
            .unwrap();
        assert_eq!(
            db.load_group("env", "change").unwrap_err().kind,
            Failure::Corrupt
        );
    }
    #[test]
    fn migration_capacity_and_compare_and_swap_preserve_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        // Simulate an existing schema-3 database before opening the new store.
        let mut db = Store::open(&path).unwrap();
        db.0.execute_batch("DROP TABLE git_groups; PRAGMA user_version=3;")
            .unwrap();
        drop(db);
        db = Store::open(&path).unwrap();
        let revision = db
            .save_git_group("env", "group", 0, "authored draft")
            .unwrap();
        db.save_git_draft("env", "group", Some("unfinished = \""))
            .unwrap();
        assert!(
            db.save_git_group("env", "group", 0, "stale editor")
                .is_err()
        );
        assert!(
            db.save_git_group(
                "env",
                "group",
                revision,
                "x".repeat(MAX_DOCUMENT + 1).as_str()
            )
            .is_err()
        );
        drop(db);
        let mut db = Store::open(&path).unwrap();
        assert_eq!(
            db.git_group("env", "group").unwrap(),
            Some((1, "authored draft".into()))
        );
        assert_eq!(
            db.git_draft("env", "group").unwrap().unwrap(),
            "unfinished = \""
        );
        for id in 1..MAX_GROUPS {
            db.save_git_group("env", &id.to_string(), 0, "pending")
                .unwrap();
        }
        assert!(db.save_git_group("env", "overflow", 0, "pending").is_err());
        // Capacity never prevents updating an existing group or its draft.
        assert_eq!(
            db.save_git_group("env", "group", 1, "reconciled").unwrap(),
            2
        );
    }
}
