//! Connectors: the person's online services (GitHub, Linear, Notion...) as
//! tools for governed agents, with the key kept out of the agents' reach.
//!
//! A connector is an MCP server plus one secret (a token or API key) kept in
//! the system credential store. Agents never get the secret: they mount
//! `unterm-cli connector-stdio <id>` ([`run_stdio`]), which reads it here and
//! either
//!
//! - bridges stdio to the service's hosted MCP endpoint, adding the
//!   `Authorization` header on the way out ([`Kind::Remote`]), or
//! - starts the service's local MCP server with the secret in that server's
//!   own environment ([`Kind::Local`]).
//!
//! Either way the secret is in no agent's configuration, arguments or prompt.
//!
//! Instead of pasting a key the person can sign in ([`Via`]): to a hosted MCP
//! server in their browser ([`oauth`]), to GitHub through the GitHub CLI
//! ([`gh`]). [`credential`] is the one place that says what to send.
//!
//! Each tool has a risk word (`read`, `send`, `pay`, `delete`, ...) read by
//! [`unterm_services::tool_risk`] from [`CONNECTOR_RISKS_FILE`]: reading
//! runs, anything that changes the service asks the person (standing rules
//! apply), paying and deleting always ask.
//!
//! The catalog is short on purpose: services whose hosted MCP takes a key,
//! or whose official local server does. Anything else is added as a custom
//! connector (a hosted MCP address, optionally with a key), whose tools all
//! ask until the person makes a standing rule.

use crate::server::Response;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod attempt;
mod gh;
mod oauth;

pub(crate) use gh::is_login;
pub use unterm_services::tool_risk::CONNECTOR_RISKS_FILE;

const CONFIG_FILE: &str = "connectors/connectors.json";
const SECRET_PROFILE: &str = "connectors";
/// How long a connection test may take: a local server started through
/// `npx`/`uvx` may download its package the first time.
const CHECK_TIMEOUT: Duration = Duration::from_secs(120);
const PROTOCOL_VERSION: &str = "2025-06-18";

// ---- the catalog -------------------------------------------------------------

/// How the connector's MCP server is reached.
#[derive(Clone, Copy)]
pub enum Kind {
    /// A hosted MCP endpoint (streamable HTTP). Header values may use
    /// `{secret}` and `{<field>}`.
    Remote { url: &'static str, headers: &'static [(&'static str, &'static str)] },
    /// A local stdio server. Environment values may use `{secret}` and
    /// `{<field>}`.
    Local { command: &'static [&'static str], env: &'static [(&'static str, &'static str)] },
}

/// A non-secret value the person fills in (a site address, an email).
#[derive(Clone, Copy)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
}

#[derive(Clone, Copy)]
pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub kind: Kind,
    /// What the secret is called on the service ("Personal access token").
    pub secret_label: &'static str,
    /// Where to make one.
    pub secret_url: &'static str,
    /// What to tick when making it.
    pub secret_help: &'static str,
    pub fields: &'static [Field],
    /// Risk words by tool-name pattern (`get_*`, `*_read`, or an exact name),
    /// first match wins.
    pub patterns: &'static [(&'static str, &'static str)],
    /// The word for a tool no pattern matches.
    pub default: &'static str,
    /// The program a local server needs, to say so when it is missing.
    pub needs: Option<&'static str>,
    /// Where the person can sign in from their browser instead.
    pub hosted: Option<Hosted>,
}

/// The service's own hosted MCP server, for those who sign in.
#[derive(Clone, Copy)]
pub struct Hosted {
    pub url: &'static str,
    /// Its tools are named differently from the local server's.
    pub patterns: &'static [(&'static str, &'static str)],
    /// What to ask to be allowed; what the service suggests when empty.
    pub scopes: &'static [&'static str],
}

const fn same_tools(url: &'static str, patterns: &'static [(&'static str, &'static str)]) -> Option<Hosted> {
    Some(Hosted { url, patterns, scopes: &[] })
}

const STRIPE: &[(&str, &str)] = &[
    ("delete_*", "delete"),
    ("get_*", "read"),
    ("list_*", "read"),
    ("retrieve_*", "read"),
    ("search_*", "read"),
    ("fetch_*", "read"),
    ("stripe_api_read", "read"),
    ("stripe_api_search", "read"),
    ("stripe_api_details", "read"),
];

const READS: &[(&str, &str)] = &[
    ("delete_*", "delete"),
    ("get_*", "read"),
    ("list_*", "read"),
    ("search_*", "read"),
    ("*_read", "read"),
];

