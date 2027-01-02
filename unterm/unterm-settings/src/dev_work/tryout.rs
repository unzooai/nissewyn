//! "Open it and see": what was made, opened the way a person would, before
//! they decide whether they want it. A page is served from here; a program
//! is started in a terminal of its own, and the address it prints is what
//! gets opened. Nobody has to know what a development server is.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;

/// How it is opened.
#[derive(Debug, PartialEq)]
enum How {
    /// A page, by its path in the folder.
    Page(String),
    /// Run in the folder, after the first of the two if its parts are not there yet.
    Run { first: Option<&'static str>, command: String },
}

/// Where it is now: the copy it is made in, or the person's own folder once
/// it was taken there.
fn place(project: &Project, item: Option<&Item>) -> PathBuf {
    item.map(|i| Path::new(&i.worktree)).filter(|w| !w.as_os_str().is_empty() && w.is_dir()).map_or_else(|| PathBuf::from(&project.path), Path::to_path_buf)
}

/// `told`: what the plan the person agreed to says, a page or a command.
fn how(dir: &Path, told: &str) -> Option<How> {
    let page = |rel: &str| {
        let rel = rel.trim_start_matches("./").replace('\\', "/");
        let is = (rel.ends_with(".html") || rel.ends_with(".htm")) && inside(dir, &rel).is_some_and(|f| f.is_file());
        is.then_some(How::Page(rel))
    };
    let package: Value = std::fs::read_to_string(dir.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let needs = ["dependencies", "devDependencies"].iter().any(|k| package[*k].as_object().is_some_and(|d| !d.is_empty()));
    let run = |command: &str| How::Run {
        first: (needs && !dir.join("node_modules").is_dir()).then_some("npm install"),
        command: command.to_string(),
    };
    let told = told.trim();
    if !told.is_empty() {
        if let Some(page) = page(told) {
            return Some(page);
        }
        if !told.ends_with(".html") && !told.ends_with(".htm") {
            return Some(run(told));
        }
    }
    for (script, command) in [("start", "npm start"), ("dev", "npm run dev")] {
        if package["scripts"][script].is_string() {
            return Some(run(command));
        }
    }
    ["index.html", "public/index.html", "dist/index.html", "src/index.html"].iter().find_map(|f| page(f))
}

/// Open it, or say how far it has come: `{url}` when there is something to
/// look at, `{session, command}` while it starts.
pub(super) fn open(handler: &McpHandler, body: &Value) -> Result<Value> {
    let text = |k: &str| body.get(k).and_then(Value::as_str).unwrap_or("");
    if !text("session").is_empty() {
        return Ok(json!({"url": address(&screen(handler, text("session"))?), "session": text("session")}));
    }
    let book = read()?;
    let project = book.project(text("id"))?;
    let item = book.item(text("item")).ok().filter(|i| i.project == project.id);
    let made = item.or_else(|| book.items.iter().rev().find(|i| i.project == project.id && i.goal.as_ref().is_some_and(|g| g.fresh)));
    let dir = place(project, item);
    let told = made.and_then(|i| i.goal.as_ref()).map(|g| g.open.as_str()).filter(|t| !t.is_empty()).unwrap_or(&project.serve);
    match how(&dir, told) {
        None => bail!("nothing_to_open"),
        Some(How::Page(rel)) => Ok(json!({"url": format!("http://127.0.0.1:{}/{}", site(&project.id, &dir)?, in_address(&rel))})),
        Some(How::Run { first, command }) => {
            close(handler, &project.id);
            let made = console_tasks::terminal_create(handler, Some(&dir.display().to_string()), 120, 32)?;
            let session = match &made["session_id"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            running().started(&project.id, &session);
            for line in first.into_iter().chain([command.as_str()]) {
                console_tasks::terminal_input(handler, &session, &format!("{line}\r"))?;
            }
            Ok(json!({"url": null, "session": session, "command": command}))
        }
    }
}

fn running() -> std::sync::MutexGuard<'static, terminals::Terminals> {
    static OPEN: OnceLock<Mutex<terminals::Terminals>> = OnceLock::new();
    OPEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// What was started to look at it ends: its folder is about to go, or it is
/// started anew.
pub(super) fn close(handler: &McpHandler, project: &str) {
    running().close(handler, project);
}

/// Those that did not close when they were to.
pub(super) fn close_again(handler: &McpHandler) {
    running().try_again(handler);
}

fn screen(handler: &McpHandler, session: &str) -> Result<String> {
    Ok(console_tasks::terminal_screen(handler, session, None)?["text"].as_str().unwrap_or_default().to_string())
}

/// The address on this computer a program printed when it was up.
fn address(screen: &str) -> Option<String> {
    static COLOUR: OnceLock<regex::Regex> = OnceLock::new();
    static AT: OnceLock<regex::Regex> = OnceLock::new();
    let colour = COLOUR.get_or_init(|| regex::Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)").expect("a valid pattern"));
    let at = AT.get_or_init(|| regex::Regex::new(r"(https?)://(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\])(:\d{2,5})(/[A-Za-z0-9_\-./]*)?").expect("a valid pattern"));
    let plain = colour.replace_all(screen, "");
    let found = at.captures_iter(&plain).last()?;
    Some(format!("{}://localhost{}{}", &found[1], &found[2], found.get(3).map_or("/", |p| p.as_str())))
}

// ---- a page, served to this computer only ---------------------------------

/// Where pages are read: a folder, or a folder's project as it was at a commit.
#[derive(Clone)]
enum From {
    Folder(PathBuf),
    Commit(PathBuf, String),
}

impl From {
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        match self {
            From::Folder(dir) => inside(dir, rel).and_then(|f| std::fs::read(f).ok()),
            From::Commit(dir, commit) => {
                // The same rule as for a folder: nothing hidden, nothing outside.
                let plain = Path::new(rel).components().all(|c| matches!(c, Component::Normal(name) if !name.to_string_lossy().starts_with('.') && !name.to_string_lossy().contains(':')));
                plain.then(|| shown(dir, commit, rel)).flatten()
            }
        }
    }
}

/// A file as it was, byte for byte.
fn shown(dir: &Path, commit: &str, rel: &str) -> Option<Vec<u8>> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(["show", &format!("{commit}:{}", rel.replace('\\', "/"))]).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.output().ok().filter(|o| o.status.success()).map(|o| o.stdout)
}

/// A page before and after a piece of work, each at an address of its own.
/// Nothing is started for it, so only what is a page as it lies there.
pub(super) fn compare(id: &str) -> Result<Value> {
    let book = read()?;
    let item = book.item(id)?;
    let project = book.project(&item.project)?;
    let dir = place(project, Some(item));
    let told = item.goal.as_ref().map(|g| g.open.as_str()).filter(|t| !t.is_empty()).unwrap_or(&project.serve);
    let Some(How::Page(rel)) = how(&dir, told) else { bail!("nothing_to_open") };
    if item.base_commit.is_empty() {
        bail!("nothing_to_open");
    }
    let repo = PathBuf::from(&project.path);
    let was = From::Commit(repo.clone(), item.base_commit.clone());
    let is = if dir == repo { From::Commit(repo, item.head.clone()) } else { From::Folder(dir) };
    if is.read(&rel).is_none() {
        bail!("nothing_to_open");
    }
    let at = |key: &str, from: From| -> Result<String> { Ok(format!("http://127.0.0.1:{}/{}", site_of(&format!("{}-{key}", project.id), from)?, in_address(&rel))) };
    let before = if was.read(&rel).is_some() { Some(at("before", was)?) } else { None };
    Ok(json!({"before": before, "after": at("after", is)?}))
}

type Sites = Mutex<HashMap<String, (u16, Arc<Mutex<From>>)>>;

/// The port the project's pages are on. The same one every time where that
/// can be had: what a page keeps in the browser belongs to its address, and
/// would seem lost under another.
pub(super) fn site(project: &str, dir: &Path) -> Result<u16> {
    site_of(project, From::Folder(dir.to_path_buf()))
}

fn site_of(project: &str, from: From) -> Result<u16> {
    static OPEN: OnceLock<Sites> = OnceLock::new();
    let mut open = OPEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some((port, folder)) = open.get(project) {
        *folder.lock().unwrap_or_else(|e| e.into_inner()) = from;
        return Ok(*port);
    }
    let usual = 21_000 + (project.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into())) % 9_000) as u16;
    let listener = TcpListener::bind(("127.0.0.1", usual)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port();
    let folder = Arc::new(Mutex::new(from));
    open.insert(project.to_string(), (port, folder.clone()));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = folder.lock().unwrap_or_else(|e| e.into_inner()).clone();
            std::thread::spawn(move || {
                let _ = answer(stream, &dir, port);
            });
        }
    });
    Ok(port)
}

