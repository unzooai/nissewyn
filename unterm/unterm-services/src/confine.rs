//! What a session may touch: the browser identity it was given, and the
//! folder of the space it works in.
//!
//! The person keeps spaces apart so that one's sign-ins and files do not
//! turn up in another. An approval level does not say that: at any level a
//! read is unasked, and "always allow clicks" was not said about another
//! identity's page. So this is judged first, before any rule or level:
//!
//! - **Another space's folder, or another browser identity**, from inside a
//!   space: refused, whoever asks and whatever the level. The way in is the
//!   person changing the space.
//! - **The same from a task in no space**, and **anywhere else outside the
//!   space's folder**: the person's own yes, each time, unless a rule of
//!   theirs says so.
//!
//! A command is a program: what it opens cannot be read off its words. The
//! paths it names are judged, and what it writes by redirection; a program
//! that computes a path is not caught here, which is why spaces that must
//! not meet belong to different accounts of the computer. Said, not hidden.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Set by the console when it starts a session, never by an agent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Confines {
    /// The browser identity it works in.
    #[serde(default)]
    pub browser_profile: String,
    /// The identity a call that names none lands in.
    #[serde(default)]
    pub unnamed_profile: String,
    /// Works in a space: refused what a task in no space is asked about.
    #[serde(default)]
    pub space: bool,
    /// The space's folder; empty: only the other spaces' are looked at.
    #[serde(default)]
    pub folder: String,
    /// The folders of the other spaces.
    #[serde(default)]
    pub others: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// What to tell the agent.
    Refuse(String),
    /// The person has to say yes, and to what.
    Ask(Reach),
}

/// Where a call reaches that is not the work's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reach {
    /// `identity`, `other_space` or `outside`.
    pub kind: &'static str,
    /// The browser identity, or the path.
    pub target: String,
}

/// Judge one tool call.
pub fn judge(confines: &Confines, tool: &str, input: &Value, cwd: Option<&str>) -> Option<Verdict> {
    let server = crate::tool_risk::mcp_parts(tool);
    if let Some(("unzoo", name)) = server {
        if let Some(found) = identity(confines, name, input) {
            return Some(found);
        }
    }
    let mut paths = crate::tool_risk::edited_paths(input);
    named_paths(input, &mut paths);
    if tool.eq_ignore_ascii_case("glob") {
        paths.extend(input.get("pattern").and_then(Value::as_str).filter(|p| Path::new(p).is_absolute()).map(str::to_string));
    }
    let mut worst = places(confines, paths.iter().map(String::as_str), cwd, true);
    if matches!(worst, Some(Verdict::Refuse(_))) {
        return worst;
    }
    let runs = matches!(server, Some(("unterm", _))) || server.is_none();
    if runs {
        let words = crate::tool_risk::command_of(input)
            .or_else(|| ["text", "input", "data"].iter().find_map(|key| input.get(*key)?.as_str().map(str::to_string)));
        match words.and_then(|words| judge_command(confines, &words, cwd)) {
            Some(found @ Verdict::Refuse(_)) => return Some(found),
            Some(found) => worst = worst.or(Some(found)),
            None => {}
        }
    }
    worst
}

/// Judge a command, whichever door it came through.
pub fn judge_command(confines: &Confines, command: &str, cwd: Option<&str>) -> Option<Verdict> {
    let words = words_of(command);
    // Named at all: another space's folder is out of reach. Anywhere else a
    // command may name a program or a system file, so only writes are asked
    // about.
    let named = places(confines, words.iter().map(String::as_str), cwd, false);
    if matches!(named, Some(Verdict::Refuse(_))) {
        return named;
    }
    let written = crate::path_scope::write_targets_in(command);
    let nowhere = |path: &&str| !matches!(path.to_ascii_lowercase().as_str(), "/dev/null" | "nul" | "$null" | "/dev/stderr" | "/dev/stdout");
    named.or(places(confines, written.iter().map(String::as_str).filter(nowhere), cwd, true))
}

