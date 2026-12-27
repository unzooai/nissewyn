//! Spaces: separate places to work, for one person's separate lives.
//!
//! A space has its own folder, its own browser identity (so its own
//! sign-ins), its own memories, the connected services it was given, and
//! perhaps a server of the person's that its work is on. A task belongs to one, or to none: then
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
    /// The connected services its tasks may use; absent: all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connectors: Option<Vec<String>>,
    /// The person's own server its work is on: a name from their SSH
    /// settings, or user@host. Empty: this computer.
    #[serde(default)]
    pub server: String,
}

impl Space {
    pub fn trusted(&self) -> bool {
        self.folder.is_empty() || self.folder == self.trusted_folder
    }
}

/// A name `ssh` can be given as it is: never an option, never a command.
pub fn check_server(server: &str) -> Result<()> {
    let ok = !server.is_empty()
        && server.len() <= 200
        && !server.starts_with('-')
        && server.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | ':'));
    if !ok {
        bail!("not a server's name: {server}");
    }
    Ok(())
}

/// The servers the person's own SSH settings name.
pub fn known_servers() -> Vec<String> {
    let text = dirs_next::home_dir().and_then(|home| std::fs::read_to_string(home.join(".ssh").join("config")).ok());
    servers_in(text.as_deref().unwrap_or_default())
}

fn servers_in(config: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in config.lines() {
        let line = line.trim();
        let Some(at) = line.find(|c: char| c.is_whitespace() || c == '=') else { continue };
        if !line[..at].eq_ignore_ascii_case("host") {
            continue;
        }
        let names = line[at..].trim_start_matches(|c: char| c.is_whitespace() || c == '=');
        for name in names.split_whitespace().map(|w| w.trim_matches('"')) {
            if check_server(name).is_ok() && !found.iter().any(|f| f == name) && found.len() < 200 {
                found.push(name.to_string());
            }
        }
    }
    found
}

/// What the agent is told of the server its work is on.
pub fn server_note(server: &str) -> String {
    format!(
        "(This work is on the person's own server, which their SSH settings on this computer know as {server}. \
Run each command there from a terminal here with: ssh {server} \"<command>\", and copy files with scp. \
The files and programs meant are the ones on that server, unless they say otherwise. \
Do not change their SSH settings, keys or known hosts. When it asks for a password, a passphrase or whether to trust the server, hand over to the person.)"
    )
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

pub fn all() -> Result<Vec<Space>> {
    load()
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
    next.server = next.server.trim().to_string();
    if next.name.is_empty() {
        bail!("a space needs a name");
    }
    if !next.server.is_empty() {
        check_server(&next.server)?;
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

/// The name, or the first of "name 2", "name 3"... nobody has.
fn free_name(name: &str) -> Result<String> {
    let taken: Vec<String> = load()?.iter().map(|s| s.name.to_lowercase()).collect();
    let name: String = name.trim().chars().take(50).collect();
    let mut tries = std::iter::once(name.clone()).chain((2..).map(|n| format!("{name} {n}")));
    tries.find(|n| !taken.contains(&n.to_lowercase())).ok_or_else(|| anyhow!("no name is free"))
}

/// One brought from a file. Its folder and its browser identity are of the
/// computer it came from: they are chosen again here.
pub fn bring_in(space: Space) -> Result<Space> {
    let name = if space.name.trim().is_empty() { bail!("the file names no space") } else { free_name(&space.name)? };
    put(Space { name, connectors: space.connectors, server: space.server, ..Space::default() }, false)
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
    fn a_server_is_a_name_and_nothing_else() {
        let config = "Host web db-1 *.lan !x\n  HostName 10.0.0.2\nhost=build\nMatch all\nHost -oProxyCommand=x\n";
        assert_eq!(servers_in(config), ["web", "db-1", "build"]);
        for bad in ["", "-oProxyCommand=calc", "a b", "a;b", "$(x)", "a\"b", "a`b", "a|b"] {
            assert!(check_server(bad).is_err(), "{bad}");
        }
        assert!(check_server("me@host.example.com").is_ok());
        assert!(server_note("web").contains("ssh web \"<command>\""));
    }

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
