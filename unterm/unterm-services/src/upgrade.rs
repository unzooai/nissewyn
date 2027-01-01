//! Upgrading in a way that can be taken back.
//!
//! Two things go wrong when a terminal updates itself, and they fail
//! differently. The **binary** can be replaced with one that does not start —
//! recoverable, if the old one is still on disk. The **data** can be migrated
//! by a build that then turns out to be wrong — recoverable only if the old
//! bytes still exist, because a migration that succeeded and was wrong rolls
//! nothing back.
//!
//! So an upgrade here is: snapshot the data, stage the new version beside the
//! old one, swap, confirm it is healthy, and — if it is not — put both back.
//! The order is the whole design. Confirming before swapping would be
//! confirming something else; snapshotting after migrating would snapshot the
//! damage.
//!
//! What this module does not do is download anything or decide when to
//! upgrade. It is the part that must be right when somebody else has decided.

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Where snapshots live.
pub fn snapshot_dir() -> Option<PathBuf> {
    unterm_protocol::state_path("snapshots")
}

/// A copy of the data as it was before an upgrade touched it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub path: String,
    pub taken_at: String,
    /// The version that produced this data. What a rollback restores *to*.
    pub version: String,
    pub files: Vec<String>,
    /// Taken by the program itself when its version changed; only these are
    /// ever cleared away by it.
    #[serde(default)]
    pub automatic: bool,
}

/// The state that is worth putting back.
///
/// The task store and the identity pins, not the caches: a snapshot that
/// copies everything is one nobody takes because it is slow, and a snapshot
/// nobody takes protects nothing.
const PRECIOUS: &[&str] = &[
    "tasks.db", "settings.json", "instances", "providers",
    // What the person set up and what tasks are in the middle of.
    "console_run.json", "spaces.json", "memory.json", "tell-rules.json", "agent_policy.json", "trusted_agents.json",
    "artifact_policy.json", "connectors", "plugins", "skills", "skills.json", "dev_work.json", "dev_work", "agent_resume",
    "console_queue", "console_watch", "projects.json", "prompts.json", "proxy.json", "unterm.conf",
];

/// Copy the data aside, and say what was copied.
pub fn snapshot(version: &str) -> Result<Snapshot> {
    take(version, false)
}

