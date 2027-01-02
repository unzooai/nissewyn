//! Is anything missing? The state of a project, and whether it may be
//! released: each a list where every line is passed, failed or let go by the
//! person with a reason. Told by plain code; no agent is asked.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::profile::{Profile, Version};
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    /// must | warn
    pub level: String,
    /// ok | failed | unknown | exempt
    pub state: String,
    #[serde(default)]
    pub detail: String,
    /// What the console can do about it: export | settings | open
    #[serde(default)]
    pub fix: String,
    #[serde(default)]
    pub why: String,
}

pub(super) struct List<'a> {
    profile: &'a Profile,
    pub all: Vec<Check>,
}

impl<'a> List<'a> {
    pub fn new(profile: &'a Profile) -> Self {
        Self { profile, all: vec![] }
    }
    pub fn add(&mut self, id: impl Into<String>, level: &str, ok: Option<bool>, detail: impl Into<String>, fix: &str) {
        let id = id.into();
        let why = self.profile.exempt.get(&id).cloned().unwrap_or_default();
        let state = match ok {
            Some(true) => "ok",
            // A key in the files is never let go with a remark.
            _ if !why.is_empty() && id != "secret_files" => "exempt",
            Some(false) => "failed",
            None => "unknown",
        };
        self.all.push(Check { id, level: level.into(), state: state.into(), detail: clip(&detail.into(), 1_500), fix: fix.into(), why });
    }
}

/// What stands in the way: a must that failed, or that could not be told.
pub(super) fn blocking(all: &[Check]) -> Vec<&Check> {
    all.iter().filter(|c| c.level == "must" && matches!(c.state.as_str(), "failed" | "unknown")).collect()
}

fn at<'a>(value: &'a Value, path: &str) -> Option<&'a str> {
    path.split('.').try_fold(value, |v, k| v.get(k))?.as_str()
}

/// The version written in one place.
pub(super) fn version_in(dir: &Path, v: &Version) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(&v.file)).ok()?;
    match v.how.as_str() {
        "json" => at(&serde_json::from_str(&text).ok()?, &v.at).map(str::to_string),
        "toml" => {
            let value: toml::Value = toml::from_str(&text).ok()?;
            v.at.split('.').try_fold(&value, |x, k| x.get(k))?.as_str().map(str::to_string)
        }
        _ => regex::Regex::new(&v.at).ok()?.captures(&text)?.get(1).map(|m| m.as_str().to_string()),
    }
}

/// Keys the other languages lack, by language.
pub(super) fn missing_words(dir: &Path, profile: &Profile) -> Vec<String> {
    fn keys(value: &Value, before: &str, out: &mut HashSet<String>) {
        match value.as_object() {
            Some(map) => map.iter().for_each(|(k, v)| keys(v, &format!("{before}{k}."), out)),
            None => {
                out.insert(before.trim_end_matches('.').to_string());
            }
        }
    }
    let read = |path: PathBuf, name: &str| {
        let mut out = HashSet::new();
        if let Some(value) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            keys(&value, &format!("{name}."), &mut out);
        }
        out
    };
    let of = |folder: &str, locale: &str| {
        let folder = dir.join(folder);
        let mut out = read(folder.join(format!("{locale}.json")), "");
        for file in std::fs::read_dir(folder.join(locale)).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.ends_with(".json") {
                out.extend(read(file.path(), &name));
            }
        }
        out
    };
    let mut out = Vec::new();
    for folder in &profile.i18n.folders {
        let source = of(folder, &profile.i18n.source);
        for target in &profile.i18n.targets {
            let there = of(folder, target);
            let mut lacks: Vec<&String> = source.difference(&there).collect();
            lacks.sort();
            if !lacks.is_empty() {
                let some: Vec<&str> = lacks.iter().take(3).map(|k| k.trim_start_matches('.')).collect();
                out.push(format!("{folder} {target}: {} ({}…)", lacks.len(), some.join(", ")));
            }
        }
    }
    out
}

