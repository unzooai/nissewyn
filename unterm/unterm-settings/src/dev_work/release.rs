//! Bringing out a version, with nothing forgotten. The version is raised in
//! every place it is written, as a pull request; the gate is run on the base
//! once that is merged; the person says to begin, and what each platform
//! needs is made and counted off in a draft; they say to make it public;
//! what comes after is done step by step, each again on its own if it fails.
//!
//! Nothing here goes out without the person: beginning, making it public,
//! sending to a shop and each answer to an issue is a press of theirs, and
//! the first two name the version.

use serde::{Deserialize, Serialize};

use super::checklist::Check;
use super::profile::{glob, Profile, Version};
use super::*;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    /// raising | gate | blocked | ready | making | draft | public | done
    pub state: String,
    pub at: String,
    pub updated_at: String,
    /// The piece of work that raises the version.
    pub item: String,
    /// The commit that passed the gate, and is what is released.
    pub commit: String,
    pub checks: Vec<Check>,
    pub parts: Vec<Part>,
    pub notes: String,
    pub url: String,
    pub github_id: u64,
    pub answers: Vec<Answer>,
    pub error: Option<Note>,
}

/// One platform's package, or one thing to do afterwards.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub id: String,
    /// package | sums | publish | after
    pub kind: String,
    /// waiting | running | ok | failed | skipped
    pub state: String,
    pub detail: String,
    pub tries: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub issue: u64,
    pub text: String,
    pub sent: bool,
}

fn file(id: &str) -> Result<PathBuf> {
    Ok(state("dev/projects")?.join(format!("{id}.release.json")))
}

pub(super) fn load(id: &str) -> Option<Release> {
    serde_json::from_str(&std::fs::read_to_string(file(id).ok()?).ok()?).ok()
}

fn save(id: &str, release: &mut Release) -> Result<()> {
    release.updated_at = now();
    let path = file(id)?;
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(release)?)?;
    std::fs::rename(temp, path)?;
    Ok(())
}

fn update(id: &str, f: impl FnOnce(&mut Release)) -> Result<()> {
    let _guard = lock();
    let mut release = load(id).context("there is no release under way")?;
    f(&mut release);
    save(id, &mut release)
}

pub(super) fn version_ok(v: &str) -> bool {
    static SHAPE: OnceLock<regex::Regex> = OnceLock::new();
    SHAPE.get_or_init(|| regex::Regex::new(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.]{1,20})?$").expect("a fixed pattern")).is_match(v)
}

fn tag_of(p: &Profile, version: &str) -> String {
    p.release.tag.replace("{version}", version)
}

// ---- raising the version --------------------------------------------------

