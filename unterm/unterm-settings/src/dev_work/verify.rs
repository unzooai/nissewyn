//! Trying a change on the person's other computers, over SSH: the commit's
//! files go over as an archive, the command runs there, and its exit code is
//! the answer. One piece of work on a computer at a time.

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use super::{exec_from, git, state, TEST_LIMIT};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub name: String,
    /// `user@host`, or a name in the person's SSH settings.
    pub ssh: String,
    /// mac | linux | windows
    #[serde(default)]
    pub os: String,
    pub command: String,
    /// Off: a computer that is not reachable is said, not waited for.
    #[serde(default)]
    pub required: bool,
}

/// What `ssh` may be given as a destination. Never an option.
/// Supports comma-separated fallback hosts (e.g. `Alex@DESKTOP.local, win11, Alex@192.168.5.104`).
pub(super) fn address_ok(ssh: &str) -> bool {
    let parts: Vec<&str> = ssh.split(',').map(str::trim).collect();
    !parts.is_empty()
        && parts.iter().all(|part| {
            !part.is_empty() && !part.starts_with('-') && part.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:[]".contains(c))
        })
}

/// Candidate SSH destinations listed in `host.ssh` (comma-separated).
fn candidates(ssh: &str) -> Vec<&str> {
    ssh.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
}

/// Probe candidate hosts in order with a short timeout and return the first
/// reachable one, or the only candidate if just one was configured.
fn pick_target(host: &Host) -> Result<String> {
    let list = candidates(&host.ssh);
    if list.is_empty() {
        bail!("not an SSH address: {}", host.ssh);
    }
    if list.len() == 1 {
        return Ok(list[0].to_string());
    }
    let bin = std::env::var("UNTERM_SSH").unwrap_or_else(|_| "ssh".into());
    for cand in &list {
        let mut probe = Command::new(&bin);
        probe.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-T", cand, "exit 0"]);
        if exec_from(probe, None, Duration::from_secs(10)).is_ok_and(|r| r.ok) {
            return Ok((*cand).to_string());
        }
    }
    bail!("none of the configured hosts answered: {}", list.join(", "))
}

/// Held while a computer (or anything there is only one of) is in use.
pub(super) struct Lease(String);

fn leases() -> &'static (Mutex<HashSet<String>>, Condvar) {
    static LEASES: OnceLock<(Mutex<HashSet<String>>, Condvar)> = OnceLock::new();
    LEASES.get_or_init(Default::default)
}

pub(super) fn lease(what: &str, wait: Duration) -> Result<Lease> {
    let (lock, freed) = leases();
    let held = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (mut held, out) = freed.wait_timeout_while(held, wait, |h| h.contains(what)).unwrap_or_else(|e| e.into_inner());
    if out.timed_out() {
        bail!("{what} is still in use by other work");
    }
    held.insert(what.to_string());
    Ok(Lease(what.to_string()))
}

impl Drop for Lease {
    fn drop(&mut self) {
        let (lock, freed) = leases();
        lock.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
        freed.notify_all();
    }
}

fn ssh(target: &str, words: &str) -> Command {
    let mut command = Command::new(std::env::var("UNTERM_SSH").unwrap_or_else(|_| "ssh".into()));
    command.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=15", "-o", "ServerAliveInterval=20", "-T", target, words]);
    command
}

/// What unpacks the archive there and runs the command in it. On Windows the
/// words reach `cmd`, whichever shell its SSH server hands them to.
fn there(host: &Host, item: &str, unpack: bool) -> String {
    let folder = format!("nissewyn-verify/{item}");
    if host.os == "windows" {
        let folder = folder.replace('/', "\\");
        let at = format!("\"%USERPROFILE%\\{folder}\"");
        if unpack {
            format!("cmd /d /c \"(if exist {at} rmdir /s /q {at}) & mkdir {at} && cd /d {at} && tar -xf -\"")
        } else {
            format!("cmd /d /c \"cd /d {at} && {}\"", host.command)
        }
    } else if unpack {
        format!("rm -rf \"$HOME/{folder}\" && mkdir -p \"$HOME/{folder}\" && tar -xf - -C \"$HOME/{folder}\"")
    } else {
        // A login shell, for the tools a person's own terminal finds.
        format!("cd \"$HOME/{folder}\" && exec \"${{SHELL:-sh}}\" -lc '{}'", host.command.replace('\'', "'\\''"))
    }
}