fn take(version: &str, automatic: bool) -> Result<Snapshot> {
    let state = unterm_protocol::state_dir()
        .ok_or_else(|| anyhow!("there is no state directory to snapshot"))?;
    let root = snapshot_dir().ok_or_else(|| anyhow!("there is nowhere to put a snapshot"))?;
    let id = format!(
        "snap_{}_{}",
        version.replace(['.', ' '], "-"),
        chrono::Utc::now().format("%Y%m%d%H%M%S")
    );
    // Two in one second are two snapshots: going back takes one of today's
    // data just before it reads the older one.
    let id = std::iter::once(id.clone())
        .chain((2..).map(|n| format!("{id}-{n}")))
        .find(|id| !root.join(id).exists())
        .expect("one of them is free");
    let destination = root.join(&id);
    std::fs::create_dir_all(&destination)
        .with_context(|| format!("create {}", destination.display()))?;

    let mut files = Vec::new();
    for name in PRECIOUS {
        let source = state.join(name);
        if !source.exists() {
            continue;
        }
        let target = destination.join(name);
        if source.is_dir() {
            copy_tree(&source, &target)?;
        } else {
            std::fs::copy(&source, &target)
                .with_context(|| format!("copy {}", source.display()))?;
            if *name == "tasks.db" {
                for suffix in ["-wal", "-shm"] {
                    let sidecar_src = state.join(format!("tasks.db{suffix}"));
                    if sidecar_src.exists() {
                        let _ = std::fs::copy(&sidecar_src, destination.join(format!("tasks.db{suffix}")));
                    }
                }
            }
        }
        files.push((*name).to_string());
    }

    let snapshot = Snapshot {
        id,
        path: destination.display().to_string(),
        taken_at: chrono::Utc::now().to_rfc3339(),
        version: version.to_string(),
        files,
        automatic,
    };
    // The manifest goes in last: a snapshot directory without one is one
    // whose copy was interrupted, and restoring from it would be restoring
    // half the data.
    std::fs::write(
        destination.join("snapshot.json"),
        serde_json::to_vec_pretty(&snapshot)?,
    )?;
    Ok(snapshot)
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Snapshots on disk, newest first.
pub fn snapshots() -> Vec<Snapshot> {
    let Some(root) = snapshot_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found: Vec<Snapshot> = entries
        .flatten()
        .filter_map(|entry| {
            let manifest = entry.path().join("snapshot.json");
            let text = std::fs::read_to_string(manifest).ok()?;
            serde_json::from_str(&text).ok()
        })
        .collect();
    found.sort_by(|a, b| b.taken_at.cmp(&a.taken_at));
    found
}

/// Put the data back as a snapshot has it.
///
/// The current data is snapshotted first. Restoring is itself a change, and
/// somebody who rolls back by mistake must be able to roll forward again.
pub fn restore(id: &str, current_version: &str) -> Result<Snapshot> {
    let snapshot = snapshots()
        .into_iter()
        .find(|snapshot| snapshot.id == id)
        .ok_or_else(|| anyhow!("no such snapshot: {id}"))?;
    let state = unterm_protocol::state_dir()
        .ok_or_else(|| anyhow!("there is no state directory to restore into"))?;

    // Without a way forward again there is no going back.
    take(current_version, true)?;

    for name in &snapshot.files {
        let source = PathBuf::from(&snapshot.path).join(name);
        let target = state.join(name);
        if !source.exists() {
            continue;
        }
        if source.is_dir() {
            let _ = std::fs::remove_dir_all(&target);
            copy_tree(&source, &target)?;
        } else {
            if name == "tasks.db" {
                for suffix in ["-wal", "-shm"] {
                    let _ = std::fs::remove_file(state.join(format!("tasks.db{suffix}")));
                }
            }
            std::fs::copy(&source, &target)
                .with_context(|| format!("restore {}", target.display()))?;
            if name == "tasks.db" {
                for suffix in ["-wal", "-shm"] {
                    let sidecar_src = PathBuf::from(&snapshot.path).join(format!("tasks.db{suffix}"));
                    if sidecar_src.exists() {
                        let _ = std::fs::copy(&sidecar_src, state.join(format!("tasks.db{suffix}")));
                    }
                }
            }
        }
    }
    Ok(snapshot)
}

/// Which version this data last ran under.
const LAST_VERSION: &str = "last_version";
/// A snapshot the person asked to go back to, at the next start.
const RESTORE_NEXT: &str = "restore_next";
const KEEP_AUTOMATIC: usize = 5;

/// What was done to the data before anything opened it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Prepared {
    pub snapshot: Option<String>,
    pub restored: Option<String>,
    /// What did not work. The program starts anyway: refusing to start over
    /// a full disk helps nobody.
    pub problems: Vec<String>,
}

/// To be called while holding the instance lock and before any store is
/// open -- the only moment the files are nobody's.
///
/// - The version changed: the data is copied aside first, named for the
///   version that wrote it.
/// - The person asked to go back to a snapshot: it is put back.
/// - An older version was installed over a newer one, and cannot read what
///   the newer one wrote: its own last snapshot is put back, and the newer
///   data kept as a snapshot too.
pub fn prepare_start(version: &str) -> Prepared {
    let mut done = Prepared::default();
    let Some(state) = unterm_protocol::state_dir() else { return done };
    // On a new computer too: a first version that goes unnoted leaves its
    // data without a name at the first upgrade, and going back cannot find it.
    if let Err(error) = std::fs::create_dir_all(&state) {
        done.problems.push(format!("could not create {}: {error}", state.display()));
        return done;
    }
    let read = |name: &str| std::fs::read_to_string(state.join(name)).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let db = state.join("tasks.db");
    let last = read(LAST_VERSION);
    let changed = last.as_deref() != Some(version);
    let wrote_it = last.unwrap_or_else(|| "earlier".into());

    let wanted = read(RESTORE_NEXT);
    // Once, whether or not it works.
    let _ = std::fs::remove_file(state.join(RESTORE_NEXT));
    let too_new = unterm_tasks::is_newer_than_this_build(&db).unwrap_or(false);
    let back_to = wanted.or_else(|| {
        let own = || snapshots().into_iter().find(|s| s.version == version && s.files.iter().any(|f| f == "tasks.db")).map(|s| s.id);
        too_new.then(own).flatten()
    });
    match back_to {
        // It copies today's data aside itself.
        Some(id) => match restore(&id, &wrote_it) {
            Ok(_) => done.restored = Some(id),
            Err(error) => done.problems.push(format!("could not go back to {id}: {error:#}")),
        },
        None if changed && db.exists() => match take(&wrote_it, true) {
            Ok(taken) => done.snapshot = Some(taken.id),
            Err(error) => done.problems.push(format!("could not copy the data aside: {error:#}")),
        },
        None => {}
    }
    if changed && done.problems.is_empty() {
        if let Err(error) = std::fs::write(state.join(LAST_VERSION), version) {
            done.problems.push(format!("could not note the version: {error}"));
        }
    }
    for old in snapshots().into_iter().filter(|s| s.automatic).skip(KEEP_AUTOMATIC) {
        let _ = std::fs::remove_dir_all(&old.path);
    }
    done
}

