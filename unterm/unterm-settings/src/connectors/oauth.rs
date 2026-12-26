//! Signing in to a hosted MCP server in the person's own browser, the way
//! the MCP authorization specification lays out: the server says who signs
//! people in, this registers itself there, and the answer comes back to a
//! port on this computer. No server of ours is involved.
//!
//! What comes back (a short-lived key and the means to renew it) goes in the
//! system credential store. Several programs use it at once, the service and
//! one bridge per agent, and a renewal ends the key before it: renewing is
//! done by one at a time, under a lock file.

use super::attempt::{self, Attempt};
use super::{is_allowed_connector_url, keep, kept, server_name};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SIGN_IN: Duration = Duration::from_secs(10 * 60);
/// Renew this long before the end: a request takes time too.
const MARGIN: i64 = 60;

/// What signing in gave.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Grant {
    access: String,
    #[serde(default)]
    refresh: Option<String>,
    /// When `access` ends, in seconds since 1970.
    #[serde(default)]
    until: Option<i64>,
    client: Client,
    token_url: String,
    #[serde(default)]
    revoke_url: Option<String>,
    resource: String,
}

/// What the service calls this program, from registering.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Client {
    id: String,
    #[serde(default)]
    secret: Option<String>,
    /// The secret goes in a header rather than the form.
    #[serde(default)]
    basic: bool,
}

/// Who signs people in for a server, and how.
#[derive(Clone, Debug, PartialEq)]
struct Plan {
    issuer: String,
    says_issuer: bool,
    authorize: String,
    token: String,
    register: String,
    revoke: Option<String>,
    resource: String,
    scope: String,
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        // A key must not follow a redirect somewhere else.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

// ---- finding out how ----------------------------------------------------

/// `name="value"` in a `WWW-Authenticate` header.
fn parameter(header: &str, name: &str) -> Option<String> {
    let lower = header.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&format!("{name}=")) {
        let at = from + at;
        from = at + name.len() + 1;
        if at > 0 && !matches!(lower.as_bytes()[at - 1], b' ' | b',' | b'\t') {
            continue;
        }
        let rest = &header[from..];
        let value = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next(),
            None => rest.split([',', ' ']).next(),
        };
        return value.map(str::to_string).filter(|v| !v.is_empty());
    }
    None
}

fn origin(url: &reqwest::Url) -> String {
    url.origin().ascii_serialization()
}

/// `/.well-known/<name>` of an address that may have a path.
fn well_known(url: &reqwest::Url, name: &str) -> String {
    format!("{}/.well-known/{name}{}", origin(url), url.path().trim_end_matches('/'))
}

fn read_json(http: &reqwest::blocking::Client, url: &str) -> Option<Value> {
    if !is_allowed_connector_url(url) {
        return None;
    }
    let answer = http.get(url).header("Accept", "application/json").send().ok()?;
    answer.status().is_success().then(|| answer.json::<Value>().ok()).flatten().filter(Value::is_object)
}