pub const CATALOG: &[Spec] = &[
    Spec {
        id: "github",
        name: "GitHub",
        about: "Repositories, issues, pull requests and Actions.",
        kind: Kind::Remote {
            url: "https://api.githubcopilot.com/mcp/",
            headers: &[
                ("Authorization", "Bearer {secret}"),
                // Fewer tools, fewer tokens on every request.
                ("X-MCP-Toolsets", "context,repos,issues,pull_requests,actions"),
            ],
        },
        secret_label: "Personal access token",
        secret_url: "https://github.com/settings/personal-access-tokens/new",
        secret_help: "A fine-grained token for the repositories you choose, with read and write access to contents, issues, pull requests and actions as you need.",
        fields: &[],
        patterns: &[
            ("delete_*", "delete"),
            ("get_*", "read"),
            ("list_*", "read"),
            ("search_*", "read"),
            ("download_*", "read"),
            ("*_read", "read"),
            ("actions_get", "read"),
            ("actions_list", "read"),
        ],
        default: "send",
        needs: None,
        // Its sign-in takes only apps registered with GitHub: see `gh`.
        hosted: None,
    },
    Spec {
        id: "linear",
        name: "Linear",
        about: "Issues, projects, cycles and comments.",
        kind: Kind::Remote { url: "https://mcp.linear.app/mcp", headers: &[("Authorization", "Bearer {secret}")] },
        secret_label: "API key",
        secret_url: "https://linear.app/settings/account/security",
        secret_help: "Settings › Account › Security & access › Personal API keys.",
        fields: &[],
        patterns: READS,
        default: "send",
        needs: None,
        hosted: same_tools("https://mcp.linear.app/mcp", READS),
    },
    Spec {
        id: "stripe",
        name: "Stripe",
        about: "Customers, payments, subscriptions and invoices.",
        kind: Kind::Remote { url: "https://mcp.stripe.com", headers: &[("Authorization", "Bearer {secret}")] },
        secret_label: "Restricted API key",
        secret_url: "https://dashboard.stripe.com/apikeys",
        secret_help: "A restricted key (tagged for agents) with only what you want done. Try it with a test-mode key first.",
        fields: &[],
        patterns: STRIPE,
        // Anything else may move money.
        default: "pay",
        needs: None,
        hosted: same_tools("https://mcp.stripe.com", STRIPE),
    },
    Spec {
        id: "notion",
        name: "Notion",
        about: "Pages, databases and comments in the pages you share with it.",
        kind: Kind::Local {
            command: &["npx", "-y", "@notionhq/notion-mcp-server"],
            env: &[("NOTION_TOKEN", "{secret}")],
        },
        secret_label: "Internal integration secret",
        secret_url: "https://www.notion.so/profile/integrations",
        secret_help: "Make an internal integration, copy its secret, then share the pages it may use with it (••• › Connections).",
        fields: &[],
        patterns: &[
            ("API-delete-*", "delete"),
            ("API-get-*", "read"),
            ("API-retrieve-*", "read"),
            ("API-query-*", "read"),
            ("API-post-search", "read"),
            ("API-post-database-query", "read"),
        ],
        default: "send",
        needs: Some("npx"),
        hosted: Some(Hosted {
            url: "https://mcp.notion.com/mcp",
            patterns: &[
                ("notion-delete-*", "delete"),
                ("notion-calendar-cancel-*", "delete"),
                ("notion-calendar-list-*", "read"),
                ("notion-search*", "read"),
                ("notion-fetch", "read"),
                ("notion-get-*", "read"),
                ("notion-list-*", "read"),
                ("notion-query-*", "read"),
                ("notion-view-version", "read"),
                ("notion-memory-search", "read"),
            ],
            scopes: &[],
        }),
    },
    Spec {
        id: "atlassian",
        name: "Jira & Confluence",
        about: "Jira issues and Confluence pages on your Atlassian Cloud site.",
        kind: Kind::Local {
            command: &["uvx", "mcp-atlassian"],
            env: &[
                ("JIRA_URL", "{site}"),
                ("JIRA_USERNAME", "{email}"),
                ("JIRA_API_TOKEN", "{secret}"),
                ("CONFLUENCE_URL", "{site}/wiki"),
                ("CONFLUENCE_USERNAME", "{email}"),
                ("CONFLUENCE_API_TOKEN", "{secret}"),
            ],
        },
        secret_label: "API token",
        secret_url: "https://id.atlassian.com/manage-profile/security/api-tokens",
        secret_help: "Create an API token for the account below.",
        fields: &[
            Field { key: "site", label: "Site address", placeholder: "https://your-team.atlassian.net" },
            Field { key: "email", label: "Account email", placeholder: "you@example.com" },
        ],
        patterns: &[
            ("jira_delete_*", "delete"),
            ("confluence_delete_*", "delete"),
            ("jira_get_*", "read"),
            ("jira_search*", "read"),
            ("jira_batch_get_*", "read"),
            ("confluence_get_*", "read"),
            ("confluence_search*", "read"),
        ],
        default: "send",
        needs: Some("uvx"),
        hosted: Some(Hosted {
            url: "https://mcp.atlassian.com/v2/mcp",
            patterns: &[
                ("delete*", "delete"),
                ("executeDestructive", "delete"),
                ("executeRead", "read"),
                ("get*", "read"),
                ("list*", "read"),
                ("search*", "read"),
                ("lookup*", "read"),
                ("atlassianUserInfo", "read"),
            ],
            // Jira and Confluence, not the dozen other products, and nothing
            // that deletes.
            scopes: &[
                "offline_access",
                "read:me",
                "read:account",
                "read:jira:agent-interface",
                "write:jira:agent-interface",
                "search:jira:agent-interface",
                "read:confluence:agent-interface",
                "write:confluence:agent-interface",
                "search:confluence:agent-interface",
                "search:rovo:agent-interface",
            ],
        }),
    },
];

pub fn spec(id: &str) -> Option<&'static Spec> {
    CATALOG.iter().find(|s| s.id == id)
}

/// The MCP server name agents see: `conn_<id>`, tools `mcp__conn_<id>__*`.
pub fn server_name(id: &str) -> String {
    let id: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    format!("conn_{id}")
}

// ---- what the person set up --------------------------------------------------

/// How a connector gets in.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Via {
    /// A key the person pasted (none, for a custom one that needs none).
    #[default]
    Key,
    /// Signed in from the browser: [`oauth`].
    Browser,
    /// This GitHub account of the GitHub CLI's: [`gh`].
    Gh(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub enabled: bool,
    pub fields: Map<String, Value>,
    /// A custom connector: its name and hosted MCP address.
    pub custom: Option<Custom>,
    pub via: Via,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub name: String,
    pub url: String,
}

fn config_path() -> Option<std::path::PathBuf> {
    unterm_protocol::state_path(CONFIG_FILE)
}

