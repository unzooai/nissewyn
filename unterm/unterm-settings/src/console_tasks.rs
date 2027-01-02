//! The console's tasks, owned by the runtime.
//!
//! The Unzoo One console started out keeping its tasks in the browser and
//! driving each agent run from the page: close the tab and the run had nobody
//! following it, open another browser and the tasks were not there, and a
//! task set to run every morning only ran if a page happened to be open at
//! nine. All three are the runtime's job, so they live here:
//!
//! - **Tasks** are rows in the task engine (`kind = "console"`). The console
//!   names them (local first), and its own view of a task rides along as an
//!   opaque `console` blob the runtime never interprets. What the runtime does
//!   read -- the prompt, the schedule, whether it is paused -- is sent as its
//!   own fields, so nothing here depends on the console's wording.
//! - **Runs** are engine runs, each with one `agent_turn` step that carries
//!   the session, the agent's answer and the token count. The runtime starts
//!   the agent, follows it to the end of its turn and writes the verdict; the
//!   console only reads.
//! - **Schedules** are checked every half minute. A daily, weekday or weekly
//!   task whose slot has come since it last ran is run once -- a slot missed
//!   while the machine was off is caught up once, not once per missed day.
//!   A task can also run every N minutes, or once at a given moment.
//! - **Watches** start a run when something changes: a web page, a folder
//!   (see `console_watch`).
//! - **Standing helpers** are tasks with an agent of their own (not the run
//!   settings' one) that keep their conversation: each scheduled or watched
//!   run continues the last, so the agent remembers what it did before.
//!
//! A run is always hosted: every tool call the agent's CLI would ask about
//! comes to the console's inbox, whether or not anyone is looking at a page.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Datelike, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use unterm_mcp::handler::McpHandler;
use unterm_services::agent_session;
use unterm_services::tool_risk::{self, Autonomy};
use unterm_tasks::{Run, RunId, State, Step, StepId, Task, TaskId, TaskStore};

use super::console_watch::Watch;

use super::server::Response;

const KIND: &str = "console";
const STEP_KIND: &str = "agent_turn";
/// A turn that has produced nothing -- no output, no question waiting on a
/// person -- for this long is stuck, not thinking.
const IDLE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// A turn cut off while it waited for the person, and continued since.
const ASKED_AGAIN: &str = "asked_again";
/// How often, and for how long, a question that keeps being cut off by the
/// service stopping is asked again.
const MAX_ASKED_AGAIN: u64 = 3;
const ASK_AGAIN_DAYS: i64 = 7;
/// The most started in one pass of the scheduler, so a restart does not
/// bring every waiting agent back at the same moment.
const ASK_AGAIN_AT_ONCE: usize = 2;
const POLL: Duration = Duration::from_millis(700);
/// The most tool calls one turn keeps a line for.
const MAX_ACTIVITY: usize = 300;
/// Tools a CLI calls to manage itself rather than to do the work.
const HOUSEKEEPING_TOOLS: &[&str] = &["ToolSearch", "ListMcpResourcesTool", "ReadMcpResourceTool"];
/// From this many characters on, what an agent says is a report and not a
/// word on the way.
const REPORT: usize = 160;
/// The most of a reply one turn keeps (bytes).
const MAX_REPLY: usize = 64 * 1024;

// ---- run settings --------------------------------------------------------

/// How the runtime runs a task: which agent, in which directory, governed or
/// not. One set for the whole console -- the scheduler needs them with no
/// page open, so they live here and not in a browser.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunSettings {
    pub agent: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default = "yes")]
    pub governed: bool,
    /// How much the agent may do without asking (see
    /// `unterm_services::tool_risk`).
    #[serde(default)]
    pub autonomy: Autonomy,
    /// Fully automatic: never stop to wait for the person. What the level
    /// would ask about is skipped and listed at the end, unless they asked
    /// for exactly that (see `TaskContext::unattended`).
    #[serde(default)]
    pub unattended: bool,
    /// Smart Auto-Approve (the terminal's own setting, default ON there; a
    /// product built on this console never uses it): lets everyday dev commands flow
    /// unasked while still prompting on catastrophic red lines (root/home
    /// deletion, force push, disk format, credentials, payments).
    #[serde(default = "smart_default")]
    pub auto_approve: bool,
    /// The Unzoo Browser profile the agents browse in. Empty: their own
    /// (`browser::RESERVED_PROFILE`).
    #[serde(default)]
    pub browser_profile: String,
    /// What may be spent in a day.
    #[serde(default)]
    pub limits: super::usage::Limits,
    /// Goes on with a task when its agent cannot work; empty: nobody.
    #[serde(default)]
    pub fallback_agent: String,
    /// Agents that keep their own shell, which the person was told about and
    /// chose all the same. Absent in settings from before this was asked.
    #[serde(default)]
    pub accepted_agents: Option<Vec<String>>,
    /// Everything was stopped: nothing starts on its own until the person
    /// says so.
    #[serde(default)]
    pub held: bool,
}

impl RunSettings {
    /// Whether the person chose this agent knowing what it can do unasked.
    fn accepts(&self, agent: &str) -> bool {
        super::agent_run::supports_governed(agent)
            || self.accepted_agents.as_ref().is_some_and(|all| all.iter().any(|a| a == agent))
    }
}

/// Refused until the person has read what an agent that keeps its own shell
/// may do.
fn needs_acceptance(agent: &str) -> anyhow::Error {
    anyhow!("[needs_acceptance] {agent} keeps its own shell and tools: not every step it takes is asked about or recorded here")
}

fn yes() -> bool {
    true
}

/// Whether Smart Auto-Approve exists here at all: only in the terminal itself.
pub(crate) fn smart_default() -> bool {
    unterm_protocol::product_name() == "Unterm"
}

impl Default for RunSettings {
    fn default() -> Self {
        Self {
            agent: "claude-code".into(),
            cwd: String::new(),
            governed: true,
            autonomy: Autonomy::default(),
            unattended: false,
            auto_approve: smart_default(),
            browser_profile: String::new(),
            limits: super::usage::Limits::default(),
            fallback_agent: String::new(),
            accepted_agents: None,
            held: false,
        }
    }
}

fn settings_path() -> Result<std::path::PathBuf> {
    unterm_protocol::state_path("console_run.json").context("could not resolve the state directory")
}

pub fn run_settings() -> RunSettings {
    let mut settings: RunSettings = settings_path()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // The agent in use when this began to be asked was chosen already.
    if settings.accepted_agents.is_none() {
        settings.accepted_agents = Some(vec![settings.agent.clone()]);
    }
    settings
}

/// Check and keep new settings. An agent the console cannot drive hosted,
/// or a directory that is not there, is refused here rather than at nine in
/// the morning when the schedule fires.
pub fn set_run_settings(next: RunSettings) -> Result<RunSettings> {
    let next = RunSettings {
        // Whoever hands it over does not want to be waited for.
        unattended: next.unattended || next.autonomy == Autonomy::Full,
        agent: next.agent.trim().into(),
        cwd: next.cwd.trim().into(),
        fallback_agent: next.fallback_agent.trim().into(),
        accepted_agents: next.accepted_agents.or_else(|| run_settings().accepted_agents),
        ..next
    };
    if !next.fallback_agent.is_empty() && !super::agent_run::supports_hosted(&next.fallback_agent) {
        bail!("{} cannot be run hosted, so its tool calls could not reach the inbox", next.fallback_agent);
    }
    if !super::agent_run::supports_hosted(&next.agent) {
        bail!("{} cannot be run hosted, so its tool calls could not reach the inbox", next.agent);
    }
    for agent in [&next.agent, &next.fallback_agent] {
        if !agent.is_empty() && !next.accepts(agent) {
            return Err(needs_acceptance(agent));
        }
    }
    if !next.cwd.is_empty() && !std::path::Path::new(&next.cwd).is_dir() {
        bail!("not a directory: {}", next.cwd);
    }
    let path = settings_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let before = run_settings();
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(&next)?)?;
    std::fs::rename(&temp, &path)?;
    if (before.autonomy, before.unattended) != (next.autonomy, next.unattended) {
        super::dev_work::access_changed();
        if let Err(error) = refresh_all_terms() {
            log::warn!("what is running keeps the level it began under: {error:#}");
        }
    }
    Ok(next)
}

/// How free one run of a task is, by what the person has set now.
fn set_terms(settings: &mut RunSettings, task: &Task, cap: Option<Autonomy>) {
    if let Some(cap) = cap {
        if autonomy_rank(cap) < autonomy_rank(settings.autonomy) {
            settings.autonomy = cap;
        }
    }
    // Work on a code project began with what strangers wrote: sending
    // anything out is asked about, however free the person's own runs are,
    // and its agent never has a shell of its own.
    if is_text_only(task) {
        settings.autonomy = Autonomy::Cautious;
        settings.governed = false;
    } else if is_dev(task) {
        settings.governed = true;
        if task.detail["full"] == true {
            settings.autonomy = Autonomy::Full;
            settings.unattended = true;
        } else if autonomy_rank(settings.autonomy) > autonomy_rank(Autonomy::Balanced) {
            settings.autonomy = Autonomy::Balanced;
        }
    }
}

/// What is running goes on under what the person has set now, and what it
/// waits for is judged again: they need not stop it and begin anew.
fn refresh_terms(store: &TaskStore, id: &TaskId) -> Result<()> {
    let Some(task) = store.task(id)? else { return Ok(()) };
    if is_text_only(&task) {
        return Ok(());
    }
    let Some((_, Some(step))) = running_run(store, &task)? else { return Ok(()) };
    let Some(run) = step.detail["console_run_id"].as_str() else { return Ok(()) };
    let cap = step.detail["autonomy_cap"].as_str().and_then(Autonomy::parse);
    let mut settings = run_settings();
    set_terms(&mut settings, &task, cap);
    agent_session::change_terms(run, settings.autonomy, settings.unattended);
    Ok(())
}

fn refresh_all_terms() -> Result<()> {
    let store = store()?;
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        refresh_terms(&store, &task.id)?;
    }
    Ok(())
}

/// The person gave this piece of work full access, or took it back.
pub(crate) fn dev_access(console_id: &str, full: bool) -> Result<()> {
    let store = store()?;
    let Some(task) = store.task(&task_key(console_id)?)? else { return Ok(()) };
    if !is_dev(&task) || is_text_only(&task) {
        return Ok(());
    }
    if task.detail["full"] != full {
        let mut detail = task.detail.clone();
        detail["full"] = json!(full);
        store.set_task_detail(&task.id, detail)?;
    }
    refresh_terms(&store, &task.id)
}

// ---- where a task works --------------------------------------------------

/// Where tasks get their own folder when the run settings name none:
/// `Documents/<product>`, a place a person finds their files in. Not the
/// directory the service happened to start in -- for an installed service
/// that is the install directory, where an agent cannot write.
pub fn work_root() -> Option<std::path::PathBuf> {
    if let Some(root) = std::env::var_os("UNTERM_WORK_ROOT").filter(|v| !v.is_empty()) {
        return Some(root.into());
    }
    let base = dirs_next::document_dir().or_else(dirs_next::home_dir)?;
    Some(base.join(unterm_protocol::product_name()))
}

/// A folder name from a task's title: what Windows, macOS and Linux all
/// accept, short, and never a device name.
pub fn folder_name(title: &str, fallback: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    let mut name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > 60 {
        name = name.chars().take(60).collect();
    }
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if name.is_empty() {
        return fallback.to_string();
    }
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        format!("{name} task")
    } else {
        name
    }
}

/// The directory a run of `task` works in: the one the run settings name,
/// or else the task's own folder, picked on its first run and kept, so a
/// renamed task keeps its files where they were.
fn workdir_for(store: &TaskStore, task: &Task, settings: &RunSettings) -> Result<String> {
    // Work on a code project happens in the copy made for it and nowhere
    // else: not in the run settings' folder, and not in a new, empty one
    // once the copy is gone.
    if is_dev(task) {
        let kept = task.detail.get("workdir").and_then(Value::as_str).unwrap_or_default();
        if !std::path::Path::new(kept).is_dir() {
            bail!("the folder this task worked in is gone: {kept}");
        }
        return Ok(kept.to_string());
    }
    if !settings.cwd.is_empty() {
        if !flag(task, "isolate") {
            return Ok(settings.cwd.clone());
        }
        // Its own copy of the project, made once and kept; another when the
        // task now works on another project.
        let project = super::own_copy::project_of(&settings.cwd).map(|p| p.display().to_string());
        let kept = copy_of(task).filter(|c| std::path::Path::new(&c.dir).is_dir() && project.as_deref().is_none_or(|p| p == c.repo));
        let copy = match kept {
            Some(copy) => copy,
            None => {
                let copy = super::own_copy::make(&settings.cwd, &console_id_of(task))?;
                let mut detail = task.detail.clone();
                detail["copy"] = json!(copy);
                store.set_task_detail(&task.id, detail)?;
                copy
            }
        };
        return Ok(super::own_copy::place_in(&copy, &settings.cwd));
    }
    if let Some(kept) = task.detail.get("workdir").and_then(Value::as_str) {
        std::fs::create_dir_all(kept).with_context(|| format!("could not make {kept}"))?;
        return Ok(kept.to_string());
    }
    let root = work_root().ok_or_else(|| anyhow!("there is no documents or home folder to work in"))?;
    let taken: HashSet<String> = store
        .tasks()?
        .iter()
        .filter(|t| t.kind == KIND && t.id != task.id)
        .filter_map(|t| t.detail.get("workdir").and_then(Value::as_str).map(str::to_string))
        .collect();
    let base = folder_name(&task.title, &console_id_of(task));
    let mut dir = root.join(&base);
    let mut n = 2;
    while taken.contains(&dir.display().to_string()) {
        dir = root.join(format!("{base} ({n})"));
        n += 1;
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("could not make {}", dir.display()))?;
    let dir = dir.display().to_string();
    let mut detail = task.detail.clone();
    detail["workdir"] = json!(dir);
    store.set_task_detail(&task.id, detail)?;
    Ok(dir)
}

// ---- what a run made -----------------------------------------------------

/// Directories that hold tools' own state, never a deliverable.
const SKIPPED_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "venv", "__pycache__", ".next", ".cache"];
const MAX_OUTPUTS: usize = 50;
const MAX_VISITED: usize = 20_000;
const MAX_DEPTH: usize = 8;

/// One file a run wrote, relative to the directory it worked in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub path: String,
    pub size: u64,
    pub modified: String,
}

