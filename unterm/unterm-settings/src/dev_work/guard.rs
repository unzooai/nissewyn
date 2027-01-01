//! What may not leave this computer unseen, told by plain code: keys, files
//! that hold them, files that decide how a project is built, files left
//! behind by accident, and a change larger than it should be.
//!
//! It looks at the working copy itself. Nothing is given to git before it has
//! been looked at: what git once took in stays in its store.

use std::path::Path;

use anyhow::Result;
use sha2::{Digest, Sha256};

use super::{bounds, git, note, Note};

/// A new file larger than this is looked at before it is committed.
const LARGE: u64 = 5 * 1024 * 1024;
/// The most of one new file that is searched.
const MAX_SEARCHED: u64 = 2 * 1024 * 1024;

/// Bits of surprise per character: words are low, keys are high.
fn entropy(text: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    for c in text.chars() {
        *counts.entry(c).or_insert(0usize) += 1;
    }
    let all = text.chars().count() as f64;
    counts.values().map(|n| *n as f64 / all).map(|p| -p * p.log2()).sum()
}

/// Something in a value's place that is plainly not one.
fn stands_in(value: &str) -> bool {
    let low = value.to_ascii_lowercase();
    ["example", "placeholder", "changeme", "your", "xxxx", "dummy", "sample", "redacted", "<", "${", "{{", "process.env", "secrets."]
        .iter()
        .any(|w| low.contains(w))
}

/// High-entropy mixed-character secret value (not a placeholder).
fn is_high_entropy_secret(value: &str) -> bool {
    let mixed = value.chars().any(|c| c.is_ascii_digit()) && value.chars().any(|c| c.is_ascii_alphabetic());
    mixed && !stands_in(value) && entropy(value) >= 3.6
}

/// A line that looks like it holds a key somebody could use.
pub(super) fn looks_like_key(line: &str) -> bool {
    if line.contains("-----BEGIN ") && line.contains("PRIVATE KEY") {
        return true;
    }
    const STARTS: &[(&str, usize)] = &[
        ("ghp_", 30), ("gho_", 30), ("ghs_", 30), ("ghu_", 30), ("ghr_", 30), ("github_pat_", 30), ("glpat-", 18),
        ("sk-ant-", 20), ("sk-proj-", 20), ("AKIA", 16), ("ASIA", 16), ("AIza", 30), ("ya29.", 30), ("GOCSPX-", 20),
        ("xoxb-", 20), ("xoxp-", 20), ("xapp-", 20), ("npm_", 30), ("pypi-", 40), ("sk_live_", 16), ("rk_live_", 16),
        ("whsec_", 20), ("dop_v1_", 40), ("hf_", 30), ("SG.", 40), ("AccountKey=", 40),
    ];
    let known = STARTS.iter().any(|(start, length)| {
        line.match_indices(start).any(|(at, _)| {
            line[at + start.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || "-_+/=.".contains(*c)).count() >= *length
        })
    });
    if known {
        return true;
    }
    static NAMED: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static BEARER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static TOKEN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static ADDRESS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    // `api_key = "…"`, `"clientSecret": "…"`, `PASSWORD=…`, `signing_key = "…"`.
    let named = NAMED.get_or_init(|| {
        regex::Regex::new(
            r#"(?i)(?:secret|token|passw(?:or)?d|auth(?:orization)?|credential|(?:api|access|private|signing|encryption|master|client|oauth|jwt)[_-]?key)[a-z0-9_-]*["']?\s*(?::|=|=>|:=)\s*["']?([A-Za-z0-9+/=_.\-]{20,})"#,
        )
        .expect("a fixed pattern")
    });
    for found in named.captures_iter(line) {
        if is_high_entropy_secret(&found[1]) {
            return true;
        }
    }
    // `Authorization: Bearer <opaque high-entropy token>` / `Basic <base64>`.
    let bearer = BEARER.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:bearer|basic)\s+([A-Za-z0-9+/=_.\-]{20,})").expect("a fixed pattern")
    });
    if bearer.captures_iter(line).any(|c| is_high_entropy_secret(&c[1])) {
        return true;
    }
    let token = TOKEN.get_or_init(|| regex::Regex::new(r"\beyJ[A-Za-z0-9_-]{15,}\.eyJ[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{20,}").expect("a fixed pattern"));
    if token.is_match(line) {
        return true;
    }
    let address = ADDRESS.get_or_init(|| regex::Regex::new(r"[a-z][a-z0-9+.-]*://[^\s/:@]+:([^\s/@]{8,})@([^\s/:]+)").expect("a fixed pattern"));
    let found = address.captures_iter(line).any(|c| !stands_in(&c[1]) && !stands_in(&c[2]) && !matches!(&c[2], "localhost" | "127.0.0.1"));
    found
}

