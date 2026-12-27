//! Reaching this computer from away over the person's own Tailscale network,
//! at an HTTPS address their phone trusts.
//!
//! The phone page already answers on the Tailscale address over plain HTTP.
//! A browser only lets a page install itself and receive notifications when
//! it came over HTTPS, and Tailscale can provide that: `tailscale serve`
//! puts the page behind a certificate for this computer's own name.
//!
//! - Only devices in the person's Tailscale network can open it. The port is
//!   one Tailscale does not offer to the open internet ("Funnel" has 443,
//!   8443 and 10000), and the gateway refuses such calls besides.
//! - It is off until the person turns it on. The certificate puts the
//!   computer's name in a public log; the panel says so first.
//! - Whatever else the person serves with Tailscale is left alone.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use crate::server::Response;

pub const AWAY_PORT: u16 = 19891;

/// Where the address in use is remembered, so that showing a pairing code
/// does not have to ask Tailscale each time.
const KEPT: &str = "away.json";

fn cli() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("UNTERM_TAILSCALE_CLI").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    #[cfg(windows)]
    let places = [r"C:\Program Files\Tailscale\tailscale.exe"];
    #[cfg(target_os = "macos")]
    let places = [
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    let places = ["/usr/bin/tailscale", "/usr/local/bin/tailscale", "/usr/sbin/tailscale"];
    places.iter().map(PathBuf::from).find(|p| p.is_file())
}

struct Said {
    ok: bool,
    text: String,
    /// It waits for the person to agree on this page.
    link: Option<String>,
}

/// Run it and hear what it says. It stays running while it waits for the
/// person to allow something on a page: then the page is the answer.
fn ask(cli: &PathBuf, args: &[&str], wait: Duration) -> Result<Said> {
    let mut command = Command::new(cli);
    // The Mac app is the command line tool too, when told so.
    command.args(args).env("TAILSCALE_BE_CLI", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().map_err(|e| anyhow!("Tailscale could not be asked: {e}"))?;
    let heard = Arc::new(Mutex::new(Vec::<u8>::new()));
    let listen = |mut from: Box<dyn Read + Send>| {
        let heard = Arc::clone(&heard);
        std::thread::spawn(move || {
            let mut part = [0u8; 4096];
            while let Ok(n @ 1..) = from.read(&mut part) {
                heard.lock().unwrap().extend_from_slice(&part[..n]);
            }
        })
    };
    let ears = [listen(Box::new(child.stdout.take().unwrap())), listen(Box::new(child.stderr.take().unwrap()))];
    let text = || String::from_utf8_lossy(&heard.lock().unwrap()).trim().to_string();
    let since = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            for ear in ears {
                let _ = ear.join();
            }
            let text = text();
            return Ok(Said { ok: status.success(), link: consent_link(&text), text });
        }
        if let Some(link) = consent_link(&text()) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Said { ok: false, text: text(), link: Some(link) });
        }
        if since.elapsed() > wait {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Tailscale did not answer in time");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The page of Tailscale's own on which the person allows it.
fn consent_link(text: &str) -> Option<String> {
    text.split_whitespace().find(|word| word.starts_with("https://login.tailscale.com/")).map(str::to_string)
}

/// What the two answers of Tailscale mean here.
fn read(status: &Value, serving: &Value, gateway: u16) -> Value {
    let state = match status["BackendState"].as_str().unwrap_or_default() {
        "Running" => "ready",
        "NeedsLogin" | "NoState" | "NeedsMachineAuth" => "signed_out",
        _ => "stopped",
    };
    let name = status["Self"]["DNSName"].as_str().unwrap_or_default().trim_end_matches('.').to_string();
    let phones = status["Peer"].as_object().map_or(0, |peers| {
        peers.values().filter(|p| matches!(p["OS"].as_str(), Some("iOS" | "android"))).count()
    });
    let here = format!("{name}:{AWAY_PORT}");
    let target = serving["Web"][&here]["Handlers"]["/"]["Proxy"].as_str();
    let ours = target.is_some_and(|t| {
        let t = t.trim_end_matches('/');
        t == format!("http://127.0.0.1:{gateway}") || t == format!("http://localhost:{gateway}")
    });
    let port_used = !serving["TCP"][AWAY_PORT.to_string()].is_null();
    json!({
        "state": state,
        "phones": phones,
        "https": status["CertDomains"].as_array().is_some_and(|d| !d.is_empty()),
        "on": state == "ready" && !name.is_empty() && ours,
        // Someone else's: not ours to replace.
        "taken": port_used && !ours,
        "name": name,
        "url": if ours && !name.is_empty() { json!(format!("https://{here}")) } else { Value::Null },
    })
}

fn look() -> Result<Value> {
    let Some(cli) = cli() else {
        return Ok(json!({"state": "missing", "phones": 0, "https": false, "on": false, "taken": false, "name": "", "url": null}));
    };
    let wait = Duration::from_secs(10);
    let (status, serving) = std::thread::scope(|s| {
        let status = s.spawn(|| ask(&cli, &["status", "--json"], wait));
        let serving = s.spawn(|| ask(&cli, &["serve", "status", "--json"], wait));
        (status.join().unwrap(), serving.join().unwrap())
    });
    // Signed out, `status` says so in its answer; without the service
    // running there is no answer to read.
    let parse = |said: Result<Said>| said.ok().and_then(|s| serde_json::from_str::<Value>(&s.text).ok()).unwrap_or(Value::Null);
    Ok(read(&parse(status), &parse(serving), crate::remote::gateway_port()))
}

fn keep(seen: &Value) {
    let path = crate::remote::remote_dir().join(KEPT);
    if seen["on"] == true {
        let _ = std::fs::write(path, json!({"url": seen["url"]}).to_string());
    } else {
        let _ = std::fs::remove_file(path);
    }
}

/// The address a phone away from home opens, when that is on.
pub(crate) fn address() -> Option<String> {
    let kept = std::fs::read(crate::remote::remote_dir().join(KEPT)).ok()?;
    serde_json::from_slice::<Value>(&kept).ok()?["url"].as_str().map(str::to_string)
}

pub(crate) fn status() -> Result<Value> {
    let seen = look()?;
    keep(&seen);
    Ok(seen)
}

fn turn_on() -> Result<Value> {
    let cli = cli().ok_or_else(|| anyhow!("[no_tailscale] Tailscale is not installed on this computer"))?;
    let seen = look()?;
    if seen["on"] == true {
        return status();
    }
    if seen["state"] != "ready" {
        bail!("[tailscale_not_ready] Tailscale is not connected: open it and sign in");
    }
    if seen["taken"] == true {
        bail!("[port_taken] Tailscale already serves something else on port {AWAY_PORT}");
    }
    let https = format!("--https={AWAY_PORT}");
    let target = format!("http://127.0.0.1:{}", crate::remote::gateway_port());
    let said = ask(&cli, &["serve", "--bg", &https, &target], Duration::from_secs(40))?;
    let mut seen = status()?;
    if seen["on"] != true {
        match said.link {
            Some(link) => seen["allow_at"] = json!(link),
            None => bail!("[tailscale_said] {}", short(&said.text)),
        }
    }
    Ok(seen)
}

/// Stop serving. Only what was put there from here.
pub(crate) fn turn_off() -> Result<Value> {
    let Some(cli) = cli() else { return status() };
    if look()?["on"] == true {
        let https = format!("--https={AWAY_PORT}");
        let said = ask(&cli, &["serve", &https, "off"], Duration::from_secs(20))?;
        if !said.ok {
            bail!("[tailscale_said] {}", short(&said.text));
        }
    }
    status()
}

fn short(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).take(4).collect::<Vec<_>>().join(" ").chars().take(400).collect()
}