fn load() -> Vec<Entry> {
    let Some(path) = config_path() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    value
        .get("connectors")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|raw| {
                    let id = raw.get("id")?.as_str()?.to_string();
                    let custom = raw.get("custom").and_then(|c| {
                        Some(Custom {
                            name: c.get("name")?.as_str()?.to_string(),
                            url: c.get("url")?.as_str()?.to_string(),
                        })
                    });
                    if custom.is_none() && spec(&id).is_none() {
                        return None;
                    }
                    Some(Entry {
                        id,
                        enabled: raw.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                        fields: raw.get("fields").and_then(Value::as_object).cloned().unwrap_or_default(),
                        custom,
                        via: match raw.get("via").and_then(Value::as_str) {
                            Some("browser") => Via::Browser,
                            Some("gh") => Via::Gh(raw.get("account")?.as_str().filter(|a| is_login(a))?.to_string()),
                            _ => Via::Key,
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save(entries: &[Entry]) -> Result<(), String> {
    let path = config_path().ok_or("there is no state directory to keep connectors in")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            let mut v = json!({"id": e.id, "enabled": e.enabled, "fields": e.fields});
            if let Some(c) = &e.custom {
                v["custom"] = json!({"name": c.name, "url": c.url});
            }
            match &e.via {
                Via::Key => {}
                Via::Browser => v["via"] = json!("browser"),
                Via::Gh(account) => {
                    v["via"] = json!("gh");
                    v["account"] = json!(account);
                }
            }
            v
        })
        .collect();
    std::fs::write(&path, serde_json::to_string_pretty(&json!({"connectors": list})).unwrap_or_default())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    write_tool_risks(entries);
    Ok(())
}

fn secret_key(id: &str) -> unterm_profile::SecretKey {
    unterm_profile::SecretKey::new(SECRET_PROFILE, id)
}

/// The credential store, by name. Tests have one of their own: the system's
/// is shared with the person's real one.
#[cfg(not(test))]
mod vault {
    pub fn get(name: &str) -> Option<String> {
        unterm_profile::default_store().ok()?.get(&super::secret_key(name)).ok()
    }
    pub fn set(name: &str, value: &str) -> Result<(), String> {
        let store = unterm_profile::default_store().map_err(|e| e.to_string())?;
        store.set(&super::secret_key(name), value).map_err(|e| e.to_string())
    }
    pub fn remove(name: &str) {
        if let Ok(store) = unterm_profile::default_store() {
            let _ = store.delete(&super::secret_key(name));
        }
    }
}

#[cfg(test)]
mod vault {
    use std::{collections::HashMap, sync::Mutex};
    static ALL: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    fn with<T>(change: impl FnOnce(&mut HashMap<String, String>) -> T) -> T {
        change(ALL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
    }
    pub fn get(name: &str) -> Option<String> {
        with(|all| all.get(name).cloned())
    }
    pub fn set(name: &str, value: &str) -> Result<(), String> {
        assert!(super::secret_key(name).env_name == name && value.encode_utf16().count() <= 1280, "Windows takes no more than this");
        with(|all| all.insert(name.into(), value.into()));
        Ok(())
    }
    pub fn remove(name: &str) {
        with(|all| all.remove(name));
    }
}

/// Windows keeps at most 1280 characters under one name, and a key from
/// signing in can be longer: those are kept in pieces.
const PIECE: usize = 600;
const IN_PIECES: &str = "in-pieces:";

fn keep(name: &str, value: &str) -> Result<(), String> {
    drop_kept(name);
    let letters: Vec<char> = value.chars().collect();
    if letters.len() <= PIECE {
        return vault::set(name, value);
    }
    let pieces: Vec<String> = letters.chunks(PIECE).map(|c| c.iter().collect()).collect();
    for (n, piece) in pieces.iter().enumerate() {
        vault::set(&format!("{name}.{n}"), piece)?;
    }
    vault::set(name, &format!("{IN_PIECES}{}", pieces.len()))
}

fn kept(name: &str) -> Option<String> {
    let value = vault::get(name)?;
    match value.strip_prefix(IN_PIECES).and_then(|n| n.parse::<usize>().ok()) {
        Some(count) => (0..count).map(|n| vault::get(&format!("{name}.{n}"))).collect(),
        None => Some(value),
    }
}

fn drop_kept(name: &str) {
    if let Some(count) = vault::get(name).and_then(|v| v.strip_prefix(IN_PIECES)?.parse::<usize>().ok()) {
        (0..count).for_each(|n| vault::remove(&format!("{name}.{n}")));
    }
    vault::remove(name);
}

fn secret(id: &str) -> Option<String> {
    kept(id).filter(|s| !s.trim().is_empty())
}

/// What to send to the service now. `stale`: it just refused this one.
/// Empty for a custom connector that has no key.
fn credential(entry: &Entry, stale: Option<&str>) -> Result<String, String> {
    let name = display_name(entry);
    match &entry.via {
        Via::Browser => oauth::key(&entry.id, &name, stale),
        Via::Gh(account) => gh::key(account, stale),
        Via::Key => match secret(&entry.id) {
            Some(key) => Ok(key),
            None if entry.custom.is_some() => Ok(String::new()),
            None => Err(format!("{name} has no key; connect it in Settings › Connectors")),
        },
    }
}

/// Whether there is something to get in with.
fn is_ready(entry: &Entry) -> bool {
    match &entry.via {
        Via::Browser => oauth::is_kept(&entry.id),
        Via::Gh(_) => true,
        Via::Key => entry.custom.is_some() || secret(&entry.id).is_some(),
    }
}

/// A key for the runtime's own calls to a connected service (`dev_work`).
/// Never handed to an agent or a page.
#[derive(Clone, Debug)]
pub(crate) struct Key {
    pub key: String,
    /// The person said which account: nothing else may stand in for it.
    pub chosen: bool,
}

/// The key of a connected service that is on. `account`: this one of the
/// GitHub CLI's accounts rather than the connected one.
pub(crate) fn key_of(id: &str, account: Option<&str>) -> Option<Key> {
    #[cfg(test)]
    if let Ok(key) = std::env::var("UNTERM_TEST_CONNECTOR_KEY") {
        return Some(Key { key, chosen: false });
    }
    let entry = load().into_iter().find(|e| e.id == id && e.enabled)?;
    let (key, chosen) = match account {
        Some(account) => (gh::key(account, None), true),
        None => (credential(&entry, None), entry.via != Via::Key),
    };
    match key {
        Ok(key) => Some(Key { key: key.trim().to_string(), chosen }),
        Err(problem) => {
            log::warn!("connector {id}: {problem}");
            None
        }
    }
}

/// Whether a service is connected and on, without asking for its key.
pub(crate) fn is_on(id: &str) -> bool {
    #[cfg(test)]
    if std::env::var("UNTERM_TEST_CONNECTOR_KEY").is_ok() {
        return true;
    }
    load().iter().any(|e| e.id == id && e.enabled && is_ready(e))
}

fn set_secret(id: &str, value: &str) -> Result<(), String> {
    keep(id, value.trim())
}

/// Forget whatever this connector gets in with, except what `via` needs.
fn forget_others(id: &str, via: &Via) {
    if *via != Via::Key {
        drop_kept(id);
    }
    if *via != Via::Browser {
        oauth::forget(id);
    }
}

/// The risk table [`unterm_services::tool_risk`] reads for connector tools.
fn write_tool_risks(entries: &[Entry]) {
    let mut servers = Map::new();
    for entry in entries.iter().filter(|e| e.enabled) {
        let (patterns, default): (Vec<Value>, &str) = match spec(&entry.id) {
            Some(s) => {
                let patterns = s.hosted.filter(|_| entry.via == Via::Browser).map_or(s.patterns, |h| h.patterns);
                (patterns.iter().map(|(p, w)| json!([p, w])).collect(), s.default)
            }
            // A custom server's tool names say nothing we can trust: all ask.
            None => (Vec::new(), "send"),
        };
        servers.insert(server_name(&entry.id), json!({"patterns": patterns, "default": default}));
    }
    if let Some(path) = unterm_protocol::state_path(CONNECTOR_RISKS_FILE) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, serde_json::to_string_pretty(&json!({"servers": servers})).unwrap_or_default());
    }
}

// ---- how to reach a connector ------------------------------------------------

/// A connector made ready to start: everything filled in, secret included.
/// Lives only in the bridge and in a connection test.
enum Target {
    Remote { url: String, headers: Vec<(String, String)> },
    Local { command: Vec<String>, env: Vec<(String, String)> },
}

fn fill(template: &str, secret: &str, fields: &Map<String, Value>) -> String {
    let mut out = template.replace("{secret}", secret);
    for (key, value) in fields {
        if let Some(text) = value.as_str() {
            out = out.replace(&format!("{{{key}}}"), text.trim().trim_end_matches('/'));
        }
    }
    out
}

fn target(entry: &Entry, secret: &str) -> Result<Target, String> {
    if let Some(custom) = &entry.custom {
        let mut headers = Vec::new();
        if !secret.is_empty() {
            headers.push(("Authorization".to_string(), format!("Bearer {secret}")));
        }
        return Ok(Target::Remote { url: custom.url.clone(), headers });
    }
    let spec = spec(&entry.id).ok_or_else(|| format!("no connector called {}", entry.id))?;
    if let (Via::Browser, Some(hosted)) = (&entry.via, spec.hosted) {
        return Ok(Target::Remote { url: hosted.url.into(), headers: vec![("Authorization".into(), format!("Bearer {secret}"))] });
    }
    for field in spec.fields {
        let given = entry.fields.get(field.key).and_then(Value::as_str).map(str::trim).unwrap_or("");
        if given.is_empty() {
            return Err(format!("{} needs {}", spec.name, field.label));
        }
    }
    Ok(match spec.kind {
        Kind::Remote { url, headers } => Target::Remote {
            url: url.to_string(),
            headers: headers.iter().map(|(k, v)| (k.to_string(), fill(v, secret, &entry.fields))).collect(),
        },
        Kind::Local { command, env } => Target::Local {
            command: command.iter().map(|w| w.to_string()).collect(),
            env: env.iter().map(|(k, v)| (k.to_string(), fill(v, secret, &entry.fields))).collect(),
        },
    })
}

/// A local server's command as this system starts it: `npx` is a batch file
/// on Windows, which `CreateProcess` does not run by itself.
fn local_command(words: &[String]) -> Command {
    let mut command = if cfg!(windows) && matches!(words[0].as_str(), "npx" | "npm") {
        let mut c = Command::new("cmd");
        c.arg("/C").args(words);
        c
    } else {
        let mut c = Command::new(&words[0]);
        c.args(&words[1..]);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The hosted endpoint, spoken to as MCP's streamable HTTP transport.
struct Remote {
    url: String,
    headers: Vec<(String, String)>,
    name: String,
    /// Where a signed-in connector gets its key again when it ends: a bridge
    /// outlives it.
    renews: Option<Entry>,
    session: Mutex<Option<String>>,
    protocol: Mutex<Option<String>>,
    client: reqwest::blocking::Client,
}

impl Remote {
    fn new(url: String, headers: Vec<(String, String)>, name: String, renews: Option<Entry>) -> Result<Self, String> {
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(15 * 60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { url, headers, name, renews, session: Mutex::new(None), protocol: Mutex::new(None), client })
    }

    /// Post one message with the key of the moment, once more with a new one
    /// if that is refused.
    fn post(&self, body: &str) -> Result<reqwest::blocking::Response, String> {
        let Some(entry) = &self.renews else { return self.post_with(body, None) };
        let key = credential(entry, None)?;
        let response = self.post_with(body, Some(&key))?;
        if response.status().as_u16() != 401 {
            return Ok(response);
        }
        self.post_with(body, Some(&credential(entry, Some(&key))?))
    }

    fn post_with(&self, body: &str, key: Option<&str>) -> Result<reqwest::blocking::Response, String> {
        let mut request = self
            .client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        for (name, value) in self.headers.iter().filter(|(name, _)| key.is_none() || name != "Authorization") {
            request = request.header(name.as_str(), value.as_str());
        }
        if let Some(key) = key {
            request = request.bearer_auth(key);
        }
        if let Some(id) = self.session.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            request = request.header("Mcp-Session-Id", id);
        }
        if let Some(version) = self.protocol.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            request = request.header("MCP-Protocol-Version", version);
        }
        request.body(body.to_string()).send().map_err(|e| format!("could not reach {}: {e}", self.name))
    }

    /// Send one message; each message that comes back goes to `out`.
    fn send(&self, body: &str, out: &mut dyn FnMut(Value)) -> Result<(), String> {
        let response = self.post(body)?;
        if let Some(id) = response.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.to_string());
        }
        let status = response.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(format!(
                "{} refused the key (HTTP {}). Reconnect {} in Settings › Connectors.",
                self.name,
                status.as_u16(),
                self.name
            ));
        }
        if status.as_u16() == 404 && self.session.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            *self.session.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Err(format!("{} ended the session; try again", self.name));
        }
        if !status.is_success() {
            let text = response.text().unwrap_or_default();
            let text: String = text.chars().take(300).collect();
            return Err(format!("{} answered HTTP {}: {}", self.name, status.as_u16(), text.trim()));
        }
        if status.as_u16() == 202 || status.as_u16() == 204 {
            return Ok(());
        }
        let event_stream = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| t.starts_with("text/event-stream"));
        let mut deliver = |value: Value| {
            if let Some(version) = value.pointer("/result/protocolVersion").and_then(Value::as_str) {
                *self.protocol.lock().unwrap_or_else(|e| e.into_inner()) = Some(version.to_string());
            }
            out(value);
        };
        let mut deliver_text = |text: &str| {
            match serde_json::from_str::<Value>(text.trim()) {
                Ok(Value::Array(batch)) => batch.into_iter().for_each(&mut deliver),
                Ok(value) => deliver(value),
                Err(_) => {}
            }
        };
        if !event_stream {
            let text = response.text().map_err(|e| e.to_string())?;
            if !text.trim().is_empty() {
                deliver_text(&text);
            }
            return Ok(());
        }
        // Server-sent events: `data:` lines up to a blank line make one message.
        let mut data = String::new();
        let mut event = String::new();
        for line in BufReader::new(response).lines() {
            let line = line.map_err(|e| e.to_string())?;
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                if !data.is_empty() && (event.is_empty() || event == "message") {
                    deliver_text(&data);
                }
                data.clear();
                event.clear();
            } else if let Some(rest) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            } else if let Some(rest) = line.strip_prefix("event:") {
                event = rest.trim().to_string();
            }
        }
        if !data.is_empty() && (event.is_empty() || event == "message") {
            deliver_text(&data);
        }
        Ok(())
    }
}