/// Run the host's command on `commit`. An error is about reaching it; a
/// command that fails there is an answer.
pub(super) fn on(host: &Host, dir: &Path, commit: &str, item: &str) -> Result<(bool, String)> {
    if !address_ok(&host.ssh) {
        bail!("not an SSH address: {}", host.ssh);
    }
    let target = pick_target(host)?;
    let _one_at_a_time = lease(&format!("host:{target}"), Duration::from_secs(60 * 60))?;
    let archive = state("dev/tmp")?.join(format!("{item}-{}.tar", super::short_id()));
    if let Some(parent) = archive.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let sent = (|| -> Result<()> {
        git(dir, &["archive", "--format=tar", "-o", &archive.display().to_string(), commit])?;
        let ran = exec_from(ssh(&target, &there(host, item, true)), Some(std::fs::File::open(&archive)?), Duration::from_secs(20 * 60))?;
        if !ran.ok {
            bail!("{}", super::clip(ran.err.trim(), 500));
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&archive);
    sent?;
    let ran = exec_from(ssh(&target, &there(host, item, false)), None, TEST_LIMIT)?;
    // 255 is ssh's own: the line dropped.
    if ran.code == Some(255) {
        bail!("{}", super::clip(ran.err.trim(), 500));
    }
    Ok((ran.ok, combine_output(&ran.out, &ran.err, ran.timed_out)))
}

/// Keep the tails of stdout and stderr separately so verbose build progress on
/// stderr (e.g. hundreds of `Compiling …` lines) never crowds out test failure
/// diagnostics written to stdout.
fn combine_output(out: &str, err: &str, timed_out: bool) -> String {
    let out = out.trim();
    let err = err.trim();
    let mut said = match (out.is_empty(), err.is_empty()) {
        (true, true) => String::new(),
        (false, true) => super::tail(out, 6_000),
        (true, false) => super::tail(err, 6_000),
        (false, false) => format!("{}\n--- stderr ---\n{}", super::tail(out, 3_800), super::tail(err, 2_000)),
    };
    if timed_out {
        said.push_str(&format!("\n(stopped after {} minutes)", TEST_LIMIT.as_secs() / 60));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_address_is_given_to_ssh_and_a_computer_has_one_user_at_a_time() {
        assert!(address_ok("me@192.0.2.1") && address_ok("win-box") && address_ok("me@[::1]"));
        assert!(address_ok("Alex@DESKTOP.local, win11, Alex@192.168.5.104"));
        assert_eq!(candidates("Alex@DESKTOP.local, win11"), vec!["Alex@DESKTOP.local", "win11"]);
        for wrong in ["", "-oProxyCommand=x", "a b", "a;b", "$(x)", "win11, -oBad=1", "win11, "] {
            assert!(!address_ok(wrong), "{wrong}");
        }
        let first = lease("host:x", Duration::from_millis(10)).unwrap();
        assert!(lease("host:x", Duration::from_millis(30)).is_err());
        drop(first);
        assert!(lease("host:x", Duration::from_millis(30)).is_ok());
    }

    #[test]
    fn the_words_there_fit_its_system() {
        let host = |os: &str| Host { os: os.into(), command: "echo 'hi'".into(), ..Host::default() };
        assert!(there(&host("linux"), "a1", false).contains(r"-lc 'echo '\''hi'\'''"));
        let windows = there(&host("windows"), "a1", true);
        assert!(windows.starts_with("cmd /d /c") && windows.contains(r"%USERPROFILE%\nissewyn-verify\a1"));
        assert!(!windows.to_lowercase().contains("encodedcommand"));
    }

    #[test]
    fn combine_output_preserves_stdout_failures_under_heavy_stderr() {
        let stdout = "running 371 tests\nwebdav_sync::tests::broken --- FAILED\ntest result: FAILED. 370 passed; 1 failed";
        let stderr = (0..400).map(|i| format!("   Compiling crate-{i} v0.1.0")).collect::<Vec<_>>().join("\n");
        let combined = combine_output(stdout, &stderr, false);
        assert!(combined.contains("webdav_sync::tests::broken --- FAILED"), "stdout failure must survive heavy stderr: {combined}");
        assert!(combined.contains("Compiling crate-399"), "stderr tail still present");
        assert!(combined.len() <= 6_100, "bounded size: {}", combined.len());
    }
}