pub(super) fn secret_file(path: &str) -> bool {
    let path = path.to_ascii_lowercase().replace('\\', "/");
    let name = path.rsplit('/').next().unwrap_or(&path);
    let harmless = ["example", "sample", "template"].iter().any(|w| name.contains(w));
    let env = name == ".env" || name.starts_with(".env.") || name == ".envrc";
    let named = matches!(
        name,
        "credentials" | "credentials.json" | "application_default_credentials.json" | "client_secret.json" | ".netrc" | "_netrc" | ".pypirc" | ".git-credentials" | "kubeconfig" | ".htpasswd"
            | "secrets.json" | "secrets.yml" | "secrets.yaml" | "secrets.toml"
    ) || name.starts_with("terraform.tfstate")
        || path.ends_with(".docker/config.json");
    let account = name.ends_with(".json")
        && (name.starts_with("service-account")
            || name.starts_with("service_account")
            || name.starts_with("client_secret")
            || name.starts_with("client-secret"));
    let ends = [".pem", ".pfx", ".p12", ".p8", ".key", ".keystore", ".jks", ".ppk", ".mobileprovision", ".provisionprofile", ".kdbx"];
    let keys = ["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa"].iter().any(|k| name.starts_with(k)) && !name.ends_with(".pub");
    ((env || named || account) && !harmless) || ends.iter().any(|e| name.ends_with(e)) || keys
}

/// What decides how the project is built, released or who may change it.
pub(super) fn pipeline_file(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    [".github/", ".gitlab/", ".circleci/", ".husky/", ".buildkite/", ".claude/"].iter().any(|d| path.starts_with(d))
        || matches!(name, ".gitlab-ci.yml" | "azure-pipelines.yml" | "jenkinsfile" | "codeowners" | ".npmrc" | ".gitmodules" | ".gitattributes")
}

/// Left behind by an editor, a tool or a run, and not meant to be kept.
fn stray_file(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    matches!(name, ".ds_store" | "thumbs.db" | "nul" | "desktop.ini")
        || [".log", ".tmp", ".bak", ".orig", ".rej", ".swp", ".pyc"].iter().any(|e| name.ends_with(e))
        || path.split('/').any(|part| matches!(part, "node_modules" | "__pycache__"))
}

/// What a working copy holds that its starting commit does not.
#[derive(Clone, Debug, Default)]
pub(super) struct Changes {
    pub files: Vec<String>,
    /// Those of them that are new.
    pub new: Vec<String>,
    /// The lines added, each with a `+`.
    pub added: String,
    /// The same for the same content, whatever is committed of it.
    pub print: String,
    /// Lines added and removed, but for files a tool writes.
    pub lines: usize,
    /// New files that are unusually large.
    pub large: Vec<String>,
}

fn names(dir: &Path, args: &[&str]) -> Result<Vec<String>> {
    Ok(git(dir, args)?.split('\0').filter(|n| !n.is_empty()).map(str::to_string).collect())
}

/// A folder cargo builds into, by the mark it leaves there.
pub(super) fn made_by_cargo(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("CACHEDIR.TAG")).is_ok_and(|t| t.contains("created by cargo"))
}