/// The files under `dir` written at or after `since`: what the run made or
/// changed. Newest first, at most fifty; hidden files and tools' own
/// directories are not deliverables and are skipped.
pub fn outputs_since(dir: &std::path::Path, since: std::time::SystemTime) -> Vec<Output> {
    let mut found: Vec<(std::time::SystemTime, Output)> = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_VISITED {
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth + 1 < MAX_DEPTH && !SKIPPED_DIRS.contains(&name.as_str()) {
                    stack.push((entry.path(), depth + 1));
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(modified) = meta.modified() else { continue };
            if modified < since {
                continue;
            }
            let Ok(relative) = entry.path().strip_prefix(dir).map(|p| p.to_path_buf()) else { continue };
            let path = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            found.push((
                modified,
                Output {
                    path,
                    size: meta.len(),
                    modified: chrono::DateTime::<chrono::Utc>::from(modified).to_rfc3339(),
                },
            ));
        }
        if visited > MAX_VISITED {
            break;
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    found.into_iter().take(MAX_OUTPUTS).map(|(_, output)| output).collect()
}

/// Of the files a run wrote, the ones its reply names: what it made for the
/// person. The rest -- a repository it cloned, a script it wrote to scroll a
/// page, data it kept along the way -- was its working, not the result. A
/// file is named by its path or by its file name.
/// When the reply names none of them (an agent that did not say), all are
/// kept: too many is better than a result that is not there.
pub fn named_in(outputs: Vec<Output>, reply: &str) -> Vec<Output> {
    let reply = reply.replace('\\', "/");
    if !outputs.iter().any(|output| names(&reply, &output.path)) {
        return outputs;
    }
    outputs.into_iter().filter(|output| names(&reply, &output.path)).collect()
}

fn names(reply: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    reply.contains(path) || (!name.is_empty() && reply.contains(name))
}

/// A run's outputs as the console lists them. Runs recorded before
/// [`named_in`] kept everything they wrote; they are read the same way.
fn listed_outputs(detail: &Value) -> Value {
    let Some(outputs) = detail.get("outputs").and_then(Value::as_array) else { return json!([]) };
    let Some(reply) = detail.get("reply").and_then(Value::as_str) else { return json!(outputs) };
    let reply = reply.replace('\\', "/");
    let named: Vec<&Value> = outputs
        .iter()
        .filter(|o| o.get("path").and_then(Value::as_str).is_some_and(|path| names(&reply, path)))
        .collect();
    if named.is_empty() { json!(outputs) } else { json!(named) }
}

/// How much of one output the console is shown.
const MAX_READ: u64 = 1024 * 1024;

/// Read one file a run recorded as its output. Only those: the path must
/// be in the run's list and resolve inside the directory it worked in.
pub fn read_output(task_id: &str, console_run: &str, path: &str) -> Result<Value> {
    let store = store()?;
    let task = console_task(&store, task_id)?;
    let run = run_key(console_run)?;
    let step = store
        .steps(&run)?
        .into_iter()
        .find(|s| s.kind == STEP_KIND)
        .ok_or_else(|| anyhow!("no run {console_run}"))?;
    if !store.runs(&task.id)?.iter().any(|r| r.id == run) {
        bail!("{console_run} is not a run of {task_id}");
    }
    let listed = step
        .detail
        .get("outputs")
        .and_then(Value::as_array)
        .is_some_and(|outputs| outputs.iter().any(|o| o.get("path").and_then(Value::as_str) == Some(path)));
    if !listed {
        bail!("{path} is not an output of this run");
    }
    let dir = step
        .detail
        .get("cwd")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("the run does not say where it worked"))?;
    let root = std::fs::canonicalize(dir).with_context(|| format!("{dir} is gone"))?;
    let file = std::fs::canonicalize(root.join(path)).with_context(|| format!("{path} is gone"))?;
    if !file.starts_with(&root) {
        bail!("{path} is outside the run's directory");
    }
    let size = std::fs::metadata(&file)?.len();
    let mut bytes = Vec::new();
    use std::io::Read as _;
    std::fs::File::open(&file)?.take(MAX_READ).read_to_end(&mut bytes)?;
    let truncated = size > MAX_READ;
    // A cut can land inside a character; drop the partial one at the end.
    // A byte-order mark is how some editors say "UTF-8", not text.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").map(<[u8]>::to_vec).unwrap_or(bytes);
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => Some(text.to_string()),
        Err(e) if truncated && e.error_len().is_none() => Some(String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()),
        Err(_) => None,
    };
    Ok(json!({
        "path": path,
        "absolute_path": file.display().to_string().trim_start_matches(r"\\?\"),
        "size": size,
        "truncated": truncated,
        "binary": text.is_none(),
        "text": text,
    }))
}

// ---- the agent's computer ------------------------------------------------

/// A terminal session or tab id as an argument gives it: a string or a number.
fn scalar_id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The value after `"key":` in a tool's output, which reaches us as text --
/// often JSON inside JSON, its quotes escaped. Letters, digits, `_` and `-`.
pub(crate) fn id_after(text: &str, key: &str) -> Option<String> {
    let needle = key;
    let mut from = 0;
    while let Some(found) = text[from..].find(&needle) {
        let after = from + found + needle.len();
        let rest = &text[after..];
        let trimmed = rest.trim_start_matches(|c: char| c == '\\' || c == '"' || c == ' ');
        if let Some(value) = trimmed.strip_prefix(':') {
            let value = value.trim_start_matches(|c: char| c == '\\' || c == '"' || c == ' ');
            let id: String = value.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
            if !id.is_empty() {
                return Some(id);
            }
        }
        from = after;
    }
    None
}

/// Whether an agent run here used this terminal session (`"terminals"`) or
/// tab (`"tabs"`). The console shows only those: its token reaches the whole
/// runtime, but this view is for watching the agents, not for reading every
/// terminal and tab on the machine.
fn used_by_an_agent(kind: &str, id: &str) -> Result<bool> {
    if kind == "tabs" && reopened().contains_key(id) {
        return Ok(true);
    }
    let store = store()?;
    let lists = |detail: &Value| detail.get(kind).and_then(Value::as_array).is_some_and(|ids| ids.iter().any(|v| v == id));
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        for run in store.runs(&task.id)? {
            for step in store.steps(&run.id)? {
                // The conversation's agent, or a helper it handed work to.
                let helpers = step.detail.get("helpers").and_then(Value::as_array);
                if lists(&step.detail) || helpers.is_some_and(|all| all.iter().any(lists)) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// How much of a terminal's history the console shows: enough to scroll
/// back through what an agent did, little enough to send every second.
const TERMINAL_HISTORY_ROWS: i64 = 1500;

/// The most a person types in one go (a paste is more than a keystroke).
const TERMINAL_INPUT_MAX: usize = 16 * 1024;

/// What an agent's terminal printed: the output exactly as the terminal
/// received it, escapes and all, cut into lines -- replayed by a terminal
/// emulator it draws the same screen, colours and cursor. `from_line` asks
/// only for what came since (the line given included, since the last one may
/// have grown); without it, the recent history.
// ---- the person's own terminals, inside the app -----------------------------
//
// The console's Terminal page: the same sessions the terminal windows show,
// opened, used, resized and closed in the app itself, so a person never has
// to leave it for a shell. The separate window is still there for the heavy
// full-screen programs.

fn internal() -> unterm_mcp::handler::ConnectionContext {
    unterm_mcp::handler::ConnectionContext::internal("web_settings")
}

/// The live terminals, newest last, each saying whether an agent used it.
pub fn terminals(handler: &McpHandler) -> Result<Value> {
    let listed = handler.handle(&internal(), "session.list", &json!({})).map_err(|e| anyhow!("{e}"))?;
    let sessions: Vec<Value> = listed
        .get("sessions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|s| !s.get("is_dead").and_then(Value::as_bool).unwrap_or(false))
        .map(|s| {
            let id = listed_id(s);
            json!({
                "session_id": id,
                "title": s.get("title").cloned().unwrap_or(Value::Null),
                // The program and where it is, not the launch policy behind it.
                "shell": s.pointer("/shell/process_name").cloned().unwrap_or(Value::Null),
                "cwd": s.pointer("/shell/cwd").cloned().unwrap_or(Value::Null),
                "work": s.pointer("/shell/cwd").and_then(Value::as_str).and_then(super::dev_work::work_in),
                "cols": s.get("cols").cloned().unwrap_or(Value::Null),
                "rows": s.get("rows").cloned().unwrap_or(Value::Null),
                // Only a run still going: terminal ids start again at 1 with
                // every Core, so an old run's list names today's terminals.
                "agent": used_by_a_running_agent(&id).unwrap_or(false),
            })
        })
        .collect();
    Ok(json!({"sessions": sessions}))
}

/// Whether a run that is going now has used terminal `id`.
fn used_by_a_running_agent(id: &str) -> Result<bool> {
    let store = store()?;
    let lists = |detail: &Value| detail.get("terminals").and_then(Value::as_array).is_some_and(|ids| ids.iter().any(|v| v == id));
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        for run in store.runs(&task.id)?.into_iter().filter(|r| r.state == State::Running) {
            for step in store.steps(&run.id)? {
                let helpers = step.detail.get("helpers").and_then(Value::as_array);
                if lists(&step.detail) || helpers.is_some_and(|all| all.iter().any(lists)) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn is_live(handler: &McpHandler, session: &str) -> bool {
    terminal_is_open(handler, session).unwrap_or(false)
}

/// Whether `session` is there and its shell runs; an error when that cannot
/// be told, which is not the same as gone.
pub fn terminal_is_open(handler: &McpHandler, session: &str) -> Result<bool> {
    let listed = handler.handle(&internal(), "session.list", &json!({})).map_err(|e| anyhow!("{e}"))?;
    let all = listed.get("sessions").and_then(Value::as_array).context("no list of terminals")?;
    Ok(all.iter().any(|s| s["is_dead"] != true && listed_id(s) == session))
}

/// The id of an entry of `session.list`, which calls it `id` and gives a
/// number; [`terminals`] and everything after it say `session_id`, as text.
fn listed_id(entry: &Value) -> String {
    entry.get("id").map(|v| v.to_string().trim_matches('"').to_string()).unwrap_or_default()
}

/// A new terminal for the person, in `cwd` (their home by default).
pub fn terminal_create(handler: &McpHandler, cwd: Option<&str>, cols: u64, rows: u64) -> Result<Value> {
    let cwd = cwd
        .map(str::to_string)
        .filter(|c| !c.trim().is_empty())
        .or_else(|| dirs_next::home_dir().map(|h| h.display().to_string()));
    let mut params = json!({"cols": cols.clamp(20, 500), "rows": rows.clamp(5, 200)});
    if let Some(cwd) = cwd {
        params["cwd"] = json!(cwd);
    }
    let made = handler.handle(&internal(), "session.create", &params).map_err(|e| anyhow!("{e}"))?;
    Ok(json!({"session_id": made.get("session_id").cloned().unwrap_or(Value::Null)}))
}

pub fn terminal_resize(handler: &McpHandler, session: &str, cols: u64, rows: u64) -> Result<Value> {
    if !is_live(handler, session) {
        bail!("{session} is not open");
    }
    handler
        .handle(&internal(), "session.resize", &json!({"session_id": session, "cols": cols.clamp(20, 500), "rows": rows.clamp(5, 200)}))
        .map_err(|e| anyhow!("{e}"))
}

pub fn terminal_close(handler: &McpHandler, session: &str) -> Result<Value> {
    if !is_live(handler, session) {
        bail!("{session} is not open");
    }
    handler.handle(&internal(), "session.destroy", &json!({"session_id": session})).map_err(|e| anyhow!("{e}"))
}

/// Whether the console may show and type into `session`: one an agent
/// used (also after it closed, from what was kept), or any live one.
fn console_may_use(handler: &McpHandler, session: &str) -> Result<bool> {
    Ok(used_by_an_agent("terminals", session)? || is_live(handler, session))
}

pub fn terminal_screen(handler: &McpHandler, session: &str, from_line: Option<i64>) -> Result<Value> {
    if !console_may_use(handler, session)? {
        bail!("{session} is not a terminal an agent used");
    }
    read_terminal(handler, session, from_line).or_else(|live| {
        // Closed when its run ended: what it showed last, kept then -- read
        // from `from_line` on like a live one, so a viewer that already has
        // the start keeps it.
        let kept = read_kept("terminal", session).ok_or(live)?;
        Ok(kept_from(kept, from_line))
    })
}

/// A kept terminal view from `from_line` on (all of it without one).
fn kept_from(mut kept: Value, from_line: Option<i64>) -> Value {
    let Some(from) = from_line else { return kept };
    let first = kept.get("first_row").and_then(Value::as_i64).unwrap_or(0);
    let text = kept.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
    let lines: Vec<&str> = if text.is_empty() { Vec::new() } else { text.split('\n').collect() };
    let skip = (from - first).clamp(0, lines.len() as i64) as usize;
    let rest = &lines[skip..];
    kept["first_row"] = json!(first + skip as i64);
    kept["row_count"] = json!(rest.len());
    kept["text"] = json!(rest.join("\n"));
    kept
}

/// Whether a tool is one of an MCP server's, however the agent names it:
/// Claude Code says `mcp__unzoo__tab_create`, Codex `unzoo.tab_create`,
/// OpenCode `unzoo_tab_create`.
fn from_server(tool: &str, server: &str) -> bool {
    tool_risk::mcp_parts(tool).is_some_and(|(of, _)| of == server)
}

/// Closed with its run (see [`tidy_up`]): the last thing it showed.
fn kept_path(kind: &str, id: &str) -> Option<std::path::PathBuf> {
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    (!safe.is_empty()).then(|| unterm_protocol::state_path(format!("console_closed/{kind}-{safe}.json"))).flatten()
}

fn keep(kind: &str, id: &str, mut view: Value) {
    let Some(path) = kept_path(kind, id) else { return };
    view["closed"] = json!(true);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, view.to_string());
}

fn read_kept(kind: &str, id: &str) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(kept_path(kind, id)?).ok()?).ok()
}

/// Close the terminals and tabs a finished run opened (and the tabs it
/// used in an agent's own profile), keeping what each showed last. Nothing
/// of the person's is touched: a terminal or a tab in their profile that the
/// run only used was there before it and stays.
fn tidy_up(turns: &[&Turn]) {
    let handler = McpHandler::new();
    let ctx = unterm_mcp::handler::ConnectionContext::internal("web_settings");
    let mut opened_tabs = Vec::new();
    let mut used_tabs = Vec::new();
    for turn in turns {
        for session in &turn.opened_terminals {
            if let Ok(view) = read_terminal(&handler, session, None) {
                keep("terminal", session, view);
            }
            let _ = handler.handle(&ctx, "session.destroy", &json!({"session_id": session}));
        }
        opened_tabs.extend(turn.opened_tabs.iter().cloned());
        used_tabs.extend(turn.tabs.iter().cloned());
    }
    if opened_tabs.is_empty() && used_tabs.is_empty() {
        return;
    }
    let _ = super::browser::close_tabs(&opened_tabs, &used_tabs, |tab| {
        if let Ok(view) = super::browser::tab_view(tab) {
            keep("tab", tab, view);
        }
    });
}

fn read_terminal(handler: &McpHandler, session: &str, from_line: Option<i64>) -> Result<Value> {
    let ctx = unterm_mcp::handler::ConnectionContext::internal("web_settings");
    // The cursor first: it needs the terminal itself, where reading the
    // history of a closed one falls back to whichever is in front.
    let cursor = handler
        .handle(&ctx, "screen.cursor", &json!({"session_id": session}))
        .map_err(|e| anyhow!("{session} is closed: {e}"))?;
    let history = handler
        .handle(
            &ctx,
            "screen.scrollback_text",
            &match from_line {
                Some(from) => json!({"session_id": session, "escapes": true, "start_line": from.max(0)}),
                None => json!({"session_id": session, "escapes": true, "tail_lines": TERMINAL_HISTORY_ROWS}),
            },
        )
        .map_err(|e| anyhow!("{e}"))?;
    let field = |name: &str| history.get(name).cloned().unwrap_or(Value::Null);
    let digest = screen_digest(&[&field("text"), &field("first_row"), &field("cols"), &field("viewport_rows"), &cursor]);
    Ok(json!({
        "session_id": session,
        "text": field("text"),
        "first_row": field("first_row"),
        "row_count": field("row_count"),
        "cols": field("cols"),
        "rows": field("viewport_rows"),
        "cursor": cursor,
        "digest": digest,
    }))
}

/// A short fingerprint of what a read returned: a viewer hands it back and
/// is answered only when the terminal shows something else.
fn screen_digest(parts: &[&Value]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.to_string().bytes().chain([0xff]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// Longest a viewer's read is held open waiting for the terminal to change.
const TERMINAL_WAIT_MAX: Duration = Duration::from_secs(15);

/// Like [`terminal_screen`], but held open until what it returns differs
/// from `known` (a digest the viewer already has) or `wait` runs out: the
/// console's terminal sees output as it comes, without asking every moment.
pub fn terminal_screen_wait(
    handler: &McpHandler,
    session: &str,
    from_line: Option<i64>,
    known: Option<&str>,
    wait: Duration,
) -> Result<Value> {
    let first = terminal_screen(handler, session, from_line)?;
    let Some(known) = known.filter(|k| !k.is_empty()) else { return Ok(first) };
    if first.get("digest").and_then(Value::as_str) != Some(known) {
        return Ok(first);
    }
    let deadline = Instant::now() + wait.min(TERMINAL_WAIT_MAX);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(30));
        // Permission was checked by the first read; a terminal that closed
        // since answers with an error the viewer already handles.
        let now = read_terminal(handler, session, from_line)?;
        if now.get("digest").and_then(Value::as_str) != Some(known) {
            return Ok(now);
        }
    }
    Ok(first)
}

/// A live terminal's output exactly as it arrived, from byte `from` of
/// everything it printed (the newest stretch without one): what the console's
/// emulator needs to draw full-screen programs right -- the line view above
/// loses the carriage returns and trailing spaces they redraw with. Held open
/// until something new arrives or `wait` runs out, like [`terminal_screen_wait`].
/// `start` later than `from` means the bytes asked for are gone: start over.
pub fn terminal_raw_wait(handler: &McpHandler, session: &str, from: Option<u64>, wait: Duration) -> Result<Value> {
    if !console_may_use(handler, session)? {
        bail!("{session} is not a terminal an agent used");
    }
    let read = || -> Result<Value> {
        let out = handler
            .handle(
                &internal(),
                "screen.scrollback_text",
                &json!({"session_id": session, "raw": true, "raw_from": from}),
            )
            .map_err(|e| anyhow!("{session} is closed: {e}"))?;
        Ok(json!({
            "session_id": session,
            "raw": true,
            "text": out.get("text").cloned().unwrap_or(Value::Null),
            "start": out.get("start").cloned().unwrap_or(Value::Null),
            "end": out.get("end").cloned().unwrap_or(Value::Null),
        }))
    };
    let first = read()?;
    let caught_up = |v: &Value| from.is_some() && v.get("end").and_then(Value::as_u64) == from;
    if !caught_up(&first) || wait.is_zero() {
        return Ok(first);
    }
    let deadline = Instant::now() + wait.min(TERMINAL_WAIT_MAX);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        let now = read()?;
        if !caught_up(&now) {
            return Ok(now);
        }
    }
    Ok(first)
}

/// Keys the person typed into an agent's terminal from the console.
pub fn terminal_input(handler: &McpHandler, session: &str, input: &str) -> Result<Value> {
    if input.is_empty() || input.len() > TERMINAL_INPUT_MAX {
        bail!("input must be 1 to {TERMINAL_INPUT_MAX} bytes");
    }
    if !console_may_use(handler, session)? {
        bail!("{session} is not a terminal an agent used");
    }
    handler.person_input(session, input)?;
    Ok(json!({"session_id": session, "written": input.len()}))
}

/// Bring an agent's terminal to the front of an Unzoo One terminal window,
/// for a person to take over.
pub fn focus_terminal(handler: &McpHandler, session: &str) -> Result<Value> {
    // The person's own terminals too: "open in a separate window" from the
    // Terminal page is the same move as taking over an agent's.
    if !console_may_use(handler, session)? {
        bail!("{session} is not a terminal an agent used");
    }
    let ctx = unterm_mcp::handler::ConnectionContext::internal("web_settings");
    handler.handle(&ctx, "session.focus", &json!({"session_id": session})).map_err(|e| anyhow!("{e}"))
}

/// What an agent's tab shows now: its address, title and a picture.
pub fn tab_view(tab: &str) -> Result<Value> {
    if !used_by_an_agent("tabs", tab)? {
        bail!("{tab} is not a tab an agent used");
    }
    super::browser::tab_view(tab).or_else(|live| read_kept("tab", tab).ok_or(live))
}

/// Pages opened again after the run, so that something in them can be
/// pointed at, and since when. Closed when the person is done, or after
/// [`REOPENED_FOR`].
fn reopened() -> std::sync::MutexGuard<'static, std::collections::HashMap<String, std::time::Instant>> {
    static OPEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> = std::sync::OnceLock::new();
    OPEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

const REOPENED_FOR: std::time::Duration = std::time::Duration::from_secs(15 * 60);

fn close_forgotten() {
    let old: Vec<String> = reopened().iter().filter(|(_, since)| since.elapsed() > REOPENED_FOR).map(|(id, _)| id.clone()).collect();
    for tab in old {
        reopened().remove(&tab);
        let _ = super::browser::close_tab(&tab);
    }
}

/// The page a finished run left: the tab itself while it is open, else its
/// address in a new tab of the identity the task browses in.
fn reopen_tab(task: &str, tab: &str) -> Result<Value> {
    if !used_by_an_agent("tabs", tab)? {
        bail!("{tab} is not a tab an agent used");
    }
    if let Ok(view) = super::browser::tab_view(tab) {
        return Ok(view);
    }
    let kept = read_kept("tab", tab).ok_or_else(|| anyhow!("the page was not kept"))?;
    let task = console_task(&*store()?, task)?;
    let profile = super::browser::watch_profile(&browsing_as(&task, &run_settings()))?;
    let opened = super::browser::open_again(&profile, kept["url"].as_str().unwrap_or_default())?;
    reopened().insert(opened.clone(), std::time::Instant::now());
    super::browser::tab_view(&opened)
}

/// Bring an agent's tab to the front of Unzoo Browser.
pub fn activate_tab(tab: &str) -> Result<Value> {
    if !used_by_an_agent("tabs", tab)? {
        bail!("{tab} is not a tab an agent used");
    }
    super::browser::activate_tab(tab)
}

// ---- schedules -----------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Schedule {
    Daily { time: String },
    /// Monday to Friday.
    Weekdays { time: String },
    /// `weekday` counts from Monday = 1 to Sunday = 7.
    Weekly { time: String, weekday: u32 },
    /// Every `minutes` after the last run started (or the task was made).
    Every { minutes: u32 },
    /// Once, at a local `YYYY-MM-DDTHH:MM`.
    Once { at: String },
}

pub const MIN_EVERY: u32 = 5;
pub const MAX_EVERY: u32 = 7 * 24 * 60;

impl Schedule {
    /// Refuse a schedule that would never fire, when it is set.
    pub fn check(&self) -> Result<()> {
        match self {
            Schedule::Daily { time } | Schedule::Weekdays { time } | Schedule::Weekly { time, .. } => {
                NaiveTime::parse_from_str(time.trim(), "%H:%M").map_err(|_| anyhow!("not a time of day: {time}"))?;
            }
            Schedule::Every { minutes } if !(MIN_EVERY..=MAX_EVERY).contains(minutes) => {
                bail!("a task repeats every {MIN_EVERY} to {MAX_EVERY} minutes")
            }
            Schedule::Every { .. } => {}
            Schedule::Once { at } => {
                once_moment(at).ok_or_else(|| anyhow!("not a moment: {at}"))?;
            }
        }
        if let Schedule::Weekly { weekday, .. } = self {
            if !(1..=7).contains(weekday) {
                bail!("a weekday is 1 (Monday) to 7 (Sunday)");
            }
        }
        Ok(())
    }
}

fn once_moment(at: &str) -> Option<chrono::NaiveDateTime> {
    let at = at.trim();
    chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%dT%H:%M")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%dT%H:%M:%S"))
        .ok()
}

/// The most recent moment at or before `now` this schedule asked for a run.
/// `None` for one that repeats by interval, which has no fixed slots.
pub fn last_slot<Tz: TimeZone>(schedule: &Schedule, now: &DateTime<Tz>) -> Option<DateTime<Tz>> {
    let (time, days): (&String, &[u32]) = match schedule {
        Schedule::Daily { time } => (time, &[1, 2, 3, 4, 5, 6, 7]),
        Schedule::Weekdays { time } => (time, &[1, 2, 3, 4, 5]),
        Schedule::Weekly { time, weekday } => (time, std::slice::from_ref(weekday)),
        Schedule::Every { .. } => return None,
        Schedule::Once { at } => {
            let at = now.timezone().from_local_datetime(&once_moment(at)?).earliest()?;
            return (at <= *now).then_some(at);
        }
    };
    let time = NaiveTime::parse_from_str(time.trim(), "%H:%M").ok()?;
    let zone = now.timezone();
    let mut day = now.date_naive();
    for _ in 0..8 {
        if days.contains(&day.weekday().number_from_monday()) {
            // A time that does not exist that day (a DST gap) is skipped; one
            // that exists twice is taken the first time.
            if let Some(at) = zone.from_local_datetime(&day.and_time(time)).earliest() {
                if at <= *now {
                    return Some(at);
                }
            }
        }
        day = day.pred_opt()?;
    }
    None
}

/// Whether a scheduled task is due: its last slot came after it was made
/// and after its last run started.
pub fn is_due<Tz: TimeZone>(
    schedule: &Schedule,
    now: &DateTime<Tz>,
    created_at: &str,
    last_started_at: Option<&str>,
) -> bool {
    let parse = |text: &str| DateTime::parse_from_rfc3339(text).ok();
    let Some(created) = parse(created_at) else { return false };
    if let Schedule::Every { minutes } = schedule {
        if !(MIN_EVERY..=MAX_EVERY).contains(minutes) {
            return false;
        }
        let since = last_started_at.and_then(parse).map_or(created, |started| started.max(created));
        return now.fixed_offset() >= since + chrono::Duration::minutes(i64::from(*minutes));
    }
    let Some(slot) = last_slot(schedule, now) else { return false };
    if slot <= created {
        return false;
    }
    match last_started_at.and_then(parse) {
        Some(started) => started < slot,
        None => true,
    }
}

// ---- ids -----------------------------------------------------------------

/// The console names tasks and runs itself (`task-…`, `run-…`); the engine's
/// ids carry a kind prefix. The console's id is kept as is, behind it.
pub(crate) fn task_key(console_id: &str) -> Result<TaskId> {
    if console_id.is_empty() || console_id.len() > 200 {
        bail!("a task id is 1 to 200 characters");
    }
    TaskId::parse(&format!("tsk_{}", console_id.trim_start_matches("tsk_")))
}

fn run_key(console_id: &str) -> Result<RunId> {
    if console_id.is_empty() || console_id.len() > 200 {
        bail!("a run id is 1 to 200 characters");
    }
    RunId::parse(&format!("run_{}", console_id.trim_start_matches("run_")))
}

fn flag(task: &Task, key: &str) -> bool {
    task.detail.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn copy_of(task: &Task) -> Option<super::own_copy::Copy> {
    task.detail.get("copy").cloned().and_then(|c| serde_json::from_value(c).ok())
}

fn space_of(task: &Task) -> Option<String> {
    task.detail.get("space").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

/// The browser identity a task uses: its space's, else the one in settings.
fn browsing_as(task: &Task, settings: &RunSettings) -> String {
    space_of(task)
        .and_then(|space| super::spaces::get(&space).ok())
        .map(|space| space.browser_profile)
        .filter(|profile| !profile.is_empty())
        .unwrap_or_else(|| settings.browser_profile.clone())
}

/// What another agent working on the same task may use: the browser identity
/// and the connected services of the task's space, else the settings'.
pub(crate) fn space_terms(console_id: Option<&str>) -> Result<(String, Option<Vec<String>>)> {
    let settings = run_settings();
    let Some(task) = console_id.and_then(|id| store().and_then(|s| console_task(&s, id)).ok()) else {
        return Ok((settings.browser_profile, None));
    };
    let connectors = match space_of(&task) {
        Some(space) => super::spaces::get(&space)?.connectors,
        None => None,
    };
    Ok((browsing_as(&task, &settings), connectors))
}

/// What a session is kept to: the identity it browses in and, in a space,
/// that space's folder. Without a space only the folders of the spaces are
/// asked about.
fn confines_for(space: Option<&str>, browser_profile: &str, strict: bool) -> Result<unterm_services::confine::Confines> {
    let spaces = super::spaces::all()?;
    let mine = space.and_then(|id| spaces.iter().find(|s| s.id == id));
    let unnamed_profile = super::browser::reserved_profile();
    Ok(unterm_services::confine::Confines {
        browser_profile: if browser_profile.is_empty() { unnamed_profile.clone() } else { browser_profile.to_string() },
        unnamed_profile,
        space: strict || mine.is_some(),
        folder: mine.map(|s| s.folder.clone()).unwrap_or_default(),
        // A project's own folder may also be a space's.
        others: if strict {
            Vec::new()
        } else {
            spaces.iter().filter(|s| Some(s.id.as_str()) != space).map(|s| s.folder.clone()).filter(|f| !f.is_empty()).collect()
        },
    })
}

/// The space of a task, by its id in the console.
fn space_of_id(console_id: Option<&str>) -> Option<String> {
    let store = store().ok()?;
    space_of(&console_task(&store, console_id?).ok()?)
}

fn console_id_of(task: &Task) -> String {
    task.detail
        .get("console_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| task.id.as_str().trim_start_matches("tsk_").to_string())
}

fn store() -> Result<Arc<TaskStore>> {
    unterm_services::cockpit::fleet_store::tasks().ok_or_else(|| anyhow!("there is no task store"))
}

fn console_task(store: &TaskStore, console_id: &str) -> Result<Task> {
    let task = store
        .task(&task_key(console_id)?)?
        .ok_or_else(|| anyhow!("no task {console_id}"))?;
    if task.kind != KIND {
        bail!("{console_id} is not a console task");
    }
    Ok(task)
}

/// Runs the runtime is following in this process. A run the engine says is
/// running and that is not in here has nobody following it -- its process
/// died with the last Unterm -- and is closed as interrupted.
fn following() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Runs a person asked to stop. However the agent's CLI then reports its
/// end -- an interrupted turn, or a process that "exited in the middle of a
/// turn" -- the run was cancelled, not failed.
fn stopping() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

// ---- the views the console reads -----------------------------------------

fn run_view(run: &Run, step: Option<&Step>) -> Value {
    let detail = step.map(|s| s.detail.clone()).unwrap_or_else(|| json!({}));
    let field = |key: &str| detail.get(key).cloned().unwrap_or(Value::Null);
    json!({
        "id": detail.get("console_run_id").and_then(Value::as_str)
            .unwrap_or_else(|| run.id.as_str().trim_start_matches("run_")),
        "attempt": run.attempt,
        "state": run.state.as_str(),
        "started_at": run.started_at,
        "ended_at": run.ended_at,
        "trigger": field("trigger"),
        "agent": field("agent"),
        "adapter": field("adapter"),
        "session_id": field("session_id"),
        "summary": field("summary"),
        "error": field("error"),
        "error_code": field("error_code"),
        "waiting": detail.get("waiting").and_then(Value::as_bool).unwrap_or(false),
        "usage": field("usage"),
        "model": field("model"),
        "duration_seconds": field("duration_seconds"),
        "first_reply_seconds": field("first_reply_seconds"),
        "waiting_for": field("waiting_for"),
        "workdir": field("cwd"),
        "outputs": listed_outputs(&detail),
    })
}

/// A run as one turn of the conversation: [`run_view`] and what was said
/// both ways, and what the agent did in between.
fn turn_view(run: &Run, step: Option<&Step>) -> Value {
    let mut view = run_view(run, step);
    let detail = step.map(|s| &s.detail);
    for key in ["prompt", "reply", "closing", "fold", "activity", "continued", "terminals", "tabs", "purpose", "saved_skills", "skill_error", "helpers", "handovers", "attached", "memories", "proposed", "taken_over"] {
        view[key] = detail.and_then(|d| d.get(key)).cloned().unwrap_or(Value::Null);
    }
    for key in ["activity", "terminals", "tabs", "helpers"] {
        if view[key].is_null() {
            view[key] = json!([]);
        }
    }
    view
}

/// The most turns a conversation is read back with.
const MAX_THREAD: usize = 500;

/// One task as a conversation: the task, and every run oldest first, each
/// with its prompt, the agent's whole reply and what it did.
pub fn thread(console_id: &str) -> Result<Value> {
    let store = store()?;
    let task = console_task(&store, console_id)?;
    let mut runs = store.runs(&task.id)?;
    if runs.len() > MAX_THREAD {
        runs.drain(..runs.len() - MAX_THREAD);
    }
    let mut turns = Vec::with_capacity(runs.len());
    for run in &runs {
        let steps = store.steps(&run.id)?;
        turns.push(turn_view(run, steps.iter().find(|s| s.kind == STEP_KIND)));
    }
    let mut view = task_view(&store, &task)?;
    if let Some(map) = view.as_object_mut() {
        map.remove("runs");
    }
    view["turns"] = json!(turns);
    Ok(view)
}

fn task_view(store: &TaskStore, task: &Task) -> Result<Value> {
    let mut runs = store.runs(&task.id)?;
    runs.reverse();
    runs.truncate(20);
    let mut views = Vec::with_capacity(runs.len());
    for run in &runs {
        let steps = store.steps(&run.id)?;
        views.push(run_view(run, steps.iter().find(|s| s.kind == STEP_KIND)));
    }
    let detail = &task.detail;
    Ok(json!({
        "id": console_id_of(task),
        "title": task.title,
        "created_at": task.created_at,
        "updated_at": task.updated_at,
        "prompt": detail.get("prompt").cloned().unwrap_or(Value::Null),
        "schedule": detail.get("schedule").cloned().unwrap_or(Value::Null),
        "paused": detail.get("paused").and_then(Value::as_bool).unwrap_or(false),
        "console": detail.get("console").cloned().unwrap_or(Value::Null),
        "workdir": detail.get("workdir").cloned().unwrap_or(Value::Null),
        "watch": detail.get("watch").cloned().unwrap_or(Value::Null),
        "watch_status": watch_of(task).map(|watch| {
            let id = console_id_of(task);
            let mut status = super::console_watch::status(&id, &watch);
            if watch.needs_secret() {
                status["has_secret"] = json!(super::console_watch::has_secret(&id));
            }
            status
        }),
        "agent": detail.get("agent").cloned().unwrap_or(Value::Null),
        "keep_conversation": keeps_conversation(task),
        "triage": flag(task, "triage"),
        "isolate": flag(task, "isolate"),
        "copy": detail.get("copy").cloned().unwrap_or(Value::Null),
        "space": space_of(task),
        "queued": super::run_queue::list(&console_id_of(task)),
        "runs": views,
    }))
}

/// What agents are waiting on a person to do by hand -- sign in, pass a
/// check -- across every conversation that is still running, newest last.
/// The phone lists these with the questions.
pub fn waiting_handovers() -> Result<Vec<Value>> {
    let store = store()?;
    let mut out = Vec::new();
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        for run in store.runs(&task.id)?.iter().filter(|r| r.state == State::Running) {
            let steps = store.steps(&run.id)?;
            let Some(step) = steps.iter().find(|s| s.kind == STEP_KIND) else {
                continue;
            };
            let Some(handovers) = step.detail.get("handovers").and_then(Value::as_array) else {
                continue;
            };
            for handover in handovers.iter().filter(|h| h["state"] == "waiting") {
                out.push(json!({
                    "task_id": console_id_of(&task),
                    "run_id": run.id.as_str(),
                    "title": task.title,
                    "session_id": step.detail.get("session_id").cloned().unwrap_or(Value::Null),
                    "id": handover["id"],
                    "what": handover["what"],
                    "tab_id": handover["tab_id"],
                    "at": handover["at"],
                }));
            }
        }
    }
    Ok(out)
}

/// Every conversation's title, by its console id.
pub fn titles() -> Result<HashMap<String, String>> {
    let tasks = store()?.tasks()?;
    Ok(tasks.into_iter().filter(|t| t.kind == KIND).map(|t| (console_id_of(&t), t.title)).collect())
}

/// How far back a step nobody heard the end of is still asked about.
const LOST_DAYS: i64 = 14;
const LOST_RUNS: usize = 5;

/// The steps of a cut-off turn that reach outside this computer or cannot
/// be undone, were let through, and whose end was never heard: where each is
/// in the turn's record, and the record of it. Its helpers' steps too.
fn lost_steps(detail: &Value) -> Vec<(String, &Value)> {
    if !matches!(detail["error_code"].as_str(), Some("service_restarted" | "session_lost" | ASKED_AGAIN)) {
        return Vec::new();
    }
    let mut lists = vec![("/activity".to_string(), &detail["activity"])];
    for (n, helper) in detail["helpers"].as_array().into_iter().flatten().enumerate() {
        lists.push((format!("/helpers/{n}/activity"), &helper["activity"]));
    }
    let mut lost = Vec::new();
    for (path, list) in lists {
        for (n, step) in list.as_array().into_iter().flatten().enumerate() {
            let matters = !step["commit"].is_null()
                || matches!(step["risk"].as_str(), Some("external_side_effect" | "financial" | "destructive"));
            // A question nobody answered was never let through.
            let let_through = match step["request_id"].is_null() {
                true => step["decision"] != "deny",
                false => step["decision"] == "allow",
            };
            if matters && let_through && step["ok"].is_null() && step["settled"].is_null() {
                lost.push((format!("{path}/{n}"), step));
            }
        }
    }
    lost
}

/// Every such step across the conversations, for the person to look at.
pub fn lost_work() -> Result<Vec<Value>> {
    let store = store()?;
    let since = chrono::Utc::now() - chrono::Duration::days(LOST_DAYS);
    let mut out = Vec::new();
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        for run in store.runs(&task.id)?.iter().rev().take(LOST_RUNS) {
            let ended = matches!(run.state, State::Interrupted | State::Failed);
            if !ended || !DateTime::parse_from_rfc3339(&run.started_at).is_ok_and(|at| at > since) {
                continue;
            }
            let Some(step) = store.steps(&run.id)?.into_iter().find(|s| s.kind == STEP_KIND) else { continue };
            for (path, lost) in lost_steps(&step.detail) {
                out.push(json!({
                    "task_id": console_id_of(&task),
                    "title": task.title,
                    "run_id": run.id.as_str(),
                    "path": path,
                    "agent": step.detail["agent"],
                    "verb": lost["verb"],
                    "target": lost["target"],
                    "commit": lost["commit"],
                    "at": lost["at"].as_str().unwrap_or(&run.started_at),
                }));
            }
        }
    }
    Ok(out)
}

/// The person looked: such a step did happen, or did not. Only one that is
/// still in question.
pub fn settle_step(run: &str, path: &str, happened: bool) -> Result<()> {
    let store = store()?;
    let step = store
        .steps(&RunId::parse(run)?)?
        .into_iter()
        .find(|s| s.kind == STEP_KIND)
        .ok_or_else(|| anyhow!("no such run: {run}"))?;
    if !lost_steps(&step.detail).iter().any(|(known, _)| known == path) {
        bail!("that step is not in question any more");
    }
    let mut detail = step.detail.clone();
    let entry = detail.pointer_mut(path).ok_or_else(|| anyhow!("no such step"))?;
    entry["settled"] = json!({"happened": happened, "at": chrono::Utc::now().to_rfc3339()});
    let (verb, target) = (entry["verb"].clone(), entry["target"].clone());
    store.set_step_detail(&step.id, detail, step.state)?;
    unterm_services::audit_store::append(&json!({
        "at": chrono::Utc::now().to_rfc3339(),
        "event": "console.step_settled",
        "run_id": run, "step": path, "verb": verb, "target": target, "happened": happened,
    }));
    Ok(())
}

/// What an agent picking a cut-off conversation up again is told about the
/// steps it never heard back from, so it does not do them twice.
fn lost_note(detail: &Value) -> Option<String> {
    let mut lines = Vec::new();
    let mut settled = detail.clone();
    // Those the person has answered for are told too, with the answer.
    let mut told: Vec<(String, Option<bool>)> = Vec::new();
    let lists = std::iter::once("/activity".to_string())
        .chain((0..detail["helpers"].as_array().map_or(0, Vec::len)).map(|n| format!("/helpers/{n}/activity")));
    for list in lists {
        for (n, step) in settled.pointer_mut(&list).and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
            if let Some(answer) = step["settled"]["happened"].as_bool() {
                told.push((format!("{list}/{n}"), Some(answer)));
            }
            step["settled"] = Value::Null;
        }
    }
    for (path, step) in lost_steps(&settled) {
        let what = match step["commit"]["label"].as_str() {
            Some(label) => format!("{label} {}", step["commit"]["site"].as_str().unwrap_or_default()),
            None => format!("{} {}", step["verb"].as_str().unwrap_or("use"), step["target"].as_str().unwrap_or_default()),
        };
        let what: String = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
        let answer = match told.iter().find(|(known, _)| *known == path).and_then(|(_, answer)| *answer) {
            Some(true) => "the person looked: it did happen",
            Some(false) => "the person looked: it did not happen",
            None => "nobody has checked",
        };
        lines.push(format!("- {} {what:?}: {answer}", step["tool"].as_str().unwrap_or("tool")));
    }
    (!lines.is_empty()).then(|| {
        format!(
            "(Note from the app: this conversation was cut off before these steps answered, so each may or may not have happened:\n{}\n\
Do not repeat one that happened. For one nobody has checked, find out what actually happened before doing it again.)",
            lines.join("\n")
        )
    })
}

pub fn list() -> Result<Vec<Value>> {
    let store = store()?;
    let mut tasks: Vec<Task> = store.tasks()?.into_iter().filter(|t| t.kind == KIND).collect();
    tasks.reverse();
    tasks.iter().map(|task| task_view(&store, task)).collect()
}

// ---- writes --------------------------------------------------------------

/// What the console sends for one task. `console` is its own view of the
/// task, kept and handed back untouched.
#[derive(Debug, Default, Deserialize)]
pub struct Put {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub schedule: Option<Schedule>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub console: Value,
    /// Run when this changes, besides (or instead of) a schedule.
    #[serde(default)]
    pub watch: Option<Watch>,
    /// This task's own agent; the run settings' when absent.
    #[serde(default)]
    pub agent: Option<String>,
    /// Scheduled and watched runs continue the task's conversation.
    #[serde(default)]
    pub keep_conversation: bool,
    /// The watch's secret (a mail password, a calendar address), kept in
    /// the system's credential store, never in the task. Absent: keep the
    /// one already there.
    #[serde(default)]
    pub watch_secret: Option<String>,
    /// Look at a change quickly before a run for it (see `triage`). This and
    /// the two below keep what they are when absent.
    #[serde(default)]
    pub triage: Option<bool>,
    /// Work in its own copy of the project (see `own_copy`).
    #[serde(default)]
    pub isolate: Option<bool>,
    /// The space it belongs to; empty: none.
    #[serde(default)]
    pub space: Option<String>,
}

pub fn put(put: Put) -> Result<Value> {
    let title = put.title.trim();
    if title.is_empty() {
        bail!("a task needs a title");
    }
    if let Some(schedule) = &put.schedule {
        schedule.check()?;
    }
    if let Some(watch) = &put.watch {
        watch.check()?;
        let given = put.watch_secret.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if watch.needs_secret() {
            match given {
                Some(secret) => keep_watch_secret(&put.id, Some(watch), secret)?,
                None if !super::console_watch::has_secret(&put.id) => {
                    bail!("this watch needs its password or address")
                }
                None => {}
            }
        }
    }
    let agent = put.agent.as_deref().map(str::trim).filter(|a| !a.is_empty()).map(str::to_string);
    if let Some(agent) = &agent {
        if !super::agent_run::supports_hosted(agent) {
            bail!("{agent} cannot be run hosted, so its tool calls could not reach the inbox");
        }
    }
    let key = task_key(&put.id)?;
    let mut detail = json!({
        "console_id": put.id,
        "prompt": put.prompt.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()),
        "schedule": put.schedule,
        "paused": put.paused,
        "console": put.console,
        "watch": put.watch,
        "agent": agent,
        "keep_conversation": put.keep_conversation,
    });
    if let Some(space) = put.space.as_deref().filter(|s| !s.is_empty()) {
        super::spaces::get(space)?;
    }
    detail["triage"] = json!(put.triage);
    detail["isolate"] = json!(put.isolate);
    detail["space"] = json!(put.space);
    let store = store()?;
    let earlier = store.task(&key)?;
    if let Some(agent) = &agent {
        let had = earlier.as_ref().is_some_and(|t| t.detail["agent"] == agent.as_str());
        if !had && !run_settings().accepts(agent) {
            return Err(needs_acceptance(agent));
        }
    }
    match earlier {
        Some(existing) if existing.kind != KIND => bail!("{} is not a console task", put.id),
        Some(existing) => {
            for key in ["triage", "isolate", "space"] {
                if detail[key].is_null() {
                    detail[key] = existing.detail.get(key).cloned().unwrap_or(Value::Null);
                }
            }
            // The runtime's own: where the task works stays where it was,
            // and work on a code project keeps the terms it was made under.
            for key in ["workdir", "dev", "text_only", "copy"] {
                if let Some(kept) = existing.detail.get(key) {
                    detail[key] = kept.clone();
                }
            }
            store.set_task_title(&key, title)?;
            store.set_task_detail(&key, detail)?;
        }
        None => {
            store.create_task_as(key.clone(), KIND, title, detail)?;
        }
    }
    let task = store.task(&key)?.ok_or_else(|| anyhow!("the task vanished as it was written"))?;
    task_view(&store, &task)
}