/// The snapshot waiting to be put back, if the person chose one.
pub fn restore_next() -> Option<String> {
    let text = std::fs::read_to_string(unterm_protocol::state_path(RESTORE_NEXT)?).ok()?;
    Some(text.trim().to_string()).filter(|id| !id.is_empty())
}

/// Go back to a snapshot at the next start. The running program has the
/// files open; it cannot put others in their place.
pub fn restore_at_next_start(id: Option<&str>) -> Result<()> {
    let state = unterm_protocol::state_dir().ok_or_else(|| anyhow!("there is no state directory"))?;
    match id {
        Some(id) => {
            anyhow::ensure!(snapshots().iter().any(|s| s.id == id), "no such snapshot: {id}");
            std::fs::write(state.join(RESTORE_NEXT), id)?;
        }
        None => {
            let _ = std::fs::remove_file(state.join(RESTORE_NEXT));
        }
    }
    Ok(())
}

/// Keep the last `keep` snapshots and delete the rest.
pub fn prune_snapshots(keep: usize) -> Vec<String> {
    let mut dropped = Vec::new();
    for snapshot in snapshots().into_iter().skip(keep) {
        if std::fs::remove_dir_all(&snapshot.path).is_ok() {
            dropped.push(snapshot.id);
        }
    }
    dropped
}

/// How an upgrade went.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// The new version is in place and answered.
    Upgraded {
        from: String,
        to: String,
        snapshot: String,
    },
    /// It did not, and both the binary and the data are back as they were.
    RolledBack {
        from: String,
        attempted: String,
        snapshot: String,
        reason: String,
    },
}