fn identity(confines: &Confines, name: &str, input: &Value) -> Option<Verdict> {
    let own = confines.browser_profile.as_str();
    if own.is_empty() {
        return None;
    }
    let mut named = Vec::new();
    profiles_named(input, &mut named);
    // Everyone's tabs, with their titles and addresses.
    if input.get("scope").and_then(Value::as_str) == Some("all") {
        named.push("all of them".into());
    }
    let other = named.into_iter().find(|profile| profile != own);
    let other = other.or_else(|| {
        // Said nothing, a new page opens in the client's own identity.
        let opens = matches!(name, "tab_create" | "download_url" | "media_download_smart")
            || (name == "browser_navigate" && input.get("tab_id").is_none());
        let unnamed = confines.unnamed_profile.as_str();
        let says = has_key(input, "profile_id");
        (opens && !says && !unnamed.is_empty() && unnamed != own).then(|| unnamed.to_string())
    })?;
    Some(if confines.space {
        Verdict::Refuse(format!(
            "outside_this_space: this work is done in the browser profile \"{own}\" only, not \"{other}\". \
Pass profile_id=\"{own}\". If the task needs another sign-in, say so in your reply: the person can change this space's browser identity."
        ))
    } else {
        Verdict::Ask(Reach { kind: "identity", target: other })
    })
}

fn has_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map.contains_key(key) || map.values().any(|v| has_key(v, key)),
        Value::Array(list) => list.iter().any(|v| has_key(v, key)),
        _ => false,
    }
}

/// Every profile a call names, a batch's inner calls included.
fn profiles_named(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                match value.as_str() {
                    Some(text) if matches!(key.as_str(), "profile_id" | "profileId" | "profile") => {
                        if !text.trim().is_empty() {
                            out.push(text.trim().to_string());
                        }
                    }
                    _ => profiles_named(value, out),
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|value| profiles_named(value, out)),
        _ => {}
    }
}

/// The paths other tools name: a terminal's folder, files to upload, where
/// a download goes.
fn named_paths(input: &Value, out: &mut Vec<String>) {
    for key in ["AbsolutePath", "DirectoryPath", "SearchPath", "cwd", "workdir", "dir", "directory", "output_dir", "save_path", "files", "file_paths", "paths"] {
        match crate::tool_risk::named(input, &[key]) {
            Some(Value::String(path)) => out.push(path.clone()),
            Some(Value::Array(list)) => out.extend(list.iter().filter_map(Value::as_str).map(str::to_string)),
            _ => {}
        }
    }
}

/// Judge paths: in the space's own folder, in another's, or elsewhere.
fn places<'a>(confines: &Confines, paths: impl Iterator<Item = &'a str>, cwd: Option<&str>, elsewhere: bool) -> Option<Verdict> {
    let own: Vec<&str> = [Some(confines.folder.as_str()), cwd].into_iter().flatten().filter(|f| !f.is_empty()).collect();
    let mut ask = None;
    for path in paths.filter(|path| !path.trim().is_empty()) {
        let Some(full) = full_path(path, cwd) else { continue };
        let inside = |root: &&str| crate::path_scope::contains(Path::new(root), &full);
        if own.iter().any(inside) {
            continue;
        }
        if confines.others.iter().map(String::as_str).filter(|f| !f.is_empty()).any(|root| inside(&root)) {
            let shown = full.display();
            if confines.space {
                return Some(Verdict::Refuse(format!(
                    "outside_this_space: {shown} belongs to another workspace of the person's, which this work may not read or change. \
Do not look for another way to it. If the task needs it, say so in your reply."
                )));
            }
            ask.get_or_insert_with(|| Verdict::Ask(Reach { kind: "other_space", target: shown.to_string() }));
        } else if elsewhere && confines.space && !confines.folder.is_empty() {
            ask.get_or_insert_with(|| Verdict::Ask(Reach { kind: "outside", target: full.display().to_string() }));
        }
    }
    ask
}

