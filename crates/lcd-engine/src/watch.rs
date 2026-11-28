//! Bounded metadata scans. No watched file contents enter memory.
use crate::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::fs::MetadataExt,
};

type Stamp = (u64, u64, i64, i64, i64, i64);
type Snapshot = BTreeMap<PathBuf, Stamp>;
const ENTRY_LIMIT: usize = 10_000;
const DEPTH_LIMIT: usize = 64;
pub(crate) const INTERVAL: Duration = Duration::from_millis(100);
const DEBOUNCE: Duration = Duration::from_millis(300);

pub(crate) trait Watcher {
    fn scan(&self) -> Result<BTreeMap<String, Snapshot>>;
}
impl Watcher for Engine {
    fn scan(&self) -> Result<BTreeMap<String, Snapshot>> {
        let mut result = BTreeMap::new();
        let mut budget = ENTRY_LIMIT;
        for step in plan(&self.profile, &self.variant)? {
            let repo = &self.profile.repos[&step.repo];
            let variant = &repo.variants[&step.variant];
            if variant.reload != Reload::Restart {
                continue;
            }
            let mut files = Snapshot::new();
            for (provider, paths) in
                std::iter::once((&step.repo, &variant.watch)).chain(variant.watch_inputs.iter())
            {
                let base = self
                    .root
                    .join(&self.profile.repos[provider].path)
                    .canonicalize()?;
                for path in paths {
                    // Reject symlinks in every component, including explicit watch roots.
                    let mut cursor = base.clone();
                    let mut allowed = true;
                    for component in path.components() {
                        cursor.push(component);
                        match fs::symlink_metadata(&cursor) {
                            Ok(m) if m.file_type().is_symlink() => {
                                allowed = false;
                                break;
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                            Err(e) => return Err(e.into()),
                            _ => {}
                        }
                    }
                    if allowed {
                        scan_path(
                            &base,
                            path,
                            &variant.watch_exclude,
                            &mut files,
                            &mut budget,
                            0,
                        )?;
                    }
                }
            }
            result.insert(step.repo, files);
        }
        Ok(result)
    }
}
fn scan_path(
    base: &Path,
    relative: &Path,
    excludes: &[PathBuf],
    files: &mut Snapshot,
    budget: &mut usize,
    depth: usize,
) -> Result<()> {
    ensure!(
        *budget > 0 && depth <= DEPTH_LIMIT,
        "watch overflow: scan exceeds 10000 entries or 64 levels; narrow watch paths or add watch_exclude; automatic rescan will retry"
    );
    *budget -= 1;
    if excludes.iter().any(|e| relative.starts_with(e)) {
        return Ok(());
    }
    let path = base.join(relative);
    let m = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(e)
                .context("watch scan failed; check permissions; automatic rescan will retry");
        }
    };
    if m.file_type().is_symlink() {
        return Ok(());
    }
    if m.is_dir() {
        for entry in fs::read_dir(&path)? {
            scan_path(
                base,
                &relative.join(entry?.file_name()),
                excludes,
                files,
                budget,
                depth + 1,
            )?;
        }
    } else if m.is_file() {
        files.insert(
            path,
            (
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            ),
        );
    }
    Ok(())
}
pub(crate) struct Changes {
    previous: BTreeMap<String, Snapshot>,
    pending: BTreeSet<String>,
    last_change: Option<Duration>,
}
impl Changes {
    pub(crate) fn new(previous: BTreeMap<String, Snapshot>) -> Self {
        Self {
            previous,
            pending: BTreeSet::new(),
            last_change: None,
        }
    }
    pub(crate) fn observe(
        &mut self,
        next: BTreeMap<String, Snapshot>,
        now: Duration,
    ) -> BTreeSet<String> {
        let changed: BTreeSet<_> = next
            .keys()
            .chain(self.previous.keys())
            .filter(|key| next.get(*key) != self.previous.get(*key))
            .cloned()
            .collect();
        if !changed.is_empty() {
            self.pending.extend(changed);
            self.last_change = Some(now);
        }
        self.previous = next;
        if self
            .last_change
            .is_some_and(|last| now.saturating_sub(last) >= DEBOUNCE)
        {
            self.last_change = None;
            return std::mem::take(&mut self.pending);
        }
        BTreeSet::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn debounce_retains_changes_during_work() {
        let snapshot = |n| {
            BTreeMap::from([(
                "api".into(),
                BTreeMap::from([(PathBuf::from("input"), (0, n, 0, 0, 0, 0))]),
            )])
        };
        let mut changes = Changes::new(snapshot(0));
        assert!(changes.observe(snapshot(1), Duration::ZERO).is_empty());
        assert!(
            changes
                .observe(snapshot(2), Duration::from_millis(200))
                .is_empty()
        );
        assert!(
            changes
                .observe(snapshot(2), Duration::from_millis(499))
                .is_empty()
        );
        assert_eq!(
            changes.observe(snapshot(2), Duration::from_millis(500)),
            BTreeSet::from(["api".into()])
        );
        assert!(
            changes
                .observe(snapshot(3), Duration::from_secs(2))
                .is_empty()
        );
        assert_eq!(
            changes.observe(snapshot(3), Duration::from_millis(2300)),
            BTreeSet::from(["api".into()])
        );
    }
    #[test]
    fn bounded_scan_tracks_rename_delete_and_skips_exclusions_and_symlinks() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join("src")).unwrap();
        let file = File::create(t.path().join("src/large")).unwrap();
        file.set_len(1 << 34).unwrap(); // Sparse 16 GiB; no contents are read.
        fs::create_dir(t.path().join("src/generated")).unwrap();
        fs::write(t.path().join("src/generated/out"), "x").unwrap();
        std::os::unix::fs::symlink("/tmp", t.path().join("src/link")).unwrap();
        let scan = |budget: &mut usize| {
            let mut files = Snapshot::new();
            scan_path(
                t.path(),
                Path::new("src"),
                &[PathBuf::from("src/generated")],
                &mut files,
                budget,
                0,
            )
            .map(|()| files)
        };
        let before = scan(&mut 20).unwrap();
        assert_eq!(before.len(), 1);
        fs::rename(t.path().join("src/large"), t.path().join("src/renamed")).unwrap();
        assert_ne!(before, scan(&mut 20).unwrap());
        assert!(scan(&mut 1).unwrap_err().to_string().contains("overflow"));
        fs::remove_file(t.path().join("src/renamed")).unwrap();
        assert!(scan(&mut 20).unwrap().is_empty());
    }
}