/// Swap in a staged version, confirm it, and undo everything if it fails.
///
/// `confirm` is the caller's health check — starting the new binary and
/// asking it something. It is a parameter because "healthy" means different
/// things to an installer and to a test, and because a confirmation this
/// module wrote itself would be one that always passes.
pub fn swap_with_rollback(
    live: &Path,
    staged: &Path,
    from_version: &str,
    to_version: &str,
    confirm: impl FnOnce(&Path) -> Result<()>,
) -> Result<Outcome> {
    if !staged.exists() {
        return Err(anyhow!("{} was never staged", staged.display()));
    }
    // Data first. A migration that succeeds and is wrong rolls nothing back,
    // so the copy has to exist before the new version has ever opened it.
    let snapshot = snapshot(from_version)?;

    let previous = live.with_extension("previous");
    let _ = std::fs::remove_file(&previous);
    if live.exists() {
        std::fs::rename(live, &previous)
            .with_context(|| format!("move {} aside", live.display()))?;
    }
    if let Err(error) = std::fs::rename(staged, live) {
        // Nothing was swapped; put the old one straight back rather than
        // leaving a machine with no binary at all.
        if previous.exists() {
            let _ = std::fs::rename(&previous, live);
        }
        return Err(anyhow!("could not put the new version in place: {error}"));
    }

    match confirm(live) {
        Ok(()) => {
            let _ = std::fs::remove_file(&previous);
            Ok(Outcome::Upgraded {
                from: from_version.to_string(),
                to: to_version.to_string(),
                snapshot: snapshot.id,
            })
        }
        Err(reason) => {
            // Both halves go back, in the order that leaves the machine
            // usable at every point: binary first, because a running Unterm
            // with old data beats a machine with no Unterm at all.
            let _ = std::fs::remove_file(live);
            if previous.exists() {
                let _ = std::fs::rename(&previous, live);
            }
            let restored = restore(&snapshot.id, to_version)
                .map(|snapshot| snapshot.id)
                .unwrap_or_else(|_| snapshot.id.clone());
            Ok(Outcome::RolledBack {
                from: from_version.to_string(),
                attempted: to_version.to_string(),
                snapshot: restored,
                reason: reason.to_string(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolate() -> crate::test_env::IsolatedEnv {
        crate::test_env::IsolatedEnv::new()
    }

    fn write_state(dir: &tempfile::TempDir, name: &str, contents: &str) {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn a_snapshot_copies_the_data_that_matters() {
        let dir = isolate();
        write_state(&dir, "tasks.db", "the tasks");
        write_state(&dir, "providers/unzoo.identity.json", "{}");
        write_state(&dir, "cache/enormous.bin", "not worth copying");

        let snapshot = snapshot("0.67.0").unwrap();
        assert!(snapshot.files.contains(&"tasks.db".to_string()));
        assert!(snapshot.files.contains(&"providers".to_string()));
        assert!(
            !snapshot.files.iter().any(|name| name == "cache"),
            "a snapshot that copies everything is one nobody takes"
        );
        let taken = PathBuf::from(&snapshot.path);
        assert_eq!(std::fs::read_to_string(taken.join("tasks.db")).unwrap(), "the tasks");
        assert!(taken.join("snapshot.json").exists());
    }

    fn a_store(dir: &tempfile::TempDir) -> PathBuf {
        let path = dir.path().join("tasks.db");
        drop(unterm_tasks::TaskStore::open(&path).unwrap());
        path
    }

    #[test]
    fn a_new_version_starts_by_copying_the_data_aside() {
        let dir = isolate();
        assert_eq!(prepare_start("0.1.16"), Prepared::default(), "nothing to keep on a new computer");
        a_store(&dir);
        write_state(&dir, "spaces.json", "[1]");
        let first = prepare_start("0.1.17");
        let kept = snapshots().into_iter().find(|s| Some(&s.id) == first.snapshot.as_ref()).unwrap();
        assert_eq!((kept.version.as_str(), kept.automatic), ("0.1.16", true));
        assert!(kept.files.contains(&"spaces.json".to_string()));
        assert_eq!(prepare_start("0.1.17"), Prepared::default(), "the same version again: nothing to do");
        assert_eq!(prepare_start("0.1.18").problems, Vec::<String>::new());
    }

    #[test]
    fn the_very_first_version_is_noted() {
        let dir = isolate();
        let state = dir.path().join("not there yet");
        std::env::set_var("UNTERM_STATE_DIR", &state);
        assert_eq!(prepare_start("0.1.19"), Prepared::default());
        drop(unterm_tasks::TaskStore::open(&state.join("tasks.db")).unwrap());
        prepare_start("0.1.20");
        assert_eq!(snapshots()[0].version, "0.1.19");
    }

    #[test]
    fn going_back_waits_for_the_next_start_and_can_be_undone() {
        let dir = isolate();
        a_store(&dir);
        prepare_start("0.1.17");
        write_state(&dir, "spaces.json", "old");
        let old = snapshot("0.1.17").unwrap();
        write_state(&dir, "spaces.json", "new");
        assert!(restore_at_next_start(Some("snap_none")).is_err());
        restore_at_next_start(Some(&old.id)).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("spaces.json")).unwrap(), "new", "not under a running program");
        assert_eq!(prepare_start("0.1.17").restored, Some(old.id));
        assert_eq!(std::fs::read_to_string(dir.path().join("spaces.json")).unwrap(), "old");
        // Once; and what was there a moment ago is a snapshot too.
        assert_eq!(prepare_start("0.1.17"), Prepared::default());
        assert!(snapshots().iter().any(|s| std::fs::read_to_string(Path::new(&s.path).join("spaces.json")).is_ok_and(|t| t == "new")));
    }

    #[test]
    fn an_older_version_put_back_finds_its_own_data_again() {
        let dir = isolate();
        let db = a_store(&dir);
        prepare_start("0.1.16");
        write_state(&dir, "spaces.json", "by 16");
        let before = prepare_start("0.1.17").snapshot.unwrap();
        // 0.1.17 changes the tables in a way 0.1.16 cannot read.
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.pragma_update(None, "user_version", 9999).unwrap();
        drop(raw);
        write_state(&dir, "spaces.json", "by 17");
        assert!(unterm_tasks::TaskStore::open(&db).is_err());

        assert_eq!(prepare_start("0.1.16").restored, Some(before));
        assert!(unterm_tasks::TaskStore::open(&db).is_ok());
        assert_eq!(std::fs::read_to_string(dir.path().join("spaces.json")).unwrap(), "by 16");
        assert!(snapshots().iter().any(|s| s.version == "0.1.17"), "the newer data is kept");
    }

    #[test]
    fn only_its_own_snapshots_are_cleared_away() {
        let dir = isolate();
        a_store(&dir);
        let mine = snapshot("0.0.1").unwrap();
        for n in 0..8 {
            prepare_start(&format!("0.2.{n}"));
        }
        assert_eq!(snapshots().iter().filter(|s| s.automatic).count(), KEEP_AUTOMATIC);
        assert!(snapshots().iter().any(|s| s.id == mine.id));
    }

    #[test]
    fn restoring_puts_the_old_data_back() {
        let dir = isolate();
        write_state(&dir, "tasks.db", "before");
        let snapshot = snapshot("0.67.0").unwrap();
        write_state(&dir, "tasks.db", "after");

        restore(&snapshot.id, "0.68.0").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("tasks.db")).unwrap(),
            "before"
        );
    }

    #[test]
    fn rolling_back_is_itself_snapshotted() {
        // Somebody who rolls back by mistake has to be able to roll forward.
        let dir = isolate();
        write_state(&dir, "tasks.db", "before");
        let first = snapshot("0.67.0").unwrap();
        write_state(&dir, "tasks.db", "after");

        restore(&first.id, "0.68.0").unwrap();
        let all = snapshots();
        assert_eq!(all.len(), 2, "the state being replaced was not kept");
        let newest = PathBuf::from(&all[0].path).join("tasks.db");
        assert_eq!(std::fs::read_to_string(newest).unwrap(), "after");
    }

    #[test]
    fn a_healthy_upgrade_keeps_the_new_binary() {
        let dir = isolate();
        write_state(&dir, "tasks.db", "data");
        let live = dir.path().join("unterm");
        let staged = dir.path().join("unterm.staged");
        std::fs::write(&live, b"old").unwrap();
        std::fs::write(&staged, b"new").unwrap();

        let outcome =
            swap_with_rollback(&live, &staged, "0.67.0", "0.68.0", |_| Ok(())).unwrap();
        assert!(matches!(outcome, Outcome::Upgraded { .. }), "{outcome:?}");
        assert_eq!(std::fs::read(&live).unwrap(), b"new");
        assert!(
            !live.with_extension("previous").exists(),
            "the old binary was left behind after a successful upgrade"
        );
    }

    #[test]
    fn an_upgrade_that_does_not_come_up_restores_the_binary_and_the_data() {
        // M7's third gate.
        let dir = isolate();
        write_state(&dir, "tasks.db", "the data as it was");
        let live = dir.path().join("unterm");
        let staged = dir.path().join("unterm.staged");
        std::fs::write(&live, b"old").unwrap();
        std::fs::write(&staged, b"new and broken").unwrap();

        let outcome = swap_with_rollback(&live, &staged, "0.67.0", "0.68.0", |path| {
            // Stand in for the new version migrating the data and then
            // failing to answer.
            std::fs::write(dir.path().join("tasks.db"), "migrated by the bad build").unwrap();
            Err(anyhow!("{} never answered", path.display()))
        })
        .unwrap();

        match outcome {
            Outcome::RolledBack { reason, .. } => assert!(reason.contains("never answered")),
            other => panic!("a failed upgrade was not rolled back: {other:?}"),
        }
        assert_eq!(
            std::fs::read(&live).unwrap(),
            b"old",
            "the machine was left with the broken binary"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("tasks.db")).unwrap(),
            "the data as it was",
            "the data migrated by the bad build was left in place"
        );
    }

    #[test]
    fn a_version_that_was_never_staged_is_not_swapped_in() {
        let dir = isolate();
        let live = dir.path().join("unterm");
        std::fs::write(&live, b"old").unwrap();
        let error = swap_with_rollback(
            &live,
            &dir.path().join("nothing-here"),
            "0.67.0",
            "0.68.0",
            |_| Ok(()),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("never staged"), "{error}");
        assert_eq!(std::fs::read(&live).unwrap(), b"old");
    }

    #[test]
    fn pruning_keeps_the_newest() {
        let dir = isolate();
        write_state(&dir, "tasks.db", "data");
        for version in ["0.65.0", "0.66.0", "0.67.0"] {
            snapshot(version).unwrap();
            // The id carries a whole-second timestamp; without this the three
            // sort arbitrarily and the test asserts nothing.
            std::thread::sleep(std::time::Duration::from_millis(1100));
        }
        let dropped = prune_snapshots(2);
        assert_eq!(dropped.len(), 1);
        let left = snapshots();
        assert_eq!(left.len(), 2);
        assert_eq!(left[0].version, "0.67.0");
    }
}
