//! The record of each run of a piece of work, in files a person can open:
//! `meta.json` (what, by whom, how it ended), `trace.jsonl` (what happened,
//! line by line) and `run.md` (the same to read). The long texts live here
//! too, not in the one file every change rewrites.
//!
//! Records never stop the work: what cannot be written is logged and let go.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::{clip, now, state, tail, text_of, Item};

/// Kept for each item.
const MAX_RUNS: usize = 30;

fn known(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn root(item: &str) -> Result<PathBuf> {
    if !known(item) {
        bail!("no such item");
    }
    Ok(state("dev/runs")?.join(item))
}

fn numbers(item: &str) -> Vec<u32> {
    let mut all: Vec<u32> = root(item)
        .ok()
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect();
    all.sort_unstable();
    all
}

fn latest(item: &str) -> Option<PathBuf> {
    Some(root(item).ok()?.join(numbers(item).last()?.to_string()))
}

fn attempt(what: &str, done: Result<()>) {
    if let Err(e) = done {
        log::warn!("dev work: the record of {what} was not written: {e:#}");
    }
}

/// A run begins.
pub(super) fn begin(item: &Item, agent: &str, asked: &str) {
    attempt("a run", (|| {
        let all = numbers(&item.id);
        let number = all.last().copied().unwrap_or(0) + 1;
        let root = root(&item.id)?;
        for old in all.iter().take((all.len() + 1).saturating_sub(MAX_RUNS)) {
            let _ = std::fs::remove_dir_all(root.join(old.to_string()));
        }
        let dir = root.join(number.to_string());
        std::fs::create_dir_all(&dir)?;
        let meta = json!({
            "schema_version": "dev_run.v0", "run": number, "item": item.id, "project": item.project, "goal": item.goal,
            "title": item.title, "agent": agent, "base_commit": item.base_commit, "branch": item.branch,
            "started_at": now(), "ended_at": null, "outcome": "running",
        });
        std::fs::write(dir.join("meta.json"), serde_json::to_vec_pretty(&meta)?)?;
        Ok(())
    })());
    event(&item.id, "asked", json!({"text": clip(asked, 4_000)}));
}

/// Something happened in the item's latest run.
pub(super) fn event(item: &str, what: &str, detail: Value) {
    let Some(dir) = latest(item) else { return };
    attempt("a step", (|| {
        let line = json!({"at": now(), "event": what, "detail": detail}).to_string();
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("trace.jsonl"))?;
        writeln!(file, "{line}")?;
        Ok(())
    })());
}

/// Add to what is known about the item's latest run, and write it out to read.
pub(super) fn finish(item: &str, more: Value) {
    let Some(dir) = latest(item) else { return };
    attempt("a run", (|| {
        let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json"))?)?;
        for (key, value) in more.as_object().into_iter().flatten() {
            meta[key] = value.clone();
        }
        meta["ended_at"] = json!(now());
        std::fs::write(dir.join("meta.json"), serde_json::to_vec_pretty(&meta)?)?;
        std::fs::write(dir.join("run.md"), readable(&meta, &events(&dir)))?;
        Ok(())
    })());
}

fn events(dir: &std::path::Path) -> Vec<Value> {
    // A line cut off by a crash is left out, not the ones around it.
    std::fs::read_to_string(dir.join("trace.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn readable(meta: &Value, events: &[Value]) -> String {
    let mut out = format!("# {} · {}\n\n", text_of(meta, "title"), meta["run"]);
    for key in ["outcome", "agent", "branch", "base_commit", "head", "started_at", "ended_at", "changed", "tokens", "cost"] {
        if let Some(value) = meta.get(key).filter(|v| !v.is_null() && v.as_str() != Some("")) {
            out.push_str(&format!("- {key}: {}\n", value.as_str().map_or_else(|| value.to_string(), str::to_string)));
        }
    }
    out.push('\n');
    for e in events {
        let detail = &e["detail"];
        out.push_str(&format!("## {} · {}\n\n", text_of(e, "event"), text_of(e, "at")));
        match detail.get("text").and_then(Value::as_str) {
            Some(text) => out.push_str(&format!("{text}\n\n")),
            None => out.push_str(&format!("```json\n{detail:#}\n```\n\n")),
        }
    }
    out
}

/// The long texts of an item, by name.
pub(super) fn keep_text(item: &str, name: &str, text: &str) {
    attempt(name, (|| {
        let dir = root(item)?;
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(name), text)?;
        Ok(())
    })());
}

/// What went wrong last, for the agent that goes on with it.
pub(super) fn last_trouble(item: &str) -> Option<String> {
    let dir = latest(item)?;
    let events = events(&dir);
    let told: Vec<String> = events
        .iter()
        .filter(|e| matches!(e["event"].as_str(), Some("test" | "gate" | "review" | "verify" | "held" | "error")) && e["detail"]["ok"] != true)
        .map(|e| format!("- {}: {}", text_of(e, "event"), tail(e["detail"]["text"].as_str().unwrap_or(&e["detail"].to_string()), 800)))
        .collect();
    (!told.is_empty()).then(|| told.join("\n"))
}

pub(super) fn list(item: &str) -> Result<Value> {
    let root = root(item)?;
    let runs: Vec<Value> = numbers(item)
        .into_iter()
        .rev()
        .filter_map(|n| {
            let dir = root.join(n.to_string());
            let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).ok()?).ok()?;
            meta["events"] = json!(events(&dir));
            Some(meta)
        })
        .take(10)
        .collect();
    Ok(json!({"runs": runs, "folder": root.display().to_string()}))
}

pub(super) fn forget(item: &str) {
    super::live::forget(item);
    if let Ok(dir) = root(item) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn a_run_leaves_a_record_to_read_and_a_cut_line_does_not_spoil_it() {
        let (_env, _root) = isolated();
        let item = Item { id: "a1".into(), title: "Fix it".into(), ..Item::default() };
        begin(&item, "codex-cli", "do it");
        event("a1", "test", json!({"ok": false, "text": "3 failed"}));
        let dir = latest("a1").unwrap();
        std::fs::OpenOptions::new().append(true).open(dir.join("trace.jsonl")).unwrap().write_all(b"{\"at\": \"cut").unwrap();
        assert!(last_trouble("a1").unwrap().contains("3 failed"));
        finish("a1", json!({"outcome": "held"}));
        let read = std::fs::read_to_string(dir.join("run.md")).unwrap();
        assert!(read.contains("outcome: held") && read.contains("3 failed"), "{read}");
        begin(&item, "codex-cli", "again");
        let all = list("a1").unwrap();
        assert_eq!((all["runs"][0]["run"].clone(), all["runs"][1]["outcome"].clone()), (json!(2), json!("held")));
        assert!(last_trouble("a1").is_none(), "of the latest run only");
        assert!(list("../x").is_err() && list("").is_err());
        forget("a1");
        assert!(latest("a1").is_none());
    }
}
