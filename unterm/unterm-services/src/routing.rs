//! Making the front door the only door.
//!
//! Everything M5 built — leases, evidence, revocation, the audit trail — is
//! worth exactly as much as the difficulty of going around it. A model that
//! can run `curl http://127.0.0.1:9222/json` or `npx playwright` has a
//! browser with no lease, no record and nothing to revoke, and every panel
//! Unterm shows about what it did is then a polite fiction.
//!
//! So a managed brain's shell is checked for the ways round: raw CDP, the
//! automation libraries, the drivers, and launching a browser with a
//! debugging port of its own. Refused with the thing to do instead, because
//! a refusal that does not say "use provider.call" is one the model will work
//! around rather than comply with.
//!
//! **This is not a sandbox.** A determined model can obfuscate a command
//! beyond what pattern-matching sees, and nothing here stops it — the same
//! honest limit as the approval boundary. What it does do is make the
//! supported path the easy one and the way round a deliberate act that
//! leaves a refusal in the trail. Enforcement that cannot be evaded needs the
//! operating system, and that is a different piece of work than this.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Why a command was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detour {
    /// What was recognised: `cdp`, `automation_library`, `webdriver`,
    /// `browser_launch`.
    pub kind: &'static str,
    /// The fragment that matched, so a person reading the refusal can see
    /// what tripped it rather than guessing.
    pub matched: String,
    /// What to do instead.
    pub instead: &'static str,
}

impl std::fmt::Display for Detour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "this drives a browser directly ({}: {:?}). {}",
            self.kind, self.matched, self.instead
        )
    }
}

const USE_THE_PROVIDER: &str =
    "Use the browser tools you were given (the unzoo MCP tools, or provider.acquire and provider.call), so the \
     work is leased, recorded and revocable. If they are missing or cannot do this, do not install or start \
     another browser: say provider_capability_missing, tell the user what you needed, and stop.";

/// Whether a shell command is a way around the provider.
///
/// Matched on the command text with word-ish boundaries rather than bare
/// `contains`: a repository called `playwright-notes` is not an attempt to
/// drive a browser, and a check that cannot tell them apart gets turned off.
pub fn detour_in_command(command: &str) -> Option<Detour> {
    let lowered = command.to_lowercase();

    // The flags that open the protocol, whoever passes them.
    for needle in ["--remote-debugging-port", "--remote-debugging-pipe"] {
        if lowered.contains(needle) {
            return Some(Detour {
                kind: "cdp",
                matched: needle.to_string(),
                instead: USE_THE_PROVIDER,
            });
        }
    }

    // Talking to one. Both halves are required — a loopback address with a
    // port, *and* a devtools path — because either alone is ordinary work:
    // `curl localhost:8080` is somebody's dev server, and
    // `example.com/json/version-history` is a web page.
    if let Some(matched) = local_devtools_endpoint(&lowered) {
        return Some(Detour {
            kind: "cdp",
            matched,
            instead: USE_THE_PROVIDER,
        });
    }

    // The provider's own HTTP door takes any identity it is told. Work goes
    // through its tools, where the identity is judged.
    if let Some(host) = ["127.0.0.1:9399", "localhost:9399", "[::1]:9399", "0.0.0.0:9399"].iter().find(|h| lowered.contains(**h)) {
        return Some(Detour { kind: "provider_backdoor", matched: host.to_string(), instead: USE_THE_PROVIDER });
    }

    let runs = without_reading(&lowered);
    for (token, kind) in [
        ("playwright", "automation_library"),
        ("puppeteer", "automation_library"),
        ("selenium", "webdriver"),
        ("webdriver", "webdriver"),
        ("chromedriver", "webdriver"),
        ("geckodriver", "webdriver"),
        ("undetected_chromedriver", "webdriver"),
    ] {
        if contains_token(&runs, token) {
            return Some(Detour {
                kind,
                matched: token.to_string(),
                instead: USE_THE_PROVIDER,
            });
        }
    }

    // Starting a browser at all. Headless or not: a second browser is a
    // second identity, with the user's profile or without it.
    const BROWSERS: &[&str] = &[
        "chromium",
        "google-chrome",
        "chrome.exe",
        "msedge",
        "firefox",
        "brave-browser",
    ];
    if BROWSERS.iter().any(|browser| contains_token(&lowered, browser)) {
        let starts_it = lowered.contains("--headless")
            || lowered.contains("--user-data-dir")
            || lowered.contains("--remote-debugging");
        if starts_it {
            return Some(Detour {
                kind: "browser_launch",
                matched: "a browser with automation flags".to_string(),
                instead: USE_THE_PROVIDER,
            });
        }
    }
    None
}