/// Ask `server` who signs people in. `wanted`: the scopes to ask for, when
/// everything on offer is more than is needed.
fn discover(server: &str, wanted: &[&str]) -> Result<Plan, String> {
    const NO_SIGN_IN: &str = "this service does not offer signing in from the browser; connect it with a key";
    let http = http()?;
    let at = reqwest::Url::parse(server).map_err(|e| e.to_string())?;
    let answer = http
        .post(server)
        .header("Accept", "application/json, text/event-stream")
        .json(&super::initialize_message())
        .send()
        .map_err(|e| format!("could not be reached: {}", e.without_url()))?;
    if answer.status().is_success() {
        return Err("this service needs no sign-in; connect it without a key".into());
    }
    let challenge: Vec<String> =
        answer.headers().get_all("www-authenticate").iter().filter_map(|v| v.to_str().ok()).map(str::to_string).collect();
    let said = |name: &str| challenge.iter().find_map(|h| parameter(h, name));
    let places = [said("resource_metadata"), Some(well_known(&at, "oauth-protected-resource")), Some(format!("{}/.well-known/oauth-protected-resource", origin(&at)))];
    let about = places.iter().flatten().find_map(|url| read_json(&http, url));
    let (issuer, resource) = match &about {
        Some(about) => {
            let resource = text(about, "resource").unwrap_or(server).to_string();
            // A key asked for in another service's name would be theirs to use.
            if !reqwest::Url::parse(&resource).is_ok_and(|r| origin(&r) == origin(&at)) {
                return Err("the service describes itself as a different one".into());
            }
            (about.pointer("/authorization_servers/0").and_then(Value::as_str).ok_or(NO_SIGN_IN)?.to_string(), resource)
        }
        // From before servers said so: it signs people in itself.
        None => (origin(&at), server.to_string()),
    };
    let who = reqwest::Url::parse(&issuer).map_err(|_| NO_SIGN_IN)?;
    let places = [
        well_known(&who, "oauth-authorization-server"),
        well_known(&who, "openid-configuration"),
        format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/')),
    ];
    let how = places.iter().find_map(|url| read_json(&http, url)).ok_or(NO_SIGN_IN)?;
    if text(&how, "issuer").is_none_or(|i| i.trim_end_matches('/') != issuer.trim_end_matches('/')) {
        return Err("the sign-in service describes itself as a different one".into());
    }
    let has = |key: &str, value: &str| how.get(key).and_then(Value::as_array).is_some_and(|l| l.iter().any(|v| v == value));
    if !has("code_challenge_methods_supported", "S256") {
        return Err(NO_SIGN_IN.into());
    }
    let address = |key: &str| text(&how, key).filter(|u| is_allowed_connector_url(u)).map(str::to_string);
    let offered: Vec<&str> = about
        .iter()
        .filter_map(|a| a.get("scopes_supported")?.as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let scope = if wanted.is_empty() {
        said("scope").unwrap_or_else(|| offered.join(" "))
    } else {
        wanted.iter().filter(|w| offered.is_empty() || offered.contains(*w)).copied().collect::<Vec<_>>().join(" ")
    };
    Ok(Plan {
        issuer,
        says_issuer: how.get("authorization_response_iss_parameter_supported") == Some(&json!(true)),
        authorize: address("authorization_endpoint").ok_or(NO_SIGN_IN)?,
        token: address("token_endpoint").ok_or(NO_SIGN_IN)?,
        register: address("registration_endpoint").ok_or(NO_SIGN_IN)?,
        revoke: address("revocation_endpoint"),
        resource,
        scope,
    })
}

/// The reason in an error answer, without anything that was sent.
fn refusal(status: u16, answer: &Value) -> String {
    let why = text(answer, "error_description").or(text(answer, "error")).or(text(answer, "message")).unwrap_or("");
    let why: String = why.chars().take(300).collect();
    format!("HTTP {status} {why}").trim().to_string()
}

fn register(plan: &Plan, back: &str) -> Result<Client, String> {
    let mut ask = json!({
        "client_name": unterm_protocol::product_name(),
        "redirect_uris": [back],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "native",
    });
    if !plan.scope.is_empty() {
        ask["scope"] = json!(plan.scope);
    }
    let answer = http()?.post(&plan.register).json(&ask).send().map_err(|e| e.without_url().to_string())?;
    let status = answer.status();
    let said: Value = answer.json().unwrap_or(Value::Null);
    let id = text(&said, "client_id").filter(|_| status.is_success());
    let id = id.ok_or_else(|| format!("the service would not register this app: {}", refusal(status.as_u16(), &said)))?;
    let method = text(&said, "token_endpoint_auth_method").unwrap_or("none");
    Ok(Client {
        id: id.into(),
        secret: text(&said, "client_secret").filter(|_| method != "none").map(str::to_string),
        basic: method == "client_secret_basic",
    })
}

// ---- keys ------------------------------------------------------------------

/// Post a form to the token address. `Err((true, _))`: it said no, rather
/// than not answering.
fn post(url: &str, client: &Client, form: &[(&str, &str)]) -> Result<Value, (bool, String)> {
    let mut form: Vec<(&str, &str)> = form.to_vec();
    let mut request = http().map_err(|e| (false, e))?.post(url).header("Accept", "application/json");
    match &client.secret {
        Some(secret) if client.basic => {
            let part = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            request = request.basic_auth(part(&client.id), Some(part(secret)));
        }
        other => {
            form.push(("client_id", &client.id));
            if let Some(secret) = other {
                form.push(("client_secret", secret));
            }
        }
    }
    let answer = request.form(&form).send().map_err(|e| (false, e.without_url().to_string()))?;
    let status = answer.status();
    let said: Value = answer.json().unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(said);
    }
    let no = matches!(text(&said, "error"), Some("invalid_grant" | "invalid_client" | "unauthorized_client")) || status.as_u16() == 401;
    Err((no, refusal(status.as_u16(), &said)))
}