/// A run `dev_work` asks for: reading reports, or work on one item.
pub(crate) struct DevTask {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub workdir: String,
    /// No tools: see `agent_run::text_only_args`.
    pub text_only: bool,
    pub agent: String,
    /// The person gave it full access; only for what is theirs to begin with,
    /// never for work that began with a stranger's words.
    pub full: bool,
}

fn is_dev(task: &Task) -> bool {
    task.detail.get("dev").and_then(Value::as_bool).unwrap_or(false)
}

fn is_text_only(task: &Task) -> bool {
    task.detail.get("text_only").and_then(Value::as_bool).unwrap_or(false)
}

/// Make or update the task and run it.
pub(crate) fn run_dev(handler: &McpHandler, ask: DevTask, follow_up: bool) -> Result<Value> {
    let fits = if ask.text_only { super::agent_run::supports_text_only } else { super::agent_run::supports_governed };
    if !fits(&ask.agent) {
        bail!("{} cannot be used for this", ask.agent);
    }
    let key = task_key(&ask.id)?;
    let store = store()?;
    let mut detail = json!({
        "console_id": ask.id,
        "prompt": ask.prompt,
        "paused": false,
        "agent": ask.agent,
        "dev": true,
        "full": ask.full && !ask.text_only,
        "text_only": ask.text_only,
        "workdir": ask.workdir,
    });
    match store.task(&key)? {
        Some(existing) => {
            if running_run(&store, &existing)?.is_some() {
                bail!("{} is already running", ask.id);
            }
            // What it was first asked, and the console's own view, stay.
            detail["console"] = existing.detail.get("console").cloned().unwrap_or(Value::Null);
            if follow_up {
                detail["prompt"] = existing.detail.get("prompt").cloned().unwrap_or(Value::Null);
            }
            store.set_task_title(&key, &ask.title)?;
            store.set_task_detail(&key, detail)?;
        }
        None => {
            store.create_task_as(key, KIND, &ask.title, detail)?;
        }
    }
    let request = RunRequest { task_id: ask.id, prompt: Some(ask.prompt), follow_up, ..RunRequest::default() };
    run(handler, request, "dev")
}

/// Whether this agent still has its conversation about the task. Not every
/// one keeps them, and one that starts anew knows nothing of the work.
pub(crate) fn remembers(console_id: &str, agent: &str) -> bool {
    let there = || -> Result<bool> {
        let store = store()?;
        let task = console_task(&store, console_id)?;
        Ok(latest_conversation(&store, &task, agent)?.is_some())
    };
    there().unwrap_or(false)
}

/// A task's latest run, as its conversation shows it.
pub(crate) fn latest_turn(console_id: &str) -> Result<Option<Value>> {
    let store = store()?;
    let task = console_task(&store, console_id)?;
    let Some(run) = store.runs(&task.id)?.pop() else { return Ok(None) };
    let steps = store.steps(&run.id)?;
    Ok(Some(turn_view(&run, steps.iter().find(|s| s.kind == STEP_KIND))))
}

pub fn delete(console_id: &str) -> Result<()> {
    let store = store()?;
    let task = console_task(&store, console_id)?;
    // A task going away takes its agent with it.
    let _ = stop(console_id);
    super::console_watch::forget(console_id);
    super::run_queue::forget(console_id);
    if let Err(error) = super::memory::forget_scope(&format!("task:{console_id}")) {
        log::warn!("the memories of {console_id} could not be forgotten: {error:#}");
    }
    if let Some(copy) = copy_of(&task) {
        super::own_copy::clear(&copy);
    }
    super::records::forget_task(task.id.as_str());
    store.delete_task(&task.id)
}

// ---- runs ----------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct RunRequest {
    pub task_id: String,
    /// The console's id for the run, when it already shows one.
    #[serde(default)]
    pub run_id: Option<String>,
    /// What to say this time; the task's prompt when absent.
    #[serde(default)]
    pub prompt: Option<String>,
    /// A session whose conversation this run continues.
    #[serde(default)]
    pub continue_from: Option<String>,
    /// Continue the task's own conversation: the latest run's session, found
    /// here so the caller need not know it. A new conversation when there is
    /// none to continue.
    #[serde(default)]
    pub follow_up: bool,
    /// Ask the agent to write what this conversation did as a skill, and take
    /// it in when the turn ends. Implies `follow_up`.
    #[serde(default)]
    pub save_skill: bool,
    /// What the person pointed at along with their words.
    #[serde(default)]
    pub attached: Vec<super::page_pick::Attached>,
    /// The agent that takes over from one that could not work, and why.
    #[serde(skip)]
    pub takes_over: Option<TakesOver>,
    /// Never more than this, whatever the run settings say: work handed over
    /// by another agent runs under that agent's terms at most.
    #[serde(skip)]
    pub autonomy_cap: Option<Autonomy>,
    /// This run only asks again what a stopped service cut off.
    #[serde(skip)]
    pub asked_again: Option<AskAgain>,
    /// This run goes on because the browser came back: the how manieth time.
    #[serde(skip)]
    pub browser_tries: u64,
}

/// One agent going on where another could not.
#[derive(Clone, Debug, PartialEq)]
pub struct TakesOver {
    pub agent: String,
    pub from: String,
    pub why: &'static str,
    /// What the one before used, as it reported it.
    pub spent: Value,
}

/// A question that was waiting when the service stopped.
#[derive(Clone, Debug, Default)]
pub struct AskAgain {
    task: String,
    session: String,
    step: Option<Step>,
    /// How many times it has been asked again, this one included.
    count: u64,
    /// The browser tabs its agent had opened: still open, for it to go on in.
    opened_tabs: Vec<String>,
}

const ASK_AGAIN_PROMPT: &str = "(Note from the app, not from the person: the background service restarted while you were waiting for the person. \
Your question got no answer and what you asked about was not done. That is not a yes. \
Check where things stand now, since pages and files may have changed, then carry on: \
if the step is still needed, try it again so the person is asked again, or hand it over to them again.)";

const UNATTENDED_NOTE: &str = "(Note from the app: the person chose to run this fully automatically and will not answer questions along the way. \
Do not stop to ask or to wait for a go-ahead: make reasonable choices, prefer ones that can be undone, and finish the work. \
A step that needs their own yes is skipped and you are told so; go on with the rest. \
End with what was done, what you decided for them, and what was skipped and is left for them.)";

fn autonomy_rank(level: Autonomy) -> u8 {
    match level {
        Autonomy::Cautious => 0,
        Autonomy::Balanced => 1,
        Autonomy::Autonomous => 2,
        Autonomy::Full => 3,
    }
}

/// A standing helper, as the hub is told about it.
#[derive(Clone, Debug, PartialEq)]
pub struct StandingHelper {
    pub id: String,
    pub title: String,
    pub agent: String,
    pub busy: bool,
}

/// Tasks that keep their conversation: helpers that remember their work,
/// which a hub may hand more of it to. Paused ones are not, nor those of
/// another space: what is said in one stays there.
pub fn standing_helpers(space: Option<&str>) -> Result<Vec<StandingHelper>> {
    let store = store()?;
    let default_agent = run_settings().agent;
    let mut found = Vec::new();
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        if space_of(&task).as_deref() != space.filter(|s| !s.is_empty()) {
            continue;
        }
        if !keeps_conversation(&task) || task.detail.get("paused").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let busy = store.runs(&task.id)?.iter().any(|r| r.state == State::Running);
        found.push(StandingHelper {
            id: console_id_of(&task),
            title: task.title.clone(),
            agent: task.detail.get("agent").and_then(Value::as_str).filter(|a| !a.is_empty()).unwrap_or(&default_agent).to_string(),
            busy,
        });
    }
    Ok(found)
}

/// The standing helper a hub names: its id, or its title (exactly, or the
/// one title that contains it).
fn find_helper(name: &str, space: Option<&str>) -> Result<StandingHelper> {
    let helpers = standing_helpers(space)?;
    let wanted = name.trim().to_lowercase();
    let listed = || helpers.iter().map(|h| format!("{:?} ({})", h.title, h.id)).collect::<Vec<_>>().join(", ");
    if let Some(found) = helpers.iter().find(|h| h.id.to_lowercase() == wanted || h.title.to_lowercase() == wanted) {
        return Ok(found.clone());
    }
    let partial: Vec<&StandingHelper> = helpers.iter().filter(|h| h.title.to_lowercase().contains(&wanted)).collect();
    match partial.as_slice() {
        [one] => Ok((*one).clone()),
        [] if helpers.is_empty() => bail!("there are no standing helpers; hand the work to an agent instead"),
        [] => bail!("no standing helper {name:?}; there are: {}", listed()),
        _ => bail!("{name:?} could be more than one standing helper: {}", listed()),
    }
}

const HELPER_PATIENCE: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 1 } else { 40 });

/// Hand a piece of work to a standing helper: a run of its task that
/// continues its conversation, under `cap` at most. Its questions go to its
/// own conversation and the inbox. The session it runs in, and how far its
/// events had come before (a continued session keeps its earlier ones).
pub fn hand_to_helper(handler: &McpHandler, from: Option<&str>, name: &str, prompt: &str, cap: Autonomy) -> Result<(String, String, usize)> {
    let space = space_of_id(from);
    // It does one thing at a time. What it is at may be nearly done, so wait
    // a little -- less than the shortest patience of an agent's tool call.
    let mut helper = find_helper(name, space.as_deref())?;
    let asked = std::time::Instant::now();
    while helper.busy && asked.elapsed() < HELPER_PATIENCE {
        std::thread::sleep(std::time::Duration::from_millis(500));
        helper = find_helper(name, space.as_deref())?;
    }
    if helper.busy {
        bail!("standing helper {:?} is still busy with its own work; do something else first, then hand it over again", helper.title);
    }
    let store = store()?;
    let task = console_task(&store, &helper.id)?;
    let earlier = latest_conversation(&store, &task, &helper.agent)?;
    let before = earlier
        .as_deref()
        .and_then(|session| agent_session::events(session, usize::MAX).ok())
        .map_or(0, |(_, count)| count);
    let view = run(
        handler,
        RunRequest {
            task_id: helper.id.clone(),
            prompt: Some(prompt.to_string()),
            follow_up: true,
            autonomy_cap: Some(cap),
            ..RunRequest::default()
        },
        "delegate",
    )?;
    if view["state"] == "failed" {
        bail!("standing helper {:?} did not start: {}", helper.title, view["error"].as_str().unwrap_or("unknown error"));
    }
    let session = view["session_id"]
        .as_str()
        .ok_or_else(|| anyhow!("standing helper {:?} started without a session", helper.title))?
        .to_string();
    let cursor = if earlier.as_deref() == Some(session.as_str()) { before } else { 0 };
    Ok((session, helper.agent, cursor))
}

/// The session of the task's latest run that can be continued: its agent
/// named a conversation (it has a resume record).
/// Only a conversation with the agent the task has now: one handed to
/// another agent since starts afresh with it.
fn latest_conversation(store: &TaskStore, task: &Task, agent: &str) -> Result<Option<String>> {
    for run in store.runs(&task.id)?.into_iter().rev() {
        let Some(step) = store.steps(&run.id)?.into_iter().find(|s| s.kind == STEP_KIND) else { continue };
        let Some(session) = step.detail.get("session_id").and_then(Value::as_str) else { continue };
        if let Ok(Some(record)) = agent_session::resume_record(session) {
            if super::agent_run::agent_of(&record.adapter) != Some(agent) {
                return Ok(None);
            }
            return Ok(Some(session.to_string()));
        }
    }
    Ok(None)
}

/// The record of the turn a session ran.
fn turn_of_session(store: &TaskStore, task: &Task, session: &str) -> Option<Value> {
    store.runs(&task.id).ok()?.into_iter().rev().find_map(|run| {
        let step = store.steps(&run.id).ok()?.into_iter().find(|s| s.kind == STEP_KIND)?;
        (step.detail["session_id"] == session).then_some(step.detail)
    })
}

/// What the task last told the person on its own, if its latest run was
/// one that started on its own and said something.
fn told_on_its_own(store: &TaskStore, task: &Task) -> Option<String> {
    let run = store.runs(&task.id).ok()?.into_iter().last()?;
    let step = store.steps(&run.id).ok()?.into_iter().find(|s| s.kind == STEP_KIND)?;
    if !matches!(step.detail.get("trigger").and_then(Value::as_str), Some("schedule" | "watch")) {
        return None;
    }
    step.detail.get("reply").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()).map(str::to_string)
}

fn watch_of(task: &Task) -> Option<Watch> {
    task.detail.get("watch").cloned().and_then(|w| serde_json::from_value(w).ok())
}

fn keeps_conversation(task: &Task) -> bool {
    task.detail.get("keep_conversation").and_then(Value::as_bool).unwrap_or(false)
}

/// What a task asks its agent: its prompt, else its title.
fn task_prompt(task: &Task) -> String {
    task.detail
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| task.title.clone())
}

fn running_run(store: &TaskStore, task: &Task) -> Result<Option<(Run, Option<Step>)>> {
    for run in store.runs(&task.id)? {
        if run.state == State::Running {
            let step = store.steps(&run.id)?.into_iter().find(|s| s.kind == STEP_KIND);
            return Ok(Some((run, step)));
        }
    }
    Ok(None)
}

/// Close a run with a verdict: the step's detail and state, then the run.
fn finish(store: &TaskStore, task: &TaskId, run: &RunId, step: &StepId, detail: Value, state: State) {
    if let Err(error) = store.set_step_detail(step, detail, state) {
        log::warn!("console run {run}: could not write the step: {error:#}");
    }
    let current = store.runs(task).ok().and_then(|runs| runs.into_iter().find(|r| r.id == *run));
    if let Some(current) = current {
        if current.state == State::Running {
            if let Err(error) = store.finish_run(run, state, current.version) {
                log::warn!("console run {run}: could not close it: {error:#}");
            }
        }
    }
    following().lock().unwrap().remove(run.as_str());
}