/// The command without the parts that only look for a word: searching a
/// project for `playwright` or committing a note about it runs nothing. A
/// part whose output goes into an interpreter is kept, as is one with a
/// substitution in it.
fn without_reading(lowered: &str) -> String {
    const READERS: &[&str] = &[
        "grep", "egrep", "rg", "findstr", "select-string", "sls", "cat", "type", "get-content", "gc", "less",
        "head", "tail", "echo", "write-output", "ls", "dir", "get-childitem", "cd", "set-location", "wc",
    ];
    const GIT_READS: &[&str] = &["grep", "log", "commit", "diff", "show", "add", "status", "blame"];
    const DROPS: &[&str] = &["uninstall", "remove", "rm", "un", "ls", "list", "why"];
    let mut kept = String::new();
    let mut rest = lowered;
    while !rest.is_empty() {
        let end = rest.find(['|', ';', '&', '\n', '\r']).unwrap_or(rest.len());
        let (part, tail) = rest.split_at(end);
        let piped = tail.starts_with('|') && !tail.starts_with("||");
        let after = tail.trim_start_matches(['|', ';', '&', '\n', '\r']);
        let mut words = part.split_whitespace();
        let first = words.next().unwrap_or_default();
        let program = program_of(first);
        let second = words.next().unwrap_or_default();
        let reads = READERS.contains(&program)
            || (program == "git" && GIT_READS.contains(&second))
            || (matches!(program, "npm" | "pnpm" | "yarn" | "bun" | "pip" | "pip3") && DROPS.contains(&second));
        // Fed to another program that is itself a reader is still reading.
        let next = program_of(after.split_whitespace().next().unwrap_or_default());
        let fed = piped && !READERS.contains(&next) && !matches!(next, "sort" | "uniq" | "jq" | "sed" | "awk" | "select-object");
        if !reads || fed || part.contains("$(") || part.contains('`') || part.contains("--pre") {
            kept.push_str(part);
        }
        kept.push(' ');
        rest = after;
    }
    kept
}

/// `"C:\tools\node.exe"` and `node` are the same program.
fn program_of(word: &str) -> &str {
    let word = word.trim_matches(['"', '\'', '(']);
    let word = word.rsplit(['/', '\\']).next().unwrap_or(word);
    ["exe", "cmd", "bat", "ps1"].iter().find_map(|ext| word.strip_suffix(ext)?.strip_suffix('.')).unwrap_or(word)
}

/// How far a command is followed through scripts that start scripts.
const FOLLOW: usize = 4;
/// Larger than this is a bundle, not a script somebody just wrote.
const SCRIPT_BYTES: u64 = 512 * 1024;

/// [`detour_in_command`], and the same question asked of what the command
/// starts: a script file it names, and the `package.json` script behind
/// `npm run`. Written to a file first, the way round is the same way round.
pub fn detour_in_run(command: &str, cwd: Option<&Path>) -> Option<Detour> {
    follow(command, cwd, FOLLOW, &mut Vec::new())
}

