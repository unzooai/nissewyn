//! Spaces: separate places to work, for one person's separate lives.
//!
//! A space has its own folder, its own browser identity (so its own
//! sign-ins) and its own memories. A task belongs to one, or to none: then
//! the run settings say where it works, as before. A conversation does not
//! carry over from one space to another.
//!
//! An agent works in a space's folder only once the person has said they
//! trust what is in it: a folder can bring instructions and settings of its
//! own that agents read ([`brings`]).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_SPACES: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Space {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// Empty: each task gets its own folder.
    #[serde(default)]
    pub folder: String,
    /// The Unzoo Browser profile; empty: the run settings'.
    #[serde(default)]
    pub browser_profile: String,
    /// The folder the person said they trust; another one is not.
    #[serde(default)]
    pub trusted_folder: String,
    #[serde(default)]
    pub archived: bool,
}

impl Space {
    pub fn trusted(&self) -> bool {
        self.folder.is_empty() || self.folder == self.trusted_folder
    }
}

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> Result<PathBuf> {
    unterm_protocol::state_path("spaces.json").ok_or_else(|| anyhow!("no state directory"))
}

fn load() -> Result<Vec<Space>> {
    match std::fs::read(path()?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn change<T>(f: impl FnOnce(&mut Vec<Space>) -> Result<T>) -> Result<T> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load()?;
    let done = f(&mut all)?;
    let path = path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(&all)?)?;
    std::fs::rename(temp, path)?;
    Ok(done)
}

pub fn get(id: &str) -> Result<Space> {
    load()?.into_iter().find(|s| s.id == id).ok_or_else(|| anyhow!("that space is gone"))
}

/// What in a folder speaks to agents or runs by itself.
pub fn brings(folder: &Path) -> Vec<String> {
    const KNOWN: &[&str] =
        &["CLAUDE.md", "AGENTS.md", "GEMINI.md", ".claude", ".mcp.json", ".codex", "opencode.json", ".opencode", ".envrc", ".vscode/tasks.json"];
    KNOWN.iter().filter(|name| folder.join(name).exists()).map(|name| name.to_string()).collect()
}

/// Add or change one. Trust is given for the folder named here, by
/// `trust: true`; a changed folder loses it.
pub fn put(mut next: Space, trust: bool) -> Result<Space> {
    next.name = next.name.trim().chars().take(60).collect();
    next.folder = next.folder.trim().to_string();
    next.browser_profile = next.browser_profile.trim().to_string();
    if next.name.is_empty() {
        bail!("a space needs a name");
    }
    if !next.folder.is_empty() && !Path::new(&next.folder).is_dir() {
        bail!("not a folder: {}", next.folder);
    }
    change(|all| {
        if all.iter().any(|s| s.id != next.id && s.name.eq_ignore_ascii_case(&next.name)) {
            bail!("there is a space called {} already", next.name);
        }
        let kept = match all.iter().find(|s| s.id == next.id) {
            Some(earlier) => earlier.trusted_folder.clone(),
            None if !next.id.is_empty() => bail!("that space is gone"),
            None if all.len() >= MAX_SPACES => bail!("there are {MAX_SPACES} spaces already"),
            None => String::new(),
        };
        next.trusted_folder = if trust { next.folder.clone() } else { kept };
        if next.id.is_empty() {
            next.id = format!("sp-{}", uuid::Uuid::new_v4().simple());
            all.push(next.clone());
        } else if let Some(place) = all.iter_mut().find(|s| s.id == next.id) {
            *place = next.clone();
        }
        Ok(next)
    })
}

/// Take one away, with its memories. Its folder, its browser identity and
/// its tasks stay.
pub fn delete(id: &str) -> Result<()> {
    get(id)?;
    super::memory::forget_scope(&format!("space:{id}"))?;
    change(|all| {
        all.retain(|s| s.id != id);
        Ok(())
    })
}

/// Every space, with what goes and stays if it is deleted. `tasks` counts a
/// space's tasks.
pub fn view(tasks: impl Fn(&str) -> usize) -> Result<Value> {
    let shown: Vec<Value> = load()?
        .iter()
        .map(|space| {
            let mut view = json!(space);
            view["trusted"] = json!(space.trusted());
            view["brings"] = json!(if space.folder.is_empty() { Vec::new() } else { brings(Path::new(&space.folder)) });
            view["tasks"] = json!(tasks(&space.id));
            view["memories"] = json!(super::memory::count(&format!("space:{}", space.id)));
            view
        })
        .collect();
    Ok(json!({"spaces": shown}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_trusted_by_name_and_a_changed_one_is_not() {
        let _env = crate::test_env::EnvGuard::new();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", home.path());
        let (one, two) = (home.path().join("one"), home.path().join("two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(one.join("CLAUDE.md"), "x").unwrap();
        assert_eq!(brings(&one), ["CLAUDE.md"]);

        let new = |folder: &Path| Space { name: "Work".into(), folder: folder.display().to_string(), ..Space::default() };
        let space = put(new(&one), false).unwrap();
        assert!(!space.trusted(), "a new folder is not trusted by being named");
        assert!(put(new(&two), true).is_err(), "one of each name");
        let space = put(space, true).unwrap();
        assert!(space.trusted());
        // Said by a page: it is the folder that counts.
        let moved = put(Space { folder: two.display().to_string(), trusted_folder: two.display().to_string(), ..space.clone() }, false).unwrap();
        assert!(!moved.trusted());

        super::super::memory::put(super::super::memory::Written { text: "EUR".into(), scope: format!("space:{}", space.id), ..Default::default() }).unwrap();
        let listed = view(|_| 2).unwrap();
        assert_eq!((&listed["spaces"][0]["memories"], &listed["spaces"][0]["tasks"]), (&json!(1), &json!(2)));
        delete(&space.id).unwrap();
        assert!(get(&space.id).is_err());
        assert_eq!(super::super::memory::count(&format!("space:{}", space.id)), 0);
        assert!(two.is_dir(), "its folder stays");
    }
}
