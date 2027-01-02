//! From done to used by others. What was made is built in a copy of its own,
//! looked through, and put on the internet in the person's own Cloudflare
//! account, or made into something others can install. After that the page is
//! looked at now and then, and a new version replaces it.
//!
//! The first time something becomes public is always a press of the
//! person's, on the very build they were shown. Later versions go out by
//! themselves only where they turned that on. Nothing passes through us:
//! Cloudflare's own tool signs in and uploads, and keeps its sign-in itself.

use serde::{Deserialize, Serialize};

use super::*;

/// The exact one that was tried: what is downloaded and run does not change
/// under the person.
const TOOL: &str = "wrangler@4.177.0";
/// What it needs of Node.
const NODE: (u32, u32) = (22, 19);
const UPLOAD: Duration = Duration::from_secs(15 * 60);
const ANSWER: Duration = Duration::from_secs(4 * 60);
const SIGN_IN: Duration = Duration::from_secs(5 * 60);
/// Cloudflare's limits for one site.
const MOST_FILES: usize = 20_000;
const MOST_BYTES: u64 = 25 * 1024 * 1024;
/// How often an agent is sent to mend a build before the person is asked.
const MENDS: u32 = 2;
/// Where the project says how it is made ready for others.
const SHIP: &str = ".nissewyn/ship.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Put {
    pub commit: String,
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Online {
    /// (at rest) | building | work | putting | removing
    pub state: String,
    /// site | package | server; empty until it is known.
    pub kind: String,
    /// Why it cannot go online like this, for `server`.
    pub why: String,
    /// The work that makes it ready, while there is some.
    pub item: String,
    pub mends: u32,
    pub error: Option<Note>,
    /// Built, looked through and not public yet.
    pub next: Option<Put>,
    pub live: Option<Put>,
    /// What was public before, still kept here.
    pub before: Option<Put>,
    /// What it is called at Cloudflare.
    pub name: String,
    /// It was there before us: put out to, and never taken down from here.
    pub adopted: bool,
    /// The person's own server it goes to, instead of Cloudflare.
    pub server: String,
    pub account: String,
    pub url: String,
    /// New versions go out by themselves.
    pub auto: bool,
    /// Turned back from: not put out again by itself.
    pub passed_over: String,
    /// The newest commit of the person's own branch.
    pub newest: String,
    pub up: Option<bool>,
    pub misses: u32,
    pub looked_at: String,
    /// Where the package was put.
    pub folder: String,
}

fn file(id: &str) -> Result<PathBuf> {
    Ok(state("dev/projects")?.join(format!("{id}.online.json")))
}

pub(super) fn load(id: &str) -> Option<Online> {
    serde_json::from_str(&std::fs::read_to_string(file(id).ok()?).ok()?).ok()
}

fn update<T>(id: &str, f: impl FnOnce(&mut Online) -> T) -> Result<T> {
    let _guard = lock();
    let mut kept = load(id).unwrap_or_default();
    let out = f(&mut kept);
    let path = file(id)?;
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(&kept)?)?;
    std::fs::rename(temp, path)?;
    Ok(out)
}

fn place(id: &str, what: &str) -> Result<PathBuf> {
    Ok(state("dev/online")?.join(id).join(what))
}

/// The project is taken off the list. What is public stays public.
pub(super) fn forget(id: &str) {
    if let Ok(dir) = state("dev/online") {
        let _ = std::fs::remove_dir_all(dir.join(id));
    }
}