/// Files git has not been told of and is not told to ignore. What cargo
/// built is none of the change, even where the project forgot to say so.
fn unknown(dir: &Path) -> Result<Vec<String>> {
    let mut files = names(dir, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let builds: Vec<String> = files
        .iter()
        .filter_map(|f| f.strip_suffix("CACHEDIR.TAG"))
        .filter(|at| at.ends_with('/') && made_by_cargo(&dir.join(at)))
        .map(str::to_string)
        .collect();
    files.retain(|f| !builds.iter().any(|b| f.starts_with(b.as_str())));
    Ok(files)
}

/// What is not committed yet.
pub(super) fn pending(dir: &Path) -> Result<Vec<String>> {
    let mut files = names(dir, &["diff", "--name-only", "--no-renames", "-z", "HEAD"])?;
    files.extend(unknown(dir)?);
    Ok(files)
}

pub(super) fn changes(dir: &Path, base: &str) -> Result<Changes> {
    let others = unknown(dir)?;
    let mut out = Changes {
        files: names(dir, &["diff", "--name-only", "--no-renames", "-z", base])?,
        new: names(dir, &["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", base])?,
        added: git(dir, &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "-U0", base])?,
        lines: bounds::lines(&git(dir, &["diff", "--numstat", "--no-ext-diff", "--no-textconv", "--no-renames", "-z", base])?),
        ..Changes::default()
    };
    out.files.extend(others.iter().cloned());
    out.new.extend(others.iter().cloned());
    let mut hash = Sha256::new();
    for name in &out.files {
        let path = dir.join(name);
        hash.update(name.as_bytes());
        hash.update([0]);
        let Ok(kind) = std::fs::symlink_metadata(&path) else {
            hash.update(b"gone");
            continue;
        };
        if kind.is_symlink() {
            // Where it points, never what is there.
            hash.update(std::fs::read_link(&path).unwrap_or_default().display().to_string().as_bytes());
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        let mut file = std::fs::File::open(&path)?;
        std::io::copy(&mut file, &mut hash)?;
        if kind.len() > LARGE && out.new.contains(name) {
            out.large.push(name.clone());
        }
        if others.contains(name) {
            if let Some(text) = text_of_new(&path) {
                if !bounds::generated(name) {
                    out.lines += text.lines().count();
                }
                out.added.push('\n');
                for line in text.lines() {
                    out.added.push('+');
                    out.added.push_str(line);
                    out.added.push('\n');
                }
            }
        }
    }
    out.print = hex::encode(hash.finalize());
    Ok(out)
}

/// Only how large it is, counted as in [`changes`], while an agent is at work
/// in the copy: git's index is left alone, or the agent's own git would find
/// it locked. A file written again as it was is in no `--numstat`, unlike in
/// `--name-only`, which would list it here.
pub(super) fn size(dir: &Path, base: &str) -> Result<bounds::Size> {
    let numstat = git(dir, &["-c", "diff.autoRefreshIndex=false", "diff", "--numstat", "--no-ext-diff", "--no-textconv", "--no-renames", "-z", base])?;
    let others = unknown(dir)?;
    let new: usize = others.iter().filter(|name| !bounds::generated(name)).filter_map(|name| text_of_new(&dir.join(name))).map(|text| text.lines().count()).sum();
    Ok(bounds::Size { files: numstat.split('\0').filter(|e| !e.is_empty()).count() + others.len(), lines: bounds::lines(&numstat) + new })
}

/// The start of a new file, when it is text.
fn text_of_new(path: &Path) -> Option<String> {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut start = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_SEARCHED).read_to_end(&mut start).ok()?;
    (!start.contains(&0)).then(|| String::from_utf8_lossy(&start).into_owned())
}

/// The whole difference as text, new files included.
pub(super) fn whole(dir: &Path, base: &str) -> Result<String> {
    let mut out = git(dir, &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", base])?;
    for name in unknown(dir)? {
        out.push_str(&format!("\n--- /dev/null\n+++ b/{name}\n"));
        match text_of_new(&dir.join(&name)) {
            Some(text) => text.lines().for_each(|l| out.push_str(&format!("+{l}\n"))),
            None => out.push_str("(not text)\n"),
        }
    }
    Ok(out)
}

/// The same for what is between two commits: what a push sends.
pub(super) fn committed(dir: &Path, base: &str, head: &str) -> Result<Changes> {
    let range = format!("{base}..{head}");
    let new = names(dir, &["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", &range])?;
    let large = new
        .iter()
        .filter(|name| git(dir, &["cat-file", "-s", &format!("{head}:{name}")]).ok().and_then(|s| s.trim().parse::<u64>().ok()).is_some_and(|n| n > LARGE))
        .cloned()
        .collect();
    let mut added = git(dir, &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "-U0", &range])?;
    // A key put in by one commit and taken out by the next still leaves.
    if git(dir, &["rev-list", "--count", &range])?.trim() != "1" {
        added.push('\n');
        added.push_str(&git(dir, &["log", "-p", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "-U0", "--format=", &range])?);
    }
    let lines = bounds::lines(&git(dir, &["diff", "--numstat", "--no-ext-diff", "--no-textconv", "--no-renames", "-z", &range])?);
    Ok(Changes { lines, files: names(dir, &["diff", "--name-only", "--no-renames", "-z", &range])?, new, added, large, print: String::new() })
}

/// Why this change is one to look at before it leaves the computer.
pub(super) fn reasons(change: &Changes, most: bounds::Size) -> Vec<Note> {
    let mut out = Vec::new();
    let few = |list: Vec<&String>| list.iter().take(8).map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
    let which = |f: &dyn Fn(&str) -> bool, of: &'static str| -> Vec<&String> {
        if of == "new" { &change.new } else { &change.files }.iter().filter(|p| f(p)).collect()
    };
    let pipeline = which(&pipeline_file, "all");
    if !pipeline.is_empty() {
        out.push(note("pipeline", few(pipeline)));
    }
    let secrets = which(&secret_file, "all");
    if !secrets.is_empty() {
        out.push(note("secret", few(secrets)));
    } else if change.added.lines().any(|l| l.starts_with('+') && looks_like_key(l)) {
        out.push(note("secret", ""));
    }
    let mut stray = which(&stray_file, "new");
    stray.extend(change.large.iter().filter(|l| !stray_file(l)));
    if !stray.is_empty() {
        out.push(note("stray", few(stray)));
    }
    if change.files.len() > most.files {
        out.push(note("many_files", change.files.len().to_string()));
    }
    if most.lines > 0 && change.lines > most.lines {
        out.push(note("many_lines", change.lines.to_string()));
    }
    out
}