fn answer(mut stream: TcpStream, dir: &From, port: u16) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut head = Vec::new();
    let mut part = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match stream.read(&mut part)? {
            0 => break,
            n => head.extend_from_slice(&part[..n]),
        }
    }
    let (status, kind, body) = reply(&String::from_utf8_lossy(&head), dir, port);
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)
}

/// Only reads, only for this computer (a page elsewhere may point its own
/// name here, so the name asked for has to be ours), only what lies in the
/// folder, and nothing hidden: `.git` and `.env` are in there too.
fn reply(head: &str, dir: &From, port: u16) -> (&'static str, &'static str, Vec<u8>) {
    let no = |status: &'static str| (status, "text/plain; charset=utf-8", status.as_bytes().to_vec());
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, target) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
    let host = lines.find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("host")).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return no("403 Forbidden");
    }
    if method != "GET" {
        return no("405 Method Not Allowed");
    }
    let path = from_address(target.split(['?', '#']).next().unwrap_or_default());
    let mut rel = path.trim_start_matches('/').to_string();
    if rel.is_empty() || rel.ends_with('/') {
        rel.push_str("index.html");
    }
    match dir.read(&rel) {
        Some(body) => ("200 OK", kind_of(&rel), body),
        None => no("404 Not Found"),
    }
}

