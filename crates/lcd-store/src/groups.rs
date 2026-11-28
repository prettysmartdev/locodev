//! Durable authored drafts and uncertain Git effects are never journal-pruned.
use crate::*;
pub const MAX_GROUPS: i64 = 128;
pub const MAX_DOCUMENT: usize = 1024 * 1024;
impl Store {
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

#[cfg(test)]
mod tests {
    use super::*;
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