/// Physical left and right in style sheets, which are wrong in languages
/// written from right to left.
pub(super) fn one_sided_styles(added: &str) -> Vec<String> {
    static SIDES: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let sides = SIDES.get_or_init(|| {
        regex::Regex::new(r"^\+\s*(?:[^{}]*\{\s*)?(?:(?:margin|padding|border)-(?:left|right)\b[a-z-]*|left|right|text-align)\s*:\s*[^;]*").expect("a fixed pattern")
    });
    added
        .lines()
        .filter(|l| sides.is_match(l) && (!l.contains("text-align") || l.contains("left") || l.contains("right")))
        .take(8)
        .map(|l| l.trim_start_matches('+').trim().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_cargo_built_is_not_part_of_the_change() {
        use super::super::tests::{isolated, repositories};
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        for (dir, tag) in [("target", "# created by cargo.\n"), ("cache", "# by another\n")] {
            std::fs::create_dir_all(mine.join(dir)).unwrap();
            std::fs::write(mine.join(dir).join("CACHEDIR.TAG"), tag).unwrap();
            std::fs::write(mine.join(dir).join("a.rs"), "x").unwrap();
        }
        std::fs::write(mine.join("target.rs"), "x").unwrap();
        assert_eq!(super::pending(&mine).unwrap(), ["cache/CACHEDIR.TAG", "cache/a.rs", "target.rs"]);
    }

    use super::*;

    #[test]
    fn a_key_is_known_by_its_look_and_a_word_is_not_one() {
        let value = "q8Zr3".to_string() + "Lk92Xv7Bn4Tw6Yp1Hs";
        for line in [
            format!("api_key = \"{value}\""),
            format!("\"clientSecret\": \"{value}\""),
            format!("DB_PASSWORD={value}"),
            format!("signing_key = \"{value}\""),
            format!("Authorization: Bearer {value}"),
            format!("Authorization: Basic {value}"),
            format!("webhook = \"whsec_{value}\""),
            format!("postgres://app:{}@db.internal/x", "hunter2hunter2"),
            format!("Authorization: eyJ{0}.eyJ{0}.{0}", "hbGciOiJIUzI1NiIsInR5"),
            "-----BEGIN RSA PRIVATE KEY-----".to_string(),
        ] {
            assert!(looks_like_key(&line), "{line}");
        }
        for line in [
            "let token = next_token_from_the_stream_reader();",
            "password: \"your-password-goes-here-123\"",
            "Authorization: Bearer your-example-token-placeholder-123",
            "signing_key = \"aaaaaaaaaaaaaaaaaaaa1111\"",
            "api_key: ${{ secrets.PRODUCTION_API_KEY_2 }}",
            "const secretKey = process.env.MY_SECRET_KEY_NAME_1",
            "postgres://postgres:postgres1@localhost/x",
            "a sentence about tokens and keys",
        ] {
            assert!(!looks_like_key(line), "{line}");
        }
    }

    #[test]
    fn files_that_hold_keys_are_known_by_name() {
        for path in [
            "credentials.json",
            "sub\\credentials.json",
            "application_default_credentials.json",
            "a/service-account-prod.json",
            "a/service_account.json",
            "oauth/client-secret-web.json",
            ".netrc",
            "terraform.tfstate.backup",
            "ios/AuthKey_1.p8",
            "app/release.jks",
            "deploy/.env.production",
            "id_ecdsa",
        ] {
            assert!(secret_file(path), "{path}");
        }
        for path in [
            ".env.example",
            "credentials.example.json",
            "src/credentials.rs",
            "service-account.example.json",
            "client-secret.template.json",
            "docs/key.md",
            "id_rsa.pub",
            "tsconfig.json",
        ] {
            assert!(!secret_file(path), "{path}");
        }
    }

    #[test]
    fn sides_are_told_apart_from_words() {
        let found = one_sided_styles("+  margin-left: 4px;\n+  text-align: center;\n+a { left: 0 }\n+const left = 1;\n-  right: 0;\n+  text-align: right;");
        assert_eq!(found, ["margin-left: 4px;", "a { left: 0 }", "text-align: right;"]);
    }
}