/// Days until a certificate runs out.
pub(super) fn days_left(on: &str) -> Option<i64> {
    let day = chrono::NaiveDate::parse_from_str(on, "%Y-%m-%d").ok()?;
    Some((day - chrono::Local::now().date_naive()).num_days())
}

fn file(id: &str) -> Result<PathBuf> {
    Ok(state("dev/projects")?.join(format!("{id}.health.json")))
}

pub(super) fn last(id: &str) -> Value {
    file(id).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// When it was last looked over, and how many musts failed that the person has
/// not let go since. None when there is nothing to tell them, or when the
/// looking itself went wrong. One that could not be told holds a release up
/// as well, and is said there: here it would nag about what may be fine. Nor
/// is it news that nobody said yet how the project is tested: every project
/// just added begins like that.
pub(super) fn failed_last(id: &str, p: &Profile) -> Option<(String, usize)> {
    let told = last(id);
    if told["error"].is_string() {
        return None;
    }
    let checks: Vec<Check> = serde_json::from_value(told["checks"].clone()).ok()?;
    // A reason given after the check counts at once.
    let let_go = |c: &Check| c.id != "secret_files" && p.exempt.contains_key(&c.id);
    let failed = checks.iter().filter(|c| c.level == "must" && c.state == "failed" && c.id != "tests" && !let_go(c)).count();
    (failed > 0).then(|| (text_of(&told, "at"), failed))
}

/// Look the project over on a thread of its own.
pub(super) fn now_for(id: &str) -> Result<bool> {
    let project = read()?.project(id)?.clone();
    if project.preparing {
        bail!("it is still being downloaded");
    }
    Ok(in_background(format!("health:{id}"), move || {
        let done = health(&project);
        let told = match done {
            Ok(all) => json!({"at": now(), "checks": all}),
            Err(e) => json!({"at": now(), "checks": [], "error": format!("{e:#}")}),
        };
        let kept = file(&project.id).and_then(|p| {
            std::fs::create_dir_all(p.parent().context("no folder")?)?;
            Ok(std::fs::write(p, serde_json::to_vec_pretty(&told)?)?)
        });
        if let Err(e) = kept {
            log::warn!("dev work: the check of {} was not kept: {e:#}", project.name);
        }
    }))
}

/// The person's own folder is only read.
pub(super) fn health(project: &Project) -> Result<Vec<Check>> {
    let dir = Path::new(&project.path);
    let found = profile::look_again(&project.id, dir)?;
    let p = &found.profile;
    let listed = git(dir, &["ls-files", "-z"])?;
    let files: Vec<&str> = listed.split('\0').filter(|f| !f.is_empty()).collect();
    let mut list = List::new(p);

    let secrets: Vec<&str> = files.iter().copied().filter(|f| guard::secret_file(f)).take(8).collect();
    list.add("secret_files", "must", Some(secrets.is_empty()), secrets.join(", "), "");
    list.add("tests", "must", Some(!project.test.is_empty()), project.test.clone(), "settings");
    versions(&mut list, dir, p);
    if !p.i18n.folders.is_empty() {
        let missing = missing_words(dir, p);
        let level = if p.i18n.missing == "block" { "must" } else { "warn" };
        if p.i18n.missing != "off" {
            list.add("words", level, Some(missing.is_empty()), missing.join("\n"), "");
        }
    }
    let has = |name: &str| files.contains(&name);
    let has_agents_rules = files.iter().any(|f| f.starts_with(".agents/rules/") && f.ends_with(".md"));
    list.add("instructions", "warn", Some(has("AGENTS.md") || has("CLAUDE.md") || has_agents_rules), "", "export");
    list.add("ci", "warn", Some(!found.ci.is_empty()), found.ci.join(", "), "");
    list.add("gate", "warn", Some(p.gates.iter().any(|g| g.stage == "release")), "", "export");
    list.add("gitignore", "warn", Some(has(".gitignore")), "", "");
    // Tests that reach for the system's key store fail where there is none,
    // and ask the person for a password where there is.
    let keys: Vec<&str> = files
        .iter()
        .copied()
        .filter(|f| f.ends_with("Cargo.toml") || f.ends_with("package.json"))
        .filter(|f| std::fs::read_to_string(dir.join(f)).is_ok_and(|t| t.contains("keyring") || t.contains("keytar")))
        .take(5)
        .collect();
    if !keys.is_empty() {
        list.add("key_store", "warn", None, keys.join(", "), "");
    }
    for e in &p.expiries {
        let left = days_left(&e.on).unwrap_or(-1);
        list.add(format!("expiry:{}", e.name), if left < 0 { "must" } else { "warn" }, Some(left > 30), format!("{} ({left})", e.on), "settings");
    }
    if let Some(repo) = &project.repo {
        let account = project.account.as_deref();
        match github(account, reqwest::Method::GET, &format!("/repos/{repo}/releases?per_page=20"), None) {
            Ok(all) => {
                let drafts: Vec<String> = all.as_array().into_iter().flatten().filter(|r| r["draft"] == true).map(|r| text_of(r, "name")).collect();
                list.add("draft_releases", "warn", Some(drafts.is_empty()), drafts.join(", "), "open");
            }
            Err(e) => list.add("draft_releases", "warn", None, e.code, ""),
        }
        let old: Vec<String> = project
            .pulls
            .iter()
            .filter(|p| time(&p.at).is_some_and(|t| chrono::Utc::now() - t.to_utc() > chrono::Duration::days(14)))
            .map(|p| format!("#{} {}", p.number, clip(&p.title, 60)))
            .collect();
        list.add("old_pulls", "warn", Some(old.is_empty()), old.join("\n"), "");
    }
    let enabled: Vec<&profile::Platform> = p.platforms.iter().filter(|x| x.enabled).collect();
    if !enabled.is_empty() {
        let without: Vec<&str> = enabled.iter().filter(|x| x.build.is_empty() && x.workflow.is_empty() && x.publish.is_empty()).map(|x| x.id.as_str()).collect();
        list.add("platforms", "must", Some(without.is_empty()), without.join(", "), "settings");
    }
    Ok(list.all)
}

pub(super) fn versions(list: &mut List, dir: &Path, p: &Profile) {
    if p.versions.is_empty() {
        return;
    }
    let told: Vec<(String, String)> = p.versions.iter().map(|v| (v.file.clone(), version_in(dir, v).unwrap_or_else(|| "?".into()))).collect();
    let same = told.iter().all(|(_, v)| *v == told[0].1 && v != "?");
    list.add("versions", "must", Some(same), told.iter().map(|(f, v)| format!("{v}  {f}")).collect::<Vec<_>>().join("\n"), "settings");
}

/// May `version` be released from `dir`, a clean copy of the project's base?
/// Its gates are run; nothing is changed or sent.
pub(super) fn release_gate(project: &Project, p: &Profile, dir: &Path, version: &str, items: &[Item]) -> Result<Vec<Check>> {
    let mut list = List::new(p);
    versions(&mut list, dir, p);
    if let Some(v) = p.versions.first() {
        let is = version_in(dir, v).unwrap_or_default();
        list.add("version_is", "must", Some(is == version), format!("{is} → {version}"), "");
    }
    let waiting: Vec<String> = items
        .iter()
        .filter(|i| i.project == project.id && (i.urgent && !matches!(i.status.as_str(), "done" | "dismissed") || i.holds.iter().any(|h| h.code == "secret")))
        .map(|i| i.title.clone())
        .collect();
    list.add("open_urgent", "must", Some(waiting.is_empty()), waiting.join("\n"), "");
    if p.i18n.missing != "off" {
        let mut missing = missing_words(dir, p);
        if !p.i18n.command.is_empty() {
            let (ok, said) = check::run_in(project, dir, &p.i18n.command)?;
            if !ok {
                missing.push(tail(&said, 800));
            }
        }
        if !p.i18n.folders.is_empty() || !p.i18n.command.is_empty() {
            list.add("words", if p.i18n.missing == "block" { "must" } else { "warn" }, Some(missing.is_empty()), missing.join("\n"), "");
        }
    }
    if project.test.is_empty() {
        list.add("tests", "must", Some(false), "", "settings");
    } else {
        let (ok, said) = check::run_in(project, dir, &project.test)?;
        list.add("tests", "must", Some(ok), if ok { String::new() } else { tail(&said, 1_200) }, "");
    }
    for g in &p.gates {
        let (ok, said) = check::run_in(project, dir, &g.command)?;
        list.add(format!("gate:{}", g.name), if g.required { "must" } else { "warn" }, Some(ok), if ok { String::new() } else { tail(&said, 1_200) }, "");
    }
    let commit = git(dir, &["rev-parse", "HEAD"])?;
    for host in &p.hosts {
        let told = verify::on(host, dir, &commit, &format!("release-{}", project.id));
        let (ok, said) = match told {
            Ok((ok, said)) => (Some(ok), if ok { String::new() } else { tail(&said, 1_200) }),
            Err(e) => (None, format!("{e:#}")),
        };
        list.add(format!("host:{}", host.name), if host.required { "must" } else { "warn" }, ok, said, "");
    }
    let account = project.account.as_deref();
    let enabled: Vec<&profile::Platform> = p.platforms.iter().filter(|x| x.enabled && !x.paused).collect();
    list.add("any_platform", "must", Some(!enabled.is_empty()), "", "settings");
    // The names of the repository's secrets; their values nobody can read.
    let names: Option<HashSet<String>> = match (&project.repo, enabled.iter().any(|x| !x.secrets.is_empty())) {
        (Some(repo), true) => github(account, reqwest::Method::GET, &format!("/repos/{repo}/actions/secrets?per_page=100"), None)
            .ok()
            .map(|v| v["secrets"].as_array().into_iter().flatten().map(|s| text_of(s, "name")).collect()),
        _ => None,
    };
    for x in enabled {
        let id = format!("platform:{}", x.id);
        if x.build.is_empty() && x.workflow.is_empty() && x.publish.is_empty() {
            list.add(id, "must", Some(false), "no build", "settings");
            continue;
        }
        if !x.workflow.is_empty() && !dir.join(".github/workflows").join(&x.workflow).is_file() {
            list.add(id, "must", Some(false), x.workflow.clone(), "settings");
            continue;
        }
        if x.secrets.is_empty() {
            list.add(id, "must", Some(true), "", "");
            continue;
        }
        let lacks: Vec<&str> = names.as_ref().map(|n| x.secrets.iter().filter(|s| !n.contains(*s)).map(String::as_str).collect()).unwrap_or_default();
        list.add(id, "must", names.as_ref().map(|_| lacks.is_empty()), lacks.join(", "), "");
    }
    for e in &p.expiries {
        let left = days_left(&e.on).unwrap_or(-1);
        list.add(format!("expiry:{}", e.name), if left < 0 { "must" } else { "warn" }, Some(left > 30), format!("{} ({left})", e.on), "settings");
    }
    if let Some(repo) = &project.repo {
        let drafts = github(account, reqwest::Method::GET, &format!("/repos/{repo}/releases?per_page=20"), None)
            .map(|all| all.as_array().into_iter().flatten().filter(|r| r["draft"] == true).map(|r| text_of(r, "tag_name")).collect::<Vec<_>>());
        match drafts {
            Ok(drafts) => list.add("draft_releases", "must", Some(drafts.is_empty()), drafts.join(", "), "open"),
            Err(e) => list.add("draft_releases", "must", None, e.code, ""),
        }
    } else {
        list.add("on_github", "must", Some(false), "", "");
    }
    Ok(list.all)
}

// ---- templates ------------------------------------------------------------

const AGENTS: &str = "# Working on this project

## Before you start
- Read README and CONTRIBUTING, and look at how similar code here is written.
- Work on a branch. Never commit to the main branch.

## Every change
- Make the smallest change that settles it, with a test that fails without it.
- Run `{test}` before you say it is done, and say what you ran.
- Do not weaken, skip or delete a check to get past it.
- Do not add a dependency when a few lines will do.
- Never write a key, a password or a personal address into a file.

## Leave to a person
- Merging, tagging, releasing, publishing and answering anyone.
";

fn gate_script(project: &Project, p: &Profile) -> String {
    let mut out = String::from("#!/usr/bin/env bash\n# Everything a release has to pass. Stops at the first thing that does not.\nset -euo pipefail\ncd \"$(dirname \"$0\")/..\"\n\n");
    out.push_str("if [ -n \"$(git status --porcelain)\" ]; then echo 'There are changes that are not committed.'; exit 1; fi\n");
    if !project.test.is_empty() {
        out.push_str(&format!("\necho '== tests'\n{}\n", project.test));
    }
    for g in p.gates.iter().filter(|g| g.stage != "release" && !g.command.contains("pre-release-gate")) {
        out.push_str(&format!("\necho '== {}'\n{}\n", g.name.replace('\'', ""), g.command));
    }
    if !p.i18n.command.is_empty() {
        out.push_str(&format!("\necho '== words'\n{}\n", p.i18n.command));
    }
    out.push_str("\necho 'All passed.'\n");
    out
}

/// Put the templates the project lacks into a copy of it: they reach the
/// repository as a draft, like every other change.
pub(super) fn export(id: &str) -> Result<String> {
    let project = read()?.project(id)?.clone();
    let p = profile::load(id);
    let title = if project.lang == "zh" { "补上给 agent 的说明和发版前检查" } else { "Add instructions for agents and a pre-release check" };
    let mut item = Item {
        id: short_id(),
        project: id.into(),
        kind: "request".into(),
        title: title.into(),
        brief: String::new(),
        mine: true,
        status: "talking".into(),
        at: now(),
        updated_at: now(),
        ..Item::default()
    };
    let (dir, branch, commit) = make_worktree(&project, &item)?;
    (item.worktree, item.branch, item.base_commit, item.head) = (dir.clone(), branch, commit.clone(), commit);
    let dir = Path::new(&dir);
    let mut wrote = Vec::new();
    if !dir.join("AGENTS.md").exists() && !dir.join("CLAUDE.md").exists() {
        let test = if project.test.is_empty() { "the tests" } else { &project.test };
        std::fs::write(dir.join("AGENTS.md"), AGENTS.replace("{test}", test))?;
        wrote.push("AGENTS.md");
    }
    let script = dir.join("scripts/pre-release-gate.sh");
    if !p.gates.iter().any(|g| g.stage == "release") && !script.exists() {
        std::fs::create_dir_all(dir.join("scripts"))?;
        std::fs::write(&script, gate_script(&project, &p))?;
        wrote.push("scripts/pre-release-gate.sh");
    }
    if wrote.is_empty() {
        clear_worktree(Some(&project), &item);
        bail!("nothing_missing");
    }
    item.brief = wrote.join("\n");
    item.status = "checking".into();
    let id = item.id.clone();
    change(|b| {
        b.items.push(item);
        Ok(())
    })?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn versions_and_words_that_differ_are_found() {
        let (_env, dir) = isolated();
        let at = dir.path();
        std::fs::write(at.join("package.json"), r#"{"version":"1.2.0"}"#).unwrap();
        std::fs::write(at.join("Cargo.toml"), "[package]\nversion = '1.3.0'\n").unwrap();
        std::fs::write(at.join("en.json"), r#"{"a":"A","b":{"c":"C"}}"#).unwrap();
        std::fs::create_dir_all(at.join("i")).unwrap();
        std::fs::write(at.join("i/en.json"), r#"{"a":"A","b":{"c":"C"}}"#).unwrap();
        std::fs::write(at.join("i/de.json"), r#"{"a":"A"}"#).unwrap();
        let v = |file: &str, how: &str, path: &str| Version { file: file.into(), how: how.into(), at: path.into() };
        let mut p = Profile { versions: vec![v("package.json", "json", "version"), v("Cargo.toml", "toml", "package.version")], ..Profile::default() };
        p.i18n.folders = vec!["i".into()];
        p.i18n.targets = vec!["de".into()];
        assert!(missing_words(at, &p)[0].contains("de: 1 (b.c"), "{:?}", missing_words(at, &p));
        let mut list = List::new(&p);
        versions(&mut list, at, &p);
        assert_eq!(blocking(&list.all).len(), 1);
        std::fs::write(at.join("Cargo.toml"), "[package]\nversion = '1.2.0'\n").unwrap();
        let mut list = List::new(&p);
        versions(&mut list, at, &p);
        assert!(blocking(&list.all).is_empty());
    }

    #[test]
    fn musts_that_failed_wait_for_the_person_until_they_pass_or_are_let_go() {
        let (_env, _dir) = isolated();
        change(|b| {
            b.projects.push(Project { id: "p".into(), name: "P".into(), ..Project::default() });
            Ok(())
        })
        .unwrap();
        let check = |id: &str, level: &str, state: &str| json!({"id": id, "level": level, "state": state});
        let keep = |told: Value| {
            let path = file("p").unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, told.to_string()).unwrap();
        };
        let let_go = |ids: &[&str]| {
            let exempt = ids.iter().map(|id| (id.to_string(), "not for us".to_string())).collect();
            profile::save("p", &Profile { exempt, ..Profile::default() }).unwrap();
        };
        assert!(waiting().is_empty(), "never looked over");

        let failed = json!({"at": "2026-12-30T10:00:00Z", "checks": [
            check("tests", "must", "failed"), check("open_urgent", "must", "failed"), check("versions", "must", "failed"), check("platforms", "must", "exempt"), check("ci", "warn", "failed"),
        ]});
        keep(failed.clone());
        let told = waiting();
        assert_eq!(told.len(), 1, "one for a project, however many failed");
        assert_eq!((&told[0]["what"], &told[0]["project"], &told[0]["name"], &told[0]["count"]), (&json!("health"), &json!("p"), &json!("P"), &json!(2)));
        let_go(&["open_urgent"]);
        assert_eq!(waiting()[0]["count"], 1);
        let_go(&["open_urgent", "versions"]);
        assert!(waiting().is_empty(), "let go counts before the next check");

        let_go(&["secret_files"]);
        keep(json!({"at": "", "checks": [check("secret_files", "must", "failed")]}));
        assert_eq!(waiting().len(), 1, "a key in the files is never let go");
        keep(json!({"at": "", "checks": [check("tests", "must", "ok"), check("ci", "warn", "failed")]}));
        assert!(waiting().is_empty(), "it passes now");
        keep(json!({"at": "", "checks": [check("tests", "must", "failed")]}));
        assert!(waiting().is_empty(), "just added: nobody said yet how it is tested");
        let mut broken = failed;
        broken["error"] = json!("git failed");
        keep(broken);
        assert!(waiting().is_empty(), "the check itself went wrong");
    }

    #[test]
    fn what_cannot_be_told_blocks_and_only_a_reason_lets_it_go() {
        let mut p = Profile::default();
        p.exempt.insert("a".into(), "not for us".into());
        p.exempt.insert("secret_files".into(), "it is fine".into());
        let mut list = List::new(&p);
        list.add("a", "must", Some(false), "", "");
        list.add("b", "must", None, "", "");
        list.add("c", "warn", Some(false), "", "");
        list.add("secret_files", "must", Some(false), "k.pem", "");
        assert_eq!(blocking(&list.all).iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["b", "secret_files"]);
    }
}