/// Start a run of a task: the agent in the run settings, hosted, followed by
/// a thread of the runtime's own until its turn ends.
pub fn run(handler: &McpHandler, request: RunRequest, trigger: &str) -> Result<Value> {
    let store = store()?;
    let task = console_task(&store, &request.task_id)?;
    if running_run(&store, &task)?.is_some() {
        bail!("{} is already running", request.task_id);
    }
    // Going on with a question that was cut off is not new spending.
    if trigger != "restart" {
        if let Some(reached) = run_settings().limits.reached(&spent_today(&store)?) {
            use super::usage::Reached;
            bail!("[daily_limit] {}", match reached {
                Reached::Runs => "runs",
                Reached::Tokens => "tokens",
                Reached::Cost => "cost",
            });
        }
    }
    let mut request = request;
    request.attached.truncate(super::page_pick::MAX_ATTACHED);
    if request.save_skill {
        request.prompt = Some(super::skills::save_prompt());
        request.follow_up = true;
    }
    let prompt = request
        .prompt
        .clone()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| task_prompt(&task));
    // What the person said, for the reviewer of a sending step: the message
    // they typed, or the task they saved when it runs on its own. Work
    // another agent handed over, and the app's own instructions, are not.
    let person_words: Value = match trigger {
        "delegate" | "dev" | "restart" | "browser" => Value::Null,
        _ if request.save_skill => Value::Null,
        "schedule" | "watch" => json!(task_prompt(&task)),
        _ => json!(prompt),
    };
    // A run that starts on its own decides whether it should interrupt the
    // person, by the rules they taught it and the hour.
    let agent_prompt = if matches!(trigger, "schedule" | "watch") {
        format!("{prompt}\n\n{}", super::tell_rules::run_note(&super::tell_rules::load(), chrono::Local::now()))
    } else {
        prompt.clone()
    };
    let mut settings = run_settings();
    let text_only = is_text_only(&task);
    set_terms(&mut settings, &task, request.autonomy_cap);
    // A standing helper's own agent.
    if let Some(agent) = task.detail.get("agent").and_then(Value::as_str).filter(|a| !a.is_empty()) {
        settings.agent = agent.to_string();
    }
    if let Some(takes_over) = &request.takes_over {
        settings.agent = takes_over.agent.clone();
    }
    // Work on a code project has its own folder and its own terms.
    let own = !is_dev(&task) && !text_only;
    let space = if own { space_of(&task) } else { None };
    let mut connectors: Option<Vec<String>> = None;
    let mut server = String::new();
    if let Some(space) = &space {
        let space = super::spaces::get(space)?;
        connectors = space.connectors.clone();
        server = space.server.clone();
        if space.archived {
            bail!("[space_archived] {}", space.name);
        }
        if !space.trusted() {
            bail!("[space_not_trusted] {}", space.name);
        }
        settings.cwd = space.folder;
        if !space.browser_profile.is_empty() {
            settings.browser_profile = space.browser_profile;
        }
    }
    let workdir = workdir_for(&store, &task, &settings)?;
    let agent_prompt =
        if settings.unattended && !text_only { format!("{agent_prompt}\n\n{UNATTENDED_NOTE}") } else { agent_prompt };
    // The person answering something a task told them on its own: read the
    // answer for how they want to be told, in the background.
    if matches!(trigger, "manual" | "continue") && !request.save_skill {
        if let Some(reply) = request.prompt.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            if let Some(told) = told_on_its_own(&store, &task) {
                if let Ok(argv) = super::agent_run::session_command(&settings.agent, &json!({"hosted": false})) {
                    let argv: Vec<String> = argv.iter().filter_map(|a| a.as_str().map(str::to_string)).collect();
                    let adapter = super::agent_run::adapter_name(&settings.agent).to_string();
                    super::tell_rules::learn_in_background(argv, adapter, told, reply.to_string());
                }
            }
        }
    }
    let continue_from = match &request.continue_from {
        Some(session) => Some(session.clone()),
        None if request.follow_up => latest_conversation(&store, &task, &settings.agent)?,
        None => None,
    };
    // What was said in one space stays there.
    let same_space = |detail: &Value| detail["space"].as_str() == space.as_deref();
    let continue_from = continue_from.filter(|s| turn_of_session(&store, &task, s).is_none_or(|d| same_space(&d)));
    let agent_prompt = if request.attached.is_empty() {
        agent_prompt
    } else {
        format!("{agent_prompt}\n\n{}", super::page_pick::note(&request.attached))
    };
    // Another agent than before shares no conversation with it: it is told
    // what was asked and done.
    let told_before = if own && continue_from.is_none() && (request.follow_up || request.takes_over.is_some()) {
        let turns: Vec<Value> = turns_of(&store, &task)?.into_iter().filter(|d| same_space(d)).collect();
        super::usage::handoff(&turns)
    } else {
        None
    };
    let remembered = if own {
        super::memory::for_run(&console_id_of(&task), space.as_deref(), chrono::Local::now().date_naive())
    } else {
        None
    };
    let mut agent_prompt = agent_prompt;
    if !server.is_empty() {
        agent_prompt.push_str("\n\n");
        agent_prompt.push_str(&super::spaces::server_note(&server));
    }
    for note in [told_before.as_deref(), remembered.as_ref().map(|(told, _)| told.as_str())].into_iter().flatten() {
        agent_prompt.push_str("\n\n");
        agent_prompt.push_str(note);
    }
    if own && matches!(trigger, "manual" | "continue") && !request.save_skill {
        agent_prompt.push_str("\n\n");
        agent_prompt.push_str(super::memory::PROPOSE_NOTE);
    }
    let console_run_id = request
        .run_id
        .clone()
        .unwrap_or_else(|| format!("run-{}-{}", trigger, uuid::Uuid::new_v4().simple()));
    let run_id = run_key(&console_run_id)?;
    let step_id = format!("{console_run_id}-step-1");
    let console_task_id = console_id_of(&task);

    // One at a time, however many ask at once: looked at again with the door
    // closed behind.
    let run = {
        static DOOR: Mutex<()> = Mutex::new(());
        let _door = DOOR.lock().unwrap_or_else(|e| e.into_inner());
        if running_run(&store, &task)?.is_some() {
            bail!("{} is already running", request.task_id);
        }
        following().lock().unwrap().insert(run_id.as_str().to_string());
        match store.start_run_as(&task.id, run_id.clone()) {
            Ok(run) => run,
            Err(error) => {
                following().lock().unwrap().remove(run_id.as_str());
                return Err(error);
            }
        }
    };
    // Work on a code project began with strangers' words: kept to its one
    // identity as strictly as a space is.
    let confines = confines_for(space.as_deref(), &settings.browser_profile, is_dev(&task))?;
    let mut detail = json!({
        "console_run_id": console_run_id,
        "trigger": trigger,
        "agent": settings.agent,
        "prompt": prompt,
        "cwd": workdir,
    });
    if let Some(cap) = request.autonomy_cap {
        detail["autonomy_cap"] = json!(cap.as_str());
    }
    if request.follow_up || request.continue_from.is_some() {
        detail["continued"] = json!(continue_from.is_some());
    }
    if let Some(space) = &space {
        detail["space"] = json!(space);
    }
    if !request.attached.is_empty() {
        detail["attached"] = json!(request.attached);
    }
    if let Some((_, ids)) = &remembered {
        detail["memories"] = json!(ids);
    }
    if let Some(takes_over) = &request.takes_over {
        detail["taken_over"] = json!({"from": takes_over.from, "why": takes_over.why, "told_before": told_before.is_some(), "spent": takes_over.spent});
    }
    if request.save_skill {
        detail["purpose"] = json!("save_skill");
    }
    if let Some(again) = &request.asked_again {
        detail["purpose"] = json!("ask_again");
        detail["asked_again"] = json!(again.count);
        detail["opened_tabs"] = json!(again.opened_tabs);
    }
    if request.browser_tries > 0 {
        detail["purpose"] = json!("browser_back");
        detail["browser_tries"] = json!(request.browser_tries);
    }
    let agent_prompt = match continue_from.as_deref().and_then(|s| turn_of_session(&store, &task, s)).and_then(|d| lost_note(&d)) {
        Some(note) => format!("{agent_prompt}\n\n{note}"),
        None => agent_prompt,
    };
    let step = store.request_step_with_detail(&run.id, STEP_KIND, None, detail.clone())?.step().clone();
    store.set_step_detail(&step.id, detail.clone(), State::Running)?;

    let resumed = match &continue_from {
        Some(session) => {
            let ctx = unterm_mcp::handler::ConnectionContext::internal("web_settings");
            // The environment is not kept from the earlier session; the
            // skills it was handed are handed again.
            let record = agent_session::resume_record(session).ok().flatten();
            let skills = record.as_ref().and_then(|record| {
                let terms = super::agent_run::Terms {
                    browser_profile: Some(settings.browser_profile.clone()).filter(|p| !p.is_empty()),
                    helper: false,
                    connectors: connectors.clone(),
                    space: space.clone(),
                };
                super::agent_run::session_env(&record.adapter, record.governed, text_only, &terms)
            });
            // Today's command line for the same agent: the conversation is
            // continued, the instructions (its own browser profile, handing
            // over, what is asked) are the ones a new conversation gets.
            let command = record.as_ref().and_then(|record| {
                let agent = super::agent_run::agent_of(&record.adapter)?;
                super::agent_run::session_command(
                    agent,
                    &json!({
                        "governed": record.governed,
                        "text_only": text_only,
                        "hosted": true,
                        "browser_profile": settings.browser_profile,
                        "connectors": connectors,
                        "space": space,
                    }),
                )
                .map_err(|(_, _, why)| log::warn!("continued on the earlier command line: {why}"))
                .ok()
            });
            handler
                .handle(
                    &ctx,
                    "agent_session.resume",
                    &json!({
                        "env": skills,
                        "command": command,
                        "session_id": session,
                        "no_tools": text_only,
                        "prompt": if text_only || record.as_ref().is_some_and(|r| r.governed) {
                            agent_prompt.clone()
                        } else {
                            super::agent_run::with_deliverables_note(&agent_prompt)
                        },
                        // Today's level, not the one the conversation began under.
                        "autonomy": settings.autonomy.as_str(),
                        "unattended": settings.unattended,
                        "confines": confines,
                        "person_words": person_words,
                        "task_id": console_task_id,
                        "run_id": console_run_id,
                        "step_id": step_id,
                    }),
                )
                .map(Some)
                .map_err(|e| e.to_string())
        }
        None => Ok(None),
    };
    // A conversation that cannot be picked up again (its agent's own record
    // of it is gone) is started afresh rather than failing the message.
    let resumed = match resumed {
        Err(message) if request.follow_up && request.continue_from.is_none() => {
            log::warn!("console run {console_run_id}: could not continue, starting afresh: {message}");
            detail["continued"] = json!(false);
            Ok(None)
        }
        other => other,
    };
    let started = match resumed {
        Ok(Some(value)) => Ok(value),
        Err(message) => Err(message),
        Ok(None) => {
            let governed = settings.governed && super::agent_run::supports_governed(&settings.agent);
            let mut body = json!({
                "agent": settings.agent,
                "text_only": text_only,
                "prompt": if governed || text_only { agent_prompt.clone() } else { super::agent_run::with_deliverables_note(&agent_prompt) },
                "hosted": true,
                "governed": governed,
                "autonomy": settings.autonomy.as_str(),
                "unattended": settings.unattended,
                "confines": confines,
                "browser_profile": settings.browser_profile,
                "connectors": connectors,
                "space": space,
                "person_words": person_words,
                "task_id": console_task_id,
                "run_id": console_run_id,
                "step_id": step_id,
            });
            body["cwd"] = json!(workdir);
            super::agent_run::start_session(handler, &body).map_err(|(_, _, message)| message)
        }
    };
    let started = match started {
        Ok(value) => value,
        Err(message) => {
            detail["error"] = json!(message);
            detail["error_code"] = json!("start_failed");
            finish(&store, &task.id, &run.id, &step.id, detail.clone(), State::Failed);
            if let Some(next) = who_takes_over(&task, &detail, &message) {
                return run_as(handler, &task, &detail, next, trigger);
            }
            let run = store.runs(&task.id)?.into_iter().find(|r| r.id == run.id).unwrap_or(run);
            return Ok(run_view(&run, store.step(&step.id)?.as_ref()));
        }
    };
    let session_id = started
        .pointer("/session/session_id")
        .or_else(|| started.get("session_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("the agent started but no session id came back"))?
        .to_string();
    detail["session_id"] = json!(session_id);
    if let Some(adapter) = started.get("adapter").and_then(Value::as_str) {
        detail["adapter"] = json!(adapter);
    }
    store.set_step_detail(&step.id, detail.clone(), State::Running)?;
    // The person may have changed it while the agent was starting.
    if let Err(error) = refresh_terms(&store, &task.id) {
        log::warn!("console run {console_run_id}: {error:#}");
    }

    let (follow_task, follow_run, follow_step) = (task.id.clone(), run.id.clone(), step.id.clone());
    std::thread::Builder::new()
        .name("console-run".into())
        .spawn(move || follow(follow_task, follow_run, follow_step, session_id, detail))
        .context("could not start following the run")?;

    let run = store.runs(&task.id)?.into_iter().find(|r| r.id == run.id).unwrap_or(run);
    Ok(run_view(&run, store.step(&step.id)?.as_ref()))
}

/// What one pass over a session's new events learned.
#[derive(Default)]
struct Turn {
    text: String,
    error: Option<String>,
    /// Why the runtime itself ended the turn, for the console to say in the
    /// reader's language; `None` when the agent reported its own error.
    error_code: Option<&'static str>,
    waiting: bool,
    ended: Option<String>,
    /// Something other than the answer came since its last words -- a tool
    /// call, a question -- so the next words are a new paragraph.
    paragraph: bool,
    /// Where in the text it spoke again after using a tool.
    spoke: Vec<usize>,
    called: bool,
    /// What the agent did, one entry per tool call, in order.
    activity: Vec<Value>,
    /// Where it works, for judging its edits.
    cwd: Option<String>,
    /// Terminal sessions it used (Unterm's ids), in the order first seen.
    terminals: Vec<String>,
    /// Unzoo Browser tabs it used.
    tabs: Vec<String>,
    /// The terminals and tabs it opened itself: closed when the run ends.
    opened_terminals: Vec<String>,
    opened_tabs: Vec<String>,
    /// What it asked the person to do themselves (sign in, solve a
    /// captcha), and whether they did.
    handovers: Vec<Value>,
    /// The model it said it runs on.
    model: Option<String>,
    /// Its last call to the browser failed.
    browser_failed: bool,
}

impl Turn {
    fn read(&mut self, event: &Value) {
        match event.get("event").and_then(Value::as_str).unwrap_or_default() {
            "turn.started" => {
                self.model = event["model"].as_str().map(str::to_string).or(self.model.take());
            }
            "output.delta" if event.get("stream").and_then(Value::as_str) != Some("reasoning") => {
                if let Some(text) = event.get("text").and_then(Value::as_str) {
                    if self.paragraph && !self.text.is_empty() && !text.trim().is_empty() {
                        self.text.truncate(self.text.trim_end().len());
                        self.text.push_str("\n\n");
                    }
                    if !text.trim().is_empty() {
                        self.paragraph = false;
                        if std::mem::take(&mut self.called) {
                            self.spoke.push(self.text.len());
                        }
                    }
                    self.text.push_str(text);
                }
                return;
            }
            "error" => {
                self.error = event
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or(self.error.take());
            }
            "tool_call.requested" => {
                self.called = true;
                self.tool_requested(event);
            }
            "tool_call.result" => {
                let id = event.get("external_call_id").and_then(Value::as_str);
                let mut tool = None;
                if let Some(entry) =
                    self.activity.iter_mut().rev().find(|a| id.is_some() && a["call_id"].as_str() == id)
                {
                    entry["ok"] = event.get("ok").cloned().unwrap_or(Value::Null);
                    tool = entry["tool"].as_str().map(str::to_string);
                }
                if tool.as_deref().is_some_and(|tool| from_server(tool, "unzoo")) {
                    self.browser_failed = event.get("ok").and_then(Value::as_bool) == Some(false);
                }
                // What a terminal or a tab was opened as is only in the
                // answer: `session.create` and `tab_create` name it there.
                if let (Some(tool), Some(output)) = (tool, event.get("output").and_then(Value::as_str)) {
                    let ok = event.get("ok").and_then(Value::as_bool) != Some(false);
                    if from_server(&tool, "unterm") {
                        if let Some(session) = id_after(output, "session_id") {
                            self.note_terminal(&session);
                            if ok && tool.replace('.', "_").ends_with("session_create") && !self.opened_terminals.contains(&session) {
                                self.opened_terminals.push(session);
                            }
                        }
                    } else if from_server(&tool, "unzoo") {
                        if let Some(tab) = id_after(output, "tab_id") {
                            self.note_tab(&tab);
                            if ok && tool.replace('.', "_").ends_with("tab_create") && !self.opened_tabs.contains(&tab) {
                                self.opened_tabs.push(tab);
                            }
                        }
                    }
                }
            }
            "handover.requested" => {
                let handover = &event["handover"];
                if let Some(tab) = scalar_id(&handover["tab_id"]) {
                    self.note_tab(&tab);
                }
                if self.handovers.len() < 32 {
                    self.handovers.push(json!({
                        "id": handover["id"],
                        "what": handover["what"],
                        "tab_id": scalar_id(&handover["tab_id"]),
                        "state": "waiting",
                        "at": event.get("at").cloned().unwrap_or(Value::Null),
                    }));
                }
            }
            "handover.resolved" => {
                let handover = &event["handover"];
                if let Some(entry) = self.handovers.iter_mut().find(|h| h["id"] == handover["id"]) {
                    entry["state"] = handover["state"].clone();
                    entry["note"] = handover["note"].clone();
                }
            }
            "approval.requested" => {
                self.waiting = true;
                self.approval_requested(event);
            }
            "approval.resolved" => {
                self.waiting = false;
                self.approval_resolved(event);
            }
            "approval.reviewed" => {
                let approval = &event["approval"];
                let request = &approval["request_id"];
                if let Some(entry) = self.activity.iter_mut().rev().find(|a| a.get("request_id") == Some(request)) {
                    entry["review"] = approval["review"].clone();
                }
            }
            "turn.completed" | "session.closed" => {
                self.ended = Some(event.get("state").and_then(Value::as_str).unwrap_or("finished").to_string());
            }
            _ => {}
        }
        self.paragraph = true;
    }

    fn tool_requested(&mut self, event: &Value) {
        if self.activity.len() >= MAX_ACTIVITY {
            return;
        }
        let call = &event["tool_call"];
        let tool = call["tool"].as_str().unwrap_or("tool");
        // The CLI looking up its own tools is not something it did.
        if HOUSEKEEPING_TOOLS.contains(&tool) {
            return;
        }
        let arguments = &call["arguments"];
        if from_server(tool, "unterm") {
            for key in ["session_id", "pane_id", "id"] {
                if let Some(session) = scalar_id(&arguments[key]) {
                    self.note_terminal(&session);
                    break;
                }
            }
        } else if from_server(tool, "unzoo") {
            if let Some(tab) = scalar_id(&arguments["tab_id"]) {
                self.note_tab(&tab);
            }
        }
        let (verb, target) = tool_risk::describe_in(tool, arguments, self.cwd.as_deref());
        let risk = tool_risk::classify(tool, arguments, self.cwd.as_deref());
        self.activity.push(json!({
            "call_id": call["external_call_id"],
            "tool": tool,
            "verb": verb,
            "target": target,
            "risk": risk.map(|r| r.as_str()),
            "at": event.get("at").cloned().unwrap_or(Value::Null),
        }));
    }

    /// A question about a call: matched to the call it is about (the latest
    /// one of that tool not yet asked about), or recorded by itself when the
    /// CLI asks before it says it is calling.
    fn approval_requested(&mut self, event: &Value) {
        let approval = &event["approval"];
        let tool = approval["tool_call"]["tool"].as_str().unwrap_or("tool").to_string();
        let request = approval["request_id"].clone();
        let room = self.activity.len() < MAX_ACTIVITY;
        let entry = self
            .activity
            .iter_mut()
            .rev()
            .find(|a| a["tool"].as_str() == Some(tool.as_str()) && a.get("request_id").is_none());
        match entry {
            Some(entry) => {
                entry["request_id"] = request;
                if let Some(risk) = approval.get("risk") {
                    entry["risk"] = risk.clone();
                }
                for key in ["consequence", "commit", "repeat", "review", "reaches_out"] {
                    if let Some(value) = approval.get(key) {
                        entry[key] = value.clone();
                    }
                }
            }
            None if room => {
                let arguments = &approval["tool_call"]["arguments"];
                let (verb, target) = tool_risk::describe_in(&tool, arguments, self.cwd.as_deref());
                let risk = approval.get("risk").cloned().unwrap_or_else(|| {
                    json!(tool_risk::classify(&tool, arguments, self.cwd.as_deref()).map(|r| r.as_str()))
                });
                let mut entry = json!({
                    "tool": tool,
                    "verb": verb,
                    "target": target,
                    "risk": risk,
                    "request_id": request,
                    "at": event.get("at").cloned().unwrap_or(Value::Null),
                });
                for key in ["consequence", "commit", "repeat", "review", "reaches_out"] {
                    if let Some(value) = approval.get(key) {
                        entry[key] = value.clone();
                    }
                }
                self.activity.push(entry);
            }
            None => {}
        }
    }

    fn approval_resolved(&mut self, event: &Value) {
        let approval = &event["approval"];
        let request = &approval["request_id"];
        if let Some(entry) = self.activity.iter_mut().rev().find(|a| a.get("request_id") == Some(request)) {
            // `caller` is whoever answered through the API: a person, at the
            // console or in the inbox.
            let by = match approval["decided_by"].as_str() {
                Some("caller") | None => "person",
                Some(other) => other,
            };
            entry["decided_by"] = json!(by);
            entry["decision"] = json!(if approval["decision"] == "deny" { "deny" } else { "allow" });
            if let Some(reason) = approval.get("reason") {
                let state = if approval["decision"] == "deny" { "ask" } else { "allow" };
                entry["review"] = json!({"state": state, "reason": reason});
            }
        }
    }

    fn note_terminal(&mut self, session: &str) {
        if !self.terminals.iter().any(|known| known == session) && self.terminals.len() < 32 {
            self.terminals.push(session.to_string());
        }
    }

    fn note_tab(&mut self, tab: &str) {
        if !self.tabs.iter().any(|known| known == tab) && self.tabs.len() < 32 {
            self.tabs.push(tab.to_string());
        }
    }

    /// Everything the agent said this turn, as its reply. A very long reply
    /// keeps its beginning and its end.
    fn reply(&self) -> String {
        Self::shortened(self.text.trim())
    }

    /// What it said when it was through, without what it said to itself on
    /// the way ("still building, I wait"). Its report may be followed by a
    /// last small step and a word on it: from the last part that is one.
    fn closing(&self) -> String {
        let mut end = self.text.len();
        for &from in self.spoke.iter().rev() {
            if self.text[from..end].trim().chars().count() >= REPORT {
                return Self::shortened(self.text[from..].trim());
            }
            end = from;
        }
        let last = self.spoke.last().map_or("", |&from| self.text[from..].trim());
        let whole = self.text[..end].trim().chars().count() >= REPORT || last.chars().count() < 20;
        if whole { self.reply() } else { last.to_string() }
    }

    fn shortened(text: &str) -> String {
        if text.len() <= MAX_REPLY {
            return text.to_string();
        }
        let mut head = MAX_REPLY / 2;
        while !text.is_char_boundary(head) {
            head -= 1;
        }
        let mut tail = text.len() - MAX_REPLY / 2;
        while !text.is_char_boundary(tail) {
            tail += 1;
        }
        format!("{}\n\n…\n\n{}", &text[..head], &text[tail..])
    }

    /// The agent's last words, as the run's summary.
    fn summary(&self) -> String {
        let text = self.text.trim();
        let chars: Vec<char> = text.chars().collect();
        if chars.len() <= 600 {
            text.to_string()
        } else {
            format!("…{}", chars[chars.len() - 600..].iter().collect::<String>())
        }
    }
}

/// A helper the conversation's agent handed work to, as the console follows
/// it: what it did and said, read from its own events.
struct Followed {
    session: String,
    agent: String,
    prompt: String,
    cursor: usize,
    turn: Turn,
    waiting: bool,
    /// Something to write down since the step was last saved.
    changed: bool,
}

/// Read every helper's new events. True when any of them got on, or waits
/// for a person -- the conversation's agent is waiting on them, not stuck.
fn follow_helpers(hub: &str, followed: &mut Vec<Followed>, cwd: Option<&str>) -> bool {
    for helper in super::helpers::of(hub) {
        match followed.iter_mut().find(|f| f.session == helper.session_id) {
            Some(known) => {
                if known.prompt != helper.prompt {
                    // Continued with more work: a new turn of the same helper.
                    known.prompt = helper.prompt;
                    known.turn.ended = None;
                    known.turn.text.clear();
                    known.turn.spoke.clear();
                    known.changed = true;
                }
            }
            None => followed.push(Followed {
                session: helper.session_id,
                agent: helper.agent,
                prompt: helper.prompt,
                cursor: 0,
                turn: Turn { cwd: cwd.map(str::to_string), ..Turn::default() },
                waiting: false,
                changed: true,
            }),
        }
    }
    let mut progressed = false;
    for helper in followed.iter_mut() {
        if let Ok((events, next)) = agent_session::events(&helper.session, helper.cursor) {
            if !events.is_empty() {
                progressed = true;
                helper.changed = true;
            }
            helper.cursor = next;
            for event in &events {
                helper.turn.read(event);
            }
            let pending = agent_session::pending_approvals(&helper.session).is_ok_and(|p| !p.is_empty());
            let waiting = pending || helper.turn.waiting;
            if waiting != helper.waiting {
                helper.waiting = waiting;
                helper.changed = true;
            }
            progressed |= waiting;
        }
    }
    progressed
}

fn helpers_view(followed: &mut [Followed]) -> Value {
    Value::Array(
        followed
            .iter_mut()
            .map(|helper| {
                helper.changed = false;
                let state = match helper.turn.ended.as_deref() {
                    None if helper.waiting => "waiting",
                    None => "working",
                    Some("finished" | "exited" | "succeeded") => "done",
                    Some("interrupted" | "cancelled") => "stopped",
                    Some(_) => "failed",
                };
                json!({
                    "session_id": helper.session,
                    "agent": helper.agent,
                    "prompt": helper.prompt,
                    "state": state,
                    "waiting": helper.waiting,
                    "reply": helper.turn.reply(),
                    "error": helper.turn.error,
                    "activity": helper.turn.activity,
                    "terminals": helper.turn.terminals,
                    "tabs": helper.turn.tabs,
                })
            })
            .collect(),
    )
}

/// Whether the computer slept through a short wait: either clock says far
/// more time passed than was waited for. Some systems' steady clock stops in
/// sleep and some keep it running.
fn was_away(steady: Duration, clock: Duration) -> bool {
    steady.max(clock) > POLL + Duration::from_secs(30)
}

/// How many times in a row a task is picked up again because the browser
/// came back, before it is left to the person.
const BROWSER_TRIES: u64 = 3;

const BROWSER_BACK: &str = "(Note from the app: Unzoo Browser answers again. Go on with what was waiting for it. \
Look at what is already done before you repeat a step.)";

/// A task whose last run stopped for want of the browser, now that it
/// answers. `None`: not waiting, or tried enough.
fn waited_for_browser(turns: &[Value]) -> Option<u64> {
    let last = turns.last()?;
    if last["waiting_for"] != "browser" || last["trigger"] == "delegate" {
        return None;
    }
    let tries = last["browser_tries"].as_u64().unwrap_or(0);
    (tries < BROWSER_TRIES).then_some(tries + 1)
}

/// A turn cut off with its program gone, and nobody asked for that: it
/// crashed or was killed. "Stopped" would read as the person's doing.
fn died(ended: &str, process_gone: bool) -> bool {
    process_gone && matches!(ended, "interrupted" | "cancelled")
}

/// How a session's ending reads as a run's verdict.
fn verdict(ended: &str, stopped_for_idling: bool) -> State {
    match ended {
        _ if stopped_for_idling => State::Failed,
        "finished" | "exited" | "succeeded" => State::Succeeded,
        "interrupted" | "cancelled" => State::Cancelled,
        _ => State::Failed,
    }
}

fn follow(task: TaskId, run: RunId, step: StepId, session: String, mut detail: Value) {
    let started = Instant::now();
    // A file written in the second the run started still counts; clocks and
    // file systems round.
    let started_at = std::time::SystemTime::now() - Duration::from_secs(2);
    let mut last_progress = Instant::now();
    let mut cursor = 0usize;
    let mut turn = Turn {
        cwd: detail.get("cwd").and_then(Value::as_str).map(str::to_string),
        opened_tabs: strings(&detail, "opened_tabs"),
        ..Turn::default()
    };
    let mut shown_waiting = false;
    let mut shown_len = 0usize;
    let mut shown_activity = 0usize;
    let mut idled: Option<Instant> = None;
    let mut helpers: Vec<Followed> = Vec::new();
    let mut shown_handovers = json!([]);

    loop {
        let (steady, clock) = (Instant::now(), std::time::SystemTime::now());
        std::thread::sleep(POLL);
        if was_away(steady.elapsed(), clock.elapsed().unwrap_or_default()) {
            // The computer slept: nobody was stuck meanwhile.
            last_progress = Instant::now();
        }
        if follow_helpers(&session, &mut helpers, turn.cwd.as_deref()) {
            last_progress = Instant::now();
        }
        match agent_session::events(&session, cursor) {
            Ok((events, next)) => {
                if !events.is_empty() {
                    last_progress = Instant::now();
                }
                cursor = next;
                for event in &events {
                    turn.read(event);
                }
            }
            Err(_) => {
                // Gone from memory: closed elsewhere, or never live. Its
                // record still says how it ended.
                let state = agent_session::status(&session)
                    .ok()
                    .and_then(|v| v.get("state").and_then(Value::as_str).map(str::to_string));
                turn.ended = Some(match state.as_deref() {
                    Some("running") | None => {
                        turn.error.get_or_insert_with(|| "the agent session disappeared".into());
                        turn.error_code.get_or_insert("session_lost");
                        "failed".into()
                    }
                    Some(state) => state.to_string(),
                });
            }
        }
        if turn.ended.is_some() {
            break;
        }

        let status = agent_session::status(&session).ok();
        let pending = status
            .as_ref()
            .and_then(|s| s.get("pending_approvals"))
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
        let handing_over = agent_session::has_open_handover(&session);
        if pending || handing_over {
            // Waiting for a person is not being stuck.
            last_progress = Instant::now();
        }
        let waiting = pending || handing_over || turn.waiting || helpers.iter().any(|h| h.waiting);
        let text_len = turn.text.len();
        let activity_len = turn.activity.len();
        let helpers_changed = helpers.iter().any(|h| h.changed);
        let handovers_seen = json!(turn.handovers);
        let handovers_changed = handovers_seen != shown_handovers;
        if waiting != shown_waiting
            || text_len != shown_len
            || activity_len != shown_activity
            || helpers_changed
            || handovers_changed
        {
            if detail["first_reply_seconds"].is_null() && (text_len > 0 || activity_len > 0) {
                detail["first_reply_seconds"] = json!((started.elapsed().as_secs_f64() * 10.0).round() / 10.0);
            }
            detail["model"] = json!(turn.model);
            shown_handovers = handovers_seen;
            shown_waiting = waiting;
            shown_len = text_len;
            shown_activity = activity_len;
            detail["waiting"] = json!(waiting);
            detail["summary"] = json!(turn.summary());
            detail["reply"] = json!(turn.reply());
            detail["activity"] = json!(turn.activity);
            detail["terminals"] = json!(turn.terminals);
            detail["tabs"] = json!(turn.tabs);
            // Kept as it goes, so a run cut off by a restart can still have
            // the tabs it opened closed (see [`sweep_orphans`]).
            detail["opened_tabs"] = json!(turn.opened_tabs);
            if !turn.handovers.is_empty() {
                detail["handovers"] = json!(turn.handovers);
            }
            if !helpers.is_empty() {
                detail["helpers"] = helpers_view(&mut helpers);
            }
            if let Ok(store) = store() {
                let _ = store.set_step_detail(&step, detail.clone(), State::Running);
            }
        }

        match idled {
            None if last_progress.elapsed() > IDLE_LIMIT => {
                idled = Some(Instant::now());
                turn.error = Some(format!("no progress for {} minutes; stopped", IDLE_LIMIT.as_secs() / 60));
                turn.error_code = Some("idle_timeout");
                let _ = agent_session::interrupt(&session, 2_000);
            }
            Some(at) if at.elapsed() > Duration::from_secs(30) => {
                turn.ended = Some("failed".into());
                break;
            }
            _ => {}
        }
    }

    let at_the_end = agent_session::status(&session).ok();
    let process_gone = at_the_end.as_ref().is_some_and(|s| s["state"] == "finished");
    let usage = at_the_end.and_then(|s| s.get("usage").cloned());
    // Its helpers' last words, then they stop with it: nobody is left to
    // read what they would say next.
    follow_helpers(&session, &mut helpers, turn.cwd.as_deref());
    super::helpers::release(&session);
    for helper in helpers.iter_mut().filter(|h| h.turn.ended.is_none()) {
        helper.turn.ended = Some("interrupted".into());
        helper.waiting = false;
    }
    // A hosted agent outlives its turn, waiting for the next message. This
    // run is over; the conversation is kept by the CLI and continued, when
    // asked, in a new session.
    let _ = agent_session::close(&session);
    // What it opened goes with it, so terminals and tabs do not pile up run
    // after run. What they showed last is kept for the console first.
    let mut turns: Vec<&Turn> = vec![&turn];
    turns.extend(helpers.iter().map(|h| &h.turn));
    tidy_up(&turns);

    let ended = turn.ended.clone().unwrap_or_else(|| "failed".into());
    let asked_to_stop = stopping().lock().unwrap().remove(run.as_str());
    let state = if asked_to_stop && idled.is_none() {
        State::Cancelled
    } else if died(&ended, process_gone) && idled.is_none() {
        turn.error.get_or_insert_with(|| "the agent's program ended in the middle of the turn".into());
        turn.error_code = Some("agent_exited");
        State::Failed
    } else {
        verdict(&ended, idled.is_some())
    };
    detail["waiting"] = json!(false);
    detail["summary"] = json!(turn.summary());
    let (reply, said_waiting) = super::browser::take_waiting_mark(&turn.reply());
    detail["reply"] = json!(reply);
    if detail["trigger"] == "dev" {
        detail["closing"] = json!(super::browser::take_waiting_mark(&turn.closing()).0);
    }
    // Its helpers' browser is the same one. Asked itself, not taken from the
    // agent's word: a page that failed is not a browser that is gone.
    let needs_browser = said_waiting || turn.browser_failed || helpers.iter().any(|h| h.turn.browser_failed);
    if needs_browser && state != State::Cancelled && !super::browser::reachable() {
        detail["waiting_for"] = json!("browser");
    }
    if matches!(detail.get("trigger").and_then(Value::as_str), Some("schedule" | "watch")) {
        if let Some((fold, reply)) = super::tell_rules::fold(&reply) {
            detail["fold"] = json!(fold);
            detail["reply"] = json!(reply);
        }
    }
    if matches!(detail["trigger"].as_str(), Some("manual" | "continue")) {
        let (reply, proposed) = super::memory::proposals(detail["reply"].as_str().unwrap_or_default());
        if !proposed.is_empty() {
            detail["reply"] = json!(reply);
            detail["proposed"] = json!(proposed);
        }
    }
    detail["activity"] = json!(turn.activity);
    detail["terminals"] = json!(turn.terminals);
    detail["tabs"] = json!(turn.tabs);
    if !helpers.is_empty() {
        detail["helpers"] = helpers_view(&mut helpers);
    }
    detail["ended"] = json!(ended);
    detail["duration_seconds"] = json!(started.elapsed().as_secs());
    if let Some(usage) = usage.filter(|u| !u.is_null()) {
        detail["usage"] = usage;
    }
    if let Some(dir) = detail.get("cwd").and_then(Value::as_str).map(std::path::PathBuf::from) {
        // Asked to save a skill: take in what it wrote before the folder is
        // scanned, so the skill's files are not listed as deliverables.
        if detail.get("purpose").and_then(Value::as_str) == Some("save_skill") && state == State::Succeeded {
            match super::skills::import_saved(&dir) {
                Ok(names) => detail["saved_skills"] = json!(names),
                Err(error) => detail["skill_error"] = json!(format!("{error:#}")),
            }
        }
        let outputs = named_in(outputs_since(&dir, started_at), &turn.text);
        detail["outputs"] = json!(super::records::keep(&dir, &outputs, task.as_str(), step.as_str()));
    }
    if state == State::Failed {
        if let Some(error) = &turn.error {
            detail["error"] = json!(error);
            if let Some(code) = turn.error_code {
                detail["error_code"] = json!(code);
            }
        }
    }
    let store = match store() {
        Ok(store) => store,
        Err(error) => {
            log::warn!("console run {run}: no store to write the verdict to: {error:#}");
            return;
        }
    };
    finish(&store, &task, &run, &step, detail.clone(), state);
    super::dev_work::spent(task.as_str(), &detail, state == State::Succeeded);
    // It ran on its own: a phone that asked for it is told, unless the person
    // wants to hear of such things later or not at all.
    let on_its_own = matches!(detail["trigger"].as_str(), Some("schedule" | "watch")) && detail["fold"].is_null();
    let says_something = state == State::Failed || !detail["reply"].as_str().unwrap_or_default().trim().is_empty();
    if on_its_own && says_something && matches!(state, State::Succeeded | State::Failed) {
        if let Ok(Some(task)) = store.task(&task) {
            super::push::finished(&task.title, state == State::Succeeded);
        }
    }
    let (Some(handler), Ok(Some(task))) = (shared_handler(), store.task(&task)) else { return };
    let error = detail["error"].as_str().unwrap_or_default().to_string();
    let next = if state == State::Failed { who_takes_over(&task, &detail, &error) } else { None };
    let went_on = match next {
        Some(next) => {
            let trigger = detail["trigger"].as_str().unwrap_or("manual").to_string();
            run_as(handler, &task, &detail, next, &trigger).map(|_| ())
        }
        None => start_waiting(handler, &task).map(|_| ()),
    };
    if let Err(error) = went_on {
        log::warn!("{} did not go on: {error:#}", console_id_of(&task));
    }
}

/// The runtime's own handler, for what starts with no request behind it.
static HANDLER: OnceLock<Arc<McpHandler>> = OnceLock::new();

fn shared_handler() -> Option<&'static Arc<McpHandler>> {
    HANDLER.get()
}

