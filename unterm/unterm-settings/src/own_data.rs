//! What this product keeps on the computer, where, and going back to how it
//! was before an upgrade.
//!
//! Removing the program leaves all of it: a person who reinstalls finds
//! their work, and one who is done with it needs to know what to delete.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

/// What a file or folder in the state folder is, for the person. Anything
/// not named here is counted under `other`.
const KINDS: &[(&str, &[&str])] = &[
    ("tasks", &["tasks.db", "tasks.db-wal", "tasks.db-shm", "agent_resume", "console_queue", "console_watch"]),
    ("results", &["artifacts", "copies", "screenshots"]),
    ("memory", &["memory.json", "tell-rules.json"]),
    ("records", &["audit", "sessions"]),
    ("snapshots", &["snapshots"]),
    ("setup", &["spaces.json", "console_run.json", "agent_policy.json", "connectors", "plugins", "skills", "unterm.conf", "proxy.json"]),
];

fn size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            std::fs::read_dir(path).map(|entries| entries.flatten().map(|e| size(&e.path())).sum()).unwrap_or(0)
        }
        // A link's target is somebody else's.
        Ok(meta) if meta.is_file() => meta.len(),
        _ => 0,
    }
}

fn kinds(state: &Path) -> Vec<Value> {
    let mut left = 0u64;
    let mut sizes = vec![0u64; KINDS.len()];
    for entry in std::fs::read_dir(state).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let bytes = size(&entry.path());
        match KINDS.iter().position(|(_, names)| names.contains(&name.as_str())) {
            Some(at) => sizes[at] += bytes,
            None => left += bytes,
        }
    }
    let mut out: Vec<Value> = KINDS.iter().zip(&sizes).map(|((kind, _), bytes)| json!({"kind": kind, "bytes": bytes})).collect();
    out.push(json!({"kind": "other", "bytes": left}));
    out
}

pub fn view() -> Result<Value> {
    let state = unterm_protocol::state_dir().ok_or_else(|| anyhow!("there is no state directory"))?;
    let service: Option<PathBuf> = unterm_protocol::core_state_dir().filter(|dir| *dir != state && dir.exists());
    // Keys and sign-ins are in the system's own store, not in this folder.
    let keys: Vec<String> = super::connectors::connected_names().into_iter().map(|(_, name)| name).collect();
    Ok(json!({
        "version": unterm_protocol::host_version(),
        "folder": state,
        "service_folder": service,
        "kinds": kinds(&state),
        "keys": keys,
        "snapshots": unterm_services::upgrade::snapshots().into_iter().map(|s| json!({
            "id": s.id, "version": s.version, "taken_at": s.taken_at, "automatic": s.automatic,
        })).collect::<Vec<_>>(),
        "restore_next": unterm_services::upgrade::restore_next(),
    }))
}

pub fn restore(body: &Value) -> Result<Value> {
    unterm_services::upgrade::restore_at_next_start(body["id"].as_str().filter(|id| !id.is_empty()))?;
    view()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_in_the_folder_is_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tasks.db"), [0; 10]).unwrap();
        std::fs::create_dir_all(dir.path().join("artifacts/a")).unwrap();
        std::fs::write(dir.path().join("artifacts/a/x.txt"), [0; 5]).unwrap();
        std::fs::write(dir.path().join("something-new"), [0; 3]).unwrap();
        let found = kinds(dir.path());
        let bytes = |kind: &str| found.iter().find(|k| k["kind"] == kind).unwrap()["bytes"].as_u64().unwrap();
        assert_eq!((bytes("tasks"), bytes("results"), bytes("other"), bytes("memory")), (10, 5, 3, 0));
    }
}