fn error_reply(id: &Value, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": message}})
}

fn display_name(entry: &Entry) -> String {
    entry
        .custom
        .as_ref()
        .map(|c| c.name.clone())
        .or_else(|| spec(&entry.id).map(|s| s.name.to_string()))
        .unwrap_or_else(|| entry.id.clone())
}

/// `unterm-cli connector-stdio <id>`: the connector as a stdio MCP server
/// for an agent's CLI to start. Holds the secret; the agent never sees it.
pub fn run_stdio(id: &str) -> anyhow::Result<()> {
    let entry = load()
        .into_iter()
        .find(|e| e.id == id && e.enabled)
        .ok_or_else(|| anyhow::anyhow!("connector {id} is not set up or is turned off"))?;
    let key = credential(&entry, None).map_err(anyhow::Error::msg)?;
    match target(&entry, &key).map_err(anyhow::Error::msg)? {
        Target::Local { command, env } => {
            let status = local_command(&command)
                .envs(env)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status()
                .map_err(|e| anyhow::anyhow!("starting {}: {e}", command[0]))?;
            std::process::exit(status.code().unwrap_or(1));
        }
        Target::Remote { url, headers } => {
            let remote = Arc::new(Remote::new(url, headers, display_name(&entry), (entry.via != Via::Key).then(|| entry.clone())).map_err(anyhow::Error::msg)?);
            let stdout = Arc::new(Mutex::new(std::io::stdout()));
            let write = {
                let stdout = stdout.clone();
                move |value: Value| {
                    let mut out = stdout.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = writeln!(out, "{value}");
                    let _ = out.flush();
                }
            };
            let mut workers = Vec::new();
            let mut first = true;
            for line in std::io::stdin().lock().lines() {
                let line = line?;
                let text = line.trim_start_matches('\u{feff}').trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let id = serde_json::from_str::<Value>(&text).ok().and_then(|m| m.get("id").cloned());
                let (remote, write) = (remote.clone(), write.clone());
                let job = move || {
                    let mut out = write.clone();
                    if let Err(problem) = remote.send(&text, &mut out) {
                        if let Some(id) = &id {
                            write(error_reply(id, &problem));
                        } else {
                            eprintln!("{problem}");
                        }
                    }
                };
                // `initialize` first and alone: the session it opens is needed by everything after.
                if first {
                    first = false;
                    job();
                } else {
                    workers.push(std::thread::spawn(job));
                }
                workers.retain(|w| !w.is_finished());
            }
            for worker in workers {
                let _ = worker.join();
            }
            Ok(())
        }
    }
}

