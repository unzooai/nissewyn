//! GitHub through the GitHub CLI (`gh`): the accounts it is signed in to, and
//! signing in to another. `gh` keeps the keys; this asks it for one when one
//! is needed and never writes it down.

use super::attempt::{self, Attempt};
use crate::dev_work::kill_tree;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const HOST: &str = "github.com";
const ANSWER: Duration = Duration::from_secs(30);
/// How long a key is used before `gh` is asked again: long enough not to
/// start a program for every request, short enough to notice a sign-out.
const REUSE: Duration = Duration::from_secs(120);
/// GitHub's one-time code is good for 15 minutes.
const SIGN_IN: Duration = Duration::from_secs(15 * 60);

/// `gh`, also where an installer put it after this service had started: the
/// service's own PATH is from before.
pub(super) fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "gh.exe" } else { "gh" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if cfg!(windows) {
        for (root, below) in [("ProgramFiles", "GitHub CLI"), ("LOCALAPPDATA", r"Microsoft\WinGet\Links")] {
            dirs.extend(std::env::var_os(root).map(|r| PathBuf::from(r).join(below)));
        }
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// The accounts `gh` itself keeps, not a key somebody put in the environment.
fn gh(args: &[&str]) -> Result<Command, String> {
    let mut command = Command::new(program().ok_or("the GitHub CLI (gh) is not installed")?);
    command.args(args).env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1").env("GH_NO_UPDATE_NOTIFIER", "1");
    for name in ["GH_TOKEN", "GITHUB_TOKEN", "GH_HOST", "GH_DEBUG"] {
        command.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    Ok(command)
}

/// Run `gh` and read what it says. Through pipes, never a file: one of the
/// things it says is a key.
fn ask(args: &[&str]) -> Result<(bool, String, String), String> {
    let mut child = gh(args)?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("starting the GitHub CLI: {e}"))?;
    fn read(from: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut from) = from {
                let _ = from.read_to_end(&mut bytes);
            }
            let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        rx
    }
    let (out, err) = (read(child.stdout.take()), read(child.stderr.take()));
    let started = Instant::now();
    let ok = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status.success();
        }
        if started.elapsed() > ANSWER {
            kill_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Err("the GitHub CLI did not answer in time".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let said = |rx: std::sync::mpsc::Receiver<String>| rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    Ok((ok, said(out), said(err)))
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Account {
    pub login: String,
    pub active: bool,
    /// GitHub still takes its key.
    pub works: bool,
}

/// `gh auth status` as people read it: the form every version with more than
/// one account writes.
fn read_status(text: &str) -> Vec<Account> {
    let mut found: Vec<Account> = Vec::new();
    for line in text.lines().map(str::trim) {
        let (works, rest) = if let Some((_, rest)) = line.split_once("Logged in to github.com account ") {
            (true, rest)
        } else if let Some((_, rest)) = line.split_once("to github.com account ") {
            (false, rest)
        } else {
            if line.ends_with("Active account: true") {
                if let Some(last) = found.last_mut() {
                    last.active = true;
                }
            }
            continue;
        };
        let login: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
        if is_login(&login) && !found.iter().any(|a| a.login == login) {
            found.push(Account { login, active: false, works });
        }
    }
    found
}

pub(super) fn accounts() -> Result<Vec<Account>, String> {
    // Exits with an error when one account's key no longer works; the others
    // are listed all the same.
    let (_, out, err) = ask(&["auth", "status", "--hostname", HOST])?;
    Ok(read_status(&format!("{out}\n{err}")))
}

/// A GitHub user name: it goes on a command line.
pub(crate) fn is_login(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && !text.starts_with('-') && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

static KEYS: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);

/// The key of `account`. `stale`: GitHub just refused this one.
pub(super) fn key(account: &str, stale: Option<&str>) -> Result<String, String> {
    if !is_login(account) {
        return Err("not a GitHub account".into());
    }
    let mut keys = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let keys = keys.get_or_insert_with(HashMap::new);
    if let Some((key, at)) = keys.get(account) {
        if at.elapsed() < REUSE && stale != Some(key.as_str()) {
            return Ok(key.clone());
        }
    }
    keys.remove(account);
    let (ok, out, _) = ask(&["auth", "token", "--hostname", HOST, "--user", account])?;
    let key = out.trim().to_string();
    if !ok || key.is_empty() {
        return Err(format!("the GitHub CLI is not signed in as {account}; sign in again in Settings › Connectors"));
    }
    keys.insert(account.to_string(), (key.clone(), Instant::now()));
    Ok(key)
}

/// What to type to install it here, where there is a package manager to do it.
pub(super) fn install_command() -> Option<&'static str> {
    if cfg!(windows) {
        super::on_path("winget").then_some("winget install --id GitHub.cli --exact --source winget")
    } else if cfg!(target_os = "macos") {
        (super::on_path("brew") || PathBuf::from("/opt/homebrew/bin/brew").is_file()).then_some("brew install gh")
    } else {
        None
    }
}

pub(super) fn view() -> Value {
    let installed = program().is_some();
    let (accounts, problem) = match installed.then(accounts) {
        Some(Ok(list)) => (list, None),
        Some(Err(problem)) => (Vec::new(), Some(problem)),
        None => (Vec::new(), None),
    };
    json!({
        "installed": installed,
        "can_install": !installed && install_command().is_some(),
        "install_url": "https://cli.github.com",
        "accounts": accounts.iter().map(|a| json!({"login": a.login, "active": a.active, "works": a.works})).collect::<Vec<_>>(),
        "problem": problem,
    })
}

/// The one-time code in a line `gh` wrote: `… one-time code: 1A2B-3C4D`.
fn code_in(line: &str) -> Option<String> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|w| {
            w.len() == 9 && w.as_bytes()[4] == b'-' && w.chars().all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_uppercase())
        })
        .map(str::to_string)
}