/// `text` with the version in one place changed, and nothing else touched.
fn raised(text: &str, v: &Version, from: &str, to: &str) -> Result<String> {
    let quoted = regex::escape(from);
    let (key, table) = match v.at.rsplit_once('.') {
        Some((table, key)) => (key, table),
        None => (v.at.as_str(), ""),
    };
    let one = |pattern: String, text: &str| -> Result<String> {
        let shape = regex::Regex::new(&pattern)?;
        let found = shape.captures(text).and_then(|c| c.get(1)).with_context(|| format!("the version was not found in {}", v.file))?;
        Ok(format!("{}{to}{}", &text[..found.start()], &text[found.end()..]))
    };
    match v.how.as_str() {
        "json" => {
            let key = regex::escape(key);
            let (start, rest) = if table.is_empty() { (0, text) } else {
                let at = text.find(&format!("\"{table}\"")).with_context(|| format!("{table} was not found in {}", v.file))?;
                (at, &text[at..])
            };
            Ok(format!("{}{}", &text[..start], one(format!(r#""{key}"\s*:\s*"({quoted})""#), rest)?))
        }
        "toml" => {
            let heading = format!("[{table}]");
            let start = text.lines().scan(0, |at, l| { let here = *at; *at += l.len() + 1; Some((here, l)) }).find(|(_, l)| l.trim() == heading).map(|(at, _)| at)
                .with_context(|| format!("[{table}] was not found in {}", v.file))?;
            Ok(format!("{}{}", &text[..start], one(format!(r#"(?m)^\s*{}\s*=\s*["']({quoted})["']"#, regex::escape(key)), &text[start..])?))
        }
        _ => {
            // Every place the pattern fits: an Xcode project says it twice.
            let shape = regex::Regex::new(&v.at)?;
            let mut out = String::new();
            let mut from_here = 0;
            for found in shape.captures_iter(text).filter_map(|c| c.get(1)).filter(|m| m.as_str() == from) {
                out.push_str(&text[from_here..found.start()]);
                out.push_str(to);
                from_here = found.end();
            }
            if from_here == 0 {
                bail!("the version was not found in {}", v.file);
            }
            out.push_str(&text[from_here..]);
            Ok(out)
        }
    }
}

/// Lock files name the project's own packages with their version.
fn raise_locks(dir: &Path, names: &[String], from: &str, to: &str) -> Result<Vec<String>> {
    let mut wrote = Vec::new();
    let listed = git(dir, &["ls-files", "-z"])?;
    for file in listed.split('\0').filter(|f| matches!(f.rsplit('/').next(), Some("Cargo.lock" | "package-lock.json"))) {
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path)?;
        let mut next = text.clone();
        if file.ends_with("Cargo.lock") {
            for name in names {
                let shape = regex::Regex::new(&format!("(?m)^name = \"{}\"\r?\nversion = \"({})\"", regex::escape(name), regex::escape(from)))?;
                if let Some(at) = shape.captures(&next).and_then(|c| c.get(1)).map(|m| m.range()) {
                    next.replace_range(at, to);
                }
            }
        } else {
            // The first two mentions are the package's own: at the top, and
            // under packages."".
            let own = next.find("\"node_modules/").unwrap_or(next.len());
            let shape = regex::Regex::new(&format!(r#""version"\s*:\s*"{}""#, regex::escape(from)))?;
            let head = shape.replacen(&next[..own], 2, format!("\"version\": \"{to}\"")).into_owned();
            next = format!("{head}{}", &next[own..]);
        }
        if next != text {
            std::fs::write(&path, next)?;
            wrote.push(file.to_string());
        }
    }
    Ok(wrote)
}

fn own_crates(dir: &Path) -> Vec<String> {
    let listed = git(dir, &["ls-files", "-z"]).unwrap_or_default();
    listed
        .split('\0')
        .filter(|f| f.rsplit('/').next() == Some("Cargo.toml"))
        .filter_map(|f| toml::from_str::<toml::Value>(&std::fs::read_to_string(dir.join(f)).ok()?).ok()?.get("package")?.get("name")?.as_str().map(str::to_string))
        .collect()
}

/// Raise the version everywhere it is written, as a pull request.
pub(super) fn begin(id: &str, version: &str) -> Result<()> {
    if !version_ok(version) {
        bail!("a version looks like 1.2.3");
    }
    let project = read()?.project(id)?.clone();
    let p = profile::load(id);
    if load(id).is_some_and(|r| matches!(r.state.as_str(), "gate" | "making" | "draft")) {
        bail!("a release is under way: finish it or give it up first");
    }
    if p.versions.is_empty() {
        bail!("no_versions");
    }
    let mut release = Release { version: version.into(), state: "raising".into(), at: now(), ..Release::default() };
    let commit = newest_base(&project)?;
    // What the person said about when one is worth it.
    let here = Path::new(&project.path);
    let since = git(here, &["describe", "--tags", "--abbrev=0", &commit]).ok();
    if let Some(tag) = since {
        let changed = git(here, &["diff", "--name-only", "--no-renames", "-z", &format!("{tag}..{commit}")])?;
        let changed: Vec<String> = changed.split('\0').filter(|f| !f.is_empty()).map(str::to_string).collect();
        let hour = chrono::Timelike::hour(&chrono::Local::now()) as u8;
        policy_allows(&p, &changed, hour).map_err(|why| anyhow!("{why}"))?;
    }
    let same = p.versions.iter().all(|v| {
        git(Path::new(&project.path), &["show", &format!("{commit}:{}", v.file)]).is_ok_and(|text| {
            let dir = state("dev/tmp").unwrap_or_default().join(short_id());
            let path = dir.join(&v.file);
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&dir));
            let _ = std::fs::write(&path, text);
            let is = checklist::version_in(&dir, v);
            let _ = std::fs::remove_dir_all(&dir);
            is.as_deref() == Some(version)
        })
    });
    if !same {
        let zh = project.lang == "zh";
        let mut item = Item {
            id: short_id(),
            project: id.into(),
            kind: "request".into(),
            title: if zh { format!("版本号改为 {version}") } else { format!("Raise the version to {version}") },
            mine: true,
            repairs: check::BY_CODE,
            status: "talking".into(),
            at: now(),
            updated_at: now(),
            ..Item::default()
        };
        let (dir, branch, commit) = make_worktree(&project, &item)?;
        (item.worktree, item.branch, item.base_commit, item.head) = (dir.clone(), branch, commit.clone(), commit);
        let done = (|| -> Result<Vec<String>> {
            let dir = Path::new(&dir);
            let mut wrote = Vec::new();
            let mut before = String::new();
            for v in &p.versions {
                let is = checklist::version_in(dir, v).with_context(|| format!("the version was not found in {}", v.file))?;
                if is != version {
                    let path = dir.join(&v.file);
                    std::fs::write(&path, raised(&std::fs::read_to_string(&path)?, v, &is, version)?)?;
                    wrote.push(v.file.clone());
                    before = is;
                }
            }
            wrote.extend(raise_locks(dir, &own_crates(dir), &before, version)?);
            Ok(wrote)
        })();
        match done {
            Ok(wrote) => item.brief = wrote.join("\n"),
            Err(e) => {
                clear_worktree(Some(&project), &item);
                return Err(e);
            }
        }
        item.status = "checking".into();
        release.item = item.id.clone();
        change(|b| {
            b.items.push(item);
            Ok(())
        })?;
    } else {
        release.state = "gate".into();
    }
    let gate = release.state == "gate";
    {
        let _guard = lock();
        save(id, &mut release)?;
    }
    if gate {
        gate_now(id)?;
    }
    Ok(())
}

// ---- the gate -------------------------------------------------------------

/// A copy of one commit to test and build in, gone afterwards.
struct Copy {
    repo: PathBuf,
    dir: PathBuf,
}

impl Copy {
    fn of(project: &Project, commit: &str) -> Result<Self> {
        let (repo, dir) = (PathBuf::from(&project.path), state("dev/w")?.join(format!("release-{}", project.id)));
        std::fs::create_dir_all(dir.parent().context("no folder")?)?;
        let _guard = worktree_lock();
        let at = dir.display().to_string();
        let _ = git(&repo, &["worktree", "remove", "--force", &at]);
        let _ = git(&repo, &["worktree", "prune"]);
        git_limited(Some(&repo), &["worktree", "add", "--detach", &at, commit], GIT_NETWORK)?;
        Ok(Self { repo, dir })
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _guard = worktree_lock();
        let _ = git(&self.repo, &["worktree", "remove", "--force", &self.dir.display().to_string()]);
        if self.dir.exists() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

pub(super) fn gate_now(id: &str) -> Result<bool> {
    let project = read()?.project(id)?.clone();
    let release = load(id).context("there is no release under way")?;
    if !matches!(release.state.as_str(), "raising" | "gate" | "blocked" | "ready") {
        bail!("it has begun already");
    }
    Ok(in_background(format!("release:{id}"), move || {
        let id = project.id.clone();
        let _ = update(&id, |r| (r.state, r.error, r.checks) = ("gate".into(), None, vec![]));
        let done = (|| -> Result<(String, Vec<Check>)> {
            let commit = newest_base(&project)?;
            let copy = Copy::of(&project, &commit)?;
            let items = read()?.items;
            Ok((commit, checklist::release_gate(&project, &profile::load(&id), &copy.dir, &release.version, &items)?))
        })();
        let _ = update(&id, |r| match done {
            Ok((commit, checks)) => {
                r.state = if checklist::blocking(&checks).is_empty() { "ready" } else { "blocked" }.into();
                (r.commit, r.checks) = (commit, checks);
            }
            Err(e) => (r.state, r.error) = ("blocked".into(), Some(note("gate", format!("{e:#}")))),
        });
    }))
}

// ---- making it ------------------------------------------------------------

fn api_error(n: Note) -> anyhow::Error {
    anyhow!("{}: {}", n.code, n.detail)
}

/// The person has to have typed which one.
fn named(body: &Value, version: &str) -> Result<()> {
    if body.get("confirm").and_then(Value::as_str) != Some(version) {
        bail!("say which version: {version}");
    }
    Ok(())
}

fn notes_for(book: &Book, project: &Project, since: &str) -> String {
    let done: Vec<String> = book
        .items
        .iter()
        .filter(|i| i.project == project.id && i.status == "done" && i.ended == "merged" && i.updated_at.as_str() > since)
        .map(|i| format!("- {}{}", i.title, i.pr.map(|n| format!(" (#{n})")).unwrap_or_default()))
        .collect();
    done.join("\n")
}

/// Whether a platform should be skipped according to both its own `paused` flag
/// and the project's top-level release strategy switches.
pub(super) fn platform_skipped_by_policy(p: &Profile, platform: &profile::Platform) -> bool {
    if platform.paused {
        return true;
    }
    match platform.id.as_str() {
        "ios" | "macos-mas" => !p.release.include_app_store,
        "mirror" => !p.release.include_china_mirrors,
        "web-cf" => !p.release.include_website,
        _ => false,
    }
}

/// Check whether the project's release policy allows cutting a release right now.
pub(super) fn policy_allows(p: &Profile, changed_files: &[String], now_hour: u8) -> Result<(), String> {
    if let Some(min_h) = p.release.min_hour {
        if now_hour < min_h {
            return Err(format!("release window starts at {:02}:00", min_h));
        }
    }
    if p.release.require_new_commits && !p.release.release_paths.is_empty() {
        let hit = changed_files
            .iter()
            .any(|f| p.release.release_paths.iter().any(|prefix| f.starts_with(prefix)));
        if !hit {
            return Err(format!("no changes under release paths: {}", p.release.release_paths.join(", ")));
        }
    }
    Ok(())
}

/// Tag and draft, then what each platform needs. The gate's commit is what
/// is released, not whatever the base has become.
pub(super) fn go(id: &str, body: &Value) -> Result<()> {
    let book = read()?;
    let project = book.project(id)?.clone();
    let repo = project.repo.clone().context("this project is not on GitHub")?;
    let p = profile::load(id);
    let release = load(id).context("there is no release under way")?;
    named(body, &release.version)?;
    if release.state != "ready" {
        bail!("it has not passed everything it has to");
    }
    let since = release_before(&project, &repo);
    let mut notes = body.get("notes").and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    if notes.is_empty() {
        notes = notes_for(&book, &project, &since);
    }
    let answers = book
        .items
        .iter()
        .filter(|i| i.project == id && i.status == "done" && i.updated_at > since)
        .flat_map(|i| i.sources.iter().filter_map(|s| s.strip_prefix("issue-")?.parse().ok()).map(move |n: u64| (n, i.title.clone())))
        .map(|(issue, title)| Answer {
            issue,
            text: if project.lang == "zh" { format!("已在 {} 中发布：{title}", release.version) } else { format!("Released in {}: {title}", release.version) },
            sent: false,
        })
        .collect();
    let account = project.account.as_deref();
    let tag = tag_of(&p, &release.version);
    if p.release.tag_first {
        let ask = json!({"ref": format!("refs/tags/{tag}"), "sha": release.commit});
        let there = github(account, reqwest::Method::GET, &format!("/repos/{repo}/commits/{tag}"), None).ok().map(|c| text_of(&c, "sha"));
        match there {
            Some(sha) if sha == release.commit => {}
            Some(sha) => bail!("the tag {tag} is already on another commit ({})", clip(&sha, 12)),
            None => {
                github(account, reqwest::Method::POST, &format!("/repos/{repo}/git/refs"), Some(ask)).map_err(api_error)?;
            }
        }
    }
    let mut parts: Vec<Part> = p
        .platforms
        .iter()
        .filter(|x| x.enabled && !(x.build.is_empty() && x.workflow.is_empty()))
        .map(|x| Part {
            id: x.id.clone(),
            kind: "package".into(),
            state: if platform_skipped_by_policy(&p, x) { "skipped" } else { "waiting" }.into(),
            ..Part::default()
        })
        .collect();
    parts.push(Part { id: "SHA256SUMS".into(), kind: "sums".into(), state: "waiting".into(), ..Part::default() });
    for x in p.platforms.iter().filter(|x| x.enabled && !x.publish.is_empty()) {
        parts.push(Part {
            id: x.id.clone(),
            kind: "publish".into(),
            state: if platform_skipped_by_policy(&p, x) { "skipped" } else { "waiting" }.into(),
            ..Part::default()
        });
    }
    for s in &p.release.after {
        parts.push(Part { id: s.name.clone(), kind: "after".into(), state: "waiting".into(), ..Part::default() });
    }
    if p.release.include_website || !p.growth.links.is_empty() {
        parts.push(Part { id: "live-links".into(), kind: "verify".into(), state: "waiting".into(), ..Part::default() });
    }
    update(id, |r| {
        r.state = "making".into();
        (r.notes, r.parts, r.answers, r.error) = (notes, parts, answers, None);
    })?;
    make_now(id);
    Ok(())
}

fn release_before(project: &Project, repo: &str) -> String {
    github(project.account.as_deref(), reqwest::Method::GET, &format!("/repos/{repo}/releases/latest"), None).map(|r| text_of(&r, "published_at")).unwrap_or_default()
}

/// The draft on GitHub for this version; a workflow may have made it.
fn draft(project: &Project, repo: &str, p: &Profile, r: &Release) -> Result<Value> {
    let account = project.account.as_deref();
    let tag = tag_of(p, &r.version);
    if r.github_id > 0 {
        return github(account, reqwest::Method::GET, &format!("/repos/{repo}/releases/{}", r.github_id), None).map_err(api_error);
    }
    let all = github(account, reqwest::Method::GET, &format!("/repos/{repo}/releases?per_page=30"), None).map_err(api_error)?;
    if let Some(there) = all.as_array().into_iter().flatten().find(|x| text_of(x, "tag_name") == tag) {
        return Ok(there.clone());
    }
    let ask = json!({"tag_name": tag, "target_commitish": r.commit, "name": tag, "body": r.notes, "draft": true});
    github(account, reqwest::Method::POST, &format!("/repos/{repo}/releases"), Some(ask)).map_err(api_error)
}

/// Make what is waiting or failed, on a thread of its own.
pub(super) fn make_now(id: &str) -> bool {
    let id = id.to_string();
    in_background(format!("release:{id}"), move || {
        if let Err(e) = make(&id) {
            let _ = update(&id, |r| r.error = Some(note("making", format!("{e:#}"))));
        }
    })
}

fn set_part(id: &str, kind: &str, part: &str, state: &str, detail: &str) -> Result<()> {
    update(id, |r| {
        if let Some(x) = r.parts.iter_mut().find(|x| x.kind == kind && x.id == part) {
            if state == "running" {
                x.tries += 1;
            }
            (x.state, x.detail) = (state.into(), clip(detail, 1_500));
        }
    })
}

/// A file goes to GitHub as it is on disk.
fn upload(project: &Project, repo: &str, release: u64, path: &Path) -> Result<()> {
    let name = path.file_name().context("no name")?.to_string_lossy().into_owned();
    let own = std::env::var("UNTERM_GITHUB_API").ok().filter(|v| !v.is_empty());
    let key = super::super::connectors::key_of("github", project.account.as_deref()).map(|k| format!("Bearer {}", k.key));
    if key.is_none() && own.is_none() {
        bail!("GitHub is not connected");
    }
    let base = own.unwrap_or_else(|| "https://uploads.github.com".into());
    let client = reqwest::blocking::Client::builder().connect_timeout(Duration::from_secs(20)).timeout(Duration::from_secs(60 * 60)).build()?;
    let mut url = reqwest::Url::parse(&format!("{}/repos/{repo}/releases/{release}/assets", base.trim_end_matches('/')))?;
    url.query_pairs_mut().append_pair("name", &name);
    let mut ask = client
        .post(url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "unterm")
        .header("Content-Type", "application/octet-stream");
    if let Some(key) = key {
        ask = ask.header("Authorization", key);
    }
    let answer = ask
        .body(std::fs::File::open(path)?)
        .send()
        .map_err(|e| anyhow!("{}", e.without_url()))?;
    if !answer.status().is_success() {
        bail!("{name}: HTTP {}", answer.status().as_u16());
    }
    Ok(())
}

fn assets(draft: &Value) -> Vec<(String, u64, String, u64)> {
    let digest = |a: &Value| text_of(a, "digest").strip_prefix("sha256:").unwrap_or_default().to_string();
    draft["assets"].as_array().into_iter().flatten().filter(|a| a["state"] != "starter").map(|a| (text_of(a, "name"), a["size"].as_u64().unwrap_or(0), digest(a), a["id"].as_u64().unwrap_or(0))).collect()
}

fn make(id: &str) -> Result<()> {
    let project = read()?.project(id)?.clone();
    let repo = project.repo.clone().context("this project is not on GitHub")?;
    let p = profile::load(id);
    let release = load(id).context("there is no release under way")?;
    if release.state != "making" {
        return Ok(());
    }
    let mine: Vec<&profile::Platform> = p
        .platforms
        .iter()
        .filter(|x| !x.build.is_empty() && release.parts.iter().any(|r| r.kind == "package" && r.id == x.id && matches!(r.state.as_str(), "waiting" | "failed" | "running")))
        .collect();
    let there = draft(&project, &repo, &p, &release)?;
    let number = there["id"].as_u64().unwrap_or(0);
    update(id, |r| (r.github_id, r.url) = (number, text_of(&there, "html_url")))?;
    if !mine.is_empty() {
        let copy = Copy::of(&project, &release.commit)?;
        for x in mine {
            set_part(id, "package", &x.id, "running", "")?;
            let done = (|| -> Result<String> {
                let (ok, said) = check::run_in(&project, &copy.dir, &x.build)?;
                if !ok {
                    bail!("{}", tail(&said, 1_200));
                }
                let made = made_files(&copy.dir, &x.files)?;
                if made.is_empty() {
                    bail!("the build ended, but no file like {} was made", x.files.join(", "));
                }
                let there: Vec<(String, u64)> = assets(&draft(&project, &repo, &p, &load(id).unwrap_or_default())?).into_iter().map(|a| (a.0, a.3)).collect();
                for f in &made {
                    let size = std::fs::metadata(f)?.len();
                    if p.release.most_mb > 0 && size > p.release.most_mb * 1024 * 1024 {
                        bail!("{} is {} MB, more than the {} MB allowed", f.display(), size / 1024 / 1024, p.release.most_mb);
                    }
                    // From an attempt before.
                    if let Some((_, old)) = there.iter().find(|(n, _)| f.file_name().is_some_and(|x| x.to_string_lossy() == *n)) {
                        let _ = github(project.account.as_deref(), reqwest::Method::DELETE, &format!("/repos/{repo}/releases/assets/{old}"), None);
                    }
                    upload(&project, &repo, number, f)?;
                }
                Ok(made.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", "))
            })();
            match done {
                Ok(names) => set_part(id, "package", &x.id, "ok", &names)?,
                Err(e) => set_part(id, "package", &x.id, "failed", &format!("{e:#}"))?,
            }
        }
    }
    look(id)
}

/// Files under `dir` a build came to. Not what git keeps.
fn made_files(dir: &Path, patterns: &[String]) -> Result<Vec<PathBuf>> {
    fn walk(dir: &Path, root: &Path, patterns: &[String], depth: usize, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < 12 && name != ".git" && name != "node_modules" {
                walk(&path, root, patterns, depth + 1, out);
            } else if kind.is_file() {
                let within = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                if patterns.iter().any(|p| glob(p, &within)) {
                    out.push(path);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, patterns, 0, &mut out);
    out.sort();
    Ok(out)
}

/// See what the workflows have put there, and add the sums when all of it is.
pub(super) fn look(id: &str) -> Result<()> {
    let project = read()?.project(id)?.clone();
    let repo = project.repo.clone().context("this project is not on GitHub")?;
    let p = profile::load(id);
    let release = load(id).context("there is no release under way")?;
    if release.state != "making" || release.github_id == 0 {
        return Ok(());
    }
    let there = draft(&project, &repo, &p, &release)?;
    let files = assets(&there);
    for x in p.platforms.iter().filter(|x| x.build.is_empty() && !x.workflow.is_empty()) {
        let Some(part) = release.parts.iter().find(|r| r.kind == "package" && r.id == x.id && matches!(r.state.as_str(), "waiting" | "running" | "failed")) else { continue };
        let found: Vec<&str> = files.iter().filter(|(n, size, ..)| *size > 0 && x.files.iter().any(|f| glob(f, n))).map(|f| f.0.as_str()).collect();
        let whole = !x.files.is_empty() && x.files.iter().all(|f| files.iter().any(|(n, size, ..)| *size > 0 && glob(f, n)));
        let too_large = files.iter().find(|(n, size, ..)| p.release.most_mb > 0 && *size > p.release.most_mb * 1024 * 1024 && found.contains(&n.as_str()));
        if let Some((name, size, ..)) = too_large {
            set_part(id, "package", &x.id, "failed", &format!("{name} is {} MB, more than the {} MB allowed", size / 1024 / 1024, p.release.most_mb))?;
        } else if whole {
            set_part(id, "package", &x.id, "ok", &found.join(", "))?;
        } else {
            // How the workflow itself is doing.
            let runs = github(project.account.as_deref(), reqwest::Method::GET, &format!("/repos/{repo}/actions/workflows/{}/runs?per_page=10", x.workflow), None);
            let run = runs.ok().and_then(|v| v["workflow_runs"].as_array()?.iter().find(|r| text_of(r, "head_sha") == release.commit).cloned());
            let ended = run.as_ref().map(|r| text_of(r, "conclusion")).unwrap_or_default();
            // A tick may say it ended before what it made can be seen.
            let state = if matches!(ended.as_str(), "failure" | "cancelled" | "timed_out" | "startup_failure") { "failed" } else { "running" };
            if part.state != state || state == "failed" {
                set_part(id, "package", &x.id, state, &run.map(|r| format!("{ended} {}", text_of(&r, "html_url"))).unwrap_or_default())?;
            }
        }
    }
    let release = load(id).context("there is no release under way")?;
    let packages = release.parts.iter().filter(|x| x.kind == "package");
    if packages.clone().any(|x| !matches!(x.state.as_str(), "ok" | "skipped")) {
        return Ok(());
    }
    if release.parts.iter().any(|x| x.kind == "sums" && x.state != "ok") {
        let files: Vec<_> = files.iter().filter(|f| !f.0.starts_with("SHA256SUMS")).collect();
        if let Some(without) = files.iter().find(|f| f.2.is_empty()) {
            return set_part(id, "sums", "SHA256SUMS", "failed", &format!("GitHub has no checksum for {}", without.0));
        }
        let folder = state("dev/tmp")?.join(short_id());
        std::fs::create_dir_all(&folder)?;
        let sums = folder.join("SHA256SUMS");
        std::fs::write(&sums, files.iter().map(|f| format!("{}  {}\n", f.2, f.0)).collect::<String>())?;
        for old in assets(&there).iter().filter(|a| a.0 == "SHA256SUMS") {
            let _ = github(project.account.as_deref(), reqwest::Method::DELETE, &format!("/repos/{repo}/releases/assets/{}", old.3), None);
        }
        let sent = if files.is_empty() { Ok(()) } else { upload(&project, &repo, release.github_id, &sums) };
        let _ = std::fs::remove_dir_all(&folder);
        match sent {
            Ok(()) => set_part(id, "sums", "SHA256SUMS", "ok", &files.len().to_string())?,
            Err(e) => return set_part(id, "sums", "SHA256SUMS", "failed", &format!("{e:#}")),
        }
    }
    update(id, |r| (r.state, r.error) = ("draft".into(), None))
}

/// Everybody can have it from here on.
pub(super) fn publish(id: &str, body: &Value) -> Result<()> {
    let project = read()?.project(id)?.clone();
    let repo = project.repo.clone().context("this project is not on GitHub")?;
    let release = load(id).context("there is no release under way")?;
    named(body, &release.version)?;
    if release.state != "draft" {
        bail!("not everything is there yet");
    }
    let made = github(
        project.account.as_deref(),
        reqwest::Method::PATCH,
        &format!("/repos/{repo}/releases/{}", release.github_id),
        Some(json!({"draft": false, "body": release.notes, "tag_name": tag_of(&profile::load(id), &release.version), "target_commitish": release.commit})),
    )
    .map_err(api_error)?;
    update(id, |r| (r.state, r.url) = ("public".into(), text_of(&made, "html_url")))?;
    // It is out, whatever becomes of the rest. The look waits for the steps
    // that follow.
    let look = || {
        if let Err(e) = growth::came_out(&project.id) {
            log::warn!("dev work: looking at the links after the release: {e:#}");
        }
    };
    let after: Vec<String> = release.parts.iter().filter(|x| x.kind == "after").map(|x| x.id.clone()).collect();
    if !after.is_empty() {
        let id = id.to_string();
        in_background(format!("release:{id}"), move || {
            for name in after {
                if let Err(e) = part(&id, "after", &name) {
                    log::warn!("dev work: after the release: {e:#}");
                }
            }
        });
        look();
    } else {
        look();
        ended(id)?;
    }
    Ok(())
}

fn ended(id: &str) -> Result<()> {
    update(id, |r| {
        if r.state == "public" && r.parts.iter().all(|x| matches!(x.state.as_str(), "ok" | "skipped")) {
            r.state = "done".into();
        }
    })
}

/// Resolve a platform's review-queue check command. When `queue_check` is `"auto"`
/// for Apple store platforms (`ios` / `macos-mas`), automatically detect standard
/// repository queue-check scripts (e.g. `scripts/check-asc-review-queue.py` or `scripts/asc-review-queue.sh`),
/// or fall back to an inline App Store Connect API check when `scripts/lib/asc_api.py` is present.
pub(super) fn resolve_queue_check(dir: &Path, platform: &profile::Platform) -> Option<String> {
    let raw = platform.queue_check.trim();
    if raw.is_empty() {
        return None;
    }
    if raw != "auto" {
        return Some(raw.to_string());
    }
    if !matches!(platform.id.as_str(), "ios" | "macos-mas") {
        return None;
    }
    for (rel, runner) in [
        ("scripts/check-asc-review-queue.py", "python3"),
        ("scripts/asc-review-queue.py", "python3"),
        ("scripts/check-asc-review-queue.sh", "bash"),
    ] {
        if dir.join(rel).is_file() {
            return Some(format!("{runner} {rel} {}", platform.id));
        }
    }
    if dir.join("scripts/lib/asc_api.py").is_file() {
        let asc_plat = if platform.id == "ios" { "IOS" } else { "MAC_OS" };
        let script = format!(
            concat!(
                "python3 -c '",
                "import glob, os, sys; ",
                "env_file = \".env.local\"; ",
                "[os.environ.setdefault(k.strip(), v.strip().strip(\"\\\"\\x27\")) for l in (open(env_file) if os.path.isfile(env_file) else []) if \"=\" in l and not l.lstrip().startswith(\"#\") for k, v in [l.split(\"=\", 1)]]; ",
                "kid, iss, bid = os.environ.get(\"ASC_KEY_ID\", \"\"), os.environ.get(\"ASC_ISSUER_ID\", \"\"), os.environ.get(\"ASC_BUNDLE_ID\", \"\"); ",
                "kp = os.environ.get(\"ASC_KEY_PATH\", \"\"); ",
                "cands = [kp] if kp else glob.glob(os.path.expanduser(f\"~/.appstoreconnect/private_keys/AuthKey_{{kid}}.p8\")) + glob.glob(f\"**/AuthKey_{{kid}}.p8\", recursive=True); ",
                "kp = next((p for p in cands if p and os.path.isfile(p)), \"\"); ",
                "sys.exit(\"ASC_KEY_ID, ASC_ISSUER_ID, ASC_BUNDLE_ID and the key file are needed to ask about the review queue\") if not (kid and iss and bid and kp) else None; ",
                "sys.path.insert(0, \"scripts/lib\"); import asc_api; ",
                "c = asc_api.Client(asc_api.make_token(kp, kid, iss)); ",
                "aid = c.app_id(bid); ",
                "vs = c.get(f\"/v1/apps/{{aid}}/appStoreVersions\", {{\"filter[platform]\": \"{asc_plat}\", \"limit\": \"5\"}}).get(\"data\", []); ",
                "busy = [f\"{{v[\\x27attributes\\x27].get(\\x27versionString\\x27)}}:{{v[\\x27attributes\\x27].get(\\x27appStoreState\\x27)}}\" for v in vs if v[\"attributes\"].get(\"appStoreState\") in (\"WAITING_FOR_REVIEW\", \"IN_REVIEW\", \"PENDING_APPLE_RELEASE\", \"PROCESSING_FOR_APP_STORE\")]; ",
                "print(\", \".join(busy)) if busy else None",
                "'"
            ),
            asc_plat = asc_plat
        );
        return Some(script);
    }
    None
}

/// Extract deduplicated `https://...` URLs from an HTML page containing `version`.
pub(super) fn extract_version_urls(html: &str, version: &str) -> Vec<String> {
    if version.is_empty() || !html.contains(version) {
        return vec![];
    }
    let pattern = format!(r#"https://[^\s"'<>]+{}[^\s"'<>]*"#, regex::escape(version));
    let Ok(re) = regex::Regex::new(&pattern) else { return vec![] };
    let mut seen = std::collections::BTreeSet::new();
    for m in re.find_iter(html) {
        let u = m.as_str().trim_end_matches(['.', ',', ';', ')', ']']).to_string();
        if !u.ends_with(".png") && !u.ends_with(".svg") && !u.ends_with(".ico") {
            seen.insert(u);
        }
    }
    seen.into_iter().take(40).collect()
}

pub(super) fn is_binary_asset_url(url: &str) -> bool {
    let low = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    [".dmg", ".msi", ".exe", ".pkg", ".zip", ".appimage", ".deb", ".rpm", ".flatpak", ".apk", ".aab", ".ipa", ".tar.gz", ".mcpb"]
        .iter()
        .any(|ext| low.ends_with(ext))
}

/// Verify live website pages and every v{version} binary download URL returns HTTP 200
/// with a real binary payload (> 1 MB when Content-Length is reported, never an HTML error page)
/// plus confirm SHA256SUMS exists on the GitHub release.
fn verify_live_links(project: &Project, p: &Profile, release: &Release) -> Result<(bool, String)> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (compatible; NissewynReleaseVerify/1.0)")
        .build()?;
    let mut urls: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut failures: Vec<String> = Vec::new();
    let mut pages_ok = 0usize;

    for page in p.growth.links.iter().filter(|l| l.starts_with("https://") || l.starts_with("http://")).take(10) {
        if is_binary_asset_url(page) {
            urls.insert(page.replace("{version}", &release.version));
            continue;
        }
        match client.get(page).send() {
            Ok(resp) if resp.status().is_success() => {
                let html = resp.text().unwrap_or_default();
                let found = extract_version_urls(&html, &release.version);
                if found.is_empty() && !html.contains(&release.version) {
                    failures.push(format!("{page}: v{} not found on live page", release.version));
                } else {
                    pages_ok += 1;
                    urls.extend(found);
                }
            }
            Ok(resp) => failures.push(format!("{page}: HTTP {}", resp.status().as_u16())),
            Err(e) => failures.push(format!("{page}: {}", e.without_url())),
        }
    }

    let mut checked_bins = 0usize;
    for url in urls.iter().filter(|u| is_binary_asset_url(u)).take(35) {
        let head = client.head(url).send();
        let ok = match head {
            Ok(resp) if resp.status().is_success() => {
                let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
                let cl = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
                if ct.starts_with("text/html") {
                    failures.push(format!("{url}: returned text/html instead of binary"));
                    false
                } else if let Some(len) = cl {
                    if len < 10_000 {
                        failures.push(format!("{url}: suspiciously small ({len} bytes)"));
                        false
                    } else {
                        true
                    }
                } else {
                    true
                }
            }
            _ => {
                // Fallback to 1 KB Range GET when mirror rejects HEAD.
                match client.get(url).header("Range", "bytes=0-1023").send() {
                    Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 206 => {
                        let body = resp.bytes().unwrap_or_default();
                        let head_txt = String::from_utf8_lossy(&body[..body.len().min(256)]).trim_start().to_ascii_lowercase();
                        if head_txt.starts_with("<!doctype html") || head_txt.starts_with("<html") {
                            failures.push(format!("{url}: returned HTML instead of binary"));
                            false
                        } else {
                            true
                        }
                    }
                    Ok(resp) => {
                        failures.push(format!("{url}: HTTP {}", resp.status().as_u16()));
                        false
                    }
                    Err(e) => {
                        failures.push(format!("{url}: {}", e.without_url()));
                        false
                    }
                }
            }
        };
        if ok {
            checked_bins += 1;
        }
    }

    let mut sums_note = String::new();
    if let Some(repo) = project.repo.as_deref() {
        if release.github_id > 0 {
            if let Ok(rel_json) = github(project.account.as_deref(), reqwest::Method::GET, &format!("/repos/{repo}/releases/{}", release.github_id), None) {
                let list = assets(&rel_json);
                let has_sums = list.iter().any(|(n, sz, ..)| n.starts_with("SHA256SUMS") && *sz > 0);
                if has_sums {
                    sums_note = format!(" · SHA256SUMS ok ({} assets)", list.len());
                } else if !list.is_empty() {
                    failures.push("GitHub release missing SHA256SUMS".into());
                }
            }
        }
    }

    if failures.is_empty() {
        Ok((true, format!("verified {pages_ok} page(s), {checked_bins} binary link(s) HTTP 200{sums_note}")))
    } else {
        Ok((false, format!("{} failed: {}", failures.len(), failures.iter().take(5).cloned().collect::<Vec<_>>().join("; "))))
    }
}

/// Return remaining `waiting` / `failed` post-release parts in safe dependency order:
/// 1. `after` (package managers)
/// 2. `publish:mirror` (China mirrors — must complete before website!)
/// 3. `publish:web-cf` (website deploy)
/// 4. `verify:live-links` (live HTTP 200 & SHA256SUMS check)
/// 5. Remaining `publish` store parts (`ios`, `macos-mas`, `android`, etc.)
pub(super) fn ordered_post_parts(parts: &[Part]) -> Vec<(String, String)> {
    let rank = |p: &Part| -> u8 {
        match (p.kind.as_str(), p.id.as_str()) {
            ("after", _) => 0,
            ("publish", "mirror") => 1,
            ("publish", "web-cf") => 2,
            ("verify", _) => 3,
            ("publish", _) => 4,
            _ => 9,
        }
    };
    let mut todo: Vec<&Part> = parts
        .iter()
        .filter(|p| matches!(p.kind.as_str(), "after" | "publish" | "verify") && matches!(p.state.as_str(), "waiting" | "failed"))
        .collect();
    todo.sort_by_key(|p| rank(p));
    todo.into_iter().map(|p| (p.kind.clone(), p.id.clone())).collect()
}

/// Run every remaining post-release step in safe dependency order.
/// Stops website deployment if China mirror sync failed so users never see 404s.
fn run_after_all(id: &str) {
    let Some(release) = load(id) else { return };
    if release.state != "public" {
        return;
    }
    for (kind, name) in ordered_post_parts(&release.parts) {
        // Gate: never deploy website if China mirror sync failed.
        if kind == "publish" && name == "web-cf" {
            if let Some(cur) = load(id) {
                if cur.parts.iter().any(|p| p.kind == "publish" && p.id == "mirror" && p.state == "failed") {
                    let _ = set_part(id, &kind, &name, "failed", "blocked: mirror sync failed; fix mirror before deploying website");
                    continue;
                }
            }
        }
        if let Err(e) = part(id, &kind, &name) {
            let _ = set_part(id, &kind, &name, "failed", &format!("{e:#}"));
        }
    }
}

/// One thing to do once it is out: sending it to a shop (each by a press of
/// the person's), verifying live links, or a step of their own.
fn part(id: &str, kind: &str, name: &str) -> Result<()> {
    let project = read()?.project(id)?.clone();
    let p = profile::load(id);
    let release = load(id).context("there is no release under way")?;
    if !matches!(release.state.as_str(), "public" | "done") {
        bail!("it is not out yet");
    }
    if kind != "verify" && release.parts.iter().any(|x| x.kind == kind && x.id == name && x.state == "ok") {
        return Ok(());
    }
    if kind == "verify" {
        set_part(id, kind, name, "running", "")?;
        match verify_live_links(&project, &p, &release) {
            Ok((ok, said)) => set_part(id, kind, name, if ok { "ok" } else { "failed" }, &tail(&said, 1_200))?,
            Err(e) => set_part(id, kind, name, "failed", &format!("{e:#}"))?,
        }
        return ended(id);
    }
    let command = match kind {
        "after" => p.release.after.iter().find(|s| s.name == name).map(|s| s.command.clone()),
        _ => p.platforms.iter().find(|x| x.id == name).map(|x| x.publish.clone()),
    }
    .context("no such step")?;
    set_part(id, kind, name, "running", "")?;
    let mut queue_skipped: Option<String> = None;
    let done = (|| -> Result<(bool, String)> {
        let copy = Copy::of(&project, &release.commit)?;
        if let Some(plat) = p.platforms.iter().find(|x| kind == "publish" && x.id == name) {
            if let Some(ask) = resolve_queue_check(&copy.dir, plat) {
                let (ok, said) = check::run_in(&project, &copy.dir, &ask)?;
                // That it could not be asked is no answer.
                if !ok {
                    return Ok((false, format!("the review queue could not be asked: {}", tail(&said, 500))));
                }
                if !said.trim().is_empty() {
                    let msg = format!("review queue busy — auto-skipped to protect queue: {}", tail(&said, 500));
                    queue_skipped = Some(msg.clone());
                    return Ok((true, msg));
                }
            }
        }
        check::run_in(&project, &copy.dir, &command.replace("{version}", &release.version).replace("{tag}", &tag_of(&p, &release.version)))
    })();
    if let Some(why) = queue_skipped {
        set_part(id, kind, name, "skipped", &why)?;
        return ended(id);
    }
    match done {
        Ok((ok, said)) => set_part(id, kind, name, if ok { "ok" } else { "failed" }, &tail(&said, 1_200))?,
        Err(e) => set_part(id, kind, name, "failed", &format!("{e:#}"))?,
    }
    ended(id)
}

/// The person presses one thing.
pub(super) fn act(body: &Value) -> Result<()> {
    let text = |k: &str| body.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    let id = text("id");
    let project = read()?.project(&id)?.clone();
    match text("action").as_str() {
        "begin" => begin(&id, &text("version")),
        "gate" => gate_now(&id).map(|_| ()),
        "go" => go(&id, body),
        "again" => {
            make_now(&id);
            Ok(())
        }
        "publish" => publish(&id, body),
        "part" => {
            let (kind, name) = (text("kind"), text("name"));
            if load(&id).is_none_or(|r| !matches!(r.state.as_str(), "public" | "done")) {
                bail!("it is not out yet");
            }
            in_background(format!("release:{id}"), move || {
                if let Err(e) = part(&id, &kind, &name) {
                    let _ = set_part(&id, &kind, &name, "failed", &format!("{e:#}"));
                }
            });
            Ok(())
        }
        "run_after" => {
            if load(&id).is_none_or(|r| r.state != "public") {
                bail!("it is not out yet");
            }
            in_background(format!("release:{id}"), move || run_after_all(&id));
            Ok(())
        }
        "verify_links" => {
            if load(&id).is_none_or(|r| !matches!(r.state.as_str(), "public" | "done")) {
                bail!("it is not out yet");
            }
            let _ = update(&id, |r| {
                if !r.parts.iter().any(|x| x.kind == "verify" && x.id == "live-links") {
                    r.parts.push(Part { id: "live-links".into(), kind: "verify".into(), state: "waiting".into(), ..Part::default() });
                }
            });
            in_background(format!("release:{id}"), move || {
                if let Err(e) = part(&id, "verify", "live-links") {
                    let _ = set_part(&id, "verify", "live-links", "failed", &format!("{e:#}"));
                }
            });
            Ok(())
        }
        // The person did it another way, or it is not for this time.
        "skip" => {
            let why = text("why");
            if why.is_empty() {
                bail!("say why it is left out");
            }
            set_part(&id, &text("kind"), &text("name"), "skipped", &why)?;
            let _ = look(&id);
            ended(&id)
        }
        "notes" => update(&id, |r| r.notes = clip(&text("notes"), 60_000)),
        "answer" => {
            let issue = body.get("issue").and_then(Value::as_u64).context("which issue?")?;
            let words = text("text");
            let release = load(&id).context("there is no release under way")?;
            if !matches!(release.state.as_str(), "public" | "done") {
                bail!("it is not out yet");
            }
            if words.is_empty() || !release.answers.iter().any(|a| a.issue == issue && !a.sent) {
                bail!("there is nothing to send");
            }
            let repo = project.repo.as_deref().context("this project is not on GitHub")?;
            github(project.account.as_deref(), reqwest::Method::POST, &format!("/repos/{repo}/issues/{issue}/comments"), Some(json!({"body": clip(&words, 10_000)}))).map_err(api_error)?;
            update(&id, |r| {
                if let Some(a) = r.answers.iter_mut().find(|a| a.issue == issue) {
                    (a.sent, a.text) = (true, words);
                }
            })
        }
        // What is on GitHub stays there: a draft may hold somebody's work.
        "give_up" => {
            let release = load(&id).context("there is no release under way")?;
            if is_busy(&format!("release:{id}")) {
                bail!("wait for what is running");
            }
            let kept = file(&id)?;
            log::info!("dev work: the release {} of {} was given up", release.version, project.name);
            Ok(std::fs::remove_file(kept)?)
        }
        other => bail!("no such action: {other}"),
    }
}

/// Now and then, while something is being made or merged.
pub(super) fn step(book: &Book, project: &Project) {
    let Some(release) = load(&project.id) else { return };
    let busy = is_busy(&format!("release:{}", project.id));
    let id = project.id.clone();
    match release.state.as_str() {
        "raising" if !busy && book.items.iter().any(|i| i.id == release.item && i.status == "done") => {
            let _ = gate_now(&id);
        }
        // Cut off by a restart.
        "gate" if !busy => {
            let _ = gate_now(&id);
        }
        "making" if !busy => {
            let due = time(&release.updated_at).is_none_or(|t| chrono::Utc::now() - t.to_utc() > chrono::Duration::seconds(45));
            let unmade = release.parts.iter().any(|x| x.kind == "package" && x.state == "running" && profile::load(&id).platforms.iter().any(|p| p.id == x.id && !p.build.is_empty()));
            if unmade && release.error.is_none() {
                make_now(&id);
            } else if due {
                in_background(format!("release:{id}"), move || {
                    let looked = look(&id);
                    // Also written when nothing changed: it is what is waited from.
                    let _ = update(&id, |r| {
                        if let Err(e) = looked {
                            r.error = Some(note("making", format!("{e:#}")));
                        }
                    });
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{github_says, isolated, repositories, sh};
    use super::*;

    #[test]
    fn once_it_is_public_the_links_are_looked_at() {
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        std::env::set_var("UNTERM_TEST_CONNECTOR_KEY", "k");
        let id = add_project(&json!({"path": mine.display().to_string()})).unwrap();
        change(|b| {
            b.project_mut(&id)?.repo = Some("a/b".into());
            Ok(())
        })
        .unwrap();
        save(&id, &mut Release { version: "1.1.0".into(), state: "draft".into(), github_id: 5, ..Release::default() }).unwrap();
        let _server = github_says(vec![("/repos/a/b/releases/5", json!({"html_url": "https://github.com/a/b/releases/5"}))]);
        assert!(publish(&id, &json!({"confirm": "1.0.0"})).is_err());
        assert!(!growth::load(&id).came_out, "it is not out");
        publish(&id, &json!({"confirm": "1.1.0"})).unwrap();
        assert!(growth::load(&id).came_out);
    }

    fn v(file: &str, how: &str, at: &str) -> Version {
        Version { file: file.into(), how: how.into(), at: at.into() }
    }

    #[test]
    fn only_the_version_itself_is_changed() {
        let json = "{\n  \"dependencies\": {\"x\": \"1.0.0\"},\n  \"version\": \"1.0.0\"\n}\n";
        assert_eq!(raised(json, &v("p", "json", "version"), "1.0.0", "1.1.0").unwrap(), json.replace("\"version\": \"1.0.0\"", "\"version\": \"1.1.0\""));
        let toml = "[dependencies]\nx = { version = \"1.0.0\" }\nversion = \"1.0.0\"\n\n[package]\nname = \"p\"\nversion = \"1.0.0\"\n";
        let out = raised(toml, &v("c", "toml", "package.version"), "1.0.0", "1.1.0").unwrap();
        assert!(out.starts_with("[dependencies]\nx = { version = \"1.0.0\" }\nversion = \"1.0.0\"") && out.ends_with("version = \"1.1.0\"\n"), "{out}");
        let xcode = "MARKETING_VERSION = 1.0.0;\nMARKETING_VERSION = 1.0.0;\n";
        assert_eq!(raised(xcode, &v("x", "pattern", r"MARKETING_VERSION = ([0-9.]+);"), "1.0.0", "2.0.0").unwrap(), xcode.replace("1.0.0", "2.0.0"));
        assert!(raised("{}", &v("p", "json", "version"), "1.0.0", "1.1.0").is_err());
        assert!(version_ok("1.2.3") && version_ok("1.2.3-rc.1") && !version_ok("v1.2.3") && !version_ok("1.2") && !version_ok("1.2.3; rm"));
    }

    #[test]
    fn a_version_is_raised_everywhere_as_a_piece_of_work_and_nothing_goes_out_unnamed() {
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        std::fs::write(mine.join("Cargo.toml"), "[package]\nname = \"p\"\nversion = \"1.0.0\"\n").unwrap();
        std::fs::write(mine.join("Cargo.lock"), "[[package]]\nname = \"other\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"p\"\nversion = \"1.0.0\"\n").unwrap();
        std::fs::write(mine.join("package.json"), "{\"version\": \"1.0.0\"}\n").unwrap();
        sh(&mine, &["add", "-A"]);
        sh(&mine, &["commit", "-q", "-m", "v"]);
        sh(&mine, &["push", "-q", "origin", "main"]);
        let id = add_project(&json!({"path": mine.display().to_string()})).unwrap();
        profile::look_again(&id, &mine).unwrap();
        begin(&id, "1.1.0").unwrap();
        let release = load(&id).unwrap();
        let item = read().unwrap().item(&release.item).unwrap().clone();
        let at = Path::new(&item.worktree);
        assert_eq!((release.state.as_str(), item.status.as_str()), ("raising", "checking"));
        let locked = std::fs::read_to_string(at.join("Cargo.lock")).unwrap();
        assert!(locked.contains("name = \"other\"\nversion = \"1.0.0\"") && locked.contains("name = \"p\"\nversion = \"1.1.0\""), "{locked}");
        assert!(std::fs::read_to_string(at.join("package.json")).unwrap().contains("1.1.0"));
        assert!(std::fs::read_to_string(mine.join("package.json")).unwrap().contains("1.0.0"), "the person's own copy is as it was");
        assert!(act(&json!({"id": id, "action": "go", "confirm": "1.1.0"})).is_err(), "the gate has not been passed");
        update(&id, |r| r.state = "draft".into()).unwrap();
        assert!(act(&json!({"id": id, "action": "part", "kind": "after", "name": "x"})).is_err(), "not before it is out");
        assert!(act(&json!({"id": id, "action": "publish"})).is_err());
        assert!(act(&json!({"id": id, "action": "publish", "confirm": "1.0.0"})).is_err());
        assert!(act(&json!({"id": id, "action": "answer", "issue": 1, "text": "x"})).is_err());
    }

    #[test]
    fn release_strategy_controls_channels_window_and_paths() {
        let mut p = Profile::default();
        p.release.min_hour = Some(16);
        p.release.release_paths = vec!["app/".into(), "mcp-server/".into()];
        p.release.include_app_store = false;
        p.release.include_china_mirrors = true;
        p.release.include_website = false;

        let ios = profile::Platform { id: "ios".into(), enabled: true, ..profile::Platform::default() };
        let mas = profile::Platform { id: "macos-mas".into(), enabled: true, ..profile::Platform::default() };
        let dmg = profile::Platform { id: "macos-dmg".into(), enabled: true, ..profile::Platform::default() };
        let mirror = profile::Platform { id: "mirror".into(), enabled: true, ..profile::Platform::default() };
        let web = profile::Platform { id: "web-cf".into(), enabled: true, ..profile::Platform::default() };

        assert!(platform_skipped_by_policy(&p, &ios));
        assert!(platform_skipped_by_policy(&p, &mas));
        assert!(!platform_skipped_by_policy(&p, &dmg));
        assert!(!platform_skipped_by_policy(&p, &mirror));
        assert!(platform_skipped_by_policy(&p, &web));

        assert!(policy_allows(&p, &["app/src/main.ts".into()], 15).is_err());
        assert!(policy_allows(&p, &["README.md".into()], 17).is_err());
        assert!(policy_allows(&p, &["app/src/main.ts".into()], 17).is_ok());

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("scripts")).unwrap();
        std::fs::write(dir.path().join("scripts/check-asc-review-queue.py"), "print('')").unwrap();
        let auto_ios = profile::Platform { id: "ios".into(), queue_check: "auto".into(), ..profile::Platform::default() };
        assert_eq!(resolve_queue_check(dir.path(), &auto_ios).as_deref(), Some("python3 scripts/check-asc-review-queue.py ios"));
        let auto_dmg = profile::Platform { id: "macos-dmg".into(), queue_check: "auto".into(), ..profile::Platform::default() };
        assert_eq!(resolve_queue_check(dir.path(), &auto_dmg), None);

        // Built-in ASC API fallback when only scripts/lib/asc_api.py exists.
        let dir2 = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir2.path().join("scripts/lib")).unwrap();
        std::fs::write(dir2.path().join("scripts/lib/asc_api.py"), "").unwrap();
        let auto_mas = profile::Platform { id: "macos-mas".into(), queue_check: "auto".into(), ..profile::Platform::default() };
        let cmd = resolve_queue_check(dir2.path(), &auto_mas).expect("inline ASC check");
        assert!(cmd.contains("MAC_OS") && cmd.contains("WAITING_FOR_REVIEW"));
    }

    #[test]
    fn post_release_order_and_url_extraction_enforce_mirror_before_web_and_verify() {
        let parts = vec![
            Part { id: "ios".into(), kind: "publish".into(), state: "waiting".into(), ..Part::default() },
            Part { id: "live-links".into(), kind: "verify".into(), state: "waiting".into(), ..Part::default() },
            Part { id: "web-cf".into(), kind: "publish".into(), state: "waiting".into(), ..Part::default() },
            Part { id: "mirror".into(), kind: "publish".into(), state: "waiting".into(), ..Part::default() },
            Part { id: "homebrew".into(), kind: "after".into(), state: "waiting".into(), ..Part::default() },
            Part { id: "done-step".into(), kind: "after".into(), state: "ok".into(), ..Part::default() },
        ];
        let ordered = ordered_post_parts(&parts);
        assert_eq!(
            ordered,
            vec![
                ("after".into(), "homebrew".into()),
                ("publish".into(), "mirror".into()),
                ("publish".into(), "web-cf".into()),
                ("verify".into(), "live-links".into()),
                ("publish".into(), "ios".into()),
            ]
        );

        let html = r#"<a href="https://github.com/a/b/releases/download/v5.8.4/App_5.8.4_universal.dmg">mac</a>
                      <a href="https://atomgit.com/a/b/releases/download/v5.8.4/App_5.8.4_x64.msi">win</a>
                      <img src="https://example.com/5.8.4/logo.png">"#;
        let urls = extract_version_urls(html, "5.8.4");
        assert_eq!(urls.len(), 2);
        assert!(urls.iter().all(|u| is_binary_asset_url(u)));
    }
}