fn answer(result: Result<Value>) -> Response {
    match result {
        Ok(value) => Response::ok_json(value),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

/// GET /api/remote/away
pub(crate) fn api_status() -> Response {
    answer(status())
}

/// POST /api/remote/away `{on}`: a person's choice, made on this computer.
pub(crate) fn api_set(body: &[u8]) -> Response {
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    match body["on"].as_bool() {
        Some(true) => {
            if let Err(e) = crate::remote::set_enabled(true, None) {
                return answer(Err(e));
            }
            answer(turn_on())
        }
        Some(false) => answer(turn_off()),
        None => Response::err(400, "Bad Request", "on is required: true or false"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_with(state: &str) -> Value {
        json!({
            "BackendState": state,
            "Self": {"DNSName": "desk.tail1234.ts.net."},
            "CertDomains": ["desk.tail1234.ts.net"],
            "Peer": {"a": {"OS": "iOS"}, "b": {"OS": "windows"}, "c": {"OS": "android"}},
        })
    }

    fn serving(target: &str) -> Value {
        json!({
            "TCP": {"19891": {"HTTPS": true}},
            "Web": {"desk.tail1234.ts.net:19891": {"Handlers": {"/": {"Proxy": target}}}},
        })
    }

    #[test]
    fn what_tailscale_says_is_read_for_what_it_means_here() {
        let off = read(&status_with("Running"), &json!({}), 19890);
        assert_eq!((&off["state"], &off["on"], &off["taken"], &off["phones"]), (&json!("ready"), &json!(false), &json!(false), &json!(2)));
        assert_eq!(off["url"], Value::Null);

        let on = read(&status_with("Running"), &serving("http://127.0.0.1:19890"), 19890);
        assert_eq!((&on["on"], &on["url"]), (&json!(true), &json!("https://desk.tail1234.ts.net:19891")));

        // Something of the person's own on that port is not ours.
        let theirs = read(&status_with("Running"), &serving("http://127.0.0.1:3000"), 19890);
        assert_eq!((&theirs["on"], &theirs["taken"], &theirs["url"]), (&json!(false), &json!(true), &Value::Null));

        assert_eq!(read(&status_with("NeedsLogin"), &Value::Null, 19890)["state"], "signed_out");
        assert_eq!(read(&status_with("Stopped"), &serving("http://127.0.0.1:19890"), 19890)["on"], false);
        assert_eq!(read(&Value::Null, &Value::Null, 19890)["state"], "stopped");
    }

    #[test]
    fn only_tailscales_own_page_is_shown_to_the_person() {
        let said = "Serve is not enabled on your tailnet.\nTo enable, visit:\n\n         https://login.tailscale.com/f/serve?node=abc\n";
        assert_eq!(consent_link(said).as_deref(), Some("https://login.tailscale.com/f/serve?node=abc"));
        assert_eq!(consent_link("see https://login.tailscale.com.evil.example/f"), None);
        assert_eq!(consent_link("Available within your tailnet:\nhttps://desk.tail1234.ts.net:19891/"), None);
    }
}