// ---- testing a connection ----------------------------------------------------

fn initialize_message() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {"name": "connector-check", "version": env!("CARGO_PKG_VERSION")}
    }})
}

fn tool_names(reply: &Value) -> Result<Vec<String>, String> {
    if let Some(error) = reply.get("error") {
        return Err(error.get("message").and_then(Value::as_str).unwrap_or("the server refused").to_string());
    }
    Ok(reply
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .map(|tools| tools.iter().filter_map(|t| t.get("name")?.as_str().map(str::to_string)).collect())
        .unwrap_or_default())
}

/// Start the connector the way an agent would, and list its tools.
fn check(entry: &Entry, key: &str) -> Result<Vec<String>, String> {
    let name = display_name(entry);
    match target(entry, key)? {
        Target::Remote { url, headers } => {
            let remote = Remote::new(url, headers, name.clone(), None)?;
            let mut replies = Vec::new();
            remote.send(&initialize_message().to_string(), &mut |v| replies.push(v))?;
            if let Some(error) = replies.iter().find_map(|r| r.get("error")) {
                return Err(format!("{name}: {}", error.get("message").and_then(Value::as_str).unwrap_or("refused")));
            }
            remote.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(), &mut |_| {})?;
            let mut listed = Vec::new();
            remote.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string(), &mut |v| listed.push(v))?;
            let reply = listed.into_iter().find(|r| r.get("id") == Some(&json!(2))).ok_or(format!("{name} did not list its tools"))?;
            tool_names(&reply)
        }
        Target::Local { command, env } => {
            if let Some(needs) = spec(&entry.id).and_then(|s| s.needs) {
                if !on_path(needs) {
                    return Err(format!(
                        "{name} runs through {needs}, which is not installed on this computer ({})",
                        if needs == "uvx" { "install uv: https://docs.astral.sh/uv/" } else { "install Node.js: https://nodejs.org/" }
                    ));
                }
            }
            let mut child = local_command(&command)
                .envs(env)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("starting {}: {e}", command[0]))?;
            let mut input = child.stdin.take().ok_or("no stdin")?;
            let output = child.stdout.take().ok_or("no stdout")?;
            let (tx, rx) = std::sync::mpsc::channel::<Value>();
            std::thread::spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                        if tx.send(v).is_err() {
                            break;
                        }
                    }
                }
            });
            let deadline = std::time::Instant::now() + CHECK_TIMEOUT;
            let mut wait_for = |id: i64| -> Result<Value, String> {
                loop {
                    let left = deadline.saturating_duration_since(std::time::Instant::now());
                    let v = rx.recv_timeout(left).map_err(|_| format!("{name} did not answer in time"))?;
                    if v.get("id") == Some(&json!(id)) && v.get("method").is_none() {
                        return Ok(v);
                    }
                }
            };
            let result = (|| {
                writeln!(input, "{}", initialize_message()).map_err(|e| e.to_string())?;
                let init = wait_for(1)?;
                if let Some(error) = init.get("error") {
                    return Err(format!("{name}: {}", error.get("message").and_then(Value::as_str).unwrap_or("refused")));
                }
                writeln!(input, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).map_err(|e| e.to_string())?;
                writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).map_err(|e| e.to_string())?;
                tool_names(&wait_for(2)?)
            })();
            let _ = child.kill();
            let _ = child.wait();
            result
        }
    }
}