/// Absolute, with `~` and `..` worked out. `None` when there is nothing to
/// start from.
fn full_path(path: &str, cwd: Option<&str>) -> Option<PathBuf> {
    let path = path.trim().trim_start_matches("file://");
    let home = || dirs_next::home_dir();
    let expanded = if path == "~" {
        home()?
    } else if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        home()?.join(rest)
    } else {
        native(path)
    };
    let full = if expanded.is_absolute() { expanded } else { Path::new(cwd.filter(|c| !c.is_empty())?).join(expanded) };
    let mut out = PathBuf::new();
    for part in full.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// Git Bash's `/c/work` is `C:\work`.
fn native(path: &str) -> PathBuf {
    let mut chars = path.chars();
    if cfg!(windows) && chars.next() == Some('/') {
        if let (Some(drive), None | Some('/')) = (chars.next().filter(char::is_ascii_alphabetic), chars.next()) {
            return PathBuf::from(format!("{drive}:/{}", path.get(3..).unwrap_or_default()));
        }
    }
    PathBuf::from(path)
}

/// The words of a command that could be paths: quotes taken off, and what
/// follows `=` in `--out=path` on its own.
fn words_of(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() || ";|&<>()`,".contains(c) => words.push(std::mem::take(&mut word)),
            None => word.push(c),
        }
    }
    words.push(word);
    let mut out = Vec::new();
    for word in words.into_iter().filter(|w| !w.is_empty()) {
        // A quoted script ("cd D:\b; type x") is words again.
        if word.contains(char::is_whitespace) {
            out.extend(word.split(|c: char| c.is_whitespace() || ";|&<>()`,\"'".contains(c)).filter(|w| !w.is_empty()).map(str::to_string));
        }
        if let Some((_, value)) = word.split_once('=') {
            out.push(value.to_string());
        }
        out.push(word);
    }
    // Only what is written like a place: `status` is a word, not a file.
    out.retain(|w| w.contains(['/', '\\']) || w.starts_with('~') || w == "..");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Two {
        _dir: tempfile::TempDir,
        a: String,
        b: String,
        root: PathBuf,
    }

    fn two() -> Two {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        // Without `\\?\`, as a person's folder is written.
        let root = PathBuf::from(root.display().to_string().trim_start_matches(r"\\?\"));
        for name in ["a", "b", "b space"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        let text = |name: &str| root.join(name).display().to_string();
        Two { a: text("a"), b: text("b"), root, _dir: dir }
    }

    fn in_a(two: &Two) -> Confines {
        Confines {
            browser_profile: "work-a".into(),
            unnamed_profile: "mcp-agent".into(),
            space: true,
            folder: two.a.clone(),
            others: vec![two.b.clone(), two.root.join("b space").display().to_string()],
        }
    }

    fn refused(verdict: Option<Verdict>) -> bool {
        matches!(verdict, Some(Verdict::Refuse(why)) if why.starts_with("outside_this_space"))
    }

    #[test]
    fn another_identity_is_out_of_reach_from_inside_a_space() {
        let two = two();
        let confines = in_a(&two);
        let call = |tool: &str, input: Value| judge(&confines, tool, &input, Some(&two.a));
        assert_eq!(call("mcp__unzoo__tab_create", json!({"profile_id": "work-a"})), None);
        assert_eq!(call("mcp__unzoo__browser_click", json!({"tab_id": "1", "selector": "ref=2"})), None);
        // However each CLI spells the tool.
        for tool in ["mcp__unzoo__tab_create", "unzoo.tab_create", "unzoo_tab_create"] {
            assert!(refused(call(tool, json!({"profile_id": "work-b"}))), "{tool}");
        }
        assert!(refused(call("mcp__unzoo__browser_get_text", json!({"profile_id": "work-b", "selector": "body"}))));
        assert!(refused(call("mcp__unzoo__tab_list", json!({"scope": "all"}))));
        // Naming none lands in the agents' shared identity.
        assert!(refused(call("mcp__unzoo__tab_create", json!({"url": "https://example.com"}))));
        assert!(refused(call("mcp__unzoo__browser_navigate", json!({"url": "https://example.com"}))));
        // Inside a batch.
        assert!(refused(call(
            "mcp__unzoo__page_batch_actions",
            json!({"actions": [{"tool": "browser_click", "arguments": {"profile_id": "work-b"}}]}),
        )));
    }

    #[test]
    fn a_task_in_no_space_asks_before_another_identity() {
        let confines = Confines { browser_profile: "mcp-agent".into(), unnamed_profile: "mcp-agent".into(), ..Confines::default() };
        assert_eq!(judge(&confines, "mcp__unzoo__tab_create", &json!({}), None), None);
        assert!(matches!(
            judge(&confines, "mcp__unzoo__tab_create", &json!({"profile_id": "work"}), None),
            Some(Verdict::Ask(_))
        ));
    }

    #[test]
    fn another_spaces_files_are_out_of_reach_by_every_door() {
        let two = two();
        let confines = in_a(&two);
        let secret = format!("{}/secret.txt", two.b);
        let call = |tool: &str, input: Value| judge(&confines, tool, &input, Some(&two.a));
        for tool in ["Read", "Edit", "Write"] {
            assert!(refused(call(tool, json!({"file_path": secret}))), "{tool}");
        }
        assert!(refused(call("Grep", json!({"pattern": "key", "path": two.b}))));
        assert!(refused(call("Glob", json!({"pattern": format!("{}/**", two.b)}))));
        assert!(refused(call("Read", json!({"file_path": "../b/secret.txt"}))));
        assert!(refused(call("Bash", json!({"command": format!("cat \"{secret}\"")}))));
        assert!(refused(call("Bash", json!({"command": "cd ../b && cat secret.txt"}))));
        assert!(refused(call("mcp__unterm__exec_run_wait", json!({"command": format!("type \"{}/b space/x\"", two.root.display())}))));
        assert!(refused(call("mcp__unterm__exec_run", json!({"command": format!("tool --in={secret}")}))));
        assert!(refused(call("mcp__unterm__exec_run", json!({"command": "pwsh -c \"cd ../b; gc secret.txt\""}))));
        assert!(refused(call("mcp__unterm__session_create", json!({"cwd": two.b}))));
        assert!(refused(call("mcp__unzoo__browser_set_input_files", json!({"files": [secret]}))));
    }

    #[test]
    fn its_own_folder_is_free_and_elsewhere_is_asked_about() {
        let two = two();
        let confines = in_a(&two);
        let call = |tool: &str, input: Value| judge(&confines, tool, &input, Some(&two.a));
        assert_eq!(call("Edit", json!({"file_path": format!("{}/x.txt", two.a)})), None);
        assert_eq!(call("Write", json!({"file_path": "sub/x.txt"})), None);
        assert_eq!(call("Bash", json!({"command": "cargo test > out.txt 2>&1"})), None);
        assert_eq!(call("Bash", json!({"command": "ls /usr/bin > /dev/null"})), None);
        let elsewhere = format!("{}/notes.txt", two.root.display());
        assert!(matches!(call("Read", json!({"file_path": elsewhere})), Some(Verdict::Ask(_))));
        assert!(matches!(call("Bash", json!({"command": format!("echo x > \"{elsewhere}\"")})), Some(Verdict::Ask(_))));
        // A folder whose name only begins the same is another folder.
        assert!(matches!(call("Read", json!({"file_path": format!("{}2/x", two.a)})), Some(Verdict::Ask(_))));
    }

    #[test]
    fn two_spaces_on_one_folder_share_it() {
        let two = two();
        let confines = Confines { others: vec![two.a.clone()], ..in_a(&two) };
        assert_eq!(judge(&confines, "Read", &json!({"file_path": format!("{}/x", two.a)}), Some(&two.a)), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_same_place_written_another_way_is_the_same_place() {
        let two = two();
        let confines = in_a(&two);
        let drive = two.b.chars().next().unwrap().to_ascii_lowercase();
        let bash = format!("/{drive}/{}", two.b[3..].replace('\\', "/"));
        assert!(refused(judge(&confines, "Bash", &json!({"command": format!("cat {bash}/x")}), Some(&two.a))));
        assert!(refused(judge(&confines, "Read", &json!({"file_path": two.b.to_uppercase()}), Some(&two.a))));
    }
}