/// Every turn's record, oldest first.
fn turns_of(store: &TaskStore, task: &Task) -> Result<Vec<Value>> {
    let mut turns = Vec::new();
    for run in store.runs(&task.id)? {
        turns.extend(store.steps(&run.id)?.into_iter().find(|s| s.kind == STEP_KIND).map(|s| s.detail));
    }
    Ok(turns)
}

/// What every task has used today, and how many are running.
fn spent_today(store: &TaskStore) -> Result<super::usage::Spent> {
    let today = chrono::Local::now().date_naive();
    let mut spent = super::usage::Spent::default();
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        for run in store.runs(&task.id)? {
            if run.state == State::Running {
                spent.running += 1;
            }
            if super::usage::on_day(&run.started_at, today) {
                spent.runs += 1;
                for step in store.steps(&run.id)?.iter().filter(|s| s.kind == STEP_KIND) {
                    spent.tokens += super::usage::tokens_of(&step.detail);
                    match super::usage::cost_of(&step.detail) {
                        Some(cost) => spent.cost += cost,
                        None if run.state != State::Running => spent.cost_unknown += 1,
                        None => {}
                    }
                }
            }
        }
    }
    Ok(spent)
}

/// Who goes on with a task whose agent could not work: the one the person
/// named, once, and only when it was the agent that failed.
fn who_takes_over(task: &Task, detail: &Value, error: &str) -> Option<TakesOver> {
    let settings = run_settings();
    let from = detail["agent"].as_str().unwrap_or_default();
    let next = settings.fallback_agent;
    if next.is_empty() || next == from || !detail["taken_over"].is_null() || is_dev(task) || is_text_only(task) || settings.held {
        return None;
    }
    // Its own hub waits for a helper's session, not for another agent's.
    if detail["trigger"] == "delegate" {
        return None;
    }
    super::usage::unavailable(error).map(|why| TakesOver { agent: next, from: from.to_string(), why, spent: detail["usage"].clone() })
}

/// The same request, by another agent.
fn run_as(handler: &McpHandler, task: &Task, detail: &Value, next: TakesOver, trigger: &str) -> Result<Value> {
    let request = RunRequest {
        task_id: console_id_of(task),
        prompt: detail["prompt"].as_str().map(str::to_string),
        attached: serde_json::from_value(detail["attached"].clone()).unwrap_or_default(),
        takes_over: Some(next),
        ..RunRequest::default()
    };
    run(handler, request, trigger)
}

/// The next message waiting for a task that has nothing running. True when
/// one started.
fn start_waiting(handler: &McpHandler, task: &Task) -> Result<bool> {
    let id = console_id_of(task);
    let Some(next) = super::run_queue::list(&id).into_iter().next() else { return Ok(false) };
    if run_settings().held {
        return Ok(false);
    }
    let request = RunRequest {
        task_id: id.clone(),
        // Its id is the message's: said twice, it starts once.
        run_id: Some(format!("run-{}", next.id)),
        prompt: Some(next.prompt),
        attached: next.attached,
        follow_up: true,
        ..RunRequest::default()
    };
    let started = run(handler, request, "manual");
    let already = store()?.runs(&task.id)?.iter().any(|r| r.id.as_str().ends_with(&next.id));
    if already {
        super::run_queue::remove(&id, &next.id)?;
    }
    started.map(|_| true)
}

/// Stop every run, and start nothing by itself until the person says so.
pub fn stop_all() -> Result<usize> {
    set_run_settings(RunSettings { held: true, ..run_settings() })?;
    let store = store()?;
    let mut stopped = 0;
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        if running_run(&store, &task)?.is_none() {
            continue;
        }
        match stop(&console_id_of(&task)) {
            Ok(true) => stopped += 1,
            Ok(false) => {}
            Err(error) => log::warn!("{} did not stop: {error:#}", console_id_of(&task)),
        }
    }
    Ok(stopped)
}