fn follow(command: &str, cwd: Option<&Path>, depth: usize, seen: &mut Vec<PathBuf>) -> Option<Detour> {
    if let Some(found) = detour_in_command(command) {
        return Some(found);
    }
    if depth == 0 {
        return None;
    }
    let mut cwd = cwd.map(Path::to_path_buf);
    for part in command.split(['|', ';', '&', '\n', '\r']) {
        let words: Vec<&str> =
            part.split_whitespace().map(|w| w.trim_matches(['"', '\'', '(', ')'])).filter(|w| !w.is_empty()).collect();
        let Some(program) = words.first().map(|w| w.to_lowercase()) else { continue };
        let program = program_of(&program).to_string();
        if matches!(program.as_str(), "cd" | "set-location" | "pushd") {
            if let (Some(to), Some(from)) = (words.get(1), &cwd) {
                cwd = Some(from.join(to));
            }
            continue;
        }
        if let (true, Some(dir)) = (matches!(program.as_str(), "npm" | "pnpm" | "yarn" | "bun"), &cwd) {
            let named = match words.get(1).copied() {
                Some("run" | "run-script") => words.get(2).copied(),
                Some("t" | "tst") => Some("test"),
                other => other,
            };
            if let Some(script) = named.and_then(|name| package_script(dir, name)) {
                if let Some(found) = follow(&script, Some(dir), depth - 1, seen) {
                    return Some(found);
                }
            }
        }
        // Only what is run: a script named to `git add` is not started.
        let starts = matches!(
            program.as_str(),
            "node" | "bun" | "deno" | "tsx" | "ts-node" | "npx" | "python" | "python3" | "py" | "uv" | "bash" | "sh" | "zsh"
                | "pwsh" | "powershell" | "cmd" | "source" | "." | "ruby" | "start"
        );
        let candidates: &[&str] = if starts { &words[1..] } else { &words[..1] };
        for word in candidates {
            let path = match &cwd {
                Some(dir) => dir.join(word),
                None => PathBuf::from(word),
            };
            let Some(kind) = script_kind(&path) else { continue };
            if seen.contains(&path) || std::fs::metadata(&path).map_or(true, |m| !m.is_file() || m.len() > SCRIPT_BYTES) {
                continue;
            }
            seen.push(path.clone());
            let Ok(text) = std::fs::read(&path) else { continue };
            let text = String::from_utf8_lossy(&text);
            let found = match kind {
                Kind::Shell => text
                    .lines()
                    .filter(|line| !line.trim_start().starts_with(['#', ':']))
                    .find_map(|line| follow(line, cwd.as_deref(), depth - 1, seen)),
                Kind::Program => imports(&text),
            };
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

enum Kind {
    /// Lines that are commands themselves.
    Shell,
    /// A program: only what it loads or talks to counts, not every word.
    Program,
}

fn script_kind(path: &Path) -> Option<Kind> {
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" => Some(Kind::Shell),
        "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" | "tsx" | "py" | "rb" => Some(Kind::Program),
        _ => None,
    }
}

/// The automation library a program loads, or the browser port it opens.
fn imports(text: &str) -> Option<Detour> {
    for line in text.lines() {
        let line = line.trim().to_lowercase();
        if line.starts_with(['#', '*']) || line.starts_with("//") {
            continue;
        }
        let loads = ["import", "require", "from "].iter().any(|word| line.contains(word));
        let talks = line.contains("--remote-debugging") || local_devtools_endpoint(&line).is_some();
        let starts = ["spawn", "exec", "popen", "subprocess", "system("].iter().any(|word| line.contains(word));
        if loads || talks || starts {
            if let Some(found) = detour_in_command(&line) {
                return Some(found);
            }
        }
    }
    None
}

fn package_script(dir: &Path, name: &str) -> Option<String> {
    let text = std::fs::read(dir.join("package.json")).ok()?;
    let package: Value = serde_json::from_slice(&text).ok()?;
    package.get("scripts")?.get(name)?.as_str().map(str::to_string)
}

/// A loopback address with a port, next to a devtools path.
///
/// Returned as the matched fragment so a refusal can show what tripped it.
fn local_devtools_endpoint(lowered: &str) -> Option<String> {
    const LOOPBACK: &[&str] = &["127.0.0.1:", "localhost:", "[::1]:", "0.0.0.0:"];
    const PATHS: &[&str] = &["/json", "/devtools"];
    let host = LOOPBACK.iter().find(|host| lowered.contains(**host))?;
    if !PATHS.iter().any(|path| lowered.contains(path)) {
        return None;
    }
    // Report the whole endpoint rather than just the host, so the message
    // names the thing rather than a prefix of it.
    let start = lowered.find(host)?;
    let fragment: String = lowered[start..]
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '\'' && *c != '"' && *c != '|')
        .collect();
    Some(fragment)
}

/// Whether `token` appears in `text` as its own word-ish run.
///
/// Package names carry hyphens and dots, so those count as part of a token;
/// letters and digits either side mean it is part of a longer name.
fn contains_token(text: &str, token: &str) -> bool {
    let mut from = 0;
    while let Some(offset) = text[from..].find(token) {
        let start = from + offset;
        let end = start + token.len();
        let before_ok = start == 0
            || !text[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let after_ok = end == text.len()
            || !text[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if before_ok && after_ok {
            return true;
        }
        from = end;
    }
    false
}

/// Check one tool request from a brain.
///
/// Only shell-ish tools carry commands; everything else passes through here
/// untouched and is judged by the gateway as usual. The tool's *name* is
/// deliberately not consulted — every CLI spells its shell tool differently,
/// and what matters is what the command would do.
pub fn detour_in_tool(_name: &str, arguments: &Value) -> Option<Detour> {
    let command = arguments
        .get("command")
        .or_else(|| arguments.get("cmd"))
        .or_else(|| arguments.get("script"))
        .and_then(Value::as_str);
    match command {
        Some(command) => detour_in_command(command),
        // A tool that names a URL can still be a way round: fetching the CDP
        // endpoint over HTTP is the same detour with a different spelling.
        None => arguments
            .get("url")
            .and_then(Value::as_str)
            .and_then(detour_in_command),
    }
}

/// The gateway method that stands for "this workspace may use its own
/// automation stack".
///
/// A grant on this is how an exception is given: it inherits the whole grant
/// machinery — a TTL, an actor, a task, revocation — rather than growing a
/// second permission system with its own bugs. There is no way to turn it on
/// globally, which is the point: an exception without a scope is a setting.
pub const EXCEPTION_METHOD: &str = "brain.automation_exception";

/// Whether somebody has been allowed to go around the provider, and said so.
///
/// Checked *after* a detour is recognised, so the audit trail records what
/// would have been refused and on whose authority it was not. An exception
/// that leaves no trace is indistinguishable from a hole.
pub fn exception_for(actor: Option<&str>, task_id: Option<&str>) -> Option<String> {
    let mut context = unterm_gateway::ActionContext::new(EXCEPTION_METHOD);
    context.actor = actor.map(str::to_string);
    context.task_id = task_id.map(str::to_string);
    // Asked at the risk the exception actually covers: going around the
    // provider drives a browser directly, and that reaches off this machine.
    // It used to ask at `Destructive`, which was never true of it -- with
    // only three bands, the top one was the only way to say "this needs a
    // serious grant, not a passing one". Now that there is a band for it,
    // saying so plainly is also what lets the exception keep working: the
    // top three are single-use by contract, and an escape hatch that expires
    // on its own is exactly the standing, time-boxed thing they forbid.
    crate::gateway::grant_covering(&context, unterm_gateway::Risk::ExternalSideEffect)
}

/// The longest an exception may last. Long enough for a day's work on a
/// project's own browser tests, short enough that nobody finds it still open
/// next month.
pub const EXCEPTION_MAX_SECONDS: i64 = 24 * 60 * 60;

/// One spelling per folder, so the grant and the question name the same one.
fn folder_key(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text).trim_end_matches('/').to_string();
    if cfg!(windows) { text.to_lowercase() } else { text }
}

fn grants_store() -> anyhow::Result<std::sync::Arc<unterm_tasks::TaskStore>> {
    crate::cockpit::fleet_store::tasks().ok_or_else(|| anyhow::anyhow!("there is no store to keep the exception in"))
}

/// Let agents run a project's own browser automation, in this folder and
/// below, for a while. Given by a person, never by an agent.
pub fn allow_in(folder: &Path, seconds: i64, given_by: &str) -> anyhow::Result<unterm_tasks::Grant> {
    anyhow::ensure!(folder.is_dir(), "not a folder: {}", folder.display());
    anyhow::ensure!(folder.parent().is_some(), "choose a project's folder, not a whole drive");
    anyhow::ensure!(
        (60..=EXCEPTION_MAX_SECONDS).contains(&seconds),
        "an exception lasts between a minute and {} hours",
        EXCEPTION_MAX_SECONDS / 3600
    );
    let grant = grants_store()?.create_grant(unterm_tasks::NewGrant {
        scope_or_once: Some(unterm_tasks::Scope::Resource),
        method: Some(EXCEPTION_METHOD.to_string()),
        resource: Some(folder_key(folder)),
        max_risk: Some(unterm_gateway::Risk::ExternalSideEffect.as_str().to_string()),
        ttl_seconds: Some(seconds),
        ..Default::default()
    })?;
    crate::audit_store::append(&json!({
        "at": chrono::Utc::now().to_rfc3339(),
        "event": "routing.exception_given",
        "folder": grant.resource,
        "grant_id": grant.id,
        "expires_at": grant.expires_at,
        "by": given_by,
    }));
    Ok(grant)
}

/// The exceptions that still hold.
pub fn exceptions() -> anyhow::Result<Vec<unterm_tasks::Grant>> {
    let now = chrono::Utc::now().to_rfc3339();
    Ok(grants_store()?
        .grants()?
        .into_iter()
        .filter(|grant| grant.method.as_deref() == Some(EXCEPTION_METHOD) && grant.is_live(&now))
        .collect())
}

/// End one before its time. Only an exception: any other grant is not this
/// door's to take back.
pub fn end_exception(id: &str) -> anyhow::Result<bool> {
    if !exceptions()?.iter().any(|grant| grant.id == id) {
        return Ok(false);
    }
    grants_store()?.revoke_grant(id)?;
    crate::audit_store::append(&json!({
        "at": chrono::Utc::now().to_rfc3339(),
        "event": "routing.exception_ended",
        "grant_id": id,
    }));
    Ok(true)
}

/// The project a git worktree belongs to. Work on a project happens in
/// worktrees kept elsewhere, and an exception for the project means those
/// too. The project has to know the worktree: a `.git` file alone is
/// something an agent could write.
fn project_of(folder: &Path) -> Option<PathBuf> {
    let link = folder.ancestors().map(|dir| dir.join(".git")).find(|git| git.exists())?;
    let text = std::fs::read_to_string(&link).ok()?;
    let entry = PathBuf::from(text.trim().strip_prefix("gitdir:")?.trim());
    let back = std::fs::read_to_string(entry.join("gitdir")).ok()?;
    if folder_key(Path::new(back.trim())) != folder_key(&link) || entry.parent()?.file_name()? != "worktrees" {
        return None;
    }
    entry.parent()?.parent()?.parent().map(Path::to_path_buf)
}

/// The exception that holds in `cwd`: given for it, or for a folder above.
fn exception_in(cwd: Option<&Path>) -> Option<String> {
    let cwd = cwd?;
    let project = project_of(cwd);
    let folders: Vec<String> = cwd.ancestors().chain(project.iter().flat_map(|p| p.ancestors())).map(folder_key).collect();
    exceptions()
        .ok()?
        .into_iter()
        .find(|grant| grant.resource.as_ref().is_some_and(|folder| folders.contains(folder)))
        .map(|grant| grant.id)
}

/// The words a tool call would run or fetch, if it is one that could go
/// round the provider: a shell, one of our terminals, a fetch.
fn words_of(tool: &str, input: &Value) -> Option<String> {
    match crate::tool_risk::mcp_parts(tool) {
        Some(("unterm", _)) => {}
        // Another server's tool runs nothing on this computer's shell.
        Some(_) => return None,
        None => {}
    }
    crate::tool_risk::command_of(input)
        .or_else(|| {
            ["script", "argv", "text", "input", "data", "url"].iter().find_map(|key| match input.get(*key)? {
                Value::String(text) => Some(text.clone()),
                Value::Array(parts) => Some(parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
                _ => None,
            })
        })
}

/// Judge one tool call of a managed agent. `Some` is the refusal to tell it.
pub fn judge_tool(tool: &str, input: &Value, cwd: Option<&str>, who: &crate::audit_store::Correlation) -> Option<String> {
    judge_command(&words_of(tool, input)?, cwd, who)
}

/// An agent that kept its own shell may run a command without asking, and
/// then nothing here can stop it: what is left is to say it happened.
pub fn note_seen(tool: &str, input: &Value, cwd: Option<&str>, who: &crate::audit_store::Correlation) {
    let Some(detour) = words_of(tool, input).and_then(|words| detour_in_run(&words, cwd.map(Path::new))) else { return };
    log::warn!("an agent with its own shell drives a browser directly: {} ({})", detour.kind, detour.matched);
    crate::audit_store::append_correlated(
        &json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "event": "routing.detour_seen",
            "detour": detour.kind,
            "matched": detour.matched,
        }),
        who,
    );
}

/// The same judgement for a command, whichever door it came through. Both the
/// refusal and a pass under an exception are in the trail.
pub fn judge_command(command: &str, cwd: Option<&str>, who: &crate::audit_store::Correlation) -> Option<String> {
    let folder = cwd.map(Path::new);
    let detour = detour_in_run(command, folder)?;
    let grant = exception_in(folder);
    crate::audit_store::append_correlated(
        &json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "event": if grant.is_some() { "routing.exception_used" } else { "routing.refused" },
            "detour": detour.kind,
            "matched": detour.matched,
            "route": "browser",
        }),
        &crate::audit_store::Correlation {
            state: Some(if grant.is_some() { "allowed_by_exception" } else { "denied" }.to_string()),
            grant_id: grant.clone(),
            ..who.clone()
        },
    );
    grant.is_none().then(|| format!("policy.blocked_pattern: {detour}"))
}