// ---- what it is and how it is built ------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Ship {
    kind: String,
    build: String,
    out: String,
    why: String,
    deploy: Option<Deploy>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Deploy {
    /// cloudflare-pages | server
    provider: String,
    /// Optional custom domain (e.g. `solomd.app`).
    domain: String,
    /// Whether future builds may deploy without another manual click.
    auto: bool,
    cloudflare: Option<CloudflareDeploy>,
    server: Option<ServerDeploy>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct CloudflareDeploy {
    /// Cloudflare Pages project name (e.g. `solomd-web`).
    project: String,
    /// Relative path to `wrangler.toml` / `wrangler.jsonc`.
    wrangler_config: String,
    /// Keep `functions/` / D1 / KV bindings via `wrangler pages deploy`.
    include_functions: bool,
    /// Explicitly allow deploying to an existing Pages project.
    allow_existing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct ServerDeploy {
    /// SSH target (`user@host`).
    ssh: String,
    /// Absolute remote target directory (e.g. `/var/www/solomd.app`).
    remote_dir: String,
    /// Optional reload command run after sync.
    post_cmd: String,
    /// Optional URL probed after deploy.
    health_url: String,
}

fn plain_rel_path(path: &str) -> bool {
    path == "."
        || (!path.is_empty()
            && !path.starts_with(['/', '\\', '-'])
            && !path.contains(':')
            && !path.split(['/', '\\']).any(|p| p.is_empty() || p == ".." || p == "."))
}

/// What is in it and not in the site is deleted there: it has to be a folder
/// for this site alone, never one that holds more.
fn folder_of_its_own(dir: &str) -> bool {
    let parts: Vec<&str> = dir.trim_end_matches('/').split('/').skip(1).collect();
    let plain = dir.starts_with('/') && parts.iter().all(|p| !p.is_empty() && !p.starts_with(['.', '-']) && p.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
    let least = match parts.first().copied().unwrap_or_default() {
        "srv" | "opt" | "data" | "www" => 2,
        "var" | "home" | "usr" | "mnt" | "Users" => 3,
        _ => return false,
    };
    let shared = ["/var/lib", "/var/log", "/var/spool", "/var/cache", "/usr/lib", "/usr/bin", "/usr/sbin", "/usr/share", "/usr/local/bin", "/usr/local/lib", "/usr/local/etc"];
    plain && parts.len() >= least && !shared.iter().any(|s| dir == *s || dir.starts_with(&format!("{s}/")))
}

fn domain_ok(domain: &str) -> bool {
    !domain.is_empty()
        && !domain.contains(['/', ':', '?', '#', ' '])
        && domain.contains('.')
        && domain.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn validate_ship(s: &Ship) -> Result<()> {
    let raw = serde_json::json!({
        "kind": s.kind,
        "build": s.build,
        "out": s.out,
        "why": s.why,
        "domain": s.deploy.as_ref().map(|d| d.domain.as_str()).unwrap_or(""),
        "project": s.deploy.as_ref().and_then(|d| d.cloudflare.as_ref()).map(|c| c.project.as_str()).unwrap_or(""),
        "ssh": s.deploy.as_ref().and_then(|d| d.server.as_ref()).map(|v| v.ssh.as_str()).unwrap_or(""),
        "post_cmd": s.deploy.as_ref().and_then(|d| d.server.as_ref()).map(|v| v.post_cmd.as_str()).unwrap_or(""),
    })
    .to_string();
    if raw.split(['"', ' ']).any(super::guard::looks_like_key) {
        bail!("{SHIP}: contains something that looks like a key; keep secrets outside {SHIP}");
    }
    let Some(deploy) = &s.deploy else {
        return Ok(());
    };
    if !deploy.domain.is_empty() && !domain_ok(&deploy.domain) {
        bail!("{SHIP}: invalid domain: {}", deploy.domain);
    }
    match deploy.provider.as_str() {
        "" => Ok(()),
        "cloudflare-pages" => {
            if let Some(cf) = &deploy.cloudflare {
                if !cf.project.is_empty() && !name_ok(&cf.project) {
                    bail!("{SHIP}: invalid Cloudflare Pages project name: {}", cf.project);
                }
                if !cf.wrangler_config.is_empty() && !plain_rel_path(&cf.wrangler_config) {
                    bail!("{SHIP}: invalid wrangler_config path: {}", cf.wrangler_config);
                }
            }
            Ok(())
        }
        "server" => {
            let srv = deploy.server.as_ref().with_context(|| format!("{SHIP}: server config is required when provider is 'server'"))?;
            if !verify::address_ok(&srv.ssh) {
                bail!("{SHIP}: invalid SSH target: {}", srv.ssh);
            }
            if !folder_of_its_own(&srv.remote_dir) {
                bail!("{SHIP}: invalid remote_dir: {}", srv.remote_dir);
            }
            if !srv.health_url.is_empty() && !srv.health_url.starts_with("https://") && !srv.health_url.starts_with("http://") {
                bail!("{SHIP}: health_url must start with http:// or https://");
            }
            Ok(())
        }
        other => bail!("{SHIP}: unsupported deploy provider: {other}"),
    }
}

#[allow(dead_code)]
fn live_url_of(s: &Ship, fallback: &str) -> String {
    if let Some(deploy) = &s.deploy {
        if let Some(srv) = &deploy.server {
            if !srv.health_url.is_empty() {
                return srv.health_url.clone();
            }
        }
        if !deploy.domain.is_empty() {
            return format!("https://{}/", deploy.domain.trim_end_matches('/'));
        }
    }
    fallback.to_string()
}

fn tracked(dir: &Path) -> Vec<String> {
    git(dir, &["ls-files", "-z"]).unwrap_or_default().split('\0').filter(|f| !f.is_empty()).map(str::to_string).collect()
}

/// How to make it ready, as the project says or as it looks; None when that
/// has to be worked out first.
fn ship(dir: &Path, open: &str) -> Result<Option<Ship>> {
    if let Ok(text) = std::fs::read_to_string(dir.join(SHIP)) {
        let s: Ship = serde_json::from_str(&text).with_context(|| SHIP.to_string())?;
        let plain = s.out == "." || !s.out.is_empty() && !s.out.starts_with(['/', '\\', '-']) && !s.out.contains(':') && !s.out.split(['/', '\\']).any(|p| p.is_empty() || p.starts_with('.'));
        validate_ship(&s)?;
        match s.kind.as_str() {
            "server" => return Ok(Some(s)),
            "site" | "package" if plain => return Ok(Some(s)),
            _ => bail!("{SHIP}: kind or out is not usable"),
        }
    }
    let folder_of = |page: &str| {
        let page = page.trim_start_matches("./").replace('\\', "/");
        let folder = page.rsplit_once('/').map_or(".", |(f, _)| f).to_string();
        // Its first page has to be what people get at the address itself.
        (page.rsplit('/').next() == Some("index.html") && dir.join(&page).is_file()).then_some(folder)
    };
    let package: Value = std::fs::read_to_string(dir.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    // Something that is started, or built, may ask for files under other
    // paths than they lie in: that is for somebody to look at.
    let runs = ["start", "dev", "build"].iter().any(|s| package["scripts"][s].is_string());
    let page = if open.is_empty() && !runs { "index.html" } else { open };
    Ok(folder_of(page).filter(|_| !runs).map(|out| Ship { kind: "site".into(), out, ..Ship::default() }))
}

/// What a site never needs, or must not have: nothing that runs at
/// Cloudflare's end, nothing hidden, no parts to build with.
fn left_out(rel: &str, whole_project: bool) -> bool {
    let low = rel.to_ascii_lowercase();
    let parts: Vec<&str> = low.split('/').collect();
    let hidden = parts.iter().any(|p| p.starts_with('.') && *p != ".well-known") || parts.contains(&"node_modules");
    let runs = parts[0].starts_with("_worker.js") || parts[0] == "functions";
    let only_ours = whole_project
        && (parts.len() > 1 && matches!(parts[0], "test" | "tests" | "docs" | "scripts" | "tools")
            || low.ends_with(".md")
            || matches!(low.as_str(), "package.json" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "tsconfig.json" | "license"));
    hidden || runs || only_ours
}

/// The files below `dir`, by their names from there. Links are not followed:
/// they may lead anywhere on this computer.
fn files_in(dir: &Path) -> Result<Vec<String>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                if entry.file_name() != "node_modules" && entry.file_name() != ".git" {
                    walk(root, &path, out)?;
                }
            } else if kind.is_file() {
                out.push(path.strip_prefix(root)?.to_string_lossy().replace('\\', "/"));
            }
            if out.len() > MOST_FILES * 2 {
                bail!("note:online_too_big:{}", out.len());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// Files a page names that are not there. Only plain names of its own.
fn missing(dir: &Path, page: &str, html: &str) -> Vec<String> {
    static NAMED: OnceLock<regex::Regex> = OnceLock::new();
    let named = NAMED.get_or_init(|| regex::Regex::new(r#"(?is)<(?:script|link|img)\b[^>]*?\s(?:src|href)\s*=\s*["']([^"']+)["']"#).expect("a valid pattern"));
    let folder = page.rsplit_once('/').map_or("", |(f, _)| f);
    let mut out: Vec<String> = Vec::new();
    for found in named.captures_iter(html) {
        let name = found[1].split(['?', '#']).next().unwrap_or_default().trim();
        if name.is_empty() || name.contains(':') || name.starts_with("//") || name.contains('{') || name.ends_with('/') {
            continue;
        }
        let below = match name.strip_prefix('/') {
            Some(rest) => dir.join(rest),
            None => dir.join(folder).join(name),
        };
        let there = below.is_file() || below.is_dir() || PathBuf::from(format!("{}.html", below.display())).is_file() || name.contains('%');
        if !there && !out.iter().any(|o| o == name) {
            out.push(name.to_string());
        }
    }
    out
}

fn copy(from: &Path, to: &Path, files: &[String]) -> Result<()> {
    for f in files {
        let target = to.join(f);
        std::fs::create_dir_all(target.parent().context("no folder")?)?;
        std::fs::copy(from.join(f), target).with_context(|| f.clone())?;
    }
    Ok(())
}

/// Things that look like keys, in what everybody will be able to read.
fn keys_in(dir: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|f| {
            guard::secret_file(f)
                || std::fs::read(dir.join(f)).is_ok_and(|b| !b.iter().take(4_096).any(|c| *c == 0) && String::from_utf8_lossy(&b).lines().any(|l| guard::looks_like_key(&format!("+{l}"))))
        })
        .take(5)
        .cloned()
        .collect()
}

/// A copy of one commit, gone when this is.
struct Copy {
    repo: PathBuf,
    dir: PathBuf,
}

impl Copy {
    fn of(project: &Project, commit: &str) -> Result<Self> {
        let copy = Self { repo: PathBuf::from(&project.path), dir: place(&project.id, "src")? };
        copy.clear();
        std::fs::create_dir_all(copy.dir.parent().context("no folder")?)?;
        let _guard = worktree_lock();
        git_limited(Some(&copy.repo), &["worktree", "add", "--detach", &copy.dir.display().to_string(), commit], GIT_NETWORK)?;
        Ok(copy)
    }
    fn clear(&self) {
        let _guard = worktree_lock();
        let _ = git(&self.repo, &["worktree", "remove", "--force", &self.dir.display().to_string()]);
        if self.dir.exists() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
        let _ = git(&self.repo, &["worktree", "prune"]);
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        self.clear();
    }
}

enum Made {
    Site(String),
    Package(String, PathBuf),
    Server(String),
    /// Nobody said yet how: an agent finds out.
    Unknown,
}

fn opens_with(book: &Book, project: &Project) -> String {
    book.items.iter().rev().filter(|i| i.project == project.id).find_map(|i| i.goal.as_ref().filter(|g| g.fresh && !g.open.is_empty())).map(|g| g.open.clone()).unwrap_or_default()
}

fn make(project: &Project, open: &str, anyway: bool) -> Result<Made> {
    let commit = newest_base(project)?;
    let copy = Copy::of(project, &commit)?;
    let dir = copy.dir.as_path();
    let ship = match ship(dir, open) {
        Ok(Some(ship)) => ship,
        Ok(None) => return Ok(Made::Unknown),
        Err(e) => bail!("note:online_build:{e:#}"),
    };
    if ship.kind == "server" {
        return Ok(Made::Server(clip(&ship.why, 400)));
    }
    let package: Value = std::fs::read_to_string(dir.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let needs = ["dependencies", "devDependencies"].iter().any(|k| package[*k].as_object().is_some_and(|d| !d.is_empty()));
    let run = |code: &str, words: &str| -> Result<()> {
        let (ok, said) = check::run_in(project, dir, words)?;
        if !ok {
            bail!("note:{code}:{}", tail(&format!("{words}\n{said}"), 3_000));
        }
        Ok(())
    };
    if needs {
        let install = if dir.join("pnpm-lock.yaml").is_file() {
            "pnpm install --frozen-lockfile"
        } else if dir.join("yarn.lock").is_file() {
            "yarn install --frozen-lockfile"
        } else if dir.join("package-lock.json").is_file() {
            "npm ci"
        } else {
            "npm install"
        };
        run("online_build", install)?;
    }
    if !project.test.trim().is_empty() {
        run("online_test", &project.test)?;
    }
    if !ship.build.trim().is_empty() {
        run("online_build", &ship.build)?;
    }
    let out = dir.join(&ship.out);
    if ship.kind == "package" {
        return Ok(Made::Package(commit.clone(), keep_package(project, &out, &commit)?));
    }
    if !out.is_dir() {
        bail!("note:online_build:{} is not there after the build", ship.out);
    }
    // The folder itself, with nothing built: only what git knows of.
    let whole_project = ship.out == "." || ship.build.trim().is_empty();
    let all = if whole_project { tracked(&out).into_iter().filter(|f| std::fs::symlink_metadata(out.join(f)).is_ok_and(|m| m.is_file())).collect() } else { files_in(&out)? };
    let files: Vec<String> = all.into_iter().filter(|f| !left_out(f, whole_project)).collect();
    if !files.iter().any(|f| f == "index.html") {
        bail!("note:online_missing:index.html");
    }
    if let Some(large) = files.iter().find(|f| std::fs::metadata(out.join(f)).is_ok_and(|m| m.len() > MOST_BYTES)) {
        bail!("note:online_too_big:{large}");
    }
    if files.len() > MOST_FILES {
        bail!("note:online_too_big:{}", files.len());
    }
    let keys = keys_in(&out, &files);
    if !keys.is_empty() && !anyway {
        bail!("note:online_secret:{}", keys.join(", "));
    }
    let next = place(&project.id, "next")?;
    if next.exists() {
        std::fs::remove_dir_all(&next)?;
    }
    std::fs::create_dir_all(&next)?;
    copy_and_check(&out, &next, &files)?;
    Ok(Made::Site(commit))
}

fn copy_and_check(out: &Path, next: &Path, files: &[String]) -> Result<()> {
    copy(out, next, files)?;
    let mut lacks = Vec::new();
    for page in files.iter().filter(|f| f.ends_with(".html")).take(200) {
        lacks.extend(missing(next, page, &std::fs::read_to_string(next.join(page)).unwrap_or_default()));
    }
    if !lacks.is_empty() {
        lacks.truncate(8);
        bail!("note:online_missing:{}", lacks.join(", "));
    }
    Ok(())
}

/// What others install goes where the person finds it.
fn keep_package(project: &Project, out: &Path, commit: &str) -> Result<PathBuf> {
    let files = match std::fs::symlink_metadata(out) {
        Ok(m) if m.is_file() => vec![],
        Ok(m) if m.is_dir() => files_in(out)?,
        _ => bail!("note:online_build:{} is not there after the build", out.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
    };
    let name = Path::new(&project.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| project.id.clone());
    let home = console_tasks::work_root().context("there is no folder to put it in")?.join("packages");
    let to = home.join(format!("{name}-{}", commit.get(..7).unwrap_or(commit)));
    std::fs::create_dir_all(&to)?;
    if files.is_empty() && out.is_file() {
        std::fs::copy(out, to.join(out.file_name().context("no name")?))?;
    } else if files.is_empty() {
        bail!("note:online_build:nothing was made");
    } else {
        copy(out, &to, &files)?;
    }
    Ok(to)
}

// ---- Cloudflare's own tool ---------------------------------------------------

/// Where Node is, also when it was installed after this service had started.
fn node_dir() -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if cfg!(windows) {
        dirs.extend(std::env::var_os("ProgramFiles").map(|r| PathBuf::from(r).join("nodejs")));
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    dirs.into_iter().find(|d| d.join(name).is_file())
}

fn new_enough(version: &str) -> bool {
    let mut parts = version.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= NODE
}

/// The words are ours or were checked to be plain: they go through a shell,
/// which is how `npx` is started on Windows.
fn tool(words: &str, account: &str) -> Result<Command> {
    let dir = node_dir().ok_or_else(|| anyhow!("note:online_node:"))?;
    let mut ask = Command::new(dir.join(if cfg!(windows) { "node.exe" } else { "node" }));
    ask.arg("--version");
    let version = exec(ask, Duration::from_secs(30))?.out;
    if !new_enough(&version) {
        bail!("note:online_node:{}", version.trim());
    }
    let mut command = shell(&format!("npx --yes {TOOL} {words}"));
    let path = std::env::join_paths(std::iter::once(dir).chain(std::env::var_os("PATH").iter().flat_map(std::env::split_paths)))?;
    // An empty folder of ours: it reads settings from where it is started.
    let here = state("dev/online")?;
    std::fs::create_dir_all(&here)?;
    command
        .current_dir(here)
        .env("PATH", path)
        .env("NO_COLOR", "1")
        .env("FORCE_COLOR", "0")
        .env("WRANGLER_SEND_METRICS", "false")
        .env("WRANGLER_HIDE_BANNER", "true");
    // The account the person signed in to, not a key left in the environment.
    for name in ["CLOUDFLARE_API_TOKEN", "CLOUDFLARE_API_KEY", "CLOUDFLARE_EMAIL", "CF_API_TOKEN", "CLOUDFLARE_ACCOUNT_ID"] {
        command.env_remove(name);
    }
    if !account.is_empty() {
        command.env("CLOUDFLARE_ACCOUNT_ID", account);
    }
    for name in worker::dead_proxies() {
        command.env_remove(name);
    }
    Ok(command)
}

/// What it says, without the decoration around it.
fn told(ran: &Ran) -> String {
    let all = format!("{}\n{}", ran.out, ran.err);
    let wrong: Vec<&str> = all.lines().map(str::trim).filter(|l| l.contains("ERROR") || l.contains("error")).collect();
    let words = if wrong.is_empty() { tail(all.trim(), 600) } else { wrong.join("\n") };
    clip(&words.replace(['✘', '─'], " "), 600).trim().to_string()
}

fn ask(words: &str, account: &str, limit: Duration) -> Result<String> {
    let ran = exec(tool(words, account)?, limit)?;
    if ran.timed_out {
        bail!("note:online_hosting:timeout");
    }
    if !ran.ok {
        let why = told(&ran);
        let low = why.to_lowercase();
        if low.contains("not authenticated") || low.contains("not logged in") || low.contains("wrangler login") || low.contains("authentication error") {
            bail!("note:online_sign_in:");
        }
        bail!("note:online_hosting:{why}");
    }
    Ok(ran.out)
}

/// The JSON in an answer that may have other lines before it.
fn json_in(text: &str) -> Option<Value> {
    text.char_indices().filter(|(_, c)| matches!(c, '[' | '{')).find_map(|(at, _)| serde_json::from_str(text[at..].trim()).ok())
}

fn plain_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// A name in an address, as Cloudflare takes it.
fn name_ok(name: &str) -> bool {
    (1..=58).contains(&name.len()) && !name.starts_with('-') && !name.ends_with('-') && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The accounts the person can put it in, by id and name. Whose address it
/// is, which the tool says too, is not kept.
fn accounts() -> Result<Vec<(String, String)>> {
    let ran = exec(tool("whoami --json", "")?, ANSWER)?;
    let said = json_in(&ran.out).unwrap_or(Value::Null);
    if said["loggedIn"] != true {
        if ran.timed_out || said.is_null() && !told(&ran).to_lowercase().contains("not ") {
            bail!("note:online_hosting:{}", told(&ran));
        }
        bail!("note:online_sign_in:");
    }
    Ok(said["accounts"].as_array().into_iter().flatten().map(|a| (text_of(a, "id"), text_of(a, "name"))).filter(|(id, _)| plain_id(id)).collect())
}

type SigningIn = Mutex<Option<(Instant, String)>>;

fn signing() -> &'static SigningIn {
    static AT: SigningIn = Mutex::new(None);
    &AT
}

/// Begins a sign-in: gives the page to open. Only what is needed is asked
/// for: who it is, and their pages.
fn sign_in() -> Result<String> {
    if let Some((at, url)) = signing().lock().unwrap_or_else(|e| e.into_inner()).clone() {
        if at.elapsed() < SIGN_IN && is_busy("online:sign-in") {
            return Ok(url);
        }
    }
    let mut command = tool("login --browser=false --scopes account:read user:read pages:write", "")?;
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
    // Through a pipe: what it says is good for signing in.
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let said = child.stdout.take().context("no output")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(said).lines().map_while(std::result::Result::ok) {
            if let Some(at) = line.find("https://dash.cloudflare.com/") {
                let _ = tx.send(line[at..].split_whitespace().next().unwrap_or_default().to_string());
            }
        }
    });
    // The tool itself may have to be downloaded first.
    let page = rx.recv_timeout(Duration::from_secs(150));
    let Ok(url) = page else {
        kill_tree(child.id());
        let _ = child.kill();
        let _ = child.wait();
        bail!("note:online_hosting:the sign-in did not begin");
    };
    let started = Instant::now();
    *signing().lock().unwrap_or_else(|e| e.into_inner()) = Some((started, url.clone()));
    in_background("online:sign-in".into(), move || {
        while started.elapsed() < SIGN_IN {
            if matches!(child.try_wait(), Ok(Some(_)) | Err(_)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        kill_tree(child.id());
        let _ = child.kill();
        let _ = child.wait();
    });
    Ok(url)
}

/// Every site in the account, with its address.
fn sites(account: &str) -> Result<Vec<(String, String)>> {
    let said = json_in(&ask("pages project list --json", account, ANSWER)?).context("note:online_hosting:no list of sites")?;
    Ok(said
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let domains = text_of(p, "Project Domains");
            let own = domains.split(',').map(str::trim).find(|d| d.ends_with(".pages.dev")).unwrap_or_default().to_string();
            (text_of(p, "Project Name"), own)
        })
        .collect())
}

/// Its place at Cloudflare, made the first time. A site that is there under
/// that name already is somebody's: it is never written over unless the
/// project's `.nissewyn/ship.json` explicitly sets `allow_existing: true`.
#[allow(dead_code)]
fn ensure_site(id: &str, wanted: &str) -> Result<Online> {
    ensure_site_for(id, wanted, None)
}

fn ensure_site_for(id: &str, wanted: &str, cfg: Option<&Ship>) -> Result<Online> {
    let kept = load(id).unwrap_or_default();
    let there = sites(&kept.account)?;
    let cf = cfg.and_then(|s| s.deploy.as_ref()).and_then(|d| d.cloudflare.as_ref());
    let allow_existing = cf.is_some_and(|c| c.allow_existing);
    if !kept.name.is_empty() {
        if !there.iter().any(|(n, _)| *n == kept.name) {
            bail!("note:online_gone:{}", kept.name);
        }
        return Ok(kept);
    }
    if !name_ok(wanted) {
        bail!("note:online_name:{wanted}");
    }
    if let Some((_, existing_addr)) = there.iter().find(|(n, _)| n == wanted) {
        if !allow_existing {
            bail!("note:online_name_taken:{wanted}");
        }
        let fallback = if !existing_addr.is_empty() { format!("https://{existing_addr}/") } else { format!("https://{wanted}.pages.dev/") };
        let url = cfg.map_or_else(|| fallback.clone(), |s| live_url_of(s, &fallback));
        return update(id, |o| {
            o.adopted = true;
            o.name = wanted.to_string();
            o.url = url;
            o.clone()
        });
    }
    ask(&format!("pages project create {wanted} --production-branch main"), &kept.account, ANSWER)?;
    // Written down before anything else can fail: it is ours now.
    update(id, |o| o.name = wanted.to_string())?;
    let address = sites(&kept.account)?.into_iter().find(|(n, _)| n == wanted).map(|(_, a)| a).filter(|a| !a.is_empty()).unwrap_or_else(|| format!("{wanted}.pages.dev"));
    let fallback = format!("https://{address}/");
    let url = cfg.map_or_else(|| fallback.clone(), |s| live_url_of(s, &fallback));
    update(id, |o| {
        o.url = url;
        o.clone()
    })
}

fn upload(o: &Online, id: &str, what: &str, commit: &str) -> Result<()> {
    if !name_ok(&o.name) || !commit.chars().all(|c| c.is_ascii_hexdigit()) || !plain_id(id) {
        bail!("note:online_name:{}", o.name);
    }
    ask(&format!("pages deploy {id}/{what} --project-name {} --branch main --commit-hash {commit} --commit-message update --commit-dirty=true", o.name), &o.account, UPLOAD).map(|_| ())
}

fn upload_with_ship(o: &Online, id: &str, what: &str, commit: &str, cfg: Option<&Ship>, project_dir: &Path) -> Result<()> {
    let cf = cfg
        .and_then(|s| s.deploy.as_ref())
        .filter(|d| d.provider == "cloudflare-pages")
        .and_then(|d| d.cloudflare.as_ref());
    if let Some(cf) = cf {
        if cf.include_functions && !cf.wrangler_config.is_empty() {
            if !name_ok(&o.name) || !commit.chars().all(|c| c.is_ascii_hexdigit()) || !plain_id(id) {
                bail!("note:online_name:{}", o.name);
            }
            let cfg_path = project_dir.join(&cf.wrangler_config);
            let workdir = cfg_path.parent().filter(|p| p.is_dir()).unwrap_or(project_dir);
            // What was built and looked through, not what lies in their folder.
            let out_abs = place(id, what)?;
            let mut command = tool(
                &format!(
                    "pages deploy \"{}\" --project-name {} --branch main --commit-hash {commit} --commit-message update --commit-dirty=true",
                    out_abs.display(),
                    o.name
                ),
                &o.account,
            )?;
            command.current_dir(workdir);
            let ran = exec(command, UPLOAD)?;
            if !ran.ok {
                bail!("note:online_hosting:{}", told(&ran));
            }
            return Ok(());
        }
    }
    upload(o, id, what, commit)
}

fn server_of(cfg: &Ship) -> String {
    cfg.deploy.as_ref().and_then(|d| d.server.as_ref()).map(|s| [format!("{}:{}", s.ssh, s.remote_dir), s.post_cmd.trim().to_string()].join(" ").trim().to_string()).unwrap_or_default()
}

/// What the project said at a commit about how it goes out.
fn ship_at(dir: &Path, commit: &str) -> Result<Option<Ship>> {
    let Ok(text) = git(dir, &["show", &format!("{commit}:{SHIP}")]) else { return Ok(None) };
    let s: Ship = serde_json::from_str(&text).with_context(|| SHIP.to_string())?;
    validate_ship(&s)?;
    Ok(Some(s))
}

/// What the server does with what it is sent. All of it has to have arrived
/// before anything there is touched. `dir` has passed [`folder_of_its_own`].
fn unpack_there(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    format!(
        "set -e; d='{dir}'; t=$(mktemp -d); trap 'rm -rf \"$t\"' EXIT; tar -xzf - -C \"$t\"; test -n \"$(ls -A \"$t\")\"; \
chmod -R u=rwX,go=rX \"$t\"; mkdir -p \"$d\"; \
if command -v rsync >/dev/null 2>&1; then rsync -a --delete \"$t\"/ \"$d\"/; \
else find \"$d\" -mindepth 1 -delete; cp -R \"$t\"/. \"$d\"/; fi"
    )
}

fn deploy_server(built_dir: &Path, cfg: &Ship) -> Result<String> {
    validate_ship(cfg)?;
    let srv = cfg
        .deploy
        .as_ref()
        .and_then(|d| d.server.as_ref())
        .context("note:online_hosting:missing server config")?;
    let ssh = std::env::var("UNTERM_SSH").unwrap_or_else(|_| "ssh".into());
    let packed = state("dev/tmp")?.join(format!("{}.tgz", short_id()));
    std::fs::create_dir_all(packed.parent().context("no folder")?)?;
    // Windows has one of its own; another on the way may take `C:` for the
    // name of a computer.
    let tar = std::env::var_os("SystemRoot").filter(|_| cfg!(windows)).map_or_else(|| PathBuf::from("tar"), |r| PathBuf::from(r).join("System32/tar.exe"));
    let mut pack = Command::new(tar);
    pack.arg("-czf").arg(&packed).arg("-C").arg(built_dir).arg(".");
    let sent = exec(pack, UPLOAD).and_then(|ran| {
        if !ran.ok {
            bail!("note:online_hosting:{}", told(&ran));
        }
        let mut ssh = Command::new(&ssh);
        ssh.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=15", "-T", &srv.ssh, &unpack_there(&srv.remote_dir)]);
        exec_from(ssh, Some(std::fs::File::open(&packed)?), UPLOAD)
    });
    let _ = std::fs::remove_file(&packed);
    let ran = sent?;
    if !ran.ok {
        bail!("note:online_hosting:{}", told(&ran));
    }
    if !srv.post_cmd.trim().is_empty() {
        let mut ssh = Command::new(&ssh);
        ssh.args(["-o", "BatchMode=yes", "-T", &srv.ssh, srv.post_cmd.trim()]);
        let ran = exec(ssh, ANSWER)?;
        if !ran.ok {
            bail!("note:online_hosting:{}", told(&ran));
        }
    }
    Ok(live_url_of(cfg, ""))
}

fn swap(id: &str, from: &str, to: &str) -> Result<()> {
    let (from, to) = (place(id, from)?, place(id, to)?);
    if to.exists() {
        std::fs::remove_dir_all(&to)?;
    }
    if from.exists() {
        std::fs::rename(from, to)?;
    }
    Ok(())
}

// ---- is it there? -------------------------------------------------------------

/// What the address answers: Some(its first page) when it opens.
fn opened(url: &str) -> Option<String> {
    growth::fetch(url, 2_000_000).ok()
}

/// Whether this computer reaches the internet at all: otherwise a page that
/// does not open says nothing about the page.
fn connected() -> bool {
    ["https://www.cloudflare.com/", "https://github.com/"].iter().any(|u| opened(u).is_some())
}

/// Waits until the version just put out is what the address gives.
fn arrived(id: &str, url: &str, wait: Duration) -> bool {
    // Tests have no address to wait for.
    let wait = if cfg!(test) { Duration::ZERO } else { wait };
    let mine = place(id, "live").ok().and_then(|d| std::fs::read_to_string(d.join("index.html")).ok()).unwrap_or_default();
    let started = Instant::now();
    let mut opens = false;
    while started.elapsed() < wait {
        match opened(url) {
            Some(page) if page.trim() == mine.trim() => return true,
            Some(_) => opens = true,
            None => opens = false,
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    opens
}

// ---- the work ------------------------------------------------------------------

fn as_note(e: &anyhow::Error) -> Note {
    let said = format!("{e:#}");
    match said.find("note:").and_then(|at| said[at + 5..].split_once(':')) {
        Some((code, detail)) => note(code, detail),
        None => note("online_other", clip(&said, 600)),
    }
}

fn failed(id: &str, e: &anyhow::Error) {
    let why = as_note(e);
    let _ = update(id, |o| {
        o.state.clear();
        o.error = Some(why);
    });
}

/// What happens with a new build when something is public already.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    /// It waits to be looked at.
    Wait,
    /// Out with it: they pressed for that.
    Pressed,
    /// Out with it if new versions still go out by themselves by then.
    ByItself,
}

fn build_now(id: &str, anyway: bool, then: Then) -> bool {
    let id = id.to_string();
    in_background(format!("online:{id}"), move || {
        let _ = update(&id, |o| {
            o.state = "building".into();
            o.error = None;
        });
        if let Err(e) = build(&id, anyway, then) {
            failed(&id, &e);
        }
    })
}

fn build(id: &str, anyway: bool, then: Then) -> Result<()> {
    let book = read()?;
    let project = book.project(id)?.clone();
    let open = opens_with(&book, &project);
    match make(&project, &open, anyway) {
        Ok(Made::Site(commit)) => {
            let ready = update(id, |o| {
                (o.kind, o.mends, o.item, o.error) = ("site".into(), 0, String::new(), None);
                o.state.clear();
                o.newest = commit.clone();
                o.next = Some(Put { commit, at: now() });
                o.live.is_some() && (then == Then::Pressed || then == Then::ByItself && o.auto)
            })?;
            if ready { put_out(id, "") } else { Ok(()) }
        }
        Ok(Made::Package(commit, folder)) => update(id, |o| {
            (o.kind, o.mends, o.item, o.error) = ("package".into(), 0, String::new(), None);
            o.state.clear();
            o.newest = commit.clone();
            o.folder = folder.display().to_string();
            o.next = Some(Put { commit, at: now() });
        }),
        Ok(Made::Server(why)) => update(id, |o| {
            (o.kind, o.why, o.item, o.error) = ("server".into(), why, String::new(), None);
            o.state.clear();
        }),
        Ok(Made::Unknown) => send_agent(&project, &open, ""),
        Err(e) => {
            let why = as_note(&e);
            let agents = matches!(why.code.as_str(), "online_build" | "online_test" | "online_missing");
            if agents && load(id).is_some_and(|o| o.mends < MENDS) {
                return send_agent(&project, &open, &format!("{}: {}", why.code.trim_start_matches("online_"), why.detail));
            }
            Err(e)
        }
    }
}

fn what_to_do(wrong: &str) -> String {
    let wrong = if wrong.is_empty() { String::new() } else { format!("\n\nThis was tried and did not work. Mend it:\n{}", tail(wrong, 3_000)) };
    format!(
        "Make this ready for other people to use. Find out which of three things it is, and write that as JSON to {SHIP}:\n\
- {{\"kind\": \"site\", \"build\": \"<one command, or empty>\", \"out\": \"<folder>\"}}: all it does can happen in the browser, also when a small server of its own \
hands out its files today. The folder holds everything the browser asks for, under the very paths the pages ask for, with index.html at its top; \
if that is not so yet, write the build that makes it so, with as little as possible. It goes to a host that hands out files and runs nothing. \
No server code, tests, source notes or keys in the folder.\n\
- {{\"kind\": \"package\", \"build\": \"<one command>\", \"out\": \"<file or folder>\"}}: a program for a computer. The build makes what somebody without \
developer tools can install or start, for this computer's system. It need not be signed.\n\
- {{\"kind\": \"server\", \"why\": \"<one plain sentence, for somebody who never programmed>\"}}: it cannot work without a server that keeps running or keeps data. \
Then change nothing else.\n\
The build runs by itself in the project's folder, ends, and leaves nothing git would notice: what it makes is ignored by git. \
How the project is started and tested today keeps working. For a site or a package, add a test that runs the build and checks that everything asked for is there. \
Put nothing online and sign in nowhere: that is done afterwards.{wrong}"
    )
}

/// Somebody makes it ready, in a copy of its own like all work.
fn send_agent(project: &Project, open: &str, wrong: &str) -> Result<()> {
    let title = if project.lang == "zh" { "让别人也能用" } else { "Make it ready for others to use" };
    let what = what_to_do(wrong);
    let id = change(|b| {
        // On the page of something made from nothing, this is shown like the rest.
        let fresh = b.items.iter().any(|i| i.project == project.id && i.goal.as_ref().is_some_and(|g| g.fresh));
        let item = Item {
            id: short_id(),
            project: project.id.clone(),
            kind: "goal".into(),
            title: title.into(),
            brief: what.clone(),
            mine: true,
            status: "queued".into(),
            goal: Some(goal::Goal {
                state: "going".into(),
                steps: vec![goal::Step { title: title.into(), what, proof: format!("{SHIP} is there, and for a site or a package its build makes what it names."), ..goal::Step::default() }],
                most_rounds: 12,
                fresh,
                open: open.into(),
                ..goal::Goal::default()
            }),
            at: now(),
            updated_at: now(),
            ..Item::default()
        };
        let id = item.id.clone();
        b.items.push(item);
        Ok(id)
    })?;
    update(&project.id, |o| {
        o.state = "work".into();
        o.item = id;
        o.mends += 1;
        o.error = None;
    })
}

fn put_now(id: &str, name: &str) -> bool {
    let (id, name) = (id.to_string(), name.to_string());
    in_background(format!("online:{id}"), move || {
        if let Err(e) = put_out(&id, &name) {
            failed(&id, &e);
        }
    })
}

/// What was built becomes what people see. When the address does not open
/// any more after that, and it did before, the version before comes back.
fn put_out(id: &str, name: &str) -> Result<()> {
    let kept = update(id, |o| {
        o.state = "putting".into();
        o.error = None;
        o.clone()
    })?;
    let next = kept.next.clone().filter(|_| kept.kind == "site").context("note:online_nothing:")?;
    let project_path = read()?.project(id).ok().map(|p| PathBuf::from(&p.path));
    // As it was in what was built: the folder may have moved on.
    let cfg = project_path.as_deref().and_then(|p| ship_at(p, &next.commit).transpose()).transpose()?;
    if let Some(s) = cfg.as_ref().filter(|s| s.deploy.as_ref().is_some_and(|d| d.provider == "server")) {
        let to = server_of(s);
        // Where the person sent it. Somewhere else is theirs to say first.
        if kept.live.is_some() && kept.server != to {
            bail!("note:online_elsewhere:{to}");
        }
        let url = deploy_server(&place(id, "next")?, s)?;
        let had = kept.live.is_some();
        update(id, |o| o.server = to)?;
        if had {
            swap(id, "live", "before")?;
        }
        swap(id, "next", "live")?;
        update(id, |o| {
            if had {
                o.before = o.live.take();
            }
            if !url.is_empty() {
                o.url = url.clone();
            }
            (o.live, o.next, o.misses, o.up) = (Some(Put { commit: next.commit.clone(), at: now() }), None, 0, None);
            o.passed_over.clear();
        })?;
        let check_url = load(id).map(|o| o.url).unwrap_or_default();
        if !check_url.is_empty() && arrived(id, &check_url, Duration::from_secs(90)) {
            return seen(id, Some(true));
        }
        return seen(id, None);
    }
    let wanted = if !name.is_empty() {
        name.to_string()
    } else {
        cfg.as_ref()
            .and_then(|s| s.deploy.as_ref())
            .and_then(|d| d.cloudflare.as_ref())
            .map(|c| c.project.clone())
            .unwrap_or_default()
    };
    let (account, several) = {
        let all = accounts()?;
        match all.iter().find(|(a, _)| *a == kept.account) {
            Some((a, _)) => (a.clone(), false),
            None if !kept.name.is_empty() => bail!("note:online_other_account:"),
            None if all.len() == 1 => (all[0].0.clone(), false),
            None => (String::new(), true),
        }
    };
    if several {
        bail!("note:online_account:");
    }
    update(id, |o| o.account = account)?;
    let o = ensure_site_for(id, &wanted, cfg.as_ref())?;
    let project_dir = project_path.as_deref().unwrap_or_else(|| Path::new("."));
    upload_with_ship(&o, id, "next", &next.commit, cfg.as_ref(), project_dir)?;
    let had = o.live.is_some();
    if had {
        swap(id, "live", "before")?;
    }
    swap(id, "next", "live")?;
    let was_up = o.up == Some(true);
    update(id, |o| {
        if had {
            o.before = o.live.take();
        }
        (o.live, o.next, o.misses, o.up) = (Some(Put { commit: next.commit.clone(), at: now() }), None, 0, None);
        o.passed_over.clear();
    })?;
    // A new address takes its time to be known everywhere.
    if arrived(id, &o.url, Duration::from_secs(if had { 90 } else { 180 })) {
        return seen(id, Some(true));
    }
    if had && was_up && connected() && opened(&o.url).is_none() {
        turn_back(id)?;
        return update(id, |o| o.error = Some(note("online_went_back", "")));
    }
    seen(id, None)
}

fn seen(id: &str, up: Option<bool>) -> Result<()> {
    update(id, |o| {
        o.state.clear();
        o.up = up;
        o.looked_at = now();
    })
}

/// The version before is put out again; the one now public is not put out
/// by itself a second time.
fn turn_back(id: &str) -> Result<()> {
    let o = update(id, |o| {
        o.state = "putting".into();
        o.error = None;
        o.clone()
    })?;
    let before = o.before.clone().context("note:online_nothing:")?;
    if o.server.is_empty() {
        upload(&o, id, "before", &before.commit)?;
    } else {
        let project = PathBuf::from(&read()?.project(id)?.path);
        let cfg = ship_at(&project, &before.commit)?.filter(|s| server_of(s) == o.server).with_context(|| format!("note:online_elsewhere:{}", o.server))?;
        deploy_server(&place(id, "before")?, &cfg)?;
    }
    swap(id, "before", "live")?;
    update(id, |o| {
        o.passed_over = o.live.as_ref().map(|l| l.commit.clone()).unwrap_or_default();
        (o.live, o.before, o.next, o.misses) = (Some(Put { commit: before.commit, at: now() }), None, None, 0);
    })?;
    let opens = arrived(id, &o.url, Duration::from_secs(60));
    seen(id, opens.then_some(true))
}

/// Off the internet. Only what we made there, by the name we gave it.
fn take_down(id: &str) -> Result<()> {
    let o = update(id, |o| {
        o.state = "removing".into();
        o.error = None;
        o.clone()
    })?;
    if o.adopted || !o.server.is_empty() {
        bail!("note:online_not_ours:{}", o.url);
    }
    if !name_ok(&o.name) {
        bail!("note:online_nothing:");
    }
    ask(&format!("pages project delete {} --yes", o.name), &o.account, ANSWER)?;
    for what in ["next", "live", "before"] {
        let dir = place(id, what)?;
        if dir.exists() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    update(id, |o| *o = Online { kind: o.kind.clone(), account: o.account.clone(), newest: o.newest.clone(), ..Online::default() })
}

// ---- what the person does --------------------------------------------------------

/// What an address could be called, for them to change.
fn suggested(project: &Project) -> String {
    let dir = Path::new(&project.path);
    let package: Value = std::fs::read_to_string(dir.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    [package["name"].as_str().unwrap_or_default().rsplit('/').next().unwrap_or_default(), &project.name, &folder]
        .iter()
        .map(|n| fresh::plain_name(n).replace('_', "-").trim_matches('-').to_string())
        .find(|n| n.len() > 2 && name_ok(n))
        .unwrap_or_else(|| format!("app-{}", project.id.to_lowercase()))
}

pub(super) fn act(body: &Value) -> Result<Value> {
    let text = |k: &str| body.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
    let id = text("id");
    let project = read()?.project(id)?.clone();
    let kept = load(id).unwrap_or_default();
    let free = || {
        if kept.state.is_empty() && !is_busy(&format!("online:{id}")) { Ok(()) } else { Err(anyhow!("note:online_busy:")) }
    };
    match text("do") {
        // Who is signed in, and where it could go.
        "who" => {
            let all = accounts()?;
            return Ok(json!({"accounts": all.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>(), "name": suggested(&project)}));
        }
        "sign_in" => return Ok(json!({"url": sign_in()?})),
        "signing" => return Ok(json!({"going": is_busy("online:sign-in")})),
        "account" => {
            if !plain_id(text("account")) || !kept.name.is_empty() {
                bail!("note:online_account:");
            }
            update(id, |o| {
                o.account = text("account").into();
                o.error = None;
            })?;
        }
        "build" => {
            free()?;
            update(id, |o| o.mends = 0)?;
            build_now(id, body["anyway"] == true, Then::Wait);
        }
        // What is new in their folder replaces what is public.
        "update" => {
            free()?;
            if kept.live.is_none() {
                bail!("note:online_nothing:");
            }
            update(id, |o| o.mends = 0)?;
            build_now(id, body["anyway"] == true, Then::Pressed);
        }
        // On the very build they were shown.
        "put" => {
            free()?;
            if kept.next.as_ref().is_none_or(|n| n.commit != text("commit")) {
                bail!("note:online_nothing:");
            }
            // Pressed by the person, on where it says it goes.
            if let Some(to) = kept.next.as_ref().and_then(|n| ship_at(Path::new(&project.path), &n.commit).ok().flatten()).filter(|s| s.deploy.as_ref().is_some_and(|d| d.provider == "server")).map(|s| server_of(&s)) {
                update(id, |o| o.server = to)?;
            }
            put_now(id, text("name"));
        }
        "see" => {
            let dir = place(id, "next")?;
            if kept.next.is_none() || !dir.is_dir() {
                bail!("note:online_nothing:");
            }
            return Ok(json!({"url": format!("http://127.0.0.1:{}/", tryout::site(&format!("{id}-online"), &dir)?)}));
        }
        "auto" => {
            let on = body["on"] == true;
            if on && kept.live.is_none() {
                bail!("note:online_nothing:");
            }
            update(id, |o| o.auto = on)?;
        }
        "back" => {
            free()?;
            if kept.before.is_none() {
                bail!("note:online_nothing:");
            }
            let id = id.to_string();
            in_background(format!("online:{id}"), move || {
                if let Err(e) = turn_back(&id) {
                    failed(&id, &e);
                }
            });
        }
        "down" => {
            free()?;
            if kept.name.is_empty() || text("confirm") != kept.name {
                bail!("note:online_name:{}", text("confirm"));
            }
            let id = id.to_string();
            in_background(format!("online:{id}"), move || {
                if let Err(e) = take_down(&id) {
                    failed(&id, &e);
                }
            });
        }
        // They leave the work that makes it ready.
        "stop" => {
            if kept.state != "work" {
                bail!("note:online_busy:");
            }
            // Its agent rests; what it did so far stays in its copy.
            let _ = super::act(&json!({"id": kept.item, "action": "stop"}));
            update(id, |o| {
                o.state.clear();
                o.item.clear();
            })?;
        }
        _ => bail!("no such thing"),
    }
    Ok(json!({"ok": true}))
}

// ---- by itself --------------------------------------------------------------------

/// Whether it is time again, for things nothing outside tells us of.
pub(super) fn due(what: &str, every: u64) -> bool {
    static LAST: Mutex<Option<std::collections::HashMap<String, Instant>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let last = last.get_or_insert_with(Default::default);
    if last.get(what).is_some_and(|t| t.elapsed() < Duration::from_secs(every)) {
        return false;
    }
    last.insert(what.to_string(), Instant::now());
    true
}

/// Under way, so that it goes on with no window open.
pub(super) fn under_way(id: &str) -> bool {
    load(id).is_some_and(|o| !o.state.is_empty() || o.auto)
}

pub(super) fn step(book: &Book, project: &Project) {
    let id = project.id.as_str();
    let Some(o) = load(id) else { return };
    if is_busy(&format!("online:{id}")) {
        return;
    }
    match o.state.as_str() {
        // Cut off by a restart. Building begins again; whether something
        // became public is for the person to see before it is tried again.
        "building" => {
            build_now(id, false, Then::ByItself);
        }
        "putting" | "removing" => failed(id, &anyhow!("note:online_cut_off:")),
        "work" if o.error.is_none() => match book.items.iter().find(|i| i.id == o.item) {
            None => {
                let _ = update(id, |o| {
                    o.state.clear();
                    o.item.clear();
                });
            }
            Some(i) if i.status == "dismissed" => {
                let _ = update(id, |o| {
                    o.state.clear();
                    o.item.clear();
                });
            }
            Some(i) if i.status == "done" => {
                build_now(id, false, Then::ByItself);
            }
            // They asked for it to be made ready: into their folder with it.
            Some(i) if i.status == "branch" && !project.has_remote && i.goal.as_ref().is_some_and(|g| g.state == "done") && due(&format!("take:{}", i.id), 60) => {
                if let Err(e) = fresh::take(&i.id) {
                    log::info!("dev work: {} is not in the folder yet: {e:#}", i.id);
                }
            }
            _ => {}
        },
        _ => at_rest(project, &o),
    }
}

/// Is it still there, and is there something newer?
fn at_rest(project: &Project, o: &Online) {
    let id = project.id.clone();
    if o.live.is_none() && o.next.is_none() {
        return;
    }
    let is_new = |c: &str| o.live.as_ref().is_some_and(|l| l.commit != c) && c != o.passed_over;
    if o.auto && o.error.is_none() && !o.newest.is_empty() && is_new(&o.newest) {
        build_now(&id, false, Then::ByItself);
        return;
    }
    let newer = due(&format!("newest:{id}"), if project.has_remote { 600 } else { 30 });
    let every = if o.up == Some(true) { 30 * 60 } else { 5 * 60 };
    let watch = o.live.is_some() && time(&o.looked_at).is_none_or(|t| chrono::Utc::now() - t.to_utc() > chrono::Duration::seconds(every));
    if !newer && !watch {
        return;
    }
    let (project, url, known) = (project.clone(), o.url.clone(), o.newest.clone());
    in_background(format!("online-look:{id}"), move || {
        if newer {
            if let Ok(commit) = newest_base(&project).map(|c| c.trim().to_string()) {
                if commit != known {
                    // Something new: an old failure is no reason not to try.
                    let _ = update(&project.id, |o| {
                        o.newest = commit;
                        o.mends = 0;
                        if o.auto && o.state.is_empty() {
                            o.error = None;
                        }
                    });
                }
            }
        }
        if watch {
            let opens = opened(&url).is_some();
            if opens || connected() {
                let gone = update(&project.id, |o| looked(o, opens));
                if gone.is_ok_and(|g| g) {
                    super::super::push::finished(&project.name, false);
                }
            }
        }
    });
}

/// One look at the address. True when it is certain, just now, that it does
/// not open any more: three times in a row.
fn looked(o: &mut Online, opens: bool) -> bool {
    o.looked_at = now();
    if opens {
        (o.up, o.misses) = (Some(true), 0);
        return false;
    }
    o.misses += 1;
    if o.misses == 1 && o.up == Some(true) {
        // Looked at again soon, not in half an hour.
        o.up = None;
    }
    let certain = o.misses == 3;
    if o.misses >= 3 {
        o.up = Some(false);
    }
    certain
}

#[cfg(test)]
mod tests {
    use super::super::tests::{isolated, sh};
    use super::*;

    fn project(root: &Path, files: &[(&str, &str)]) -> Project {
        let dir = root.join("app");
        std::fs::create_dir_all(&dir).unwrap();
        sh(&dir, &["init", "-q", "-b", "main"]);
        write(&dir, files);
        let id = add_project(&json!({"path": dir.display().to_string(), "name": "App", "lang": "en"})).unwrap();
        read().unwrap().project(&id).unwrap().clone()
    }
    fn write(dir: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let at = dir.join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        sh(dir, &["add", "-A"]);
        sh(dir, &["commit", "-q", "-m", "x"]);
    }
    fn code(e: anyhow::Error) -> String {
        as_note(&e).code
    }

    #[test]
    fn a_page_is_taken_as_it_is_and_only_what_people_should_see() {
        let (_env, root) = isolated();
        let p = project(
            root.path(),
            &[("index.html", "<script src=\"app.js\"></script><a href=\"https://x.y\">x</a>"), ("app.js", "1"), ("README.md", "notes"), ("tests/a.js", "t"), (".hidden/x", "x"), ("_worker.js", "x")],
        );
        std::fs::write(Path::new(&p.path).join("mine.txt"), "not committed").unwrap();
        assert!(matches!(make(&p, "index.html", false).unwrap(), Made::Site(_)));
        assert_eq!(files_in(&place(&p.id, "next").unwrap()).unwrap(), ["app.js", "index.html"]);
        assert!(!place(&p.id, "src").unwrap().exists(), "its copy is gone");
        assert_eq!(sh(Path::new(&p.path), &["worktree", "list"]).lines().count(), 1);
    }

    #[test]
    fn what_is_missing_or_looks_like_a_key_does_not_go_out() {
        let (_env, root) = isolated();
        let p = project(root.path(), &[("index.html", "<script type=module src='/core/a.mjs'></script>")]);
        assert_eq!(code(make(&p, "", false).err().unwrap()), "online_missing");
        let dir = PathBuf::from(&p.path);
        write(&dir, &[("core/a.mjs", "const key = \"ghp_16C7e42F292c6912E7710c838347Ae178B4a\";\n")]);
        assert_eq!(code(make(&p, "", false).err().unwrap()), "online_secret");
        assert!(matches!(make(&p, "", true).unwrap(), Made::Site(_)), "the person looked and said so");
    }

    #[test]
    fn it_is_built_as_the_project_says_and_tested_first() {
        let (_env, root) = isolated();
        let build = if cfg!(windows) { "mkdir dist && copy src.html dist\\\\index.html" } else { "mkdir dist && cp src.html dist/index.html" };
        let mut p = project(root.path(), &[("src.html", "<p>hi"), (".gitignore", "dist/\n"), (SHIP, &format!("{{\"kind\":\"site\",\"build\":\"{build}\",\"out\":\"dist\"}}"))]);
        assert!(matches!(make(&p, "", false).unwrap(), Made::Site(_)));
        assert_eq!(files_in(&place(&p.id, "next").unwrap()).unwrap(), ["index.html"]);
        p.test = "exit 3".into();
        assert_eq!(code(make(&p, "", false).err().unwrap()), "online_test");
        let dir = PathBuf::from(&p.path);
        write(&dir, &[(SHIP, "{\"kind\":\"site\",\"out\":\"../../x\"}")]);
        assert_eq!(code(make(&p, "", false).err().unwrap()), "online_build");
        write(&dir, &[(SHIP, "{\"kind\":\"server\",\"why\":\"It keeps data\"}")]);
        assert!(matches!(make(&p, "", false).unwrap(), Made::Server(w) if w == "It keeps data"));
    }

    #[test]
    fn what_starts_a_server_is_looked_at_by_somebody_first() {
        let (_env, root) = isolated();
        let p = project(root.path(), &[("package.json", "{\"scripts\":{\"start\":\"node s.mjs\"}}"), ("index.html", "x"), ("s.mjs", "")]);
        build(&p.id, false, Then::Wait).unwrap();
        let o = load(&p.id).unwrap();
        assert_eq!((o.state.as_str(), o.mends), ("work", 1));
        let book = read().unwrap();
        let item = book.item(&o.item).unwrap();
        let goal = item.goal.as_ref().unwrap();
        assert!(item.mine && item.status == "queued" && goal.state == "going" && !goal.fresh, "it was not made from nothing here");
        assert!(goal::step_prompt(&p, item, goal).contains(SHIP));
        // They drop it: nothing is left waiting.
        update_item(&o.item, |i| i.status = "dismissed".into()).unwrap();
        step(&read().unwrap(), &p);
        assert_eq!(load(&p.id).unwrap().state, "");
    }

    #[test]
    fn a_package_is_put_where_the_person_finds_it() {
        let (_env, root) = isolated();
        std::env::set_var("UNTERM_WORK_ROOT", root.path().join("docs"));
        let p = project(root.path(), &[("tool.txt", "x"), (SHIP, "{\"kind\":\"package\",\"out\":\"tool.txt\"}")]);
        build(&p.id, false, Then::Wait).unwrap();
        let o = load(&p.id).unwrap();
        assert_eq!(o.kind, "package");
        assert!(Path::new(&o.folder).join("tool.txt").is_file() && Path::new(&o.folder).starts_with(root.path().join("docs")));
        // It is not something to put on the internet.
        assert_eq!(code(put_out(&p.id, "app").unwrap_err()), "online_nothing");
    }

    #[test]
    fn only_the_shown_build_becomes_public_and_only_by_a_press() {
        let (_env, root) = isolated();
        let p = project(root.path(), &[("index.html", "x")]);
        build(&p.id, false, Then::Pressed).unwrap();
        let o = load(&p.id).unwrap();
        assert!(o.next.is_some() && o.live.is_none() && o.name.is_empty(), "the first time it waits, whatever was asked");
        let no = |body: Value| code(act(&body).unwrap_err());
        assert_eq!(no(json!({"id": p.id, "do": "put", "commit": "other", "name": "app"})), "online_nothing");
        assert_eq!(no(json!({"id": p.id, "do": "auto", "on": true})), "online_nothing");
        assert_eq!(no(json!({"id": p.id, "do": "back"})), "online_nothing");
        assert_eq!(no(json!({"id": p.id, "do": "down", "confirm": ""})), "online_name");
        let url = act(&json!({"id": p.id, "do": "see"})).unwrap()["url"].as_str().unwrap().to_string();
        assert!(url.starts_with("http://127.0.0.1:"));
    }

    #[test]
    fn an_address_that_stops_opening_is_told_once_and_a_blink_is_not() {
        let mut o = Online { up: Some(true), ..Online::default() };
        assert!(!looked(&mut o, false) && o.up.is_none());
        assert!(!looked(&mut o, true) && o.up == Some(true) && o.misses == 0);
        assert!(!looked(&mut o, false) && !looked(&mut o, false));
        assert!(looked(&mut o, false) && o.up == Some(false));
        assert!(!looked(&mut o, false), "said already");
    }

    #[test]
    fn names_versions_and_answers_are_read_as_they_come() {
        assert!(name_ok("my-app2") && !name_ok("My") && !name_ok("-a") && !name_ok("a b") && !name_ok("a&b") && !name_ok(""));
        assert!(new_enough("v22.19.0\n") && new_enough("v24.1.0") && !new_enough("v22.18.9") && !new_enough("v18.0.0") && !new_enough(""));
        assert_eq!(json_in("npm notice\n[{\"a\": 1}]\n").unwrap()[0]["a"], 1);
        assert!(json_in("nothing").is_none());
        assert_eq!(as_note(&anyhow!("x: note:online_name_taken:a:b")), note("online_name_taken", "a:b"));
        assert!(left_out(".env", false) && left_out("functions/a.js", false) && left_out("a/node_modules/b.js", false) && !left_out(".well-known/x", false));
        assert!(left_out("README.md", true) && !left_out("README.md", false));
    }

    #[test]
    fn a_server_folder_that_holds_more_than_the_site_is_refused() {
        for fine in ["/var/www/solomd.app", "/srv/site", "/home/me/site/", "/opt/app"] {
            assert!(folder_of_its_own(fine), "{fine}");
        }
        for wrong in ["/", "//", "", "/var", "/var/www", "/var/www/", "/home/me", "/etc/nginx", "/root", "/usr/local/bin/x", "/srv/../etc", "/srv/a b", "/srv//", "srv/site", "/srv/x;y", "~/site"] {
            assert!(!folder_of_its_own(wrong), "{wrong}");
        }
    }

    #[test]
    fn ship_deploy_config_validates_cloudflare_server_and_domain() {
        let cf: Ship = serde_json::from_str(
            r#"{
                "kind": "site",
                "build": "cd web && pnpm run build",
                "out": "web/dist",
                "deploy": {
                    "provider": "cloudflare-pages",
                    "domain": "solomd.app",
                    "auto": false,
                    "cloudflare": {
                        "project": "solomd-web",
                        "wrangler_config": "web/wrangler.toml",
                        "include_functions": true,
                        "allow_existing": true
                    }
                }
            }"#,
        )
        .unwrap();
        assert!(validate_ship(&cf).is_ok());
        assert_eq!(live_url_of(&cf, "https://fallback.pages.dev/"), "https://solomd.app/");

        let srv: Ship = serde_json::from_str(
            r#"{
                "kind": "site",
                "build": "pnpm build",
                "out": "dist",
                "deploy": {
                    "provider": "server",
                    "server": {
                        "ssh": "deploy@example.com",
                        "remote_dir": "/var/www/solomd.app",
                        "post_cmd": "sudo systemctl reload nginx",
                        "health_url": "https://solomd.app"
                    }
                }
            }"#,
        )
        .unwrap();
        assert!(validate_ship(&srv).is_ok());
        assert_eq!(live_url_of(&srv, "https://fallback.pages.dev/"), "https://solomd.app");

        let bad_traversal: Ship = serde_json::from_str(
            r#"{"kind":"site","out":"dist","deploy":{"provider":"cloudflare-pages","cloudflare":{"wrangler_config":"../wrangler.toml"}}}"#,
        )
        .unwrap();
        assert!(validate_ship(&bad_traversal).is_err());

        let bad_domain: Ship = serde_json::from_str(
            r#"{"kind":"site","out":"dist","deploy":{"provider":"cloudflare-pages","domain":"https://solomd.app/path"}}"#,
        )
        .unwrap();
        assert!(validate_ship(&bad_domain).is_err());

        let bad_server: Ship = serde_json::from_str(
            r#"{"kind":"site","out":"dist","deploy":{"provider":"server","server":{"ssh":"deploy@example.com","remote_dir":"/var/www;rm -rf /"}}}"#,
        )
        .unwrap();
        assert!(validate_ship(&bad_server).is_err());
    }

    /// Stands in for `npx` and what it starts: keeps its sites in a folder.
    #[cfg(windows)]
    #[test]
    fn it_goes_out_is_replaced_and_comes_back_and_nobody_elses_is_touched() {
        let (_env, root) = isolated();
        let bin = root.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = root.path().join("log.txt");
        std::fs::write(root.path().join("sites.json"), "[{\"Project Name\":\"taken\",\"Project Domains\":\"taken.pages.dev\"}]").unwrap();
        std::fs::write(
            bin.join("fake.js"),
            "const fs=require('fs'),r=process.env.FAKE_ROOT,a=process.argv.slice(4);fs.appendFileSync(r+'/log.txt',a.join(' ')+'\\n');\
const f=r+'/sites.json',s=JSON.parse(fs.readFileSync(f));const c=a.slice(0,3).join(' ');\
if(a[0]=='whoami')console.log(JSON.stringify({loggedIn:true,accounts:[{id:'abc123',name:'Me'}]}));\
else if(c=='pages project list')console.log(JSON.stringify(s));\
else if(c=='pages project create'){s.push({'Project Name':a[3],'Project Domains':a[3]+'-x1.pages.dev.invalid, '+a[3]+'-x1.pages.dev'});fs.writeFileSync(f,JSON.stringify(s));}\
else if(c=='pages project delete')fs.writeFileSync(f,JSON.stringify(s.filter(p=>p['Project Name']!=a[3])));",
        )
        .unwrap();
        std::fs::write(bin.join("npx.cmd"), "@node \"%~dp0fake.js\" %*\r\n").unwrap();
        let Some(node) = node_dir() else { return };
        // Ours is found first; Node itself is the real one.
        std::fs::copy(node.join("node.exe"), bin.join("node.exe")).unwrap();
        std::env::set_var("PATH", std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap());
        std::env::set_var("FAKE_ROOT", root.path());
        let p = project(root.path(), &[("index.html", "one")]);
        let id = p.id.as_str();
        build(id, false, Then::Wait).unwrap();
        assert_eq!(code(ensure_site(id, "taken").unwrap_err()), "online_name_taken");
        let o = ensure_site(id, "mine").unwrap();
        assert_eq!((o.name.as_str(), o.url.as_str()), ("mine", "https://mine-x1.pages.dev/"));
        let first = o.next.clone().unwrap().commit;
        upload(&o, id, "next", &first).unwrap();
        swap(id, "next", "live").unwrap();
        update(id, |o| {
            (o.live, o.next, o.up, o.account) = (o.next.clone(), None, Some(true), "abc123".into());
            o.looked_at = now();
        })
        .unwrap();
        write(Path::new(&p.path), &[("index.html", "two")]);
        build(id, false, Then::Wait).unwrap();
        let second = load(id).unwrap().next.unwrap().commit;
        assert_ne!(first, second);
        upload(&load(id).unwrap(), id, "next", &second).unwrap();
        swap(id, "live", "before").unwrap();
        swap(id, "next", "live").unwrap();
        update(id, |o| (o.before, o.live, o.next) = (o.live.clone(), o.next.clone(), None)).unwrap();
        assert_eq!(std::fs::read_to_string(place(id, "before").unwrap().join("index.html")).unwrap(), "one");
        // Not waited for: the address is made up.
        update(id, |o| o.url = "http://localhost/".into()).unwrap();
        turn_back(id).unwrap();
        let o = load(id).unwrap();
        assert_eq!((o.live.unwrap().commit, o.passed_over.clone(), o.before), (first, second, None));
        assert_eq!(std::fs::read_to_string(place(id, "live").unwrap().join("index.html")).unwrap(), "one");
        take_down(id).unwrap();
        assert!(load(id).unwrap().name.is_empty());
        let left = std::fs::read_to_string(root.path().join("sites.json")).unwrap();
        assert!(left.contains("taken") && !left.contains("mine"));
        let said = std::fs::read_to_string(log).unwrap();
        assert!(said.contains("--project-name mine") && !said.contains("--project-name taken"));
    }
}
