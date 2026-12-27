//! Replacing the background service an earlier version left running.
//!
//! The service outlives the window, and so outlives an upgrade: the new
//! client would keep talking to the old program until the computer restarts.
//! It is replaced when that interrupts nothing. A run in progress is never
//! cut off; a terminal somebody left open is closed only when they say so.
//!
//! What it cannot see: an agent session another program started directly over
//! MCP, outside the task list. No released service lists those.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{pid_alive, Discovery};

const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a running service is in the middle of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Work {
    /// Task runs in progress, those waiting for an answer included.
    pub runs: usize,
    /// Open terminals.
    pub terminals: usize,
}

impl Work {
    /// Whether the service may be stopped now. `close_terminals`: the person
    /// said the open ones may go.
    pub fn may_stop(self, close_terminals: bool) -> bool {
        self.runs == 0 && (self.terminals == 0 || close_terminals)
    }
}

/// `1.2.3`, with or without a leading `v`. Anything else is not a version.
pub fn parse_version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let version = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    parts.next().is_none().then_some(version)
}

/// Whether `running` is a version before `ours`. Never true for something
/// unreadable, or newer: an older client leaves a newer service alone.
pub fn is_older(running: &str, ours: &str) -> bool {
    matches!((parse_version(running), parse_version(ours)), (Some(a), Some(b)) if a < b)
}

/// Whether the running service is from an earlier Nissewyn: an earlier
/// runtime, or the same runtime started by an earlier client.
pub fn outdated(found: &Discovery) -> bool {
    is_older(&found.product_version, unterm_protocol::PRODUCT_VERSION)
        || started_by(found.pid).is_some_and(|client| is_older(&client, CLIENT_VERSION))
}

fn note_path() -> Option<PathBuf> {
    Some(unterm_protocol::core_state_dir()?.join("started-by.json"))
}

/// The client version that started service `pid`, if one noted it.
fn started_by(pid: u32) -> Option<String> {
    let note: Value = serde_json::from_slice(&std::fs::read(note_path()?).ok()?).ok()?;
    (note["pid"].as_u64() == Some(u64::from(pid))).then(|| note["client"].as_str().map(str::to_string))?
}

/// Note that this client started service `pid`.
pub fn note_started(pid: u32) {
    if let Some(path) = note_path() {
        let _ = std::fs::write(path, json!({"pid": pid, "client": CLIENT_VERSION}).to_string());
    }
}

/// What the service is doing. `None` when it does not say, which is no
/// permission to stop it.
pub fn work(found: &Discovery) -> Option<Work> {
    let port = found.http_port?;
    Some(Work {
        runs: running_runs(&get_json(port, &found.token, "/api/console/tasks")?)?,
        terminals: get_json(port, &found.token, "/api/console/terminals")?["sessions"].as_array()?.len(),
    })
}

fn running_runs(list: &Value) -> Option<usize> {
    let mut running = 0;
    for task in list["tasks"].as_array()? {
        running += task["runs"].as_array()?.iter().filter(|run| run["state"] == "running").count();
    }
    Some(running)
}

/// One authenticated GET of the console's API. The service answers with a
/// plain body and closes the connection.
fn get_json(port: u16, token: &str, path: &str) -> Option<Value> {
    let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(800)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n").ok()?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).ok()?;
    let body = answer.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    answer.starts_with(b"HTTP/1.1 200").then(|| serde_json::from_slice(&answer[body..]).ok())?
}

/// Have the service take back the address on the person's Tailscale network,
/// if it put one there.
#[cfg(windows)]
pub fn end_away(found: &Discovery) {
    let Some(port) = found.http_port else { return };
    if get_json(port, &found.token, "/api/remote/away").is_none_or(|away| away["on"] != true) {
        return;
    }
    let body = r#"{"on":false}"#;
    let ask = || -> std::io::Result<()> {
        let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(800))?;
        stream.set_read_timeout(Some(Duration::from_secs(25)))?;
        write!(
            stream,
            "POST /api/remote/away HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            found.token,
            body.len()
        )?;
        stream.read_to_end(&mut Vec::new()).map(|_| ())
    };
    if let Err(error) = ask() {
        eprintln!("nissewyn: the address on Tailscale stays: {error}");
    }
}

/// Ask the service to stop and wait until its process is gone.
pub fn stop(found: &Discovery) -> Result<(), String> {
    const FAILED: &str = "The previous background service did not stop.";
    let ask = || -> std::io::Result<Value> {
        let address: SocketAddr = found.endpoint.parse().map_err(std::io::Error::other)?;
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(800))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let request = json!({"id": "upgrade", "method": "core.shutdown", "token": found.token, "params": {}});
        writeln!(stream, "{request}")?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    let answer = ask().map_err(|e| format!("{FAILED} {e}"))?;
    if answer["result"]["status"] != "stopping" {
        return Err(format!("{FAILED} {}", answer["error"]["message"].as_str().unwrap_or_default()));
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while pid_alive(found.pid) {
        if Instant::now() >= deadline {
            return Err(FAILED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_earlier_version_is_outdated() {
        assert!(is_older("0.72.0", "0.76.2"));
        assert!(is_older("0.9.9", "0.10.0"), "compared as numbers");
        assert!(!is_older("0.76.2", "0.76.2"));
        assert!(!is_older("0.77.0", "0.76.2"), "a newer service is left alone");
        assert!(!is_older("", "0.76.2"));
        assert_eq!(parse_version("v0.1.8"), Some([0, 1, 8]));
        for odd in ["0.1", "0.1.8.1", "0.1.8-beta", "0.1.x", "latest"] {
            assert_eq!(parse_version(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_run_in_progress_is_never_cut_off_and_terminals_only_when_allowed() {
        assert!(Work::default().may_stop(false));
        assert!(!Work { runs: 1, terminals: 0 }.may_stop(true));
        assert!(!Work { runs: 0, terminals: 1 }.may_stop(false));
        assert!(Work { runs: 0, terminals: 1 }.may_stop(true));
    }

    #[test]
    fn running_runs_are_counted_and_an_unknown_answer_is_not_idle() {
        let list = json!({"tasks": [
            {"runs": [{"state": "running"}, {"state": "succeeded"}]},
            {"runs": []},
            {"runs": [{"state": "running"}]},
        ]});
        assert_eq!(running_runs(&list), Some(2));
        assert_eq!(running_runs(&json!({"tasks": []})), Some(0));
        assert_eq!(running_runs(&json!({"error": "no"})), None);
        assert_eq!(running_runs(&json!({"tasks": [{}]})), None);
    }
}