/// Sign in to an account: `gh` asks GitHub for a one-time code, the person
/// types it in their browser. `done` gets the account.
pub(super) fn sign_in(done: impl FnOnce(&str) -> Result<Vec<String>, String> + Send + 'static) -> Result<Attempt, String> {
    let before = accounts()?;
    let mut child = gh(&["auth", "login", "--hostname", HOST, "--git-protocol", "https", "--skip-ssh-key", "--web"])?
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("starting the GitHub CLI: {e}"))?;
    let said = child.stderr.take().ok_or("no output")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(said).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    let mut heard = String::new();
    let started = Instant::now();
    let code = loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                heard.push_str(&line);
                heard.push('\n');
                if let Some(code) = code_in(&line) {
                    break code;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if started.elapsed() < ANSWER => {}
            Err(_) => {
                kill_tree(child.id());
                let _ = child.kill();
                let _ = child.wait();
                let why = heard.trim();
                return Err(if why.is_empty() { "GitHub could not be reached".into() } else { why.chars().take(300).collect() });
            }
        }
    };
    let attempt = attempt::begin("github", "https://github.com/login/device", &code);
    let mine = attempt.clone();
    std::thread::spawn(move || {
        let outcome = (|| {
            let ok = loop {
                if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                    break status.success();
                }
                let late = started.elapsed() > SIGN_IN;
                if late || !mine.is_current() {
                    kill_tree(child.id());
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(if late { "timeout".to_string() } else { "cancelled".to_string() });
                }
                std::thread::sleep(Duration::from_millis(300));
            };
            while let Ok(line) = rx.recv_timeout(Duration::from_millis(500)) {
                heard.push_str(&line);
                heard.push('\n');
            }
            if !ok {
                return Err(heard.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("not signed in").trim().chars().take(300).collect());
            }
            // The one just signed in to is the active one now.
            let login = accounts()?.into_iter().find(|a| a.active).map(|a| a.login).ok_or("not signed in")?;
            if let Some(was) = before.iter().find(|a| a.active && a.login != login) {
                // This was for Nissewyn: the person's own commands go on as before.
                let _ = ask(&["auth", "switch", "--hostname", HOST, "--user", &was.login]);
            }
            if heard.contains("plain text") && !before.iter().any(|a| a.login == login) {
                let _ = ask(&["auth", "logout", "--hostname", HOST, "--user", &login]);
                return Err("this computer has no credential store to keep the sign-in in".into());
            }
            KEYS.lock().unwrap_or_else(|e| e.into_inner()).take();
            mine.checking();
            done(&login)
        })();
        mine.finish(outcome);
    });
    Ok(attempt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_read_from_what_gh_says() {
        let text = "github.com\n  ✓ Logged in to github.com account one (keyring)\n  - Active account: true\n  - Git operations protocol: https\n\n  \
            X Failed to log in to github.com account two (keyring)\n  - Active account: false\n  - The token in keyring is invalid.\n";
        let found = read_status(text);
        let brief: Vec<(&str, bool, bool)> = found.iter().map(|a| (a.login.as_str(), a.active, a.works)).collect();
        assert_eq!(brief, [("one", true, true), ("two", false, false)]);
        assert!(read_status("You are not logged into any GitHub hosts. To log in, run: gh auth login").is_empty());
    }

    #[test]
    fn the_one_time_code_is_found_and_nothing_else() {
        assert_eq!(code_in("! First copy your one-time code: 1A2B-3C4D").as_deref(), Some("1A2B-3C4D"));
        assert_eq!(code_in("Open this URL to continue in your web browser: https://github.com/login/device"), None);
    }

    #[test]
    fn only_a_login_goes_on_the_command_line() {
        assert!(is_login("unzoo-ai") && is_login("name_company"));
        assert!(!is_login("--show-token") && !is_login("a b") && !is_login(""));
    }
}
