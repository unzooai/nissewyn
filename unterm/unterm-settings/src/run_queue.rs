//! What is waiting to be said to a task that is still working.
//!
//! A message written while its agent works used to be refused. It is kept
//! here, on disk, and starts the next turn when this one ends -- also after
//! a restart in between. In order, one at a time.

use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use super::page_pick::Attached;

const MAX_WAITING: usize = 20;
const MAX_TEXT: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub id: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attached: Vec<Attached>,
    pub at: String,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path(task: &str) -> Result<PathBuf> {
    let name: String = task.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    unterm_protocol::state_path("console_queue")
        .map(|dir| dir.join(format!("{name}.json")))
        .ok_or_else(|| anyhow!("no state directory"))
}

fn read(task: &str) -> Result<Vec<Waiting>> {
    match std::fs::read(path(task)?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn change<T>(task: &str, f: impl FnOnce(&mut Vec<Waiting>) -> Result<T>) -> Result<T> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read(task)?;
    let done = f(&mut all)?;
    let path = path(task)?;
    if all.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(done);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec(&all)?)?;
    std::fs::rename(temp, path)?;
    Ok(done)
}

pub fn list(task: &str) -> Vec<Waiting> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read(task).unwrap_or_default()
}

pub fn add(task: &str, prompt: &str, attached: Vec<Attached>) -> Result<String> {
    let prompt = prompt.trim();
    if prompt.is_empty() || prompt.len() > MAX_TEXT {
        bail!("the message is empty or too long");
    }
    change(task, |all| {
        if all.len() >= MAX_WAITING {
            bail!("{MAX_WAITING} messages are waiting already");
        }
        let id = format!("wait-{}", uuid::Uuid::new_v4().simple());
        all.push(Waiting { id: id.clone(), prompt: prompt.into(), attached, at: chrono::Utc::now().to_rfc3339() });
        Ok(id)
    })
}

pub fn remove(task: &str, id: &str) -> Result<bool> {
    change(task, |all| {
        let before = all.len();
        all.retain(|w| w.id != id);
        Ok(all.len() < before)
    })
}

pub fn forget(task: &str) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(path) = path(task) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_wait_in_order_and_one_can_be_taken_back() {
        let _env = crate::test_env::EnvGuard::new();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", home.path());
        assert!(add("t", "  ", vec![]).is_err());
        let first = add("t", "one", vec![]).unwrap();
        add("t", "two", vec![Attached::Quote { text: "q".into(), source: String::new() }]).unwrap();
        assert_eq!(list("t").iter().map(|w| w.prompt.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        assert!(remove("t", &first).unwrap() && !remove("t", &first).unwrap());
        assert_eq!(list("t")[0].attached.len(), 1);
        assert!(list("other").is_empty());
        forget("t");
        assert!(list("t").is_empty());
    }
}