fn on_path(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else { return false };
    let suffixes: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat", ""] } else { &[""] };
    std::env::split_paths(&path).any(|dir| suffixes.iter().any(|s| dir.join(format!("{program}{s}")).is_file()))
}

// ---- what agents see -------------------------------------------------------

fn given(id: &str, only: Option<&[String]>) -> bool {
    only.is_none_or(|only| only.iter().any(|o| o == id))
}

/// The ids and names of the connected ones, for choosing among them.
pub fn connected_names() -> Vec<(String, String)> {
    load().iter().filter(|e| is_ready(e)).map(|e| (e.id.clone(), display_name(e))).collect()
}

/// The connected, enabled connectors, mounted for governed agents through
/// `cli connector-stdio <id>`.
///
/// `only`: the ones a space was given; `None`: all of them.
pub fn mcp_servers(cli: &str, only: Option<&[String]>) -> Vec<super::plugins::McpMount> {
    load()
        .into_iter()
        .filter(|e| given(&e.id, only) && e.enabled && is_ready(e))
        .map(|e| super::plugins::McpMount {
            name: server_name(&e.id),
            command: cli.to_string(),
            // Each call under the session's lease on this service.
            args: ["mcp-trim", "--provider", &format!("connector:{}", server_name(&e.id).trim_start_matches("conn_")), "--", cli, "connector-stdio", &e.id]
                .map(str::to_string)
                .to_vec(),
            env: Vec::new(),
        })
        .collect()
}

/// One sentence for the governed prompt.
pub fn prompt(only: Option<&[String]>) -> String {
    let named: Vec<String> = load()
        .into_iter()
        .filter(|e| given(&e.id, only) && e.enabled && is_ready(e))
        .map(|e| format!("{} (tools {}__*)", display_name(&e), server_name(&e.id)))
        .collect();
    if named.is_empty() {
        return String::new();
    }
    format!(
        "Services the person connected are available as tools: {}. Use these tools for those services instead of their websites; \
reading runs at once, changes wait for the person's approval.",
        named.join("; ")
    )
}

// ---- the console's API -----------------------------------------------------

fn body_str(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn via_word(entry: &Entry) -> &'static str {
    match entry.via {
        Via::Key => "key",
        Via::Browser => "browser",
        Via::Gh(_) => "gh",
    }
}

fn view_spec(spec: &Spec, entry: Option<&Entry>) -> Value {
    let kind = match spec.kind {
        Kind::Remote { .. } => "remote",
        Kind::Local { .. } => "local",
    };
    json!({
        "id": spec.id,
        "name": spec.name,
        "about": spec.about,
        "kind": kind,
        "custom": false,
        "secret_label": spec.secret_label,
        "secret_url": spec.secret_url,
        "secret_help": spec.secret_help,
        "needs": spec.needs,
        "fields": spec.fields.iter().map(|f| json!({"key": f.key, "label": f.label, "placeholder": f.placeholder})).collect::<Vec<_>>(),
        "values": entry.map(|e| Value::Object(e.fields.clone())).unwrap_or(json!({})),
        "connected": entry.is_some_and(is_ready),
        // How the person can sign in instead of pasting a key.
        "sign_in": if spec.id == "github" { json!("gh") } else if spec.hosted.is_some() { json!("browser") } else { Value::Null },
        "via": entry.map_or("key", via_word),
        "account": entry.and_then(|e| if let Via::Gh(account) = &e.via { Some(account.as_str()) } else { None }),
        "enabled": entry.is_some_and(|e| e.enabled),
        "server": server_name(spec.id),
    })
}

fn view_custom(entry: &Entry, custom: &Custom) -> Value {
    json!({
        "id": entry.id,
        "name": custom.name,
        "about": custom.url,
        "kind": "remote",
        "custom": true,
        "secret_label": "Key (optional)",
        "fields": [],
        "values": {},
        "connected": is_ready(entry),
        "sign_in": "browser",
        "via": via_word(entry),
        "has_key": secret(&entry.id).is_some(),
        "enabled": entry.enabled,
        "server": server_name(&entry.id),
    })
}

pub(crate) fn api_list() -> Response {
    let entries = load();
    let mut list: Vec<Value> = CATALOG.iter().map(|s| view_spec(s, entries.iter().find(|e| e.id == s.id))).collect();
    list.extend(entries.iter().filter_map(|e| e.custom.as_ref().map(|c| view_custom(e, c))));
    Response::ok_json(json!({"connectors": list}))
}

/// `https://`, or this computer.
fn is_allowed_connector_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else { return false };
    let here = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    url.has_host() && (url.scheme() == "https" || (url.scheme() == "http" && here))
}

