//! What a project is and what "finished" means for it: its kinds, the places
//! its version is written, the platforms it goes to, its languages, and the
//! checks each change and each release has to pass. Found out from its files,
//! corrected by the person, and kept here, not in their repository.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{git, lock, note, state, verify, Note};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub schema_version: String,
    /// tauri | rust | node | web | ios | android | python | go | mcp | cli | game
    pub kinds: Vec<String>,
    /// Parts of one repository, each with its own folder.
    pub components: Vec<Component>,
    /// Other projects a change here may ask something of.
    pub companions: Vec<Companion>,
    pub versions: Vec<Version>,
    pub platforms: Vec<Platform>,
    pub i18n: Languages,
    /// Ways in besides its interface that the person wants it to have:
    /// mcp | cli | api. None unless they say so.
    pub ways_in: Vec<String>,
    pub gates: Vec<Gate>,
    pub hosts: Vec<verify::Host>,
    /// Certificates and the like, and when each runs out.
    pub expiries: Vec<Expiry>,
    /// Checks the person let go, and why.
    pub exempt: BTreeMap<String, String>,
    pub release: Release,
    pub growth: Growth,
    /// What an imported configuration said that nothing here reads.
    pub not_used: Vec<String>,
    pub looked_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Component {
    pub name: String,
    pub path: String,
    pub kind: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Companion {
    pub name: String,
    /// Files here that concern it.
    pub paths: Vec<String>,
    /// What to see to there.
    pub what: String,
}

/// One place a version is written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    pub file: String,
    /// json | toml | pattern
    pub how: String,
    /// `version`, `package.version`; or a pattern with one group.
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Platform {
    pub id: String,
    pub enabled: bool,
    pub paused: bool,
    /// A command that makes it here; or else
    pub build: String,
    /// the workflow that makes it on GitHub.
    pub workflow: String,
    /// The files it comes to: for a command, where they lie; for a workflow,
    /// what they are called in the release. `*` stands for anything.
    pub files: Vec<String>,
    /// Names only. The values are the workflow's own secrets.
    #[serde(alias = "secretsRequired")]
    pub secrets: Vec<String>,
    /// Sends it to its shop or registry, once the release is out.
    pub publish: String,
    pub checksum: bool,
    /// Prints something when an earlier version is still being looked at by
    /// the shop: then nothing is sent.
    #[serde(alias = "respectReviewQueue")]
    pub queue_check: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Languages {
    #[serde(alias = "sourceLocale")]
    pub source: String,
    #[serde(alias = "targetLocales")]
    pub targets: Vec<String>,
    /// Folders of `en.json`, `de.json` … or `en/…json`, `de/…json`.
    pub folders: Vec<String>,
    /// Prints what is missing, for texts kept in some other way.
    pub command: String,
    /// Other places the same words are in.
    pub ripple: Vec<String>,
    pub rtl: bool,
    /// block | warn | off
    pub missing: String,
}

impl Default for Languages {
    fn default() -> Self {
        Self { source: "en".into(), targets: vec![], folders: vec![], command: String::new(), ripple: vec![], rtl: false, missing: "block".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gate {
    pub name: String,
    pub command: String,
    /// change: each change. release: before a release only.
    pub stage: String,
    pub required: bool,
}

impl Default for Gate {
    fn default() -> Self {
        Self { name: String::new(), command: String::new(), stage: "change".into(), required: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Expiry {
    pub name: String,
    /// `2027-03-01`
    pub on: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag: String,
    /// The workflow starts from the tag, so the tag comes first.
    pub tag_first: bool,
    /// Largest a package may be, in megabytes. Nought: no limit.
    pub most_mb: u64,
    /// Who makes a version ready: agent | me. Empty: as the access is.
    pub prepare: String,
    /// patch | minor | manual
    pub bump_type: String,
    /// Only cut a release when commits touched `release_paths` (if set).
    pub require_new_commits: bool,
    /// Earliest local hour (0..=23) to cut a release; None = any time.
    pub min_hour: Option<u8>,
    /// Repo relative paths that qualify for a new release (e.g. `app/`, `mcp-server/`).
    pub release_paths: Vec<String>,
    /// Whether to submit Apple stores (`ios`, `macos-mas`) during a release.
    pub include_app_store: bool,
    /// Whether to sync China mirrors (`mirror`) during a release.
    pub include_china_mirrors: bool,
    /// Whether to update the website (`web-cf`) after a release.
    pub include_website: bool,
    /// Each on its own, and again on its own when it fails.
    pub after: Vec<Step>,
}

impl Default for Release {
    fn default() -> Self {
        Self {
            tag: "v{version}".into(),
            tag_first: false,
            most_mb: 0,
            prepare: String::new(),
            bump_type: "patch".into(),
            require_new_commits: true,
            min_hour: None,
            release_paths: vec![],
            include_app_store: false,
            include_china_mirrors: false,
            include_website: false,
            after: vec![],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub name: String,
    pub command: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Growth {
    /// Pages and downloads that have to answer.
    pub links: Vec<String>,
    /// Competitors' GitHub repositories, feeds and pages.
    pub watch: Vec<String>,
    /// What it is about, for texts.
    pub about: String,
    /// Folder of the shops' texts.
    pub store: String,
    /// Relative path to an SEO/GEO topic queue JSON file (e.g. `web/seo-geo-queue.json`).
    pub seo_queue: String,
    /// Optional read-only analytics command (e.g. Cloudflare D1 query).
    pub analytics_cmd: String,
    /// Optional OG share image generator script (e.g. `node web/scripts/generate-og-images.mjs`).
    pub og_script: String,
}

fn path(id: &str) -> Result<PathBuf> {
    Ok(state("dev/projects")?.join(format!("{id}.json")))
}

pub(super) fn load(id: &str) -> Profile {
    path(id).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| read_saved(&t).map_err(|e| log::warn!("dev work: the profile of {id} cannot be read: {e}")).ok()).unwrap_or_default()
}

/// One saved before shops, mirrors and the website had switches of their own:
/// what was switched on by itself then stays on.
fn read_saved(text: &str) -> Result<Profile> {
    let raw: Value = serde_json::from_str(text)?;
    let mut p: Profile = serde_json::from_value(raw.clone())?;
    let on = |ids: &[&str]| p.platforms.iter().any(|x| x.enabled && ids.contains(&x.id.as_str()));
    let (shops, mirror, web) = (on(&["ios", "macos-mas"]), on(&["mirror"]), on(&["web-cf"]));
    for (key, to, was) in [
        ("include_app_store", &mut p.release.include_app_store, shops),
        ("include_china_mirrors", &mut p.release.include_china_mirrors, mirror),
        ("include_website", &mut p.release.include_website, web),
    ] {
        if raw["release"][key].is_null() {
            *to = was;
        }
    }
    Ok(p)
}

pub(super) fn save(id: &str, profile: &Profile) -> Result<()> {
    check(profile)?;
    let _guard = lock();
    let path = path(id)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(profile)?)?;
    std::fs::rename(temp, path)?;
    Ok(())
}

pub(super) fn forget(id: &str) {
    for end in ["json", "pulls.json", "health.json", "release.json", "growth.json", "online.json"] {
        if let Ok(dir) = state("dev/projects") {
            let _ = std::fs::remove_file(dir.join(format!("{id}.{end}")));
        }
    }
}

/// A path inside the project.
fn inside(path: &str) -> bool {
    !path.is_empty() && !path.starts_with(['/', '\\', '-']) && !path.contains(':') && !path.split(['/', '\\']).any(|p| p == "..")
}

fn check(p: &Profile) -> Result<()> {
    for v in &p.versions {
        if !inside(&v.file) {
            bail!("not a file of the project: {}", v.file);
        }
        if v.how == "pattern" && !regex::Regex::new(&v.at).is_ok_and(|r| r.captures_len() == 2) {
            bail!("a pattern needs one group for the version: {}", v.at);
        }
    }
    for folder in p.i18n.folders.iter().chain(&p.i18n.ripple).chain(p.components.iter().map(|c| &c.path)) {
        if !inside(folder) {
            bail!("not a folder of the project: {folder}");
        }
    }
    if let Some(other) = p.ways_in.iter().find(|w| !["mcp", "cli", "api"].contains(&w.as_str())) {
        bail!("not a way in: {other}");
    }
    for host in &p.hosts {
        if !verify::address_ok(&host.ssh) || host.command.trim().is_empty() {
            bail!("a computer needs an SSH address and a command: {}", host.name);
        }
    }
    for e in &p.expiries {
        chrono::NaiveDate::parse_from_str(&e.on, "%Y-%m-%d").with_context(|| format!("not a date: {}", e.on))?;
    }
    if !p.release.tag.contains("{version}") {
        bail!("the tag needs {{version}} in it");
    }
    if !matches!(p.release.bump_type.as_str(), "" | "patch" | "minor" | "manual") {
        bail!("invalid release bump_type: {}", p.release.bump_type);
    }
    if !matches!(p.release.prepare.as_str(), "" | "agent" | "me") {
        bail!("prepare: {}?", p.release.prepare);
    }
    if p.release.min_hour.is_some_and(|h| h > 23) {
        bail!("release min_hour must be 0..=23");
    }
    for rp in &p.release.release_paths {
        if !inside(rp) {
            bail!("not a path of the project: {rp}");
        }
    }
    if p.exempt.values().any(|why| why.trim().is_empty()) {
        bail!("say why a check does not count");
    }
    // Somebody will paste a key where its name goes.
    if serde_json::to_string(p)?.split(['"', ' ']).any(super::guard::looks_like_key) {
        bail!("there is a key in here: only its name belongs in the settings, the key itself in your secrets");
    }
    Ok(())
}

// ---- finding out ----------------------------------------------------------

fn read(dir: &Path, file: &str) -> String {
    let path = dir.join(file);
    if std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 2_000_000) {
        return std::fs::read_to_string(path).unwrap_or_default();
    }
    String::new()
}

/// Somebody else's code kept along, build output, examples: not the project.
fn aside(path: &str) -> bool {
    path.split('/').any(|p| matches!(p, "node_modules" | "vendor" | "third_party" | "target" | "dist" | "examples" | "fixtures" | "tests" | "test" | "testdata"))
}

pub(super) const PLATFORMS: &[&str] = &[
    "macos-dmg", "macos-mas", "windows-msi", "windows-msix", "winget", "scoop", "linux-deb", "linux-appimage", "linux-rpm", "flatpak", "aur",
    "ios", "android", "web-cf", "web-gh", "npm", "crates", "pypi", "brew", "docker", "mcp-registry", "mirror",
];

pub(super) struct Found {
    pub profile: Profile,
    pub test: String,
    pub ci: Vec<String>,
}

/// What the project's own files say. Nothing of it is run.
pub(super) fn detect(dir: &Path) -> Result<Found> {
    let listed = git(dir, &["ls-files", "-z"])?;
    let files: Vec<&str> = listed.split('\0').filter(|f| !f.is_empty()).collect();
    let own: Vec<&str> = files.iter().copied().filter(|f| !aside(f)).collect();
    let named = |name: &str| own.iter().copied().filter(|f| f.rsplit('/').next() == Some(name)).collect::<Vec<_>>();
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    let mut p = Profile { schema_version: "dev_profile.v0".into(), looked_at: super::now(), ..Profile::default() };
    let mut platforms: BTreeSet<&str> = BTreeSet::new();
    let mut version = |file: &str, how: &str, at: &str| p.versions.push(Version { file: file.into(), how: how.into(), at: at.into() });

    for f in named("Cargo.toml") {
        let text = read(dir, f);
        let Ok(cargo) = toml::from_str::<toml::Value>(&text) else { continue };
        kinds.insert("rust");
        for at in ["workspace.package.version", "package.version"] {
            if at.split('.').try_fold(&cargo, |v, k| v.get(k)).is_some_and(|v| v.is_str()) {
                version(f, "toml", at);
            }
        }
        if !f.contains('/') && cargo.get("package").is_some() && cargo.get("package").and_then(|c| c.get("publish")).and_then(|c| c.as_bool()) != Some(false) && cargo.get("lib").is_some() {
            platforms.insert("crates");
        }
    }
    let mut test = String::new();
    for f in named("package.json") {
        let Ok(package) = serde_json::from_str::<Value>(&read(dir, f)) else { continue };
        kinds.insert("node");
        if package["version"].is_string() {
            version(f, "json", "version");
        }
        let words = package.to_string();
        if ["\"react\"", "\"vue\"", "\"svelte\"", "\"next\"", "\"vite\"", "\"astro\""].iter().any(|w| words.contains(w)) {
            kinds.insert("web");
        }
        if words.contains("modelcontextprotocol") {
            kinds.insert("mcp");
        }
        if package["bin"].is_object() || package["bin"].is_string() {
            kinds.insert("cli");
        }
        if package["private"] != true && package["name"].is_string() {
            platforms.insert("npm");
        }
        if f == "package.json" {
            let has = |s: &str| package["scripts"][s].as_str().is_some_and(|t| !t.contains("no test specified"));
            let with = if files.contains(&"pnpm-lock.yaml") { "pnpm" } else if files.contains(&"yarn.lock") { "yarn" } else { "npm" };
            if has("test") {
                test = format!("{with} test");
            }
            for (script, name) in [("lint", "lint"), ("typecheck", "types"), ("type-check", "types")] {
                if has(script) {
                    p.gates.push(Gate { name: name.into(), command: format!("{with} run {script}"), required: false, ..Gate::default() });
                }
            }
        }
    }
    if test.is_empty() {
        let pkg_files = named("package.json");
        let sub = pkg_files
            .iter()
            .copied()
            .find(|f| *f == "app/package.json")
            .or_else(|| pkg_files.first().copied().filter(|f| pkg_files.len() == 1 && f.contains('/')));
        if let Some(f) = sub {
            if let Ok(package) = serde_json::from_str::<Value>(&read(dir, f)) {
                let folder = f.rsplit_once('/').map_or("", |(d, _)| d);
                let has = |s: &str| package["scripts"][s].as_str().is_some_and(|t| !t.contains("no test specified"));
                let with = if files.contains(&format!("{folder}/pnpm-lock.yaml").as_str()) {
                    "pnpm"
                } else if files.contains(&format!("{folder}/yarn.lock").as_str()) {
                    "yarn"
                } else {
                    "npm"
                };
                if has("test") {
                    test = format!("cd {folder} && {with} test");
                }
                for (script, name) in [("lint", "lint"), ("typecheck", "types"), ("type-check", "types")] {
                    if has(script) {
                        p.gates.push(Gate { name: name.into(), command: format!("cd {folder} && {with} run {script}"), required: false, ..Gate::default() });
                    }
                }
            }
        }
    }
    for f in own.iter().filter(|f| f.ends_with("tauri.conf.json")) {
        kinds.insert("tauri");
        platforms.extend(["macos-dmg", "windows-msi", "linux-appimage", "linux-deb"]);
        let conf: Value = serde_json::from_str(&read(dir, f)).unwrap_or(Value::Null);
        if conf["version"].as_str().is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit())) {
            version(f, "json", "version");
        } else if conf["package"]["version"].is_string() {
            version(f, "json", "package.version");
        }
    }
    for f in own.iter().filter(|f| f.ends_with(".pbxproj")) {
        kinds.insert("ios");
        platforms.insert("ios");
        version(f, "pattern", r"MARKETING_VERSION = ([0-9][0-9A-Za-z.\-]*);");
    }
    const ANDROID_VERSION: &str = r#"versionName\s*=?\s*"([0-9][0-9A-Za-z.\-]*)""#;
    for f in named("build.gradle").into_iter().chain(named("build.gradle.kts")) {
        let gradle = read(dir, f);
        if gradle.contains("versionName") {
            kinds.insert("android");
            platforms.insert("android");
            if regex::Regex::new(ANDROID_VERSION).is_ok_and(|r| r.is_match(&gradle)) {
                version(f, "pattern", ANDROID_VERSION);
            }
        }
    }
    for f in own.iter().filter(|f| f.ends_with(".wxs")) {
        platforms.insert("windows-msi");
        if regex::Regex::new(WXS).is_ok_and(|r| r.is_match(&read(dir, f))) {
            version(f, "pattern", WXS);
        }
    }
    for f in named("pyproject.toml") {
        kinds.insert("python");
        if toml::from_str::<toml::Value>(&read(dir, f)).ok().and_then(|v| v.get("project")?.get("version").cloned()).is_some() {
            version(f, "toml", "project.version");
            platforms.insert("pypi");
        }
    }
    if !named("go.mod").is_empty() {
        kinds.insert("go");
    }
    if own.iter().any(|f| f.ends_with("project.godot") || f.ends_with("ProjectSettings/ProjectVersion.txt")) {
        kinds.insert("game");
    }
    if own.iter().any(|f| f.rsplit('/').next().is_some_and(|n| n.starts_with("wrangler."))) || own.iter().any(|f| f.ends_with("/_headers") || f.ends_with("/_worker.js")) {
        kinds.insert("web");
        platforms.insert("web-cf");
    }
    for (file, platform) in [("PKGBUILD", "aur"), ("Dockerfile", "docker"), ("AppxManifest.xml", "windows-msix"), ("snapcraft.yaml", "linux-appimage")] {
        if !named(file).is_empty() {
            platforms.insert(platform);
        }
    }
    if test.is_empty() {
        test = if files.contains(&"Cargo.toml") {
            "cargo test".into()
        } else if files.contains(&"go.mod") {
            "go test ./...".into()
        } else if files.contains(&"pyproject.toml") && own.iter().any(|f| f.contains("test_")) {
            // pytest where the project says so: Python itself has the other.
            let named = |f: &&str| matches!(f.rsplit('/').next(), Some("pyproject.toml" | "setup.cfg" | "tox.ini" | "Pipfile" | "conftest.py")) || f.contains("requirements");
            let pytest = files.iter().filter(|f| named(f)).any(|f| f.ends_with("conftest.py") || read(dir, f).contains("pytest"));
            format!("{} -m {}", if cfg!(windows) { "python" } else { "python3" }, if pytest { "pytest" } else { "unittest" })
        } else if files.contains(&"Makefile") && read(dir, "Makefile").lines().any(|l| l.starts_with("test:")) {
            "make test".into()
        } else {
            String::new()
        };
    }
    if let Some(gate) = own.iter().find(|f| f.contains("pre-release-gate")) {
        let run = if gate.ends_with(".mjs") || gate.ends_with(".js") { "node" } else { "bash" };
        p.gates.push(Gate { name: "pre-release-gate".into(), command: format!("{run} {gate}"), stage: "release".into(), required: true });
    }

    // Texts in several languages.
    let locale = regex::Regex::new(r"^[a-z]{2,3}(?:[-_][A-Za-z]{2,4})?$").expect("a fixed pattern");
    let mut folders: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in own.iter().filter(|f| f.ends_with(".json")) {
        let parts: Vec<&str> = f.split('/').collect();
        let near = |p: &str| ["i18n", "locales", "locale", "lang", "langs", "translations", "messages"].contains(&p);
        let stem = parts[parts.len() - 1].trim_end_matches(".json");
        if parts.len() >= 2 && locale.is_match(stem) && near(parts[parts.len() - 2]) {
            folders.entry(parts[..parts.len() - 1].join("/")).or_default().insert(stem.into());
        } else if parts.len() >= 3 && locale.is_match(parts[parts.len() - 2]) && near(parts[parts.len() - 3]) {
            folders.entry(parts[..parts.len() - 2].join("/")).or_default().insert(parts[parts.len() - 2].into());
        }
    }
    folders.retain(|_, l| l.len() > 1);
    let all: BTreeSet<String> = folders.values().flatten().cloned().collect();
    p.i18n.folders = folders.into_keys().collect();
    p.i18n.source = all.iter().find(|l| l.starts_with("en")).or(all.first()).cloned().unwrap_or_else(|| "en".into());
    p.i18n.targets = all.iter().filter(|l| **l != p.i18n.source).cloned().collect();
    p.i18n.rtl = all.iter().any(|l| ["ar", "he", "fa", "ur"].iter().any(|r| l == r || l.starts_with(&format!("{r}-"))));
    if let Some(script) = own.iter().find(|f| f.ends_with("missing-keys.mjs")) {
        p.i18n.command = format!("node {script}");
    }
    p.i18n.ripple = own.iter().filter(|f| f.starts_with("README.") && f.len() > "README.md".len() && f.ends_with(".md")).map(|f| f.to_string()).collect();
    p.growth.store = ["app-store", "store", "fastlane/metadata"].iter().find(|d| own.iter().any(|f| f.starts_with(&format!("{d}/")))).map(|d| d.to_string()).unwrap_or_default();

    let ci: Vec<String> = files.iter().filter(|f| f.starts_with(".github/workflows/") || **f == ".gitlab-ci.yml").map(|f| f.to_string()).collect();
    for platform in platforms {
        let mut made = Platform { id: platform.into(), enabled: false, checksum: true, files: default_files(platform), ..Platform::default() };
        // The workflow that speaks of it.
        for flow in &ci {
            let text = read(dir, flow);
            let low = text.to_lowercase();
            if text.contains("tags:") && words_of(platform).iter().any(|w| low.contains(w)) {
                made.workflow = flow.rsplit('/').next().unwrap_or(flow).into();
                made.enabled = true;
                made.secrets = secrets_in(&text);
                p.release.tag_first = true;
                break;
            }
        }
        p.platforms.push(made);
    }
    for f in named("Cargo.toml").into_iter().chain(named("package.json")).filter(|f| f.contains('/')).take(40) {
        let folder = f.rsplit_once('/').map_or("", |(d, _)| d);
        if !p.components.iter().any(|c| c.path == folder) {
            let kind = if f.ends_with(".toml") { "rust" } else { "node" };
            p.components.push(Component { name: folder.rsplit('/').next().unwrap_or(folder).into(), path: folder.into(), kind: kind.into() });
        }
    }
    p.kinds = kinds.into_iter().map(str::to_string).collect();
    Ok(Found { profile: p, test, ci })
}

const WXS: &str = r#"<(?:Package|Product)\b[^>]*?\bVersion="([0-9][0-9.]*)""#;

fn words_of(platform: &str) -> &'static [&'static str] {
    match platform {
        "macos-dmg" => &["dmg"],
        "macos-mas" => &["mac app store", "productbuild"],
        "windows-msi" => &["msi"],
        "windows-msix" => &["msix"],
        "linux-deb" => &["deb"],
        "linux-appimage" => &["appimage"],
        "ios" => &["ipa", "testflight"],
        "android" => &["apk", "aab", "assemblerelease", "bundlerelease"],
        "web-cf" => &["wrangler", "cloudflare"],
        "npm" => &["npm publish"],
        "crates" => &["cargo publish"],
        "pypi" => &["pypi", "twine"],
        "docker" => &["docker/build-push", "docker push"],
        "aur" => &["aur"],
        _ => &["\u{0}"],
    }
}

fn default_files(platform: &str) -> Vec<String> {
    let all: &[&str] = match platform {
        "macos-dmg" => &["*.dmg"],
        "windows-msi" => &["*.msi"],
        "windows-msix" => &["*.msix"],
        "linux-deb" => &["*.deb"],
        "linux-appimage" => &["*.AppImage"],
        "linux-rpm" => &["*.rpm"],
        "android" => &["*.apk"],
        _ => &[],
    };
    all.iter().map(|s| s.to_string()).collect()
}

/// The names of the secrets a workflow uses.
fn secrets_in(text: &str) -> Vec<String> {
    let used = regex::Regex::new(r"secrets\.([A-Za-z_][A-Za-z0-9_]*)").expect("a fixed pattern");
    let names: BTreeSet<&str> = used.captures_iter(text).map(|c| c.get(1).map_or("", |m| m.as_str())).filter(|n| *n != "GITHUB_TOKEN").collect();
    names.into_iter().map(str::to_string).collect()
}

/// Look again: what the person set stays, what is new is added.
pub(super) fn look_again(id: &str, dir: &Path) -> Result<Found> {
    let mut found = detect(dir)?;
    let before = load(id);
    if before.schema_version.is_empty() {
        save(id, &found.profile)?;
        return Ok(found);
    }
    let fresh = std::mem::take(&mut found.profile);
    let mut p = before;
    p.kinds = fresh.kinds;
    p.components = fresh.components;
    p.looked_at = fresh.looked_at;
    p.versions.retain(|v| dir.join(&v.file).is_file());
    if p.versions.is_empty() {
        p.versions = fresh.versions;
    }
    for platform in fresh.platforms {
        if !p.platforms.iter().any(|x| x.id == platform.id) {
            p.platforms.push(platform);
        }
    }
    for gate in fresh.gates {
        if !p.gates.iter().any(|x| x.name == gate.name) {
            p.gates.push(gate);
        }
    }
    if p.i18n.folders.is_empty() && p.i18n.command.is_empty() {
        p.i18n = Languages { missing: p.i18n.missing.clone(), ..fresh.i18n };
    }
    save(id, &p)?;
    found.profile = p;
    Ok(found)
}

/// Words changed in one language that are kept in others too.
pub(super) fn ripple(p: &Profile, files: &[String]) -> Vec<Note> {
    let mut out = Vec::new();
    let source = &p.i18n.source;
    for folder in &p.i18n.folders {
        let of = |l: &str| files.iter().any(|f| *f == format!("{folder}/{l}.json") || f.starts_with(&format!("{folder}/{l}/")));
        let behind: Vec<&str> = p.i18n.targets.iter().map(String::as_str).filter(|t| !of(t)).collect();
        if of(source) && !behind.is_empty() {
            out.push(note("ripple", behind.join(", ")));
        }
    }
    let readme = files.iter().any(|f| f == "README.md");
    let others: Vec<&str> = p.i18n.ripple.iter().filter(|r| !files.contains(r)).map(String::as_str).collect();
    if readme && !others.is_empty() {
        out.push(note("ripple", others.join(", ")));
    }
    for c in &p.companions {
        if c.paths.iter().any(|w| files.iter().any(|f| glob(w, f))) {
            out.push(note("companion", format!("{}: {}", c.name, c.what)));
        }
    }
    out
}

/// `*` stands for anything, slashes too; without a slash it is about the
/// last part of the path.
pub(super) fn glob(pattern: &str, path: &str) -> bool {
    let path = if pattern.contains('/') { path } else { path.rsplit('/').next().unwrap_or(path) };
    let (mut rest, mut first) = (path, true);
    let parts: Vec<&str> = pattern.split('*').collect();
    for (at, part) in parts.iter().enumerate() {
        let last = at == parts.len() - 1;
        if first {
            let Some(after) = rest.strip_prefix(part) else { return false };
            rest = after;
            first = false;
            if last {
                return rest.is_empty();
            }
        } else if last {
            return rest.ends_with(part);
        } else {
            let Some(found) = rest.find(part) else { return false };
            rest = &rest[found + part.len()..];
        }
    }
    true
}

// ---- another tool's configuration ------------------------------------------

/// Take over an `agy-autopilot` project file: what has the same meaning here
/// is set, and the rest is named, not silently dropped.
pub(super) fn import(text: &str, profile: &mut Profile) -> Result<Value> {
    let given: Value = serde_json::from_str(text).context("this is not a JSON file")?;
    let map = given.as_object().context("this is not a project configuration")?;
    let mut project = serde_json::Map::new();
    let mut not_used = Vec::new();
    for (key, value) in map {
        let text = value.as_str().map(str::trim);
        let words = || value.as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>());
        match key.as_str() {
            "name" | "displayName" => {
                project.insert("name".into(), value.clone());
            }
            "baseBranch" | "base" => {
                project.insert("base".into(), value.clone());
            }
            "testCommand" | "test" | "verifyCommand" => {
                project.insert("test".into(), value.clone());
            }
            "tier" => {
                let tier = match value.as_str().unwrap_or_default().to_lowercase().as_str() {
                    "1" | "high" | "s" | "a" => "high",
                    "3" | "low" | "c" => "low",
                    _ if value == 1 => "high",
                    _ if value == 3 => "low",
                    _ => "",
                };
                project.insert("tier".into(), json!(tier));
            }
            "skipLabels" => {
                project.insert("skip_labels".into(), json!(words().unwrap_or_default().join(", ")));
            }
            "failureBackoffHours" => {
                project.insert("backoff_hours".into(), value.clone());
            }
            "maxRepairAttempts" => {
                project.insert("repairs".into(), value.clone());
            }
            "maxFiles" | "writeCap" => {
                project.insert("most_files".into(), value.clone());
            }
            "maxLines" => {
                project.insert("most_lines".into(), value.clone());
            }
            "maxMinutes" => {
                project.insert("item_minutes".into(), value.clone());
            }
            // Never taken over as yes: nothing is merged without the person.
            "allowExternalPrAutoMerge" | "autoMerge" => {
                if value == true {
                    not_used.push(format!("{key} (merging is always yours here)"));
                }
            }
            "preReleaseGate" | "gateCommand" if text.is_some() => {
                profile.gates.retain(|g| g.name != "pre-release-gate");
                profile.gates.push(Gate { name: "pre-release-gate".into(), command: text.unwrap_or_default().into(), stage: "release".into(), required: true });
            }
            "versionFiles" => {
                for file in words().unwrap_or_default().into_iter().filter(|f| inside(f)) {
                    let (how, at) = if file.ends_with("Cargo.toml") { ("toml", "package.version") } else { ("json", "version") };
                    if !profile.versions.iter().any(|v| v.file == file) {
                        profile.versions.push(Version { file, how: how.into(), at: at.into() });
                    }
                }
            }
            "i18n" => profile.i18n = serde_json::from_value(value.clone()).unwrap_or_else(|_| profile.i18n.clone()),
            "rtlLogicalCssGuard" => profile.i18n.rtl = value == true,
            "i18nRippleChecklist" => profile.i18n.ripple = words().unwrap_or_default().into_iter().filter(|f| inside(f)).collect(),
            "platforms" => {
                for given in value.as_array().into_iter().flatten() {
                    if let Ok(platform) = serde_json::from_value::<Platform>(given.clone()) {
                        profile.platforms.retain(|x| x.id != platform.id);
                        profile.platforms.push(platform);
                    }
                }
            }
            "companionRoutingRules" => {
                for rule in value.as_array().into_iter().flatten() {
                    let field = |names: &[&str]| names.iter().find_map(|n| rule[*n].as_str()).unwrap_or_default().to_string();
                    let paths = rule["paths"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                    profile.companions.push(Companion { name: field(&["repo", "name", "target"]), what: field(&["what", "reason", "action"]), paths });
                }
            }
            "windowsHost" | "winHost" | "verifyHost" if text.is_some() => {
                not_used.push(format!("{key} (add the computer and the command to run on it under Other computers)"));
            }
            "ownerLogin" if text.is_some() => {
                project.insert("account".into(), value.clone());
            }
            "coAuthor" if text.is_some() => {
                project.insert("author".into(), value.clone());
            }
            "rules" => {
                if let Some(cmd) = value["localGateCommand"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    project.insert("test".into(), json!(cmd));
                }
                if value["rtlLogicalCssGuard"] == true {
                    profile.i18n.rtl = true;
                }
            }
            "triage" => {
                if let Some(labels) = value["skipLabels"].as_array() {
                    let joined: Vec<&str> = labels.iter().filter_map(Value::as_str).collect();
                    if !joined.is_empty() {
                        project.insert("skip_labels".into(), json!(joined.join(", ")));
                    }
                }
                if let Some(h) = value["failureBackoffHours"].as_u64() {
                    project.insert("backoff_hours".into(), json!(h));
                }
                if value["allowExternalPrAutoMerge"] == true {
                    not_used.push("triage.allowExternalPrAutoMerge (merging is always yours here)".into());
                }
            }
            "agy" => {
                if let Some(sec) = value["issueTimeoutSec"].as_u64().filter(|s| *s >= 60) {
                    project.insert("item_minutes".into(), json!((sec / 60).clamp(5, 24 * 60)));
                }
            }
            "companionRepos" => {
                for repo in value.as_array().into_iter().flatten() {
                    let name = repo["name"].as_str().unwrap_or_default().trim();
                    let note = repo["note"].as_str().unwrap_or_default().trim();
                    if !name.is_empty() && !profile.companions.iter().any(|c| c.name == name) {
                        profile.companions.push(Companion { name: name.into(), paths: vec![], what: note.into() });
                    }
                }
            }
            "windows" => {
                if value["enabled"] == true {
                    let required = value["offlinePolicy"].as_str() != Some("warn-and-continue");
                    let cmds: Vec<&str> = value["commands"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    let joined_cmd = cmds.join(" && ");
                    let hosts: Vec<&str> = value["hosts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|h| verify::address_ok(h))
                        .collect();
                    let joined_hosts = hosts.join(", ");
                    if !joined_hosts.is_empty() && !joined_cmd.is_empty() && !profile.hosts.iter().any(|h| h.ssh == joined_hosts) {
                        profile.hosts.push(verify::Host {
                            name: "Windows".into(),
                            ssh: joined_hosts,
                            os: "windows".into(),
                            command: joined_cmd,
                            required,
                        });
                    }
                }
            }
            "growth" => {
                for key_name in ["websiteUrl", "pluginsRegistryUrl"] {
                    if let Some(link) = value["distribution"][key_name].as_str().map(str::trim).filter(|u| u.starts_with("https://")) {
                        if !profile.growth.links.iter().any(|l| l == link) {
                            profile.growth.links.push(link.into());
                        }
                    }
                }
                if let Some(og) = value["distribution"]["ogGeneratorScript"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    profile.growth.og_script = og.into();
                }
                if let Some(q) = value["geo"]["queueFile"].as_str().map(str::trim).filter(|s| inside(s)) {
                    profile.growth.seo_queue = q.into();
                }
                if let Some(cmd) = value["geo"]["analyticsCommand"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    profile.growth.analytics_cmd = cmd.into();
                }
            }
            "release" => {
                if let Some(bt) = value["bumpType"].as_str().filter(|s| matches!(*s, "patch" | "minor" | "manual")) {
                    profile.release.bump_type = bt.into();
                }
                if let Some(req) = value["requireNewCommits"].as_bool() {
                    profile.release.require_new_commits = req;
                }
                if let Some(h) = value["minHour"].as_u64().filter(|h| *h <= 23) {
                    profile.release.min_hour = Some(h as u8);
                }
                if let Some(paths) = value["releasePaths"].as_array() {
                    profile.release.release_paths = paths.iter().filter_map(Value::as_str).filter(|s| inside(s)).map(str::to_string).collect();
                }
                if let Some(v) = value["includeAppStore"].as_bool() {
                    profile.release.include_app_store = v;
                }
                if let Some(v) = value["includeChinaMirrors"].as_bool() {
                    profile.release.include_china_mirrors = v;
                }
                if let Some(v) = value["includeWebsite"].as_bool() {
                    profile.release.include_website = v;
                }
            }
            "enabled" | "repoDir" | "repoSlug" | "unterm" => {}
            "$schema" | "_comment" => {}
            other => not_used.push(other.to_string()),
        }
    }
    profile.not_used = not_used;
    Ok(Value::Object(project))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{isolated, repositories, sh};
    use super::*;

    #[test]
    fn a_project_is_known_by_its_files() {
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        let put = |name: &str, text: &str| {
            let path = mine.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put("package.json", r#"{"name":"x","private":true,"version":"1.2.0","scripts":{"test":"node t","lint":"eslint"},"dependencies":{"react":"1"}}"#);
        put("src-tauri/Cargo.toml", "[package]\nname='x'\nversion='1.2.0'\n");
        put("src-tauri/tauri.conf.json", r#"{"version":"1.2.0"}"#);
        put("app/i18n/en.json", r#"{"a":"A"}"#);
        put("app/i18n/ar.json", r#"{"a":"A"}"#);
        put("node_modules/y/package.json", r#"{"version":"9.9.9"}"#);
        put(".github/workflows/release.yml", "on:\n  push:\n    tags: ['v*']\njobs: # makes the dmg\n  x: ${{ secrets.APPLE_ID }} ${{ secrets.GITHUB_TOKEN }}\n");
        sh(&mine, &["add", "-A", "-f"]);
        let found = detect(&mine).unwrap();
        let p = &found.profile;
        assert_eq!(p.kinds, ["node", "rust", "tauri", "web"]);
        assert_eq!(p.versions.len(), 3, "{:?}", p.versions);
        assert_eq!(found.test, "npm test");
        assert!(p.i18n.rtl && p.i18n.targets == ["ar"] && p.i18n.source == "en");
        let dmg = p.platforms.iter().find(|x| x.id == "macos-dmg").unwrap();
        assert!(dmg.enabled && dmg.workflow == "release.yml" && dmg.secrets == ["APPLE_ID"] && p.release.tag_first);
        assert!(p.gates.iter().any(|g| g.command == "npm run lint" && !g.required));
        // What the person set stays when it is looked at again.
        look_again("p1", &mine).unwrap();
        let mut set = load("p1");
        set.platforms[0].paused = true;
        set.exempt.insert("ci".into(), "small project".into());
        save("p1", &set).unwrap();
        let again = look_again("p1", &mine).unwrap().profile;
        assert!(again.platforms[0].paused && again.exempt.contains_key("ci") && again.versions.len() == 3);
        assert_eq!(ripple(&again, &["app/i18n/en.json".into()])[0].detail, "ar");
        assert!(ripple(&again, &["app/i18n/en.json".into(), "app/i18n/ar.json".into()]).is_empty());
    }

    #[test]
    fn a_shop_that_was_on_before_there_was_a_switch_stays_on() {
        let old = r#"{"platforms":[{"id":"ios","enabled":true}],"release":{"tag":"v{version}"}}"#;
        let p = read_saved(old).unwrap();
        assert!(p.release.include_app_store && !p.release.include_website);
        let off = r#"{"platforms":[{"id":"ios","enabled":true}],"release":{"tag":"v{version}","include_app_store":false}}"#;
        assert!(!read_saved(off).unwrap().release.include_app_store);
    }

    #[test]
    fn subproject_and_edited_versions_are_respected() {
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        let put = |name: &str, text: &str| {
            let path = mine.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put("app/package.json", r#"{"name":"app","private":true,"version":"5.8.3","scripts":{"test":"bash scripts/run-tests.sh","lint":"eslint"}}"#);
        put("app/pnpm-lock.yaml", "lockfileVersion: '9.0'\n");
        put("web/package.json", r#"{"name":"web","private":true,"version":"0.1.0","scripts":{"dev":"vite"}}"#);
        put("app/src-tauri/gen/android/app/build.gradle.kts", r#"versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")"#);
        sh(&mine, &["add", "-A", "-f"]);

        let found = detect(&mine).unwrap();
        assert_eq!(found.test, "cd app && pnpm test");
        assert!(found.profile.gates.iter().any(|g| g.command == "cd app && pnpm run lint"));
        assert!(!found.profile.versions.iter().any(|v| v.file.ends_with("build.gradle.kts")));
        assert!(found.profile.versions.iter().any(|v| v.file == "app/package.json"));
        assert!(found.profile.versions.iter().any(|v| v.file == "web/package.json"));

        // User trims versions down to just app/package.json; look_again must not re-add web/package.json.
        look_again("p2", &mine).unwrap();
        let mut set = load("p2");
        set.versions.retain(|v| v.file == "app/package.json");
        save("p2", &set).unwrap();
        let again = look_again("p2", &mine).unwrap().profile;
        assert_eq!(again.versions.len(), 1);
        assert_eq!(again.versions[0].file, "app/package.json");
    }

    #[test]
    fn settings_that_reach_outside_or_hold_a_key_are_refused() {
        let version = |file: &str| Profile { versions: vec![Version { file: file.into(), how: "json".into(), at: "version".into() }], ..Profile::default() };
        assert!(check(&version("package.json")).is_ok());
        for wrong in ["../x", "/etc/x", "C:\\x", ""] {
            assert!(check(&version(wrong)).is_err(), "{wrong}");
        }
        let key = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
        assert!(check(&Profile { growth: Growth { about: key, ..Growth::default() }, ..Profile::default() }).is_err());
        assert!(check(&Profile { exempt: [("ci".to_string(), " ".to_string())].into(), ..Profile::default() }).is_err());
        assert!(glob("*.dmg", "out/App-1.0.dmg") && glob("out/*/x.txt", "out/a/b/x.txt") && !glob("*.dmg", "a.dmg.sig") && glob("a*", "abc"));
    }

    #[test]
    fn another_tools_file_is_taken_over_and_never_as_leave_to_merge() {
        let mut p = Profile::default();
        let project = import(
            r#"{"name":"X","tier":1,"skipLabels":["wontfix"],"allowExternalPrAutoMerge":true,"cooldownDays":3,"companionRoutingRules":[{"repo":"site","paths":["docs/*"],"reason":"the same text"}],"i18n":{"sourceLocale":"en","targetLocales":["de"]}}"#,
            &mut p,
        )
        .unwrap();
        assert_eq!((project["tier"].as_str(), project["skip_labels"].as_str()), (Some("high"), Some("wontfix")));
        assert_eq!((p.i18n.targets.as_slice(), p.companions[0].name.as_str()), (&["de".to_string()][..], "site"));
        assert!(p.not_used.iter().any(|n| n.starts_with("allowExternalPrAutoMerge")) && p.not_used.contains(&"cooldownDays".to_string()));
    }

    #[test]
    fn nested_agy_autopilot_solomd_config_imports_cleanly() {
        let mut p = Profile::default();
        let project = import(
            r#"{
                "name": "solomd",
                "ownerLogin": "zhitongblog",
                "baseBranch": "main",
                "rules": {"localGateCommand": "cd app && npm run gate:fast", "rtlLogicalCssGuard": true},
                "triage": {"skipLabels": ["wontfix", "blocked"], "failureBackoffHours": 4},
                "agy": {"issueTimeoutSec": 1800},
                "companionRepos": [{"name": "solomd-plugins", "note": "plugin registry"}],
                "windows": {"enabled": true, "hosts": ["win11"], "offlinePolicy": "warn-and-continue", "commands": ["npm test"]},
                "growth": {"distribution": {"websiteUrl": "https://solomd.app", "pluginsRegistryUrl": "https://plugins.solomd.app/registry.json"}}
            }"#,
            &mut p,
        )
        .unwrap();
        assert_eq!(project["account"], "zhitongblog");
        assert_eq!(project["test"], "cd app && npm run gate:fast");
        assert_eq!(project["skip_labels"], "wontfix, blocked");
        assert_eq!(project["backoff_hours"], 4);
        assert_eq!(project["item_minutes"], 30);
        assert!(p.i18n.rtl);
        assert_eq!(p.companions.len(), 1);
        assert_eq!(p.hosts.len(), 1);
        assert_eq!(p.hosts[0].ssh, "win11");
        assert!(!p.hosts[0].required);
        assert_eq!(p.growth.links.len(), 2);
    }

    #[test]
    fn release_policy_validates_and_imports_channels() {
        let mut p = Profile::default();
        import(
            r#"{"release":{"bumpType":"minor","minHour":16,"releasePaths":["app/","mcp-server/"],"includeAppStore":true,"includeChinaMirrors":true,"includeWebsite":true}}"#,
            &mut p,
        )
        .unwrap();
        assert_eq!(p.release.bump_type, "minor");
        assert_eq!(p.release.min_hour, Some(16));
        assert_eq!(p.release.release_paths, vec!["app/", "mcp-server/"]);
        assert!(p.release.include_app_store && p.release.include_china_mirrors && p.release.include_website);
        assert!(check(&p).is_ok());

        p.release.min_hour = Some(25);
        assert!(check(&p).is_err());
    }
}