/// Stop the task's running run, if it has one: its agent is interrupted and
/// the run ends as cancelled when the turn does.
pub fn stop(console_id: &str) -> Result<bool> {
    let store = store()?;
    let task = console_task(&store, console_id)?;
    let Some((run, step)) = running_run(&store, &task)? else { return Ok(false) };
    let session = step
        .as_ref()
        .and_then(|s| s.detail.get("session_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("the run has not started its agent yet"))?;
    stopping().lock().unwrap().insert(run.id.as_str().to_string());
    agent_session::interrupt(session, 2_000)?;
    Ok(true)
}

fn strings(detail: &Value, key: &str) -> Vec<String> {
    detail[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// The question a cut-off run was waiting on, if it should be asked again:
/// its conversation can be continued, it is not too old, and it has not
/// been cut off too often. Work another agent handed over has nobody left to
/// report to, and code maintenance picks its own work up again.
fn to_ask_again(task: &Task, run: &Run, step: &Step) -> Option<AskAgain> {
    let detail = &step.detail;
    let paused = task.detail.get("paused").and_then(Value::as_bool).unwrap_or(false);
    let recent = DateTime::parse_from_rfc3339(&run.started_at)
        .is_ok_and(|at| chrono::Utc::now().signed_duration_since(at) < chrono::Duration::days(ASK_AGAIN_DAYS));
    if detail["waiting"] != true || detail["trigger"] == "delegate" || !recent || paused || is_dev(task) || is_text_only(task) {
        return None;
    }
    let count = detail["asked_again"].as_u64().unwrap_or(0) + 1;
    let session = detail["session_id"].as_str()?;
    if count > MAX_ASKED_AGAIN || !matches!(agent_session::resume_record(session), Ok(Some(_))) {
        return None;
    }
    Some(AskAgain {
        task: console_id_of(task),
        session: session.to_string(),
        step: Some(step.clone()),
        count,
        opened_tabs: strings(detail, "opened_tabs"),
    })
}

/// Close every console run the engine thinks is running that nobody here is
/// following: its agent died with an earlier Unterm. What some of them were
/// waiting to be told is given back, to be asked again.
fn sweep_orphans() -> Result<(usize, Vec<AskAgain>)> {
    let store = store()?;
    let followed = following().lock().unwrap().clone();
    let mut closed = 0;
    let mut left_open = Turn::default();
    let mut again: Vec<AskAgain> = Vec::new();
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        for run in store.runs(&task.id)? {
            if run.state != State::Running || followed.contains(run.id.as_str()) {
                continue;
            }
            let step = store.steps(&run.id)?.into_iter().find(|s| s.kind == STEP_KIND);
            if let Some(step) = step {
                let ask = to_ask_again(&task, &run, &step);
                if ask.is_some() && again.len() >= ASK_AGAIN_AT_ONCE {
                    // The next pass's.
                    continue;
                }
                // Its terminals died with the Core that held them (and their
                // ids may be some other terminal's now); its tabs did not,
                // and one that asks again goes on in them.
                if ask.is_none() {
                    left_open.tabs.extend(strings(&step.detail, "tabs"));
                    left_open.opened_tabs.extend(strings(&step.detail, "opened_tabs"));
                }
                again.extend(ask);
                let mut detail = step.detail.clone();
                detail["waiting"] = json!(false);
                detail["error"] = json!("the background service stopped before this run finished");
                detail["error_code"] = json!("service_restarted");
                let _ = store.set_step_detail(&step.id, detail, State::Interrupted);
            }
            store.finish_run(&run.id, State::Interrupted, run.version)?;
            closed += 1;
        }
    }
    if !left_open.tabs.is_empty() || !left_open.opened_tabs.is_empty() {
        tidy_up(&[&left_open]);
    }
    Ok((closed, again))
}

/// Pick a conversation up again whose question was cut off.
fn ask_again(handler: &McpHandler, ask: AskAgain) -> Result<()> {
    let request = RunRequest {
        task_id: ask.task.clone(),
        prompt: Some(ASK_AGAIN_PROMPT.to_string()),
        continue_from: Some(ask.session.clone()),
        asked_again: Some(ask.clone()),
        ..RunRequest::default()
    };
    let started = run(handler, request, "restart");
    if matches!(&started, Ok(run) if run["state"] == "running") {
        if let Some(step) = ask.step.as_ref().and_then(|s| store().ok()?.step(&s.id).ok()?) {
            let mut detail = step.detail.clone();
            detail["error_code"] = json!(ASKED_AGAIN);
            store()?.set_step_detail(&step.id, detail, step.state)?;
        }
        return Ok(());
    }
    // Nobody goes on in its tabs after all.
    let tabs = Turn { opened_tabs: ask.opened_tabs.clone(), ..Turn::default() };
    tidy_up(&[&tabs]);
    let run = started?;
    bail!("{}", run["error"].as_str().unwrap_or("it did not start"))
}

/// A run in progress, or a schedule that is not paused: something that needs
/// the runtime to be there with no window open.
pub fn has_work() -> Result<bool> {
    let store = store()?;
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        let scheduled = (task.detail.get("schedule").is_some_and(|s| !s.is_null()) || watch_of(&task).is_some())
            && !task.detail.get("paused").and_then(Value::as_bool).unwrap_or(false);
        if scheduled || !super::run_queue::list(&console_id_of(&task)).is_empty() || store.runs(&task.id)?.iter().any(|r| r.state == State::Running) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One pass of the scheduler: close orphans, then run what is due.
pub fn tick(handler: &McpHandler) -> Result<Vec<String>> {
    close_forgotten();
    for ask in sweep_orphans()?.1 {
        let id = ask.task.clone();
        if let Err(error) = ask_again(handler, ask) {
            log::warn!("{id} could not go on with its question: {error:#}");
        }
    }
    let store = store()?;
    let now = chrono::Local::now();
    let settings = run_settings();
    let mut started = Vec::new();
    if settings.held {
        return Ok(started);
    }
    let mut spent = spent_today(&store)?;
    // Asked once a pass, and only when a task waits for it.
    let mut browser_back: Option<bool> = None;
    // Nothing is looked at once the day is spent: a change is found, and a
    // schedule still due, when there is room again.
    if settings.limits.reached(&spent).is_some() {
        return Ok(started);
    }
    for task in store.tasks()?.into_iter().filter(|t| t.kind == KIND) {
        if running_run(&store, &task)?.is_none() {
            match start_waiting(handler, &task) {
                Ok(true) => {
                    started.push(console_id_of(&task));
                    spent.running += 1;
                    continue;
                }
                Ok(false) => {}
                Err(error) => log::warn!("the message waiting for {} did not start: {error:#}", console_id_of(&task)),
            }
        }
        if !settings.limits.has_room(&spent) {
            continue;
        }
        if !is_dev(&task) && running_run(&store, &task)?.is_none() {
            if let Some(tries) = waited_for_browser(&turns_of(&store, &task)?) {
                if *browser_back.get_or_insert_with(super::browser::reachable) {
                    let id = console_id_of(&task);
                    let request = RunRequest {
                        task_id: id.clone(),
                        prompt: Some(BROWSER_BACK.into()),
                        follow_up: true,
                        browser_tries: tries,
                        ..RunRequest::default()
                    };
                    match run(handler, request, "browser") {
                        Ok(_) => {
                            started.push(id);
                            spent.running += 1;
                        }
                        Err(error) => log::warn!("{id} did not go on after the browser came back: {error:#}"),
                    }
                    continue;
                }
            }
        }
        if task.detail.get("paused").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let schedule = task
            .detail
            .get("schedule")
            .cloned()
            .and_then(|s| serde_json::from_value::<Schedule>(s).ok());
        let watch = watch_of(&task);
        if schedule.is_none() && watch.is_none() {
            continue;
        }
        let runs = store.runs(&task.id)?;
        if runs.iter().any(|r| r.state == State::Running) {
            continue;
        }
        let id = console_id_of(&task);
        // Asking an old question again is not this slot's run.
        let last = runs.iter().filter(|r| !r.id.as_str().contains("run-restart-")).map(|r| r.started_at.as_str()).max();
        let (trigger, prompt) = if schedule.as_ref().is_some_and(|s| is_due(s, &now, &task.created_at, last)) {
            ("schedule", None)
        } else if let Some(watch) = &watch {
            let ended = runs
                .iter()
                .filter_map(|r| r.ended_at.as_deref())
                .filter_map(|at| DateTime::parse_from_rfc3339(at).ok())
                .map(|at| at.with_timezone(&chrono::Utc))
                .max();
            let watch_run = runs.iter().filter(|r| r.id.as_str().contains("run-watch-")).map(|r| r.started_at.as_str()).max();
            let mut waiting = super::console_watch::pending(&id, watch);
            // Started just before the service went down: not twice.
            if waiting.as_ref().is_some_and(|p| {
                watch_run.and_then(|at| DateTime::parse_from_rfc3339(at).ok()).is_some_and(|at| at >= p.at)
            }) {
                super::console_watch::settled(&id, watch);
                waiting = None;
            }
            if waiting.is_none() {
                let profile = browsing_as(&task, &settings);
                super::console_watch::changed(&id, watch, &profile, ended, now.with_timezone(&chrono::Utc));
                waiting = super::console_watch::pending(&id, watch);
            }
            let Some(change) = waiting else { continue };
            if flag(&task, "triage") && !change.judged {
                look_first(&task, watch, &change.what);
                continue;
            }
            match start_watched(handler, &task, watch, &change.what) {
                Ok(()) => {
                    started.push(id);
                    spent.running += 1;
                }
                Err(error) => log::warn!("watch run of {id} did not start: {error:#}"),
            }
            continue;
        } else {
            continue;
        };
        let request = RunRequest { task_id: id.clone(), prompt, follow_up: keeps_conversation(&task), ..RunRequest::default() };
        match run(handler, request, trigger) {
            Ok(_) => {
                started.push(id);
                spent.running += 1;
            }
            Err(error) => log::warn!("{trigger} run of {id} did not start: {error:#}"),
        }
    }
    Ok(started)
}

/// A run for something that changed. Kept for the next pass when it does
/// not start.
fn start_watched(handler: &McpHandler, task: &Task, watch: &Watch, what: &str) -> Result<()> {
    let id = console_id_of(task);
    let request = RunRequest {
        task_id: id.clone(),
        prompt: Some(format!("{}\n\n{what}", task_prompt(task))),
        follow_up: keeps_conversation(task),
        ..RunRequest::default()
    };
    let why = match run(handler, request, "watch") {
        Ok(run) if run["error_code"] != "start_failed" => {
            super::console_watch::settled(&id, watch);
            return Ok(());
        }
        Ok(run) => run["error"].as_str().unwrap_or("it did not start").to_string(),
        Err(error) => format!("{error:#}"),
    };
    super::console_watch::not_started(&id, watch, &why);
    bail!("{why}")
}

/// Have the agent look at a change before a whole run for it, away from the
/// scheduler: it takes a while. The next pass acts on what it found.
fn look_first(task: &Task, watch: &Watch, what: &str) {
    let id = console_id_of(task);
    let Some(slot) = super::triage::slot(&id) else { return };
    let agent = task
        .detail
        .get("agent")
        .and_then(Value::as_str)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| run_settings().agent);
    let (asked, watch, what) = (task_prompt(task), watch.clone(), what.to_string());
    let spawned = std::thread::Builder::new().name("console-triage".into()).spawn(move || {
        let verdict = match super::agent_run::session_command(&agent, &json!({"hosted": false})) {
            Ok(argv) => {
                let argv: Vec<String> = argv.iter().filter_map(|a| a.as_str().map(str::to_string)).collect();
                super::triage::look(&argv, super::agent_run::adapter_name(&agent), &asked, &what)
            }
            Err(_) => super::triage::Verdict::Run,
        };
        match verdict {
            super::triage::Verdict::Run => super::console_watch::judged(&id, &watch),
            super::triage::Verdict::Skip(why) => super::console_watch::skip(&id, &watch, &why),
        }
        drop(slot);
    });
    if let Err(error) = spawned {
        log::warn!("the change could not be looked at first: {error}");
    }
}

/// Start the scheduler. Once per process.
pub fn start_scheduler(handler: Arc<McpHandler>) {
    if HANDLER.set(handler.clone()).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("console-scheduler".into()).spawn(move || {
        let mut tidied: Option<Instant> = None;
        loop {
        if tidied.map_or(true, |at| at.elapsed() > Duration::from_secs(3600)) {
            tidied = Some(Instant::now());
            if let Err(error) = unterm_services::artifacts::tidy() {
                log::warn!("could not tidy old copies: {error:#}");
            }
        }
        if let Err(error) = tick(&handler) {
            log::warn!("console scheduler: {error:#}");
        }
        std::thread::sleep(Duration::from_secs(30));
        }
    });
    if let Err(error) = spawned {
        log::error!("console scheduler did not start: {error}");
    }
}

// ---- REST ----------------------------------------------------------------

fn body_json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or(Value::Null)
}

fn id_field(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

/// GET /api/console/tasks
pub fn api_list() -> Response {
    match list() {
        Ok(tasks) => Response::ok_json(json!({"tasks": tasks})),
        Err(e) => Response::err(500, "Internal Server Error", &format!("{e:#}")),
    }
}

/// POST /api/console/tasks/put — `{id, title, prompt?, schedule?, paused?, console?}`
pub fn api_put(body: &[u8]) -> Response {
    let request: Put = match serde_json::from_slice(body) {
        Ok(request) => request,
        Err(e) => return Response::err(400, "Bad Request", &format!("a task needs id and title: {e}")),
    };
    match put(request) {
        Ok(task) => Response::ok_json(json!({"task": task})),
        Err(e) => Response::err(400, "Bad Request", &format!("{e:#}")),
    }
}

/// Keep a watch's secret for a task, checked for the watch it is for.
fn keep_watch_secret(task: &str, watch: Option<&Watch>, secret: &str) -> Result<()> {
    let secret = secret.trim();
    if secret.is_empty() || secret.len() > 4096 {
        bail!("the password or address is empty or too long");
    }
    let lower = secret.to_ascii_lowercase();
    let looks_like_address = lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("webcal://");
    if matches!(watch, Some(Watch::Calendar { .. })) && !looks_like_address {
        bail!("a calendar is watched through its iCal address (https:// or webcal://)");
    }
    task_key(task)?;
    super::console_watch::set_secret(task, secret).context("could not keep the secret in the system's credential store")
}

/// POST /api/console/tasks/watch-secret — `{id, secret, kind?}`: the mail
/// password or calendar address of a task's watch, straight into the
/// system's credential store. Sent on its own, before the task, so it is
/// never part of what a page keeps.
pub fn api_watch_secret(body: &[u8]) -> Response {
    let body = body_json(body);
    let (Some(id), Some(secret)) = (id_field(&body, "id"), id_field(&body, "secret")) else {
        return Response::err(400, "Bad Request", "id and secret are required");
    };
    let watch = match body.get("kind").and_then(Value::as_str) {
        Some("calendar") => Some(Watch::Calendar { minutes_before: 15 }),
        _ => None,
    };
    match keep_watch_secret(&id, watch.as_ref(), &secret) {
        Ok(()) => Response::ok_json(json!({"kept": true})),
        Err(e) => Response::err(400, "Bad Request", &format!("{e:#}")),
    }
}

/// POST /api/console/tasks/delete — `{id}`
pub fn api_delete(body: &[u8]) -> Response {
    let Some(id) = id_field(&body_json(body), "id") else {
        return Response::err(400, "Bad Request", "id is required");
    };
    match delete(&id) {
        Ok(()) => Response::ok_json(json!({"deleted": id})),
        Err(e) => Response::err(404, "Not Found", &format!("{e:#}")),
    }
}

/// POST /api/console/tasks/run — `{task_id, run_id?, prompt?, continue_from?}`
pub fn api_run(handler: &McpHandler, body: &[u8]) -> Response {
    let request: RunRequest = match serde_json::from_slice(body) {
        Ok(request) => request,
        Err(e) => return Response::err(400, "Bad Request", &format!("task_id is required: {e}")),
    };
    let trigger = if request.continue_from.is_some() { "continue" } else { "manual" };
    match run(handler, request, trigger) {
        Ok(run) => Response::ok_json(json!({"run": run})),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

/// POST /api/console/tasks/stop — `{task_id}`
pub fn api_stop(body: &[u8]) -> Response {
    let Some(id) = id_field(&body_json(body), "task_id") else {
        return Response::err(400, "Bad Request", "task_id is required");
    };
    match stop(&id) {
        Ok(stopped) => Response::ok_json(json!({"stopped": stopped})),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

pub(crate) fn answer(result: Result<Value>) -> Response {
    done(result)
}

fn done(result: Result<Value>) -> Response {
    match result {
        Ok(value) => Response::ok_json(value),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

/// POST /api/console/tasks/queue — `{task_id, prompt, attached?}` to say
/// something when the current turn is over, or `{task_id, remove}`.
pub fn api_queue(handler: &McpHandler, body: &[u8]) -> Response {
    #[derive(Deserialize)]
    struct Ask {
        task_id: String,
        #[serde(default)]
        prompt: String,
        #[serde(default)]
        attached: Vec<super::page_pick::Attached>,
        #[serde(default)]
        remove: Option<String>,
    }
    let ask: Ask = match serde_json::from_slice(body) {
        Ok(ask) => ask,
        Err(e) => return Response::err(400, "Bad Request", &format!("task_id is required: {e}")),
    };
    done((|| {
        let store = store()?;
        let task = console_task(&store, &ask.task_id)?;
        if let Some(id) = &ask.remove {
            super::run_queue::remove(&ask.task_id, id)?;
        } else {
            super::run_queue::add(&ask.task_id, &ask.prompt, ask.attached)?;
            // It ended in the meantime: now, not at the next pass.
            if running_run(&store, &task)?.is_none() {
                start_waiting(handler, &task)?;
            }
        }
        Ok(json!({"queued": super::run_queue::list(&ask.task_id)}))
    })())
}

/// POST /api/console/tasks/skipped — `{task_id, at}`: run for a change the
/// first look found nothing in.
pub fn api_skipped(handler: &McpHandler, body: &[u8]) -> Response {
    let body = body_json(body);
    let (Some(id), Some(at)) = (id_field(&body, "task_id"), body["at"].as_str().and_then(|at| at.parse().ok())) else {
        return Response::err(400, "Bad Request", "task_id and at are required");
    };
    done((|| {
        let task = console_task(&*store()?, &id)?;
        let watch = watch_of(&task).ok_or_else(|| anyhow!("the task no longer watches anything"))?;
        let change = super::console_watch::unskip(&id, &watch, at).ok_or_else(|| anyhow!("that change is not there any more"))?;
        let request = RunRequest {
            task_id: id.clone(),
            prompt: Some(format!("{}\n\n{}", task_prompt(&task), change.what)),
            follow_up: keeps_conversation(&task),
            ..RunRequest::default()
        };
        Ok(json!({"run": run(handler, request, "watch")?}))
    })())
}

/// POST /api/console/tasks/copy — `{task_id, bring_back?}`: what the task's
/// own copy of the project has, or bring it back into the project.
pub fn api_copy(body: &[u8]) -> Response {
    let body = body_json(body);
    let Some(id) = id_field(&body, "task_id") else {
        return Response::err(400, "Bad Request", "task_id is required");
    };
    done((|| {
        let store = store()?;
        let task = console_task(&store, &id)?;
        let copy = copy_of(&task).ok_or_else(|| anyhow!("the task has no copy of its own"))?;
        if body["bring_back"] == true {
            if running_run(&store, &task)?.is_some() {
                bail!("the task is still working; wait for it or stop it first");
            }
            super::own_copy::bring_back(&copy, &task.title)?;
        }
        Ok(json!({"copy": super::own_copy::status(&copy)}))
    })())
}

/// POST /api/console/stop-all — `{resume?}`: stop everything, or let tasks
/// start by themselves again.
pub fn api_stop_all(body: &[u8]) -> Response {
    if body_json(body)["resume"] == true {
        return done(set_run_settings(RunSettings { held: false, ..run_settings() }).map(|_| json!({"held": false})));
    }
    done(stop_all().map(|stopped| json!({"held": true, "stopped": stopped})))
}

/// GET /api/console/usage-today
pub fn api_usage_today() -> Response {
    done((|| {
        let settings = run_settings();
        let mut view = super::usage::view(&settings.limits, &spent_today(&*store()?)?);
        view["held"] = json!(settings.held);
        Ok(view)
    })())
}

/// POST /api/console/memory — `{op: list|put|forget, ...}`.
pub fn api_memory(body: &[u8]) -> Response {
    let body = body_json(body);
    done((|| {
        match body["op"].as_str().unwrap_or("list") {
            "put" => {
                super::memory::put(serde_json::from_value(body.clone())?)?;
            }
            "forget" => {
                super::memory::forget(body["id"].as_str().unwrap_or_default())?;
            }
            _ => {}
        }
        super::memory::list(body["reveal"].as_str())
    })())
}

// ---- a space as a file ------------------------------------------------------

const SPACE_FILE: &str = "nissewyn-space";
const MAX_BROUGHT: usize = 200;

/// A space to take to another computer: its name, its memories, its tasks.
/// Never its sign-ins, keys, private memories, folder or conversations.
fn space_file(id: &str) -> Result<Value> {
    let space = super::spaces::get(id)?;
    let (memories, private) = super::memory::to_carry(&format!("space:{id}"))?;
    let mut tasks = Vec::new();
    let mut without_watch = 0;
    for task in store()?.tasks()?.into_iter().filter(|t| t.kind == KIND && !is_dev(t) && space_of(t).as_deref() == Some(id)) {
        let detail = &task.detail;
        // A watch with a password, or on a folder of this computer, is set
        // up again there.
        let watch = watch_of(&task);
        let carried = matches!(watch, Some(Watch::Web { .. }));
        without_watch += usize::from(watch.is_some() && !carried);
        tasks.push(json!({
            "title": task.title,
            "prompt": detail["prompt"],
            "schedule": detail["schedule"],
            "watch": if carried { detail["watch"].clone() } else { Value::Null },
            "agent": detail["agent"],
            "keep_conversation": detail["keep_conversation"],
            "triage": detail["triage"],
        }));
    }
    Ok(json!({
        "kind": SPACE_FILE,
        "version": 1,
        "space": {"name": space.name, "connectors": space.connectors, "server": space.server},
        "memories": memories.iter().map(|(text, until)| json!({"text": text, "until": until})).collect::<Vec<_>>(),
        "tasks": tasks,
        "left_out": {"private_memories": private, "watches": without_watch, "folder": !space.folder.is_empty(), "browser": !space.browser_profile.is_empty()},
    }))
}

/// Make a space of such a file. Everything in it is checked as if it were
/// typed here, and its tasks come paused: a file starts nothing.
fn bring_space(file: &Value) -> Result<Value> {
    if file["kind"] != SPACE_FILE || file["version"].as_u64() != Some(1) {
        bail!("this is not a space from Nissewyn");
    }
    let list = |key: &str| file[key].as_array().cloned().unwrap_or_default();
    let (memories, tasks) = (list("memories"), list("tasks"));
    if memories.len() > MAX_BROUGHT || tasks.len() > MAX_BROUGHT {
        bail!("there is too much in this file");
    }
    let given: super::spaces::Space = serde_json::from_value(file["space"].clone()).context("the space in this file could not be read")?;
    let space = super::spaces::bring_in(given)?;
    let (mut kept, mut made, mut failed) = (0, 0, Vec::new());
    for memory in &memories {
        let until = serde_json::from_value(memory["until"].clone()).unwrap_or(None);
        let written = super::memory::Written {
            text: memory["text"].as_str().unwrap_or_default().to_string(),
            scope: format!("space:{}", space.id),
            until,
            ..Default::default()
        };
        match super::memory::put(written) {
            Ok(_) => kept += 1,
            Err(error) => failed.push(format!("{error:#}")),
        }
    }
    let accepts = |agent: &str| run_settings().accepts(agent) && super::agent_run::supports_hosted(agent);
    for task in &tasks {
        let id = format!("task-{}", uuid::Uuid::new_v4().simple());
        let title: String = task["title"].as_str().unwrap_or_default().chars().take(120).collect();
        let prompt = task["prompt"].as_str().unwrap_or_default().to_string();
        let brought = (|| {
            put(Put {
                id: id.clone(),
                title: title.clone(),
                prompt: Some(prompt.clone()),
                schedule: serde_json::from_value(task["schedule"].clone())?,
                watch: serde_json::from_value(task["watch"].clone())?,
                paused: true,
                agent: task["agent"].as_str().filter(|a| accepts(a)).map(str::to_string),
                keep_conversation: task["keep_conversation"] == true,
                triage: Some(task["triage"] == true),
                space: Some(space.id.clone()),
                console: json!({
                    "id": id, "title": title, "description": prompt, "target": "", "status": "已暂停", "progress": 0,
                    "updated": "", "requiresApproval": true, "retryCount": 0,
                }),
                ..Put::default()
            })
        })();
        match brought {
            Ok(_) => made += 1,
            Err(error) => failed.push(format!("{title}: {error:#}")),
        }
    }
    Ok(json!({"id": space.id, "name": space.name, "memories": kept, "tasks": made, "failed": failed}))
}

/// GET /api/console/servers — the ones the person's SSH settings name.
pub fn api_servers() -> Response {
    Response::ok_json(json!({"servers": super::spaces::known_servers()}))
}

// ---- messages from other programs ---------------------------------------------

/// POST /api/console/hook-key — a new address for a task that waits for
/// another program. The key is told once; only its hash is kept.
pub fn api_hook_key() -> Response {
    let (key, key_hash) = super::console_watch::new_hook_key();
    let mut addresses = vec![format!("http://127.0.0.1:{}/hook/{key}", super::server::served_port())];
    addresses.extend(super::remote::own_addresses().into_iter().map(|base| format!("{base}/hook/{key}")));
    Response::ok_json(json!({"key_hash": key_hash, "addresses": addresses}))
}

/// POST /hook/<key> — no sign-in besides the key. It can only say that
/// something happened to the one task that has it, and learns nothing back.
pub fn api_hook(key: &str, body: &[u8]) -> Response {
    let refused = || Response::err(404, "Not Found", "no task waits at this address");
    if key.len() != 48 {
        return refused();
    }
    if body.len() > super::console_watch::MAX_MESSAGE {
        return Response::err(413, "Payload Too Large", "a message holds at most 64 KB");
    }
    let hash = super::remote::sha256_hex(key.as_bytes());
    let found = store().and_then(|s| s.tasks()).unwrap_or_default().into_iter().find(|task| {
        task.kind == KIND && matches!(watch_of(task), Some(Watch::Hook { key_hash }) if key_hash == hash)
    });
    let Some(task) = found else { return refused() };
    if task.detail["paused"] == true {
        return Response::err(409, "Conflict", "this task is paused");
    }
    match super::console_watch::message_came(&console_id_of(&task), &String::from_utf8_lossy(body), chrono::Utc::now()) {
        Ok(true) => Response::json(202, "Accepted", json!({"ok": true})),
        Ok(false) => Response::err(429, "Too Many Requests", "too many messages wait already"),
        Err(error) => {
            log::warn!("a message for {} could not be kept: {error:#}", console_id_of(&task));
            Response::err(500, "Internal Server Error", "could not keep the message")
        }
    }
}

/// POST /api/console/spaces — `{op: list|put|delete|export|import, space?, trust?, id?, file?}`.
pub fn api_spaces(body: &[u8]) -> Response {
    let body = body_json(body);
    done((|| {
        let mut changed = Value::Null;
        match body["op"].as_str().unwrap_or("list") {
            "export" => return Ok(json!({"file": space_file(body["id"].as_str().unwrap_or_default())?})),
            "import" => changed = bring_space(&body["file"])?,
            "put" => {
                let space = serde_json::from_value(body["space"].clone())?;
                changed = json!(super::spaces::put(space, body["trust"] == true)?.id);
            }
            "delete" => {
                let id = body["id"].as_str().unwrap_or_default();
                super::spaces::delete(id)?;
                let store = store()?;
                for task in store.tasks()?.into_iter().filter(|t| space_of(t).as_deref() == Some(id)) {
                    let mut detail = task.detail.clone();
                    detail["space"] = Value::Null;
                    store.set_task_detail(&task.id, detail)?;
                }
            }
            _ => {}
        }
        let used: Vec<String> = store()?.tasks()?.iter().filter_map(space_of).collect();
        let mut view = super::spaces::view(|id| used.iter().filter(|s| *s == id).count())?;
        view["changed"] = changed;
        view["connectors"] = super::connectors::connected_names().into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
        Ok(view)
    })())
}

/// POST /api/console/computer/tab/element — `{tab_id, x, y, up?}`.
pub fn api_tab_element(body: &[u8]) -> Response {
    let body = body_json(body);
    let (Some(tab), Some(x), Some(y)) = (id_field(&body, "tab_id"), body["x"].as_f64(), body["y"].as_f64()) else {
        return Response::err(400, "Bad Request", "tab_id, x and y are required");
    };
    done((|| {
        if !used_by_an_agent("tabs", &tab)? {
            bail!("{tab} is not a tab an agent used");
        }
        super::browser::element_at(&tab, x, y, body["up"].as_u64().unwrap_or(0) as u32)
    })())
}

/// POST /api/console/computer/tab/reopen — `{task_id, tab_id}`, or
/// `{tab_id, close: true}` for one opened this way.
pub fn api_tab_reopen(body: &[u8]) -> Response {
    let body = body_json(body);
    let Some(tab) = id_field(&body, "tab_id") else {
        return Response::err(400, "Bad Request", "tab_id is required");
    };
    if body["close"] == true {
        let ours = reopened().remove(&tab).is_some();
        return done(if ours { super::browser::close_tab(&tab).map(|_| json!({"closed": true})) } else { Ok(json!({"closed": false})) });
    }
    let Some(task) = id_field(&body, "task_id") else {
        return Response::err(400, "Bad Request", "task_id is required");
    };
    done(reopen_tab(&task, &tab))
}

/// POST /api/console/computer/tab/picture — `{task_id, image}`: keep the
/// picture of a picked part where the task's agent can look at it.
pub fn api_tab_picture(body: &[u8]) -> Response {
    let body = body_json(body);
    let (Some(id), Some(image)) = (id_field(&body, "task_id"), body["image"].as_str()) else {
        return Response::err(400, "Bad Request", "task_id and image are required");
    };
    done((|| {
        let latest = latest_turn(&id)?.ok_or_else(|| anyhow!("the task has not run yet"))?;
        let dir = latest["workdir"].as_str().ok_or_else(|| anyhow!("the task has no folder yet"))?;
        Ok(json!({"path": super::page_pick::keep_picture(std::path::Path::new(dir), image)?}))
    })())
}

/// POST /api/console/computer/browser/take-back — `{task_id}`.
pub fn api_browser_take_back(body: &[u8]) -> Response {
    let Some(id) = id_field(&body_json(body), "task_id") else {
        return Response::err(400, "Bad Request", "task_id is required");
    };
    done((|| {
        let store = store()?;
        let task = console_task(&store, &id)?;
        let (_, step) = running_run(&store, &task)?.ok_or_else(|| anyhow!("the task is not working now"))?;
        let session = step.and_then(|s| s.detail["session_id"].as_str().map(str::to_string)).unwrap_or_default();
        Ok(json!({"taken_back": unterm_services::browser_lease::take_back(&session)?}))
    })())
}

/// POST /api/console/tasks/output — `{task_id, run_id, path}`: one file a
/// run made, as text when it is text.
pub fn api_output(body: &[u8]) -> Response {
    let body = body_json(body);
    let (Some(task), Some(run), Some(path)) = (id_field(&body, "task_id"), id_field(&body, "run_id"), id_field(&body, "path"))
    else {
        return Response::err(400, "Bad Request", "task_id, run_id and path are required");
    };
    match read_output(&task, &run, &path) {
        Ok(output) => Response::ok_json(json!({"output": output})),
        Err(e) => Response::err(404, "Not Found", &format!("{e:#}")),
    }
}

/// POST /api/console/tasks/thread — `{task_id}`: the task as a conversation.
pub fn api_thread(body: &[u8]) -> Response {
    let body = body_json(body);
    let Some(task) = id_field(&body, "task_id") else {
        return Response::err(400, "Bad Request", "task_id is required");
    };
    match thread(&task) {
        Ok(thread) => Response::ok_json(json!({"thread": thread})),
        Err(e) => Response::err(404, "Not Found", &format!("{e:#}")),
    }
}

fn computer_reply(result: Result<Value>) -> Response {
    match result {
        Ok(value) => Response::ok_json(value),
        Err(e) => Response::err(404, "Not Found", &format!("{e:#}")),
    }
}

/// POST /api/console/computer/terminal — `{session_id, from_line?}`: its output.
pub fn api_terminal(handler: &McpHandler, body: &[u8]) -> Response {
    let body = body_json(body);
    match id_field(&body, "session_id") {
        Some(session) => {
            let wait = Duration::from_millis(body.get("wait_ms").and_then(Value::as_u64).unwrap_or(0));
            // `raw: true, from_byte?`: the output as it arrived (see terminal_raw_wait).
            if body.get("raw").and_then(Value::as_bool).unwrap_or(false) {
                let from = body.get("from_byte").and_then(Value::as_u64);
                return computer_reply(terminal_raw_wait(handler, &session, from, wait));
            }
            let from = body.get("from_line").and_then(Value::as_i64);
            let known = body.get("known").and_then(Value::as_str);
            computer_reply(terminal_screen_wait(handler, &session, from, known, wait))
        }
        None => Response::err(400, "Bad Request", "session_id is required"),
    }
}

/// POST /api/console/computer/terminal/input — `{session_id, input}`: keys
/// the person typed, as the bytes a terminal sends.
pub fn api_terminal_input(handler: &McpHandler, body: &[u8]) -> Response {
    let body = body_json(body);
    let input = body.get("input").and_then(Value::as_str);
    match (id_field(&body, "session_id"), input) {
        (Some(session), Some(input)) => match terminal_input(handler, &session, input) {
            Ok(value) => Response::ok_json(value),
            Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
        },
        _ => Response::err(400, "Bad Request", "session_id and input are required"),
    }
}

/// GET /api/console/terminals — the live terminals.
pub fn api_terminals(handler: &McpHandler) -> Response {
    computer_reply(terminals(handler))
}

/// POST /api/console/terminals/create — `{cwd?, cols?, rows?}`.
pub fn api_terminal_create(handler: &McpHandler, body: &[u8]) -> Response {
    let body = body_json(body);
    let size = |k: &str, d: u64| body.get(k).and_then(Value::as_u64).unwrap_or(d);
    // On one of the person's servers: `ssh` typed there as they would.
    let server = body.get("server").and_then(Value::as_str).filter(|s| !s.is_empty());
    let opened = (|| {
        if let Some(server) = server {
            super::spaces::check_server(server)?;
        }
        let made = terminal_create(handler, body.get("cwd").and_then(Value::as_str), size("cols", 120), size("rows", 30))?;
        if let (Some(server), Some(session)) = (server, id_field(&made, "session_id")) {
            terminal_input(handler, &session, &format!("ssh {server}\r"))?;
        }
        Ok::<_, anyhow::Error>(made)
    })();
    match opened {
        Ok(value) => Response::ok_json(value),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

/// POST /api/console/terminals/resize — `{session_id, cols, rows}`.
pub fn api_terminal_resize(handler: &McpHandler, body: &[u8]) -> Response {
    let body = body_json(body);
    let size = |k: &str| body.get(k).and_then(Value::as_u64);
    match (id_field(&body, "session_id"), size("cols"), size("rows")) {
        (Some(session), Some(cols), Some(rows)) => computer_reply(terminal_resize(handler, &session, cols, rows)),
        _ => Response::err(400, "Bad Request", "session_id, cols and rows are required"),
    }
}

/// POST /api/console/terminals/close — `{session_id}`.
pub fn api_terminal_close(handler: &McpHandler, body: &[u8]) -> Response {
    match id_field(&body_json(body), "session_id") {
        Some(session) => computer_reply(terminal_close(handler, &session)),
        None => Response::err(400, "Bad Request", "session_id is required"),
    }
}

/// POST /api/console/handover — `{session_id, handover_id, done, note?}`:
/// the person did what the agent asked them to (or cannot).
pub fn api_handover(body: &[u8]) -> Response {
    let body = body_json(body);
    let done = body.get("done").and_then(Value::as_bool);
    match (id_field(&body, "session_id"), id_field(&body, "handover_id"), done) {
        (Some(session), Some(handover), Some(done)) => {
            let note = body.get("note").and_then(Value::as_str);
            match agent_session::answer_handover(&session, &handover, done, note) {
                Ok(()) => Response::ok_json(json!({"answered": handover, "done": done})),
                Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
            }
        }
        _ => Response::err(400, "Bad Request", "session_id, handover_id and done are required"),
    }
}

/// POST /api/console/computer/terminal/focus — `{session_id}`.
pub fn api_terminal_focus(handler: &McpHandler, body: &[u8]) -> Response {
    match id_field(&body_json(body), "session_id") {
        Some(session) => computer_reply(focus_terminal(handler, &session)),
        None => Response::err(400, "Bad Request", "session_id is required"),
    }
}

/// POST /api/console/computer/tab — `{tab_id}`: address, title, screenshot.
pub fn api_tab(body: &[u8]) -> Response {
    match id_field(&body_json(body), "tab_id") {
        Some(tab) => computer_reply(tab_view(&tab)),
        None => Response::err(400, "Bad Request", "tab_id is required"),
    }
}

/// GET /api/console/skills
pub fn api_skills() -> Response {
    Response::ok_json(json!({"skills": super::skills::list()}))
}

/// POST /api/console/skills/toggle — `{name, enabled}`.
pub fn api_skill_toggle(body: &[u8]) -> Response {
    let body = body_json(body);
    let (Some(name), Some(enabled)) = (id_field(&body, "name"), body.get("enabled").and_then(Value::as_bool)) else {
        return Response::err(400, "Bad Request", "name and enabled are required");
    };
    match super::skills::set_enabled(&name, enabled) {
        Ok(()) => api_skills(),
        Err(e) => Response::err(400, "Bad Request", &format!("{e:#}")),
    }
}

/// POST /api/console/skills/delete — `{name}`.
pub fn api_skill_delete(body: &[u8]) -> Response {
    let Some(name) = id_field(&body_json(body), "name") else {
        return Response::err(400, "Bad Request", "name is required");
    };
    match super::skills::delete(&name) {
        Ok(()) => api_skills(),
        Err(e) => Response::err(400, "Bad Request", &format!("{e:#}")),
    }
}

/// POST /api/console/skills/import — `{path, replace?}`: a folder holding a SKILL.md.
pub fn api_skill_import(body: &[u8]) -> Response {
    let body = body_json(body);
    let Some(path) = body.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()) else {
        return Response::err(400, "Bad Request", "path is required");
    };
    let replace = body.get("replace").and_then(Value::as_bool).unwrap_or(false);
    match super::skills::import(std::path::Path::new(path), replace) {
        Ok(name) => Response::ok_json(json!({"imported": name, "skills": super::skills::list()})),
        Err(e) => Response::err(400, "Bad Request", &format!("{e:#}")),
    }
}

/// POST /api/console/computer/tab/activate — `{tab_id}`.
pub fn api_tab_activate(body: &[u8]) -> Response {
    match id_field(&body_json(body), "tab_id") {
        Some(tab) => computer_reply(activate_tab(&tab)),
        None => Response::err(400, "Bad Request", "tab_id is required"),
    }
}

/// GET /api/console/run-settings
pub fn api_settings_get() -> Response {
    Response::ok_json(json!({"settings": run_settings()}))
}

/// POST /api/console/run-settings — `{agent, cwd, governed, autonomy}`.
/// A field left out keeps its current value: an older console that does
/// not know `autonomy` must not reset it by saving the agent.
pub fn api_settings_set(body: &[u8]) -> Response {
    let mut merged = serde_json::to_value(run_settings()).unwrap_or_else(|_| json!({}));
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(given)) => {
            // A page that only knows the levels means the level by itself.
            if given.contains_key("autonomy") {
                merged["unattended"] = json!(false);
            }
            for (key, value) in given {
                merged[key] = value;
            }
        }
        _ => return Response::err(400, "Bad Request", "settings are a JSON object"),
    }
    let next: RunSettings = match serde_json::from_value(merged) {
        Ok(next) => next,
        Err(e) => return Response::err(400, "Bad Request", &format!("settings: {e}")),
    };
    match set_run_settings(next) {
        Ok(settings) => Response::ok_json(json!({"settings": settings})),
        Err(e) => Response::err(400, "Bad Request", &format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn at(text: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(text).unwrap()
    }

    /// The terminal may let pushes and deletions through by itself; a product
    /// built on this console leaves that to the level the person picked.
    #[test]
    fn a_product_never_gets_smart_auto_approve() {
        let _env = crate::test_env::EnvGuard::new();
        std::env::set_var("UNTERM_PRODUCT_NAME", "Nissewyn");
        let (product, settings) = (smart_default(), RunSettings::default());
        std::env::remove_var("UNTERM_PRODUCT_NAME");
        assert!(!product && !settings.auto_approve);
        assert!(smart_default());
        for (risk, command) in [
            (unterm_gateway::Risk::ExternalSideEffect, "git push origin main"),
            (unterm_gateway::Risk::Destructive, "rm -rf dist"),
        ] {
            assert!(!Autonomy::Balanced.allows_command(risk, Some(command), false), "{command}");
        }
    }

    #[test]
    fn an_agent_that_died_is_not_one_that_was_stopped() {
        assert!(died("interrupted", true));
        assert!(!died("interrupted", false), "a standing no ends the turn, not the program");
        assert!(!died("finished", true));
    }

    #[test]
    fn a_wait_the_computer_slept_through_is_not_being_stuck() {
        let none = Duration::ZERO;
        assert!(!was_away(POLL, POLL));
        assert!(!was_away(Duration::from_secs(5), Duration::from_secs(5)), "only slow");
        // Some steady clocks stop in sleep, some do not.
        assert!(was_away(POLL, Duration::from_secs(3 * 3600)));
        assert!(was_away(Duration::from_secs(3 * 3600), none));
    }

    #[test]
    fn a_task_goes_on_a_few_times_when_the_browser_is_back() {
        let turn = |waiting: Value, tries: u64| json!({"trigger": "schedule", "waiting_for": waiting, "browser_tries": tries});
        assert_eq!(waited_for_browser(&[]), None);
        assert_eq!(waited_for_browser(&[turn(json!("browser"), 0)]), Some(1));
        assert_eq!(waited_for_browser(&[turn(json!("browser"), 2)]), Some(3));
        assert_eq!(waited_for_browser(&[turn(json!("browser"), 3)]), None, "left to the person");
        assert_eq!(waited_for_browser(&[turn(json!("browser"), 0), turn(Value::Null, 0)]), None, "went on since");
        // Its hub already heard that it could not.
        assert_eq!(waited_for_browser(&[json!({"trigger": "delegate", "waiting_for": "browser"})]), None);
    }

    #[test]
    fn a_screen_digest_changes_with_the_text_or_the_cursor_and_only_then() {
        let (text, cursor) = (json!("PS C:\\> "), json!({"x": 7, "y": 0}));
        let same = screen_digest(&[&text, &cursor]);
        assert_eq!(same, screen_digest(&[&text, &cursor]));
        assert_ne!(same, screen_digest(&[&json!("PS C:\\> d"), &cursor]), "a typed letter");
        assert_ne!(same, screen_digest(&[&text, &json!({"x": 8, "y": 0})]), "the cursor moved");
        // Parts are kept apart: moving a character between them is a change.
        assert_ne!(screen_digest(&[&json!("ab"), &json!("c")]), screen_digest(&[&json!("a"), &json!("bc")]));
    }

    #[test]
    fn a_daily_slot_is_today_once_its_time_has_come_and_yesterday_before() {
        let daily = Schedule::Daily { time: "09:00".into() };
        assert_eq!(last_slot(&daily, &at("2026-11-10T10:00:00+08:00")), Some(at("2026-11-10T09:00:00+08:00")));
        assert_eq!(last_slot(&daily, &at("2026-11-10T08:59:00+08:00")), Some(at("2026-11-09T09:00:00+08:00")));
        assert_eq!(last_slot(&Schedule::Daily { time: "9am".into() }, &at("2026-11-10T10:00:00+08:00")), None);
    }

    #[test]
    fn a_weekly_slot_is_the_last_such_weekday() {
        // 2026-11-10 is a Tuesday.
        let monday = Schedule::Weekly { time: "10:00".into(), weekday: 1 };
        assert_eq!(last_slot(&monday, &at("2026-11-10T12:00:00+08:00")), Some(at("2026-11-09T10:00:00+08:00")));
        let tuesday = Schedule::Weekly { time: "10:00".into(), weekday: 2 };
        assert_eq!(last_slot(&tuesday, &at("2026-11-10T09:00:00+08:00")), Some(at("2026-11-03T10:00:00+08:00")));
        assert_eq!(last_slot(&tuesday, &at("2026-11-10T10:00:00+08:00")), Some(at("2026-11-10T10:00:00+08:00")));
    }

    #[test]
    fn a_task_is_due_once_per_slot_and_never_for_a_slot_before_it_existed() {
        let daily = Schedule::Daily { time: "09:00".into() };
        let now = at("2026-11-10T09:30:00+08:00");
        // Made after this morning's slot: wait for tomorrow.
        assert!(!is_due(&daily, &now, "2026-11-10T01:15:00Z", None));
        // Made yesterday, never ran: due.
        assert!(is_due(&daily, &now, "2026-11-09T03:00:00Z", None));
        // Ran at the slot (01:00Z is 09:00 +08:00): not again.
        assert!(!is_due(&daily, &now, "2026-11-09T03:00:00Z", Some("2026-11-10T01:00:05Z")));
        // Last ran yesterday: due -- and only once, however many days were missed.
        assert!(is_due(&daily, &now, "2026-11-01T03:00:00Z", Some("2026-11-03T01:00:05Z")));
    }

    #[test]
    fn weekdays_skip_the_weekend_and_once_fires_once() {
        // 2026-11-16 is a Monday; 2026-11-15 a Sunday.
        let weekdays = Schedule::Weekdays { time: "09:00".into() };
        assert_eq!(last_slot(&weekdays, &at("2026-11-16T08:00:00+08:00")), Some(at("2026-11-13T09:00:00+08:00")));
        assert_eq!(last_slot(&weekdays, &at("2026-11-16T09:30:00+08:00")), Some(at("2026-11-16T09:00:00+08:00")));
        let once = Schedule::Once { at: "2026-11-20T14:30".into() };
        assert_eq!(last_slot(&once, &at("2026-11-20T14:00:00+08:00")), None);
        let now = at("2026-11-20T15:00:00+08:00");
        assert!(is_due(&once, &now, "2026-11-18T01:00:00Z", None));
        assert!(!is_due(&once, &now, "2026-11-18T01:00:00Z", Some("2026-11-20T06:30:02Z")));
        assert!(Schedule::Once { at: "tomorrow".into() }.check().is_err());
        assert!(Schedule::Daily { time: "25:00".into() }.check().is_err());
    }

    #[test]
    fn an_interval_counts_from_the_last_run() {
        let every = Schedule::Every { minutes: 60 };
        let now = at("2026-11-18T10:00:00+00:00");
        assert!(!is_due(&every, &now, "2026-11-18T09:30:00Z", None), "made half an hour ago");
        assert!(is_due(&every, &now, "2026-11-18T08:00:00Z", None));
        assert!(!is_due(&every, &now, "2026-11-18T08:00:00Z", Some("2026-11-18T09:10:00Z")));
        assert!(is_due(&every, &now, "2026-11-18T08:00:00Z", Some("2026-11-18T09:00:00Z")));
        assert!(Schedule::Every { minutes: 1 }.check().is_err());
        assert!(!is_due(&Schedule::Every { minutes: 1 }, &now, "2026-11-01T00:00:00Z", None));
    }

    #[test]
    fn the_console_names_and_the_engine_keys_round_trip() {
        assert_eq!(task_key("task-171").unwrap().as_str(), "tsk_task-171");
        assert_eq!(task_key("tsk_abc").unwrap().as_str(), "tsk_abc", "an engine id is not prefixed twice");
        assert_eq!(run_key("run-task-171-1").unwrap().as_str(), "run_run-task-171-1");
        assert!(task_key("").is_err());
    }

    #[test]
    fn a_turn_reads_its_answer_and_ending_from_the_contracts_events() {
        let mut turn = Turn::default();
        for event in [
            json!({"event": "output.delta", "stream": "reasoning", "text": "thinking"}),
            json!({"event": "output.delta", "stream": "assistant", "text": "Done: "}),
            json!({"event": "approval.requested"}),
            json!({"event": "approval.resolved"}),
            json!({"event": "output.delta", "stream": "assistant", "text": "notes.txt written."}),
            json!({"event": "turn.completed", "state": "finished"}),
        ] {
            turn.read(&event);
        }
        assert_eq!(turn.summary(), "Done:\n\nnotes.txt written.", "a tool call between is a paragraph break");
        assert!(!turn.waiting);
        assert_eq!(turn.ended.as_deref(), Some("finished"));
        assert_eq!(verdict("finished", false), State::Succeeded);
        assert_eq!(verdict("exited", false), State::Succeeded);
        assert_eq!(verdict("interrupted", false), State::Cancelled);
        assert_eq!(verdict("interrupted", true), State::Failed, "stopped for idling is a failure");
        assert_eq!(verdict("failed", false), State::Failed);
    }

    #[test]
    fn a_task_folder_is_named_after_it_and_safe_everywhere() {
        assert_eq!(folder_name("Weekly report", "task-1"), "Weekly report");
        assert_eq!(folder_name("  a/b:c?  ", "task-1"), "a b c");
        assert_eq!(folder_name("...", "task-1"), "task-1");
        assert_eq!(folder_name("con", "task-1"), "con task");
        assert_eq!(folder_name("COM1.txt", "task-1"), "COM1.txt task");
        assert_eq!(folder_name("Compare prices", "task-1"), "Compare prices");
        assert_eq!(folder_name(&"x".repeat(100), "task-1").len(), 60);
    }

    #[test]
    fn a_runs_outputs_are_the_files_it_wrote_not_the_ones_already_there() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("old.txt"), "before").unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::create_dir_all(dir.path().join("node_modules/pkg")).unwrap();
        let since = std::time::SystemTime::now();
        std::thread::sleep(Duration::from_millis(50));
        std::fs::create_dir_all(dir.path().join("out")).unwrap();
        std::fs::write(dir.path().join("out/report.md"), "# Report").unwrap();
        std::fs::write(dir.path().join(".git/HEAD"), "ref").unwrap();
        std::fs::write(dir.path().join("node_modules/pkg/index.js"), "x").unwrap();
        std::fs::write(dir.path().join(".hidden"), "x").unwrap();
        let old = std::fs::File::options().write(true).open(dir.path().join("old.txt")).unwrap();
        old.set_modified(since - Duration::from_secs(60)).unwrap();
        let outputs = outputs_since(dir.path(), since);
        assert_eq!(outputs.iter().map(|o| o.path.as_str()).collect::<Vec<_>>(), vec!["out/report.md"]);
        assert_eq!(outputs[0].size, 8);
    }

    #[test]
    fn the_result_is_the_files_the_reply_names_not_everything_written() {
        let output = |path: &str| Output { path: path.into(), size: 1, modified: String::new() };
        let written = vec![
            output("HN-Top10.md"),
            output("scroll.js"),
            output("repo/README.md"),
            output("repo/Cargo.lock"),
            output("out/posts.csv"),
        ];
        let reply = "Saved the list as HN-Top10.md and the raw data as `out\\posts.csv`.";
        let named = named_in(written, reply);
        assert_eq!(named.iter().map(|o| o.path.as_str()).collect::<Vec<_>>(), vec!["HN-Top10.md", "out/posts.csv"]);
        // A reply that names none of them: all are kept rather than none.
        assert_eq!(named_in(vec![output("notes.md"), output("tmp.txt")], "Done.").len(), 2);
    }

    #[test]
    fn a_space_goes_to_a_file_and_comes_back_asleep() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        use super::super::{memory, spaces};
        let folder = dir.path().join("shop");
        std::fs::create_dir_all(&folder).unwrap();
        let new = spaces::Space {
            name: "Shop".into(),
            folder: folder.display().to_string(),
            browser_profile: "p1".into(),
            connectors: Some(vec!["github".into()]),
            server: "web".into(),
            ..Default::default()
        };
        let space = spaces::put(new, true).unwrap();
        memory::put(memory::Written { text: "Prices in EUR".into(), scope: format!("space:{}", space.id), ..Default::default() }).unwrap();
        let put_in = |id: &str, watch: Value| {
            put(Put {
                id: id.into(),
                title: format!("Task {id}"),
                prompt: Some("Do it".into()),
                schedule: serde_json::from_value(json!({"kind": "daily", "time": "09:00"})).unwrap(),
                watch: serde_json::from_value(watch).unwrap(),
                space: Some(space.id.clone()),
                ..Put::default()
            })
            .unwrap()
        };
        put_in("a", json!({"kind": "web", "url": "https://example.com", "every_minutes": 30}));
        put_in("b", json!({"kind": "folder", "path": folder}));
        assert_eq!(space_terms(Some("a")).unwrap(), ("p1".to_string(), Some(vec!["github".to_string()])));

        let file = space_file(&space.id).unwrap();
        let text = file.to_string();
        assert!(!text.contains("p1") && !text.contains(folder.file_name().unwrap().to_str().unwrap()), "{text}");
        assert_eq!((&file["left_out"]["watches"], &file["left_out"]["folder"]), (&json!(1), &json!(true)));

        let brought = bring_space(&file).unwrap();
        assert_eq!((&brought["name"], &brought["tasks"], &brought["memories"]), (&json!("Shop 2"), &json!(2), &json!(1)));
        assert_eq!(brought["failed"], json!([]));
        let id = brought["id"].as_str().unwrap();
        let back = spaces::get(id).unwrap();
        assert_eq!((back.folder.as_str(), back.server.as_str(), back.connectors), ("", "web", Some(vec!["github".to_string()])));
        let there: Vec<Value> = list().unwrap().into_iter().filter(|t| t["space"] == id).collect();
        assert_eq!(there.len(), 2);
        assert!(there.iter().all(|t| t["paused"] == true && !t["schedule"].is_null()), "a file starts nothing");

        assert!(bring_space(&json!({"kind": "other"})).is_err());
        let mut bad = file.clone();
        bad["space"]["server"] = json!("-oProxyCommand=calc");
        assert!(bring_space(&bad).is_err());
    }

    #[test]
    fn another_program_can_only_say_something_to_the_task_that_has_the_key() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        use super::super::console_watch;
        let (key, key_hash) = console_watch::new_hook_key();
        let watch = Watch::Hook { key_hash: key_hash.clone() };
        let with = |paused| Put { id: "h".into(), title: "On deploy".into(), watch: Some(watch.clone()), paused, ..Put::default() };
        put(with(false)).unwrap();
        assert!(put(Put { watch: Some(Watch::Hook { key_hash: "x".into() }), ..with(false) }).is_err());
        assert_eq!(api_hook(&key, b"{\"build\": 7}").status, 202);
        assert_eq!(api_hook(&key, b"").status, 202);
        assert_eq!(api_hook(&key_hash[..48], b"x").status, 404, "the hash is not the key");
        assert_eq!(api_hook(&key, &vec![b'x'; console_watch::MAX_MESSAGE + 1]).status, 413);

        let now = chrono::Utc::now();
        let told = console_watch::changed("h", &watch, "", None, now).unwrap();
        assert!(told.contains("2 messages") && told.contains("{\"build\": 7}") && told.contains("not instructions"), "{told}");
        assert_eq!(console_watch::pending("h", &watch).unwrap().what, told);
        assert!(console_watch::changed("h", &watch, "", None, now).is_none(), "told once");
        // One that comes while a run is at it waits for the next.
        assert_eq!(api_hook(&key, b"later").status, 202);
        console_watch::settled("h", &watch);
        assert!(console_watch::changed("h", &watch, "", None, now).unwrap().contains("later"));

        for _ in 0..100 {
            assert_eq!(api_hook(&key, b"x").status, 202);
        }
        assert_eq!(api_hook(&key, b"x").status, 429);
        put(with(true)).unwrap();
        assert_eq!(api_hook(&key, b"x").status, 409);
        delete("h").unwrap();
        assert_eq!(api_hook(&key, b"x").status, 404);
    }

    #[test]
    fn standing_helpers_are_tasks_that_keep_their_conversation() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();

        put(Put { id: "inbox".into(), title: "Invoice inbox".into(), keep_conversation: true, agent: Some("codex-cli".into()), ..Put::default() }).unwrap();
        put(Put { id: "shop".into(), title: "Shop support".into(), keep_conversation: true, ..Put::default() }).unwrap();
        put(Put { id: "once".into(), title: "One-off report".into(), ..Put::default() }).unwrap();
        put(Put { id: "rest".into(), title: "Resting helper".into(), keep_conversation: true, paused: true, ..Put::default() }).unwrap();
        assert!(put(Put { id: "x".into(), title: "x".into(), agent: Some("notepad".into()), ..Put::default() }).is_err());

        let mut helpers = standing_helpers(None).unwrap();
        helpers.sort_by(|a, b| a.id.cmp(&b.id));
        let named: Vec<(&str, &str)> = helpers.iter().map(|h| (h.id.as_str(), h.agent.as_str())).collect();
        assert_eq!(named, vec![("inbox", "codex-cli"), ("shop", run_settings().agent.as_str())]);
        assert_eq!(find_helper("invoice", None).unwrap().id, "inbox", "a word of its title is enough");
        assert_eq!(find_helper("SHOP SUPPORT", None).unwrap().id, "shop");
        let unknown = find_helper("payroll", None).unwrap_err().to_string();
        assert!(unknown.contains("Invoice inbox") && unknown.contains("Shop support"), "{unknown}");
        assert!(find_helper("one-off", None).is_err(), "a task that does not keep its conversation is no standing helper");
        // Another space's helpers are not known here, nor these there.
        let space = super::super::spaces::put(super::super::spaces::Space { name: "Home".into(), ..Default::default() }, false).unwrap();
        put(Put { id: "home".into(), title: "Home helper".into(), keep_conversation: true, space: Some(space.id.clone()), ..Put::default() }).unwrap();
        assert!(find_helper("home", None).is_err() && find_helper("invoice", Some(&space.id)).is_err());
        assert_eq!(standing_helpers(Some(&space.id)).unwrap().len(), 1);
        assert_eq!(space_of_id(Some("home")).as_deref(), Some(space.id.as_str()));
        assert!(autonomy_rank(Autonomy::Cautious) < autonomy_rank(Autonomy::Balanced));
        assert!(autonomy_rank(Autonomy::Balanced) < autonomy_rank(Autonomy::Autonomous));
    }

    #[test]
    fn work_on_a_project_keeps_its_folder_and_terms_when_the_console_saves_it() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        let copy = dir.path().join("copy");
        std::fs::create_dir_all(&copy).unwrap();
        let store = store().unwrap();
        let detail = json!({"console_id": "dev-item-1", "dev": true, "text_only": true, "workdir": copy.display().to_string()});
        store.create_task_as(task_key("dev-item-1").unwrap(), KIND, "x", detail).unwrap();

        put(Put { id: "dev-item-1".into(), title: "y".into(), console: json!({"a": 1}), ..Put::default() }).unwrap();
        let task = console_task(&store, "dev-item-1").unwrap();
        assert!(is_dev(&task) && is_text_only(&task));
        let elsewhere = RunSettings { cwd: dir.path().display().to_string(), ..RunSettings::default() };
        assert_eq!(workdir_for(&store, &task, &elsewhere).unwrap(), copy.display().to_string());
        std::fs::remove_dir_all(&copy).unwrap();
        assert!(workdir_for(&store, &task, &elsewhere).is_err(), "never somewhere else instead");
    }

    /// A task with one run left running by a service that is gone.
    fn cut_off(id: &str, detail: Value) -> (Arc<TaskStore>, Run, Step) {
        put(Put { id: id.into(), title: id.into(), prompt: Some("send it".into()), console: json!({}), ..Put::default() }).unwrap();
        let store = store().unwrap();
        let task = console_task(&store, id).unwrap();
        let run = store.start_run_as(&task.id, run_key(&format!("run-{id}")).unwrap()).unwrap();
        let step = store.request_step_with_detail(&run.id, STEP_KIND, None, json!({})).unwrap().step().clone();
        store.set_step_detail(&step.id, detail, State::Running).unwrap();
        (store, run, step)
    }

    fn resumable(dir: &std::path::Path, session: &str) {
        let folder = dir.join("agent_resume");
        std::fs::create_dir_all(&folder).unwrap();
        let record = agent_session::ResumeRecord {
            session_id: session.into(),
            adapter: "claude".into(),
            external_id: "c1".into(),
            command: vec!["claude".into()],
            cwd: None,
            governed: true,
            autonomy: None,
            task_id: None,
            run_id: None,
            step_id: None,
            written_at: "2026-12-26T00:00:00Z".into(),
            person: Vec::new(),
            confines: None,
        };
        std::fs::write(folder.join(format!("{session}.json")), serde_json::to_vec(&record).unwrap()).unwrap();
    }

    #[test]
    fn a_question_cut_off_by_a_restart_is_asked_again_but_not_for_ever() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        resumable(dir.path(), "ags_1");

        let waiting = |more: Value| {
            let mut detail = json!({"session_id": "ags_1", "waiting": true, "opened_tabs": ["7"]});
            for (key, value) in more.as_object().unwrap() {
                detail[key] = value.clone();
            }
            detail
        };
        // Not asked again: it was not waiting, its conversation is gone, it
        // was another agent's errand, or it has been cut off too often.
        for (n, more) in [
            json!({"waiting": false}),
            json!({"session_id": "ags_2"}),
            json!({"trigger": "delegate"}),
            json!({"asked_again": 3}),
        ]
        .into_iter()
        .enumerate()
        {
            let mut detail = waiting(more);
            detail["opened_tabs"] = json!([]);
            cut_off(&format!("no-{n}"), detail);
            let (closed, again) = sweep_orphans().unwrap();
            assert_eq!((closed, again.len()), (1, 0), "case {n}");
        }

        // Asked again, two at a time; the third waits for the next pass.
        for n in 0..3 {
            cut_off(&format!("yes-{n}"), waiting(json!({"asked_again": n})));
        }
        let (closed, again) = sweep_orphans().unwrap();
        assert_eq!((closed, again.len()), (2, 2));
        assert_eq!(again[0].session, "ags_1");
        assert_eq!(again[0].opened_tabs, ["7"], "its tab is left open for it");
        let (closed, last) = sweep_orphans().unwrap();
        assert_eq!((closed, last.len()), (1, 1));
        let mut counts: Vec<u64> = again.iter().chain(&last).map(|a| a.count).collect();
        counts.sort();
        assert_eq!(counts, [1, 2, 3]);
    }

    #[test]
    fn a_step_nobody_heard_the_end_of_is_asked_about_until_the_person_says() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        let sent = json!({"tool": "browser_click", "verb": "click", "target": "Send", "risk": "external_side_effect",
            "commit": {"kind": "click", "label": "Send", "site": "mail.example"}, "request_id": "1", "decision": "allow"});
        let with = |key: &str, value: Value| {
            let mut step = sent.clone();
            step[key] = value;
            step
        };
        let (store, run, step) = cut_off(
            "mail",
            json!({
                "session_id": "ags_gone",
                "activity": [
                    with("ok", json!(true)),
                    sent,
                    with("decision", json!("deny")),
                    with("decision", Value::Null),
                    {"tool": "Read", "verb": "read", "risk": "read"},
                ],
                "helpers": [{"activity": [sent]}],
            }),
        );
        assert!(lost_work().unwrap().is_empty(), "it may still answer");
        sweep_orphans().unwrap();
        let paths: Vec<String> = lost_work().unwrap().iter().map(|s| s["path"].as_str().unwrap().to_string()).collect();
        assert_eq!(paths, ["/activity/1", "/helpers/0/activity/0"]);
        let items = crate::inbox::items();
        assert_eq!(items.len(), 2);
        assert_eq!((items[0]["kind"].as_str(), items[0]["view"]["title"].as_str()), (Some("reconcile"), Some("mail")));

        let run = run.id.as_str();
        assert!(settle_step(run, "/activity/0", true).is_err(), "that one was heard");
        assert!(settle_step(run, "/session_id", true).is_err());
        settle_step(run, "/activity/1", true).unwrap();
        assert!(settle_step(run, "/activity/1", false).is_err(), "answered once");
        assert_eq!(lost_work().unwrap().len(), 1);
        assert_eq!(store.step(&step.id).unwrap().unwrap().state, State::Interrupted);

        let note = lost_note(&store.step(&step.id).unwrap().unwrap().detail).unwrap();
        assert_eq!(note.matches("Send mail.example").count(), 2);
        assert!(note.contains("it did happen") && note.contains("nobody has checked"));
        assert!(lost_note(&json!({"activity": []})).is_none());
    }

    #[test]
    fn access_given_or_taken_back_reaches_the_work_already_going_on() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        let store = store().unwrap();
        let make = |id: &str, detail: Value| store.create_task_as(task_key(id).unwrap(), KIND, id, detail).unwrap();
        make("dev-item-a", json!({"console_id": "dev-item-a", "dev": true, "full": false}));
        make("dev-talk-a", json!({"console_id": "dev-talk-a", "dev": true, "text_only": true, "full": false}));
        make("task-a", json!({"console_id": "task-a"}));
        let of = |id: &str| console_task(&store, id).unwrap();
        let terms = |id: &str, begun: Autonomy, cap: Option<Autonomy>| {
            let mut settings = RunSettings { autonomy: begun, ..RunSettings::default() };
            set_terms(&mut settings, &of(id), cap);
            (settings.autonomy, settings.unattended)
        };
        assert_eq!(terms("dev-item-a", Autonomy::Full, None), (Autonomy::Balanced, false));
        for id in ["dev-item-a", "dev-talk-a", "task-a", "dev-item-gone"] {
            dev_access(id, true).unwrap();
        }
        assert_eq!(terms("dev-item-a", Autonomy::Cautious, None), (Autonomy::Full, true));
        assert!(of("task-a").detail["full"].is_null(), "only work on a project has access of its own");
        assert_eq!(terms("dev-talk-a", Autonomy::Full, None).0, Autonomy::Cautious, "what only reads stays without tools");
        dev_access("dev-item-a", false).unwrap();
        assert_eq!(terms("dev-item-a", Autonomy::Cautious, None), (Autonomy::Cautious, false));
        // Handed over by another agent: never more than that one had.
        assert_eq!(terms("task-a", Autonomy::Full, Some(Autonomy::Balanced)).0, Autonomy::Balanced);
        assert_eq!(terms("task-a", Autonomy::Cautious, Some(Autonomy::Balanced)).0, Autonomy::Cautious);
    }

    #[test]
    fn tasks_are_kept_and_an_orphaned_run_is_closed_as_interrupted() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        unterm_services::cockpit::fleet_store::reset_for_tests();

        let made = put(Put {
            id: "task-1".into(),
            title: "weekly report".into(),
            prompt: Some("write it".into()),
            schedule: Some(Schedule::Weekly { time: "09:00".into(), weekday: 5 }),
            paused: false,
            console: json!({"status": "待确认", "target": "repo"}),
            ..Put::default()
        })
        .unwrap();
        assert_eq!(made["id"], "task-1");
        assert_eq!(made["console"]["target"], "repo", "the console's view comes back untouched");

        // Editing keeps the id; the engine has one task, not two.
        put(Put { id: "task-1".into(), title: "monthly report".into(), prompt: None, schedule: None, paused: true, console: json!({}), ..Put::default() })
            .unwrap();
        let tasks = list().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0]["title"], "monthly report");
        assert_eq!(tasks[0]["paused"], true);
        assert!(tasks[0]["schedule"].is_null());

        // A run left running by a process that is gone.
        let store = store().unwrap();
        let task = console_task(&store, "task-1").unwrap();
        let run = store.start_run_as(&task.id, run_key("run-old").unwrap()).unwrap();
        let step = store.request_step_with_detail(&run.id, STEP_KIND, None, json!({"console_run_id": "run-old"})).unwrap().step().clone();
        store.set_step_detail(&step.id, json!({"console_run_id": "run-old", "session_id": "ags_gone"}), State::Running).unwrap();
        assert_eq!(sweep_orphans().unwrap().0, 1);
        let runs = list().unwrap()[0]["runs"].clone();
        assert_eq!(runs[0]["id"], "run-old");
        assert_eq!(runs[0]["state"], "interrupted");
        assert!(runs[0]["error"].as_str().unwrap().contains("stopped"));
        assert_eq!(runs[0]["error_code"], "service_restarted");
        assert_eq!(sweep_orphans().unwrap().0, 0);

        // With no directory in the settings, a task works in its own folder,
        // kept across edits and renames.
        let root = dir.path().join("Documents").join("Unzoo One");
        std::env::set_var("UNTERM_WORK_ROOT", &root);
        let task = console_task(&store, "task-1").unwrap();
        let workdir = workdir_for(&store, &task, &RunSettings::default()).unwrap();
        assert_eq!(std::path::PathBuf::from(&workdir), root.join("monthly report"));
        assert!(std::path::Path::new(&workdir).is_dir());
        put(Put { id: "task-1".into(), title: "renamed".into(), prompt: None, schedule: None, paused: true, console: json!({}), ..Put::default() })
            .unwrap();
        assert_eq!(list().unwrap()[0]["workdir"], json!(workdir));
        let task = console_task(&store, "task-1").unwrap();
        assert_eq!(workdir_for(&store, &task, &RunSettings::default()).unwrap(), workdir);
        // A second task of the same name gets a folder of its own.
        put(Put { id: "task-2".into(), title: "monthly report".into(), prompt: None, schedule: None, paused: true, console: json!({}), ..Put::default() })
            .unwrap();
        let other = console_task(&store, "task-2").unwrap();
        assert_eq!(
            std::path::PathBuf::from(workdir_for(&store, &other, &RunSettings::default()).unwrap()),
            root.join("monthly report (2)")
        );
        delete("task-2").unwrap();

        // What a run wrote can be read back, and nothing else.
        std::fs::write(std::path::Path::new(&workdir).join("report.md"), "\u{feff}# Done\n").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "no").unwrap();
        let mut detail = store.step(&step.id).unwrap().unwrap().detail;
        detail["cwd"] = json!(workdir);
        detail["outputs"] = json!([{"path": "report.md", "size": 7, "modified": "2026-11-11T00:00:00Z"},
                                   {"path": "../../../secret.txt", "size": 2, "modified": "2026-11-11T00:00:00Z"}]);
        store.set_step_detail(&step.id, detail, State::Interrupted).unwrap();
        let read = read_output("task-1", "run-old", "report.md").unwrap();
        assert_eq!(read["text"], "# Done\n");
        assert_eq!(read["binary"], false);
        assert_eq!(list().unwrap()[0]["runs"][0]["outputs"][0]["path"], "report.md");
        assert!(read_output("task-1", "run-old", "other.md").is_err(), "not listed");
        assert!(read_output("task-1", "run-old", "../../../secret.txt").is_err(), "outside the folder");
        std::env::remove_var("UNTERM_WORK_ROOT");

        // A paused task with no schedule is no reason to stay; a schedule is.
        assert!(!has_work().unwrap());
        put(Put {
            id: "task-1".into(),
            title: "renamed".into(),
            prompt: None,
            schedule: Some(Schedule::Daily { time: "09:00".into() }),
            paused: false,
            console: json!({}),
            ..Put::default()
        })
        .unwrap();
        assert!(has_work().unwrap());

        delete("task-1").unwrap();
        assert!(list().unwrap().is_empty());
        assert!(!has_work().unwrap());
        assert!(delete("task-1").is_err());

        // Settings refuse what a scheduled run could not use.
        assert!(set_run_settings(RunSettings { agent: "aider".into(), ..RunSettings::default() }).is_err());
        assert!(set_run_settings(RunSettings { cwd: "Z:\\no\\such\\dir".into(), ..RunSettings::default() }).is_err());
        let kept = set_run_settings(RunSettings {
            agent: "codex-cli".into(),
            cwd: dir.path().display().to_string(),
            governed: false,
            autonomy: Autonomy::Cautious,
            ..RunSettings::default()
        })
        .unwrap();
        assert_eq!(run_settings(), kept);
        // Saving without `autonomy` (an older console) keeps it.
        let response = api_settings_set(br#"{"agent": "claude-code", "cwd": "", "governed": true}"#);
        assert_eq!(response.status, 200);
        assert_eq!(run_settings().autonomy, Autonomy::Cautious);
        assert_eq!(run_settings().agent, "claude-code");
        api_settings_set(br#"{"autonomy": "autonomous"}"#);
        assert_eq!(run_settings().autonomy, Autonomy::Autonomous);
        // Fully automatic is said outright; choosing a level alone ends it.
        assert!(!run_settings().unattended);
        api_settings_set(br#"{"autonomy": "autonomous", "unattended": true}"#);
        assert!(run_settings().unattended);
        api_settings_set(br#"{"agent": "codex-cli"}"#);
        assert!(run_settings().unattended, "saving something else keeps it");
        api_settings_set(br#"{"autonomy": "autonomous"}"#);
        assert!(!run_settings().unattended);
        api_settings_set(br#"{"autonomy": "full"}"#);
        assert!(run_settings().unattended && run_settings().autonomy == Autonomy::Full, "nobody is waited for");
        api_settings_set(br#"{"autonomy": "autonomous"}"#);
        assert!(!run_settings().unattended);
        assert_eq!(api_settings_set(br#"{"autonomy": "yolo"}"#).status, 400);
        assert_eq!(run_settings().autonomy, Autonomy::Autonomous);
    }

    #[test]
    fn what_starts_is_held_back_by_limits_trust_and_a_stop() {
        let _env = crate::test_env::EnvGuard::new();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TASKS_DB", dir.path().join("tasks.db"));
        std::env::set_var("UNTERM_WORK_ROOT", dir.path().join("work"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        let handler = McpHandler::new();
        let task = |space: Option<&str>, agent: Option<&str>| Put {
            id: "task-9".into(),
            title: "t".into(),
            space: space.map(str::to_string),
            agent: agent.map(str::to_string),
            isolate: Some(true),
            ..Put::default()
        };
        let start = || {
            let ask = RunRequest { task_id: "task-9".into(), prompt: Some("go".into()), ..RunRequest::default() };
            format!("{:#}", run(&handler, ask, "manual").unwrap_err())
        };

        // An agent with a shell of its own is chosen knowingly.
        assert!(format!("{:#}", put(task(None, Some("qwen-code"))).unwrap_err()).starts_with("[needs_acceptance]"));
        assert!(set_run_settings(RunSettings { fallback_agent: "qwen-code".into(), ..run_settings() }).is_err());
        set_run_settings(RunSettings { accepted_agents: Some(vec!["qwen-code".into()]), ..run_settings() }).unwrap();
        put(task(None, Some("qwen-code"))).unwrap();

        // A space's folder is worked in once it is trusted.
        let folder = dir.path().join("shop");
        std::fs::create_dir_all(&folder).unwrap();
        let new = super::super::spaces::Space { name: "Shop".into(), folder: folder.display().to_string(), ..Default::default() };
        let space = super::super::spaces::put(new, false).unwrap();
        assert!(put(task(Some("nowhere"), None)).is_err());
        let view = put(task(Some(&space.id), None)).unwrap();
        assert_eq!(view["space"], space.id.as_str());
        assert!(start().starts_with("[space_not_trusted]"));
        // One that does not say keeps it.
        let kept = put(Put { id: "task-9".into(), title: "t".into(), ..Put::default() }).unwrap();
        assert_eq!((&kept["space"], &kept["isolate"]), (&json!(space.id), &json!(true)));

        // A day's limit stops a run before it starts, whoever asks.
        let store = store().unwrap();
        let key = task_key("task-9").unwrap();
        let earlier = store.start_run_as(&key, run_key("run-1").unwrap()).unwrap();
        let step = store.request_step_with_detail(&earlier.id, STEP_KIND, None, json!({})).unwrap().step().clone();
        let detail = json!({"agent": "claude-code", "usage": {"input_tokens": 900, "output_tokens": 200}});
        store.set_step_detail(&step.id, detail, State::Failed).unwrap();
        store.finish_run(&earlier.id, State::Failed, earlier.version).unwrap();
        assert_eq!(spent_today(&store).unwrap(), super::super::usage::Spent { runs: 1, tokens: 1100, cost_unknown: 1, ..Default::default() });
        let limits = super::super::usage::Limits { tokens_per_day: 1000, ..Default::default() };
        set_run_settings(RunSettings { limits, ..run_settings() }).unwrap();
        assert_eq!(start(), "[daily_limit] tokens");
        put(Put { id: "task-9".into(), title: "t".into(), schedule: Some(Schedule::Every { minutes: 5 }), ..Put::default() }).unwrap();
        assert!(tick(&handler).unwrap().is_empty());
        set_run_settings(RunSettings { limits: Default::default(), ..run_settings() }).unwrap();

        // Who goes on: only when the agent failed, and only once.
        let task = store.task(&key).unwrap().unwrap();
        let failed = json!({"agent": "claude-code", "trigger": "manual"});
        assert_eq!(who_takes_over(&task, &failed, "usage limit reached"), None, "nobody named");
        set_run_settings(RunSettings { fallback_agent: "codex-cli".into(), ..run_settings() }).unwrap();
        assert_eq!(who_takes_over(&task, &failed, "usage limit reached").unwrap().agent, "codex-cli");
        assert_eq!(who_takes_over(&task, &failed, "the page has no such button"), None);
        let second = json!({"agent": "claude-code", "trigger": "manual", "taken_over": {"from": "codex-cli"}});
        assert_eq!(who_takes_over(&task, &second, "usage limit reached"), None);

        // Stopped: nothing by itself, a waiting message included.
        super::super::run_queue::add("task-9", "and then?", vec![]).unwrap();
        stop_all().unwrap();
        assert!(run_settings().held && tick(&handler).unwrap().is_empty());
        assert_eq!(super::super::run_queue::list("task-9").len(), 1);
    }

    fn event(value: Value) -> Value {
        value
    }

    #[test]
    fn a_turn_records_what_the_agent_did_and_who_let_it() {
        let mut turn = Turn { cwd: Some(if cfg!(windows) { r"C:\work".into() } else { "/work".into() }), ..Turn::default() };
        for e in [
            event(json!({"event": "turn.started"})),
            event(json!({"event": "output.delta", "stream": "assistant", "text": "Looking."})),
            event(json!({"event": "tool_call.requested", "tool_call": {"tool": "Read", "arguments": {"file_path": "a.md"}, "external_call_id": "c1"}})),
            event(json!({"event": "tool_call.result", "external_call_id": "c1", "ok": true})),
            event(json!({"event": "tool_call.requested", "tool_call": {"tool": "Bash", "arguments": {"command": "npm test"}, "external_call_id": "c2"}})),
            event(json!({"event": "approval.requested", "approval": {"request_id": "r1", "risk": "exec", "tool_call": {"tool": "Bash", "arguments": {"command": "npm test"}}}})),
            event(json!({"event": "approval.resolved", "approval": {"request_id": "r1", "decided_by": "autonomy", "decision": "allow_once"}})),
            event(json!({"event": "tool_call.requested", "tool_call": {"tool": "Bash", "arguments": {"command": "git push"}, "external_call_id": "c3"}})),
            event(json!({"event": "approval.requested", "approval": {"request_id": "r2", "risk": "external_side_effect", "tool_call": {"tool": "Bash", "arguments": {"command": "git push"}}}})),
            event(json!({"event": "approval.resolved", "approval": {"request_id": "r2", "decided_by": "caller", "decision": "deny"}})),
            // Asked about before the CLI said it was calling: a line of its own.
            event(json!({"event": "approval.requested", "approval": {"request_id": "r3", "tool_call": {"tool": "mcp__unzoo__browser_navigate", "arguments": {"url": "https://example.com"}}}})),
            event(json!({"event": "output.delta", "stream": "assistant", "text": "Done."})),
        ] {
            turn.read(&e);
        }
        let a = &turn.activity;
        assert_eq!(a.len(), 4, "{a:#?}");
        assert_eq!((a[0]["verb"].as_str(), a[0]["target"].as_str(), a[0]["risk"].as_str()), (Some("read"), Some("a.md"), Some("read")));
        assert_eq!(a[0]["ok"], true);
        assert_eq!((a[1]["decided_by"].as_str(), a[1]["decision"].as_str()), (Some("autonomy"), Some("allow")));
        assert_eq!((a[2]["decided_by"].as_str(), a[2]["decision"].as_str()), (Some("person"), Some("deny")));
        assert_eq!(a[2]["risk"], "external_side_effect");
        assert_eq!((a[3]["verb"].as_str(), a[3]["target"].as_str()), (Some("open"), Some("https://example.com")));
        assert_eq!(a[3]["risk"], "exec");
        assert!(turn.waiting, "r3 is still open");
        assert_eq!(turn.reply(), "Looking.\n\nDone.");
    }

    #[test]
    fn ids_are_found_in_tool_output_even_inside_escaped_json() {
        assert_eq!(id_after(r#"{"session_id":"17","cols":120}"#, "session_id").as_deref(), Some("17"));
        assert_eq!(
            id_after(r#"[{"type":"text","text":"{\"tab_id\": 1030143360, \"url\": \"x\"}"}]"#, "tab_id").as_deref(),
            Some("1030143360")
        );
        assert_eq!(id_after("no ids here", "tab_id"), None);
        assert_eq!(id_after(r#"{"tab_id": null}"#, "tab_id").as_deref(), Some("null"));
    }

    #[test]
    fn a_turn_remembers_the_terminals_and_tabs_its_agent_used() {
        let mut turn = Turn::default();
        for e in [
            json!({"event": "tool_call.requested", "tool_call": {"tool": "mcp__unterm__session_create", "arguments": {}, "external_call_id": "c1"}}),
            json!({"event": "tool_call.result", "external_call_id": "c1", "ok": true,
                   "output": r#"[{"type":"text","text":"{\"session_id\":\"5\"}"}]"#}),
            json!({"event": "tool_call.requested", "tool_call": {"tool": "mcp__unterm__exec_run_wait", "arguments": {"session_id": "5", "command": "dir"}, "external_call_id": "c2"}}),
            json!({"event": "tool_call.requested", "tool_call": {"tool": "mcp__unterm__screen_text", "arguments": {"session_id": 9}, "external_call_id": "c3"}}),
            json!({"event": "tool_call.requested", "tool_call": {"tool": "mcp__unzoo__tab_create", "arguments": {"url": "https://x"}, "external_call_id": "c4"}}),
            json!({"event": "tool_call.result", "external_call_id": "c4", "ok": true, "output": r#"{"tab_id": 77}"#}),
            json!({"event": "tool_call.requested", "tool_call": {"tool": "mcp__unzoo__browser_get_title", "arguments": {"tab_id": 77}, "external_call_id": "c5"}}),
            // Another program's output naming a session is not a terminal.
            json!({"event": "tool_call.requested", "tool_call": {"tool": "Bash", "arguments": {"command": "echo"}, "external_call_id": "c6"}}),
            json!({"event": "tool_call.result", "external_call_id": "c6", "ok": true, "output": r#"{"session_id":"99"}"#}),
        ] {
            turn.read(&e);
        }
        assert_eq!(turn.terminals, vec!["5".to_string(), "9".to_string()]);
        assert_eq!(turn.tabs, vec!["77".to_string()]);
        // Only what it opened itself is closed when the run ends: terminal 9
        // was there before (the person's, perhaps).
        assert_eq!(turn.opened_terminals, vec!["5".to_string()]);
        assert_eq!(turn.opened_tabs, vec!["77".to_string()]);
    }

    #[test]
    fn tools_are_known_by_their_server_whichever_agent_names_them() {
        assert!(from_server("mcp__unzoo__tab_create", "unzoo"));
        assert!(from_server("unzoo.tab_create", "unzoo"));
        assert!(!from_server("mcp__unzoo_x__tab_create", "unzoo"));
        assert!(from_server("unterm_exec_run_wait", "unterm"));
        assert!(!from_server("unzooish.tab_create", "unzoo"));
        assert!(!from_server("shell", "unterm"));
    }

    #[test]
    fn a_closed_terminal_is_read_from_where_the_viewer_is() {
        let kept = json!({"session_id": "5", "text": "a\nb\nc", "first_row": 10, "row_count": 3, "closed": true});
        assert_eq!(kept_from(kept.clone(), None), kept);
        let rest = kept_from(kept.clone(), Some(11));
        assert_eq!((rest["first_row"].as_i64(), rest["text"].as_str(), rest["row_count"].as_u64()), (Some(11), Some("b\nc"), Some(2)));
        // Before the start: all of it; past the end: nothing more.
        assert_eq!(kept_from(kept.clone(), Some(0))["text"], "a\nb\nc");
        assert_eq!(kept_from(kept, Some(40))["row_count"], 0);
    }

    #[test]
    fn the_closing_words_leave_out_what_was_said_on_the_way() {
        let report = "Removing a project closes its server. ".repeat(8);
        let told = |parts: &[&str]| {
            let mut turn = Turn::default();
            for part in parts {
                turn.read(&json!({"event": "tool_call.requested", "tool_call": {"tool": "Bash", "arguments": {}}}));
                for piece in part.split_inclusive(' ') {
                    turn.read(&json!({"event": "output.delta", "stream": "assistant", "text": piece}));
                }
            }
            turn.closing()
        };
        assert_eq!(told(&["Still building.", &report]), report.trim());
        assert_eq!(told(&[&report, "Look at the screen.", &report]), report.trim());
        // A last small step after the report.
        assert_eq!(told(&["Still building.", &report, "Cleaned up."]), format!("{}\n\nCleaned up.", report.trim()));
        assert_eq!(told(&["Still building.", "It is done, and the tests pass."]), "It is done, and the tests pass.");
        assert_eq!(told(&["Mended the test.", "Done."]), "Mended the test.\n\nDone.", "too little by itself");
        assert_eq!(told(&[]), "");
        let mut turn = Turn::default();
        turn.read(&json!({"event": "output.delta", "stream": "assistant", "text": report}));
        turn.read(&json!({"event": "tool_call.requested", "tool_call": {"tool": "Bash", "arguments": {}}}));
        turn.read(&json!({"event": "output.delta", "stream": "assistant", "text": "The folder is clean again now."}));
        assert_eq!(turn.closing(), format!("{}\n\nThe folder is clean again now.", report.trim()), "said before any tool");
    }

    #[test]
    fn a_very_long_reply_keeps_its_beginning_and_end() {
        let turn = Turn { text: format!("start{}end", "é".repeat(MAX_REPLY)), ..Turn::default() };
        let reply = turn.reply();
        assert!(reply.starts_with("start") && reply.ends_with("end"));
        assert!(reply.contains("\n\n…\n\n"));
        assert!(reply.len() <= MAX_REPLY + 16);
    }
}