/// The connector a request is about, as it would be set up: `{id, fields}`,
/// or `{id: "custom", name, url}`.
fn asked_for(body: &Value, entries: &[Entry]) -> Result<Entry, Response> {
    let id = body_str(body, "id").ok_or_else(|| Response::err(400, "Bad Request", "id is required"))?;
    if id != "custom" {
        let Some(spec) = spec(&id) else {
            // A custom one that is set up already.
            return entries
                .iter()
                .find(|e| e.id == id)
                .map(|e| Entry { enabled: true, ..e.clone() })
                .ok_or_else(|| Response::err(404, "Not Found", &format!("no connector called {id}")));
        };
        let mut fields = Map::new();
        for field in spec.fields {
            if let Some(value) = body.pointer(&format!("/fields/{}", field.key)).and_then(Value::as_str) {
                fields.insert(field.key.to_string(), json!(value.trim()));
            }
        }
        return Ok(Entry { id, enabled: true, fields, ..Entry::default() });
    }
    let (Some(name), Some(url)) = (body_str(body, "name"), body_str(body, "url")) else {
        return Err(Response::err(400, "Bad Request", "a custom connector needs a name and the address of its MCP server"));
    };
    if !is_allowed_connector_url(&url) {
        return Err(Response::err(400, "Bad Request", "the address must start with https:// (or be on this computer)"));
    }
    let slug: String = name
        .chars()
        .filter_map(|c| if c.is_ascii_alphanumeric() { Some(c.to_ascii_lowercase()) } else if c == ' ' || c == '-' { Some('_') } else { None })
        .take(24)
        .collect();
    let slug = if slug.is_empty() { "server".to_string() } else { slug };
    let mut id = format!("custom_{slug}");
    let mut n = 2;
    while entries.iter().any(|e| e.id == id) || spec(&id).is_some() {
        id = format!("custom_{slug}_{n}");
        n += 1;
    }
    Ok(Entry { id, enabled: true, custom: Some(Custom { name, url }), ..Entry::default() })
}

/// Put a connector that was just checked in the list, in place of itself.
fn put(entry: Entry) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    forget_others(&entry.id, &entry.via);
    let mut entries = load();
    entries.retain(|e| e.id != entry.id);
    entries.push(entry);
    save(&entries)
}

fn connected(entry: Entry, tools: Vec<String>) -> Response {
    let id = entry.id.clone();
    match put(entry) {
        Ok(()) => Response::ok_json(json!({"ok": true, "id": id, "tools": tools})),
        Err(problem) => Response::err(500, "Internal Error", &problem),
    }
}

/// Connect (or reconnect) one: test with what was given, keep it only when
/// the test lists tools. `{id, secret, fields}`; a custom one is
/// `{id: "custom", name, url, secret?}`; GitHub also takes `{id, account}`,
/// one of the GitHub CLI's accounts.
pub(crate) fn api_connect(body: &Value) -> Response {
    let mut entry = match asked_for(body, &load()) {
        Ok(entry) => entry,
        Err(refused) => return refused,
    };
    if let Some(account) = body_str(body, "account").filter(|_| entry.id == "github") {
        entry.via = Via::Gh(account.clone());
        return match gh::key(&account, None).and_then(|key| check(&entry, &key)) {
            Ok(tools) => connected(entry, tools),
            Err(problem) => Response::err(422, "Unprocessable Entity", &problem),
        };
    }
    entry.via = Via::Key;
    // Reconnecting with the fields only keeps the key already kept.
    let key = body_str(body, "secret").or_else(|| secret(&entry.id)).unwrap_or_default();
    if key.is_empty() && entry.custom.is_none() {
        return Response::err(400, "Bad Request", "paste the key first");
    }
    let tools = match check(&entry, &key) {
        Ok(tools) => tools,
        Err(problem) => return Response::err(422, "Unprocessable Entity", &problem),
    };
    if !key.is_empty() {
        if let Err(problem) = set_secret(&entry.id, &key) {
            return Response::err(500, "Internal Error", &format!("could not keep the key in the credential store: {problem}"));
        }
    }
    connected(entry, tools)
}

/// Start signing in: `{id, done, failed}` (the words for the page the browser
/// ends up on), a custom one as for [`api_connect`]. Answers with the page to
/// open, and for GitHub the code to type there; how it goes is asked of
/// [`api_sign_in_status`].
pub(crate) fn api_sign_in(body: &Value) -> Response {
    let mut entry = match asked_for(body, &load()) {
        Ok(entry) => entry,
        Err(refused) => return refused,
    };
    let started = if entry.id == "github" {
        gh::sign_in(move |account| {
            entry.via = Via::Gh(account.to_string());
            let tools = check(&entry, &gh::key(account, None)?)?;
            put(entry).map(|()| tools)
        })
    } else {
        entry.via = Via::Browser;
        let (server, scopes) = match (&entry.custom, spec(&entry.id).and_then(|s| s.hosted)) {
            (Some(custom), _) => (custom.url.clone(), &[][..]),
            (None, Some(hosted)) => (hosted.url.to_string(), hosted.scopes),
            (None, None) => return Response::err(400, "Bad Request", "this one is connected with a key"),
        };
        let words = oauth::Words {
            done: body_str(body, "done").unwrap_or_else(|| "Signed in. You can close this page.".into()),
            failed: body_str(body, "failed").unwrap_or_else(|| "Not signed in. Go back and try again.".into()),
        };
        let checked = entry.clone();
        let id = entry.id.clone();
        oauth::sign_in(&id, &server, scopes, words, move |key| check(&checked, key), move || put(entry))
    };
    match started {
        Ok(attempt) => Response::ok_json(attempt::view(&attempt.id)),
        Err(problem) => Response::err(422, "Unprocessable Entity", &problem),
    }
}

/// How a sign-in is going: `waiting`, `checking`, `done`, `failed`, or `none`.
pub(crate) fn api_sign_in_status(body: &Value) -> Response {
    Response::ok_json(attempt::view(&body_str(body, "id").unwrap_or_default()))
}

pub(crate) fn api_sign_in_cancel(body: &Value) -> Response {
    attempt::cancel(&body_str(body, "id").unwrap_or_default());
    Response::ok_json(json!({"ok": true}))
}

/// Whether the GitHub CLI is here, and whom it is signed in as.
pub(crate) fn api_github() -> Response {
    Response::ok_json(gh::view())
}

/// Install the GitHub CLI in a terminal the person sees: the command is typed
/// there as they would type it, and asks them what it asks.
pub(crate) fn api_github_install(handler: &unterm_mcp::handler::McpHandler) -> Response {
    let Some(command) = gh::install_command() else {
        return Response::err(422, "Unprocessable Entity", "there is no package manager here to install it with; get it from https://cli.github.com");
    };
    let opened = super::console_tasks::terminal_create(handler, None, 110, 30).and_then(|made| {
        let session = made["session_id"].to_string().trim_matches('"').to_string();
        super::console_tasks::terminal_input(handler, &session, &format!("{command}\r"))?;
        Ok(session)
    });
    match opened {
        Ok(session) => Response::ok_json(json!({"ok": true, "session_id": session})),
        Err(e) => Response::err(500, "Internal Error", &format!("{e:#}")),
    }
}