/// The file `rel` names, if it is one of the folder's own and not hidden.
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let plain = Path::new(rel).components().all(|c| matches!(c, Component::Normal(name) if !name.to_string_lossy().starts_with('.') && !name.to_string_lossy().contains(':')));
    if !plain {
        return None;
    }
    let (root, file) = (dir.canonicalize().ok()?, dir.join(rel).canonicalize().ok()?);
    file.starts_with(&root).then_some(file)
}

fn in_address(path: &str) -> String {
    path.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn from_address(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let coded = (bytes[i] == b'%').then(|| path.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(coded.unwrap_or(bytes[i]));
        i += if coded.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn kind_of(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_opened_as_the_plan_says_or_as_it_looks() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(how(dir, ""), None);
        std::fs::write(dir.join("index.html"), "<h1>hi").unwrap();
        std::fs::write(dir.join("other.html"), "<h1>hi").unwrap();
        assert_eq!(how(dir, ""), Some(How::Page("index.html".into())));
        assert_eq!(how(dir, "./other.html"), Some(How::Page("other.html".into())));
        assert_eq!(how(dir, "gone.html"), Some(How::Page("index.html".into())), "the plan may be out of date");
        assert_eq!(how(dir, "python app.py"), Some(How::Run { first: None, command: "python app.py".into() }));
        std::fs::write(dir.join("package.json"), r#"{"scripts": {"start": "node s.js"}, "dependencies": {"x": "1"}}"#).unwrap();
        assert_eq!(how(dir, ""), Some(How::Run { first: Some("npm install"), command: "npm start".into() }));
        std::fs::create_dir(dir.join("node_modules")).unwrap();
        assert_eq!(how(dir, ""), Some(How::Run { first: None, command: "npm start".into() }));
    }

    #[test]
    fn the_address_is_read_off_the_screen() {
        assert_eq!(address("> npm start\r\nstarting"), None);
        assert_eq!(address("see https://example.com/docs"), None);
        assert_eq!(address("  \x1b[32mLocal\x1b[0m:   http://localhost:\x1b[1m5173\x1b[22m/app/\r\n").as_deref(), Some("http://localhost:5173/app/"));
        assert_eq!(address("old http://127.0.0.1:3000 busy\nlistening on http://0.0.0.0:3001").as_deref(), Some("http://localhost:3001/"));
    }

    #[test]
    fn a_page_is_served_here_and_only_what_is_the_projects() {
        let top = tempfile::tempdir().unwrap();
        let dir = top.path().join("p");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        for (name, text) in [("p/index.html", "home"), ("p/a b.js", "js"), ("p/.env", "KEY"), ("p/.git/config", "url"), ("out.txt", "out")] {
            std::fs::write(top.path().join(name), text).unwrap();
        }
        let ask = |line: &str, host: &str| {
            let (status, kind, body) = reply(&format!("{line} HTTP/1.1\r\nHost: {host}\r\n\r\n"), &From::Folder(dir.clone()), 21_000);
            (status[..3].to_string(), kind, String::from_utf8(body).unwrap())
        };
        let here = "127.0.0.1:21000";
        assert_eq!(ask("GET /?x=1", here), ("200".into(), "text/html; charset=utf-8", "home".into()));
        assert_eq!(ask("GET /a%20b.js", "localhost:21000").2, "js");
        for hidden in ["/.env", "/.git/config", "/../out.txt", "/%2e%2e/out.txt", "/..%5Cout.txt", "/%2Eenv", "/x/../.env"] {
            assert_eq!(ask(&format!("GET {hidden}"), here).0, "404", "{hidden}");
        }
        assert_eq!(ask("GET /", "evil.example:21000").0, "403");
        assert_eq!(ask("POST /", here).0, "405");
    }

    #[test]
    fn it_keeps_its_address_when_it_moves_to_the_persons_folder() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(a.path().join("index.html"), "copy").unwrap();
        std::fs::write(b.path().join("index.html"), "taken").unwrap();
        let get = |port: u16| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let port = site("tryout-test", a.path()).unwrap();
        assert!(get(port).ends_with("copy"));
        assert_eq!(site("tryout-test", b.path()).unwrap(), port);
        assert!(get(port).ends_with("taken"));
    }
}