/// What the browser capability must never fall back to.
///
/// M6's third gate, in one sentence: when the provider is offline the work
/// waits. It does not quietly reach for another browser stack, because a
/// fallback is a second identity, a second cookie jar and a second set of
/// fingerprints — the exact thing the user chose this browser to avoid.
pub fn fallback_is_never_allowed() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_ways_round_are_refused() {
        for command in [
            "curl http://127.0.0.1:9222/json/version",
            "curl -s localhost:9222/json/list | jq",
            "chromium --headless --remote-debugging-port=9222",
            "npx playwright test",
            "pip install undetected_chromedriver",
            "python -m selenium.webdriver",
            "node -e \"require('puppeteer').launch()\"",
            "chromedriver --port=4444",
            "google-chrome --user-data-dir=/tmp/x --headless",
        ] {
            let detour = detour_in_command(command)
                .unwrap_or_else(|| panic!("{command} was not recognised as a detour"));
            assert!(
                detour.instead.contains("provider.call"),
                "the refusal does not say what to do instead: {detour}"
            );
        }
    }

    #[test]
    fn ordinary_work_is_not_refused() {
        // A check that fires on innocent commands is a check somebody turns
        // off, and then none of it is enforced.
        for command in [
            "cargo test -p unterm-providers",
            "git commit -m 'notes on playwrights and their plays'",
            "grep -r playwright_notes ./docs",
            "ls ~/projects/chromium-notes",
            "echo 'the webdriver_history.md file'",
            "curl https://example.com/json/version-history",
            "firefox",
            "open -a 'Unzoo Browser'",
        ] {
            assert_eq!(
                detour_in_command(command),
                None,
                "{command} was wrongly refused"
            );
        }
    }

    #[test]
    fn reading_about_a_library_is_not_running_it() {
        for command in [
            "rg playwright src",
            "git log --grep playwright",
            "grep -rn puppeteer . | head -5",
            "cat playwright.config.ts",
            "npm uninstall puppeteer",
            "git commit -m 'drop selenium'; cargo test",
        ] {
            assert_eq!(detour_in_command(command), None, "{command} was wrongly refused");
        }
        for command in [
            "echo \"require('puppeteer').launch()\" | node",
            "cat run-playwright.txt | bash",
            "echo $(npx playwright test)",
            "rg x src && npx playwright test",
            "npm install playwright",
        ] {
            assert!(detour_in_command(command).is_some(), "{command} went through");
        }
    }

    #[test]
    fn a_script_is_followed_to_what_it_starts() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("a.js", "// playwright is mentioned here only\nconsole.log('playwright');\n");
        write("b.mjs", "import { chromium } from 'playwright';\n");
        write("c.py", "import subprocess\nsubprocess.run(['chrome.exe', '--remote-debugging-port=9222'])\n");
        write("d.sh", "# hello\nnode b.mjs\n");
        write("package.json", r#"{"scripts": {"e2e": "playwright test", "test": "npm run e2e", "build": "tsc"}}"#);
        let run = |command: &str| detour_in_run(command, Some(dir.path())).is_some();
        assert!(!run("node a.js") && !run("npm run build") && !run("git add b.mjs"));
        assert!(run("node b.mjs") && run("python c.py") && run("bash d.sh") && run("./d.sh"));
        assert!(run("npm test") && run("pnpm e2e") && run("npm run e2e -- --headed"));
        write("loop.sh", "bash loop.sh\n");
        assert!(!run("bash loop.sh"), "a script that starts itself ends");
    }

    #[test]
    fn an_exception_holds_in_its_folder_until_it_ends_and_is_in_the_trail() {
        let _env = crate::test_env::IsolatedEnv::new();
        let root = tempfile::tempdir().unwrap();
        let (mine, other) = (root.path().join("mine"), root.path().join("other"));
        std::fs::create_dir_all(mine.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let who = crate::audit_store::Correlation { session_id: Some("ags_1".into()), ..Default::default() };
        let judge = |dir: &Path| {
            judge_tool("mcp__unterm__exec_run_wait", &json!({"command": "npx playwright test"}), dir.to_str(), &who)
        };
        let refused = judge(&mine).expect("off by default");
        assert!(refused.contains("provider_capability_missing"), "{refused}");
        assert!(allow_in(&mine, EXCEPTION_MAX_SECONDS + 1, "test").is_err(), "it always ends");
        let grant = allow_in(&mine, 3600, "test").unwrap();
        assert!(grant.expires_at.is_some());
        assert_eq!(judge(&mine.join("sub")), None);
        assert!(judge(&other).is_some(), "only where it was given");
        assert_eq!(exceptions().unwrap().len(), 1);
        // A worktree of the project, kept somewhere else -- but not a folder
        // that merely says it is one.
        let tree = root.path().join("tree");
        let entry = mine.join(".git").join("worktrees").join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
        assert!(judge(&tree).is_some(), "the project does not know it");
        std::fs::write(entry.join("gitdir"), format!("{}\n", tree.join(".git").display())).unwrap();
        assert_eq!(judge(&tree), None);
        assert!(end_exception(&grant.id).unwrap() && !end_exception(&grant.id).unwrap());
        assert!(judge(&mine).is_some());
        let trail = crate::audit_store::recent(50);
        for event in ["routing.refused", "routing.exception_given", "routing.exception_used", "routing.exception_ended"] {
            assert!(trail.iter().any(|e| e["event"] == event), "{event} left no trace");
        }
        assert!(trail.iter().any(|e| e["event"] == "routing.refused" && e["session_id"] == "ags_1"));
    }

    #[test]
    fn only_what_reaches_this_computer_is_judged() {
        let who = crate::audit_store::Correlation::default();
        assert_eq!(judge_tool("mcp__unzoo__browser_evaluate", &json!({"input": "playwright"}), None, &who), None);
        assert_eq!(judge_tool("mcp__github__create_issue", &json!({"text": "npx playwright"}), None, &who), None);
        assert_eq!(judge_tool("Read", &json!({"file_path": "playwright.config.ts"}), None, &who), None);
    }

    #[test]
    fn a_url_argument_is_checked_too() {
        // The same detour, spelled as a fetch rather than a shell command.
        let detour = detour_in_tool(
            "WebFetch",
            &json!({"url": "http://127.0.0.1:9222/json/version"}),
        );
        assert_eq!(detour.map(|d| d.kind), Some("cdp"));
    }

    #[test]
    fn a_tool_with_no_command_is_none_of_this_modules_business() {
        assert_eq!(detour_in_tool("Read", &json!({"file_path": "/tmp/x"})), None);
        assert_eq!(detour_in_tool("Bash", &json!({})), None);
    }

    #[test]
    fn a_package_name_that_merely_contains_the_word_is_left_alone() {
        assert_eq!(detour_in_command("cat playwrightsnotes.txt"), None);
        assert_eq!(detour_in_command("cd my_selenium_diary"), None);
        // But the real thing, wherever it sits in the line, is caught.
        assert!(detour_in_command("cd /tmp && npx playwright codegen").is_some());
    }

    #[test]
    fn an_exception_is_a_grant_with_a_clock_on_it() {
        // The compatibility escape hatch for a development workspace: given
        // by the layer above, checked here, expiring on its own. Not a
        // setting — an exception without a scope is a setting, and settings
        // are never turned back off.
        let _dir = crate::test_env::IsolatedEnv::new();

        assert_eq!(exception_for(Some("codex"), Some("tsk_1")), None);

        let store = crate::cockpit::fleet_store::tasks().unwrap();
        let grant = store
            .create_grant(unterm_tasks::NewGrant {
                scope_or_once: Some(unterm_tasks::Scope::Task),
                method: Some(EXCEPTION_METHOD.to_string()),
                actor: Some("codex".into()),
                task_id: Some("tsk_1".into()),
                resource: None,
                max_risk: Some("destructive".into()),
                ttl_seconds: Some(300),
            })
            .unwrap();
        assert_eq!(
            exception_for(Some("codex"), Some("tsk_1")).as_deref(),
            Some(grant.id.as_str())
        );
        // Scoped to that task: another one is still fenced in.
        assert_eq!(exception_for(Some("codex"), Some("tsk_2")), None);

        // And revoking it closes the hatch immediately.
        store.revoke_grant(&grant.id).unwrap();
        assert_eq!(exception_for(Some("codex"), Some("tsk_1")), None);
    }

    #[test]
    fn an_offline_browser_makes_work_wait_and_closes_the_other_stacks() {
        // M6's third gate, composed: when the provider is not there the work
        // waits, and every route that would quietly substitute a different
        // browser is refused. A fallback would be a second identity, a second
        // cookie jar and a second set of fingerprints — the exact thing the
        // user chose this browser to avoid.
        use std::sync::Arc;
        use unterm_providers::fake::{registered, FakeProvider};
        use unterm_providers::registry::{Acquire, Registry, WAITING_PROVIDER};
        use unterm_providers::Capability;
        use unterm_tasks::{NewLease, TaskStore};

        let _dir = crate::test_env::IsolatedEnv::new();

        let store = Arc::new(TaskStore::in_memory().unwrap());
        let registry = Registry::new(Arc::clone(&store));
        let browser = Arc::new(FakeProvider::new("browser"));
        registered(&registry, Arc::clone(&browser));
        registry.bind("browser").unwrap();

        browser.go_offline();
        let _ = registry.bind("browser");
        let waiting = registry
            .acquire(Capability::Browser, NewLease::default())
            .unwrap();
        match waiting {
            Acquire::Waiting { reason, .. } => assert_eq!(reason, WAITING_PROVIDER),
            other => panic!("an offline browser did not make the work wait: {other:?}"),
        }

        for fallback in [
            "npx playwright open https://example.com",
            "chromium --headless --user-data-dir=/tmp/fallback https://example.com",
            "python -c \"from selenium import webdriver\"",
            "curl http://127.0.0.1:9222/json/new?https://example.com",
        ] {
            assert!(
                detour_in_command(fallback).is_some(),
                "{fallback} would have substituted another browser stack"
            );
        }
        assert!(fallback_is_never_allowed());
    }

    #[test]
    fn a_browser_started_without_automation_flags_is_not_a_detour() {
        // Opening a browser to look at something is not driving one, and
        // refusing it would make Unterm unusable for ordinary work.
        assert_eq!(detour_in_command("firefox https://example.com"), None);
        assert!(detour_in_command("firefox --headless --user-data-dir=/tmp/p").is_some());
    }
}