/// List the tools of a connected connector again.
pub(crate) fn api_test(body: &Value) -> Response {
    let Some(id) = body_str(body, "id") else {
        return Response::err(400, "Bad Request", "id is required");
    };
    let Some(entry) = load().into_iter().find(|e| e.id == id) else {
        return Response::err(404, "Not Found", "this connector is not set up");
    };
    match credential(&entry, None).and_then(|key| check(&entry, &key)) {
        Ok(tools) => Response::ok_json(json!({"ok": true, "tools": tools})),
        Err(problem) => Response::err(422, "Unprocessable Entity", &problem),
    }
}

pub(crate) fn api_enable(body: &Value) -> Response {
    let Some(id) = body_str(body, "id") else {
        return Response::err(400, "Bad Request", "id is required");
    };
    let enabled = body.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    let mut entries = load();
    let Some(entry) = entries.iter_mut().find(|e| e.id == id) else {
        return Response::err(404, "Not Found", "connect it first");
    };
    entry.enabled = enabled;
    match save(&entries) {
        Ok(()) => Response::ok_json(json!({"ok": true})),
        Err(problem) => Response::err(500, "Internal Error", &problem),
    }
}

/// Forget a connector and its key. The key itself stays valid at the
/// service: the page says to revoke it there too.
pub(crate) fn api_disconnect(body: &Value) -> Response {
    let Some(id) = body_str(body, "id") else {
        return Response::err(400, "Bad Request", "id is required");
    };
    let mut entries = load();
    entries.retain(|e| e.id != id);
    attempt::cancel(&id);
    drop_kept(&id);
    oauth::forget(&id);
    match save(&entries) {
        Ok(()) => Response::ok_json(json!({"ok": true})),
        Err(problem) => Response::err(500, "Internal Error", &problem),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_fill_secret_and_fields() {
        let mut fields = Map::new();
        fields.insert("site".into(), json!("https://acme.atlassian.net/ "));
        assert_eq!(fill("{site}/wiki", "k", &fields), "https://acme.atlassian.net/wiki");
        assert_eq!(fill("Bearer {secret}", "abc", &fields), "Bearer abc");
    }

    #[test]
    fn missing_fields_are_named() {
        let entry = Entry { id: "atlassian".into(), enabled: true, fields: Map::new(), ..Entry::default() };
        assert!(matches!(target(&entry, "k"), Err(e) if e.contains("Site address")));
    }

    #[test]
    fn remote_keys_go_in_headers_only() {
        let entry = Entry { id: "github".into(), enabled: true, fields: Map::new(), ..Entry::default() };
        let Ok(Target::Remote { url, headers }) = target(&entry, "ghp_x") else { panic!("github is remote") };
        assert!(!url.contains("ghp_x"));
        assert!(headers.iter().any(|(k, v)| k == "Authorization" && v == "Bearer ghp_x"));
    }

    #[test]
    fn long_keys_are_kept_in_pieces() {
        let long = "k😀".repeat(1500);
        keep("pieces", &long).unwrap();
        assert_eq!(kept("pieces").as_deref(), Some(long.as_str()));
        keep("pieces", "short").unwrap();
        assert_eq!(kept("pieces").as_deref(), Some("short"));
        assert!(vault::get("pieces.0").is_none(), "nothing of the long one is left");
        drop_kept("pieces");
        assert!(kept("pieces").is_none());
    }

    #[test]
    fn signed_in_the_hosted_server_is_used_with_its_own_tool_names() {
        let entry = Entry { id: "notion".into(), enabled: true, via: Via::Browser, ..Entry::default() };
        let Ok(Target::Remote { url, headers }) = target(&entry, "k") else { panic!("not the local server") };
        assert_eq!((url.as_str(), headers.len()), ("https://mcp.notion.com/mcp", 1));
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        let atlassian = Entry { id: "atlassian".into(), enabled: true, via: Via::Browser, ..Entry::default() };
        let github = Entry { id: "github".into(), enabled: true, via: Via::Gh("me".into()), ..Entry::default() };
        let all = vec![entry, atlassian, github];
        save(&all).unwrap();
        assert_eq!(load(), all);
        use unterm_gateway::Risk;
        for (tool, risk) in [
            ("mcp__conn_notion__notion-fetch", Risk::Read),
            ("mcp__conn_notion__notion-update-page", Risk::ExternalSideEffect),
            ("mcp__conn_notion__notion-delete-pages", Risk::Destructive),
            ("mcp__conn_atlassian__getJiraIssue", Risk::Read),
            ("mcp__conn_atlassian__executeWrite", Risk::ExternalSideEffect),
            ("mcp__conn_atlassian__executeDestructive", Risk::Destructive),
        ] {
            assert_eq!(unterm_services::tool_risk::plugin_risk(tool), Some(risk), "{tool}");
        }
    }

    #[test]
    fn only_https_or_this_computer() {
        for fine in ["https://example.com/mcp", "http://127.0.0.1:9/mcp", "http://localhost/mcp", "http://[::1]:9/"] {
            assert!(is_allowed_connector_url(fine), "{fine}");
        }
        for not in ["http://example.com/", "http://127.0.0.1:80@evil.example/", "http://localhost.evil.example/", "file:///etc/passwd", "javascript:alert(1)"] {
            assert!(!is_allowed_connector_url(not), "{not}");
        }
    }

    #[test]
    fn server_names_suit_tool_names() {
        assert_eq!(server_name("github"), "conn_github");
        assert_eq!(server_name("custom_my-server"), "conn_custom_my_server");
    }

    #[test]
    fn catalog_ids_are_unique_and_patterns_use_known_words() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|s| s.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
        for spec in CATALOG {
            for (_, word) in spec.patterns.iter().chain(spec.hosted.iter().flat_map(|h| h.patterns)) {
                assert!(["read", "change", "run", "send", "pay", "delete"].contains(word), "{}: {word}", spec.id);
            }
        }
    }
}