fn take(grant: &mut Grant, said: &Value) -> Result<(), String> {
    grant.access = text(said, "access_token").ok_or("the service gave no key")?.to_string();
    if let Some(refresh) = text(said, "refresh_token") {
        grant.refresh = Some(refresh.to_string());
    }
    grant.until = said.get("expires_in").and_then(Value::as_i64).map(|s| chrono::Utc::now().timestamp() + s);
    Ok(())
}

impl Grant {
    fn fresh(&self) -> bool {
        self.until.is_none_or(|until| until - MARGIN > chrono::Utc::now().timestamp())
    }
}

fn slot(id: &str) -> String {
    format!("{id}.sign-in")
}

fn stored(id: &str) -> Option<Grant> {
    serde_json::from_str(&kept(&slot(id))?).ok()
}

pub(super) fn is_kept(id: &str) -> bool {
    kept(&slot(id)).is_some()
}

/// Held while the stored sign-in is read and renewed, across programs.
fn locked(id: &str) -> Result<std::fs::File, String> {
    let path = unterm_protocol::state_path(&format!("connectors/{}.lock", server_name(id))).ok_or("there is no state directory")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    Ok(file)
}

static IN_USE: Mutex<Option<HashMap<String, Grant>>> = Mutex::new(None);

fn in_use<T>(change: impl FnOnce(&mut HashMap<String, Grant>) -> T) -> T {
    change(IN_USE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// The key to use now, renewed if it is ending. `stale`: the service just
/// refused this one.
pub(super) fn key(id: &str, name: &str, stale: Option<&str>) -> Result<String, String> {
    let usable = |g: &Grant| g.fresh() && stale != Some(g.access.as_str());
    if let Some(access) = in_use(|all| all.get(id).filter(|g| usable(g)).map(|g| g.access.clone())) {
        return Ok(access);
    }
    let again = || format!("the sign-in to {name} has ended; sign in again in Settings › Connectors");
    let _lock = locked(id)?;
    let mut grant = stored(id).ok_or_else(again)?;
    // Another program may have renewed it while this one waited.
    if !usable(&grant) {
        let refresh = grant.refresh.clone().ok_or_else(again)?;
        let form = [("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("resource", grant.resource.as_str())];
        let said = post(&grant.token_url, &grant.client, &form).map_err(|(no, why)| {
            log::warn!("connector {id}: renewing the sign-in: {why}");
            if no { again() } else { format!("could not renew the sign-in to {name}: {why}") }
        })?;
        take(&mut grant, &said)?;
        store(id, &grant)?;
    }
    in_use(|all| all.insert(id.to_string(), grant.clone()));
    Ok(grant.access)
}

fn store(id: &str, grant: &Grant) -> Result<(), String> {
    keep(&slot(id), &serde_json::to_string(grant).map_err(|e| e.to_string())?)
}

/// Forget the sign-in here, and tell the service so where it takes that.
pub(super) fn forget(id: &str) {
    let Ok(_lock) = locked(id) else { return };
    let grant = stored(id);
    in_use(|all| all.remove(id));
    super::drop_kept(&slot(id));
    if let Some(grant) = grant {
        std::thread::spawn(move || {
            let Some(url) = &grant.revoke_url else { return };
            let (token, hint) = match &grant.refresh {
                Some(refresh) => (refresh, "refresh_token"),
                None => (&grant.access, "access_token"),
            };
            let _ = post(url, &grant.client, &[("token", token.as_str()), ("token_type_hint", hint)]);
        });
    }
}

// ---- signing in ---------------------------------------------------------------

/// The words on the page the browser ends up on.
#[derive(Clone)]
pub(super) struct Words {
    pub done: String,
    pub failed: String,
}

/// Get ready to sign in, and wait for the browser in the background. `check`
/// is given the key before anything is kept; `done` after.
pub(super) fn sign_in(
    id: &str,
    server: &str,
    wanted: &[&str],
    words: Words,
    check: impl FnOnce(&str) -> Result<Vec<String>, String> + Send + 'static,
    done: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<Attempt, String> {
    let plan = discover(server, wanted)?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let back = format!("http://127.0.0.1:{}/callback", listener.local_addr().map_err(|e| e.to_string())?.port());
    let client = register(&plan, &back)?;
    let (state, verifier) = (random()?, random()?);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut page = reqwest::Url::parse(&plan.authorize).map_err(|e| e.to_string())?;
    page.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client.id)
        .append_pair("redirect_uri", &back)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &plan.resource);
    if !plan.scope.is_empty() {
        page.query_pairs_mut().append_pair("scope", &plan.scope);
    }
    let attempt = attempt::begin(id, page.as_str(), "");
    let mine = attempt.clone();
    std::thread::spawn(move || {
        let outcome = (|| {
            let issuer = plan.says_issuer.then_some(plan.issuer.as_str());
            let code = wait(&listener, &state, issuer, &words, &|| mine.is_current())?;
            drop(listener);
            mine.checking();
            let form = [
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", back.as_str()),
                ("code_verifier", verifier.as_str()),
                ("resource", plan.resource.as_str()),
            ];
            let said = post(&plan.token, &client, &form).map_err(|(_, why)| why)?;
            let mut grant = Grant {
                client,
                token_url: plan.token.clone(),
                revoke_url: plan.revoke.clone(),
                resource: plan.resource.clone(),
                ..Grant::default()
            };
            take(&mut grant, &said)?;
            let tools = check(&grant.access)?;
            if !mine.is_current() {
                return Err("cancelled".into());
            }
            {
                let _lock = locked(&mine.id)?;
                store(&mine.id, &grant).map_err(|e| format!("could not keep the sign-in in the credential store: {e}"))?;
                in_use(|all| all.insert(mine.id.clone(), grant));
            }
            done()?;
            Ok(tools)
        })();
        mine.finish(outcome);
    });
    Ok(attempt)
}

/// Wait for the browser to come back with a code.
fn wait(listener: &TcpListener, state: &str, issuer: Option<&str>, words: &Words, wanted: &dyn Fn() -> bool) -> Result<String, String> {
    let started = Instant::now();
    while started.elapsed() < SIGN_IN {
        if !wanted() {
            return Err("cancelled".into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(outcome) = serve(stream, state, issuer, words) {
                    return outcome;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    Err("timeout".into())
}

/// One request to the port. `None`: not the sign-in coming back.
fn serve(mut stream: TcpStream, state: &str, issuer: Option<&str>, words: &Words) -> Option<Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    // Browsers open spare connections and say nothing on them.
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let (mut got, mut chunk) = (Vec::new(), [0u8; 2048]);
    while !got.windows(4).any(|w| w == b"\r\n\r\n") && got.len() < 32 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => got.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&got).into_owned();
    let target = head.strip_prefix("GET ").and_then(|l| l.split(' ').next()).unwrap_or("");
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok().filter(|u| u.path() == "/callback");
    let Some(url) = url else {
        answer(&mut stream, "404 Not Found", "");
        return None;
    };
    let said: HashMap<String, String> = url.query_pairs().into_owned().collect();
    if said.get("state").map(String::as_str) != Some(state) {
        // An old tab, or someone else's page trying its luck.
        answer(&mut stream, "400 Bad Request", &words.failed);
        return None;
    }
    let from = said.get("iss").map(|i| i.trim_end_matches('/'));
    if issuer.is_some_and(|i| from != Some(i.trim_end_matches('/'))) {
        answer(&mut stream, "400 Bad Request", &words.failed);
        return Some(Err("the answer came from a different sign-in service".into()));
    }
    if let Some(code) = said.get("code").filter(|c| !c.is_empty()) {
        answer(&mut stream, "200 OK", &words.done);
        return Some(Ok(code.clone()));
    }
    let why = said.get("error_description").or(said.get("error")).cloned().unwrap_or_default();
    answer(&mut stream, "200 OK", &words.failed);
    Some(Err(if why.is_empty() { "not signed in".into() } else { why.chars().take(300).collect() }))
}

fn answer(stream: &mut TcpStream, status: &str, words: &str) {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title>\
         <body style=\"font:16px/1.5 system-ui,sans-serif;max-width:34rem;margin:4rem auto;padding:0 1rem\"><p>{}</p></body>",
        safe(&unterm_protocol::product_name()),
        safe(words)
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
